// The paperdoll's window on the book's pages (gui_paperdoll.rs): the movie draws `paperdoll.dds`, a picture that is green where
// the engine puts the figure's render, between the frame behind it and the numbers over it. This node is over the movie on the
// window's rectangle: where the movie's own pixel there is that green, it draws the render, and elsewhere nothing, so the
// movie's layers keep their order.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

@group(1) @binding(0) var<uniform> rect: vec4<f32>; // the node in the movie's picture: left, top, width, height as fractions
@group(1) @binding(1) var figure: texture_2d<f32>;
@group(1) @binding(2) var figure_sampler: sampler;
@group(1) @binding(3) var movie: texture_2d<f32>;
@group(1) @binding(4) var movie_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // The movie's picture as the movie drew it, gamma (the texture is sRGB, sampled linear).
    let under = pow(textureSample(movie, movie_sampler, rect.xy + in.uv * rect.zw).rgb, vec3<f32>(1.0 / 2.2));
    // Green: the picture's key. DXT1 blurs it at its edge into the frame's dark brown, a dimmer green the key takes as well,
    // or a green rim is left round the window (#166; the game's shows none).
    let key = under.g - max(under.r, under.b) > 0.1;
    if !key {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(textureSample(figure, figure_sampler, in.uv).rgb, 1.0);
}
