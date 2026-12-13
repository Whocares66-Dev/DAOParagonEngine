// Ground-Truth Ambient Occlusion (Jimenez et al. 2016 / Intel XeGTAO), ported from
// DAOElgaraShaders (occlusion.hlsl + occlusion_blur.hlsl) to Bevy's reverse-Z depth buffer
// and linear HDR view target, upgraded with screen-space sun contact shadows and subtle
// color-tinted indirect bounce (lightweight SSGI).
//
// Three passes:
// 1. `gtao_trace`             -> Rgba16Float scratch A (full-res <= 1080p, half-res > 1080p)
//                                (.rgb = subtle multi-bounce indirect radiance,
//                                 .a   = combined XeGTAO * contact shadow visibility)
// 2. `gtao_blur_h`            -> Rgba16Float scratch B (9-tap depth-aware horizontal bilateral blur)
// 3. `gtao_blur_v_composite`  -> ViewTarget HDR        (full-res vertical bilateral blur / depth-aware
//                                upsample + emissive-safe AO/contact multiply + subtle indirect bounce add)

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_common::{linear_to_srgb_extended, srgb_to_linear_extended};

struct GtaoUniform {
    // x: lens_x = 2 / clip_from_view[0].x
    // y: lens_y = 2 / clip_from_view[1].y
    // z: proj_c22 = clip_from_view[2].z
    // w: proj_c32 = clip_from_view[3].z
    lens_proj: vec4<f32>,
    // xy: camera origin, zw: camera size in target UV.
    viewport: vec4<f32>,
    // x: strength exponent
    // y: world-space search radius in meters
    // z: 1.0 / ao_scratch_width
    // w: 1.0 / ao_scratch_height
    params: vec4<f32>,
    // xyz: unit direction pointing toward the outdoor sun in GTAO view space (+X right, +Y up, +Z into screen)
    // w:   > 0.0 when an outdoor directional sun is active; 0.0 indoors
    sun_view_dir: vec4<f32>,
    // xyz: dominant nearby indoor/night practical light position in GTAO view space (+X right, +Y up, +Z into screen)
    // w:   light reach in meters (> 0.0 indoors when a practical light is nearby; 0.0 outdoors)
    point_view_pos: vec4<f32>,
    // x: contact shadow max darkening strength (0..1)
    // y: contact shadow base world-space range in meters
    // z: subtle indirect bounce composite gain
    // w: reserved
    lighting: vec4<f32>,
    // xyz: level fog colour in working linear RGB; w: squared fog intensity (SceneFogRow::colour)
    fog_colour: vec4<f32>,
    // x: 1.0 - fog_cap; y: > 0.0 when level fog is active (SceneFogRow::params)
    fog_params: vec4<f32>,
};

@if(GTAO_MSAA)
@group(0) @binding(0) var depth_tex: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var depth_tex: texture_depth_2d;

@group(0) @binding(1) var<uniform> u: GtaoUniform;
@group(0) @binding(2) var ao_tex: texture_2d<f32>;
@group(0) @binding(3) var ao_sampler: sampler;
@group(0) @binding(4) var scene_tex: texture_2d<f32>;

const GTAO_FAR: f32 = 60.0;
const GTAO_SKY_DEPTH: f32 = 10000.0;
const GTAO_SLICES: i32 = 4;
const GTAO_STEPS: i32 = 3;
const GTAO_MOST_OF_SCREEN: f32 = 0.2;
const GTAO_FALLOFF: f32 = 0.615;
const GTAO_LEAST: f32 = 0.40;
const GTAO_THIN: f32 = 2.0;
const GTAO_PI: f32 = 3.14159265;
const GTAO_HALF_PI: f32 = 1.57079633;
const GTAO_BLUR_REACH: i32 = 4;
const GTAO_BLUR_SHARPNESS: f32 = 40.0;

const CONTACT_STEPS: i32 = 9;
const CONTACT_FADE_START: f32 = 25.0;
const CONTACT_FADE_END: f32 = 35.0;
const CONTACT_VIS_FLOOR: f32 = 0.28;

const BOUNCE_RADIANCE_CAP: f32 = 3.0;
const BOUNCE_FADE_START: f32 = 20.0;
const BOUNCE_FADE_END: f32 = 40.0;
const BOUNCE_COS_MIN: f32 = 0.08;

fn raw_depth_at(px: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(depth_tex));
    let origin = vec2<i32>(round(u.viewport.xy * vec2<f32>(size)));
    let extent = vec2<i32>(round(u.viewport.zw * vec2<f32>(size)));
    if (any(px < origin) || any(px >= origin + extent)) {
        return 0.0;
    }
    return textureLoad(depth_tex, px, 0);
}

fn linear_depth_from_raw(raw: f32) -> f32 {
    if (raw <= 1e-6) {
        return GTAO_SKY_DEPTH;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
}

fn linear_depth_px(px: vec2<i32>) -> f32 {
    return linear_depth_from_raw(raw_depth_at(px));
}

fn linear_depth_uv(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_tex));
    let px = vec2<i32>(floor(uv * size));
    return linear_depth_px(px);
}

// Deterministic mapping from an AO scratch texel to its corresponding full-res depth pixel.
// Exact 1:1 identity when `ao_size == depth_size`, and shared across trace, blur_h, and
// blur_v_composite so bilateral depth comparisons never drift across half-res texel boundaries.
fn depth_px_for_ao(ao_px: vec2<i32>, ao_size: vec2<i32>, depth_size: vec2<i32>) -> vec2<i32> {
    let clamped = clamp(ao_px, vec2<i32>(0), ao_size - vec2<i32>(1));
    let mapped = ((clamped * 2 + vec2<i32>(1)) * depth_size) / (ao_size * 2);
    return clamp(mapped, vec2<i32>(0), depth_size - vec2<i32>(1));
}

// View-space point at exact depth pixel center: x right, y up, z into the screen, in meters.
fn view_point_px(px: vec2<i32>, depth_size: vec2<i32>) -> vec3<f32> {
    let depth = linear_depth_px(px);
    let target_uv = (vec2<f32>(px) + vec2<f32>(0.5)) / vec2<f32>(depth_size);
    let uv = (target_uv - u.viewport.xy) / u.viewport.zw;
    return vec3<f32>((uv.x - 0.5) * u.lens_proj.x, (0.5 - uv.y) * u.lens_proj.y, 1.0) * depth;
}

// View-space point: x right, y up, z into the screen, in meters.
fn view_point(uv: vec2<f32>) -> vec3<f32> {
    let depth = linear_depth_uv(u.viewport.xy + uv * u.viewport.zw);
    return vec3<f32>((uv.x - 0.5) * u.lens_proj.x, (0.5 - uv.y) * u.lens_proj.y, 1.0) * depth;
}

// Minimum-depth-discontinuity surface tangent along one screen axis so silhouettes never
// produce false normals or dark fringes around character outlines.
fn surface_along(here: vec3<f32>, before: vec3<f32>, after: vec3<f32>) -> vec3<f32> {
    let back = here - before;
    let on = after - here;
    return select(on, back, abs(back.z) < abs(on.z));
}

// Horizon cosine contribution with XeGTAO thin-occluder thickness compensation.
fn horizon_cos(to: vec3<f32>, view_dir: vec3<f32>, normal: vec3<f32>, low: f32, radius: f32, rise: f32) -> f32 {
    let far = length(to);
    let along = dot(to, view_dir);
    let range = GTAO_FALLOFF * radius;
    var counts = saturate((radius - length(to + view_dir * (along * GTAO_THIN))) / max(range, 1e-5));
    counts = select(0.0, counts, dot(to, normal) > rise);
    return mix(low, dot(to / max(far, 1e-5), view_dir), counts);
}

// Closed-form cosine-weighted visibility integral over one half-slice horizon arc.
fn horizon_arc(horizon: f32, n: f32, cos_n: f32) -> f32 {
    let h = n + clamp(horizon - n, -GTAO_HALF_PI, GTAO_HALF_PI);
    return (cos_n + 2.0 * h * sin(n) - cos(2.0 * h - n)) * 0.25;
}

// Gathers subtle indirect bounce radiance from a nearby horizon sample already fetched by XeGTAO.
// Uses hue-preserving HDR clamping to prevent fireflies and hemisphere cosine + proximity weighting
// so flat planes do not self-bounce and sky/distant geometry never bleeds onto foreground silhouettes.
fn bounce_sample(
    sample_uv: vec2<f32>,
    sample_pos: vec3<f32>,
    here: vec3<f32>,
    normal: vec3<f32>,
    bounce_radius: f32,
) -> vec3<f32> {
    if (sample_pos.z >= GTAO_FAR
        || sample_uv.x <= 0.0
        || sample_uv.x >= 1.0
        || sample_uv.y <= 0.0
        || sample_uv.y >= 1.0) {
        return vec3<f32>(0.0);
    }
    let to = sample_pos - here;
    let dist = length(to);
    if (dist <= 1e-4 || dist >= bounce_radius) {
        return vec3<f32>(0.0);
    }
    let cos_receiver = dot(to / dist, normal);
    if (cos_receiver <= BOUNCE_COS_MIN) {
        return vec3<f32>(0.0);
    }
    let dist_w = 1.0 - dist / bounce_radius;
    let prox = dist_w * dist_w;
    let half_texel = vec2<f32>(0.5) / vec2<f32>(textureDimensions(scene_tex));
    let target_uv = u.viewport.xy + clamp(sample_uv * u.viewport.zw, half_texel, u.viewport.zw - half_texel);
    let raw = max(textureSampleLevel(scene_tex, ao_sampler, target_uv, 0.0).rgb, vec3<f32>(0.0));
    let peak = max(raw.r, max(raw.g, raw.b));
    let clamped = raw * (BOUNCE_RADIANCE_CAP / max(peak, BOUNCE_RADIANCE_CAP));
    return clamped * (cos_receiver * prox);
}

// Screen-space contact shadow (micro-shadow) raymarch along the outdoor sun direction or the
// dominant nearby indoor/night practical light in view space.
// Returns visibility in [1 - contact_strength, 1.0]; returns 1.0 when unlit or beyond fade distance.
fn contact_shadow(here: vec3<f32>, normal: vec3<f32>, jitter: f32) -> f32 {
    if (u.lighting.x <= 0.0 || here.z >= CONTACT_FADE_END) {
        return 1.0;
    }

    var light_vs = vec3<f32>(0.0);
    var light_atten = 1.0;
    // Gracefully scale ray reach with camera distance: fine ~0.08-0.15 m for close-up
    // conversation faces, expanding smoothly to base contact_range (~0.42-0.62 m) at mid-range.
    var ray_len = clamp(here.z * 0.075, 0.08, u.lighting.y);

    if (u.sun_view_dir.w > 0.0) {
        light_vs = u.sun_view_dir.xyz;
    } else if (u.point_view_pos.w > 0.0) {
        let to_light = u.point_view_pos.xyz - here;
        let light_dist = length(to_light);
        if (light_dist <= 0.08 || light_dist >= u.point_view_pos.w) {
            return 1.0;
        }
        light_vs = to_light / light_dist;
        let fall = cos(saturate(light_dist / u.point_view_pos.w) * GTAO_HALF_PI);
        light_atten = fall * fall;
        ray_len = min(ray_len, light_dist * 0.85);
    } else {
        return 1.0;
    }

    let n_dot_l = dot(normal, light_vs);
    if (n_dot_l <= 0.05) {
        return 1.0;
    }

    let dist_fade = 1.0 - smoothstep(CONTACT_FADE_START, CONTACT_FADE_END, here.z);
    let facing_fade = smoothstep(0.05, 0.18, n_dot_l);

    let origin = here + normal * (0.004 + 0.0025 * here.z);
    let depth_bias = 0.004 + 0.002 * here.z + (1.0 - n_dot_l) * 0.015 * ray_len;
    let max_thickness = max(0.06, ray_len * 0.45) + 0.015 * here.z;
    let bias_soft_end = depth_bias + 0.015 + 0.003 * here.z;
    let lens_x = u.lens_proj.x;
    let lens_y = u.lens_proj.y;

    var occluded = 0.0;
    for (var i = 0; i < CONTACT_STEPS; i += 1) {
        let t = (f32(i) + 0.15 + 0.85 * jitter) / f32(CONTACT_STEPS);
        let sample_pos = origin + light_vs * (t * ray_len);
        if (sample_pos.z <= 1e-4) {
            break;
        }
        let sample_uv = vec2<f32>(
            sample_pos.x / (lens_x * sample_pos.z) + 0.5,
            0.5 - sample_pos.y / (lens_y * sample_pos.z),
        );
        if (sample_uv.x <= 0.0 || sample_uv.x >= 1.0 || sample_uv.y <= 0.0 || sample_uv.y >= 1.0) {
            break;
        }
        let scene_z = linear_depth_uv(u.viewport.xy + sample_uv * u.viewport.zw);
        let depth_diff = sample_pos.z - scene_z;
        if (depth_diff > depth_bias && depth_diff < max_thickness) {
            let near_soft = smoothstep(depth_bias, bias_soft_end, depth_diff);
            let thick_soft = 1.0 - smoothstep(max_thickness * 0.65, max_thickness, depth_diff);
            let ray_fade = 1.0 - t * t;
            let edge_dist = min(min(sample_uv.x, 1.0 - sample_uv.x), min(sample_uv.y, 1.0 - sample_uv.y));
            let edge_fade = saturate(edge_dist * 25.0);
            occluded = max(occluded, near_soft * thick_soft * ray_fade * edge_fade);
        }
    }

    let shadow_amount = occluded * u.lighting.x * dist_fade * facing_fade * light_atten;
    return 1.0 - clamp(shadow_amount, 0.0, 0.60);
}

@fragment
fn gtao_trace(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let depth_size = vec2<i32>(textureDimensions(depth_tex));
    let ao_size = max(vec2<i32>(round(vec2<f32>(1.0) / max(u.params.zw, vec2<f32>(1e-6)))), vec2<i32>(1));
    let ao_px = vec2<i32>(in.position.xy);
    let depth_px = depth_px_for_ao(ao_px, ao_size, depth_size);
    let target_uv = (vec2<f32>(depth_px) + vec2<f32>(0.5)) / vec2<f32>(depth_size);
    let uv = (target_uv - u.viewport.xy) / u.viewport.zw;
    let depth_texel = vec2<f32>(1.0) / (vec2<f32>(depth_size) * u.viewport.zw);
    let here = view_point_px(depth_px, depth_size);
    if (here.z >= GTAO_FAR) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let dx = surface_along(
        here,
        view_point_px(depth_px - vec2<i32>(1, 0), depth_size),
        view_point_px(depth_px + vec2<i32>(1, 0), depth_size),
    );
    let dy = surface_along(
        here,
        view_point_px(depth_px - vec2<i32>(0, 1), depth_size),
        view_point_px(depth_px + vec2<i32>(0, 1), depth_size),
    );
    let raw_n = cross(dx, dy);
    let n_len = length(raw_n);
    if (n_len < 1e-6) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let view_dir = normalize(-here);
    var normal = raw_n / n_len;
    if (dot(normal, view_dir) < 0.0) {
        normal = -normal;
    }

    let lens_x = u.lens_proj.x;
    let lens_y = u.lens_proj.y;
    let radius = min(u.params.y, GTAO_MOST_OF_SCREEN * lens_y * here.z);
    let reach = radius / max(lens_y * here.z, 1e-5);
    if (reach < 2.0 * depth_texel.y) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let rise = 0.004 + 0.001 * here.z;
    let pixel = in.position.xy;
    let ig = vec2<f32>(0.06711056, 0.00583715);
    let turn = fract(52.9829189 * fract(dot(pixel, ig)));
    let shift = fract(52.9829189 * fract(dot(pixel + vec2<f32>(47.0), ig)));

    let bounce_radius = radius * 1.5;
    let gather_bounce = u.lighting.z > 0.0 && here.z < BOUNCE_FADE_END;
    var bounce_accum = vec3<f32>(0.0);

    var open = 0.0;
    for (var slice = 0; slice < GTAO_SLICES; slice += 1) {
        let angle = (f32(slice) + turn) / f32(GTAO_SLICES) * GTAO_PI;
        let way = vec2<f32>(cos(angle), sin(angle));
        let way3 = vec3<f32>(way, 0.0);
        let flat = way3 - dot(way3, view_dir) * view_dir;
        let axis = normalize(cross(flat, view_dir));
        let within = normal - axis * dot(normal, axis);
        let share = length(within) + 1e-5;
        let cos_n = saturate(dot(within, view_dir) / share);
        let sgn = select(-1.0, 1.0, dot(flat, within) >= 0.0);
        let n = sgn * acos(cos_n);

        let low_on = cos(n + GTAO_HALF_PI);
        let low_back = cos(n - GTAO_HALF_PI);
        var on = low_on;
        var back = low_back;
        let along = vec2<f32>(way.x * lens_y / max(lens_x, 1e-5), -way.y) * reach;

        for (var step = 0; step < GTAO_STEPS; step += 1) {
            let part = (f32(step) + shift) / f32(GTAO_STEPS);
            let offset = along * max(part * part, 1.5 * depth_texel.y / max(reach, 1e-5));
            let uv_on = uv + offset;
            let uv_back = uv - offset;
            let pos_on = view_point(uv_on);
            let pos_back = view_point(uv_back);
            on = max(on, horizon_cos(pos_on - here, view_dir, normal, low_on, radius, rise));
            back = max(back, horizon_cos(pos_back - here, view_dir, normal, low_back, radius, rise));
            if (gather_bounce) {
                bounce_accum += bounce_sample(uv_on, pos_on, here, normal, bounce_radius);
                bounce_accum += bounce_sample(uv_back, pos_back, here, normal, bounce_radius);
            }
        }

        open += share * (
            horizon_arc(-acos(clamp(back, -1.0, 1.0)), n, cos_n)
            + horizon_arc(acos(clamp(on, -1.0, 1.0)), n, cos_n)
        );
    }

    let normalized = max(saturate(open / f32(GTAO_SLICES)), 1e-4);
    var ao = max(pow(normalized, u.params.x), GTAO_LEAST);
    ao = mix(ao, 1.0, saturate(here.z / GTAO_FAR));

    let contact_jitter = fract(52.9829189 * fract(dot(pixel + vec2<f32>(113.0, 29.0), ig)));
    let contact_vis = contact_shadow(here, normal, contact_jitter);
    let vis = max(ao * contact_vis, CONTACT_VIS_FLOOR);

    let bounce_fade = 1.0 - smoothstep(BOUNCE_FADE_START, BOUNCE_FADE_END, here.z);
    let bounce_rgb = bounce_accum * (bounce_fade / f32(GTAO_SLICES * GTAO_STEPS));
    return vec4<f32>(bounce_rgb, vis);
}

@fragment
fn gtao_blur_h(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let ao_size = vec2<i32>(textureDimensions(ao_tex));
    let depth_size = vec2<i32>(textureDimensions(depth_tex));
    let ao_px = clamp(vec2<i32>(in.position.xy), vec2<i32>(0), ao_size - vec2<i32>(1));
    let center_depth = linear_depth_px(depth_px_for_ao(ao_px, ao_size, depth_size));
    if (center_depth >= GTAO_FAR) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var i = -GTAO_BLUR_REACH; i <= GTAO_BLUR_REACH; i += 1) {
        let tap_px = clamp(ao_px + vec2<i32>(i, 0), vec2<i32>(0), ao_size - vec2<i32>(1));
        let tap_depth = linear_depth_px(depth_px_for_ao(tap_px, ao_size, depth_size));
        let apart = abs(tap_depth - center_depth) / max(center_depth, 1e-4);
        let fi = f32(i);
        let weight = exp(-0.18 * fi * fi - GTAO_BLUR_SHARPNESS * apart);
        sum += textureLoad(ao_tex, tap_px, 0) * weight;
        weights += weight;
    }
    return sum / max(weights, 1e-5);
}

fn bilateral_blur_v(full_px: vec2<i32>, ao_size: vec2<i32>, depth_size: vec2<i32>) -> vec4<f32> {
    let center_depth = linear_depth_px(full_px);
    if (center_depth >= GTAO_FAR) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (all(ao_size == depth_size)) {
        var sum = vec4<f32>(0.0);
        var weights = 0.0;
        for (var i = -GTAO_BLUR_REACH; i <= GTAO_BLUR_REACH; i += 1) {
            let tap_px = clamp(full_px + vec2<i32>(0, i), vec2<i32>(0), ao_size - vec2<i32>(1));
            let tap_depth = linear_depth_px(tap_px);
            let apart = abs(tap_depth - center_depth) / max(center_depth, 1e-4);
            let fi = f32(i);
            let weight = exp(-0.18 * fi * fi - GTAO_BLUR_SHARPNESS * apart);
            sum += textureLoad(ao_tex, tap_px, 0) * weight;
            weights += weight;
        }
        return sum / max(weights, 1e-5);
    }

    // Half-res path (> 1080p): depth-aware joint bilateral vertical blur + 2-column upsample.
    let ao_over_depth = vec2<f32>(ao_size) / vec2<f32>(depth_size);
    let base_ao = vec2<i32>(floor(vec2<f32>(full_px) * ao_over_depth - vec2<f32>(0.5)));
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    var best_sample = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var best_apart = 1e9;
    for (var dx = 0; dx <= 1; dx += 1) {
        let tap_x = clamp(base_ao.x + dx, 0, ao_size.x - 1);
        for (var dy = -3; dy <= 4; dy += 1) {
            let tap_y = clamp(base_ao.y + dy, 0, ao_size.y - 1);
            let tap_ao = vec2<i32>(tap_x, tap_y);
            let tap_depth_px = depth_px_for_ao(tap_ao, ao_size, depth_size);
            let tap_depth = linear_depth_px(tap_depth_px);
            let apart = abs(tap_depth - center_depth) / max(center_depth, 1e-4);
            let delta = vec2<f32>(tap_depth_px - full_px) * ao_over_depth;
            let wx = saturate(1.0 - abs(delta.x));
            let sample_ao = textureLoad(ao_tex, tap_ao, 0);
            if (apart < best_apart) {
                best_apart = apart;
                best_sample = sample_ao;
            }
            let weight = wx * exp(-0.18 * delta.y * delta.y - GTAO_BLUR_SHARPNESS * apart);
            sum += sample_ao * weight;
            weights += weight;
        }
    }
    return select(best_sample, sum / max(weights, 1e-5), weights > 1e-5);
}

@fragment
fn gtao_blur_v_composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let ao_size = vec2<i32>(textureDimensions(ao_tex));
    let depth_size = vec2<i32>(textureDimensions(depth_tex));
    let full_px = clamp(vec2<i32>(in.position.xy), vec2<i32>(0), depth_size - vec2<i32>(1));
    let blurred = bilateral_blur_v(full_px, ao_size, depth_size);
    let color = textureSampleLevel(scene_tex, ao_sampler, in.uv, 0.0);
    if (blurred.a >= 0.9999 && dot(blurred.rgb, blurred.rgb) <= 1e-8) {
        return color;
    }

    var kept = 1.0;
    if (u.fog_params.y > 0.0) {
        let here = view_point_px(full_px, depth_size);
        let d2 = dot(here, here);
        kept = max(min(exp(-d2 * u.fog_colour.w), 1.0), u.fog_params.x);
    }
    if (kept <= 1e-4) {
        return color;
    }

    // Protect bright emissive/HDR pixels (magic flames, spells, sky glow) from AO/contact darkening,
    // and use a tone-compressed reflectance proxy so pure black voids never lift and highlights never blow out.
    let base_rgb = max(color.rgb, vec3<f32>(0.0));
    if (kept < 0.9999) {
        // Invert DAO's sRGB fog mix (`dao_common.wesl::mix_hdr_fog`) so AO, contact shadows, and
        // indirect bounce act only on the un-fogged surface radiance while the foreground fog veil
        // stays untouched (exact identity when `factor == 1.0` and `bounce == 0.0`).
        let c_srgb = linear_to_srgb_extended(base_rgb);
        let veil_srgb = (1.0 - kept) * linear_to_srgb_extended(u.fog_colour.rgb);
        let actual_veil = min(c_srgb, veil_srgb);
        let surf_srgb = (c_srgb - actual_veil) / kept;
        let surf_lin = srgb_to_linear_extended(surf_srgb);
        let luma = dot(surf_lin, vec3<f32>(0.2126, 0.7152, 0.0722));
        let protect = 1.0 / (1.0 + luma * 2.0);
        let factor = mix(1.0, blurred.a, protect);
        let albedo_proxy = surf_lin / (surf_lin + vec3<f32>(0.25));
        let bounce = blurred.rgb * albedo_proxy * (u.lighting.z * protect * kept);
        let lit_surf_srgb = linear_to_srgb_extended(surf_lin * factor + bounce);
        return vec4<f32>(srgb_to_linear_extended(actual_veil + kept * lit_surf_srgb), color.a);
    }

    let luma = dot(base_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let protect = 1.0 / (1.0 + luma * 2.0);
    let factor = mix(1.0, blurred.a, protect);
    let albedo_proxy = base_rgb / (base_rgb + vec3<f32>(0.25));
    let bounce = blurred.rgb * albedo_proxy * (u.lighting.z * protect);
    return vec4<f32>(color.rgb * factor + bounce, color.a);
}
