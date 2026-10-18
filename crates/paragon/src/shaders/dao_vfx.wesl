// The game's particle shaders, VFX.mat's sprite families: vfx0.vsh and vfx0_contactsheet.vsh (and
// their addv twins, vfx0_addv.vsh and vfx0_cs_addv.vsh, which leave the fog out) with vfx0.psh
// (Blend, ContactSheetBlend; vfx0_atm.psh, Blend_Atm, is the same listing) and vfx0_addv.psh (Addv,
// ContactSheetAddv), and their volume twins vfx0_volumetexture.psh (VolTexBlend) and
// vfx0_vt_addv.psh (VolTexAddv), the same sums over a 3D texture at (u, v, frame); ported from the listings elgara-agent's tools/shader_hlsl.py made of the
// game's own (DAOElgaraShaders, build/scratch/materials/listings/vfx0*.asm, read 2026-10-18).
// Their registers are named beside each line.
//
// The engine builds every particle's quad on the CPU in world space (lib-agent-2's reading,
// DAOLib's dev/EFFECTS.md, "How particles are drawn"): a vertex is its place, TEXCOORD0 (u, v,
// the particle's frame, an alternate's weight) and its colour; paragon's vfx.rs builds the same,
// in the level's space under the level's root.
//
// The game works in gamma space: the texture is sampled as stored and the sum goes to the screen
// as it is, so it is bound without sRGB decoding here and the colour turned linear at the end.
// The blending itself is Bevy's target's, in linear light, where the game's blended the gamma
// values of an eight-bit target: an additive glow comes out a little brighter at its edges.
//
// Not yet: the soft particles of the _DBA families (vfx0_dba.psh's alpha times the scene's depth
// past the particle over mml_fDepthAlphaBias, which wants the depth prepass), the alternate decal
// (vfx0_alt.psh: lerp to a second texture by TEXCOORD0.w), and the mesh particles (Chunky*).

import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;

struct DaoVfx {
    user_colour: vec4<f32>,   // mml_vUserColorMultiplier
    // mml_vContactSheetParams: the sheet's columns, rows and frames (columns times rows); w 1 for
    // a contact sheet's vertex shader, 0 for the plain one.
    contact_sheet: vec4<f32>,
    fog_colour: vec4<f32>,    // mml_vFogParams[0]: rgb, and w the intensity squared
    // x mml_vFogParams[1].x, one less the fog's cap; y the family: 0 vfx0.psh, 1 vfx0_addv.psh;
    // z 1 for a volume texture's twin; w 1 where alpha is tested above 0
    misc: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoVfx;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var volume_texture: texture_3d<f32>;   // smpDecalVolume
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var volume_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,       // v2.xy
    @location(2) frame: vec2<f32>,    // v2.zw: the particle's frame, the alternate's weight
    @location(3) colour: vec4<f32>,   // v1
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec4<f32>,       // o1
    @location(1) fog: f32,            // o2.x
    @location(2) colour: vec4<f32>,   // o3
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(vertex.instance_index);
    out.clip_position = mesh_position_local_to_clip(world_from_local, vec4<f32>(vertex.position, 1.0));
    var uv = vertex.uv;
    if (material.contact_sheet.w > 0.0) {
        // vfx0_contactsheet.vsh: the frame f = frames * z; its row floor(f / columns), its column
        // floor(frac(f / columns) * columns); the corner's uv over the sheet's cell and the cell's
        // place. No blend between frames; the sampler's wrap loops a frame past the last row.
        let columns = material.contact_sheet.x;
        let rows = material.contact_sheet.y;
        let f = material.contact_sheet.z * vertex.frame.x / columns;  // r0.x = c4.z * v2.z / c4.x
        let row = floor(f);
        let column = floor(fract(f) * columns);
        uv = vertex.uv * vec2<f32>(1.0 / columns, 1.0 / rows) + vec2<f32>(column / columns, row / rows);
    }
    out.uv = vec4<f32>(uv, vertex.frame);
    // The fog's share kept: min(1, exp(-|P - eye|^2 * I^2)) (the listing's exp2 of the same times
    // log2(e), its rcp of exp of the positive); the addv twins write 0, which their pixel shader
    // doesn't read.
    let world = (world_from_local * vec4<f32>(vertex.position, 1.0)).xyz;
    let to_eye = world - view.world_position;
    out.fog = min(exp(-dot(to_eye, to_eye) * material.fog_colour.w), 1.0);
    out.colour = vertex.colour;
    return out;
}

// The game's own sRGB: what its sum, written to a plain 8-bit target, meant on the screen.
fn gamma_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // r1 = tex * v2: the volume twins' texld of v0.xyz, the particle's frame its depth.
    var tex = textureSample(decal_texture, decal_sampler, in.uv.xy);
    if (material.misc.z > 0.5) {
        tex = textureSample(volume_texture, volume_sampler, in.uv.xyz);
    }
    let c = tex * in.colour;
    var out: vec4<f32>;
    if (material.misc.y > 0.5) {
        // vfx0_addv.psh: the colour times the multiplier, its alpha no more than its brightest
        // channel (min(a, max(r, g, b))); drawn SRCALPHA, ONE.
        let a = c * material.user_colour;
        out = vec4<f32>(a.rgb, min(a.a, max(max(a.r, a.g), a.b)));
    } else {
        // vfx0.psh: the colour times the multiplier, fogged by max(the share kept, the cap's
        // floor), its alpha times the multiplier's; drawn SRCALPHA, INVSRCALPHA.
        let kept = max(in.fog, material.misc.x);                          // r0.x = max(v1.x, c1.x)
        let fog = material.fog_colour.rgb;
        let rgb = kept * (c.rgb * material.user_colour.rgb - fog) + fog;  // mad oC0.xyz
        out = vec4<f32>(rgb, c.a * material.user_colour.a);
    }
    if (material.misc.w > 0.5 && out.a <= 0.0) {
        discard;
    }
    return vec4<f32>(gamma_to_linear(saturate(out.rgb)), saturate(out.a));
}
