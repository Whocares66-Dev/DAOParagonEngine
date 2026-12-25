//! Frame-tagged, non-stalling game-camera GPU Hi-Z occlusion readback for creature update throttling (#441).
//!
//! `CCCreature::UpdateByte0xCFC` (0x006A42E0) sets `+0xCFC` when a creature's model or selection ring
//! carries flag `0x20` from the previous frame's Umbra occlusion pass (`ResolveVisibilityAndDraw`
//! 0x00467050), throttling occluded non-party creatures in visible rooms to their LOD interval
//! (`ThrottleUpdate` 0x006A5200). Bevy's CPU [`ViewVisibility`] only tests the room graph and camera
//! frustum, while Bevy's two-phase GPU Hi-Z pass (`OcclusionCulling` + `DepthPrepass`) runs entirely on
//! the GPU without writing per-entity results back to the main world.
//!
//! After `late_downsample_depth` finishes building the active [`PathCamera`]'s hierarchical Z-buffer
//! ([`ViewDepthPyramid`]), [`run_creature_occlusion`] evaluates the candidate creature figure meshes and
//! selection-ring meshes in one tiny compute dispatch (`shaders/dao_occlusion_compute.wgsl`) and copies
//! the per-creature visibility bitmasks into a ring-buffered `MAP_READ` staging buffer. Completed maps
//! publish a frame- and camera-tagged [`CreatureOcclusionSnapshot`] without ever stalling the device;
//! when Hi-Z is disabled, unready, stale, or for a newly spawned creature, [`CreatureOcclusion`]
//! returns `None` so `creature::update_gate` falls back cleanly to CPU [`ViewVisibility`].

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::render::pre_render::CachedBindGroup;
use crate::render::render_path::PathCamera;
use crate::render::vfx::rings::Ring;
use crate::scripting::Draws;
use bevy::asset::embedded_asset;
use bevy::camera::primitives::{Aabb, Frustum};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::mip_generation::experimental::depth::{ViewDepthPyramid, late_downsample_depth};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::binding_types::{
    storage_buffer, storage_buffer_read_only, texture_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferDescriptor, BufferId,
    BufferUsages, CachedComputePipelineId, ComputePassDescriptor, ComputePipelineDescriptor, MapMode, PipelineCache,
    RawBufferVec, ShaderStages, ShaderType, StorageBuffer, TextureSampleType, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::sync_world::RenderEntity;
use bevy::render::view::ExtractedView;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Maximum age in extracted game-camera frames before a GPU occlusion snapshot expires and the gate
/// falls back to CPU [`ViewVisibility`]. Covers 1-frame latency as well as double/triple buffering.
pub const MAX_OCCLUSION_LAG_FRAMES: u64 = 4;

/// Maximum number of concurrent small `MAP_READ` staging buffers kept in flight.
const MAX_IN_FLIGHT_READBACKS: usize = 4;
const WORKGROUP_SIZE: u32 = 64;

pub const MODEL_VISIBLE_BIT: u32 = 1 << 0;
pub const RING_VISIBLE_BIT: u32 = 1 << 1;
pub const FLAG_NO_FRUSTUM_CULLING: u32 = 1 << 0;

/// Game-camera GPU occlusion visibility for a single creature drawing entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureGpuVisibility {
    /// Whether any figure mesh survived the game camera's frustum + Hi-Z occlusion test.
    pub model_visible: bool,
    /// `Some(visible)` when the creature held a selection ring in the captured frame;
    /// `None` when it had no ring then (so a newly attached ring falls back to CPU `ViewVisibility`).
    pub ring_visible: Option<bool>,
}

/// Completed frame-tagged GPU occlusion results for a specific game camera.
#[derive(Clone, Debug)]
pub struct CreatureOcclusionSnapshot {
    pub camera: Entity,
    pub frame: u64,
    pub creatures: EntityHashMap<CreatureGpuVisibility>,
}

/// Main-world resource consulted by [`crate::creature::update_gate::gate`].
#[derive(Resource, Default, Debug)]
pub struct CreatureOcclusion {
    /// Latest extracted game-camera frame index (or test-injected frame tag).
    pub current_frame: u64,
    /// Active `PathCamera` entity when `(OcclusionCulling, DepthPrepass)` are enabled on it.
    pub active_camera: Option<Entity>,
    /// Most recent completed GPU occlusion snapshot.
    pub latest: Option<CreatureOcclusionSnapshot>,
}

impl CreatureOcclusion {
    /// Returns the creature's game-camera GPU visibility when an active Hi-Z game camera matches
    /// a fresh completed snapshot containing `creature`; returns `None` otherwise so callers fall
    /// back to CPU [`ViewVisibility`].
    pub fn visibility_for(&self, creature: Entity) -> Option<CreatureGpuVisibility> {
        let active_camera = self.active_camera?;
        let snapshot = self.latest.as_ref()?;
        if snapshot.camera != active_camera {
            return None;
        }
        if snapshot.frame > self.current_frame || self.current_frame - snapshot.frame > MAX_OCCLUSION_LAG_FRAMES {
            return None;
        }
        snapshot.creatures.get(&creature).copied()
    }
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
#[repr(C)]
pub(crate) struct OcclusionViewUniform {
    pub clip_from_world: Mat4,
    pub view_from_world: Mat4,
    pub clip_from_view: Mat4,
    pub frustum: [Vec4; 6],
    /// `(item_count, creature_count, mip_count, 0)`.
    pub counts: UVec4,
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
#[repr(C)]
pub(crate) struct GpuOcclusionItem {
    pub world_from_local: Mat4,
    pub aabb_center: Vec4,
    pub aabb_half_extents: Vec4,
    /// `(creature_slot, bit_mask, flags, 0)`.
    pub slot_and_flags: UVec4,
}

#[derive(Clone, Copy, Debug)]
struct ExtractedCreatureSlot {
    entity: Entity,
    has_ring: bool,
    initial_bits: u32,
}

#[derive(Resource, Default)]
struct ExtractedOcclusionFrame {
    active: Option<ExtractedCameraMeta>,
    creatures: Vec<ExtractedCreatureSlot>,
    items: Vec<GpuOcclusionItem>,
}

struct ExtractedCameraMeta {
    render_camera: Entity,
    main_camera: Entity,
    frame: u64,
    frustum: [Vec4; 6],
}

struct StagingSlot {
    buffer: Buffer,
    capacity_words: usize,
    creatures: Vec<ExtractedCreatureSlot>,
}

struct CompletedOcclusionQueue {
    latest_snapshot: Option<CreatureOcclusionSnapshot>,
    returned_slots: Vec<StagingSlot>,
}

#[derive(Resource, Clone)]
struct SharedOcclusionInbox {
    extracted_frame: Arc<AtomicU64>,
    queue: Arc<Mutex<CompletedOcclusionQueue>>,
}

impl Default for SharedOcclusionInbox {
    fn default() -> Self {
        Self {
            extracted_frame: Arc::new(AtomicU64::new(0)),
            queue: Arc::new(Mutex::new(CompletedOcclusionQueue {
                latest_snapshot: None,
                returned_slots: Vec::new(),
            })),
        }
    }
}

fn build_occlusion_snapshot(
    camera: Entity,
    frame: u64,
    creatures: &[ExtractedCreatureSlot],
    words: &[u32],
) -> CreatureOcclusionSnapshot {
    let mut map = EntityHashMap::default();
    map.reserve(creatures.len());
    for (index, meta) in creatures.iter().enumerate() {
        let mask = words.get(index).copied().unwrap_or(meta.initial_bits) | meta.initial_bits;
        map.insert(
            meta.entity,
            CreatureGpuVisibility {
                model_visible: (mask & MODEL_VISIBLE_BIT) != 0,
                ring_visible: meta.has_ring.then_some((mask & RING_VISIBLE_BIT) != 0),
            },
        );
    }
    CreatureOcclusionSnapshot {
        camera,
        frame,
        creatures: map,
    }
}

struct PendingOcclusionCopy {
    slot: StagingSlot,
    copy_bytes: u64,
    camera: Entity,
    frame: u64,
}

#[derive(Resource)]
struct OcclusionComputePipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedComputePipelineId,
}

#[derive(Resource)]
struct PreparedOcclusionBuffers {
    view_uniform: UniformBuffer<OcclusionViewUniform>,
    items: StorageBuffer<Vec<GpuOcclusionItem>>,
    results: RawBufferVec<u32>,
    free_slots: Vec<StagingSlot>,
    in_flight: usize,
    ready_dispatch: bool,
    pending_copy: Option<PendingOcclusionCopy>,
}

impl Default for PreparedOcclusionBuffers {
    fn default() -> Self {
        let mut results = RawBufferVec::new(BufferUsages::STORAGE | BufferUsages::COPY_SRC);
        results.set_label(Some("dao_creature_occlusion_results"));
        let mut items = StorageBuffer::default();
        items.set_label(Some("dao_creature_occlusion_items"));
        Self {
            view_uniform: UniformBuffer::default(),
            items,
            results,
            free_slots: Vec::new(),
            in_flight: 0,
            ready_dispatch: false,
            pending_copy: None,
        }
    }
}

pub struct CreatureOcclusionPlugin;

impl Plugin for CreatureOcclusionPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_occlusion_compute.wgsl");
        let inbox = SharedOcclusionInbox::default();
        app.init_resource::<CreatureOcclusion>()
            .insert_resource(inbox.clone())
            .add_systems(PreUpdate, receive_creature_occlusion);

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(inbox)
            .init_resource::<ExtractedOcclusionFrame>()
            .init_resource::<PreparedOcclusionBuffers>()
            .add_systems(RenderStartup, init_occlusion_pipeline)
            .add_systems(ExtractSchedule, extract_creature_occlusion)
            .add_systems(
                Render,
                (
                    prepare_creature_occlusion.in_set(RenderSystems::PrepareResources),
                    map_creature_occlusion_readback.in_set(RenderSystems::Cleanup),
                ),
            )
            .add_systems(
                Core3d,
                run_creature_occlusion
                    .after(late_downsample_depth)
                    .in_set(Core3dSystems::PostProcess),
            );
    }
}

fn active_hiz_game_camera<'a, T>(cameras: impl IntoIterator<Item = (T, &'a Camera, bool, bool)>) -> Option<T> {
    cameras
        .into_iter()
        .filter(|(_, camera, occlusion, prepass)| camera.is_active && *occlusion && *prepass)
        .max_by_key(|(_, camera, _, _)| camera.order)
        .map(|(value, ..)| value)
}

fn publish_newer(slot: &mut Option<CreatureOcclusionSnapshot>, snapshot: CreatureOcclusionSnapshot) {
    if slot.as_ref().is_none_or(|prev| snapshot.frame >= prev.frame) {
        *slot = Some(snapshot);
    }
}

fn receive_creature_occlusion(
    mut occlusion: ResMut<CreatureOcclusion>,
    inbox: Res<SharedOcclusionInbox>,
    cameras: Query<(Entity, &Camera, Has<OcclusionCulling>, Has<DepthPrepass>), With<PathCamera>>,
) {
    occlusion.active_camera = active_hiz_game_camera(cameras);
    occlusion.current_frame = inbox.extracted_frame.load(Ordering::Acquire);
    if let Ok(mut guard) = inbox.queue.lock()
        && let Some(snapshot) = guard.latest_snapshot.take()
    {
        publish_newer(&mut occlusion.latest, snapshot);
    }
}

fn init_occlusion_pipeline(mut commands: Commands, pipeline_cache: Res<PipelineCache>, assets: Res<AssetServer>) {
    let layout = BindGroupLayoutDescriptor::new(
        "dao_creature_occlusion_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<OcclusionViewUniform>(false),
                storage_buffer_read_only::<Vec<GpuOcclusionItem>>(false),
                storage_buffer::<Vec<u32>>(false),
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        ),
    );
    let shader = assets.load("embedded://paragon_engine/render/shaders/dao_occlusion_compute.wgsl");
    let pipeline = pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("dao_creature_occlusion_pipeline".into()),
        layout: vec![layout.clone()],
        shader,
        entry_point: Some("main".into()),
        ..default()
    });
    commands.insert_resource(OcclusionComputePipeline { layout, pipeline });
}

fn push_entity_item(
    entity: Entity,
    slot: u32,
    bit_mask: u32,
    views: &Query<&ViewVisibility>,
    bounds: &Query<(&GlobalTransform, Option<&Aabb>, Has<NoFrustumCulling>)>,
    items: &mut Vec<GpuOcclusionItem>,
    initial_bits: &mut u32,
) {
    if !views.get(entity).is_ok_and(|v| v.get()) {
        return;
    }
    let Ok((global, aabb, no_frustum)) = bounds.get(entity) else {
        return;
    };
    let Some(aabb) = aabb else {
        *initial_bits |= bit_mask;
        return;
    };
    let mut center = Vec3::from(aabb.center);
    let mut half_extents = Vec3::from(aabb.half_extents);
    if !center.is_finite() || !half_extents.is_finite() {
        *initial_bits |= bit_mask;
        return;
    }
    // As in GetWorldBoundingSphere (0x00545540), keep the model origin in the
    // visibility bounds when the tracked root moves away. Otherwise a frozen
    // airborne pose can keep itself out of view even after the actor lands.
    if bit_mask == MODEL_VISIBLE_BIT {
        let min = (center - half_extents).min(Vec3::ZERO);
        let max = (center + half_extents).max(Vec3::ZERO);
        center = (max + min) * 0.5;
        half_extents = (max - min) * 0.5;
    }
    items.push(GpuOcclusionItem {
        world_from_local: global.to_matrix(),
        aabb_center: center.extend(0.0),
        aabb_half_extents: half_extents.max(Vec3::ZERO).extend(0.0),
        slot_and_flags: UVec4::new(slot, bit_mask, if no_frustum { FLAG_NO_FRUSTUM_CULLING } else { 0 }, 0),
    });
}

fn extract_creature_occlusion(
    mut extracted: ResMut<ExtractedOcclusionFrame>,
    inbox: Res<SharedOcclusionInbox>,
    cameras: Extract<
        Query<
            (
                RenderEntity,
                Entity,
                &Camera,
                Option<&Frustum>,
                Has<OcclusionCulling>,
                Has<DepthPrepass>,
            ),
            With<PathCamera>,
        >,
    >,
    creatures: Extract<Query<(Entity, Option<&HasFigure>, Option<&Ring>), With<Draws>>>,
    figures: Extract<Query<&ModelLods>>,
    views: Extract<Query<&ViewVisibility>>,
    bounds: Extract<Query<(&GlobalTransform, Option<&Aabb>, Has<NoFrustumCulling>)>>,
    children: Extract<Query<&Children>>,
) {
    let ExtractedOcclusionFrame {
        active,
        creatures: slots,
        items,
    } = &mut *extracted;
    slots.clear();
    items.clear();

    let Some((render_camera, main_camera, frustum)) = active_hiz_game_camera(cameras.iter().map(
        |(render, main, camera, frustum, occlusion, prepass)| ((render, main, frustum), camera, occlusion, prepass),
    )) else {
        *active = None;
        return;
    };

    let frame = inbox.extracted_frame.fetch_add(1, Ordering::AcqRel) + 1;
    let frustum = frustum.map_or([Vec4::ZERO; 6], |f| f.half_spaces.map(|h| h.normal_d()));

    for (creature_entity, figure, ring) in &creatures {
        let Some(lods) = figure.and_then(|fig| figures.get(fig.entity()).ok()) else {
            continue;
        };
        let slot = u32::try_from(slots.len()).expect("creature slot fits u32");
        let mut initial_bits = 0u32;
        for mesh_entity in lods.mesh_entities() {
            push_entity_item(
                mesh_entity,
                slot,
                MODEL_VISIBLE_BIT,
                &views,
                &bounds,
                items,
                &mut initial_bits,
            );
        }
        if let Some(ring) = ring {
            let effect = ring.effect();
            push_entity_item(
                effect,
                slot,
                RING_VISIBLE_BIT,
                &views,
                &bounds,
                items,
                &mut initial_bits,
            );
            for descendant in children.iter_descendants(effect) {
                push_entity_item(
                    descendant,
                    slot,
                    RING_VISIBLE_BIT,
                    &views,
                    &bounds,
                    items,
                    &mut initial_bits,
                );
            }
        }
        slots.push(ExtractedCreatureSlot {
            entity: creature_entity,
            has_ring: ring.is_some(),
            initial_bits,
        });
    }

    *active = Some(ExtractedCameraMeta {
        render_camera,
        main_camera,
        frame,
        frustum,
    });
}

fn prepare_creature_occlusion(
    extracted: Res<ExtractedOcclusionFrame>,
    mut prepared: ResMut<PreparedOcclusionBuffers>,
    inbox: Res<SharedOcclusionInbox>,
    views: Query<(&ExtractedView, &ViewDepthPyramid)>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    prepared.ready_dispatch = false;
    prepared.pending_copy = None;

    if let Ok(mut guard) = inbox.queue.lock() {
        let returned = guard.returned_slots.len();
        prepared.in_flight = prepared.in_flight.saturating_sub(returned);
        let returned_slots = std::mem::take(&mut guard.returned_slots);
        prepared.free_slots.extend(returned_slots);
    }

    let Some(meta) = extracted.active.as_ref() else {
        return;
    };
    let Ok((view, depth_pyramid)) = views.get(meta.render_camera) else {
        return;
    };
    if extracted.creatures.is_empty() {
        return;
    }

    // When no candidate mesh passed CPU visibility this frame, publish the deterministic result
    // immediately without spending a GPU dispatch or staging map.
    if extracted.items.is_empty() {
        let snapshot = build_occlusion_snapshot(meta.main_camera, meta.frame, &extracted.creatures, &[]);
        if let Ok(mut guard) = inbox.queue.lock() {
            publish_newer(&mut guard.latest_snapshot, snapshot);
        }
        return;
    }

    let view_from_world = view.world_from_view.to_matrix().inverse();
    let clip_from_world = view
        .clip_from_world
        .unwrap_or_else(|| view.clip_from_view * view_from_world);
    prepared.view_uniform.set(OcclusionViewUniform {
        clip_from_world,
        view_from_world,
        clip_from_view: view.clip_from_view,
        frustum: meta.frustum,
        counts: UVec4::new(
            u32::try_from(extracted.items.len()).expect("occlusion item count fits u32"),
            u32::try_from(extracted.creatures.len()).expect("creature count fits u32"),
            depth_pyramid.mip_count.max(1),
            0,
        ),
    });
    prepared.view_uniform.write_buffer(&device, &queue);

    let dst_items = prepared.items.get_mut();
    dst_items.clear();
    dst_items.extend_from_slice(&extracted.items);
    prepared.items.write_buffer(&device, &queue);

    prepared.results.clear();
    for slot in &extracted.creatures {
        prepared.results.push(slot.initial_bits);
    }
    prepared.results.write_buffer(&device, &queue);
    prepared.ready_dispatch = true;
}

fn acquire_staging_slot(
    free_slots: &mut Vec<StagingSlot>,
    in_flight: &mut usize,
    device: &RenderDevice,
    needed_words: usize,
) -> Option<StagingSlot> {
    if let Some(pos) = free_slots.iter().position(|slot| slot.capacity_words >= needed_words) {
        *in_flight += 1;
        return Some(free_slots.swap_remove(pos));
    }
    if *in_flight >= MAX_IN_FLIGHT_READBACKS {
        return None;
    }
    free_slots.clear();
    let capacity_words = needed_words.next_power_of_two().max(64);
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some("dao_creature_occlusion_readback"),
        size: (capacity_words * size_of::<u32>()) as u64,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    *in_flight += 1;
    Some(StagingSlot {
        buffer,
        capacity_words,
        creatures: Vec::with_capacity(needed_words),
    })
}

fn run_creature_occlusion(
    view: ViewQuery<&ViewDepthPyramid>,
    extracted: Res<ExtractedOcclusionFrame>,
    mut prepared: ResMut<PreparedOcclusionBuffers>,
    pipeline_res: Option<Res<OcclusionComputePipeline>>,
    pipeline_cache: Res<PipelineCache>,
    mut cached_bg: Local<CachedBindGroup<(BufferId, BufferId, BufferId, TextureViewId)>>,
    mut ctx: RenderContext,
) {
    if !prepared.ready_dispatch || prepared.pending_copy.is_some() {
        return;
    }
    let Some(meta) = extracted.active.as_ref() else {
        return;
    };
    if view.entity() != meta.render_camera {
        return;
    }
    let Some(pipeline_res) = pipeline_res else {
        return;
    };
    let Some(compute_pipeline) = pipeline_cache.get_compute_pipeline(pipeline_res.pipeline) else {
        return;
    };
    let depth_pyramid = view.into_inner();
    let (Some(view_binding), Some(view_id), Some(items_binding), Some(items_id), Some(results_buffer)) = (
        prepared.view_uniform.binding(),
        prepared.view_uniform.buffer().map(Buffer::id),
        prepared.items.binding(),
        prepared.items.buffer().map(Buffer::id),
        prepared.results.buffer().cloned(),
    ) else {
        return;
    };

    let device = ctx.render_device();
    let bind_group = cached_bg.get_or_create(
        (view_id, items_id, results_buffer.id(), depth_pyramid.all_mips.id()),
        || {
            let layout = pipeline_cache.get_bind_group_layout(&pipeline_res.layout);
            device.create_bind_group(
                "dao_creature_occlusion_bind_group",
                &layout,
                &BindGroupEntries::sequential((
                    view_binding,
                    items_binding,
                    results_buffer.as_entire_binding(),
                    &depth_pyramid.all_mips,
                )),
            )
        },
    );

    let workgroups = u32::try_from(extracted.items.len())
        .expect("occlusion item count fits u32")
        .div_ceil(WORKGROUP_SIZE);
    if workgroups > 0 {
        let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor {
            label: Some("dao_creature_occlusion"),
            timestamp_writes: None,
        });
        pass.set_pipeline(compute_pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.dispatch_workgroups(workgroups, 1, 1);
    }

    let needed_words = extracted.creatures.len();
    let copy_bytes = (needed_words * size_of::<u32>()) as u64;
    let PreparedOcclusionBuffers {
        ref mut free_slots,
        ref mut in_flight,
        ref mut pending_copy,
        ..
    } = *prepared;
    if copy_bytes > 0
        && let Some(mut slot) = acquire_staging_slot(free_slots, in_flight, ctx.render_device(), needed_words)
    {
        ctx.command_encoder()
            .copy_buffer_to_buffer(&results_buffer, 0, &slot.buffer, 0, copy_bytes);
        slot.creatures.clear();
        slot.creatures.extend_from_slice(&extracted.creatures);
        *pending_copy = Some(PendingOcclusionCopy {
            slot,
            copy_bytes,
            camera: meta.main_camera,
            frame: meta.frame,
        });
    }
}

fn map_creature_occlusion_readback(mut prepared: ResMut<PreparedOcclusionBuffers>, inbox: Res<SharedOcclusionInbox>) {
    let Some(pending) = prepared.pending_copy.take() else {
        return;
    };
    let StagingSlot {
        buffer,
        capacity_words,
        creatures,
    } = pending.slot;
    let mapped_buffer = buffer.clone();
    let copy_bytes = pending.copy_bytes;
    let queue = inbox.queue.clone();
    buffer.slice(..copy_bytes).map_async(MapMode::Read, move |result| {
        let Ok(()) = result else {
            if let Ok(mut guard) = queue.lock() {
                guard.returned_slots.push(StagingSlot {
                    buffer: mapped_buffer,
                    capacity_words,
                    creatures,
                });
            }
            return;
        };
        let words: Vec<u32> = {
            let Ok(mapped) = mapped_buffer.slice(..copy_bytes).get_mapped_range() else {
                mapped_buffer.unmap();
                if let Ok(mut guard) = queue.lock() {
                    guard.returned_slots.push(StagingSlot {
                        buffer: mapped_buffer,
                        capacity_words,
                        creatures,
                    });
                }
                return;
            };
            mapped
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_ne_bytes)
                .collect()
        };
        mapped_buffer.unmap();
        let snapshot = build_occlusion_snapshot(pending.camera, pending.frame, &creatures, &words);
        if let Ok(mut guard) = queue.lock() {
            publish_newer(&mut guard.latest_snapshot, snapshot);
            guard.returned_slots.push(StagingSlot {
                buffer: mapped_buffer,
                capacity_words,
                creatures,
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn rust_and_wgsl_occlusion_struct_layouts_match() {
        let shader = include_str!("shaders/dao_occlusion_compute.wgsl");
        let module = naga::front::wgsl::parse_str(shader).unwrap();
        let check = |name: &str, expected_size: usize, expected_fields: &[(&str, u32)]| {
            let (_, ty) = module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some(name))
                .unwrap();
            let naga::TypeInner::Struct { members, span } = &ty.inner else {
                panic!("{name} must be a struct");
            };
            assert_eq!(*span as usize, expected_size);
            assert_eq!(
                members
                    .iter()
                    .map(|m| (m.name.as_deref().unwrap(), m.offset))
                    .collect::<Vec<_>>(),
                expected_fields
            );
        };

        check(
            "OcclusionView",
            304,
            &[
                ("clip_from_world", 0),
                ("view_from_world", 64),
                ("clip_from_view", 128),
                ("frustum", 192),
                ("counts", 288),
            ],
        );
        check(
            "OcclusionItem",
            112,
            &[
                ("world_from_local", 0),
                ("aabb_center", 64),
                ("aabb_half_extents", 80),
                ("slot_and_flags", 96),
            ],
        );

        assert_eq!(size_of::<OcclusionViewUniform>(), 304);
        assert_eq!(offset_of!(OcclusionViewUniform, frustum), 192);
        assert_eq!(offset_of!(OcclusionViewUniform, counts), 288);
        assert_eq!(OcclusionViewUniform::min_size().get(), 304);

        assert_eq!(size_of::<GpuOcclusionItem>(), 112);
        assert_eq!(offset_of!(GpuOcclusionItem, aabb_center), 64);
        assert_eq!(offset_of!(GpuOcclusionItem, aabb_half_extents), 80);
        assert_eq!(offset_of!(GpuOcclusionItem, slot_and_flags), 96);
        assert_eq!(GpuOcclusionItem::min_size().get(), 112);
    }

    #[test]
    fn frame_tagged_occlusion_enforces_camera_match_and_lag_window() {
        let mut world = World::new();
        let cam_a = world.spawn_empty().id();
        let cam_b = world.spawn_empty().id();
        let creature = world.spawn_empty().id();
        let newcomer = world.spawn_empty().id();

        let vis = CreatureGpuVisibility {
            model_visible: false,
            ring_visible: Some(true),
        };
        let mut creatures = EntityHashMap::default();
        creatures.insert(creature, vis);

        let mut occ = CreatureOcclusion {
            current_frame: 10,
            active_camera: Some(cam_a),
            latest: Some(CreatureOcclusionSnapshot {
                camera: cam_a,
                frame: 9,
                creatures,
            }),
        };

        assert_eq!(occ.visibility_for(creature), Some(vis));
        assert_eq!(occ.visibility_for(newcomer), None);

        // Within MAX_OCCLUSION_LAG_FRAMES remains valid; past it expires cleanly.
        occ.current_frame = 9 + MAX_OCCLUSION_LAG_FRAMES;
        assert_eq!(occ.visibility_for(creature), Some(vis));
        occ.current_frame = 10 + MAX_OCCLUSION_LAG_FRAMES;
        assert_eq!(occ.visibility_for(creature), None);

        // Camera mismatch or Hi-Z disabled (`active_camera = None`) falls back cleanly.
        occ.current_frame = 10;
        occ.active_camera = Some(cam_b);
        assert_eq!(occ.visibility_for(creature), None);
        occ.active_camera = None;
        assert_eq!(occ.visibility_for(creature), None);
    }

    #[test]
    fn model_occlusion_bounds_include_local_origin_while_ring_bounds_stay_tight() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let airborne = Aabb {
            center: Vec3::new(0.0, 0.0, 6.0).into(),
            half_extents: Vec3::new(1.0, 1.0, 1.0).into(),
        };
        let mesh = world
            .spawn((ViewVisibility::VISIBLE, GlobalTransform::IDENTITY, airborne))
            .id();
        let ring = world
            .spawn((ViewVisibility::VISIBLE, GlobalTransform::IDENTITY, airborne))
            .id();

        let items = world
            .run_system_once(
                move |views: Query<&ViewVisibility>,
                      bounds: Query<(&GlobalTransform, Option<&Aabb>, Has<NoFrustumCulling>)>| {
                    let mut items = Vec::new();
                    let mut initial_bits = 0;
                    push_entity_item(
                        mesh,
                        0,
                        MODEL_VISIBLE_BIT,
                        &views,
                        &bounds,
                        &mut items,
                        &mut initial_bits,
                    );
                    push_entity_item(
                        ring,
                        0,
                        RING_VISIBLE_BIT,
                        &views,
                        &bounds,
                        &mut items,
                        &mut initial_bits,
                    );
                    items
                },
            )
            .unwrap();

        assert_eq!(items.len(), 2);
        // Model bounds expanded to cover local origin (z from 0.0 to 7.0 -> center 3.5, half 3.5).
        assert_eq!(items[0].aabb_center.truncate(), Vec3::new(0.0, 0.0, 3.5));
        assert_eq!(items[0].aabb_half_extents.truncate(), Vec3::new(1.0, 1.0, 3.5));
        // Ring bounds remain untouched.
        assert_eq!(items[1].aabb_center.truncate(), Vec3::new(0.0, 0.0, 6.0));
        assert_eq!(items[1].aabb_half_extents.truncate(), Vec3::new(1.0, 1.0, 1.0));
    }

    /// End-to-end GPU regression test for #637 (`bevyengine/bevy#26239` + `#26170` + `01e663c5e`):
    /// on a 32:9 target (`512x144`, 1/10th scale of `5120x1440`) with a centered 16:9 pillarbox
    /// viewport (`x = 128, w = 256, h = 144`), a close occluder on the left half of the viewport
    /// must NOT shift into the right half of `ViewDepthPyramid` and falsely cull a farther mesh
    /// on the right half — verified with both `Msaa::Off` and `Msaa::Sample4`.
    #[test]
    fn gpu_occlusion_culling_does_not_falsely_cull_across_ultrawide_pillarbox_viewport() {
        use bevy::camera::{RenderTarget, Viewport};
        use bevy::core_pipeline::mip_generation::experimental::depth::DownsampleDepthPipelines;
        use bevy::core_pipeline::prepass::DepthPrepass;
        use bevy::render::gpu_readback::{Readback, ReadbackComplete};
        use bevy::render::occlusion_culling::OcclusionCulling;
        use bevy::render::render_resource::{TextureFormat, TextureUsages};
        use bevy::render::view::Tonemapping;

        for msaa in [Msaa::Off, Msaa::Sample4] {
            let Some(mut app) = crate::render::test_gpu::app() else {
                return;
            };
            app.finish();
            app.cleanup();

            let (width, height) = (512u32, 144u32);
            let mut target_image = Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
            target_image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            let target_handle = app.world_mut().resource_mut::<Assets<Image>>().add(target_image);

            let quad = app
                .world_mut()
                .resource_mut::<Assets<Mesh>>()
                .add(Cuboid::new(1.2, 1.2, 0.2));
            let red = app
                .world_mut()
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.0, 0.0),
                    unlit: true,
                    ..default()
                });
            let green = app
                .world_mut()
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial {
                    base_color: Color::srgb(0.0, 1.0, 0.0),
                    unlit: true,
                    ..default()
                });

            // Close red occluder on the left half of the 16:9 viewport, farther green mesh on the right half.
            app.world_mut().spawn((
                Mesh3d(quad.clone()),
                MeshMaterial3d(red),
                Transform::from_xyz(-0.9, 0.0, -3.0),
            ));
            app.world_mut().spawn((
                Mesh3d(quad),
                MeshMaterial3d(green),
                Transform::from_xyz(3.0, 0.0, -10.0),
            ));
            app.world_mut().spawn((
                Camera3d::default(),
                Camera {
                    viewport: Some(Viewport {
                        physical_position: UVec2::new(128, 0),
                        physical_size: UVec2::new(256, 144),
                        ..default()
                    }),
                    clear_color: ClearColorConfig::Custom(Color::BLACK),
                    ..default()
                },
                RenderTarget::Image(target_handle.clone().into()),
                Tonemapping::None,
                Projection::Perspective(PerspectiveProjection {
                    aspect_ratio: 256.0 / 144.0,
                    ..default()
                }),
                Transform::from_xyz(0.0, 0.0, 0.0).looking_at(Vec3::NEG_Z, Vec3::Y),
                DepthPrepass,
                OcclusionCulling,
                msaa,
            ));

            // Wait for Bevy's downsample-depth + PBR pipelines to finish compiling asynchronously.
            crate::render::test_gpu::warm_up(&mut app, |app| {
                let render = app.sub_app(RenderApp).world();
                let cache = render.resource::<PipelineCache>();
                let Some(dp) = render.get_resource::<DownsampleDepthPipelines>() else {
                    return false;
                };
                let (first, second) = if msaa == Msaa::Off {
                    (dp.first.pipeline_id, dp.second.pipeline_id)
                } else {
                    (dp.first_multisample.pipeline_id, dp.second_multisample.pipeline_id)
                };
                first.is_some_and(|id| cache.get_compute_pipeline(id).is_some())
                    && second.is_some_and(|id| cache.get_compute_pipeline(id).is_some())
                    && cache.waiting_pipelines().next().is_none()
            });
            // Run several frames so early (previous-frame Hi-Z) and late (current-frame Hi-Z) occlusion
            // culling passes execute against the populated `ViewDepthPyramid`.
            for _ in 0..4 {
                app.update();
            }

            let (tx, rx) = std::sync::mpsc::channel();
            let request = app
                .world_mut()
                .spawn(Readback::texture(target_handle))
                .observe(move |event: On<ReadbackComplete>| {
                    tx.send(event.data.clone()).unwrap();
                })
                .id();
            app.update();
            crate::render::test_gpu::wait_for_gpu(&app);
            app.world_mut().entity_mut(request).remove::<Readback>();
            app.update();
            let raw = rx.try_recv().expect("pillarbox occlusion readback");

            let mut red_px = 0u32;
            let mut green_px = 0u32;
            for y in 0..height as usize {
                for x in 128..384 {
                    let idx = (y * width as usize + x) * 4;
                    let p = &raw[idx..idx + 4];
                    if p[0] > 180 && p[1] < 40 {
                        red_px += 1;
                    }
                    if p[1] > 180 && p[0] < 40 {
                        green_px += 1;
                    }
                }
            }
            assert!(
                red_px > 50,
                "expected left red occluder visible ({msaa:?}), got {red_px} px"
            );
            assert!(
                green_px > 50,
                "right green mesh was falsely occlusion-culled across ultrawide pillarbox ({msaa:?}): got {green_px} px"
            );
        }
    }
}
