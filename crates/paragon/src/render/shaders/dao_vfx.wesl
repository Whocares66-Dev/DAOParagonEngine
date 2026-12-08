// The game's particle shaders, VFX.mat's sprite families: vfx0.vsh and vfx0_contactsheet.vsh (and
// their addv twins, vfx0_addv.vsh and vfx0_cs_addv.vsh, which leave the fog out) with vfx0.psh
// (Blend, ContactSheetBlend; vfx0_atm.psh, Blend_Atm, is the same listing) and vfx0_addv.psh (Addv,
// ContactSheetAddv), and their volume twins vfx0_volumetexture.psh (VolTexBlend) and
// vfx0_vt_addv.psh (VolTexAddv), the same sums over a 3D texture at (u, v, frame); ported from the listings elgara-agent's tools/shader_hlsl.py made of the
// game's own (DAOElgaraShaders, build/scratch/materials/listings/vfx0*.asm, read 2026-10-18).
// Uniforms retain the material ABI.
//
// The engine builds every particle's quad on the CPU in world space (lib-agent-2's reading,
// DAOLib's dev/EFFECTS.md, "How particles are drawn"): a vertex is its place, TEXCOORD0 (u, v,
// the particle's frame, an alternate's weight) and its colour; paragon's vfx.rs builds the same,
// in the level's space under the level's root.
//
// The game works in gamma space: the texture is sampled as stored and the sum goes to the screen
// as it is, so it is bound without sRGB decoding here and the colour written as it is.
// The blending is the game's too: the vanilla camera's target is an eight-bit gamma one (frame_space.rs),
// added and lerped in gamma values and clamped after each blend, as the game's back buffer is.
//
// Not yet: the soft particles of the _DBA families (vfx0_dba.psh's alpha times the scene's depth
// past the particle over mml_fDepthAlphaBias, which wants the depth prepass), the alternate decal
// (vfx0_alt.psh: lerp to a second texture by TEXCOORD0.w), and the mesh particles (Chunky*).

import paragon::render::shaders::dao_common::{frame_colour, mix_hdr_fog, srgb_to_linear_extended};
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;

struct DaoVfx {
    user_colour: vec4<f32>,
    // Atlas columns, rows, frame count, and contact-sheet enable flag.
    contact_sheet: vec4<f32>,
    fog_colour: vec4<f32>,    // RGB and squared fog intensity
    // Fog floor, family (0 blend, 1 additive, 2 unfogged), volume mode, alpha test.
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
    @location(1) uv: vec2<f32>,
    @location(2) frame: vec2<f32>,
    @location(3) colour: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec4<f32>,
    @location(1) fog: f32,
    @location(2) colour: vec4<f32>,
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
        let f = material.contact_sheet.z * vertex.frame.x / columns;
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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var tex = textureSample(decal_texture, decal_sampler, in.uv.xy);
    if (material.misc.z > 0.5) {
        tex = textureSample(volume_texture, volume_sampler, in.uv.xyz);
    }
    let tinted = (tex * in.colour) * material.user_colour;
    var out: vec4<f32>;
    if (material.misc.y > 1.5) {
        // SM2_VFX0.psh (graphics detail 0): the colour times the multiplier, alpha too, and no fog.
        out = tinted;
    } else if (material.misc.y > 0.5) {
        // vfx0_addv.psh: the colour times the multiplier, its alpha no more than its brightest
        // channel (min(a, max(r, g, b))); drawn SRCALPHA, ONE. In the linear HDR frame, decode
        // the authored opacity directly in linear light (since srgb_to_linear is monotonic,
        // srgb_to_linear(min(a, max(rgb_srgb))) == min(srgb_to_linear(a), max(rgb_lin))) and
        // scale additive emissives into linear HDR radiance headroom.
        @if(DAO_HDR_FRAME) {
            const ADDV_HDR_GAIN: f32 = 4.0;
            let peak = max(max(tinted.r, tinted.g), tinted.b);
            let alpha_lin = min(srgb_to_linear_extended(vec3<f32>(saturate(tinted.a))).x, peak);
            out = vec4<f32>(tinted.rgb * ADDV_HDR_GAIN, alpha_lin);
        }
        @if(!DAO_HDR_FRAME)
        out = vec4<f32>(tinted.rgb, min(tinted.a, max(max(tinted.r, tinted.g), tinted.b)));
    } else {
        // vfx0.psh: the colour times the multiplier, fogged by max(the share kept, the cap's
        // floor), its alpha times the multiplier's; drawn SRCALPHA, INVSRCALPHA.
        let kept = max(in.fog, material.misc.x);
        let fog = material.fog_colour.rgb;
        @if(DAO_HDR_FRAME)
        let rgb = mix_hdr_fog(tinted.rgb, fog, kept);
        @if(!DAO_HDR_FRAME)
        let rgb = kept * (tinted.rgb - fog) + fog;
        out = vec4<f32>(rgb, tinted.a);
    }
    if (material.misc.w > 0.5 && out.a <= 0.0) {
        discard;
    }
    return vec4<f32>(frame_colour(out.rgb), saturate(out.a));
}
