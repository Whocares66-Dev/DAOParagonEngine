// The paperdoll's figure drawn into the movies' picture on the vanilla path (gui_paperdoll.rs's `FigurePass`, #189): right
// after the page's own movie, before the movies over it (the tooltips), where the engine's movie draws the figure's render
// target in place of its picture `paperdoll`. Where the page's movie left the key green of `paperdoll.dds` (a copy of the
// picture, `under`), the figure; elsewhere nothing, so what the movie drew over the window stays. The picture is gamma, as
// the game's back buffer; the figure's image is sRGB, sampled linear and encoded again.

struct Window {
    // The window in the picture's pixels: left, top, width, height.
    rect: vec4<f32>,
}

@group(0) @binding(0) var<uniform> window: Window;
@group(0) @binding(1) var under: texture_2d<f32>;
@group(0) @binding(2) var figure: texture_2d<f32>;
@group(0) @binding(3) var figure_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the target; the scissor keeps it to the window.
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn encoded(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let here = textureLoad(under, vec2<i32>(at.xy), 0).rgb;
    // Green: the picture's key, its DXT1-blurred edge too (gui_paperdoll.rs's other shader, #166).
    if here.g - max(here.r, here.b) <= 0.1 {
        discard;
    }
    let uv = (at.xy - window.rect.xy) / window.rect.zw;
    return vec4<f32>(encoded(textureSampleLevel(figure, figure_sampler, uv, 0.0).rgb), 1.0);
}
