// DADistortion.mat's ApplyDistortion: PassThrough.vsh with Distortion.psh (ps_2_0, the patch002.erf copy, fxc /dumpbin,
// read 2026-11-05; PPQuadNoBlendMirror.sta: no blend, no depth, point filter, the scene mirrored at s0 and the mask clamped
// at s1), a full-screen pass that redraws the frame from its copy (BackBufferCopy) at each pixel's offset in the
// DistortionMask target (distortion_mask.rs):
//
//   offset = (mask(t).xy * 2 - 1) * 0.1, its x times the window's height over its width (c1.x / c0.x);
//   d = mask(t + offset).xy - 0.498039216 (127 / 255);
//   the pixel is the frame at t when |d.x| < 0.001 and |d.y| < 0.001 (the pixel the offset reaches is itself undistorted),
//   else the frame at t + offset.
//
// Nothing here converts: the frame is the game's gamma values as stored (frame_space.rs), and the mask holds offsets.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Composite {
    // fWindowHeight over fWindowWidth
    aspect: f32,
    // c3.z: the offset's scale
    scale: f32,
    // c3.w: the mask value of no offset, 127 / 255, and c2.x: the tolerance
    neutral: f32,
    tolerance: f32,
};

@group(0) @binding(0) var scene: texture_2d<f32>;       // s0, BackBufferCopy
@group(0) @binding(1) var mask: texture_2d<f32>;        // s1, DistortionMask
@group(0) @binding(2) var scene_sampler: sampler;       // point, mirrored
@group(0) @binding(3) var mask_sampler: sampler;        // point, clamped
@group(0) @binding(4) var<uniform> values: Composite;

@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let here = textureSampleLevel(mask, mask_sampler, in.uv, 0.0).xy;
    let shift = (here * 2.0 - 1.0) * values.scale;
    let moved = in.uv + vec2<f32>(shift.x * values.aspect, shift.y);
    let there = textureSampleLevel(mask, mask_sampler, moved, 0.0).xy - values.neutral;
    let undistorted = abs(there.x) < values.tolerance && abs(there.y) < values.tolerance;
    return textureSampleLevel(scene, scene_sampler, select(moved, in.uv, undistorted), 0.0);
}
