// The game's lava, Lava.mat's "Diffuse" semantic: Lava0.psh with Lava0.vsh, ported from the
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
// Lava.mat's "OpaqueVolume" semantic, Lava0.vsh with Lava0Volume.psh (DAOElgaraShaders out-asm lava0volume.psh.fxo, fxc
// /dumpbin, read 2026-10-24), is this very shader line for line (the same four reads at the same coordinates, the same
// channels, powers, sum and noise) but for smpDecalVolume, a volume sampler read at (uv, v0.z), v0.z being the mesh's
// TEXCOORD0.z (Lava0.vsh `mov o1.z, v1.z`). INFERRED: the diffuse the objects name (vfx_lavacom02.dds) is a flat 512x512
// picture in the archive (ghilana: shape flat), so it is read here as a volume one slice deep, whose every z gives that
// slice: the same 2D read. The game's own binding of a flat picture to a volume sampler is not read.
//
// Departures, marked: the vertex shader's work is done per pixel. Not here: the second render
// target (oC1, the depth for depth of field).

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

    let tinted = brightness * material.tint.rgb;               // r1.xyz
    let s_a = textureSample(decal_texture, decal_sampler, uv3);
    let s_b = textureSample(decal_texture, decal_sampler, uv2);
    let first = tinted * pow(max(s_b.z, 1.0e-30), contrast) * s_a.w;
    let term1 = 0.5 * brightness * power(first, half_contrast);

    let s_c = textureSample(decal_texture, decal_sampler, uv0);
    let s_d = textureSample(decal_texture, decal_sampler, uv1);
    let b1 = tinted * pow(max(s_c.x, 1.0e-30), contrast);
    let b2 = tinted * pow(max(s_d.y, 1.0e-30), contrast);
    var colour = power(b1 * b2, half_contrast) * brightness + term1;
    colour += vertex_colour.rgb;

    // The noise fills what is left below white.
    let room = 1.0 - max(colour.x, max(colour.y, colour.z));
    let noise = textureSample(noise_texture, noise_sampler, uv3);
    colour = noise.rgb * room + colour;
    // The game's 8-bit target clamped the colour; a float target must.
    return vec4<f32>(saturate(colour), 1.0);
}
