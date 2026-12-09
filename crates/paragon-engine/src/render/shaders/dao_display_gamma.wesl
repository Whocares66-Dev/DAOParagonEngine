// The Gamma option's display ramp (display_gamma.rs; GraphicsDriver::ApplyBrightnessContrastGamma 0x0053AB10):
// encodes linear RGB to sRGB to index the 256-entry ramp built on the CPU
// (paragon_core::display_gamma::apply_brightness_contrast_gamma), then decodes the result back to linear light.
// Only drawn while the gamma is not 1.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_common::{linear_to_srgb_extended, srgb_to_linear_extended};

struct Gamma {
    ramp: array<vec4<u32>, 64>,
};

@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var frame_sampler: sampler;
@group(0) @binding(2) var<uniform> gamma: Gamma;

fn shown(byte: u32) -> f32 {
    let i = min(byte, 255u);
    return f32(gamma.ramp[i >> 2u][i & 3u] >> 8u) / 255.0;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureLoad(frame, vec2<i32>(in.position.xy), 0);
    let byte = vec3<u32>(round(saturate(linear_to_srgb_extended(colour.rgb)) * 255.0));
    let ramp_srgb = vec3<f32>(shown(byte.r), shown(byte.g), shown(byte.b));
    return vec4<f32>(srgb_to_linear_extended(ramp_srgb), colour.a);
}
