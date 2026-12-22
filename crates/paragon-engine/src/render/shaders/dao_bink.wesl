// A Bink movie's picture (render/bink_picture.rs): binkAlpha.psh and binkNoAlpha.psh (shaders.erf; `fxc /dumpbin`: ps_2_0),
// which BinkVideo::DrawFrame (0x004D6C50) draws the decoder's planes with. Each output channel is
// `dp4 c, (Y, cR, cB, 1)` with the rows c1, c2 and c3 the listings define, whatever range the movie says it is in; the
// half-size chroma planes are read bilinearly, clamped at the edges (its filters 2, linear, and its addressing 7). The
// alpha is the alpha plane's times the draw's (c0, the 1.0 MoviePlayerInternal::Draw gives); a movie with no alpha plane
// has an opaque texel bound in its place, which is binkNoAlpha.psh.
//
// The shaders write the display's gamma-encoded colour; the interface is drawn here in linear light, so it is decoded.

import bevy_ui_render::ui_vertex_output::UiVertexOutput;
import paragon_engine::render::shaders::dao_common::iec_srgb_to_linear;

@group(1) @binding(0) var y_plane: texture_2d<f32>;
@group(1) @binding(1) var plane_sampler: sampler;
@group(1) @binding(2) var cr_plane: texture_2d<f32>;
@group(1) @binding(3) var cb_plane: texture_2d<f32>;
@group(1) @binding(4) var alpha_plane: texture_2d<f32>;

fn bink_colour(y: f32, cr: f32, cb: f32) -> vec3<f32> {
    let ycc = vec4<f32>(y, cr, cb, 1.0);
    return saturate(vec3<f32>(
        dot(ycc, vec4<f32>(1.16412354, 1.59579468, 0.0, -0.87065506)),
        dot(ycc, vec4<f32>(1.16412354, -0.813476562, -0.391448975, 0.529705048)),
        dot(ycc, vec4<f32>(1.16412354, 0.0, 2.01782227, -1.08166885)),
    ));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let colour = bink_colour(
        textureSample(y_plane, plane_sampler, in.uv).r,
        textureSample(cr_plane, plane_sampler, in.uv).r,
        textureSample(cb_plane, plane_sampler, in.uv).r,
    );
    return vec4<f32>(iec_srgb_to_linear(colour), textureSample(alpha_plane, plane_sampler, in.uv).r);
}
