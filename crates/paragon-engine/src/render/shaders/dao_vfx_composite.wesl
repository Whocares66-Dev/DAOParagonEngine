// Encode the exact same UNORM value twice. Only the first attachment is blended into.
// Unchanged samples can then skip writeback entirely, even above the DX9 white point.
import paragon_engine::render::shaders::dao_common::{linear_to_srgb_extended, srgb_to_linear_extended};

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
    let c = textureLoad(source, vec2<i32>(p.xy), i32(sample));
    let encoded = vec4<f32>(linear_to_srgb_extended(c.rgb), c.a);
    return Encoded(encoded, encoded);
}

@fragment
fn decode(@builtin(position) p: vec4<f32>, @builtin(sample_index) sample: u32) -> @location(0) vec4<f32> {
    let coord = vec2<i32>(p.xy);
    let c = textureLoad(source, coord, i32(sample));
    if (all(c == textureLoad(original, coord, i32(sample)))) {
        discard;
    }
    return vec4<f32>(srgb_to_linear_extended(c.rgb), c.a);
}
