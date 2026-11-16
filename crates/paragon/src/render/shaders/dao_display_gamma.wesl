// The Gamma option's display ramp (display_gamma.rs; GraphicsDriver::ApplyBrightnessContrastGamma 0x0053AB10): for a byte i
// of the 8-bit gamma-space frame the display shows ramp[i] >> 8, the ramp being the table the CPU built
// (paragon_core::display_gamma::apply_brightness_contrast_gamma), four entries to a vector.
// Only drawn while the gamma is not 1.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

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
    let byte = vec3<u32>(round(clamp(colour.rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0));
    return vec4<f32>(shown(byte.r), shown(byte.g), shown(byte.b), colour.a);
}
