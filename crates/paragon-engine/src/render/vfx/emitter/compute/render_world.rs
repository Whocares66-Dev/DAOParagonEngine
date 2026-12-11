//! Extract visible quad inputs, dispatch billboard expansion in a single batch, and copy
//! packed vertices into Bevy's meshes.

use super::{
    Ready,
    abi::{BATCH_HEADER_BYTES, BATCH_MIN_BYTES, GpuFrame, GpuInput},
    main_world::{GpuVfx, Update},
    mesh::{STRIDE, VERTICES_PER_QUAD, copy_region},
};
use crate::render::pre_render::PreRenderEncoder;
use bevy::prelude::*;
use bevy::render::MainWorld;
use bevy::render::mesh::{RenderMesh, allocator::MeshAllocator};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use std::{collections::HashMap, sync::atomic::Ordering};

pub(super) const WORKGROUP_SIZE: u32 = 64;
const FRAME_BYTES: usize = GpuFrame::SHADER_SIZE.get() as usize;
const INPUT_BYTES: usize = GpuInput::SHADER_SIZE.get() as usize;
const EXPAND_JOB_BYTES: usize = 8;

#[derive(Resource)]
pub(super) struct Pipelines {
    pub(super) layout: BindGroupLayout,
    pub(super) expand: CachedComputePipelineId,
}

struct SharedBuffers {
    batch: Buffer,
    inputs: Buffer,
    expand_jobs: Buffer,
    vertices: Buffer,
    bind_group: BindGroup,
}

impl SharedBuffers {
    fn new(layout: &BindGroupLayout, device: &RenderDevice) -> Self {
        let batch = make_buffer(
            device,
            "vfx frame batch",
            BATCH_MIN_BYTES.max(64 * FRAME_BYTES as u64 + BATCH_HEADER_BYTES),
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let inputs = make_buffer(
            device,
            "vfx particle inputs",
            (256 * INPUT_BYTES) as u64,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let expand_jobs = make_buffer(
            device,
            "vfx expand jobs",
            (256 * EXPAND_JOB_BYTES) as u64,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let vertices = make_buffer(
            device,
            "vfx packed vertices",
            256 * u64::from(VERTICES_PER_QUAD) * STRIDE,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        );
        let bind_group = make_bind_group(layout, device, &batch, &inputs, &expand_jobs, &vertices);
        Self {
            batch,
            inputs,
            expand_jobs,
            vertices,
            bind_group,
        }
    }

    fn ensure_capacities(&mut self, layout: &BindGroupLayout, device: &RenderDevice, sizes: RequiredSizes) {
        let mut rebuilt = false;
        if sizes.batch > self.batch.size() {
            self.batch = make_buffer(
                device,
                "vfx frame batch",
                grow_size(self.batch.size(), sizes.batch),
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            );
            rebuilt = true;
        }
        if sizes.inputs > self.inputs.size() {
            self.inputs = make_buffer(
                device,
                "vfx particle inputs",
                grow_size(self.inputs.size(), sizes.inputs),
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            );
            rebuilt = true;
        }
        if sizes.expand_jobs > self.expand_jobs.size() {
            self.expand_jobs = make_buffer(
                device,
                "vfx expand jobs",
                grow_size(self.expand_jobs.size(), sizes.expand_jobs),
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            );
            rebuilt = true;
        }
        if sizes.vertices > self.vertices.size() {
            self.vertices = make_buffer(
                device,
                "vfx packed vertices",
                grow_size(self.vertices.size(), sizes.vertices),
                BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            );
            rebuilt = true;
        }
        if rebuilt {
            self.bind_group = make_bind_group(
                layout,
                device,
                &self.batch,
                &self.inputs,
                &self.expand_jobs,
                &self.vertices,
            );
        }
    }
}

struct RequiredSizes {
    batch: u64,
    inputs: u64,
    expand_jobs: u64,
    vertices: u64,
}

fn grow_size(current: u64, needed: u64) -> u64 {
    let mut size = current.max(256);
    while size < needed {
        size *= 2;
    }
    size
}

fn make_buffer(device: &RenderDevice, label: &'static str, size: u64, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn make_bind_group(
    layout: &BindGroupLayout,
    device: &RenderDevice,
    batch: &Buffer,
    inputs: &Buffer,
    expand_jobs: &Buffer,
    vertices: &Buffer,
) -> BindGroup {
    device.create_bind_group(
        "vfx compute batch",
        layout,
        &BindGroupEntries::sequential((
            batch.as_entire_binding(),
            inputs.as_entire_binding(),
            expand_jobs.as_entire_binding(),
            vertices.as_entire_binding(),
        )),
    )
}

struct PendingCopy {
    mesh_id: AssetId<Mesh>,
    quad_offset: u32,
    quad_count: u32,
    mesh_quads: u32,
    drawn: u32,
}

#[derive(Resource, Default)]
pub(super) struct RenderVfx {
    updates: HashMap<AssetId<Mesh>, Update>,
    last_drawn: HashMap<AssetId<Mesh>, u32>,
    buffers: Option<SharedBuffers>,
    batch_upload: Vec<u8>,
    input_upload: Vec<u8>,
    expand_upload: Vec<u8>,
    pending_copies: Vec<PendingCopy>,
}

pub(super) fn extract_updates(mut main: ResMut<MainWorld>, mut gpu: ResMut<RenderVfx>) {
    let mut frames = main.resource_mut::<GpuVfx>();
    // Recycle input storage, including when dispatch skipped a frame. A frame with
    // no simulation (for example, no camera) must not replay its last update.
    gpu.updates.retain(|mesh, update| {
        update.inputs.clear();
        frames.emitters.contains_key(mesh)
    });
    gpu.last_drawn.retain(|mesh, _| frames.emitters.contains_key(mesh));
    std::mem::swap(&mut gpu.updates, &mut frames.updates);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch(
    mut gpu: ResMut<RenderVfx>,
    ready: Res<Ready>,
    pipelines: Res<Pipelines>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
    mut pre_render: Option<ResMut<PreRenderEncoder>>,
) {
    let expand = cache.get_compute_pipeline(pipelines.expand);
    ready.0.store(expand.is_some(), Ordering::Release);
    let Some(expand) = expand else { return };
    let RenderVfx {
        updates,
        last_drawn,
        buffers,
        batch_upload,
        input_upload,
        expand_upload,
        pending_copies,
    } = &mut *gpu;
    if !updates
        .values()
        .any(|update| !update.inputs.is_empty() && update.frame.counts.y > 0)
    {
        return;
    }

    batch_upload.clear();
    input_upload.clear();
    expand_upload.clear();
    pending_copies.clear();
    // Reserve the 16-byte batch header; filled once total expand count is known.
    batch_upload.resize(BATCH_HEADER_BYTES as usize, 0);

    let mut frame_index = 0u32;
    let mut total_inputs = 0u32;
    let mut total_expands = 0u32;
    let mut frame_bytes = [0u8; FRAME_BYTES];
    let mut input_bytes = [0u8; INPUT_BYTES];

    for (&mesh_id, update) in updates {
        let mesh_quads = update.frame.counts.y;
        let drawn = u32::try_from(update.inputs.len())
            .expect("emitter quads fit u32")
            .min(mesh_quads);
        if drawn == 0 || mesh_quads == 0 {
            update.inputs.clear();
            continue;
        }
        // Only expand/zero up to `drawn.max(prev_drawn)` instead of peak power-of-two capacity:
        // quads beyond `prev_drawn` are already degenerate zeros from allocation or an earlier shrink.
        let prev_drawn = last_drawn.get(&mesh_id).copied().unwrap_or(0);
        let active_quads = drawn.max(prev_drawn).min(mesh_quads);
        let input_offset = total_inputs;
        let vertex_quad_offset = total_expands;
        let frame = GpuFrame {
            counts: UVec4::new(drawn, active_quads, input_offset, vertex_quad_offset),
        };

        encase::StorageBuffer::new(&mut frame_bytes).write(&frame).unwrap();
        batch_upload.extend_from_slice(&frame_bytes);

        for input in &update.inputs[..drawn as usize] {
            encase::StorageBuffer::new(&mut input_bytes).write(input).unwrap();
            input_upload.extend_from_slice(&input_bytes);
        }
        update.inputs.clear();
        total_inputs += drawn;

        for local_q in 0..active_quads {
            expand_upload.extend_from_slice(&frame_index.to_ne_bytes());
            expand_upload.extend_from_slice(&local_q.to_ne_bytes());
        }
        pending_copies.push(PendingCopy {
            mesh_id,
            quad_offset: vertex_quad_offset,
            quad_count: active_quads,
            mesh_quads,
            drawn,
        });
        total_expands += active_quads;
        frame_index += 1;
    }

    if total_expands == 0 {
        return;
    }

    batch_upload[0..4].copy_from_slice(&total_expands.to_ne_bytes());

    let shared = buffers.get_or_insert_with(|| SharedBuffers::new(&pipelines.layout, &device));
    shared.ensure_capacities(
        &pipelines.layout,
        &device,
        RequiredSizes {
            batch: batch_upload.len() as u64,
            inputs: input_upload.len() as u64,
            expand_jobs: expand_upload.len() as u64,
            vertices: u64::from(total_expands) * u64::from(VERTICES_PER_QUAD) * STRIDE,
        },
    );

    queue.write_buffer(&shared.batch, 0, batch_upload);
    queue.write_buffer(&shared.inputs, 0, input_upload);
    queue.write_buffer(&shared.expand_jobs, 0, expand_upload);

    let mut fallback_encoder = None;
    let encoder = match pre_render.as_deref_mut() {
        Some(shared) => shared.encoder(&device),
        None => fallback_encoder.insert(device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("vfx compute and mesh copies"),
        })),
    };
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("vfx expand billboards"),
            timestamp_writes: None,
        });
        pass.set_pipeline(expand);
        pass.set_bind_group(0, &shared.bind_group, &[]);
        pass.dispatch_workgroups(total_expands.div_ceil(WORKGROUP_SIZE), 1, 1);
    }

    for copy in pending_copies.drain(..) {
        let vertices = copy.quad_count * VERTICES_PER_QUAD;
        let expected_mesh_vertices = copy.mesh_quads * VERTICES_PER_QUAD;
        let src_offset = u64::from(copy.quad_offset) * u64::from(VERTICES_PER_QUAD) * STRIDE;
        if vertices > 0
            && let Some(mesh) = meshes.get(copy.mesh_id)
            && mesh.vertex_count == expected_mesh_vertices
            && mesh.vertex_count >= vertices
            && let Some(slice) = allocator.mesh_vertex_slice(&copy.mesh_id)
            && slice.buffer.usage().contains(BufferUsages::COPY_DST)
            && let Some((dst_offset, size)) = copy_region(&mesh.layout.0, vertices, slice.range)
            && src_offset + size <= shared.vertices.size()
            && dst_offset + size <= slice.buffer.size()
        {
            encoder.copy_buffer_to_buffer(&shared.vertices, src_offset, slice.buffer, dst_offset, size);
            last_drawn.insert(copy.mesh_id, copy.drawn);
        }
    }

    if let Some(encoder) = fallback_encoder {
        queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
#[path = "render_world_tests.rs"]
mod tests;
