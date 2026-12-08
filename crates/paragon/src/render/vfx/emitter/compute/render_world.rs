//! Extract inputs, dispatch both compute stages, and copy packed vertices into Bevy's mesh.

use super::{
    Ready,
    abi::{GpuFrame, GpuInput, GpuParticle},
    main_world::{GpuVfx, Update},
    mesh::{STRIDE, VERTICES_PER_QUAD, copy_region},
};
use bevy::prelude::*;
use bevy::render::MainWorld;
use bevy::render::mesh::{RenderMesh, allocator::MeshAllocator};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use paragon_core::rendering::emitter::fill::MOST_QUADS_A_DRAW;
use std::{collections::HashMap, sync::atomic::Ordering};

const QUAD_LIMIT: usize = MOST_QUADS_A_DRAW as usize;
pub(super) const WORKGROUP_SIZE: u32 = 64;
const FRAME_BYTES: usize = GpuFrame::SHADER_SIZE.get() as usize;
const INPUT_BYTES: usize = GpuInput::SHADER_SIZE.get() as usize;

#[derive(Resource)]
pub(super) struct Pipelines {
    pub(super) layout: BindGroupLayout,
    pub(super) step: CachedComputePipelineId,
    pub(super) expand: CachedComputePipelineId,
}

#[derive(Resource, Default)]
pub(super) struct RenderVfx {
    updates: HashMap<AssetId<Mesh>, Update>,
    emitters: HashMap<AssetId<Mesh>, GpuEmitter>,
    input_upload: Vec<u8>,
}

pub(super) fn extract_updates(mut main: ResMut<MainWorld>, mut gpu: ResMut<RenderVfx>) {
    let mut frames = main.resource_mut::<GpuVfx>();
    gpu.emitters.retain(|mesh, _| frames.emitters.contains_key(mesh));
    // Recycle input storage, including when dispatch skipped a frame. A frame with
    // no simulation (for example, no camera) must not replay its last update.
    gpu.updates.retain(|mesh, update| {
        update.inputs.clear();
        frames.emitters.contains_key(mesh)
    });
    std::mem::swap(&mut gpu.updates, &mut frames.updates);
}

struct GpuEmitter {
    frame: Buffer,
    inputs: Buffer,
    last_frame: Option<[u8; FRAME_BYTES]>,
    vertices: Buffer,
    groups: [BindGroup; 2],
    next: usize,
    initialized: bool,
}

impl GpuEmitter {
    fn new(layout: &BindGroupLayout, device: &RenderDevice) -> Self {
        let frame = device.create_buffer(&BufferDescriptor {
            label: Some("vfx frame"),
            size: FRAME_BYTES as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inputs = device.create_buffer(&BufferDescriptor {
            label: Some("vfx particle inputs"),
            size: (QUAD_LIMIT * INPUT_BYTES) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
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
                    frame.as_entire_binding(),
                    inputs.as_entire_binding(),
                    particles[1 - i].as_entire_binding(),
                    particles[i].as_entire_binding(),
                    vertices.as_entire_binding(),
                )),
            )
        });
        Self {
            frame,
            inputs,
            last_frame: None,
            vertices,
            groups,
            next: 0,
            initialized: false,
        }
    }

    fn encode(
        &mut self,
        update: &Update,
        pipelines: [&ComputePipeline; 2],
        input_upload: &mut Vec<u8>,
        queue: &RenderQueue,
        encoder: &mut CommandEncoder,
    ) {
        let [step, expand] = pipelines;
        let mut frame = update.frame;
        frame.counts.w = u32::from(self.initialized);
        let mut frame_bytes = [0; FRAME_BYTES];
        encase::UniformBuffer::new(&mut frame_bytes).write(&frame).unwrap();
        if self.last_frame.as_ref() != Some(&frame_bytes) {
            queue.write_buffer(&self.frame, 0, &frame_bytes);
            self.last_frame = Some(frame_bytes);
        }
        let input_size = update.inputs.len() * INPUT_BYTES;
        if input_upload.len() < input_size {
            input_upload.resize(input_size, 0);
        }
        let bytes = &mut input_upload[..input_size];
        encase::StorageBuffer::new(&mut *bytes).write(&update.inputs).unwrap();
        queue.write_buffer(&self.inputs, 0, bytes);
        let groups = &self.groups[self.next];
        for (pipeline, count) in [(step, frame.counts.x), (expand, frame.counts.z)] {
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

pub(super) fn dispatch(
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
    let RenderVfx {
        updates,
        emitters,
        input_upload,
    } = &mut *gpu;
    let mut pending = updates
        .iter_mut()
        .filter(|(_, update)| !update.inputs.is_empty())
        .peekable();
    if pending.peek().is_none() {
        return;
    }
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("vfx compute and mesh copies"),
    });
    for (&mesh_id, update) in pending {
        let emitter = emitters
            .entry(mesh_id)
            .or_insert_with(|| GpuEmitter::new(&pipelines.layout, &device));
        emitter.encode(update, [step, expand], input_upload, &queue, &mut encoder);
        update.inputs.clear();
        let vertices = update.frame.counts.z * VERTICES_PER_QUAD;
        if vertices > 0
            && let Some(mesh) = meshes.get(mesh_id)
            && mesh.vertex_count == vertices
            && let Some(slice) = allocator.mesh_vertex_slice(&mesh_id)
            && slice.buffer.usage().contains(BufferUsages::COPY_DST)
            && let Some((offset, size)) = copy_region(&mesh.layout.0, vertices, slice.range)
            && size <= emitter.vertices.size()
            && offset + size <= slice.buffer.size()
        {
            encoder.copy_buffer_to_buffer(&emitter.vertices, 0, slice.buffer, offset, size);
        }
    }
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
#[path = "render_world_tests.rs"]
mod tests;
