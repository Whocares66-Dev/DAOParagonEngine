//! Shader layouts and frame parameters shared by the compute stages.

use crate::render::vfx::emitter::EmitterSim;
use crate::vector::ToGlam;
use bevy::{
    prelude::*,
    render::render_resource::{ShaderSize, ShaderType},
};
use paragon_core::rendering::emitter::{blueprint::Emitter, particle::Particle, sim::Frame};

#[derive(Clone, Copy, Default, ShaderType)]
pub(super) struct GpuParticle {
    pub(super) position_age: Vec4,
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
pub(super) struct GpuInput {
    pub(super) seed: GpuParticle,
    // Source slot, or SEED_PARTICLE for births and CPU-driven motion.
    pub(super) source: UVec4,
    // XYZ are the CPU axes. W holds half width, half height, and alternate weight.
    pub(super) across: Vec4,
    pub(super) along: Vec4,
    pub(super) normal: Vec4,
    pub(super) color: Vec4,
}

pub(super) const BATCH_HEADER_BYTES: u64 = 16;
pub(super) const BATCH_MIN_BYTES: u64 = BATCH_HEADER_BYTES + GpuFrame::SHADER_SIZE.get();

#[derive(Clone, Copy, Default, ShaderType)]
pub(super) struct GpuFrame {
    // Particle count, drawn quads, mesh quads, previous state available.
    pub(super) counts: UVec4,
    // Input offset, previous particle offset, current particle offset, vertex quad offset.
    pub(super) offsets: UVec4,
    // Time step, directional acceleration, gravity multiplier, spin acceleration.
    pub(super) motion: Vec4,
    // World acceleration and flipbook delta.
    pub(super) world_frame: Vec4,
    pub(super) camera_across: Vec4,
    pub(super) camera_along: Vec4,
    pub(super) camera_normal: Vec4,
}

impl GpuFrame {
    pub(super) fn new(emitter: &Emitter, sim: &EmitterSim, frame: &Frame) -> Self {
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

    pub(super) fn can_rotate_billboards(&self) -> bool {
        let [across, along, normal] = [self.camera_across, self.camera_along, self.camera_normal].map(Vec4::truncate);
        // The shader normalizes the rotated billboard axes. Preserve the CPU's raw axes
        // when a degenerate or sheared camera makes that normalization change the result.
        across.is_normalized()
            && along.is_normalized()
            && normal.is_normalized()
            && across.dot(normal).abs() < 1e-5
            && along.dot(normal).abs() < 1e-5
    }
}
