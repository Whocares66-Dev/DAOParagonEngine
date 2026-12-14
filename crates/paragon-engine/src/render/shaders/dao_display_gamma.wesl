// The Gamma option's display ramp (display_gamma.rs; GraphicsDriver::ApplyBrightnessContrastGamma 0x0053AB10):
// encodes linear RGB to sRGB to index the 256-entry ramp built on the CPU
// (paragon_core::display_gamma::apply_brightness_contrast_gamma), then decodes the result back to linear light.
// HDR also uses this pass to constrain post-AA overshoot and output opaque alpha for scaled presentation.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_common::{iec_linear_to_srgb, iec_srgb_to_linear};

struct Gamma {
    ramp: array<vec4<u32>, 64>,
    peak: f32,
    apply_ramp: u32,
    reference_white: f32,
    hdr: u32,
};

@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var frame_sampler: sampler;
@group(0) @binding(2) var<uniform> gamma: Gamma;

fn shown(byte: u32) -> f32 {
    let i = min(byte, 255u);
    return f32(gamma.ramp[i >> 2u][i & 3u] >> 8u) / 255.0;
}

fn bounded(rgb: vec3<f32>) -> vec4<f32> {
    let scale = gamma.peak / max(gamma.peak, max(max(rgb.r, rgb.g), rgb.b));
    return vec4<f32>(max(rgb, vec3<f32>(0.0)) * (scale * gamma.reference_white), 1.0);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureLoad(frame, vec2<i32>(in.position.xy), 0);
    if gamma.apply_ramp == 0u {
        return bounded(colour.rgb);
    }
    let byte = vec3<u32>(round(saturate(iec_linear_to_srgb(colour.rgb)) * 255.0));
    let ramp_srgb = vec3<f32>(shown(byte.r), shown(byte.g), shown(byte.b));
    // The byte ramp ends at SDR white. Continue above it in linear light.
    if gamma.hdr != 0u {
        return bounded(iec_srgb_to_linear(ramp_srgb) + max(colour.rgb - 1.0, vec3<f32>(0.0)));
    }
    return vec4<f32>(iec_srgb_to_linear(ramp_srgb), 1.0);
}
