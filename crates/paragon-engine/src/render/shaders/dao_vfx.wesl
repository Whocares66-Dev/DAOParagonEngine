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
// Decals, vertex/user tints, and fog all operate directly in authored γ=2.2 space.
// Blended draws return authored RGB to the matching DX9 attachment. Alpha stays scalar.
// Soft particles (_DBA families: Blend_DBA, Blend_ContactSheet_DBA, Additive_DBA, Additive_ContactSheet_DBA;
// VFX0_DBA.vsh / VFX0_CS_DBA.vsh with VFX0_DBA.psh / SM2_VFX0_DBA.psh, #225): fogged colour as vfx0.psh,
// alpha multiplied by saturate((scene_depth - particle_depth) / mml_fDepthAlphaBias) using Bevy's depth prepass
// when DEPTH_PREPASS is active (gracefully falling back to 1.0 on cameras without a depth prepass).
//
// Not yet: the alternate decal (vfx0_alt.psh: lerp to a second texture by TEXCOORD0.w).

import paragon_engine::render::shaders::dao_common::{fog_authored, SceneFog, vfx_output, UNIVERSAL_SOFT_PARTICLE_BIAS, ground_decal_guard};
import paragon_engine::render::shaders::dao_wearers::{scene_fade, wearer_bias, wearer_known};
import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::mesh_functions::{get_tag, get_world_from_local, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

struct DaoVfx {
    user_colour: vec4<f32>,
    // Atlas columns, rows, frame count, and contact-sheet enable flag.
    contact_sheet: vec4<f32>,
    // Which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs).
    fog_scene: vec4<u32>,
    // Unused x, family (0 blend, 1 additive, 2 unfogged), volume mode, alpha test.
    misc: vec4<f32>,
    // Soft-particle depth fade (_DBA): x = mml_fDepthAlphaBias (metres), y = DBA enabled flag,
    // z = what the universal soft-particle fade leaves out (effects.rs's SoftFade): 0 nothing, 1 everything where the
    // wearer is unknown, 2 everything (ground-draped splats and world-flat facing 2).
    depth_alpha: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoVfx;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var volume_texture: texture_3d<f32>;   // smpDecalVolume
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var volume_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;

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
    @location(1) colour: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
    // The figure that wears the effect (render/wearers.rs), 0 for none.
    @location(3) @interpolate(flat) wearer: u32,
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
    let world = (world_from_local * vec4<f32>(vertex.position, 1.0)).xyz;
    out.colour = vertex.colour;
    out.world_pos = world;
    out.wearer = get_tag(vertex.instance_index);
    return out;
}

// Wider fade ramp (metres) for large 3D volume smoke/mist clouds (`VolTexBlend` / `VolTexAddv`,
// e.g. 30 m storm mist billboards in `fxe_rain_heavy_p`).
const VOLUME_SOFT_PARTICLE_BIAS: f32 = 2.0;

// vfx0_dba.psh / sm2_vfx0_dba.psh: saturate((scene_depth - particle_depth) / mml_fDepthAlphaBias).
// When bias <= 0 (authored as 0.00 in shipped fx_depthbias.mao / smoketemp.mao), D3D9's rcp(0) collapses
// the ramp to a hard step at depth_delta > 0 without dividing by zero.
fn soft_particle_depth_fade(depth_delta: f32, bias: f32) -> f32 {
    if (bias <= 0.0) {
        return select(0.0, 1.0, depth_delta > 0.0);
    }
    return saturate(depth_delta / bias);
}

@if(DEPTH_PREPASS)
fn dba_depth_factor(
    clip_position: vec4<f32>,
    wearer: u32,
    own: f32,
    depth_alpha: vec4<f32>,
    is_volume: bool,
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
) -> f32 {
    let is_dba = depth_alpha.y > 0.5;
    let suppress_universal = depth_alpha.z > 1.5 || (depth_alpha.z > 0.5 && !wearer_known(wearer));
    // `alpha_tested` in DaoVfx is only `out.a <= 0.0` (ALPHAREF 0 on `VFXBlendVolTex.sta` / `_DBA`),
    // never an opaque cutout, while non-blended / depth-writing pipelines disable universal soft
    // particles via `DISABLE_UNIVERSAL_SOFT_PARTICLES` in `effects.rs`, and ground-draped splats
    // plus world-flat horizontal (`facing 2`) emitters set `depth_alpha.z = 2.0`.
    @if(DISABLE_UNIVERSAL_SOFT_PARTICLES)
    let use_universal = false;
    @else
    let use_universal = !is_dba && !suppress_universal;

    if (!is_dba && !use_universal) {
        return 1.0;
    }
    if (is_dba) {
        let raw_scene_depth = prepass_utils::prepass_depth(clip_position, 0u);
        // In Bevy's reverse-Z infinite perspective, 0.0 is the cleared far background (no opaque surface).
        if (raw_scene_depth <= 0.0) {
            return 1.0;
        }
        // View space looks down -Z, so particle_view_z - scene_view_z == scene_depth - particle_depth (metres).
        let depth_delta = depth_ndc_to_view_z(clip_position.z) - depth_ndc_to_view_z(raw_scene_depth);
        return soft_particle_depth_fade(depth_delta, depth_alpha.x);
    }
    let bias = select(UNIVERSAL_SOFT_PARTICLE_BIAS, VOLUME_SOFT_PARTICLE_BIAS, is_volume);
    let fade = scene_fade(clip_position, wearer, bias, own);
    let decal_guard = ground_decal_guard(dwdx, dwdy, world_pos, view.world_position);
    return mix(fade, 1.0, decal_guard);
}

@else
fn dba_depth_factor(
    clip_position: vec4<f32>,
    wearer: u32,
    own: f32,
    depth_alpha: vec4<f32>,
    is_volume: bool,
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
) -> f32 {
    return 1.0;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Compute world-position derivatives in uniform control flow before any branches.
    let dwdx = dpdx(in.world_pos);
    let dwdy = dpdy(in.world_pos);
    let duvdx = dpdx(in.uv.xy);
    let duvdy = dpdy(in.uv.xy);
    let is_volume = material.misc.z > 0.5;
    var tex = textureSample(decal_texture, decal_sampler, in.uv.xy);
    if (is_volume) {
        tex = textureSample(volume_texture, volume_sampler, in.uv.xyz);
    }
    let tint = in.colour * material.user_colour;
    var rgb = tex.rgb * max(tint.rgb, vec3<f32>(0.0));
    var alpha = tex.a * tint.a;
    if (material.misc.y < 0.5) {
        // Blend and DBA share a pixel shader. The state determines the destination factor.
        rgb = fog_authored(rgb, view.world_position - in.world_pos, scene_fog[material.fog_scene.x]);
    } else if (material.misc.y < 1.5) {
        // Addv and VolTexAddv limit opacity to the brightest authored channel.
        alpha = min(alpha, max(rgb.r, max(rgb.g, rgb.b)));
    }
    let alpha_tested = material.misc.w > 0.5;
    // The fade only scales alpha: the empty part of a sprite, most of a large glow, needs no depth.
    if (alpha > 0.0) {
        let cells = select(vec2<f32>(1.0), material.contact_sheet.xy, material.contact_sheet.w > 0.0);
        let own = wearer_bias(dwdx, dwdy, duvdx, duvdy, cells);
        let depth_alpha = material.depth_alpha;
        alpha *= dba_depth_factor(in.clip_position, in.wearer, own, depth_alpha, is_volume, dwdx, dwdy, in.world_pos);
    }
    if (alpha_tested && alpha <= 0.0) {
        discard;
    }
    return vfx_output(rgb, alpha);
}
