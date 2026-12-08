//! GPU companion solver. CPU mesh writes remain authoritative; these buffers expose the
//! independently solved world-space sheet to render-world consumers without a GPU readback.
//! Snapshots precede CPU integration, so gravity and wind are applied exactly once here.
use super::{Sheet, Solver};
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{storage_buffer, storage_buffer_read_only, uniform_buffer};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use std::collections::HashSet;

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

#[derive(Clone)]
pub(super) struct Frame {
    particles: Vec<ClothParticle>,
    constraints: Vec<ClothConstraint>,
    batches: Vec<(u32, u32)>,
    triangles: Vec<ClothTriangle>,
    normals: Vec<ClothNormalAccum>,
    adjacency: Vec<UVec4>,
    uniforms: ClothUniforms,
    steps: u32,
    iterations: u32,
}

impl Frame {
    pub(super) fn new(sheet: &Sheet, solver: &Solver, wind: Vec3, steps: u32) -> Self {
        let mut constraints = Vec::new();
        let mut batches = Vec::new();
        for (edges, stiffness) in [(&sheet.stretch, solver.stretch), (&sheet.bend, solver.bend)]
            .into_iter()
            .take(if solver.bending { 2 } else { 1 })
        {
            let edges: Vec<_> = edges
                .iter()
                .map(|&(a, b, rest_len)| ClothConstraint {
                    a: a as u32,
                    b: b as u32,
                    rest_len,
                    stiffness,
                })
                .collect();
            for batch in color_constraints(&edges) {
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
        let mut adjacent = vec![Vec::new(); sheet.places.len()];
        for (i, t) in triangles.iter().enumerate() {
            for vertex in [t.vertices.x, t.vertices.y, t.vertices.z] {
                adjacent[vertex as usize].push(UVec4::new(i as u32, 0, 0, 0));
            }
        }
        let mut adjacency = Vec::new();
        let normals = adjacent
            .into_iter()
            .map(|list| {
                let range = UVec4::new(adjacency.len() as u32, list.len() as u32, 0, 0);
                adjacency.extend(list);
                ClothNormalAccum {
                    normal: Vec4::Z,
                    adjacency: range,
                }
            })
            .collect();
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
            uniforms: ClothUniforms {
                counts: UVec4::new(sheet.places.len() as u32, 0, 0, 0),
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
            },
            steps,
            iterations: solver.iterations,
        }
    }
}

#[derive(Resource, Default, Clone)]
pub(super) struct ClothComputeFrames {
    pub(super) enabled: bool,
    pub(super) frames: Vec<Frame>,
}

#[derive(Resource)]
pub(super) struct ClothComputePipelines {
    layout: BindGroupLayoutDescriptor,
    ids: [CachedComputePipelineId; 3],
}

/// Each sheet owns GPU output buffers through its bind group. Groups and their
/// underlying buffers are replaced each extracted frame, removing inactive sheets.
#[derive(Resource, Default)]
pub(super) struct ClothGpuSheets(Vec<GpuSheet>);

struct GpuSheet {
    group: BindGroup,
    offsets: Vec<u32>,
    counts: Vec<u32>,
    steps: u32,
    iterations: u32,
    vertices: u32,
}

pub(super) fn install(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let enabled = std::env::var_os("PARAGON_GPU_CLOTH").is_some();
    render_app
        .init_resource::<ClothComputeFrames>()
        .init_resource::<ClothGpuSheets>()
        .add_systems(RenderStartup, init_pipelines)
        .add_systems(ExtractSchedule, extract_frames)
        .add_systems(
            Render,
            (
                prepare_sheets.in_set(RenderSystems::PrepareResources),
                dispatch_sheets
                    .in_set(RenderSystems::PrepareResources)
                    .after(prepare_sheets),
            ),
        );
    app.insert_resource(ClothComputeFrames {
        enabled,
        frames: Vec::new(),
    });
}

fn init_pipelines(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "dao_cloth_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<ClothUniforms>(true),
                storage_buffer::<Vec<ClothParticle>>(false),
                storage_buffer_read_only::<Vec<ClothConstraint>>(false),
                storage_buffer_read_only::<Vec<ClothTriangle>>(false),
                storage_buffer::<Vec<ClothNormalAccum>>(false),
                storage_buffer_read_only::<Vec<UVec4>>(false),
            ),
        ),
    );
    let shader = assets.load("embedded://paragon/render/shaders/dao_cloth_compute.wgsl");
    let ids = ["cloth_verlet", "cloth_solve_batch", "cloth_normals"].map(|entry| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            shader: shader.clone(),
            entry_point: Some(entry.into()),
            ..default()
        })
    });
    commands.insert_resource(ClothComputePipelines { layout, ids });
}

fn extract_frames(mut frames: ResMut<ClothComputeFrames>, source: Extract<Res<ClothComputeFrames>>) {
    frames.enabled = source.enabled;
    if source.enabled {
        frames.frames.clone_from(&source.frames);
    } else if !frames.frames.is_empty() {
        frames.frames.clear();
    }
}

fn prepare_sheets(
    frames: Res<ClothComputeFrames>,
    pipelines: Option<Res<ClothComputePipelines>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut sheets: ResMut<ClothGpuSheets>,
) {
    sheets.0.clear();
    if frames.frames.is_empty() {
        return;
    }
    let Some(pipelines) = pipelines else {
        return;
    };
    let layout = cache.get_bind_group_layout(&pipelines.layout);
    for frame in frames.frames.iter().filter(|f| !f.particles.is_empty()) {
        let mut uniforms = DynamicUniformBuffer::<ClothUniforms>::new_with_alignment(u64::from(
            device.limits().min_uniform_buffer_offset_alignment.max(256),
        ));
        let mut offsets = vec![uniforms.push(&frame.uniforms)];
        for &(offset, count) in &frame.batches {
            let mut value = frame.uniforms;
            value.counts.y = offset;
            value.counts.z = count;
            offsets.push(uniforms.push(&value));
        }
        uniforms.write_buffer(&device, &queue);
        // Runtime arrays must contain at least one element even when logically empty.
        let mut particles = StorageBuffer::from(frame.particles.clone());
        let mut constraints = StorageBuffer::from(nonempty(&frame.constraints));
        let mut triangles = StorageBuffer::from(nonempty(&frame.triangles));
        let mut normals = StorageBuffer::from(frame.normals.clone());
        let mut adjacency = StorageBuffer::from(nonempty(&frame.adjacency));
        particles.add_usages(BufferUsages::COPY_SRC);
        normals.add_usages(BufferUsages::COPY_SRC);
        particles.write_buffer(&device, &queue);
        constraints.write_buffer(&device, &queue);
        triangles.write_buffer(&device, &queue);
        normals.write_buffer(&device, &queue);
        adjacency.write_buffer(&device, &queue);
        let (Some(u), Some(p), Some(c), Some(t), Some(n), Some(a)) = (
            uniforms.binding(),
            particles.binding(),
            constraints.binding(),
            triangles.binding(),
            normals.binding(),
            adjacency.binding(),
        ) else {
            continue;
        };
        let group = device.create_bind_group(
            "dao_cloth_sheet",
            &layout,
            &BindGroupEntries::sequential((u, p, c, t, n, a)),
        );
        sheets.0.push(GpuSheet {
            group,
            offsets,
            counts: frame.batches.iter().map(|b| b.1).collect(),
            steps: frame.steps,
            iterations: frame.iterations,
            vertices: frame.uniforms.counts.x,
        });
    }
}

fn nonempty<T: Clone + Default>(values: &[T]) -> Vec<T> {
    if values.is_empty() {
        vec![T::default()]
    } else {
        values.to_vec()
    }
}

fn dispatch_sheets(
    sheets: Res<ClothGpuSheets>,
    pipelines: Option<Res<ClothComputePipelines>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(pipelines) = pipelines else {
        return;
    };
    let [Some(verlet), Some(solve), Some(normals)] = pipelines.ids.map(|id| cache.get_compute_pipeline(id)) else {
        return;
    };
    if sheets.0.is_empty() {
        return;
    }
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("dao_cloth_compute"),
    });
    for sheet in &sheets.0 {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("dao_cloth_sheet"),
            timestamp_writes: None,
        });
        for _ in 0..sheet.steps {
            pass.set_pipeline(verlet);
            pass.set_bind_group(0, &sheet.group, &[sheet.offsets[0]]);
            pass.dispatch_workgroups(sheet.vertices.div_ceil(64), 1, 1);
            for _ in 0..sheet.iterations {
                pass.set_pipeline(solve);
                for (i, &count) in sheet.counts.iter().enumerate() {
                    pass.set_bind_group(0, &sheet.group, &[sheet.offsets[i + 1]]);
                    pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
                }
            }
        }
        pass.set_pipeline(normals);
        pass.set_bind_group(0, &sheet.group, &[sheet.offsets[0]]);
        pass.dispatch_workgroups(sheet.vertices.div_ceil(64), 1, 1);
    }
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
mod tests;
