// Unified multi-cascade directional sun shadows for Paragon:
// - 3 texel-stabilized frustum cascades fitted in `render/shadow/fitting.rs` (2048x2048 each,
//   reverse-Z: 1 at the sun's near plane, 0 at the far plane / clear value);
// - 16-tap Vogel-disk hardware 2x2 PCF (`textureSampleCompareLevel`) rotated per-pixel with
//   Jimenez Interleaved Gradient Noise for velvety, banding-free shadow penumbrae;
// - Cascade-texel-scaled depth bias (paired with receiver geometric normal-offset bias);
// - Smooth cascade-to-cascade overlap cross-fade and graceful far-distance fade out.

import bevy_pbr::render::mesh_view_bindings::{
    view,
    lights,
    clustered_lights,
    directional_shadow_textures,
    directional_shadow_textures_comparison_sampler,
    point_shadow_textures,
    point_shadow_textures_comparison_sampler,
};

const VOGEL_TAPS: i32 = 12;
const VOGEL_TAPS_MID: i32 = 8;
const VOGEL_TAPS_FAR: i32 = 4;
const VOGEL_TAPS_FOLIAGE: i32 = 4;
const POINT_VOGEL_TAPS: i32 = 12;
const GOLDEN_ANGLE: f32 = 2.39996323;
const SHADOW_TAU: f32 = 6.2831853;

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

// Jimenez (2014) Interleaved Gradient Noise for banding-free per-pixel PCF rotation.
fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

fn screen_pixel_of(p: vec3<f32>) -> vec2<f32> {
    let clip = view.clip_from_world * vec4<f32>(p, 1.0);
    let ndc = clip.xy / max(abs(clip.w), 1e-6);
    return (ndc * vec2<f32>(0.5, -0.5) + 0.5) * view.viewport.zw;
}

fn pcf_vogel(cascade_index: u32, p: vec3<f32>, normal_offset: vec3<f32>, rot: f32, taps: i32) -> f32 {
    let sun = &lights.directional_lights[0];
    let cascade = &(*sun).cascades[cascade_index];
    let texel = max((*cascade).texel_size, 0.001);
    let offset_pos = p + normal_offset * texel + (*sun).direction_to_light * (texel * 0.55);

    let clip = (*cascade).clip_from_world * vec4<f32>(offset_pos, 1.0);
    let uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;
    let depth = clip.z;
    if (uv.x <= 0.0 || uv.x >= 1.0 || uv.y <= 0.0 || uv.y >= 1.0 || depth <= 0.0 || depth >= 1.0) {
        return 1.0;
    }

    let dims = vec2<f32>(textureDimensions(directional_shadow_textures));
    let radius_texels = clamp(0.045 / texel, 1.25, 3.5);
    let radius_uv = vec2<f32>(radius_texels) / dims;
    let layer = i32((*sun).depth_texture_base_index + cascade_index);

    var sum = 0.0;
    for (var i = 0; i < taps; i += 1) {
        let r = sqrt((f32(i) + 0.5) / f32(taps));
        let theta = f32(i) * GOLDEN_ANGLE + rot;
        let tap_uv = clamp(uv + vec2<f32>(cos(theta), sin(theta)) * radius_uv * r, vec2<f32>(0.0), vec2<f32>(1.0));
        sum += textureSampleCompareLevel(
            directional_shadow_textures,
            directional_shadow_textures_comparison_sampler,
            tap_uv,
            layer,
            depth,
        );
    }
    return sum / f32(taps);
}

fn cascade_taps(cascade_index: u32, max_taps: i32) -> i32 {
    if (cascade_index == 0u) {
        return max_taps;
    } else if (cascade_index == 1u) {
        return min(max_taps, VOGEL_TAPS_MID);
    }
    return min(max_taps, VOGEL_TAPS_FAR);
}

// Whether the sun's maps are Paragon's real-time ones, whose casters outdoors are the terrain, the architecture, the
// trees, the cloth and the figures: `DIRECTIONAL_LIGHT_FLAGS_AFFECTS_LIGHTMAPPED_MESH_DIFFUSE` (bit 2, `4u`, set by
// shadow.rs's `apply`). Unset, the maps are the game's own (2x1024, the figures alone, 4-tap PCF).
fn sun_shadow_replaces_baked() -> bool {
    return lights.n_directional_lights != 0u && (lights.directional_lights[0].flags & 4u) != 0u;
}

// The sun's visibility at a receiver as the two terms the game's shaders keep: `baked`, what the level's bake says of
// the place, and `maps`, what the shadow maps cast over it at run time. The baked term is a lightmap's alpha, and on a
// tree g_vColorMultiplier.w, the EnvTreeColorTint's alpha (0x0052E1D0 copies it to the instance unchanged). That the
// alpha is the bake's sun visibility at the tree is inferred from the files and the listings (dev/inferences.csv): it
// is 0 or above 0.95 on 96.5% of ost100d's 11528 placed trees and on 89.5% of brc300d's 2339, whatever the species
// (a tree's nearest neighbour of another species shares its side 84% of the time), and spt_branch.psh, spt_fronds.psh
// and spt_leafcards.psh read it only as the factor of the maps' shadow in the darkening (w sh).
struct SunVisibility {
    baked: f32,
    maps: f32,
};

// A receiver's two terms from its baked visibility and the sun's maps. The game's maps hold the figures alone: the
// baked term stays and the maps are a second term beside it. Where the maps hold the casters the bake stood for
// (`replace_baked`: Paragon's real-time maps under an outdoor sun), inside cascade reach they are the baked term
// (fading back to the level's own over the outer cascade's last 15%) and leave nothing more to cast. With no sun maps
// the baked term stands alone.
fn sun_visibility(p: vec3<f32>, normal_offset: vec3<f32>, taps: i32, baked: f32, replace_baked: bool) -> SunVisibility {
    if (lights.n_directional_lights == 0u || (lights.directional_lights[0].flags & 1u) == 0u) {
        return SunVisibility(baked, 1.0);
    }
    let sun = &lights.directional_lights[0];
    let num_cascades = (*sun).num_cascades;
    if (num_cascades == 0u) {
        return SunVisibility(baked, 1.0);
    }
    let world = vec4<f32>(p, 1.0);
    let view_z = dot(
        vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
        world,
    );
    let view_depth = -view_z;
    let last_cascade = num_cascades - 1u;
    let max_reach = (*sun).cascades[last_cascade].far_bound;
    if (view_depth <= 0.0 || view_depth >= max_reach) {
        return SunVisibility(baked, 1.0);
    }

    var cascade_idx = num_cascades;
    for (var i = 0u; i < num_cascades; i += 1u) {
        if (view_depth < (*sun).cascades[i].far_bound) {
            cascade_idx = i;
            break;
        }
    }
    if (cascade_idx >= num_cascades) {
        return SunVisibility(baked, 1.0);
    }

    let rot = interleaved_gradient_noise(floor(screen_pixel_of(p))) * SHADOW_TAU;
    // The game's own maps are filtered with 4 taps; Paragon's real-time maps by cascade.
    let realtime = sun_shadow_replaces_baked();
    let effective_taps = select(VOGEL_TAPS_FAR, cascade_taps(cascade_idx, taps), realtime);
    var shadow = pcf_vogel(cascade_idx, p, normal_offset, rot, effective_taps);

    // Smooth cross-fade into the next cascade across the overlap zone.
    let next_idx = cascade_idx + 1u;
    if (next_idx < num_cascades) {
        let far_bound = (*sun).cascades[cascade_idx].far_bound;
        let overlap = max((*sun).cascades_overlap_proportion, 0.05);
        let blend_start = far_bound * (1.0 - overlap);
        if (view_depth > blend_start) {
            let next_taps = select(
                VOGEL_TAPS_FAR,
                max(cascade_taps(next_idx, taps) / 2, VOGEL_TAPS_FAR),
                realtime,
            );
            let next_shadow = pcf_vogel(next_idx, p, normal_offset, rot, next_taps);
            let t = smoothstep(blend_start, far_bound, view_depth);
            shadow = mix(shadow, next_shadow, t);
        }
    }

    // Graceful far-distance fade out over the outer 15% of the furthest cascade: to the baked term where the maps
    // replace it, to no cast shadow where they stand beside it.
    var fade = 1.0;
    let fade_start = max_reach * 0.85;
    if (view_depth > fade_start) {
        fade = smoothstep(max_reach, fade_start, view_depth);
    }
    if (replace_baked) {
        return SunVisibility(mix(baked, shadow, fade), 1.0);
    }
    return SunVisibility(baked, mix(1.0, shadow, fade));
}

// The one visibility a receiver whose shader multiplies its sun by a single factor takes (terrain, level models,
// figures): the lesser of the two terms.
fn sun_shadow_csm_taps_fallback(p: vec3<f32>, normal_offset: vec3<f32>, taps: i32, fallback: f32) -> f32 {
    let visibility = sun_visibility(p, normal_offset, taps, fallback, sun_shadow_replaces_baked());
    return min(visibility.baked, visibility.maps);
}

// The normal-offset bias of a solid receiver, scaled per cascade texel in `pcf_vogel`: larger at grazing sun.
fn sun_shadow_normal_offset(geometric: vec3<f32>, to_light: vec3<f32>) -> vec3<f32> {
    let ndotl = saturate(dot(geometric, to_light));
    let slope = sqrt(max(1.0 - ndotl * ndotl, 0.0));
    return geometric * (0.85 + 1.5 * slope);
}

// The two terms for a solid receiver that keeps them apart (a SpeedTree branch), biased along its geometric normal.
fn sun_visibility_biased(
    p: vec3<f32>,
    geometric: vec3<f32>,
    to_light: vec3<f32>,
    baked: f32,
    replace_baked: bool,
) -> SunVisibility {
    return sun_visibility(p, sun_shadow_normal_offset(geometric, to_light), VOGEL_TAPS, baked, replace_baked);
}

// The two terms for high-overdraw thin foliage (fronds, leaf cards, leaf meshes, grass): 4 taps, no normal offset.
fn sun_visibility_foliage(p: vec3<f32>, baked: f32, replace_baked: bool) -> SunVisibility {
    return sun_visibility(p, vec3<f32>(0.0), VOGEL_TAPS_FOLIAGE, baked, replace_baked);
}

// Primary entry points shared across level, terrain, tree, and character shaders.
// `sun_shadow_biased_fallback` scales the geometric normal-offset bias by each cascade's exact texel
// size and replaces baked lightmap sun visibility inside cascade range, smoothly fading back to
// `fallback` beyond the outer cascade (or when shadows are disabled).
fn sun_shadow_biased_fallback(p: vec3<f32>, geometric: vec3<f32>, to_light: vec3<f32>, fallback: f32) -> f32 {
    return sun_shadow_csm_taps_fallback(p, sun_shadow_normal_offset(geometric, to_light), VOGEL_TAPS, fallback);
}

fn sun_shadow_biased(p: vec3<f32>, geometric: vec3<f32>, to_light: vec3<f32>) -> f32 {
    return sun_shadow_biased_fallback(p, geometric, to_light, 1.0);
}

fn sun_shadow(p: vec3<f32>) -> f32 {
    return sun_shadow_csm_taps_fallback(p, vec3<f32>(0.0), VOGEL_TAPS, 1.0);
}

fn sun_shadow_taps(p: vec3<f32>, single: bool) -> f32 {
    return sun_shadow_csm_taps_fallback(p, vec3<f32>(0.0), VOGEL_TAPS, 1.0);
}

// Samples Bevy's shadow cubemap with 12-tap Jimenez-rotated Vogel-disk hardware 2x2 PCF if an
// active shadow-casting indoor/night PointLight matches `light_pos` (within 0.25 m).
// Returns 1.0 immediately outdoors (0 active PointLights) or on non-shadowed lamps.
fn point_light_shadow(world_pos: vec3<f32>, geometric: vec3<f32>, light_pos: vec3<f32>) -> f32 {
    @if(!NO_CUBE_ARRAY_TEXTURES_SUPPORT && AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3) {
        let count = min(arrayLength(&clustered_lights.data), 4u);
        for (var i = 0u; i < count; i += 1u) {
            let cl = &clustered_lights.data[i];
            if (((*cl).flags & 1u) == 0u || ((*cl).flags & 32u) != 0u) {
                continue;
            }
            let diff = (*cl).position_radius.xyz - light_pos;
            if (dot(diff, diff) > 0.0625) {
                continue;
            }
            let to_light = (*cl).position_radius.xyz - world_pos;
            let dist = length(to_light);
            if (dist <= 0.05 || dist >= (*cl).range) {
                return 1.0;
            }
            let abs_tl = abs(to_light);
            let major = max(abs_tl.x, max(abs_tl.y, abs_tl.z));
            let biased = world_pos
                + geometric * ((*cl).shadow_normal_bias * major)
                + (to_light / dist) * (*cl).shadow_depth_bias;
            let frag_ls = biased - (*cl).position_radius.xyz;
            let abs_ls = abs(frag_ls);
            let major_ls = max(abs_ls.x, max(abs_ls.y, abs_ls.z));
            let zw = -major_ls * (*cl).light_custom_data.xy + (*cl).light_custom_data.zw;
            let depth = zw.x / zw.y;
            let dir_n = normalize(frag_ls * vec3<f32>(1.0, 1.0, -1.0));
            let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir_n.y) > 0.9);
            let t = normalize(cross(up, dir_n));
            let b = cross(dir_n, t);
            let rot = interleaved_gradient_noise(floor(screen_pixel_of(world_pos))) * SHADOW_TAU;
            let spread = mix(0.006, 0.016, saturate(dist / max((*cl).range, 1.0)));
            var sum = 0.0;
            for (var k = 0; k < POINT_VOGEL_TAPS; k += 1) {
                let r = sqrt((f32(k) + 0.5) / f32(POINT_VOGEL_TAPS));
                let theta = f32(k) * GOLDEN_ANGLE + rot;
                let sample_dir = dir_n + (t * cos(theta) + b * sin(theta)) * (spread * r);
                sum += textureSampleCompareLevel(
                    point_shadow_textures,
                    point_shadow_textures_comparison_sampler,
                    sample_dir,
                    i32(i),
                    depth,
                );
            }
            let fade = 1.0 - smoothstep((*cl).range * 0.85, (*cl).range, dist);
            return mix(1.0, sum / f32(POINT_VOGEL_TAPS), fade);
        }
    }
    return 1.0;
}
