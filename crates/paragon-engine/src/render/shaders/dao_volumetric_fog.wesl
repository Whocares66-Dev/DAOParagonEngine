// Real-Time Shadowed 3D Volumetric Fog running in Core3d after XeGTAO and before Sun Shafts /
// Distance Blur / HDR Bloom.
//
// Two MSAA-compatible linear HDR passes (`@if(VOLUMETRIC_FOG_MSAA)`):
// 1. `volumetric_fog_march`     -> Half-res Rgba16Float (`inscatter.rgb`, `transmittance`):
//    40-step stratified 3D raymarch sampling Bevy's 3-cascade directional shadow maps inside live
//    cascade reach and smoothly handing off to a one-shot full-level 1024x1024 static macro
//    sun-depth map beyond Cascade 2 (out to 440m), with height-layered valley mist, drifting
//    3-octave 3D world-space fog banks, soft scattering penumbra, dual-lobe Henyey-Greenstein
//    phase, and AgX-aware energy-conserving integration.
// 2. `volumetric_fog_composite` -> ViewTarget HDR (`scene * transmittance + inscatter`):
//    5x5 wide-stride depth-aware bilateral upsample smoothing raymarch & penumbra jitter while
//    keeping foreground silhouettes (pine needles, roofs, armor) razor sharp.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_pbr::render::mesh_view_bindings::{
    view,
    lights,
    globals,
    directional_shadow_textures,
    directional_shadow_textures_comparison_sampler,
};

struct VolumetricFogUniform {
    // x: lens_x = 2 / clip_from_view[0].x
    // y: lens_y = 2 / clip_from_view[1].y
    // z: proj_c22 = clip_from_view[2].z
    // w: proj_c32 = clip_from_view[3].z
    lens_proj: vec4<f32>,
    // xy: camera origin, zw: camera size in target UV
    viewport: vec4<f32>,
    // rgb: linear HDR AgX-aware sun scatter color * sun_scatter_gain, w: HG phase g
    sun_color_g: vec4<f32>,
    // rgb: sky-lit shadowed ambient mist color * ambient_gain, w: base density (1/m)
    ambient_density: vec4<f32>,
    // x: height_falloff (1/m), y: reference valley elevation y0 (Bevy Y, m), z: start_dist (m), w: sky_depth_threshold
    height_params: vec4<f32>,
    // x: 1.0 / half_width, y: 1.0 / half_height, z: max_march_dist (m), w: min_transmittance
    march_params: vec4<f32>,
    // x: steps as f32, y: tactical_keep (0..1), zw: unused
    step_params: vec4<f32>,
    // Reverse-Z orthographic sun projection for the one-shot full-level static macro shadow map.
    macro_clip_from_world: mat4x4<f32>,
    // x: macro shadow texel size (m), y: 1.0 when macro shadow map is valid else 0.0, zw: unused
    macro_texel_valid: vec4<f32>,
    // xyz: unit vector toward sun in Bevy world space, w: 1.0 to sample live cascades else 0.0 (room outdoor)
    sun_dir_flags: vec4<f32>,
};

@if(VOLUMETRIC_FOG_MSAA)
@group(1) @binding(0) var depth_tex: texture_depth_multisampled_2d;
@else
@group(1) @binding(0) var depth_tex: texture_depth_2d;
@group(1) @binding(1) var<uniform> u: VolumetricFogUniform;
@group(1) @binding(2) var vol_tex: texture_2d<f32>;
@group(1) @binding(3) var vol_sampler: sampler;
@group(1) @binding(4) var macro_shadow_tex: texture_depth_2d;
@group(1) @binding(5) var macro_shadow_sampler: sampler_comparison;

const VOL_SKY_DEPTH: f32 = 10000.0;
const VOL_BILATERAL_SHARPNESS: f32 = 1.35;
const VOL_PI: f32 = 3.14159265;
const VOL_TAU: f32 = 6.2831853;
const VOL_GOLDEN_ANGLE: f32 = 2.39996323;

fn ign(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

fn hash31(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn value_noise_3d(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let n000 = hash31(i + vec3<f32>(0.0, 0.0, 0.0));
    let n100 = hash31(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3<f32>(1.0, 1.0, 1.0));
    let nx00 = mix(n000, n100, s.x);
    let nx10 = mix(n010, n110, s.x);
    let nx01 = mix(n001, n101, s.x);
    let nx11 = mix(n011, n111, s.x);
    let nxy0 = mix(nx00, nx10, s.y);
    let nxy1 = mix(nx01, nx11, s.y);
    return mix(nxy0, nxy1, s.z);
}

// 3-octave drifting 3D world-space mist & cloud-bank density modulator.
// Combines a smooth atmospheric depth haze base (0.52) with billowing landscape-scale fog banks
// (~70m) and curling wispy tendrils (~25m & ~12m) that cling to valleys, tree lines, and ridges.
fn mist_noise_3d(p_world: vec3<f32>) -> vec2<f32> {
    let drift = vec3<f32>(0.55, 0.03, 0.35) * globals.time;
    let q_bank = (p_world + drift) * 0.014;
    let n1 = value_noise_3d(q_bank);
    let n2 = value_noise_3d(q_bank * 2.65 + vec3<f32>(17.3, 31.1, 9.7));
    let n3 = value_noise_3d(q_bank * 5.85 + vec3<f32>(43.7, 11.9, 27.4));
    let fbm = 0.56 * n1 + 0.30 * n2 + 0.14 * n3;
    let bank = smoothstep(0.36, 0.78, fbm);
    let density_mod = 0.52 + 1.55 * bank;
    return vec2<f32>(density_mod, bank);
}

fn hg_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 1e-4);
    return (1.0 - g2) / (4.0 * VOL_PI * denom * sqrt(denom));
}

fn sample_target_uv(uv: vec2<f32>, texel: vec2<f32>) -> vec2<f32> {
    let inset = min(0.5 * texel, 0.5 * u.viewport.zw);
    return u.viewport.xy + clamp(uv * u.viewport.zw, inset, u.viewport.zw - inset);
}

fn raw_depth_uv(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_tex));
    let target_uv = sample_target_uv(uv, vec2<f32>(1.0) / size);
    return textureLoad(depth_tex, vec2<i32>(target_uv * size), 0);
}

fn linear_depth_from_raw(raw: f32) -> f32 {
    if (raw <= u.height_params.w) {
        return VOL_SKY_DEPTH;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
}

fn linear_depth_uv(uv: vec2<f32>) -> f32 {
    return linear_depth_from_raw(raw_depth_uv(uv));
}

// Samples the one-shot full-level static macro sun-depth map (mountains, cliffs, bridges, arches,
// castles out to ~440m) using Bevy's reverse-Z comparison convention.
fn sample_macro_shadow(p_soft: vec3<f32>, sun_dir_ws: vec3<f32>) -> f32 {
    if (u.macro_texel_valid.y < 0.5) {
        return 0.25;
    }
    let texel = max(u.macro_texel_valid.x, 0.05);
    let biased = p_soft + sun_dir_ws * (texel * 2.5);
    let clip = u.macro_clip_from_world * vec4<f32>(biased, 1.0);
    let uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;
    let depth = clip.z;
    if (uv.x <= 0.005 || uv.x >= 0.995 || uv.y <= 0.005 || uv.y >= 0.995 || depth <= 0.0 || depth >= 1.0) {
        return 0.25;
    }
    return textureSampleCompareLevel(macro_shadow_tex, macro_shadow_sampler, uv, depth);
}

// Samples Bevy's live 3-cascade directional shadow maps inside cascade reach and hands off
// smoothly across the outer 22% of Cascade 2 to the static full-level macro sun-depth map.
fn volumetric_sun_visibility(
    p_world: vec3<f32>,
    dist: f32,
    sun_dir_ws: vec3<f32>,
    sun_tangent: vec3<f32>,
    sun_bitangent: vec3<f32>,
    penumbra_angle: f32,
    penumbra_rad: f32,
) -> f32 {
    // Perturb perpendicular to the sun ray by a distance-scaled scattering disc (0.65m..3.4m) so
    // tree trunks, roofs, and bridge arches cast soft velvety light gradients rather than hard lines.
    let spread = mix(0.65, 3.4, smoothstep(10.0, 110.0, dist)) * sqrt(penumbra_rad);
    let p_soft = p_world + (sun_tangent * cos(penumbra_angle) + sun_bitangent * sin(penumbra_angle)) * spread;

    // Room-based outdoor levels (e.g. Denerim Market) have a straight-down character shadow light
    // instead of an outdoor sun cascade, so sample the full-level static macro sun-depth map directly.
    if (u.sun_dir_flags.w < 0.5 || lights.n_directional_lights == 0u || (lights.directional_lights[0].flags & 1u) == 0u) {
        return sample_macro_shadow(p_soft, sun_dir_ws);
    }
    let sun = &lights.directional_lights[0];
    let num_cascades = (*sun).num_cascades;
    if (num_cascades == 0u) {
        return sample_macro_shadow(p_soft, sun_dir_ws);
    }

    let max_reach = (*sun).cascades[num_cascades - 1u].far_bound;
    if (dist >= max_reach) {
        return sample_macro_shadow(p_soft, sun_dir_ws);
    }

    for (var c = 0u; c < num_cascades; c += 1u) {
        let cascade = &(*sun).cascades[c];
        let texel = max((*cascade).texel_size, 0.002);
        let biased = p_soft + (*sun).direction_to_light * (texel * 2.0);
        let clip = (*cascade).clip_from_world * vec4<f32>(biased, 1.0);
        let uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;
        let depth = clip.z;
        if (uv.x > 0.015 && uv.x < 0.985 && uv.y > 0.015 && uv.y < 0.985 && depth > 0.0 && depth < 1.0) {
            let layer = i32((*sun).depth_texture_base_index + c);
            let live_vis = textureSampleCompareLevel(
                directional_shadow_textures,
                directional_shadow_textures_comparison_sampler,
                uv,
                layer,
                depth,
            );
            // Inside the outer 22% of Cascade 2, blend smoothly into the full-level macro shadow map.
            if (dist > max_reach * 0.78) {
                let macro_vis = sample_macro_shadow(p_soft, sun_dir_ws);
                let fade = smoothstep(max_reach * 0.78, max_reach, dist);
                return mix(live_vis, macro_vis, fade);
            }
            // Also combine with macro shadow inside live reach so distant mountains up-sun that were
            // culled from live cascades still shadow the valley floor accurately.
            if (u.macro_texel_valid.y >= 0.5) {
                return min(live_vis, sample_macro_shadow(p_soft, sun_dir_ws));
            }
            return live_vis;
        }
    }
    return sample_macro_shadow(p_soft, sun_dir_ws);
}

@fragment
fn volumetric_fog_march(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.uv - u.viewport.xy) / u.viewport.zw;
    let steps = i32(u.step_params.x);
    let base_density = u.ambient_density.w * u.step_params.y;
    if (any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) || steps <= 0 || base_density <= 1e-6) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    // Reconstruct world-space ray direction (Bevy right-handed -Z forward).
    let dir_vs = vec3<f32>(
        (uv.x - 0.5) * u.lens_proj.x,
        (0.5 - uv.y) * u.lens_proj.y,
        -1.0,
    );
    let ray_len_per_z = length(dir_vs);
    let dir_vs_unit = dir_vs / ray_len_per_z;
    let ray_dir_ws = normalize((view.world_from_view * vec4<f32>(dir_vs_unit, 0.0)).xyz);

    let z_depth = linear_depth_uv(uv);
    let is_sky = z_depth >= VOL_SKY_DEPTH * 0.5;
    let max_dist = u.march_params.z;
    let start_dist = u.height_params.z;
    let sky_march_dist = min(max_dist, 240.0);
    let scene_dist = select(z_depth * ray_len_per_z, sky_march_dist, is_sky);
    let t_end = min(scene_dist, max_dist);
    if (t_end <= start_dist) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    // Gently thin rays pointing high into the upper sky identically for sky and geometry so openings
    // (such as bridge arches) never produce a cutout seam against surrounding stone.
    let elevation_fade = smoothstep(0.48, 0.05, ray_dir_ws.y);
    if (elevation_fade <= 1e-4) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    var sun_dir_ws = normalize(u.sun_dir_flags.xyz);
    if (u.sun_dir_flags.w >= 0.5 && lights.n_directional_lights > 0u) {
        sun_dir_ws = normalize(lights.directional_lights[0].direction_to_light);
    }
    let sun_up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sun_dir_ws.y) > 0.92);
    let sun_tangent = normalize(cross(sun_up, sun_dir_ws));
    let sun_bitangent = cross(sun_dir_ws, sun_tangent);

    let cos_theta = dot(ray_dir_ws, sun_dir_ws);
    // Balanced forward-scattering lobe (~3x warmer/brighter sunward vs anti-sun, capped so looking
    // toward the sun never washes distant mountains brighter than the sky behind them).
    let phase_fwd = hg_phase(cos_theta, u.sun_color_g.w);
    let phase_iso = hg_phase(cos_theta, 0.10);
    let phase_raw = (0.70 * phase_fwd + 0.30 * phase_iso) * (4.0 * VOL_PI * 0.34);
    let phase = phase_raw / (1.0 + phase_raw * 0.45);
    // Subtle multiple-scattering floor so shadowed cliffs & canyons stay dramatically dark and
    // moody right beside sunlit golden openings.
    let ms_floor = mix(0.06, 0.16, smoothstep(0.82, 0.98, cos_theta));

    let jitter = ign(in.position.xy);
    let penumbra_seed = ign(in.position.xy + vec2<f32>(23.0, 41.0));
    let inv_steps = 1.0 / f32(steps);
    let h_falloff = u.height_params.x;
    let y0 = u.height_params.y;
    let eye = view.world_position;

    var accum_light = vec3<f32>(0.0);
    var transmittance = 1.0;

    for (var i = 0; i < 48; i++) {
        if (i >= steps || transmittance < 0.02) {
            break;
        }
        let s0 = f32(i) * inv_steps;
        let s1 = f32(i + 1) * inv_steps;
        let t0 = mix(start_dist, t_end, mix(s0, s0 * s0, 0.55));
        let t1 = mix(start_dist, t_end, mix(s1, s1 * s1, 0.55));
        let step_len = max(t1 - t0, 0.0);
        if (step_len <= 1e-4) {
            continue;
        }
        let t_mid = mix(t0, t1, jitter);

        let p_world = eye + ray_dir_ws * t_mid;
        let h_above = max(p_world.y - y0, 0.0);
        // Heavier mist in valleys & cliff bases, thinning smoothly at higher elevation (0.12 floor)
        // so distant skylines (Denerim towers, Redcliffe Castle, Lothering peaks) get atmospheric
        // depth without washing out white while lowlands stay richly misty.
        let height_density = 0.12 + 0.88 * exp(-h_falloff * h_above);
        let mist = mist_noise_3d(p_world);
        let noise_mod = mist.x;
        let bank_wisp = mist.y;
        let near_ramp = smoothstep(start_dist, start_dist + 32.0, t_mid);
        // Smoothly taper volumetric density past mid-range so far vista mountains (which already
        // carry DAO's vanilla SCENE_FOG) never double-fog into a white washout.
        let far_taper = smoothstep(max_dist, max_dist * 0.52, t_mid);
        let density = base_density * height_density * noise_mod * near_ramp * far_taper * elevation_fade;

        if (density <= 1e-6) {
            continue;
        }

        let p_angle = f32(i) * VOL_GOLDEN_ANGLE + penumbra_seed * VOL_TAU;
        let p_rad = fract(penumbra_seed + f32(i) * 0.61803399);
        let vis = volumetric_sun_visibility(p_world, t_mid, sun_dir_ws, sun_tangent, sun_bitangent, p_angle, p_rad);
        let vis_ms = mix(ms_floor, 1.0, vis);
        let sigma_t = density;
        let step_trans = exp(-sigma_t * step_len);

        let wisp_lift = 1.0 + 0.35 * bank_wisp;
        let scatter_radiance =
            (u.sun_color_g.rgb * (phase * vis_ms * wisp_lift) + u.ambient_density.rgb * (0.85 + 0.30 * bank_wisp))
                * density;
        let step_integral = (scatter_radiance - scatter_radiance * step_trans) / max(sigma_t, 1e-5);

        accum_light += transmittance * step_integral;
        transmittance *= step_trans;
    }

    // Keep accumulated linear fog strictly below dao_frame.wesl's AgX highlight bleaching knee (0.50)
    // via hue-preserving peak compression (1:1 at low density, asymptote ~0.46) so sunlit mist stays
    // rich and distant mountains never wash out white even at 100%.
    let peak = max(accum_light.r, max(accum_light.g, accum_light.b));
    if (peak > 1e-5) {
        let compressed_peak = peak / (1.0 + peak * 2.15);
        accum_light *= compressed_peak / peak;
    }

    transmittance = max(transmittance, u.march_params.w);
    if (is_sky) {
        transmittance = mix(transmittance, 1.0, 0.55);
    }
    return vec4<f32>(accum_light, transmittance);
}

@fragment
fn volumetric_fog_composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.uv - u.viewport.xy) / u.viewport.zw;
    if (any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0))) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let center_depth = linear_depth_uv(uv);
    let half_texel = u.march_params.xy;
    // 5x5 wide-stride bilateral gather smooths raymarch & penumbra-disc jitter into silky atmospheric
    // volumes while preserving crisp foreground silhouettes (pine branches, roofs, armor).
    let blur_stride = half_texel * 1.5;
    let inv_depth_scale = VOL_BILATERAL_SHARPNESS / max(center_depth * 0.14, 1.5);

    var accum = vec4<f32>(0.0);
    var weight_sum = 0.0;
    for (var dy = -2; dy <= 2; dy++) {
        for (var dx = -2; dx <= 2; dx++) {
            let offset = vec2<f32>(f32(dx), f32(dy)) * blur_stride;
            let sample_uv = clamp(uv + offset, vec2<f32>(0.0), vec2<f32>(1.0));
            let target_uv = sample_target_uv(sample_uv, half_texel);
            let tap_vol = textureSampleLevel(vol_tex, vol_sampler, target_uv, 0.0);
            let tap_depth = linear_depth_uv(sample_uv);

            let r2 = f32(dx * dx + dy * dy);
            let spatial_w = exp(-r2 * 0.24);
            let depth_w = exp(-abs(tap_depth - center_depth) * inv_depth_scale);
            let w = spatial_w * depth_w;
            accum += tap_vol * w;
            weight_sum += w;
        }
    }

    let resolved = accum / max(weight_sum, 1e-4);
    let inscatter = max(resolved.rgb, vec3<f32>(0.0));
    let transmittance = clamp(resolved.a, u.march_params.w, 1.0);
    // Hardware blend (One, SrcAlpha): destination = inscatter * 1.0 + scene * transmittance.
    return vec4<f32>(inscatter, transmittance);
}
