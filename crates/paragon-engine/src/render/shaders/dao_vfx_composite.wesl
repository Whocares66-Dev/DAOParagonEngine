// Encode the scene's linear HDR samples into authored (gamma 2.2) space into a single `colour`
// attachment so DAO VFX and reticles blend with original DX9 hardware blend states.
// On decode, compare `colour` against the re-encoded linear `original` sample: unchanged samples
// pass `original` straight through bit-for-bit (preserving HDR highlights without a second
// `reference` attachment or `discard` / `LoadOp::Load` stalls on tile-based GPUs).
import paragon_engine::render::shaders::dao_common::{linear_to_srgb_extended, srgb_to_linear_extended, vfx_finite};

@if(VFX_MSAA)
@group(0) @binding(0) var source: texture_multisampled_2d<f32>;
@else
@group(0) @binding(0) var source: texture_2d<f32>;
@if(VFX_MSAA)
@group(0) @binding(1) var original: texture_multisampled_2d<f32>;
@else
@group(0) @binding(1) var original: texture_2d<f32>;

// At 1x the sample index is zero, also the only mip. At MSAA rates it selects
// the matching colour sample, preserving edge coverage independently of depth.
@fragment
fn encode(@builtin(position) p: vec4<f32>, @builtin(sample_index) sample: u32) -> @location(0) vec4<f32> {
    let c = vfx_finite(textureLoad(source, vec2<i32>(p.xy), i32(sample)));
    return vec4<f32>(linear_to_srgb_extended(c.rgb), saturate(c.a));
}

// Leave each channel unchanged through white and through any attenuated scene
// highlight. Above that knee, x / sqrt(1 + (x/h)^2) starts at unit slope
// and approaches h. Spend only the remaining room to 2^2.2 (~4.59 linear)
// so alternating linear and authored runs cannot keep raising the ceiling.
fn vfx_shoulder(colour: vec3<f32>, reference: vec3<f32>) -> vec3<f32> {
    let knee = max(reference, vec3<f32>(1.0));
    // A positive floor below half an FP16 step at 2 keeps the divisor nonzero.
    let room = max(vec3<f32>(2.0) - knee, vec3<f32>(1.0 / 4096.0));
    let excess = max(colour - knee, vec3<f32>(0.0));
    return min(colour, knee) + room * excess * inverseSqrt(room * room + excess * excess);
}

@fragment
fn decode(@builtin(position) p: vec4<f32>, @builtin(sample_index) sample: u32) -> @location(0) vec4<f32> {
    let coord = vec2<i32>(p.xy);
    let c = textureLoad(source, coord, i32(sample));
    let orig_lin = textureLoad(original, coord, i32(sample));
    let finite_lin = vfx_finite(orig_lin);
    let reference = vec4<f32>(linear_to_srgb_extended(finite_lin.rgb), saturate(finite_lin.a));
    // Absorb FP16 quantization from `encode` (10-bit mantissa) so unmodified HDR pixels pass
    // through bit-for-bit without requiring a separate 265 MB `reference` MSAA target or `discard`.
    let tol = max(abs(reference) * (1.0 / 512.0), vec4<f32>(1.0 / 2048.0));
    if (all(abs(c - reference) <= tol)) {
        return orig_lin;
    }
    // Guard against FP16 accumulation overflow before the shoulder and
    // rounding at the top end of the scene's representable range after it.
    let bounded = vfx_finite(clamp(c, vec4<f32>(0.0), vec4<f32>(65504.0)));
    let rgb = vfx_shoulder(bounded.rgb, reference.rgb);
    return vec4<f32>(min(srgb_to_linear_extended(rgb), vec3<f32>(65504.0)), saturate(bounded.a));
}
