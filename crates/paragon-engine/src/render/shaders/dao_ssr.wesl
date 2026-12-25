// Real-time screen-space water reflections (SSR) shared by `dao_water.wesl` and
// `dao_flowing_water.wesl`.
//
// Marches reflected rays in view space against Bevy's opaque `DepthPrepass` buffer (automatically
// supporting both single-sample and MSAA cameras via `prepass_utils::prepass_depth`), then refines
// hits with binary search and samples the linear HDR opaque scene snapshot captured between
// `main_opaque_pass_3d` and `main_transparent_pass_3d`. Returns `vec4(linear_hdr_rgb, confidence)`,
// where `confidence` smoothly fades to 0 at screen edges, ray reach, camera-facing rays, and misses
// so DAO's room probe cubemap seamlessly fills any unreflected region.

import paragon_engine::render::shaders::dao_common::interleaved_gradient_noise;
import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

const SSR_STEPS: i32 = 24;
const SSR_REFINE_STEPS: i32 = 4;
const SSR_START_BIAS: f32 = 0.08;
const SSR_MAX_DISTANCE: f32 = 42.0;
const SSR_MAX_WEIGHT: f32 = 0.88;

// Water Fresnel term from eye angle to surface normal; zero when viewed from below.
fn water_fresnel(n_dot_v: f32, power: f32) -> f32 {
    let raw = pow(1.0 - saturate(n_dot_v), power);
    return select(0.0, raw * 0.980000019 + 0.0199999996, n_dot_v >= 0.0);
}

// Smooth screen-border attenuation so reflections fade cleanly back to the room probe cubemap
// before reaching viewport edges.
fn ssr_edge_fade(uv: vec2<f32>) -> f32 {
    let edge_x = min(uv.x, 1.0 - uv.x);
    let edge_y = min(uv.y, 1.0 - uv.y);
    return smoothstep(0.0, 0.08, edge_x) * smoothstep(0.0, 0.12, edge_y);
}

// Projects a Bevy view-space point (camera looking down -Z) into [0, 1] viewport UV.
// Returns `vec3(u, v, valid)` where `valid > 0.5` when the point lies in front of the camera
// and inside the viewport.
fn project_view_to_uv(pos_vs: vec3<f32>) -> vec3<f32> {
    let clip = view.clip_from_view * vec4<f32>(pos_vs, 1.0);
    if (clip.w <= 1e-4) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let ndc = clip.xy / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0;
    return vec3<f32>(uv, select(0.0, 1.0, in_bounds));
}

@if(DEPTH_PREPASS)
fn water_ssr_reflection(
    world_pos: vec3<f32>,
    reflect_dir_world: vec3<f32>,
    frag_pos: vec4<f32>,
    scene_tex: texture_2d<f32>,
    scene_sampler: sampler,
) -> vec4<f32> {
    let tex_dims = textureDimensions(scene_tex);
    if (tex_dims.x <= 1u || tex_dims.y <= 1u) {
        return vec4<f32>(0.0);
    }

    // Clamp steep wave-trough reflections slightly above horizontal when viewing from above the
    // water surface so ripples never march downward into the submerged riverbed.
    var dir_world = reflect_dir_world;
    if (view.world_position.y >= world_pos.y && dir_world.y < 0.02) {
        dir_world = normalize(vec3<f32>(dir_world.x, 0.02, dir_world.z));
    }

    let ray_origin_vs = (view.view_from_world * vec4<f32>(world_pos, 1.0)).xyz;
    let ray_dir_vs = normalize((view.view_from_world * vec4<f32>(dir_world, 0.0)).xyz);

    // Rays reflecting back toward the camera cannot reliably intersect visible geometry.
    let facing_fade = 1.0 - smoothstep(0.0, 0.35, ray_dir_vs.z);
    if (facing_fade <= 1e-3) {
        return vec4<f32>(0.0);
    }

    var end_dist = SSR_MAX_DISTANCE;
    if (ray_dir_vs.z > 1e-4) {
        end_dist = min(end_dist, (-0.15 - ray_origin_vs.z) / ray_dir_vs.z);
    }
    if (end_dist <= SSR_START_BIAS) {
        return vec4<f32>(0.0);
    }

    // Interleaved gradient noise breaks up linear step banding across gentle water ripples.
    let jitter = interleaved_gradient_noise(frag_pos.xy);
    let max_px = vec2<f32>(tex_dims) - vec2<f32>(1.0);

    var prev_t = SSR_START_BIAS;
    var hit = false;
    var hit_t = SSR_START_BIAS;
    var hit_uv = vec2<f32>(0.0);

    for (var i = 0; i < SSR_STEPS; i += 1) {
        let frac = (f32(i) + 0.5 + (jitter - 0.5) * 0.5) / f32(SSR_STEPS);
        let t = mix(SSR_START_BIAS, end_dist, frac * frac);
        let sample_vs = ray_origin_vs + ray_dir_vs * t;
        let proj = project_view_to_uv(sample_vs);
        if (proj.z < 0.5) {
            break;
        }
        let px = clamp(view.main_pass_viewport.xy + proj.xy * view.main_pass_viewport.zw, vec2<f32>(0.0), max_px);
        let raw_depth = prepass_utils::prepass_depth(vec4<f32>(px, 0.0, 0.0), 0u);
        if (raw_depth > 1e-6) {
            let scene_z = depth_ndc_to_view_z(raw_depth);
            // View space looks down -Z, so `scene_z - sample_vs.z > 0` means the ray passed behind the surface.
            let diff = scene_z - sample_vs.z;
            let step_len = max(t - prev_t, 0.15);
            let thickness = max(0.35, step_len * 1.4 + (-scene_z) * 0.025);
            if (diff > 0.0 && diff < thickness) {
                // Binary search refinement between [prev_t, t] to tighten shoreline and bridge edges.
                var lo = prev_t;
                var hi = t;
                var best_t = t;
                var best_uv = proj.xy;
                for (var r = 0; r < SSR_REFINE_STEPS; r += 1) {
                    let mid = 0.5 * (lo + hi);
                    let mid_vs = ray_origin_vs + ray_dir_vs * mid;
                    let mid_proj = project_view_to_uv(mid_vs);
                    if (mid_proj.z < 0.5) {
                        hi = mid;
                        continue;
                    }
                    let mid_px = clamp(view.main_pass_viewport.xy + mid_proj.xy * view.main_pass_viewport.zw, vec2<f32>(0.0), max_px);
                    let mid_raw = prepass_utils::prepass_depth(vec4<f32>(mid_px, 0.0, 0.0), 0u);
                    if (mid_raw > 1e-6 && (depth_ndc_to_view_z(mid_raw) - mid_vs.z) > 0.0) {
                        hi = mid;
                        best_t = mid;
                        best_uv = mid_proj.xy;
                    } else {
                        lo = mid;
                    }
                }
                hit = true;
                hit_t = best_t;
                hit_uv = best_uv;
                break;
            }
        }
        prev_t = t;
    }

    if (!hit) {
        return vec4<f32>(0.0);
    }

    let edge_fade = ssr_edge_fade(hit_uv);
    let dist_fade = 1.0 - smoothstep(SSR_MAX_DISTANCE * 0.65, SSR_MAX_DISTANCE, hit_t);
    let confidence = saturate(edge_fade * dist_fade * facing_fade) * SSR_MAX_WEIGHT;
    if (confidence <= 1e-3) {
        return vec4<f32>(0.0);
    }

    let scene_uv = (view.main_pass_viewport.xy + hit_uv * view.main_pass_viewport.zw) / vec2<f32>(tex_dims);
    let color = max(textureSampleLevel(scene_tex, scene_sampler, scene_uv, 0.0).rgb, vec3<f32>(0.0));
    return vec4<f32>(color, confidence);
}

@else
fn water_ssr_reflection(
    world_pos: vec3<f32>,
    reflect_dir_world: vec3<f32>,
    frag_pos: vec4<f32>,
    scene_tex: texture_2d<f32>,
    scene_sampler: sampler,
) -> vec4<f32> {
    return vec4<f32>(0.0);
}

struct WaterRefraction {
    colour: vec3<f32>,
    shore_fade: f32,
    has_scene: f32,
    depth: f32,
};

const WATER_SHORE_FADE_METERS: f32 = 0.28;
const WATER_REFRACTION_MAX_UV: f32 = 0.018;

@if(DEPTH_PREPASS)
fn water_refraction_and_shore(
    world_pos: vec3<f32>,
    wave_offset_world: vec3<f32>,
    frag_pos: vec4<f32>,
    scene_tex: texture_2d<f32>,
    scene_sampler: sampler,
) -> WaterRefraction {
    var out: WaterRefraction;
    out.colour = vec3<f32>(0.0);
    out.shore_fade = 1.0;
    out.has_scene = 0.0;
    out.depth = 100.0;

    let water_z = -(view.view_from_world * vec4<f32>(world_pos, 1.0)).z;
    let raw_depth = prepass_utils::prepass_depth(frag_pos, 0u);
    if (raw_depth > 1e-6) {
        let scene_z = -depth_ndc_to_view_z(raw_depth);
        out.depth = max(scene_z - water_z, 0.0);
    }
    out.shore_fade = smoothstep(0.0, WATER_SHORE_FADE_METERS, out.depth);

    let tex_dims = textureDimensions(scene_tex);
    if (tex_dims.x <= 1u || tex_dims.y <= 1u) {
        return out;
    }

    let dims_f = vec2<f32>(tex_dims);
    let base_uv = frag_pos.xy / dims_f;
    let ripple_vs = (view.view_from_world * vec4<f32>(wave_offset_world, 0.0)).xy;
    let depth_scale = saturate(out.depth / 1.2);
    let dist_scale = clamp(6.0 / max(water_z, 1.0), 0.25, 1.0);
    let uv_offset = clamp(
        vec2<f32>(ripple_vs.x, -ripple_vs.y) * (0.045 * depth_scale * dist_scale),
        vec2<f32>(-WATER_REFRACTION_MAX_UV),
        vec2<f32>(WATER_REFRACTION_MAX_UV),
    );
    // A bilinear tap on the viewport boundary would include the adjoining bar.
    let inset = vec2<f32>(0.5);
    let refr_px = view.main_pass_viewport.xy + clamp(
        frag_pos.xy - view.main_pass_viewport.xy + uv_offset * view.main_pass_viewport.zw,
        inset, view.main_pass_viewport.zw - inset,
    );
    let refr_uv = refr_px / dims_f;
    let refr_raw = prepass_utils::prepass_depth(vec4<f32>(refr_px, 0.0, 0.0), 0u);

    var sample_uv = refr_uv;
    var sample_depth = out.depth;
    if (refr_raw > 1e-6) {
        let refr_z = -depth_ndc_to_view_z(refr_raw);
        if (refr_z < water_z + 0.02) {
            sample_uv = base_uv;
        } else {
            sample_depth = max(refr_z - water_z, 0.0);
        }
    }

    let bg = max(textureSampleLevel(scene_tex, scene_sampler, sample_uv, 0.0).rgb, vec3<f32>(0.0));
    let transmittance = exp(-sample_depth * 0.22);
    let tint = mix(vec3<f32>(0.55, 0.72, 0.78), vec3<f32>(1.0), transmittance);
    out.colour = bg * tint;
    out.has_scene = 1.0;
    return out;
}

@else
fn water_refraction_and_shore(
    world_pos: vec3<f32>,
    wave_offset_world: vec3<f32>,
    frag_pos: vec4<f32>,
    scene_tex: texture_2d<f32>,
    scene_sampler: sampler,
) -> WaterRefraction {
    var out: WaterRefraction;
    out.colour = vec3<f32>(0.0);
    out.shore_fade = 1.0;
    out.has_scene = 0.0;
    out.depth = 100.0;
    return out;
}

// Composites water surface colour over refracted scene background when available, preserving soft shore fade.
fn water_composite_surface(surface_rgb: vec3<f32>, surface_alpha: f32, refr: WaterRefraction) -> vec4<f32> {
    if (refr.has_scene > 0.5) {
        return vec4<f32>(mix(refr.colour, surface_rgb, surface_alpha), refr.shore_fade);
    }
    return vec4<f32>(surface_rgb, surface_alpha * refr.shore_fade);
}
