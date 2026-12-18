//! Persistent GPU cloth simulation and copies into Bevy's mesh vertex slabs.
use super::{Sheet, Solver};
use crate::render::pre_render::PreRenderEncoder;
use bevy::asset::AssetId;
use bevy::math::Affine3A;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::mesh::RenderMesh;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::render_asset::{ExtractedAssets, RenderAssets};
use bevy::render::render_resource::binding_types::{storage_buffer, storage_buffer_read_only, uniform_buffer};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{ExtractSchedule, GpuResourceAppExt, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use std::ffi::OsStr;
use std::ops::Range;
use std::sync::Arc;

#[cfg(test)]
const WORKGROUP_SIZE: u32 = 64;
const ENTRY_POINTS: [&str; 1] = ["cloth_step"];

#[derive(Clone, Copy, Default, ShaderType)]
#[repr(C, align(16))]
pub(super) struct ClothUniforms {
    counts: UVec4,
    acceleration: Vec4,
    integration: Vec4,
}

#[derive(Clone, Copy, Default, ShaderType)]
#[repr(C, align(16))]
pub(super) struct ClothParticle {
    pos: Vec4,
    prev_pos: Vec4,
    held_pos: Vec4,
}

#[derive(Clone, Copy, Default, ShaderType)]
#[repr(C, align(16))]
pub(super) struct ClothConstraint {
    a: u32,
    b: u32,
    rest_len: f32,
    stiffness: f32,
}

#[derive(Clone, Copy, Default, ShaderType)]
#[repr(C, align(16))]
struct ClothTriangle {
    vertices: UVec4,
}

#[derive(Clone, Copy, Default, ShaderType)]
#[repr(C, align(16))]
struct ClothNormalAccum {
    normal: Vec4,
    adjacency: UVec4,
}

const _: () = {
    assert!(size_of::<ClothUniforms>() == 48);
    assert!(size_of::<ClothParticle>() == 48);
    assert!(size_of::<ClothConstraint>() == 16);
    assert!(size_of::<ClothTriangle>() == 16);
    assert!(size_of::<ClothNormalAccum>() == 32);
};

/// Deterministic first-fit edge coloring: choose the lowest available color for each
/// edge. This is a greedy coloring, not a claim of an optimal chromatic index.
fn color_constraints(constraints: &[ClothConstraint]) -> Vec<Vec<ClothConstraint>> {
    let mut batches: Vec<(HashSet<u32>, Vec<ClothConstraint>)> = Vec::new();
    for &c in constraints {
        let at = batches
            .iter()
            .position(|(used, _)| !used.contains(&c.a) && !used.contains(&c.b));
        let at = at.unwrap_or_else(|| {
            batches.push((HashSet::new(), Vec::new()));
            batches.len() - 1
        });
        let (used, batch) = &mut batches[at];
        used.extend([c.a, c.b]);
        batch.push(c);
    }
    batches.into_iter().map(|(_, batch)| batch).collect()
}

struct Topology {
    particles: Vec<ClothParticle>,
    constraints: Vec<ClothConstraint>,
    batches: Vec<(u32, u32)>,
    triangles: Vec<ClothTriangle>,
    normals: Vec<ClothNormalAccum>,
    adjacency: Vec<UVec4>,
    #[cfg(test)]
    uniforms: ClothUniforms,
    #[cfg(test)]
    steps: u32,
    #[cfg(test)]
    iterations: u32,
}

#[cfg(test)]
type Frame = Topology;

impl Topology {
    #[cfg(test)]
    fn new(sheet: &Sheet, solver: &Solver, wind: Vec3, steps: u32) -> Self {
        Self {
            uniforms: ClothUniforms::new(sheet.places.len() as u32, solver, wind),
            steps,
            iterations: solver.iterations,
            ..Self::from_sheet(sheet, solver)
        }
    }

    fn from_sheet(sheet: &Sheet, solver: &Solver) -> Self {
        let mut constraints =
            Vec::with_capacity(sheet.stretch.len() + if solver.bending { sheet.bend.len() } else { 0 });
        let mut batches = Vec::new();
        let mut edges_buf = Vec::new();
        for (edges, stiffness) in [(&sheet.stretch, solver.stretch), (&sheet.bend, solver.bend)]
            .into_iter()
            .take(if solver.bending { 2 } else { 1 })
        {
            edges_buf.clear();
            edges_buf.extend(
                edges
                    .iter()
                    .filter(|(a, b, _)| a != b)
                    .map(|&(a, b, rest_len)| ClothConstraint {
                        a: a as u32,
                        b: b as u32,
                        rest_len,
                        stiffness,
                    }),
            );
            for batch in color_constraints(&edges_buf) {
                batches.push((constraints.len() as u32, batch.len() as u32));
                constraints.extend(batch);
            }
        }
        let triangles: Vec<_> = sheet
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| ClothTriangle {
                vertices: UVec4::new(t[0], t[1], t[2], 0),
            })
            .collect();
        let vertex_count = sheet.places.len();
        let mut counts = vec![0u32; vertex_count];
        for t in &triangles {
            for vertex in [t.vertices.x, t.vertices.y, t.vertices.z] {
                counts[vertex as usize] += 1;
            }
        }
        let mut offsets = Vec::with_capacity(vertex_count);
        let mut total = 0u32;
        let normals = counts
            .iter()
            .map(|&count| {
                let start = total;
                offsets.push(start);
                total += count;
                ClothNormalAccum {
                    normal: Vec4::Z,
                    adjacency: UVec4::new(start, count, 0, 0),
                }
            })
            .collect();
        let mut adjacency = vec![UVec4::ZERO; total as usize];
        for (i, t) in triangles.iter().enumerate() {
            let entry = UVec4::new(i as u32, 0, 0, 0);
            for vertex in [t.vertices.x, t.vertices.y, t.vertices.z] {
                let slot = &mut offsets[vertex as usize];
                adjacency[*slot as usize] = entry;
                *slot += 1;
            }
        }
        Self {
            particles: sheet
                .places
                .iter()
                .zip(&sheet.before)
                .zip(&sheet.held)
                .map(|((&pos, &prev), &held)| ClothParticle {
                    pos: pos.extend(0.0),
                    prev_pos: prev.extend(0.0),
                    held_pos: held.map_or(Vec4::ZERO, |p| p.extend(1.0)),
                })
                .collect(),
            constraints,
            batches,
            triangles,
            normals,
            adjacency,
            #[cfg(test)]
            uniforms: ClothUniforms::default(),
            #[cfg(test)]
            steps: 0,
            #[cfg(test)]
            iterations: 0,
        }
    }
}

impl ClothUniforms {
    fn new(vertices: u32, solver: &Solver, wind: Vec3) -> Self {
        Self {
            counts: UVec4::new(vertices, 0, 0, 0),
            // Wind replaces the file's external acceleration, as in Sheet::step.
            acceleration: (wind
                + if solver.gravity {
                    Vec3::Z * super::SCENE_GRAVITY_Z
                } else {
                    Vec3::ZERO
                })
            .extend(0.0),
            integration: Vec4::new(
                super::MAX_TIMESTEP,
                if solver.damped { 1.0 - solver.damping } else { 1.0 },
                0.0,
                0.0,
            ),
        }
    }
}

struct InitialSheet {
    topology: Topology,
    vertices: Vec<u8>,
    anchor_count: usize,
}

pub(super) struct ClothState {
    initial: Arc<InitialSheet>,
    anchors: Vec<Vec3>,
    pub(super) bounds: (Vec3, f32),
}

impl ClothState {
    pub(super) fn new(sheet: &Sheet, solver: &Solver, rest: &[Vec3], mesh: &Mesh) -> Self {
        let mut topology = Topology::from_sheet(sheet, solver);
        let mut anchors = Vec::new();
        for ((particle, held), &local) in topology.particles.iter_mut().zip(&sheet.held).zip(rest) {
            if held.is_some() {
                anchors.push(local);
                // Zero denotes a free particle. Positive values index the compact anchor buffer.
                particle.held_pos.w = anchors.len() as f32;
            }
        }
        Self {
            initial: Arc::new(InitialSheet {
                topology,
                // Seed the interleaved buffer with the static tangent and UV attributes.
                vertices: mesh.create_packed_vertex_buffer_data(),
                anchor_count: anchors.len(),
            }),
            anchors,
            bounds: super::sheet_bounds(rest),
        }
    }

    pub(super) fn push_update(
        &self,
        out: &mut ClothComputeFrames,
        entity: Entity,
        mesh: AssetId<Mesh>,
        solver: &Solver,
        world_from_node: Affine3A,
        wind: Vec3,
        steps: u32,
    ) {
        let anchor_start = out.anchors.len();
        let local_from_game = if steps == 0 {
            Mat4::IDENTITY
        } else {
            out.anchors.extend(
                self.anchors
                    .iter()
                    .map(|p| world_from_node.transform_point3(*p).extend(0.0)),
            );
            Mat4::from(world_from_node.inverse())
        };
        let anchors = anchor_start..out.anchors.len();
        out.frames.push((
            entity,
            SheetUpdate {
                mesh,
                initial: self.initial.clone(),
                anchors,
                uniforms: ClothUniforms::new(self.initial.topology.particles.len() as u32, solver, wind),
                local_from_game,
                steps,
                iterations: solver.iterations,
            },
        ));
    }
}

pub(super) struct SheetUpdate {
    mesh: AssetId<Mesh>,
    initial: Arc<InitialSheet>,
    anchors: Range<usize>,
    uniforms: ClothUniforms,
    local_from_game: Mat4,
    steps: u32,
    iterations: u32,
}

#[derive(Resource, Default)]
pub(super) struct ClothComputeFrames {
    pub(super) frames: Vec<(Entity, SheetUpdate)>,
    pub(super) anchors: Vec<Vec4>,
}

impl ClothComputeFrames {
    pub(super) fn is_empty(&self) -> bool {
        self.frames.is_empty() && self.anchors.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.frames.clear();
        self.anchors.clear();
    }
}

#[derive(Clone, Copy, ShaderType)]
struct DispatchUniforms {
    simulation: ClothUniforms,
    local_from_game: Mat4,
    schedule: UVec4,
}

#[derive(Resource)]
struct ClothComputePipelines {
    layout: BindGroupLayoutDescriptor,
    step: CachedComputePipelineId,
}

#[derive(Resource, Default)]
struct ClothGpuSheets(HashMap<Entity, GpuSheet>);

struct GpuSheet {
    initial: Arc<InitialSheet>,
    group: BindGroup,
    batch_count: u32,
    uniforms: UniformBuffer<DispatchUniforms>,
    anchors: StorageBuffer<Vec<Vec4>>,
    anchors_uploaded: bool,
    output: Buffer,
    layout: MeshVertexBufferLayoutRef,
    stride: u64,
    vertex_layout: UVec3,
    destination: Option<(BufferId, u64)>,
    needs_copy: bool,
}

pub(super) fn install(app: &mut App, setting: Option<&OsStr>) {
    if setting.is_some_and(|value| value == "0" || value == "false") {
        return;
    }
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ClothComputeFrames>()
        .init_gpu_resource::<ClothGpuSheets>()
        .add_systems(RenderStartup, init_pipelines)
        .add_systems(ExtractSchedule, extract_frames)
        .add_systems(Render, dispatch_sheets.in_set(RenderSystems::PrepareResources));
    app.init_resource::<ClothComputeFrames>();
}

#[cfg(test)]
pub(super) fn can_step(app: &App, mesh: AssetId<Mesh>) -> bool {
    let render = app.sub_app(RenderApp).world();
    let step = render.resource::<ClothComputePipelines>().step;
    render.resource::<PipelineCache>().get_compute_pipeline(step).is_some()
        && render.resource::<MeshAllocator>().mesh_vertex_slice(&mesh).is_some()
}

fn init_pipelines(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = compute_layout();
    let shader = assets.load("embedded://paragon_engine/render/shaders/dao_cloth_compute.wgsl");
    let step = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some(ENTRY_POINTS[0].into()),
        layout: vec![layout.clone()],
        shader,
        entry_point: Some(ENTRY_POINTS[0].into()),
        ..default()
    });
    commands.insert_resource(ClothComputePipelines { layout, step });
}

fn compute_layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor::new(
        "dao_cloth_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<DispatchUniforms>(false),
                storage_buffer::<Vec<ClothParticle>>(false),
                storage_buffer_read_only::<Vec<ClothConstraint>>(false),
                storage_buffer_read_only::<Vec<ClothTriangle>>(false),
                storage_buffer::<Vec<ClothNormalAccum>>(false),
                storage_buffer_read_only::<Vec<UVec4>>(false),
                storage_buffer_read_only::<Vec<UVec4>>(false),
                storage_buffer_read_only::<Vec<Vec4>>(false),
                storage_buffer::<Vec<u32>>(false),
            ),
        ),
    )
}

fn extract_frames(
    mut main: ResMut<MainWorld>,
    mut frames: ResMut<ClothComputeFrames>,
    mut sheets: ResMut<ClothGpuSheets>,
) {
    sheets.0.retain(|entity, sheet| {
        main.get::<super::ClothNode>(*entity)
            .and_then(|cloth| cloth.gpu_sheet.as_ref())
            .is_some_and(|cloth| Arc::ptr_eq(&cloth.initial, &sheet.initial))
    });
    let mut main_frames = main.resource_mut::<ClothComputeFrames>();
    std::mem::swap(&mut *frames, &mut *main_frames);
    main_frames.clear();
}

impl GpuSheet {
    fn new(
        frame: &SheetUpdate,
        mesh: &RenderMesh,
        bind_layout: &BindGroupLayout,
        device: &RenderDevice,
        queue: &RenderQueue,
    ) -> Option<Self> {
        let layout = mesh
            .layout
            .0
            .get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            ])
            .ok()?;
        let [position, normal] = layout.attributes.as_slice() else {
            return None;
        };
        let stride = layout.array_stride;
        let vertices = &frame.initial.vertices;
        if [position, normal].iter().any(|attr| {
            attr.format != VertexFormat::Float32x3
                || !attr.offset.is_multiple_of(COPY_BUFFER_ALIGNMENT)
                || attr.offset + attr.format.size() > stride
        }) || !stride.is_multiple_of(COPY_BUFFER_ALIGNMENT)
            || vertices.len() as u64 != stride * u64::from(mesh.vertex_count)
        {
            return None;
        }
        let vertex_layout = UVec3::new(
            (stride / 4) as u32,
            (position.offset / 4) as u32,
            (normal.offset / 4) as u32,
        );
        let output = device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("dao_cloth_interleaved_vertices"),
            contents: vertices,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        });
        let topology = &frame.initial.topology;
        let batch_count = u32::try_from(topology.batches.len()).expect("cloth batch count fits u32");
        let mut uniforms = UniformBuffer::from(DispatchUniforms {
            simulation: frame.uniforms,
            local_from_game: frame.local_from_game,
            schedule: UVec4::new(frame.steps, frame.iterations, batch_count, 0),
        });
        uniforms.write_buffer(device, queue);
        let batch_ranges: Vec<UVec4> = topology
            .batches
            .iter()
            .map(|&(start, count)| UVec4::new(start, count, 0, 0))
            .collect();
        // Runtime arrays must have at least one element even when logically empty.
        let batches = upload(batch_ranges, device, queue);
        let particles = upload(topology.particles.clone(), device, queue);
        let constraints = upload(topology.constraints.clone(), device, queue);
        let triangles = upload(topology.triangles.clone(), device, queue);
        let normals = upload(topology.normals.clone(), device, queue);
        let adjacency = upload(topology.adjacency.clone(), device, queue);
        let anchors = upload(vec![Vec4::ZERO; frame.initial.anchor_count], device, queue);
        let group = device.create_bind_group(
            "dao_cloth_sheet",
            bind_layout,
            &BindGroupEntries::sequential((
                uniforms.binding()?,
                particles.binding()?,
                constraints.binding()?,
                triangles.binding()?,
                normals.binding()?,
                adjacency.binding()?,
                batches.binding()?,
                anchors.binding()?,
                output.as_entire_binding(),
            )),
        );
        Some(Self {
            initial: frame.initial.clone(),
            group,
            batch_count,
            uniforms,
            anchors,
            anchors_uploaded: false,
            output,
            layout: mesh.layout.clone(),
            stride,
            vertex_layout,
            destination: None,
            needs_copy: false,
        })
    }

    fn upload_frame(
        &mut self,
        frame: &mut SheetUpdate,
        frame_anchors: &[Vec4],
        queue: &RenderQueue,
        device: &RenderDevice,
    ) {
        frame.uniforms.counts.y = self.vertex_layout.x;
        frame.uniforms.counts.z = self.vertex_layout.y;
        frame.uniforms.counts.w = self.vertex_layout.z;
        self.uniforms.set(DispatchUniforms {
            simulation: frame.uniforms,
            local_from_game: frame.local_from_game,
            schedule: UVec4::new(frame.steps, frame.iterations, self.batch_count, 0),
        });
        self.uniforms.write_buffer(device, queue);
        if !frame_anchors.is_empty() && (!self.anchors_uploaded || self.anchors.get().as_slice() != frame_anchors) {
            let anchors = self.anchors.get_mut();
            anchors.clear();
            anchors.extend_from_slice(frame_anchors);
            self.anchors.write_buffer(device, queue);
            self.anchors_uploaded = true;
        }
    }
}

fn upload<T: Default + ShaderSize + bevy::render::render_resource::encase::internal::WriteInto>(
    mut values: Vec<T>,
    device: &RenderDevice,
    queue: &RenderQueue,
) -> StorageBuffer<Vec<T>> {
    if values.is_empty() {
        values.push(T::default());
    }
    let mut buffer = StorageBuffer::from(values);
    buffer.write_buffer(device, queue);
    buffer
}

struct ReadySheet {
    entity: Entity,
    mesh: AssetId<Mesh>,
    offset: u64,
    dispatch: bool,
}

#[allow(clippy::too_many_arguments)]
fn dispatch_sheets(
    mut frames: ResMut<ClothComputeFrames>,
    mut sheets: ResMut<ClothGpuSheets>,
    pipelines: Res<ClothComputePipelines>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    meshes: Res<RenderAssets<RenderMesh>>,
    extracted_meshes: Res<ExtractedAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
    mut pre_render: Option<ResMut<PreRenderEncoder>>,
    mut ready: Local<Vec<ReadySheet>>,
) {
    if frames.frames.is_empty() {
        return;
    }
    let Some(step_pipeline) = cache.get_compute_pipeline(pipelines.step) else {
        return;
    };
    let ClothComputeFrames { frames, anchors } = &mut *frames;
    ready.clear();
    let mut any_dispatch = false;
    for (entity, frame) in frames {
        // An asset upload can replace the contents of a slice without changing its address.
        // Retain the invalidation if the render asset is deferred to a later frame.
        if extracted_meshes.added.contains(&frame.mesh)
            && let Some(sheet) = sheets.0.get_mut(entity)
        {
            sheet.needs_copy = true;
        }
        let Some(mesh) = meshes.get(frame.mesh) else { continue };
        if mesh.vertex_count == 0 || mesh.vertex_count != frame.uniforms.counts.x {
            continue;
        }
        let Some(slice) = allocator.mesh_vertex_slice(&frame.mesh) else {
            continue;
        };
        if slice.range.len() < mesh.vertex_count as usize || !slice.buffer.usage().contains(BufferUsages::COPY_DST) {
            continue;
        }

        let sheet = match sheets.0.entry(*entity) {
            bevy::platform::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            bevy::platform::collections::hash_map::Entry::Vacant(entry) => {
                if frame.steps == 0 {
                    continue;
                }
                let layout = cache.get_bind_group_layout(&pipelines.layout);
                let Some(sheet) = GpuSheet::new(frame, mesh, &layout, &device, &queue) else {
                    continue;
                };
                entry.insert(sheet)
            }
        };
        if sheet.layout != mesh.layout {
            continue;
        }
        let offset = u64::from(slice.range.start) * sheet.stride;
        if offset + sheet.output.size() > slice.buffer.size() {
            continue;
        }
        let destination = (slice.buffer.id(), offset);
        let dispatch = frame.steps > 0;
        if !dispatch && sheet.destination == Some(destination) && !sheet.needs_copy {
            continue;
        }
        if dispatch {
            let frame_anchors = &anchors[frame.anchors.clone()];
            sheet.upload_frame(frame, frame_anchors, &queue, &device);
            any_dispatch = true;
        }
        sheet.destination = Some(destination);
        sheet.needs_copy = false;
        ready.push(ReadySheet {
            entity: *entity,
            mesh: frame.mesh,
            offset,
            dispatch,
        });
    }
    if ready.is_empty() {
        return;
    }

    let mut fallback_encoder = None;
    let encoder = match pre_render.as_deref_mut() {
        Some(shared) => shared.encoder(&device),
        None => fallback_encoder.insert(device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("dao_cloth_compute"),
        })),
    };

    if any_dispatch {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("dao_cloth_step"),
            timestamp_writes: None,
        });
        pass.set_pipeline(step_pipeline);
        for item in ready.iter().filter(|item| item.dispatch) {
            if let Some(sheet) = sheets.0.get(&item.entity) {
                pass.set_bind_group(0, &sheet.group, &[]);
                pass.dispatch_workgroups(1, 1, 1);
            }
        }
    }

    for item in ready.drain(..) {
        if let (Some(sheet), Some(slice)) = (sheets.0.get(&item.entity), allocator.mesh_vertex_slice(&item.mesh)) {
            // Bevy's vertex slabs are COPY_DST, and their slices are measured in vertices.
            encoder.copy_buffer_to_buffer(&sheet.output, 0, slice.buffer, item.offset, sheet.output.size());
        }
    }

    if let Some(encoder) = fallback_encoder {
        queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests;
