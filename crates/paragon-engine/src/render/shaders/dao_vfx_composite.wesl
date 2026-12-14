// Encode the exact same half-float value twice. Only the first attachment is blended into.
// Unchanged samples can then skip writeback entirely, even above the DX9 white point.
import paragon_engine::render::shaders::dao_common::{linear_to_srgb_extended, srgb_to_linear_extended, vfx_finite};

@if(VFX_MSAA)
@group(0) @binding(0) var source: texture_multisampled_2d<f32>;
@else
@group(0) @binding(0) var source: texture_2d<f32>;
@if(VFX_MSAA)
@group(0) @binding(1) var original: texture_multisampled_2d<f32>;
@else
@group(0) @binding(1) var original: texture_2d<f32>;

struct Encoded {
    @location(0) colour: vec4<f32>,
    @location(1) reference: vec4<f32>,
};

// At 1x the sample index is zero, also the only mip. At MSAA rates it selects
// the matching colour sample, preserving edge coverage independently of depth.
@fragment
fn encode(@builtin(position) p: vec4<f32>, @builtin(sample_index) sample: u32) -> Encoded {
    let c = vfx_finite(textureLoad(source, vec2<i32>(p.xy), i32(sample)));
    let encoded = vec4<f32>(linear_to_srgb_extended(c.rgb), saturate(c.a));
    return Encoded(encoded, encoded);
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
    let reference = textureLoad(original, coord, i32(sample));
    if (all(c == reference)) {
        discard;
    }
    // Guard against FP16 accumulation overflow before the shoulder and
    // rounding at the top end of the scene's representable range after it.
    let bounded = vfx_finite(clamp(c, vec4<f32>(0.0), vec4<f32>(65504.0)));
    let rgb = vfx_shoulder(bounded.rgb, reference.rgb);
    return vec4<f32>(min(srgb_to_linear_extended(rgb), vec3<f32>(65504.0)), saturate(bounded.a));
}
