// Final display pass (display_gamma.rs; GraphicsDriver::ApplyBrightnessContrastGamma 0x0053AB10):
// runs after SMAA, CAS, and UI, right before the swapchain blit.
// - Smoothly interpolates the 256-entry 16-bit gamma ramp in float when Gamma != 1.0.
// - Applies blue-noise-like IGN TPDF (+-1/255) dithering in IEC sRGB space for 8-bit SDR output,
//   avoiding both RPDF Mach bands and post-dither distortion from CAS/gamma.
// - On HDR drawables, skips 8-bit SDR dithering and bounds post-AA overshoot to display headroom.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_common::{
    iec_linear_to_srgb,
    iec_srgb_to_linear,
    interleaved_gradient_noise,
};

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

fn ramp_entry(i: u32) -> f32 {
    let idx = min(i, 255u);
    return f32(gamma.ramp[idx >> 2u][idx & 3u]) / 65535.0;
}

fn sample_ramp(srgb: f32) -> f32 {
    let scaled = saturate(srgb) * 255.0;
    let lo = u32(floor(scaled));
    let hi = min(lo + 1u, 255u);
    return mix(ramp_entry(lo), ramp_entry(hi), fract(scaled));
}

// Inverse CDF of the symmetric triangular PDF on [-1, 1] applied to Jimenez (2014) IGN.
// Monotonic remapping preserves IGN's high-frequency blue-noise spectrum while keeping
// quantization-error variance constant across all fractional 8-bit levels.
fn remap_tpdf(u: f32) -> f32 {
    let tri = select(
        1.0 - sqrt(max(2.0 * (1.0 - u), 0.0)),
        sqrt(max(2.0 * u, 0.0)) - 1.0,
        u < 0.5,
    );
    return tri / 255.0;
}

fn dither_sdr(srgb: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    let d = remap_tpdf(interleaved_gradient_noise(floor(pixel)));
    let interior = vec3<f32>(
        select(0.0, 1.0, srgb.r > 0.0 && srgb.r < 1.0),
        select(0.0, 1.0, srgb.g > 0.0 && srgb.g < 1.0),
        select(0.0, 1.0, srgb.b > 0.0 && srgb.b < 1.0),
    );
    return saturate(srgb + d * interior);
}

fn bounded(rgb: vec3<f32>) -> vec4<f32> {
    let scale = gamma.peak / max(gamma.peak, max(max(rgb.r, rgb.g), rgb.b));
    return vec4<f32>(max(rgb, vec3<f32>(0.0)) * (scale * gamma.reference_white), 1.0);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureLoad(frame, vec2<i32>(in.position.xy), 0);
    if gamma.hdr != 0u && gamma.apply_ramp == 0u {
        return bounded(colour.rgb);
    }
    var srgb = saturate(iec_linear_to_srgb(max(colour.rgb, vec3<f32>(0.0))));
    if gamma.apply_ramp != 0u {
        srgb = vec3<f32>(sample_ramp(srgb.r), sample_ramp(srgb.g), sample_ramp(srgb.b));
    }
    if gamma.hdr != 0u {
        // The byte ramp ends at SDR white. Continue above it in linear light.
        return bounded(iec_srgb_to_linear(srgb) + max(colour.rgb - 1.0, vec3<f32>(0.0)));
    }
    return vec4<f32>(iec_srgb_to_linear(dither_sdr(srgb, in.position.xy)), 1.0);
}
