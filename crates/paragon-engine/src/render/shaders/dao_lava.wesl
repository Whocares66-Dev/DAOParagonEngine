// The game's lava, Lava.mat's "Opaque" semantic (the one a lava object's DefaultSemantic names, Diffuse or Volume, reaches): Lava0.psh with Lava0.vsh, ported from the
// listings elgara-agent's tools/shader_hlsl.py made of the game's own (DAOElgaraShaders,
// build/scratch/materials/listings/lava0.vsh.asm and lava0.psh.asm, decompiled 2026-10-19).
// Its registers, where it reads them, are named beside each line.
//
// What it does: unlit. Four scrolling reads of one texture (smpDecal, by the vertex shader's uvs:
// the mesh's uv plus the clock times mml_vUVScrollSpeed's xy, its zw, half its xy; and by
// mml_vMaskUVScrollSpeed) are raised to mml_fLavaContrast, tinted by mml_vLavaTint times
// mml_fLavaBrightness and multiplied together in the log domain (power contrast / 2, so the
// product's geometric mean); the vertex colour is added and the scrolling noise (smpLavaNoise)
// fills what room is left under white. Opaque, no fog (the vertex shader's is not read).
// In the game's gamma space, the colour written as it is (frame_space.rs).
//
// Departures, marked: the vertex shader's work is done per pixel. Not here: the second render
// target (oC1, the depth for depth of field).

import paragon_engine::render::shaders::dao_common::{frame_colour, srgb_to_linear_extended};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::globals;

struct DaoLava {
    tint: vec4<f32>,              // mml_vLavaTint (c1)
    lava: vec4<f32>,              // x mml_fLavaBrightness (c2), y mml_fLavaContrast (c3)
    scroll: vec4<f32>,            // mml_vUVScrollSpeed (c14 of the vertex shader)
    mask_scroll: vec4<f32>,       // mml_vMaskUVScrollSpeed (c15)
    vertex_colour: vec4<f32>,     // v5 where the mesh has no colour: Direct3D's (0, 0, 0, 1)
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoLava;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>; // s0, smpDecal
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var noise_texture: texture_2d<f32>; // s3, smpLavaNoise
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var noise_sampler: sampler;

// exp2(p * log2(x)) as the listing writes it, x kept off zero.
fn power(x: vec3<f32>, p: f32) -> vec3<f32> {
    return pow(max(x, vec3<f32>(1.0e-30)), vec3<f32>(p));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = globals.time;
    let uv = in.uv;
    let brightness = material.lava.x;
    let contrast = material.lava.y;
    let half_contrast = 0.5 * contrast;                        // r0.x

    let uv0 = uv + t * material.scroll.xy;                     // v0 (o1.xy)
    let uv1 = uv + t * material.scroll.zw;                     // v1 (o2.xy)
    let uv2 = uv + 0.5 * t * material.scroll.xy;               // v2 (o3.xy)
    let uv3 = uv + t * material.mask_scroll.xy;                // v3 (o4)

    var vertex_colour = material.vertex_colour;                // v5 (o7.xyz)
    @if(VERTEX_COLORS)
    vertex_colour = in.color;

    // Evaluate Lava0.psh in authored sRGB (matching DX9's contrast/power curves, raw authored
    // vertex_colour, and linear-bound noise texture), then decode once into working linear HDR.
    let tinted = brightness * material.tint.rgb;               // r1.xyz
    let s_a = textureSample(decal_texture, decal_sampler, uv3);
    let s_b = textureSample(decal_texture, decal_sampler, uv2).rgb;
    let first = tinted * pow(max(s_b.z, 1.0e-30), contrast) * s_a.w;
    let term1 = 0.5 * brightness * power(first, half_contrast);

    let s_c = textureSample(decal_texture, decal_sampler, uv0).rgb;
    let s_d = textureSample(decal_texture, decal_sampler, uv1).rgb;
    let powers = pow(max(vec2<f32>(s_c.x, s_d.y), vec2<f32>(1.0e-30)), vec2<f32>(contrast));
    let b1 = tinted * powers.x;
    let b2 = tinted * powers.y;
    var colour = power(b1 * b2, half_contrast) * brightness + term1;
    colour += vertex_colour.rgb;

    // Signed room under white (lava0.psh.fxo.asm:71-75 has no `_sat`): hot cores > 1.0 produce
    // negative room so noise carves dark veins; `frame_colour` clamps negative output at 0.
    let room = 1.0 - max(colour.x, max(colour.y, colour.z));
    let noise = textureSample(noise_texture, noise_sampler, uv3);
    colour = noise.rgb * room + colour;
    return vec4<f32>(frame_colour(srgb_to_linear_extended(colour)), 1.0);
}
