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
    active: Option<ExtractedCameraBatch>,
}

struct ExtractedCameraBatch {
    render_camera: Entity,
    main_camera: Entity,
    frame: u64,
    frustum: [Vec4; 6],
    creatures: Vec<ExtractedCreatureSlot>,
    items: Vec<GpuOcclusionItem>,
}

struct StagingSlot {
    buffer: Buffer,
    capacity_words: usize,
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
    creatures: Vec<ExtractedCreatureSlot>,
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

fn active_hiz_game_camera<'a>(cameras: impl IntoIterator<Item = (Entity, &'a Camera, bool, bool)>) -> Option<Entity> {
    cameras
        .into_iter()
        .filter(|(_, camera, occlusion, prepass)| camera.is_active && *occlusion && *prepass)
        .max_by_key(|(_, camera, _, _)| camera.order)
        .map(|(entity, ..)| entity)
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
        && occlusion
            .latest
            .as_ref()
            .is_none_or(|prev| snapshot.frame >= prev.frame)
    {
        occlusion.latest = Some(snapshot);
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
    let center = Vec3::from(aabb.center);
    let half_extents = Vec3::from(aabb.half_extents);
    if !center.is_finite() || !half_extents.is_finite() {
        *initial_bits |= bit_mask;
        return;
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
    let Some((render_camera, main_camera, _, frustum, _, _)) = cameras
        .iter()
        .filter(|(_, _, camera, _, occlusion, prepass)| camera.is_active && *occlusion && *prepass)
        .max_by_key(|(_, _, camera, _, _, _)| camera.order)
    else {
        extracted.active = None;
        return;
    };

    let frame = inbox.extracted_frame.fetch_add(1, Ordering::AcqRel) + 1;
    let frustum = frustum.map_or([Vec4::ZERO; 6], |f| f.half_spaces.map(|h| h.normal_d()));

    let mut slots = Vec::new();
    let mut items = Vec::new();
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
                &mut items,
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
                &mut items,
                &mut initial_bits,
            );
            for descendant in children.iter_descendants(effect) {
                push_entity_item(
                    descendant,
                    slot,
                    RING_VISIBLE_BIT,
                    &views,
                    &bounds,
                    &mut items,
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

    extracted.active = Some(ExtractedCameraBatch {
        render_camera,
        main_camera,
        frame,
        frustum,
        creatures: slots,
        items,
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

    let Some(batch) = extracted.active.as_ref() else {
        return;
    };
    let Ok((view, depth_pyramid)) = views.get(batch.render_camera) else {
        return;
    };
    if batch.creatures.is_empty() {
        return;
    }

    // When no candidate mesh passed CPU visibility this frame, publish the deterministic result
    // immediately without spending a GPU dispatch or staging map.
    if batch.items.is_empty() {
        let snapshot = build_occlusion_snapshot(batch.main_camera, batch.frame, &batch.creatures, &[]);
        if let Ok(mut guard) = inbox.queue.lock()
            && guard
                .latest_snapshot
                .as_ref()
                .is_none_or(|prev| snapshot.frame >= prev.frame)
        {
            guard.latest_snapshot = Some(snapshot);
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
        frustum: batch.frustum,
        counts: UVec4::new(
            u32::try_from(batch.items.len()).expect("occlusion item count fits u32"),
            u32::try_from(batch.creatures.len()).expect("creature count fits u32"),
            depth_pyramid.mip_count.max(1),
            0,
        ),
    });
    prepared.view_uniform.write_buffer(&device, &queue);

    prepared.items.set(batch.items.clone());
    prepared.items.write_buffer(&device, &queue);

    prepared.results.clear();
    for slot in &batch.creatures {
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
    Some(StagingSlot { buffer, capacity_words })
}

#[allow(clippy::too_many_arguments)]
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
    let Some(batch) = extracted.active.as_ref() else {
        return;
    };
    if view.entity() != batch.render_camera {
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

    let workgroups = u32::try_from(batch.items.len())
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

    let needed_words = batch.creatures.len();
    let copy_bytes = (needed_words * size_of::<u32>()) as u64;
    let PreparedOcclusionBuffers {
        ref mut free_slots,
        ref mut in_flight,
        ref mut pending_copy,
        ..
    } = *prepared;
    if copy_bytes > 0
        && let Some(slot) = acquire_staging_slot(free_slots, in_flight, ctx.render_device(), needed_words)
    {
        ctx.command_encoder()
            .copy_buffer_to_buffer(&results_buffer, 0, &slot.buffer, 0, copy_bytes);
        *pending_copy = Some(PendingOcclusionCopy {
            slot,
            copy_bytes,
            camera: batch.main_camera,
            frame: batch.frame,
            creatures: batch.creatures.clone(),
        });
    }
}

fn map_creature_occlusion_readback(mut prepared: ResMut<PreparedOcclusionBuffers>, inbox: Res<SharedOcclusionInbox>) {
    let Some(pending) = prepared.pending_copy.take() else {
        return;
    };
    let buffer = pending.slot.buffer.clone();
    let capacity_words = pending.slot.capacity_words;
    let copy_bytes = pending.copy_bytes;
    let queue = inbox.queue.clone();
    pending
        .slot
        .buffer
        .slice(..copy_bytes)
        .map_async(MapMode::Read, move |result| {
            let Ok(()) = result else {
                if let Ok(mut guard) = queue.lock() {
                    guard.returned_slots.push(StagingSlot { buffer, capacity_words });
                }
                return;
            };
            let words: Vec<u32> = {
                let Ok(mapped) = buffer.slice(..copy_bytes).get_mapped_range() else {
                    buffer.unmap();
                    if let Ok(mut guard) = queue.lock() {
                        guard.returned_slots.push(StagingSlot { buffer, capacity_words });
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
            buffer.unmap();
            let snapshot = build_occlusion_snapshot(pending.camera, pending.frame, &pending.creatures, &words);
            if let Ok(mut guard) = queue.lock() {
                if guard
                    .latest_snapshot
                    .as_ref()
                    .is_none_or(|prev| snapshot.frame >= prev.frame)
                {
                    guard.latest_snapshot = Some(snapshot);
                }
                guard.returned_slots.push(StagingSlot { buffer, capacity_words });
            }
        });
}

/// CPU mirror of `shaders/dao_occlusion_compute.wgsl` used by unit tests to verify the reverse-Z
/// frustum and hierarchical depth-pyramid visibility predicate.
#[cfg(test)]
pub(crate) struct CpuDepthPyramid {
    pub mips: Vec<(UVec2, Vec<f32>)>,
}

#[cfg(test)]
impl CpuDepthPyramid {
    pub fn from_mip0(size: UVec2, mip0: Vec<f32>) -> Self {
        assert_eq!(mip0.len(), (size.x * size.y) as usize);
        let mut mips = vec![(size, mip0)];
        while let Some(&(prev_size, ref prev)) = mips.last() {
            if prev_size.x <= 1 && prev_size.y <= 1 {
                break;
            }
            let next_size = UVec2::new((prev_size.x / 2).max(1), (prev_size.y / 2).max(1));
            let mut next = Vec::with_capacity((next_size.x * next_size.y) as usize);
            for y in 0..next_size.y {
                for x in 0..next_size.x {
                    let load = |px: u32, py: u32| -> f32 {
                        let cx = px.min(prev_size.x - 1);
                        let cy = py.min(prev_size.y - 1);
                        prev[(cy * prev_size.x + cx) as usize]
                    };
                    let d00 = load(x * 2, y * 2);
                    let d10 = load(x * 2 + 1, y * 2);
                    let d01 = load(x * 2, y * 2 + 1);
                    let d11 = load(x * 2 + 1, y * 2 + 1);
                    next.push(d00.min(d10).min(d01.min(d11)));
                }
            }
            mips.push((next_size, next));
        }
        Self { mips }
    }

    fn occluder_depth_at(&self, aabb: Vec4, configured_mips: u32) -> f32 {
        let mip0_size = self.mips[0].0.as_vec2();
        let pixel_size = Vec2::new(
            ((aabb.z - aabb.x) * mip0_size.x).max(0.0),
            ((aabb.w - aabb.y) * mip0_size.y).max(0.0),
        );
        let max_span = pixel_size.x.max(pixel_size.y).max(1.0);
        let available = configured_mips.min(self.mips.len() as u32);
        let max_level = (available as i32 - 1).max(0);
        let level = (max_span.log2().ceil() as i32).clamp(0, max_level) as usize;
        let (mip_dims, ref data) = self.mips[level];
        let max_coord = mip_dims.saturating_sub(UVec2::ONE);
        let top_left = (aabb.xy() * mip_dims.as_vec2()).as_uvec2().min(max_coord);
        let right_bottom = (top_left + UVec2::ONE).min(max_coord);
        let load = |c: UVec2| data[(c.y * mip_dims.x + c.x) as usize];
        load(top_left)
            .min(load(UVec2::new(right_bottom.x, top_left.y)))
            .min(load(UVec2::new(top_left.x, right_bottom.y)))
            .min(load(right_bottom))
    }
}

#[cfg(test)]
pub(crate) fn evaluate_item_cpu(
    view: &OcclusionViewUniform,
    item: &GpuOcclusionItem,
    pyramid: &CpuDepthPyramid,
) -> bool {
    let center = item.aabb_center.truncate();
    let half_extents = item.aabb_half_extents.truncate();
    if (item.slot_and_flags.z & FLAG_NO_FRUSTUM_CULLING) == 0 {
        let world_center = item.world_from_local * center.extend(1.0);
        for plane in &view.frustum[..5] {
            if plane.truncate().length_squared() > 0.0 {
                let relative_radius = Vec3::new(
                    plane.truncate().dot(item.world_from_local.x_axis.truncate()),
                    plane.truncate().dot(item.world_from_local.y_axis.truncate()),
                    plane.truncate().dot(item.world_from_local.z_axis.truncate()),
                )
                .abs()
                .dot(half_extents);
                if plane.dot(world_center) + relative_radius <= 0.0 {
                    return false;
                }
            }
        }
    }

    let mut aabb = Vec4::new(1.0e30, 1.0e30, -1.0e30, -1.0e30);
    let mut max_depth_view = -1.0e30f32;
    let mut crosses_near = false;
    let is_ortho = view.clip_from_view.w_axis.w == 1.0;
    let near = view.clip_from_view.w_axis.z;

    for corner in 0..8u32 {
        let signs = Vec3::new(
            if (corner & 1) != 0 { 1.0 } else { -1.0 },
            if (corner & 2) != 0 { 1.0 } else { -1.0 },
            if (corner & 4) != 0 { 1.0 } else { -1.0 },
        );
        let local_pos = center + signs * half_extents;
        let world_pos = (item.world_from_local * local_pos.extend(1.0)).truncate();
        let view_pos = (view.view_from_world * world_pos.extend(1.0)).truncate();
        max_depth_view = max_depth_view.max(view_pos.z);
        if !is_ortho && view_pos.z >= -near {
            crosses_near = true;
        }
        let clip_pos = view.clip_from_world * world_pos.extend(1.0);
        if clip_pos.w > 0.0 {
            let ndc_xy = clip_pos.xy() / clip_pos.w;
            let uv_pos = ndc_xy * Vec2::new(0.5, -0.5) + Vec2::splat(0.5);
            aabb = Vec4::new(
                aabb.x.min(uv_pos.x),
                aabb.y.min(uv_pos.y),
                aabb.z.max(uv_pos.x),
                aabb.w.max(uv_pos.y),
            );
        } else {
            crosses_near = true;
        }
    }

    if crosses_near {
        return true;
    }
    if aabb.z <= 0.0 || aabb.x >= 1.0 || aabb.w <= 0.0 || aabb.y >= 1.0 {
        return false;
    }
    let clamped_aabb = aabb.clamp(Vec4::ZERO, Vec4::ONE);
    if !is_ortho {
        max_depth_view = max_depth_view.min(-near);
    }
    let ndc_depth = view.clip_from_view * Vec4::new(0.0, 0.0, max_depth_view, 1.0);
    let max_depth_ndc = ndc_depth.z / ndc_depth.w;
    let occluder_depth_ndc = pyramid.occluder_depth_at(clamped_aabb, view.counts.z);
    max_depth_ndc >= occluder_depth_ndc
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

    fn perspective_view() -> OcclusionViewUniform {
        use bevy::camera::CameraProjection;

        let projection = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_3,
            aspect_ratio: 1.0,
            near: 0.1,
            far: 1000.0,
            near_clip_plane: Vec4::new(0.0, 0.0, -1.0, -0.1),
        };
        let clip_from_view = projection.get_clip_from_view();
        let cam_transform = Transform::from_xyz(0.0, 2.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y);
        let view_from_world = cam_transform.to_matrix().inverse();
        let clip_from_world = clip_from_view * view_from_world;
        let frustum = projection
            .compute_frustum(&GlobalTransform::from(cam_transform))
            .half_spaces
            .map(|h| h.normal_d());
        OcclusionViewUniform {
            clip_from_world,
            view_from_world,
            clip_from_view,
            frustum,
            counts: UVec4::new(1, 1, 7, 0),
        }
    }

    fn ndc_depth_of(view: &OcclusionViewUniform, world_pos: Vec3) -> f32 {
        let clip = view.clip_from_world * world_pos.extend(1.0);
        clip.z / clip.w
    }

    #[test]
    fn hiz_predicate_culls_behind_wall_and_keeps_visible_ring_near_plane_and_partial_visibility() {
        let view = perspective_view();
        // Wall across the entire view at z = 5.0 (between camera at z = 10 and creature at z = 0).
        let wall_depth = ndc_depth_of(&view, Vec3::new(0.0, 1.0, 5.0));
        let wall_pyramid = CpuDepthPyramid::from_mip0(UVec2::splat(64), vec![wall_depth; 64 * 64]);

        let creature_behind_wall = GpuOcclusionItem {
            world_from_local: Mat4::IDENTITY,
            aabb_center: Vec4::new(0.0, 1.0, 0.0, 0.0),
            aabb_half_extents: Vec4::new(0.5, 1.0, 0.5, 0.0),
            slot_and_flags: UVec4::new(0, MODEL_VISIBLE_BIT, 0, 0),
        };
        assert!(!evaluate_item_cpu(&view, &creature_behind_wall, &wall_pyramid));

        // Open floor / sky behind creature (depth = 0.0): both creature and flat selection ring pass.
        let open_pyramid = CpuDepthPyramid::from_mip0(UVec2::splat(64), vec![0.0; 64 * 64]);
        assert!(evaluate_item_cpu(&view, &creature_behind_wall, &open_pyramid));

        let flat_ring = GpuOcclusionItem {
            world_from_local: Mat4::IDENTITY,
            aabb_center: Vec4::ZERO,
            aabb_half_extents: Vec4::new(0.8, 0.0, 0.8, 0.0),
            slot_and_flags: UVec4::new(0, RING_VISIBLE_BIT, 0, 0),
        };
        assert!(evaluate_item_cpu(&view, &flat_ring, &open_pyramid));
        assert!(!evaluate_item_cpu(&view, &flat_ring, &wall_pyramid));

        // Partial visibility: left half covered by wall, right half open -> conservatively visible.
        let mut half_wall = vec![wall_depth; 64 * 64];
        for y in 0..64 {
            for x in 32..64 {
                half_wall[y * 64 + x] = 0.0;
            }
        }
        let half_pyramid = CpuDepthPyramid::from_mip0(UVec2::splat(64), half_wall);
        assert!(evaluate_item_cpu(&view, &creature_behind_wall, &half_pyramid));

        // OBB straddling the camera near plane is conservatively kept even against a near wall.
        let near_camera_item = GpuOcclusionItem {
            world_from_local: Mat4::from_translation(Vec3::new(0.0, 2.0, 9.95)),
            aabb_center: Vec4::ZERO,
            aabb_half_extents: Vec4::new(0.5, 0.5, 0.5, 0.0),
            slot_and_flags: UVec4::new(0, MODEL_VISIBLE_BIT, 0, 0),
        };
        assert!(evaluate_item_cpu(&view, &near_camera_item, &wall_pyramid));

        // Off-frustum OBB is rejected by the 5-plane frustum test.
        let off_frustum = GpuOcclusionItem {
            world_from_local: Mat4::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            aabb_center: Vec4::ZERO,
            aabb_half_extents: Vec4::new(0.5, 1.0, 0.5, 0.0),
            slot_and_flags: UVec4::new(0, MODEL_VISIBLE_BIT, 0, 0),
        };
        assert!(!evaluate_item_cpu(&view, &off_frustum, &open_pyramid));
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
}
