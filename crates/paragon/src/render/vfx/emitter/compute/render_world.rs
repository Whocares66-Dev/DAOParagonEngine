//! Extract inputs, dispatch both compute stages across all emitters in a single batch, and copy
//! packed vertices into Bevy's meshes.

use super::{
    Ready,
    abi::{BATCH_HEADER_BYTES, BATCH_MIN_BYTES, GpuFrame, GpuInput, GpuParticle},
    main_world::{GpuVfx, Update},
    mesh::{STRIDE, VERTICES_PER_QUAD, copy_region},
};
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
const PARTICLE_BYTES: usize = GpuParticle::SHADER_SIZE.get() as usize;
const EXPAND_JOB_BYTES: usize = 8;
const MIN_EMITTER_SLOTS: u32 = 16;

#[derive(Resource)]
pub(super) struct Pipelines {
    pub(super) layout: BindGroupLayout,
    pub(super) step: CachedComputePipelineId,
    pub(super) expand: CachedComputePipelineId,
}

/// Persistent double-buffered particle range inside the shared particle pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EmitterSlot {
    /// Start index in `particles` for the two adjacent `capacity`-sized halves.
    base: u32,
    /// Particle capacity of each half; the total reservation is `2 * capacity`.
    capacity: u32,
    /// Half (`0` or `1`) that will be written on the next step.
    next: u32,
    initialized: bool,
}

impl EmitterSlot {
    fn prev_offset(self) -> u32 {
        self.base + (1 - self.next) * self.capacity
    }

    fn curr_offset(self) -> u32 {
        self.base + self.next * self.capacity
    }
}

/// Power-of-two slab allocator for persistent per-emitter particle pairs in a single GPU buffer.
#[derive(Default)]
struct ParticlePool {
    /// Next unallocated particle index in the backing buffer.
    used: u32,
    /// Free `(base, capacity)` pairs bucketed by `capacity.trailing_zeros()`.
    free: Vec<Vec<u32>>,
}

impl ParticlePool {
    fn capacity_for(particles: u32) -> u32 {
        particles.max(MIN_EMITTER_SLOTS).next_power_of_two()
    }

    fn bucket(capacity: u32) -> usize {
        capacity.trailing_zeros() as usize
    }

    fn allocate(&mut self, particles: u32) -> (u32, u32) {
        let capacity = Self::capacity_for(particles);
        let bucket = Self::bucket(capacity);
        if let Some(base) = self.free.get_mut(bucket).and_then(Vec::pop) {
            return (base, capacity);
        }
        let base = self.used;
        self.used = self
            .used
            .checked_add(capacity * 2)
            .expect("GPU VFX particle pool overflow");
        (base, capacity)
    }

    fn release(&mut self, base: u32, capacity: u32) {
        let bucket = Self::bucket(capacity);
        if self.free.len() <= bucket {
            self.free.resize_with(bucket + 1, Vec::new);
        }
        self.free[bucket].push(base);
    }

    fn reset(&mut self) {
        self.used = 0;
        for bucket in &mut self.free {
            bucket.clear();
        }
    }
}

struct SharedBuffers {
    batch: Buffer,
    inputs: Buffer,
    expand_jobs: Buffer,
    particles: Buffer,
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
        let particles = make_buffer(
            device,
            "vfx persistent particles",
            (512 * PARTICLE_BYTES) as u64,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        );
        let vertices = make_buffer(
            device,
            "vfx packed vertices",
            256 * u64::from(VERTICES_PER_QUAD) * STRIDE,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        );
        let bind_group = make_bind_group(layout, device, &batch, &inputs, &expand_jobs, &particles, &vertices);
        Self {
            batch,
            inputs,
            expand_jobs,
            particles,
            vertices,
            bind_group,
        }
    }

    fn ensure_capacities(
        &mut self,
        layout: &BindGroupLayout,
        device: &RenderDevice,
        encoder: &mut CommandEncoder,
        sizes: RequiredSizes,
        old_particles_used: u32,
    ) {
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
        if sizes.particles > self.particles.size() {
            let new_particles = make_buffer(
                device,
                "vfx persistent particles",
                grow_size(self.particles.size(), sizes.particles),
                BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            );
            let live_bytes = u64::from(old_particles_used) * PARTICLE_BYTES as u64;
            if live_bytes > 0 {
                encoder.copy_buffer_to_buffer(&self.particles, 0, &new_particles, 0, live_bytes);
            }
            self.particles = new_particles;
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
                &self.particles,
                &self.vertices,
            );
        }
    }
}

struct RequiredSizes {
    batch: u64,
    inputs: u64,
    expand_jobs: u64,
    particles: u64,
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
    particles: &Buffer,
    vertices: &Buffer,
) -> BindGroup {
    device.create_bind_group(
        "vfx compute batch",
        layout,
        &BindGroupEntries::sequential((
            batch.as_entire_binding(),
            inputs.as_entire_binding(),
            expand_jobs.as_entire_binding(),
            particles.as_entire_binding(),
            vertices.as_entire_binding(),
        )),
    )
}

struct PendingCopy {
    mesh_id: AssetId<Mesh>,
    quad_offset: u32,
    quad_count: u32,
}

#[derive(Resource, Default)]
pub(super) struct RenderVfx {
    updates: HashMap<AssetId<Mesh>, Update>,
    emitters: HashMap<AssetId<Mesh>, EmitterSlot>,
    pool: ParticlePool,
    buffers: Option<SharedBuffers>,
    batch_upload: Vec<u8>,
    input_upload: Vec<u8>,
    expand_upload: Vec<u8>,
    pending_copies: Vec<PendingCopy>,
    deferred_frees: Vec<(u32, u32)>,
}

pub(super) fn extract_updates(mut main: ResMut<MainWorld>, mut gpu: ResMut<RenderVfx>) {
    let mut frames = main.resource_mut::<GpuVfx>();
    let RenderVfx {
        updates,
        emitters,
        pool,
        ..
    } = &mut *gpu;
    emitters.retain(|mesh, slot| {
        if frames.emitters.contains_key(mesh) {
            true
        } else {
            pool.release(slot.base, slot.capacity);
            false
        }
    });
    if emitters.is_empty() {
        pool.reset();
    }
    // Recycle input storage, including when dispatch skipped a frame. A frame with
    // no simulation (for example, no camera) must not replay its last update.
    updates.retain(|mesh, update| {
        update.inputs.clear();
        frames.emitters.contains_key(mesh)
    });
    std::mem::swap(updates, &mut frames.updates);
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
        pool,
        buffers,
        batch_upload,
        input_upload,
        expand_upload,
        pending_copies,
        deferred_frees,
    } = &mut *gpu;
    if !updates.values().any(|update| !update.inputs.is_empty()) {
        return;
    }

    let old_particles_used = pool.used;
    batch_upload.clear();
    input_upload.clear();
    expand_upload.clear();
    pending_copies.clear();
    deferred_frees.clear();
    // Reserve the 16-byte batch header; filled once total step and expand counts are known.
    batch_upload.resize(BATCH_HEADER_BYTES as usize, 0);

    let mut frame_index = 0u32;
    let mut total_steps = 0u32;
    let mut total_expands = 0u32;
    let mut frame_bytes = [0u8; FRAME_BYTES];
    let mut input_bytes = [0u8; INPUT_BYTES];

    for (&mesh_id, update) in updates.iter_mut() {
        if update.inputs.is_empty() {
            continue;
        }
        let particle_count = u32::try_from(update.inputs.len()).expect("emitter particles fit u32");
        let slot = match emitters.entry(mesh_id) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let (base, capacity) = pool.allocate(particle_count);
                entry.insert(EmitterSlot {
                    base,
                    capacity,
                    next: 0,
                    initialized: false,
                })
            }
        };

        let prev_offset = slot.prev_offset();
        if particle_count > slot.capacity {
            // Keep the old previous-frame slice untouched while `vfx_step_particles` reads it,
            // then return the old block to the pool after this batch is submitted.
            let old = (slot.base, slot.capacity);
            let (new_base, new_capacity) = pool.allocate(particle_count);
            slot.base = new_base;
            slot.capacity = new_capacity;
            deferred_frees.push(old);
        }
        let curr_offset = slot.curr_offset();

        let input_offset = total_steps;
        let vertex_quad_offset = total_expands;
        let mut frame = update.frame;
        frame.counts.x = particle_count;
        frame.counts.y = frame.counts.y.min(particle_count);
        frame.counts.w = u32::from(slot.initialized);
        frame.offsets = UVec4::new(input_offset, prev_offset, curr_offset, vertex_quad_offset);

        encase::UniformBuffer::new(&mut frame_bytes).write(&frame).unwrap();
        batch_upload.extend_from_slice(&frame_bytes);

        for (local_i, input) in update.inputs.iter().enumerate() {
            let mut packed = *input;
            packed.source.y = frame_index;
            packed.source.z = local_i as u32;
            encase::StorageBuffer::new(&mut input_bytes).write(&packed).unwrap();
            input_upload.extend_from_slice(&input_bytes);
        }
        update.inputs.clear();
        total_steps += particle_count;

        let mesh_quads = frame.counts.z;
        if mesh_quads > 0 {
            for local_q in 0..mesh_quads {
                expand_upload.extend_from_slice(&frame_index.to_ne_bytes());
                expand_upload.extend_from_slice(&local_q.to_ne_bytes());
            }
            pending_copies.push(PendingCopy {
                mesh_id,
                quad_offset: vertex_quad_offset,
                quad_count: mesh_quads,
            });
            total_expands += mesh_quads;
        }

        slot.next = 1 - slot.next;
        slot.initialized = true;
        frame_index += 1;
    }

    batch_upload[0..4].copy_from_slice(&total_steps.to_ne_bytes());
    batch_upload[4..8].copy_from_slice(&total_expands.to_ne_bytes());

    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("vfx compute and mesh copies"),
    });
    let shared = buffers.get_or_insert_with(|| SharedBuffers::new(&pipelines.layout, &device));
    shared.ensure_capacities(
        &pipelines.layout,
        &device,
        &mut encoder,
        RequiredSizes {
            batch: batch_upload.len() as u64,
            inputs: input_upload.len() as u64,
            expand_jobs: (expand_upload.len() as u64).max(EXPAND_JOB_BYTES as u64),
            particles: u64::from(pool.used) * PARTICLE_BYTES as u64,
            vertices: u64::from(total_expands.max(1)) * u64::from(VERTICES_PER_QUAD) * STRIDE,
        },
        old_particles_used,
    );

    queue.write_buffer(&shared.batch, 0, batch_upload);
    queue.write_buffer(&shared.inputs, 0, input_upload);
    if !expand_upload.is_empty() {
        queue.write_buffer(&shared.expand_jobs, 0, expand_upload);
    }

    if total_steps > 0 {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("vfx step particles"),
            timestamp_writes: None,
        });
        pass.set_pipeline(step);
        pass.set_bind_group(0, &shared.bind_group, &[]);
        pass.dispatch_workgroups(total_steps.div_ceil(WORKGROUP_SIZE), 1, 1);
    }
    if total_expands > 0 {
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
        let src_offset = u64::from(copy.quad_offset) * u64::from(VERTICES_PER_QUAD) * STRIDE;
        if vertices > 0
            && let Some(mesh) = meshes.get(copy.mesh_id)
            && mesh.vertex_count == vertices
            && let Some(slice) = allocator.mesh_vertex_slice(&copy.mesh_id)
            && slice.buffer.usage().contains(BufferUsages::COPY_DST)
            && let Some((dst_offset, size)) = copy_region(&mesh.layout.0, vertices, slice.range)
            && src_offset + size <= shared.vertices.size()
            && dst_offset + size <= slice.buffer.size()
        {
            encoder.copy_buffer_to_buffer(&shared.vertices, src_offset, slice.buffer, dst_offset, size);
        }
    }

    queue.submit([encoder.finish()]);

    for (base, capacity) in deferred_frees.drain(..) {
        pool.release(base, capacity);
    }
}

#[cfg(test)]
#[path = "render_world_tests.rs"]
mod tests;
