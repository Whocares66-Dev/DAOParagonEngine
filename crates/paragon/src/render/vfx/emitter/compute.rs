//! Opt-in sprite compute. Core owns births, slot order, and gameplay-dependent motion. The renderer
//! keeps ordinary billboard motion in GPU buffers and expands sprites into Bevy's packed mesh format.

use super::{ATTRIBUTE_VFX_BINORMAL, ATTRIBUTE_VFX_FRAME};
use crate::render::vfx::emitter::EmitterSim;
use crate::vector::{ToCore, ToGlam};
use bevy::asset::embedded_asset;
use bevy::camera::primitives::Aabb;
use bevy::mesh::{Indices, MeshVertexBufferLayout};
use bevy::prelude::*;
use bevy::render::mesh::{RenderMesh, allocator::MeshAllocator};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{binding_types::*, *};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use paragon_core::rendering::emitter::{
    blueprint::Emitter,
    fade::{DistanceFade, EmitterBounds, EmitterBox},
    fill::{LEAST_BOX_PAD, MOST_QUADS_A_DRAW, QuadBudget, evaluate_age_map},
    particle::{Particle, life_share},
    sim::{Frame, update_runs},
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const QUAD_LIMIT: usize = MOST_QUADS_A_DRAW as usize;
const VERTICES_PER_QUAD: u32 = 4;
const WORKGROUP_SIZE: u32 = 64;
const SEED_PARTICLE: u32 = u32::MAX;

// Bevy orders these attributes by ID and packs them without padding between attributes.
const ATTRIBUTES: [(bevy::mesh::MeshVertexAttribute, u64); 7] = [
    (Mesh::ATTRIBUTE_POSITION, 0),
    (Mesh::ATTRIBUTE_NORMAL, 12),
    (Mesh::ATTRIBUTE_UV_0, 24),
    (Mesh::ATTRIBUTE_TANGENT, 32),
    (Mesh::ATTRIBUTE_COLOR, 48),
    (ATTRIBUTE_VFX_FRAME, 64),
    (ATTRIBUTE_VFX_BINORMAL, 72),
];

#[repr(C)]
struct BillboardVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    tangent: [f32; 4],
    color: [f32; 4],
    frame: [f32; 2],
    binormal: [f32; 3],
}

const STRIDE: u64 = size_of::<BillboardVertex>() as u64;

#[derive(Clone, Copy, Default, ShaderType)]
struct GpuParticle {
    position_age: Vec4,
    velocity: Vec4,
    spin_frame: Vec4,
}

impl From<&Particle> for GpuParticle {
    fn from(p: &Particle) -> Self {
        Self {
            position_age: p.position.glam().extend(p.age),
            velocity: p.velocity.glam().extend(0.0),
            spin_frame: Vec4::new(p.angle, p.spin, p.frame, 0.0),
        }
    }
}

#[derive(Clone, Copy, Default, ShaderType)]
struct GpuInput {
    seed: GpuParticle,
    // Source slot, or SEED_PARTICLE for births and CPU-driven motion.
    source: UVec4,
    // XYZ are the CPU axes. W holds half width, half height, and alternate weight.
    across: Vec4,
    along: Vec4,
    normal: Vec4,
    color: Vec4,
}

#[derive(Clone, Copy, Default, ShaderType)]
struct GpuFrame {
    // Particle count, drawn quads, mesh quads, previous state available.
    counts: UVec4,
    // Time step, directional acceleration, gravity multiplier, spin acceleration.
    motion: Vec4,
    // World acceleration and flipbook delta.
    world_frame: Vec4,
    camera_across: Vec4,
    camera_along: Vec4,
    camera_normal: Vec4,
}

impl GpuFrame {
    fn new(emitter: &Emitter, sim: &EmitterSim, frame: &Frame) -> Self {
        let live = sim.live();
        let acceleration = if emitter.object_space_acceleration {
            frame.orientation.rotate(live.world_acceleration)
        } else {
            live.world_acceleration
        };
        let flipbook = if emitter.flipbook_type == 0 {
            0.0
        } else {
            emitter.flipbook_frames_per_second * frame.step
                / emitter.flipbook_rows.wrapping_mul(emitter.flipbook_columns) as f32
        };
        Self {
            motion: Vec4::new(frame.step, live.acceleration, live.gravity, live.spin_acceleration),
            world_frame: acceleration.glam().extend(flipbook),
            camera_across: (-frame.eye.up).glam().extend(0.0),
            camera_along: frame.eye.right.glam().extend(0.0),
            camera_normal: (-frame.eye.forward).glam().extend(0.0),
            ..default()
        }
    }
}

#[derive(Clone, Copy)]
struct Slot {
    source: u32,
    age: f32,
    inv_life: f32,
}

/// Keep the same swap-removal order as core's sprite update. Births occupy the new tail.
fn advance_slots(slots: &mut Vec<Slot>, dt: f32) {
    let mut i = 0;
    while let Some(slot) = slots.get_mut(i) {
        if slot.age >= 0.0 {
            slot.age += dt;
        }
        if slot.age < 0.0 || (slot.inv_life >= 0.0 && slot.age * slot.inv_life >= 1.0) {
            slots.swap_remove(i);
        } else {
            i += 1;
        }
    }
}

#[derive(Default)]
struct EmitterState {
    slots: Vec<Slot>,
    fade: DistanceFade,
    bounds: EmitterBounds,
}

struct Update {
    mesh: AssetId<Mesh>,
    frame: GpuFrame,
    inputs: Vec<GpuInput>,
}

#[derive(Resource, Default, Clone)]
struct Ready(Arc<AtomicBool>);

#[derive(Resource, Default)]
pub(crate) struct GpuVfx {
    ready: Ready,
    emitters: HashMap<AssetId<Mesh>, EmitterState>,
    updates: Vec<Update>,
}

fn enabled(value: Option<&std::ffi::OsStr>) -> bool {
    value == Some(std::ffi::OsStr::new("1"))
}

impl GpuVfx {
    pub(crate) fn begin_frame(&mut self, meshes: &Assets<Mesh>) -> bool {
        self.updates.clear();
        let ready = self.ready.0.load(Ordering::Acquire);
        self.emitters.retain(|mesh, _| ready && meshes.contains(*mesh));
        ready
    }

    /// Core continues to supply the lifetime, visibility, and render attributes. The shader
    /// integrates camera-facing sprites whose movement can be reproduced without scene queries.
    pub(crate) fn draw(
        &mut self,
        sim: &EmitterSim,
        emitter: &Emitter,
        frame: &Frame,
        lod_reach: f32,
        tangents: bool,
        target: (&mut Assets<Mesh>, &mut QuadBudget),
    ) -> Option<Aabb> {
        let (meshes, budget) = target;
        let mesh_id = sim.mesh.id();
        let state = self.emitters.entry(mesh_id).or_default();
        let particles = sim.particles();
        let updating = update_runs(emitter.update_only_when_visible, frame.seen, frame.opacity);
        let step_on_gpu = updating
            && frame.step.is_finite()
            && frame.step >= 0.0
            && emitter.orientation_behavior == 0
            && !emitter.is_physics_emitter
            && (emitter.particle_inheritance == 0 || emitter.inherit_velocity_instead_of_pos)
            && frame.target.is_none()
            && sim.live().movement_spread == [0.0; 2];
        if step_on_gpu {
            advance_slots(&mut state.slots, frame.step);
        } else {
            state.slots.clear();
        }

        let splats = sim
            .splats()
            .iter()
            .flat_map(|splat| splat.vertices.iter().map(|&(position, _)| position));
        let splat_bounds = splats.fold(state.bounds.splats, EmitterBox::grown);
        if splat_bounds != state.bounds.splats {
            state.bounds.splats = splat_bounds;
            state.bounds.bounds = splat_bounds;
            state.bounds.boxed = true;
        }
        state
            .bounds
            .update_emitters(&mut state.fade, frame.real_seconds, frame.eye.at, lod_reach);
        let fills = frame.opacity > 0.0 && (!updating || frame.emit) && !particles.is_empty();
        let granted = if fills {
            budget
                .allocate(usize::from(tangents), particles.len() as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let shown = if !state.fade.hidden && (frame.seen || !emitter.update_only_when_visible) {
            granted
        } else {
            0
        };

        let mut gpu_frame = GpuFrame::new(emitter, sim, frame);
        gpu_frame.counts.x = particles.len() as u32;
        gpu_frame.counts.y = shown;
        if shown > 0 {
            gpu_frame.counts.z = mesh_room(meshes, mesh_id, shown)?;
        }

        let live = sim.live();
        let opacity = frame.opacity * state.fade.amount;
        let scale = if tangents { 1.0 } else { frame.scale * frame.scale };
        let mut sort_bounds = EmitterBox::EMPTY;
        let mut fade_bounds = state.bounds.splats;
        let mut pad = LEAST_BOX_PAD;
        let fade_scale = if tangents { 1.0 } else { frame.scale };
        let color_multiplier = Vec4::from_array(live.colour);
        let mut inputs = Vec::with_capacity(particles.len());
        for (index, p) in particles.iter().enumerate() {
            let source = state
                .slots
                .get(index)
                .filter(|old| old.age == p.age && old.inv_life == p.inv_life);
            let mut input = GpuInput {
                seed: p.into(),
                source: UVec4::splat(source.map_or(SEED_PARTICLE, |slot| slot.source)),
                ..default()
            };
            if index < granted as usize {
                let (color, x, y) = evaluate_age_map(&emitter.age_map, life_share(p));
                let (x, y) = (x * live.scale_x * p.size, y * live.scale_y * p.size);
                fade_bounds = fade_bounds.grown(p.position);
                let (fade_x, fade_y) = (x * fade_scale, y * fade_scale);
                let larger = if fade_y < fade_x { fade_x } else { fade_y };
                if larger.partial_cmp(&pad) != Some(std::cmp::Ordering::Less) {
                    pad = larger;
                }
                input.across = p.axes.a.glam().extend(x * scale);
                input.along = p.axes.b.glam().extend(y * scale);
                input.normal = p.axes.normal.glam().extend(f32::from(tangents));
                input.color = Vec4::from_array(color) * color_multiplier;
                input.color.w *= opacity;
                input.color = input.color.clamp(Vec4::ZERO, Vec4::ONE);

                // Component-wise extents of an oriented rectangle, without building its vertices.
                let extent = (p.axes.a * (x * scale)).glam().abs() + (p.axes.b * (y * scale)).glam().abs();
                let center = p.position.glam();
                sort_bounds = sort_bounds
                    .grown((center - extent).core())
                    .grown((center + extent).core());
            }
            inputs.push(input);
        }
        if fills {
            state.bounds.bounds = fade_bounds.padded(pad);
            state.bounds.boxed = true;
        }
        state.slots.clear();
        state.slots.extend(particles.iter().enumerate().map(|(i, p)| Slot {
            source: i as u32,
            age: p.age,
            inv_life: p.inv_life,
        }));
        if !inputs.is_empty() {
            self.updates.push(Update {
                mesh: mesh_id,
                frame: gpu_frame,
                inputs,
            });
        }
        (shown > 0).then(|| Aabb::from_min_max(sort_bounds.min.glam(), sort_bounds.max.glam()))
    }
}

fn mesh_room(meshes: &mut Assets<Mesh>, id: AssetId<Mesh>, requested: u32) -> Option<u32> {
    let capacity = meshes.get(id)?.count_vertices() as u32 / VERTICES_PER_QUAD;
    if requested <= capacity {
        return Some(capacity);
    }
    let capacity = requested.next_power_of_two();
    let count = (capacity * VERTICES_PER_QUAD) as usize;
    // Bevy needs a static mesh asset to allocate vertex and index slices. The compute copy
    // replaces its zero vertices before drawing, including on the frame the allocation grows.
    let mut mesh = meshes.get_mut(id)?;
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0; 3]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0; 3]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0; 2]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[0.0; 4]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0; 4]; count]);
    mesh.insert_attribute(ATTRIBUTE_VFX_FRAME, vec![[0.0; 2]; count]);
    mesh.insert_attribute(ATTRIBUTE_VFX_BINORMAL, vec![[0.0; 3]; count]);
    mesh.insert_indices(Indices::U32(
        (0..capacity)
            .flat_map(|q| [0, 1, 2, 2, 3, 0].map(|corner| q * VERTICES_PER_QUAD + corner))
            .collect(),
    ));
    Some(capacity)
}

pub struct VfxComputePlugin;

fn shader_path() -> bevy::asset::AssetPath<'static> {
    bevy::asset::AssetPath::from(bevy::asset::embedded_path!("../../shaders/dao_vfx_compute.wgsl"))
        .with_source("embedded")
}

pub fn register_compute_assets(app: &mut App) {
    embedded_asset!(app, "../../shaders/dao_vfx_compute.wgsl");
}

impl Plugin for VfxComputePlugin {
    fn build(&self, app: &mut App) {
        if app
            .world()
            .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        {
            register_compute_assets(app);
        }
        if !enabled(std::env::var_os("PARAGON_GPU_VFX").as_deref()) {
            return;
        }
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        let ready = Ready::default();
        render
            .insert_resource(ready.clone())
            .init_resource::<RenderVfx>()
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(ExtractSchedule, extract_updates)
            .add_systems(Render, dispatch.in_set(RenderSystems::PrepareResources));
        app.insert_resource(GpuVfx { ready, ..default() });
    }
}

#[derive(Resource)]
struct Pipelines {
    layout: BindGroupLayoutDescriptor,
    step: CachedComputePipelineId,
    expand: CachedComputePipelineId,
}

fn init_pipelines(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "vfx compute layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<GpuFrame>(false),
                storage_buffer_read_only::<Vec<GpuInput>>(false),
                storage_buffer_read_only::<Vec<GpuParticle>>(false),
                storage_buffer::<Vec<GpuParticle>>(false),
                storage_buffer::<Vec<f32>>(false),
            ),
        ),
    );
    let shader = assets.load(shader_path());
    let pipeline = |entry: &'static str| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            entry_point: Some(entry.into()),
            ..default()
        })
    };
    let step = pipeline("vfx_step_particles");
    let expand = pipeline("vfx_expand_billboards");
    commands.insert_resource(Pipelines { layout, step, expand });
}

#[derive(Resource, Default)]
struct RenderVfx {
    updates: Vec<Update>,
    emitters: HashMap<AssetId<Mesh>, GpuEmitter>,
}

fn extract_updates(mut main: ResMut<MainWorld>, mut gpu: ResMut<RenderVfx>) {
    let mut frames = main.resource_mut::<GpuVfx>();
    gpu.emitters.retain(|mesh, _| frames.emitters.contains_key(mesh));
    gpu.updates.clear();
    std::mem::swap(&mut gpu.updates, &mut frames.updates);
}

struct GpuEmitter {
    frame: UniformBuffer<GpuFrame>,
    inputs: StorageBuffer<Vec<GpuInput>>,
    vertices: Buffer,
    groups: [BindGroup; 2],
    next: usize,
    initialized: bool,
}

impl GpuEmitter {
    fn new(layout: &BindGroupLayout, device: &RenderDevice, queue: &RenderQueue) -> Self {
        let mut frame = UniformBuffer::from(GpuFrame::default());
        frame.write_buffer(device, queue);
        let mut inputs = StorageBuffer::from(vec![GpuInput::default(); QUAD_LIMIT]);
        inputs.write_buffer(device, queue);
        let particles: [Buffer; 2] = std::array::from_fn(|_| {
            device.create_buffer(&BufferDescriptor {
                label: Some("vfx persistent particles"),
                size: QUAD_LIMIT as u64 * GpuParticle::min_size().get(),
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        });
        let vertices = device.create_buffer(&BufferDescriptor {
            label: Some("vfx packed vertices"),
            size: QUAD_LIMIT as u64 * u64::from(VERTICES_PER_QUAD) * STRIDE,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let groups = std::array::from_fn(|i| {
            device.create_bind_group(
                "vfx compute buffers",
                layout,
                &BindGroupEntries::sequential((
                    frame.binding().unwrap(),
                    inputs.binding().unwrap(),
                    particles[1 - i].as_entire_binding(),
                    particles[i].as_entire_binding(),
                    vertices.as_entire_binding(),
                )),
            )
        });
        Self {
            frame,
            inputs,
            vertices,
            groups,
            next: 0,
            initialized: false,
        }
    }

    fn encode(
        &mut self,
        update: &mut Update,
        pipelines: [&ComputePipeline; 2],
        device: &RenderDevice,
        queue: &RenderQueue,
        encoder: &mut CommandEncoder,
    ) {
        let [step, expand] = pipelines;
        update.frame.counts.w = u32::from(self.initialized);
        self.frame.set(update.frame);
        self.frame.write_buffer(device, queue);
        self.inputs.set(std::mem::take(&mut update.inputs));
        self.inputs.write_buffer(device, queue);
        let groups = &self.groups[self.next];
        for (pipeline, count) in [(step, update.frame.counts.x), (expand, update.frame.counts.z)] {
            if count == 0 {
                continue;
            }
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, groups, &[]);
            pass.dispatch_workgroups(count.div_ceil(WORKGROUP_SIZE), 1, 1);
        }
        self.next = 1 - self.next;
        self.initialized = true;
    }
}

fn copy_region(layout: &MeshVertexBufferLayout, vertex_count: u32, slice: Range<u32>) -> Option<(u64, u64)> {
    let layout_matches = layout.layout().array_stride == STRIDE
        && layout.attribute_ids().len() == ATTRIBUTES.len()
        && layout.layout().attributes.len() == ATTRIBUTES.len()
        && ATTRIBUTES
            .iter()
            .zip(layout.attribute_ids().iter().zip(&layout.layout().attributes))
            .all(|(&(attribute, offset), (&id, actual))| {
                id == attribute.id && actual.format == attribute.format && actual.offset == offset
            });
    (layout_matches && vertex_count > 0 && slice.len() >= vertex_count as usize)
        .then(|| (u64::from(slice.start) * STRIDE, u64::from(vertex_count) * STRIDE))
}

fn dispatch(
    mut gpu: ResMut<RenderVfx>,
    ready: Res<Ready>,
    pipelines: Res<Pipelines>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
) {
    let cached = (
        cache.get_compute_pipeline(pipelines.step),
        cache.get_compute_pipeline(pipelines.expand),
    );
    ready
        .0
        .store(cached.0.is_some() && cached.1.is_some(), Ordering::Release);
    let (Some(step), Some(expand)) = cached else { return };
    let RenderVfx { updates, emitters } = &mut *gpu;
    if updates.is_empty() {
        return;
    }
    let layout = cache.get_bind_group_layout(&pipelines.layout);
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("vfx compute and mesh copies"),
    });
    for mut update in updates.drain(..) {
        let emitter = emitters
            .entry(update.mesh)
            .or_insert_with(|| GpuEmitter::new(&layout, &device, &queue));
        emitter.encode(&mut update, [step, expand], &device, &queue, &mut encoder);
        let vertices = update.frame.counts.z * VERTICES_PER_QUAD;
        if let Some(mesh) = meshes.get(update.mesh)
            && mesh.vertex_count == vertices
            && let Some(slice) = allocator.mesh_vertex_slice(&update.mesh)
            && slice.buffer.usage().contains(BufferUsages::COPY_DST)
            && let Some((offset, size)) = copy_region(&mesh.layout.0, vertices, slice.range)
        {
            encoder.copy_buffer_to_buffer(&emitter.vertices, 0, slice.buffer, offset, size);
        }
    }
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry};
    use bevy::mesh::MeshVertexBufferLayouts;
    use std::ffi::OsStr;
    use std::mem::offset_of;

    fn empty_mesh() -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
    }

    #[test]
    fn compute_is_opt_in_and_registers_the_correct_asset_headlessly() {
        assert!(!enabled(None));
        for value in ["", "0", "true"] {
            assert!(!enabled(Some(OsStr::new(value))));
        }
        assert!(enabled(Some(OsStr::new("1"))));

        let mut app = App::new();
        app.init_resource::<EmbeddedAssetRegistry>()
            .add_plugins(VfxComputePlugin);
        let asset = app
            .world()
            .resource::<EmbeddedAssetRegistry>()
            .remove_asset(shader_path().path())
            .unwrap();
        assert_eq!(asset.value(), include_bytes!("../../shaders/dao_vfx_compute.wgsl"));
        assert!(!app.world().contains_resource::<GpuVfx>());
    }

    #[test]
    fn shader_inputs_match_host_abi() {
        let source = include_str!("../../shaders/dao_vfx_compute.wgsl");
        wgsl_parse::parse_str(source).unwrap();
        let module = naga::front::wgsl::parse_str(source).unwrap();
        let span = |name| match module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some(name))
            .unwrap()
            .1
            .inner
        {
            naga::TypeInner::Struct { span, .. } => u64::from(span),
            _ => panic!("expected shader structure {name}"),
        };
        assert_eq!(span("Particle"), GpuParticle::min_size().get());
        assert_eq!(span("ParticleInput"), GpuInput::min_size().get());
        assert_eq!(span("Frame"), GpuFrame::min_size().get());
        let words = module
            .constants
            .iter()
            .find(|(_, c)| c.name.as_deref() == Some("VERTEX_WORDS"))
            .unwrap()
            .1;
        let naga::Expression::Literal(naga::Literal::U32(count)) = module.global_expressions[words.init] else {
            panic!("expected a literal vertex stride");
        };
        assert_eq!(u64::from(count) * size_of::<f32>() as u64, STRIDE);
    }

    #[test]
    fn packed_bevy_layout_and_copy_region_match_the_shader() {
        let mut meshes = Assets::default();
        let mesh = meshes.add(empty_mesh());
        assert_eq!(mesh_room(&mut meshes, mesh.id(), 3), Some(4));
        assert_eq!(mesh_room(&mut meshes, mesh.id(), 2), Some(4));
        let mesh = meshes.get(&mesh).unwrap();
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
        assert_eq!(mesh.get_vertex_size(), STRIDE);
        assert_eq!(mesh.count_vertices(), 16);
        assert_eq!(
            ATTRIBUTES.map(|(_, offset)| offset as usize),
            [
                offset_of!(BillboardVertex, position),
                offset_of!(BillboardVertex, normal),
                offset_of!(BillboardVertex, uv),
                offset_of!(BillboardVertex, tangent),
                offset_of!(BillboardVertex, color),
                offset_of!(BillboardVertex, frame),
                offset_of!(BillboardVertex, binormal),
            ]
        );
        assert_eq!(copy_region(&layout.0, 16, 32..48), Some((32 * 84, 16 * 84)));
        assert_eq!(copy_region(&layout.0, 16, 32..47), None);
        assert_eq!(copy_region(&layout.0, 0, 32..48), None);
        assert_eq!(
            mesh.indices().unwrap().iter().skip(18).collect::<Vec<_>>(),
            [12, 13, 14, 14, 15, 12]
        );
        let wrong = empty_mesh()
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0; 3]; 16])
            .get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
        assert_eq!(copy_region(&wrong.0, 16, 32..48), None);
    }

    #[test]
    fn gpu_slots_follow_core_swap_removals() {
        let particles = [
            Particle {
                age: 0.75,
                inv_life: 1.0,
                ..default()
            },
            Particle {
                age: 0.25,
                inv_life: 1.0,
                ..default()
            },
            Particle {
                age: 0.8,
                inv_life: 1.0,
                ..default()
            },
            Particle {
                age: 2.0,
                inv_life: -1.0,
                ..default()
            },
        ];
        let mut slots = particles
            .iter()
            .enumerate()
            .map(|(i, p)| Slot {
                source: i as u32,
                age: p.age,
                inv_life: p.inv_life,
            })
            .collect();
        advance_slots(&mut slots, 0.25);
        assert_eq!(
            slots.iter().map(|s| (s.source, s.age)).collect::<Vec<_>>(),
            [(3, 2.25), (1, 0.5)]
        );
    }

    #[test]
    #[ignore = "requires PARAGON_GPU_VFX=1 and a graphics adapter"]
    fn gpu_steps_particles_and_copies_packed_vertices_into_bevy_mesh() {
        use bevy::render::{RenderPlugin, pipelined_rendering::PipelinedRenderingPlugin};
        use bevy::window::ExitCondition;
        use bevy::winit::WinitPlugin;

        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .disable::<WinitPlugin>()
                .disable::<PipelinedRenderingPlugin>()
                .disable::<bevy::audio::AudioPlugin>()
                .disable::<bevy::gilrs::GilrsPlugin>(),
        )
        .add_plugins(VfxComputePlugin);
        assert!(app.world().contains_resource::<GpuVfx>());
        app.finish();
        app.cleanup();

        let mesh = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let mesh = meshes.add(empty_mesh());
            mesh_room(&mut meshes, mesh.id(), 2).unwrap();
            mesh
        };
        for _ in 0..30 {
            app.update();
            if app.world().resource::<GpuVfx>().ready.0.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.world().resource::<GpuVfx>().ready.0.load(Ordering::Acquire));

        let mesh = mesh.id();
        let draw = |app: &mut App, input| {
            let frame = GpuFrame {
                counts: UVec4::new(1, 1, 2, 0),
                motion: Vec4::new(0.25, 0.5, 1.0, 0.25),
                world_frame: Vec4::new(0.5, 0.0, 1.0, 0.125),
                camera_across: Vec4::X,
                camera_along: Vec4::Y,
                camera_normal: Vec4::Z,
            };
            {
                let mut state = app.world_mut().resource_mut::<GpuVfx>();
                state.emitters.entry(mesh).or_default();
                state.updates.push(Update {
                    mesh,
                    frame,
                    inputs: vec![input],
                });
            }
            app.update();
        };
        let mut reference = Particle {
            position: Vec3::new(1.0, 2.0, 3.0).core(),
            velocity: Vec3::new(2.0, -1.0, 0.5).core(),
            age: 0.25,
            spin: 0.5,
            frame: 0.25,
            ..default()
        };
        let mut input = GpuInput {
            seed: (&reference).into(),
            source: UVec4::splat(SEED_PARTICLE),
            across: Vec3::X.extend(2.0),
            along: Vec3::Y.extend(3.0),
            normal: Vec3::Z.extend(1.0),
            color: Vec4::new(0.25, 0.5, 0.75, 1.0),
        };
        draw(&mut app, input);

        // Only the previous GPU particle supplies position, velocity, angle and flipbook frame.
        input.seed = GpuParticle::default();
        input.source = UVec4::ZERO;
        for _ in 0..2 {
            draw(&mut app, input);
            reference.age_by(0.25);
            reference.advance(0.5, Vec3::new(0.5, 0.0, 1.0).core(), 1.0, None, 0.25);
            reference.spin_by(0.25, 0.25);
            reference.frame += 0.125;
            let rotation = Quat::from_rotation_z(reference.angle);
            let across = rotation * Vec3::X;
            let along = rotation * Vec3::Y;

            let render = app.sub_app(RenderApp).world();
            let device = render.resource::<RenderDevice>();
            let queue = render.resource::<RenderQueue>();
            let allocator = render.resource::<MeshAllocator>();
            let slab = allocator.mesh_vertex_slice(&mesh).unwrap();
            let (offset, size) = (u64::from(slab.range.start) * STRIDE, 8 * STRIDE);
            let readback = device.create_buffer(&BufferDescriptor {
                label: None,
                size,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
            encoder.copy_buffer_to_buffer(slab.buffer, offset, &readback, 0, size);
            let submission_index = queue.submit([encoder.finish()]);
            let slice = readback.slice(..);
            let (send, receive) = std::sync::mpsc::channel();
            slice.map_async(MapMode::Read, move |result| send.send(result).unwrap());
            device
                .poll(PollType::Wait {
                    submission_index: Some(submission_index),
                    timeout: None,
                })
                .unwrap();
            receive.recv().unwrap().unwrap();
            let bytes = slice.get_mapped_range().unwrap();
            for (vertex, (u, v)) in
                bytes
                    .as_chunks::<{ STRIDE as usize }>()
                    .0
                    .iter()
                    .zip([(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)])
            {
                let position =
                    reference.position.glam() + across * ((2.0 * v - 1.0) * 2.0) + along * ((2.0 * u - 1.0) * 3.0);
                let expected = position
                    .to_array()
                    .into_iter()
                    .chain(Vec3::Z.to_array())
                    .chain([u, v])
                    .chain(across.extend(1.0).to_array())
                    .chain(input.color.to_array())
                    .chain([reference.frame, 1.0])
                    .chain(along.to_array());
                for (word, expected) in vertex.as_chunks::<4>().0.iter().zip(expected) {
                    assert!((f32::from_ne_bytes(*word) - expected).abs() < 1e-5);
                }
            }
            assert!(bytes[(4 * STRIDE) as usize..].iter().all(|&byte| byte == 0));
        }
    }
}
