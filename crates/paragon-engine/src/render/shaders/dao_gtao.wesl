// Ground-Truth Ambient Occlusion (Jimenez et al. 2016 / Intel XeGTAO), ported from
// DAOElgaraShaders (occlusion.hlsl + occlusion_blur.hlsl) to Bevy's reverse-Z depth buffer
// and linear HDR view target, upgraded with screen-space sun contact shadows, subtle
// color-tinted indirect bounce (lightweight SSGI), and true XeGTAO depth prefiltering:
//
// Six lightweight passes (MSAA depth is touched only once in prefilter and once in composite):
// 1. `gtao_prefilter` -> MRT: `linear_depth` mip 0 (`R32Float`, scratch res) + pre-clamped
//                        `bounce_color` (`Rgba16Float`, scratch res)
// 2. `gtao_depth_mip` -> 3 tiny weighted-depth mip downsamples (`R32Float` mips 1..3) so wide
//                        horizon taps stay L1-cache-hot without losing foreground silhouettes
// 3. `gtao_trace`     -> `ao_a` (`Rgba16Float`, scratch res): XeGTAO horizon march over the
//                        linear-depth mipchain + contact shadows + half-res indirect bounce
// 4. `gtao_blur_h`    -> `ao_b` (`Rgba16Float`, scratch res): 9-tap horizontal bilateral blur
// 5. `gtao_blur_v`    -> `ao_a` (`Rgba16Float`, scratch res): 9-tap vertical bilateral blur
// 6. `gtao_composite` -> `ViewTarget` HDR (full res): 1:1 fetch <= 1080p or 2x2 joint bilateral
//                        upsample > 1080p + fog-preserving emissive-safe AO/contact/bounce composite

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_common::{interleaved_gradient_noise, linear_to_srgb_extended, srgb_to_linear_extended};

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
    // w: rays per pixel in hardware mode
    lighting: vec4<f32>,
    // xyz: level fog colour in authored ÃŽÂ³=2.2 RGB; w: squared fog intensity (SceneFogRow::colour)
    fog_colour: vec4<f32>,
    // x: 1.0 - fog_cap; y: > 0.0 when level fog is active (SceneFogRow::params)
    fog_params: vec4<f32>,
    world_from_gtao: mat4x4<f32>,
    path: vec4<f32>,
    gi: vec4<f32>,
    jitter_uv: vec4<f32>,
    previous_view: mat4x4<f32>,
    history: vec4<f32>,
    window_params: vec4<f32>,
    windows: array<vec4<f32>,32>,
    study: vec4<f32>,
    transport: vec4<f32>,
    area_fill: vec4<f32>,
    figure_fill: vec4<f32>,

};

@if(GTAO_MSAA)
@group(0) @binding(0) var depth_tex: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var depth_tex: texture_depth_2d;

@group(0) @binding(1) var<uniform> u: GtaoUniform;
@group(0) @binding(2) var ao_tex: texture_2d<f32>;
@group(0) @binding(3) var ao_sampler: sampler;
@group(0) @binding(4) var scene_tex: texture_2d<f32>;
@group(0) @binding(5) var linear_depth_tex: texture_2d<f32>;
@group(0) @binding(6) var composite_water: texture_2d<f32>;
@group(0) @binding(13) var past_light: texture_2d<f32>;
@group(0) @binding(14) var past_depth: texture_2d<f32>;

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

struct PrefilterOutput {
    @location(0) linear_depth: f32,
    @location(1) bounce_color: vec4<f32>,
};

fn raw_depth_at_sized(px: vec2<i32>, size: vec2<i32>) -> f32 {
    let origin = vec2<i32>(round(u.viewport.xy * vec2<f32>(size)));
    let extent = vec2<i32>(round(u.viewport.zw * vec2<f32>(size)));
    if (any(px < origin) || any(px >= origin + extent)) {
        return 0.0;
    }
    return textureLoad(depth_tex, px, 0);
}

fn raw_depth_at(px: vec2<i32>) -> f32 {
    return raw_depth_at_sized(px, vec2<i32>(textureDimensions(depth_tex)));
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

fn linear_depth_px_sized(px: vec2<i32>, size: vec2<i32>) -> f32 {
    return linear_depth_from_raw(raw_depth_at_sized(px, size));
}

// Deterministic mapping from an AO scratch texel to its corresponding full-res depth pixel.
// Exact 1:1 identity when `ao_size == depth_size`.
fn depth_px_for_ao(ao_px: vec2<i32>, ao_size: vec2<i32>, depth_size: vec2<i32>) -> vec2<i32> {
    let clamped = clamp(ao_px, vec2<i32>(0), ao_size - vec2<i32>(1));
    let mapped = ((clamped * 2 + vec2<i32>(1)) * depth_size) / (ao_size * 2);
    return clamp(mapped, vec2<i32>(0), depth_size - vec2<i32>(1));
}

// View-space point reconstructed from a viewport-normalized UV and linear view depth.
fn view_point_from_uv(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    return vec3<f32>((uv.x - 0.5) * u.lens_proj.x, (0.5 - uv.y) * u.lens_proj.y, 1.0) * depth;
}

// Linear depth lookup in the prefiltered single-sample `R32Float` pyramid at `mip`.
fn prefiltered_depth_uv(sample_uv: vec2<f32>, mip: i32, ao_size: vec2<i32>) -> f32 {
    if (sample_uv.x <= 0.0 || sample_uv.x >= 1.0 || sample_uv.y <= 0.0 || sample_uv.y >= 1.0) {
        return GTAO_SKY_DEPTH;
    }
    let target_uv = u.viewport.xy + sample_uv * u.viewport.zw;
    let mip_size = max(ao_size >> vec2<u32>(u32(mip)), vec2<i32>(1));
    let px = clamp(vec2<i32>(floor(target_uv * vec2<f32>(mip_size))), vec2<i32>(0), mip_size - vec2<i32>(1));
    return textureLoad(linear_depth_tex, px, mip).r;
}

// View-space point from `linear_depth_tex` mip 0 at exact scratch pixel center.
fn prefiltered_view_point_px(px: vec2<i32>, ao_size: vec2<i32>) -> vec3<f32> {
    let clamped = clamp(px, vec2<i32>(0), ao_size - vec2<i32>(1));
    let depth = textureLoad(linear_depth_tex, clamped, 0).r;
    let target_uv = (vec2<f32>(clamped) + vec2<f32>(0.5)) / vec2<f32>(ao_size);
    let uv = (target_uv - u.viewport.xy) / u.viewport.zw;
    return view_point_from_uv(uv, depth);
}

// View-space point from `linear_depth_tex` at `mip` for viewport-normalized `uv`.
fn prefiltered_view_point_mip(uv: vec2<f32>, mip: i32, ao_size: vec2<i32>) -> vec3<f32> {
    return view_point_from_uv(uv, prefiltered_depth_uv(uv, mip, ao_size));
}

// Pass 0a: Resolve full-res (possibly MSAA) depth once into compact `R32Float` linear depth
// and pre-clamp scene HDR radiance into half-res `bounce_color` for cache-coherent SSGI.
@fragment
fn gtao_prefilter(in: FullscreenVertexOutput) -> PrefilterOutput {
    let depth_size = vec2<i32>(textureDimensions(depth_tex));
    let ao_size = max(vec2<i32>(round(vec2<f32>(1.0) / max(u.params.zw, vec2<f32>(1e-6)))), vec2<i32>(1));
    let ao_px = clamp(vec2<i32>(in.position.xy), vec2<i32>(0), ao_size - vec2<i32>(1));
    let depth_px = depth_px_for_ao(ao_px, ao_size, depth_size);
    let depth = linear_depth_px_sized(depth_px, depth_size);

    let half_texel = vec2<f32>(0.5) / vec2<f32>(textureDimensions(scene_tex));
    let target_uv = clamp(
        (vec2<f32>(depth_px) + vec2<f32>(0.5)) / vec2<f32>(depth_size),
        u.viewport.xy + half_texel,
        u.viewport.xy + u.viewport.zw - half_texel,
    );
    let raw = max(textureSampleLevel(scene_tex, ao_sampler, target_uv, 0.0).rgb, vec3<f32>(0.0));
    let peak = max(raw.r, max(raw.g, raw.b));
    let clamped = raw * (BOUNCE_RADIANCE_CAP / max(peak, BOUNCE_RADIANCE_CAP));
    return PrefilterOutput(depth, vec4<f32>(clamped, 1.0));
}

// Pass 0b: Weighted 2x2 depth downsample (Intel XeGTAO style) favoring closer foreground depths
// so silhouettes stay sharp at coarser mips while continuous surfaces average smoothly.
@fragment
fn gtao_depth_mip(in: FullscreenVertexOutput) -> @location(0) f32 {
    let parent_size = vec2<i32>(textureDimensions(linear_depth_tex, 0));
    let base = vec2<i32>(in.position.xy) * 2;
    let p0 = clamp(base + vec2<i32>(0, 0), vec2<i32>(0), parent_size - vec2<i32>(1));
    let p1 = clamp(base + vec2<i32>(1, 0), vec2<i32>(0), parent_size - vec2<i32>(1));
    let p2 = clamp(base + vec2<i32>(0, 1), vec2<i32>(0), parent_size - vec2<i32>(1));
    let p3 = clamp(base + vec2<i32>(1, 1), vec2<i32>(0), parent_size - vec2<i32>(1));
    let z0 = textureLoad(linear_depth_tex, p0, 0).r;
    let z1 = textureLoad(linear_depth_tex, p1, 0).r;
    let z2 = textureLoad(linear_depth_tex, p2, 0).r;
    let z3 = textureLoad(linear_depth_tex, p3, 0).r;
    let min_z = min(min(z0, z1), min(z2, z3));
    if (min_z >= GTAO_FAR) {
        return GTAO_SKY_DEPTH;
    }
    let inv_range = 1.0 / max(min_z * 0.25, 0.2);
    let w0 = saturate(1.0 - (z0 - min_z) * inv_range) + 1e-4;
    let w1 = saturate(1.0 - (z1 - min_z) * inv_range) + 1e-4;
    let w2 = saturate(1.0 - (z2 - min_z) * inv_range) + 1e-4;
    let w3 = saturate(1.0 - (z3 - min_z) * inv_range) + 1e-4;
    return (z0 * w0 + z1 * w1 + z2 * w2 + z3 * w3) / (w0 + w1 + w2 + w3);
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
    if (dot(to, normal) <= rise) {
        return low;
    }
    let far_sq = dot(to, to);
    let along = dot(to, view_dir);
    // Since `view_dir` is unit-length, `|to + view_dir * (along * GTAO_THIN)|^2 = far_sq + (GTAO_THIN^2 + 2*GTAO_THIN) * along^2`.
    let thin_sq = far_sq + (GTAO_THIN * (GTAO_THIN + 2.0)) * along * along;
    let range = GTAO_FALLOFF * radius;
    let counts = saturate((radius - sqrt(thin_sq)) / max(range, 1e-5));
    let cos_h = along * inverseSqrt(max(far_sq, 1e-10));
    return mix(low, cos_h, counts);
}

// Closed-form cosine-weighted visibility integral over one half-slice horizon arc.
fn horizon_arc(horizon: f32, n: f32, cos_n: f32, sin_n: f32) -> f32 {
    let h = n + clamp(horizon - n, -GTAO_HALF_PI, GTAO_HALF_PI);
    return (cos_n + 2.0 * h * sin_n - cos(2.0 * h - n)) * 0.25;
}

// Gathers subtle indirect bounce radiance from the pre-clamped half-res `bounce_color` buffer
// at a nearby horizon sample already fetched by XeGTAO.
fn bounce_sample(
    sample_uv: vec2<f32>,
    sample_pos: vec3<f32>,
    here: vec3<f32>,
    normal: vec3<f32>,
    bounce_radius: f32,
    half_texel: vec2<f32>,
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
    let target_uv = u.viewport.xy + clamp(sample_uv * u.viewport.zw, half_texel, u.viewport.zw - half_texel);
    let clamped = textureSampleLevel(scene_tex, ao_sampler, target_uv, 0.0).rgb;
    return clamped * (cos_receiver * prox);
}

// Screen-space contact shadow (micro-shadow) raymarch along the outdoor sun direction or the
// dominant nearby indoor/night practical light in view space, reading `linear_depth_tex` mip 0.
fn contact_shadow(here: vec3<f32>, normal: vec3<f32>, jitter: f32, ao_size: vec2<i32>) -> f32 {
    if (u.lighting.x <= 0.0 || here.z >= CONTACT_FADE_END) {
        return 1.0;
    }

    var light_vs = vec3<f32>(0.0);
    var light_atten = 1.0;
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
        let scene_z = prefiltered_depth_uv(sample_uv, 0, ao_size);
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

// Pass 1: XeGTAO horizon march over the prefiltered `R32Float` depth pyramid + contact shadows +
// half-res indirect color bounce (zero MSAA depth loads).
@fragment
fn gtao_trace(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let ao_size = vec2<i32>(textureDimensions(linear_depth_tex, 0));
    let ao_px = clamp(vec2<i32>(in.position.xy), vec2<i32>(0), ao_size - vec2<i32>(1));
    let target_uv = (vec2<f32>(ao_px) + vec2<f32>(0.5)) / vec2<f32>(ao_size);
    let uv = (target_uv - u.viewport.xy) / u.viewport.zw;
    let ao_vp_px = vec2<f32>(ao_size) * u.viewport.zw;
    let ao_texel = vec2<f32>(1.0) / max(ao_vp_px, vec2<f32>(1.0));
    let here = prefiltered_view_point_px(ao_px, ao_size);
    if (here.z >= GTAO_FAR) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let dx = surface_along(
        here,
        prefiltered_view_point_px(ao_px - vec2<i32>(1, 0), ao_size),
        prefiltered_view_point_px(ao_px + vec2<i32>(1, 0), ao_size),
    );
    let dy = surface_along(
        here,
        prefiltered_view_point_px(ao_px - vec2<i32>(0, 1), ao_size),
        prefiltered_view_point_px(ao_px + vec2<i32>(0, 1), ao_size),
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
    if (reach < 1.25 * ao_texel.y) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }

    let rise = 0.004 + 0.001 * here.z;
    let pixel = in.position.xy;
    let turn = interleaved_gradient_noise(pixel);
    let shift = interleaved_gradient_noise(pixel + vec2<f32>(47.0));

    let max_mip = max(i32(textureNumLevels(linear_depth_tex)) - 1, 0);
    let half_texel = vec2<f32>(0.5) / vec2<f32>(textureDimensions(scene_tex));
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
        let sin_n = sgn * sqrt(max(1.0 - cos_n * cos_n, 0.0));

        // `cos(n + PI/2) = -sin(n)` and `cos(n - PI/2) = sin(n)`.
        let low_on = -sin_n;
        let low_back = sin_n;
        var on = low_on;
        var back = low_back;
        let along = vec2<f32>(way.x * lens_y / max(lens_x, 1e-5), -way.y) * reach;

        for (var step = 0; step < GTAO_STEPS; step += 1) {
            let part = (f32(step) + shift) / f32(GTAO_STEPS);
            let offset = along * max(part * part, 1.25 * ao_texel.y / max(reach, 1e-5));
            let step_px = length(offset * ao_vp_px);
            let mip = clamp(i32(floor(log2(max(step_px, 1.0)))) - 1, 0, max_mip);
            let uv_on = uv + offset;
            let uv_back = uv - offset;
            let pos_on = prefiltered_view_point_mip(uv_on, mip, ao_size);
            let pos_back = prefiltered_view_point_mip(uv_back, mip, ao_size);
            on = max(on, horizon_cos(pos_on - here, view_dir, normal, low_on, radius, rise));
            back = max(back, horizon_cos(pos_back - here, view_dir, normal, low_back, radius, rise));
            if (gather_bounce) {
                bounce_accum += bounce_sample(uv_on, pos_on, here, normal, bounce_radius, half_texel);
                bounce_accum += bounce_sample(uv_back, pos_back, here, normal, bounce_radius, half_texel);
            }
        }

        open += share * (
            horizon_arc(-acos(clamp(back, -1.0, 1.0)), n, cos_n, sin_n)
            + horizon_arc(acos(clamp(on, -1.0, 1.0)), n, cos_n, sin_n)
        );
    }

    let normalized = max(saturate(open / f32(GTAO_SLICES)), 1e-4);
    var ao = max(pow(normalized, u.params.x), GTAO_LEAST);
    ao = mix(ao, 1.0, saturate(here.z / GTAO_FAR));

    let contact_jitter = interleaved_gradient_noise(pixel + vec2<f32>(113.0, 29.0));
    let contact_vis = contact_shadow(here, normal, contact_jitter, ao_size);
    let vis = max(ao * contact_vis, CONTACT_VIS_FLOOR);

    let bounce_fade = 1.0 - smoothstep(BOUNCE_FADE_START, BOUNCE_FADE_END, here.z);
    let bounce_rgb = bounce_accum * (bounce_fade / f32(GTAO_SLICES * GTAO_STEPS));
    return vec4<f32>(bounce_rgb, vis);
}

fn bilateral_blur_1d(ao_px: vec2<i32>, axis: vec2<i32>) -> vec4<f32> {
    let ao_size = vec2<i32>(textureDimensions(ao_tex));
    let px = clamp(ao_px, vec2<i32>(0), ao_size - vec2<i32>(1));
    let center_depth = textureLoad(linear_depth_tex, px, 0).r;
    if (center_depth >= select(GTAO_FAR,GTAO_SKY_DEPTH,u.gi.w>0.5)) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    for (var i = -GTAO_BLUR_REACH; i <= GTAO_BLUR_REACH; i += 1) {
        let tap_px = clamp(px + axis * i, vec2<i32>(0), ao_size - vec2<i32>(1));
        let tap_depth = textureLoad(linear_depth_tex, tap_px, 0).r;
        let apart = abs(tap_depth - center_depth) / max(center_depth, 1e-4);
        let fi = f32(i);
        let weight = exp(-0.18 * fi * fi - GTAO_BLUR_SHARPNESS * apart);
        sum += textureLoad(ao_tex, tap_px, 0) * weight;
        weights += weight;
    }
    return sum / max(weights, 1e-5);
}

// Pass 2: Separable horizontal depth-aware bilateral blur at scratch resolution.
@fragment
fn gtao_blur_h(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    if u.study.x==8. || u.study.y==10. {return textureLoad(ao_tex,vec2<i32>(in.position.xy),0);}
    return bilateral_blur_1d(vec2<i32>(in.position.xy), vec2<i32>(1, 0));
}

fn depth_step(px: vec2<i32>, axis: vec2<i32>, z: f32) -> f32 {
    let end = vec2<i32>(textureDimensions(linear_depth_tex))-1;
    let a = z-textureLoad(linear_depth_tex,max(px-axis,vec2<i32>(0)),0).r;
    let b = textureLoad(linear_depth_tex,min(px+axis,end),0).r-z;
    return select(a,b,abs(b)<abs(a));
}

// Pass 3: Separable vertical depth-aware bilateral blur at scratch resolution.
@fragment
fn gtao_blur_v(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.position.xy);
    if u.study.x==8. || u.study.y==10. {return textureLoad(ao_tex,px,0);}
    let current = bilateral_blur_1d(px, vec2<i32>(0, 1));
    if u.history.z<0.5 {return current;}
    let depth = textureLoad(linear_depth_tex,px,0).r;
    if depth<=0. || depth>=select(GTAO_FAR,GTAO_SKY_DEPTH,u.gi.w>0.5) {return current;}
    let size = vec2<f32>(textureDimensions(past_depth));
    let uv = (in.position.xy/size-u.viewport.xy)/u.viewport.zw;
    let p = view_point_from_uv(uv+u.jitter_uv.xy,depth);
    let old = (u.previous_view*vec4<f32>(p,1.)).xyz;
    if old.z<=0. {return current;}
    let projected = vec2<f32>(0.5) + vec2<f32>(old.x,-old.y)/(u.lens_proj.xy*old.z) - u.history.xy;
    if any(projected<vec2<f32>(0.)) || any(projected>=vec2<f32>(1.)) {return current;}
    // The indirect rays are anchored to pixel centres. For a stationary
    // receiver, feeding jitter back through a bilinear resample every frame
    // diffuses the estimate across the ground, even with a fixed camera.
    let displacement = (projected+u.history.xy-uv-u.jitter_uv.xy)*u.viewport.zw*size;
    let still_path = u.path.x>1.5 && length(displacement)<0.025;
    if still_path {
        // At grazing angles the jittered depth samples on the same plane
        // can differ by more than the disocclusion threshold. Estimate the
        // expected depth shift, using the nearer slope at silhouettes.
        let step_uv = (projected-uv)*u.viewport.zw*size;
        let x = vec2<i32>(1,0);
        let y = vec2<i32>(0,1);
        let slope = vec2<f32>(depth_step(px,x,depth),depth_step(px,y,depth));
        let expected = clamp(dot(slope,step_uv),-0.02*depth,0.02*depth);
        let dz = abs(textureLoad(past_depth,px,0).r-old.z+expected);
        let stable = 1.-smoothstep(0.006+0.001*old.z,0.018+0.005*old.z,dz);
        let previous = textureLoad(past_light,px,0);
        let delta = max(length(previous.rgb-current.rgb),abs(previous.a-current.a));
        // Respond immediately to moving shadows and large light changes.
        let history_weight = 0.955*stable*(1.-smoothstep(0.12,0.40,delta));
        return mix(current,previous,history_weight);
    }
    let coord = (u.viewport.xy + projected*u.viewport.zw)*size-0.5;
    let base = vec2<i32>(floor(coord));
    let f = fract(coord);
    var accum = vec4<f32>(0.);
    var sum = 0.;
    for (var i=0; i<4; i++) {
        let step_px = vec2<i32>(i%2,i/2);
        let tap = clamp(base+step_px,vec2<i32>(0),vec2<i32>(size)-vec2<i32>(1));
        let delta = abs(textureLoad(past_depth,tap,0).r-old.z);
        let w = mix(vec2<f32>(1.)-f,f,vec2<f32>(step_px));
        let weight = w.x*w.y*(1.-smoothstep(0.008+0.002*old.z,0.025+0.009*old.z,delta));
        accum += weight*textureLoad(past_light,tap,0);
        sum += weight;
    }
    if sum<0.25 {return current;}
    // Limit persistence on moving shadows, independent of depth rejection.
    let prior = accum/sum;
    let change = max(length(prior.rgb-current.rgb),abs(prior.a-current.a));
    // Avoid dragging an old penumbra across the ground on a moving camera.
    // Measure actual reprojection displacement, excluding projection jitter.
    let motion = smoothstep(0.5,5.,length(displacement));
    // NRD already accumulates indirect light. Use this short second
    // pass for subpixel shimmer only, rejecting moving shadow boundaries.
    let nrd = u.jitter_uv.w>0.;
    let persistence = select(0.8*(1.-0.8*motion),0.7*(1.-smoothstep(0.25,2.,length(displacement))),nrd);
    let trust = persistence*(1.-smoothstep(0.055,select(0.30,0.18,nrd),change));
    return mix(current,prior,trust*sum);
}

// Full-res joint bilateral 2x2 upsample comparing the single full-res MSAA depth sample against
// the 4 surrounding half-res `linear_depth_tex` mip-0 texels (1:1 copy at <= 1080p).
fn sample_ao_upsampled(full_px: vec2<i32>, center_depth: f32, ao_size: vec2<i32>, depth_size: vec2<i32>) -> vec4<f32> {
    if (center_depth >= select(GTAO_FAR,GTAO_SKY_DEPTH,u.gi.w>0.5)) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (all(ao_size == depth_size)) {
        return textureLoad(ao_tex, full_px, 0);
    }
    let ao_coord = (vec2<f32>(full_px) + vec2<f32>(0.5)) * (vec2<f32>(ao_size) / vec2<f32>(depth_size)) - vec2<f32>(0.5);
    let base_ao = vec2<i32>(floor(ao_coord));
    let frac = saturate(ao_coord - vec2<f32>(base_ao));
    var sum = vec4<f32>(0.0);
    var weights = 0.0;
    var best_sample = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var best_apart = 1e9;
    for (var dy = 0; dy <= 1; dy += 1) {
        let ty = clamp(base_ao.y + dy, 0, ao_size.y - 1);
        let wy = select(1.0 - frac.y, frac.y, dy == 1);
        for (var dx = 0; dx <= 1; dx += 1) {
            let tx = clamp(base_ao.x + dx, 0, ao_size.x - 1);
            let wx = select(1.0 - frac.x, frac.x, dx == 1);
            let tap = vec2<i32>(tx, ty);
            let tap_depth = textureLoad(linear_depth_tex, tap, 0).r;
            let apart = abs(tap_depth - center_depth) / max(center_depth, 1e-4);
            let sample_ao = textureLoad(ao_tex, tap, 0);
            if (apart < best_apart) {
                best_apart = apart;
                best_sample = sample_ao;
            }
            let depth_w = 1.0 / (1.0 + 180.0 * apart * apart + 16.0 * apart);
            let w = wx * wy * depth_w;
            sum += sample_ao * w;
            weights += w;
        }
    }
    // A thin foreground blade may be absent from every half-resolution
    // tap. Sky samples are neutral for AO but expose raw albedo in relight.
    if u.gi.w>0.5 && best_apart>0.08 {
        return vec4<f32>(min(best_sample.rgb,vec3<f32>(0.09)),0.);
    }
    return select(best_sample, sum / max(weights, 1e-5), weights > 1e-5);
}

// The raster colour already contains the room's lightmaps. For GI, estimate
// diffuse reflectance with a soft toe in shadow so low illumination does not
// also turn the receiving material black. Preserve zero and protect highlights.
fn receiving_albedo(rgb: vec3<f32>) -> vec3<f32> {
    let proxy = rgb/(rgb+vec3<f32>(0.25));
    if u.gi.x < 0.5 { return proxy; }
    let diffuse = sqrt(rgb/(rgb+vec3<f32>(0.09)));
    return mix(proxy,diffuse,0.8);
}

// Reference irradiance is a low-frequency fit to the same path samples,
// never a second shadow mask. Reject taps across depth discontinuities.
fn irradiance_fit(px:vec2<i32>, dims:vec2<i32>, size:vec2<i32>, z:f32, centre:vec4<f32>)->vec4<f32>{
    let pos=vec2<i32>((vec2<f32>(px)+0.5)*vec2<f32>(size)/vec2<f32>(dims));
    var rgb=centre;
    var total=1.;
    for(var j=0;j<8;j++) {
        let a=f32(j)*2.399963;
        let off=vec2<i32>(vec2<f32>(cos(a),sin(a))*sqrt(f32(j+1))*9.);
        let tap=clamp(pos+off,vec2<i32>(0),size-1);
        let gap=abs(textureLoad(linear_depth_tex,tap,0).r-z);
        let w=1.-smoothstep(0.02,0.12+0.08*z,gap);
        rgb+=textureLoad(ao_tex,tap,0)*w;
        total+=w;
    }
    return rgb/total;
}

// Pass 4: Full-res depth-aware upsample + fog-preserving, emissive-safe AO/contact/bounce composite.
fn apply_ao_and_bounce(rgb: vec3<f32>, blurred: vec4<f32>, bounce_gain: f32) -> vec3<f32> {
    let base = max(rgb, vec3<f32>(0.0));
    if u.gi.w>0.5 { return base*blurred.rgb; }
    let luma = dot(base, vec3<f32>(0.2126, 0.7152, 0.0722));
    let protect = 1.0 / (1.0 + luma * 2.0);
    if u.study.x>=2. {
        // Signed residuals survive NRD by subtracting the fit after filtering.
        // Never multiply authored contact shadows by traced AO a second time.
        if u.study.x==2. || (u32(u.study.z)&2u)!=0u {return rgb;}
        let flux=blurred.rgb*bounce_gain*u.study.w;
        let residual=u.study.x==4. || u.study.x>=6.;
        let gain=select(select(1.8,3.4,u.study.x==5.),select(2.2,5.0,u.study.x==7.),residual);
        let weight=flux*gain/(vec3<f32>(1.)+abs(flux)*gain);
        let grey=dot(weight,vec3<f32>(0.2126,0.7152,0.0722));
        let response=mix(vec3<f32>(grey),weight,select(0.45,0.72,u.study.x>=6.));
        return base*(vec3<f32>(1.)+response*select(0.78,1.65,u.study.x==5.)*protect);
    }
    let extra = blurred.rgb * receiving_albedo(base) * (bounce_gain * protect) * select(1.,0.,(u32(u.study.z)&2u)!=0u);
    if u.path.x > 0.5 || u.gi.z > 0.5 {
        // The original lightmaps already contain soft shadows and indirect
        // light. Keep contact detail, then roll off additional irradiance
        // relative to the surface, using a single gain to preserve hue.
        let factor = select(mix(1., blurred.a, 0.96*protect),1.,(u32(u.study.z)&16u)!=0u);
        let energy = dot(extra, vec3<f32>(0.2126,0.7152,0.0722));
        // Preserve the authored black point. Strong local irradiance can
        // colour the receiver more than ordinary diffuse interreflection.
        let local = smoothstep(0.15,0.76,max(blurred.r,max(blurred.g,blurred.b))*bounce_gain);
        let hybrid = u.path.x>1.5;
        // Give transported colour room in dark areas without lifting all
        // blacks. Only actual incident energy can spend this allowance.
        let budget = select(mix(0.12,1.05,local)*luma,
            mix(0.64,1.18,local)*luma,hybrid);
        let hue = base / max(luma,0.00001);
        let power = select(mix(0.52,1.15,local),mix(0.78,1.38,local),hybrid);
        let gain = power*budget / max(0.00001,budget + power*max(energy,0.));
        return rgb*factor + mix(extra,energy*hue,select(mix(0.52,0.32,local),0.36,hybrid)) * gain;
    }
    return rgb * mix(1.0, blurred.a, protect) + extra;
}

// Integrate only the camera segment inside each finite beam, clipped to
// opaque depth. Scattering is additive in linear space, never tinted by albedo.
fn window_mist(pixel:vec2<i32>, size:vec2<i32>, depth:f32) -> vec3<f32> {
    let steps = i32(u.window_params.z);
    if steps==0 || u.window_params.w<=0. || depth<=0. { return vec3<f32>(0.); }
    let uv = ((vec2<f32>(pixel)+0.5)/vec2<f32>(size)-u.viewport.xy)/u.viewport.zw;
    let ray = (u.world_from_gtao*vec4<f32>(view_point_from_uv(uv,depth),0.)).xyz;
    let dir = normalize(ray);
    var density = 0.;
    for(var i=0;i<i32(u.window_params.x);i++) {
        let src = u.windows[2*i];
        let axis = u.windows[2*i+1].xyz;
        let rel = u.world_from_gtao[3].xyz-src.xyz;
        let axial = dot(rel,axis);
        let slope = dot(dir,axis);
        let offset = rel-axis*axial;
        let tangent = dir-axis*slope;
        let a = max(dot(tangent,tangent),0.000001);
        let b = dot(offset,tangent);
        let radius = 2.3*src.w;
        let disc = b*b-a*(dot(offset,offset)-radius*radius);
        if disc<=0. {continue;}
        let h = sqrt(disc);
        let span = 16.*src.w;
        let lo = max(0.,(-b-h)/a);
        let hi = min(min(length(ray),length(rel)+span+radius),(-b+h)/a);
        if hi<=lo {continue;}
        let stride = (hi-lo)/f32(steps);
        for(var j=0;j<steps;j++) {
            let t = lo+(f32(j)+0.5)*stride;
            let z = (axial+t*slope)/span;
            let radial = length(offset+t*tangent)/src.w;
            density += stride*smoothstep(0.,0.07,z)*(1.-smoothstep(0.1,1.,z))*
                (1.-smoothstep(0.22,1.35+0.9*saturate(z),radial));
        }
    }
    return vec3<f32>(1.,0.84,0.57)*(1.-exp(-0.036*density*u.window_params.w));
}

@fragment
fn gtao_composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let ao_size = vec2<i32>(textureDimensions(ao_tex));
    let depth_size = vec2<i32>(textureDimensions(depth_tex));
    let full_px = clamp(vec2<i32>(in.position.xy), vec2<i32>(0), depth_size - vec2<i32>(1));
    let center_depth = linear_depth_px_sized(full_px, depth_size);
    var scene = textureLoad(scene_tex, full_px, 0);
    if u.study.x>=8. {return scene;}
    // Water is already shaded. Test coverage at native resolution after
    // filtering, without allowing its lighting to spread to adjacent land.
    if u.jitter_uv.z>0.5 {
        let z = textureLoad(composite_water,full_px,0).w;
        if z>0. && z<=center_depth+0.015+0.003*z { return scene; }
    }
    // Authored shafts remain visible when the original lightmaps are on.
    var mist = window_mist(full_px,depth_size,center_depth) * select(select(0.09,0.38,u.path.x>1.5),1.,u.gi.w>0.5);
    var blurred = sample_ao_upsampled(full_px, center_depth, ao_size, depth_size);
    if u.study.x>=2. {mist*=0.12;}
    if (u32(u.study.z)&128u)!=0u {mist=vec3<f32>(0.);}
    let view=i32(u.study.y);
    if view==2 {return vec4<f32>(max(blurred.rgb*u.lighting.z,vec3<f32>(0.)),1.);}
    if view==5 {return vec4<f32>(vec3<f32>(blurred.a),1.);}
    if view==8 {return vec4<f32>(mist,1.);}
    if view!=0 {return scene;}
    if u.study.x==4. || u.study.x>=6. {
        let fit=irradiance_fit(full_px,depth_size,ao_size,center_depth,blurred);
        // Remove low-frequency occlusion already represented by the artist.
        // Apply the *difference* in visibility, never another AO product.
        if u.study.x==7. && (u32(u.study.z)&16u)==0u {
            let dv=(blurred.a-fit.a)/(0.35+fit.a);
            scene=vec4<f32>(scene.rgb*(1.+clamp(1.65*dv,-0.46,0.24)),scene.a);
        }
        blurred=vec4<f32>(blurred.rgb-fit.rgb,blurred.a);
    }
    var color = scene;
    // Opaque figures carry their own diffuse fill in signed HDR alpha.
    // Add it after denoising so it follows the skinned mesh without trails.
    if u.gi.w>0.5 && scene.a<0. {
        blurred = vec4<f32>(blurred.rgb + vec3<f32>(-scene.a),blurred.a);
        color.a = 1.;
    }
    if (blurred.a >= 0.9999 && dot(blurred.rgb, blurred.rgb) <= 1e-8) {
        return color;
    }

    var kept = 1.0;
    if (u.fog_params.y > 0.0) {
        let target_uv = (vec2<f32>(full_px) + vec2<f32>(0.5)) / vec2<f32>(depth_size);
        let uv = (target_uv - u.viewport.xy) / u.viewport.zw;
        let here = view_point_from_uv(uv, center_depth);
        let d2 = dot(here, here);
        kept = max(min(exp(-d2 * u.fog_colour.w), 1.0), u.fog_params.x);
    }
    if (kept <= 1e-4) {
        return color;
    }

    // Protect bright emissive/HDR pixels (magic flames, spells, sky glow) from AO/contact darkening,
    // and use a tone-compressed reflectance proxy so pure black voids never lift and highlights never blow out.
    if (kept < 0.9999) {
        // Invert DAO's sRGB fog mix (`dao_common.wesl::mix_hdr_fog`) so AO, contact shadows, and
        // indirect bounce act only on the un-fogged surface radiance while the foreground fog veil
        // stays untouched (exact identity when `factor == 1.0` and `bounce == 0.0`).
        let c_srgb = linear_to_srgb_extended(max(color.rgb, vec3<f32>(0.0)));
        let veil_srgb = (1.0 - kept) * u.fog_colour.rgb;
        let actual_veil = min(c_srgb, veil_srgb);
        let surf_srgb = (c_srgb - actual_veil) / kept;
        let surf_lin = srgb_to_linear_extended(surf_srgb);
        let lit_surf_srgb = linear_to_srgb_extended(apply_ao_and_bounce(surf_lin, blurred, u.lighting.z * kept));
        return vec4<f32>(mist + srgb_to_linear_extended(actual_veil + kept * lit_surf_srgb), color.a);
    }

    return vec4<f32>(mist + apply_ao_and_bounce(color.rgb, blurred, u.lighting.z), color.a);
}
