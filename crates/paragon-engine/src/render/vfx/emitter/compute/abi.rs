//! Shader layouts shared by the GPU billboard expansion stage.

use bevy::{
    prelude::*,
    render::render_resource::{ShaderSize, ShaderType},
};

#[derive(Clone, Copy, Default, ShaderType)]
pub(super) struct GpuInput {
    // XYZ is the CPU-simulated particle position. W is the flipbook frame.
    pub(super) position_frame: Vec4,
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
    // Drawn quads, mesh quads, input offset, vertex quad offset.
    pub(super) counts: UVec4,
}
