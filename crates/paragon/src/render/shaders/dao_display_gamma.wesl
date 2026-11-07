// The Gamma option's display ramp (display_gamma.rs; GraphicsDriver::ApplyBrightnessContrastGamma 0x0053AB10): for a byte i
// of the 8-bit gamma-space frame, ramp[i] = trunc(65535 * pow(i / 255, 1 / gamma)) (brightness 0, contrast 0), and the
// display shows ramp[i] >> 8.
// Only drawn while the gamma is not 1.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Gamma {
    inverse_gamma: f32,
};

@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var frame_sampler: sampler;
@group(0) @binding(2) var<uniform> gamma: Gamma;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureLoad(frame, vec2<i32>(in.position.xy), 0);
    let byte = round(colour.rgb * 255.0);
    let ramp = floor(pow(byte / 255.0, vec3<f32>(gamma.inverse_gamma)) * 65535.0);
    return vec4<f32>(floor(ramp / 256.0) / 255.0, colour.a);
}
