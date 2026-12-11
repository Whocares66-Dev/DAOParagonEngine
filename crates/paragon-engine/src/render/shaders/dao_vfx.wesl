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
// Soft particles (_DBA families: Blend_DBA, Blend_ContactSheet_DBA, Additive_DBA, Additive_ContactSheet_DBA;
// VFX0_DBA.vsh / VFX0_CS_DBA.vsh with VFX0_DBA.psh / SM2_VFX0_DBA.psh, #225): fogged colour as vfx0.psh,
// alpha multiplied by saturate((scene_depth - particle_depth) / mml_fDepthAlphaBias) using Bevy's depth prepass
// when DEPTH_PREPASS is active (gracefully falling back to 1.0 on cameras without a depth prepass).
//
// Not yet: the alternate decal (vfx0_alt.psh: lerp to a second texture by TEXCOORD0.w).

import paragon_engine::render::shaders::dao_common::{frame_colour, mix_hdr_fog, srgb_to_linear_extended, iec_to_working_linear};
import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

struct DaoVfx {
    user_colour: vec4<f32>,
    // Atlas columns, rows, frame count, and contact-sheet enable flag.
    contact_sheet: vec4<f32>,
    fog_colour: vec4<f32>,    // RGB and squared fog intensity
    // Fog floor, family (0 blend, 1 additive, 2 unfogged), volume mode, alpha test.
    misc: vec4<f32>,
    // Soft-particle depth fade (_DBA): x = mml_fDepthAlphaBias (metres), y = DBA enabled flag.
    depth_alpha: vec4<f32>,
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
    @location(3) world_pos: vec3<f32>,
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
    out.world_pos = world;
    return out;
}

// Fade distance (metres) for universal soft particles on non-_DBA, non-alpha-tested translucent
// and additive sprites (fire, smoke, mist, spell glow).
const UNIVERSAL_SOFT_PARTICLE_BIAS: f32 = 0.35;

// vfx0_dba.psh / sm2_vfx0_dba.psh: saturate((scene_depth - particle_depth) / mml_fDepthAlphaBias).
// When bias <= 0 (authored as 0.00 in shipped fx_depthbias.mao / smoketemp.mao), D3D9's rcp(0) collapses
// the ramp to a hard step at depth_delta > 0 without dividing by zero.
fn soft_particle_depth_fade(depth_delta: f32, bias: f32) -> f32 {
    if (bias <= 0.0) {
        return select(0.0, 1.0, depth_delta > 0.0);
    }
    return saturate(depth_delta / bias);
}

// Smooth Hermite ramp over [0, bias] for universal soft-particle fading so billboard intersections
// with floors and walls dissolve without a linear knee.
fn universal_soft_particle_fade(depth_delta: f32, bias: f32) -> f32 {
    let t = saturate(depth_delta / max(bias, 1e-4));
    return t * t * (3.0 - 2.0 * t);
}

// Protects world-locked horizontal ground decals/splats sitting flat on floors from being faded
// away by the universal soft-particle ramp while keeping camera-facing billboards soft.
fn ground_decal_guard(dwdx: vec3<f32>, dwdy: vec3<f32>, world_pos: vec3<f32>) -> f32 {
    let quad_cross = cross(dwdx, dwdy);
    let len_sq = dot(quad_cross, quad_cross);
    if (len_sq <= 1e-10) {
        return 0.0;
    }
    let quad_n = quad_cross * inverseSqrt(len_sq);
    let to_eye = view.world_position - world_pos;
    let eye_len_sq = dot(to_eye, to_eye);
    if (eye_len_sq <= 1e-10) {
        return 0.0;
    }
    let view_dir = to_eye * inverseSqrt(eye_len_sq);
    let horizontal = smoothstep(0.92, 0.96, abs(quad_n.y));
    let non_billboard = 1.0 - smoothstep(0.86, 0.94, abs(dot(quad_n, view_dir)));
    return horizontal * non_billboard;
}

@if(DEPTH_PREPASS)
fn dba_depth_factor(
    clip_position: vec4<f32>,
    depth_alpha: vec4<f32>,
    alpha_tested: bool,
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
) -> f32 {
    let is_dba = depth_alpha.y > 0.5;
    @if(DISABLE_UNIVERSAL_SOFT_PARTICLES)
    let use_universal = false;
    @else
    let use_universal = !is_dba && !alpha_tested;

    if (!is_dba && !use_universal) {
        return 1.0;
    }
    let raw_scene_depth = prepass_utils::prepass_depth(clip_position, 0u);
    // In Bevy's reverse-Z infinite perspective, 0.0 is the cleared far background (no opaque surface).
    if (raw_scene_depth <= 0.0) {
        return 1.0;
    }
    // View space looks down -Z, so particle_view_z - scene_view_z == scene_depth - particle_depth (metres).
    let depth_delta = depth_ndc_to_view_z(clip_position.z) - depth_ndc_to_view_z(raw_scene_depth);
    if (is_dba) {
        return soft_particle_depth_fade(depth_delta, depth_alpha.x);
    }
    let fade = universal_soft_particle_fade(depth_delta, UNIVERSAL_SOFT_PARTICLE_BIAS);
    let decal_guard = ground_decal_guard(dwdx, dwdy, world_pos);
    return mix(fade, 1.0, decal_guard);
}

@else
fn dba_depth_factor(
    clip_position: vec4<f32>,
    depth_alpha: vec4<f32>,
    alpha_tested: bool,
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
    var tex = textureSample(decal_texture, decal_sampler, in.uv.xy);
    if (material.misc.z > 0.5) {
        tex = textureSample(volume_texture, volume_sampler, in.uv.xyz);
    }
    tex = vec4<f32>(iec_to_working_linear(tex.rgb), tex.a);
    let tinted = (tex * in.colour) * material.user_colour;
    var out: vec4<f32>;
    if (material.misc.y > 1.5) {
        // SM2_VFX0.psh (graphics detail 0): the colour times the multiplier, alpha too, and no fog.
        out = tinted;
    } else if (material.misc.y > 0.5) {
        // vfx0_addv.psh: the colour times the multiplier, its alpha no more than its brightest
        // channel (min(a, max(r, g, b))); drawn SRCALPHA, ONE. In the linear HDR frame, decode
        // the authored opacity directly in linear light (since srgb_to_linear is monotonic,
        // srgb_to_linear(min(a, max(rgb_srgb))) == min(srgb_to_linear(a), max(rgb_lin))).
        // Because `tex`, `in.colour`, `material.user_colour`, and `alpha_lin` are already in
        // working linear light, unscaled emission preserves exact radiometric parity for single
        // sprites while stacked fire/spell sprites still naturally accumulate > 1.0 HDR for bloom
        // and AgX without turning stacked `dotblur_add` glow billboards into milky orange clouds.
        let peak = max(max(tinted.r, tinted.g), tinted.b);
        let alpha_lin = min(srgb_to_linear_extended(vec3<f32>(saturate(tinted.a))).x, peak);
        out = vec4<f32>(tinted.rgb, alpha_lin);
    } else {
        // vfx0.psh and vfx0_dba.psh: the colour times the multiplier, fogged by max(the share kept,
        // the cap's floor), its alpha times the multiplier's; drawn under the pass's blend state.
        let kept = max(in.fog, material.misc.x);
        let fog = material.fog_colour.rgb;
        let rgb = mix_hdr_fog(tinted.rgb, fog, kept);
        out = vec4<f32>(rgb, tinted.a);
    }
    let alpha_tested = material.misc.w > 0.5;
    out.a *= dba_depth_factor(in.clip_position, material.depth_alpha, alpha_tested, dwdx, dwdy, in.world_pos);
    if (alpha_tested && out.a <= 0.0) {
        discard;
    }
    return vec4<f32>(frame_colour(out.rgb), saturate(out.a));
}
