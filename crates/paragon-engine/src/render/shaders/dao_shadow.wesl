// The sun's shadow as the level's shaders read it (smpShadowPartition1 and 2, g_vShadowData[9]),
// one function for all of them: ported from the listings of Static1.psh (the lines after the
// cubemap's lookup, `dp3 r0.w, v5, c20` on), the same in Static1_Relief, Prop1, Terrain1 to 3,
// spt_branch and spt_fronds (their constants and taps are the same: DAOElgaraShaders,
// build/scratch/materials/listings), and from the engine's blur of the maps
// (twopassblurshadows.psh with horizontalblurshadows.vsh and verticalblurshadows.vsh, fBlurWidth
// 0.35, run by the stages 0x00454510 makes, on the near map alone and at graphics detail 2 and 3
// alone: 0x004518E0). The maps themselves are fitted by shadow.rs as the
// engine fits them (0x00453240); here they are Bevy's two cascades of the vanilla path's sun.
//
// The game's map holds, for a texel, x the depth from the sun (0 at the figures' near side, 1 at
// their far side and where nothing was drawn: the map is cleared to 1, 0x00454F60) and y the
// figures' cover (pssm.psh writes (z, 0, 0, 0), so 0 under a figure and 1 elsewhere), the near
// map's y blurred twice at detail 2 and 3. Bevy's map holds the depth the other way about (reverse Z: 1 at the sun's side, 0 for
// nothing), so the game's depth is 1 less Bevy's, and the cover is whether anything was drawn.
//
// The maps are read linearly, the blur's taps and the receivers' alike (inferred: the materials
// name no sampler state for them, and the engine's default filter is not read), at texel centres
// (the receivers' matrix's half-texel, 0.5 + 0.5 / size at 0x004523B0, is Direct3D 9's, which
// wgpu has not; the blur's quad's alignment is not read).

import bevy_pbr::render::mesh_view_bindings::{view, lights, directional_shadow_textures};

// The taps about the place, in the map's uv (Static1.psh's c33 and c34): the near map reads the
// place and all four, the far one the place and the first three.
const TAP_0: vec2<f32> = vec2<f32>(-0.00141302438, -0.000598593208);
const TAP_1: vec2<f32> = vec2<f32>(0.00141837914, -0.00115336082);
const TAP_2: vec2<f32> = vec2<f32>(-0.000141276148, -0.00139408302);
const TAP_3: vec2<f32> = vec2<f32>(0.000517439039, 0.000440816395);

// A place in a map: its uv and its depth from the sun, the game's way (saturated, as `mov_sat r8.x`
// does).
struct MapPlace {
    uv: vec2<f32>,
    depth: f32,
}

fn map_place(cascade: u32, world: vec4<f32>) -> MapPlace {
    let clip = lights.directional_lights[0].cascades[cascade].clip_from_world * world;
    var out: MapPlace;
    out.uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;
    out.depth = saturate(1.0 - clip.z);
    return out;
}

// The map's x at a texel, the game's depth (1 for nothing drawn); a texel off the map is its edge's
// (clamped, inferred as the sampler's address mode).
fn stored(layer: i32, texel: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(directional_shadow_textures));
    let at = clamp(texel, vec2<i32>(0), size - 1);
    return 1.0 - textureLoad(directional_shadow_textures, at, layer, 0);
}

// The map's y before the blur: 1 where no figure was drawn, 0 under one.
fn cover(layer: i32, texel: vec2<i32>) -> f32 {
    return select(0.0, 1.0, stored(layer, texel) >= 1.0);
}

// One pass of twopassblurshadows.psh: the place and three taps each way at 2, 3 and 4 times
// fBlurWidth / fWindowWidth (0.35 of a texel: 0.7, 1.05, 1.4 texels; `ShadowMaps::CreateBlurFilters` 0x00454510 gives
// both passes `s_initialBlurWidth`, 0.35 by the floats at 0x00BF2084 and 0x00BF20AC), their y summed to s and
// written as saturate(s^2 / 7). Read linearly from a texel's centre, the seven taps weigh the
// texel 1.6, its neighbours 2.25 and the next ones 0.45. The x is the place's own, untouched.
fn blur_once(s: f32) -> f32 {
    return saturate(s * s * 0.142857149);
}

// The horizontal pass's y at a texel.
fn across(layer: i32, t: vec2<i32>) -> f32 {
    let x = vec2<i32>(1, 0);
    let s = 1.6 * cover(layer, t) + 2.25 * (cover(layer, t - x) + cover(layer, t + x))
        + 0.45 * (cover(layer, t - 2 * x) + cover(layer, t + 2 * x));
    return blur_once(s);
}

// The vertical pass's over the horizontal's: the map's y as the receivers read it.
fn blurred(layer: i32, t: vec2<i32>) -> f32 {
    let y = vec2<i32>(0, 1);
    let s = 1.6 * across(layer, t) + 2.25 * (across(layer, t - y) + across(layer, t + y))
        + 0.45 * (across(layer, t - 2 * y) + across(layer, t + 2 * y));
    return blur_once(s);
}

// The texel below and left of a uv's place among the texel centres, and how far past it.
struct Corner {
    texel: vec2<i32>,
    past: vec2<f32>,
}

fn corner_of(uv: vec2<f32>) -> Corner {
    let p = uv * vec2<f32>(textureDimensions(directional_shadow_textures)) - 0.5;
    let base = floor(p);
    var out: Corner;
    out.texel = vec2<i32>(base);
    out.past = p - base;
    return out;
}

fn mix4(a: f32, b: f32, c: f32, d: f32, past: vec2<f32>) -> f32 {
    return mix(mix(a, b, past.x), mix(c, d, past.x), past.y);
}

// The map's x read linearly at a uv.
fn depth_at(layer: i32, uv: vec2<f32>) -> f32 {
    let c = corner_of(uv);
    let t = c.texel;
    return mix4(stored(layer, t), stored(layer, t + vec2<i32>(1, 0)), stored(layer, t + vec2<i32>(0, 1)),
        stored(layer, t + vec2<i32>(1, 1)), c.past);
}

// The near map's y at a texel as the receivers find it: blurred at graphics detail 2 and 3, else as
// it was drawn (BlurPartition 0x004518E0 runs only on partition 0 and only
// at detail [0x00BF22C8] >= 2). SHADOW_NEAR_BLUR is shadow.rs's, given to every importer.
@if(SHADOW_NEAR_BLUR)
fn cover_at(layer: i32, uv: vec2<f32>) -> f32 {
    let c = corner_of(uv);
    // Each row supplies both horizontal centres, preserving across()'s operation order.
    var rows: array<vec2<f32>, 6>;
    for (var y = 0; y < 6; y += 1) {
        let t = c.texel + vec2<i32>(0, y - 2);
        let a = cover(layer, t + vec2<i32>(-2, 0));
        let b = cover(layer, t + vec2<i32>(-1, 0));
        let d = cover(layer, t);
        let e = cover(layer, t + vec2<i32>(1, 0));
        let f = cover(layer, t + vec2<i32>(2, 0));
        let g = cover(layer, t + vec2<i32>(3, 0));
        let s = 1.6 * vec2<f32>(d, e) + 2.25 * (vec2<f32>(b, d) + vec2<f32>(e, f))
            + 0.45 * (vec2<f32>(a, b) + vec2<f32>(f, g));
        rows[y] = saturate(s * s * 0.142857149);
    }
    let lo = 1.6 * rows[2] + 2.25 * (rows[1] + rows[3]) + 0.45 * (rows[0] + rows[4]);
    let hi = 1.6 * rows[3] + 2.25 * (rows[2] + rows[4]) + 0.45 * (rows[1] + rows[5]);
    let low = saturate(lo * lo * 0.142857149);
    let high = saturate(hi * hi * 0.142857149);
    return mix4(low.x, low.y, high.x, high.y, c.past);
}
@else
fn cover_at(layer: i32, uv: vec2<f32>) -> f32 {
    let c = corner_of(uv);
    let t = c.texel;
    return mix4(cover(layer, t), cover(layer, t + vec2<i32>(1, 0)), cover(layer, t + vec2<i32>(0, 1)),
        cover(layer, t + vec2<i32>(1, 1)), c.past);
}

// Whether a tap's figures leave the place lit (`add, cmp`: the map's depth at least the place's).
fn tap_lit(layer: i32, uv: vec2<f32>, depth: f32) -> f32 {
    return select(0.0, 1.0, depth_at(layer, uv) - depth >= 0.0);
}

// The near map (smpShadowPartition1, c12 to c15): 1 where the place's own tap is lit, else the
// mean of the cover (blurred at detail 2 and 3) at the place and its four taps.
// Static1_Fast.psh (`single`, graphics detail 1) reads the place alone: the cover there, saturated, where the full shader
// means five.
fn near_shadow(layer: i32, at: MapPlace, single: bool) -> f32 {
    if (depth_at(layer, at.uv) - at.depth >= 0.0) {
        return 1.0;
    }
    if (single) {
        return saturate(cover_at(layer, at.uv));
    }
    let sum = cover_at(layer, at.uv) + cover_at(layer, at.uv + TAP_0) + cover_at(layer, at.uv + TAP_1)
        + cover_at(layer, at.uv + TAP_2) + cover_at(layer, at.uv + TAP_3);
    return saturate(sum * 0.200000003);
}

// The far map (smpShadowPartition2, c16 to c19): the mean of four depth tests, the place and three
// taps.
// Static1_Fast.psh (`single`) tests the place alone (its `dp4` of one test by 0.25 is the test itself).
fn far_shadow(layer: i32, at: MapPlace, single: bool) -> f32 {
    if (single) {
        return tap_lit(layer, at.uv, at.depth);
    }
    return 0.25 * (tap_lit(layer, at.uv, at.depth) + tap_lit(layer, at.uv + TAP_0, at.depth)
        + tap_lit(layer, at.uv + TAP_1, at.depth) + tap_lit(layer, at.uv + TAP_2, at.depth));
}

// Unit vector toward the active shadow-casting sun in Bevy's world space, or zero when no shadow
// map is active. Reading the directional light directly preserves the live per-room shadow
// direction (`GetShadowDirection` 0x00462290) even on room levels whose sunlight diffuse colour is
// black (`material.sun_direction.w == 0`).
fn sun_shadow_to_light() -> vec3<f32> {
    if (lights.n_directional_lights == 0u || (lights.directional_lights[0].flags & 1u) == 0u) {
        return vec3<f32>(0.0);
    }
    return lights.directional_lights[0].direction_to_light;
}

// The sun's shadow at a place in Bevy's world: 1 where it reaches, 0 in a figure's shade, 1 where
// there is no sun. The near map is read on this side of c20, the plane at the near map's reach
// ahead of the eye (its distance d is that reach less the view depth, 0x00451DB0), the far beyond,
// faded out by saturate((c19.w - d) / (0.25 c19.w)), c19.w the near reach less the far
// (0x00452D40): with 10 m and 30 m, whole to 25 m and none at 30. The reaches are the cascades'
// (shadow.rs: kShadowMaps_SetPartitions').
fn sun_shadow(p: vec3<f32>) -> f32 {
    return sun_shadow_taps(p, false);
}

// The same with `single` the fast shader's one tap of each map (see `near_shadow`).
@if(!ENHANCED_SHADOWS)
fn sun_shadow_taps(p: vec3<f32>, single: bool) -> f32 {
    // No sun, or the maps off by the options (DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT).
    if (lights.n_directional_lights == 0u || (lights.directional_lights[0].flags & 1u) == 0u) {
        return 1.0;
    }
    let world = vec4<f32>(p, 1.0);
    let view_z = dot(
        vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
        world,
    );
    let sun = &lights.directional_lights[0];
    let near_reach = (*sun).cascades[0].far_bound;
    let far_reach = (*sun).cascades[1].far_bound;
    let base = i32((*sun).depth_texture_base_index);
    let d = near_reach + view_z;
    if (d > 0.0) {
        return near_shadow(base, map_place(0u, world), single);
    }
    let reach = near_reach - far_reach;
    let fade = saturate((reach - d) / (0.25 * reach));
    return fade * (far_shadow(base + 1, map_place(1u, world), single) - 1.0) + 1.0;
}

@if(ENHANCED_SHADOWS)
fn sun_shadow_taps(p: vec3<f32>, single: bool) -> f32 {
    return sun_shadow_enhanced(p);
}

// The filtered texture stores just cover. Test the original depth first, as on the legacy path.
fn near_shadow_prefiltered(layer: i32, at: MapPlace, cover_tex: texture_2d<f32>, cover_sampler: sampler) -> f32 {
    if (depth_at(layer, at.uv) - at.depth >= 0.0) {
        return 1.0;
    }
    let sum = textureSampleLevel(cover_tex, cover_sampler, at.uv, 0.0).x
        + textureSampleLevel(cover_tex, cover_sampler, at.uv + TAP_0, 0.0).x
        + textureSampleLevel(cover_tex, cover_sampler, at.uv + TAP_1, 0.0).x
        + textureSampleLevel(cover_tex, cover_sampler, at.uv + TAP_2, 0.0).x
        + textureSampleLevel(cover_tex, cover_sampler, at.uv + TAP_3, 0.0).x;
    return saturate(sum * 0.200000003);
}

@if(!ENHANCED_SHADOWS)
fn sun_shadow_prefiltered(p: vec3<f32>, cover_tex: texture_2d<f32>, cover_sampler: sampler) -> f32 {
    if (lights.n_directional_lights == 0u || (lights.directional_lights[0].flags & 1u) == 0u) {
        return 1.0;
    }
    let world = vec4<f32>(p, 1.0);
    let view_z = dot(
        vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
        world,
    );
    let sun = &lights.directional_lights[0];
    let near_reach = (*sun).cascades[0].far_bound;
    let far_reach = (*sun).cascades[1].far_bound;
    let base = i32((*sun).depth_texture_base_index);
    let d = near_reach + view_z;
    if (d > 0.0) {
        let at = map_place(0u, world);
        // A 1x1 image is bound when compute is off or R32Float filtering is unavailable.
        if (base == 0) {
            let cover_size = textureDimensions(cover_tex);
            if (cover_size.x > 1u && all(cover_size == textureDimensions(directional_shadow_textures))) {
                return near_shadow_prefiltered(base, at, cover_tex, cover_sampler);
            }
        }
        return near_shadow(base, at, false);
    }
    let reach = near_reach - far_reach;
    let fade = saturate((reach - d) / (0.25 * reach));
    return fade * (far_shadow(base + 1, map_place(1u, world), false) - 1.0) + 1.0;
}

@if(ENHANCED_SHADOWS)
fn sun_shadow_prefiltered(p: vec3<f32>, cover_tex: texture_2d<f32>, cover_sampler: sampler) -> f32 {
    return sun_shadow_enhanced(p);
}

// Enhanced 16-tap Vogel-disk bilinear PCF with smooth cascade cross-fade.
@if(ENHANCED_SHADOWS)
const VOGEL_TAPS: i32 = 16;
@if(ENHANCED_SHADOWS)
const GOLDEN_ANGLE: f32 = 2.39996323;
@if(ENHANCED_SHADOWS)
const ENHANCED_SHADOW_BIAS: f32 = 0.0015;
@if(ENHANCED_SHADOWS)
const CASCADE_BLEND_WIDTH: f32 = 1.5;

@if(ENHANCED_SHADOWS)
fn pcf_bilinear_tap(layer: i32, uv: vec2<f32>, depth: f32) -> f32 {
    if (uv.x <= 0.0 || uv.x >= 1.0 || uv.y <= 0.0 || uv.y >= 1.0) {
        return 1.0;
    }
    let c = corner_of(uv);
    let t = c.texel;
    let ref_depth = depth - ENHANCED_SHADOW_BIAS;
    let s00 = select(0.0, 1.0, stored(layer, t) >= ref_depth);
    let s10 = select(0.0, 1.0, stored(layer, t + vec2<i32>(1, 0)) >= ref_depth);
    let s01 = select(0.0, 1.0, stored(layer, t + vec2<i32>(0, 1)) >= ref_depth);
    let s11 = select(0.0, 1.0, stored(layer, t + vec2<i32>(1, 1)) >= ref_depth);
    return mix4(s00, s10, s01, s11, c.past);
}

@if(ENHANCED_SHADOWS)
fn pcf_vogel_16(layer: i32, at: MapPlace, radius_scale: f32) -> f32 {
    if (at.uv.x <= 0.0 || at.uv.x >= 1.0 || at.uv.y <= 0.0 || at.uv.y >= 1.0) {
        return 1.0;
    }
    let dims = vec2<f32>(textureDimensions(directional_shadow_textures));
    let radius_texels = clamp(dims.x / 1024.0, 1.0, 3.0) * radius_scale;
    let radius_uv = vec2<f32>(radius_texels) / dims;
    var sum = 0.0;
    for (var i = 0; i < VOGEL_TAPS; i += 1) {
        let r = sqrt((f32(i) + 0.5) / f32(VOGEL_TAPS));
        let theta = f32(i) * GOLDEN_ANGLE;
        let offset = vec2<f32>(cos(theta), sin(theta)) * radius_uv * r;
        sum += pcf_bilinear_tap(layer, at.uv + offset, at.depth);
    }
    return sum / f32(VOGEL_TAPS);
}

@if(ENHANCED_SHADOWS)
fn sun_shadow_enhanced(p: vec3<f32>) -> f32 {
    if (lights.n_directional_lights == 0u || (lights.directional_lights[0].flags & 1u) == 0u) {
        return 1.0;
    }
    let world = vec4<f32>(p, 1.0);
    let view_z = dot(
        vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
        world,
    );
    let sun = &lights.directional_lights[0];
    let near_reach = (*sun).cascades[0].far_bound;
    let far_reach = (*sun).cascades[1].far_bound;
    let base = i32((*sun).depth_texture_base_index);
    let d = near_reach + view_z;
    if (d > CASCADE_BLEND_WIDTH) {
        return pcf_vogel_16(base, map_place(0u, world), 1.45);
    }
    let reach = near_reach - far_reach;
    let fade = saturate((reach - d) / (0.25 * reach));
    let far_val = fade * (pcf_vogel_16(base + 1, map_place(1u, world), 1.15) - 1.0) + 1.0;
    if (d > 0.0) {
        let near_val = pcf_vogel_16(base, map_place(0u, world), 1.45);
        return mix(far_val, near_val, smoothstep(0.0, CASCADE_BLEND_WIDTH, d));
    }
    return far_val;
}
