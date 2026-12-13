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

import paragon_engine::render::shaders::dao_common::{frame_colour, apply_scene_fog, SceneFog, srgb_to_linear_extended, linear_to_srgb_extended, iec_to_working_linear};
import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip};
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
    // z = suppress universal soft-particle fade (1.0 for ground-draped splats and world-flat facing 2).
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
    return out;
}

// Fade distance (metres) for universal soft particles on non-_DBA translucent and additive sprites
// (fire, smoke, mist, spell glow), and a wider ramp for large 3D volume smoke/mist clouds
// (`VolTexBlend` / `VolTexAddv`, e.g. 30 m storm mist billboards in `fxe_rain_heavy_p`).
const UNIVERSAL_SOFT_PARTICLE_BIAS: f32 = 0.35;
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

// Smooth Hermite ramp over [0, bias] for universal soft-particle fading so billboard intersections
// with floors and walls dissolve without a linear knee.
fn universal_soft_particle_fade(depth_delta: f32, bias: f32) -> f32 {
    let t = saturate(depth_delta / max(bias, 1e-4));
    return t * t * (3.0 - 2.0 * t);
}

// Protects world-locked horizontal ground decals/splats sitting flat on floors from being faded
// away by the universal soft-particle ramp while keeping camera-facing billboards soft.
// Normalizes `dwdx` and `dwdy` before taking their cross product so the guard is invariant to
// camera distance and viewport resolution (unnormalized `|cross(dwdx, dwdy)|^2` scales as
// `(distance / viewport_px)^4` and previously clipped below `1e-10` on foreground floors).
fn ground_decal_guard(dwdx: vec3<f32>, dwdy: vec3<f32>, world_pos: vec3<f32>) -> f32 {
    let dx_len_sq = dot(dwdx, dwdx);
    let dy_len_sq = dot(dwdy, dwdy);
    if (dx_len_sq <= 1e-20 || dy_len_sq <= 1e-20) {
        return 0.0;
    }
    let quad_cross = cross(dwdx * inverseSqrt(dx_len_sq), dwdy * inverseSqrt(dy_len_sq));
    let len_sq = dot(quad_cross, quad_cross);
    if (len_sq <= 1e-6) {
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

// Compensates for linear-HDR vs. D3D9 sRGB-framebuffer alpha blending on mid/bright translucent
// sprites (mist, steam, light smoke): blending sRGB grey over dark night geometry with raw linear
// alpha over-brightens each layer by `a^(1 - gamma)`. Dark/black soot (`src_luma_srgb <= 0.15`)
// keeps raw alpha so dark smoke over bright skies is not weakened.
fn linear_blend_alpha(alpha: f32, rgb_linear: vec3<f32>) -> f32 {
    let a = saturate(alpha);
    let src_srgb = linear_to_srgb_extended(max(rgb_linear, vec3<f32>(0.0)));
    let src_luma_srgb = dot(src_srgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let a_lin = srgb_to_linear_extended(vec3<f32>(a)).x;
    return mix(a, a_lin, smoothstep(0.15, 0.55, src_luma_srgb));
}

@if(DEPTH_PREPASS)
fn dba_depth_factor(
    clip_position: vec4<f32>,
    depth_alpha: vec4<f32>,
    is_volume: bool,
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
) -> f32 {
    let is_dba = depth_alpha.y > 0.5;
    let suppress_universal = depth_alpha.z > 0.5;
    // `alpha_tested` in DaoVfx is only `out.a <= 0.0` (ALPHAREF 0 on `VFXBlendVolTex.sta` / `_DBA`),
    // never an opaque cutout, while non-blended / depth-writing pipelines disable universal soft
    // particles via `DISABLE_UNIVERSAL_SOFT_PARTICLES` in `effects.rs`, and ground-draped splats
    // plus world-flat horizontal (`facing 2`) emitters set `depth_alpha.z = 1.0`.
    @if(DISABLE_UNIVERSAL_SOFT_PARTICLES)
    let use_universal = false;
    @else
    let use_universal = !is_dba && !suppress_universal;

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
    let bias = select(UNIVERSAL_SOFT_PARTICLE_BIAS, VOLUME_SOFT_PARTICLE_BIAS, is_volume);
    let fade = universal_soft_particle_fade(depth_delta, bias);
    let decal_guard = ground_decal_guard(dwdx, dwdy, world_pos);
    return mix(fade, 1.0, decal_guard);
}

@else
fn dba_depth_factor(
    clip_position: vec4<f32>,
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
    let is_volume = material.misc.z > 0.5;
    var tex = textureSample(decal_texture, decal_sampler, in.uv.xy);
    if (is_volume) {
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
        // sRGB channel (min(a, max(r_srgb, g_srgb, b_srgb))); drawn SRCALPHA, ONE.
        // Radial glow textures like `dot_blur.dds` (torch/brazier `dotblur_add`) carry solid white
        // RGB (1,1,1) and encode their sRGB-authored radial falloff solely in `tex.a`, whereas
        // RGB-masked sprites (`crt_cycle.dds`, `fx_glow01.dds`, `fire.dds`, `smoke_ciga_f4.dds`)
        // have `tex.a == 1.0` and already had their falloff decoded via `iec_to_working_linear`.
        // Decoding `tex.a` alone into linear light restores DX9's smooth radial falloff on torch
        // glows (eliminating hard orange halo discs) while keeping `in.colour.a * user_colour.a`
        // linear so low-alpha spell auras (Arcane Shield at `in.colour.a = 0.13`) and wispy
        // additive flames (`tex.a = 1.0`) stay at full authored strength.
        let srgb_rgb = linear_to_srgb_extended(max(tinted.rgb, vec3<f32>(0.0)));
        let srgb_peak = max(max(srgb_rgb.r, srgb_rgb.g), srgb_rgb.b);
        let tex_a_lin = srgb_to_linear_extended(vec3<f32>(saturate(tex.a))).x;
        let alpha_addv = min(saturate(tex_a_lin * in.colour.a * material.user_colour.a), srgb_peak);
        out = vec4<f32>(tinted.rgb, alpha_addv);
    } else {
        // vfx0.psh, vfx0_volumetexture.psh, and vfx0_dba.psh: the colour times the multiplier,
        // fogged by max(the share kept, the cap's floor), its alpha compensated for linear-HDR
        // blending; drawn under the pass's blend state.
        let rgb = apply_scene_fog(tinted.rgb, view.world_position - in.world_pos, scene_fog[material.fog_scene.x]);
        out = vec4<f32>(rgb, linear_blend_alpha(tinted.a, rgb));
    }
    let alpha_tested = material.misc.w > 0.5;
    out.a *= dba_depth_factor(in.clip_position, material.depth_alpha, is_volume, dwdx, dwdy, in.world_pos);
    if (alpha_tested && out.a <= 0.0) {
        discard;
    }
    return vec4<f32>(frame_colour(out.rgb), saturate(out.a));
}
