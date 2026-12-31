// Volumetric Sunlight Shafts (Screen-Space Crepuscular Rays) running in Core3d after XeGTAO and
// before HDR bloom.
//
// Two passes:
// 1. `sun_shafts_march`     -> Half-res R16Float (IGN-jittered radial occlusion march toward sun UV)
// 2. `sun_shafts_composite` -> ViewTarget HDR    (3x3 depth-aware bilateral upsample + Mie/HG phase
//                                                 boost + additive linear HDR composite)

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_common::interleaved_gradient_noise;

struct SunShaftsUniform {
    // x: lens_x = 2 / clip_from_view[0].x
    // y: lens_y = 2 / clip_from_view[1].y
    // z: proj_c22 = clip_from_view[2].z
    // w: proj_c32 = clip_from_view[3].z
    lens_proj: vec4<f32>,
    // xy: camera origin, zw: camera size in target UV.
    viewport: vec4<f32>,
    // x: sun_uv.x, y: sun_uv.y, z: aspect_ratio (width / height), w: sky_depth_threshold
    sun_screen: vec4<f32>,
    // xyz: unit vector toward sun in +Z-forward view space, w: per-step exponential decay
    sun_view_decay: vec4<f32>,
    // rgb: conditioned linear HDR sun color * intensity * visibility, w: max_march_uv
    color_reach: vec4<f32>,
    // x: 1.0 / half_width, y: 1.0 / half_height, z: sample step count, w: unused
    texel_steps: vec4<f32>,
};

@if(SUN_SHAFTS_MSAA)
@group(0) @binding(0) var depth_tex: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var depth_tex: texture_depth_2d;

@group(0) @binding(1) var<uniform> u: SunShaftsUniform;
@group(0) @binding(2) var shaft_tex: texture_2d<f32>;
@group(0) @binding(3) var shaft_sampler: sampler;

const SHAFTS_SKY_DEPTH: f32 = 10000.0;
const SHAFTS_HG_G: f32 = 0.72;
const SHAFTS_BILATERAL_SHARPNESS: f32 = 1.25;
// Effective angular radius of the solar disc (in UV height units) for soft crepuscular penumbrae.
const SHAFTS_SUN_DISC_RADIUS: f32 = 0.022;

// March and blur in camera UV. Convert only texture taps to the full target.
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
    if (raw <= u.sun_screen.w) {
        return SHAFTS_SKY_DEPTH;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
}

fn linear_depth_uv(uv: vec2<f32>) -> f32 {
    return linear_depth_from_raw(raw_depth_uv(uv));
}

@fragment
fn sun_shafts_march(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.uv - u.viewport.xy) / u.viewport.zw;
    let sun_uv = u.sun_screen.xy;
    let aspect = u.sun_screen.z;
    let sky_threshold = u.sun_screen.w;
    let decay = u.sun_view_decay.w;
    let max_march = u.color_reach.w;
    let steps = i32(u.texel_steps.z);

    let delta = sun_uv - uv;
    let sun_dist = length(vec2<f32>(delta.x * aspect, delta.y));
    let outer_fade = 1.0 - smoothstep(0.95, 1.85, sun_dist);
    if (any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) || outer_fade <= 1e-4 || steps <= 0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let radial = outer_fade / (1.0 + sun_dist * sun_dist * 2.2);

    let uv_dist = length(delta);
    let march_len = min(uv_dist, max_march);
    let step_vec = select(
        vec2<f32>(0.0),
        delta * (march_len / (uv_dist * f32(steps))),
        uv_dist > 1e-5,
    );

    // Jimenez interleaved gradient noise jitter removes radial step banding, while a finite
    // solar-disc tangential offset per tap creates physical penumbrae so light wraps softly
    // around thin ridges, branches, and distant silhouettes instead of cutting razor-sharp gaps.
    let pixel = in.position.xy;
    let jitter = interleaved_gradient_noise(pixel);
    let jitter_t = interleaved_gradient_noise(pixel + vec2<f32>(17.0, 31.0));
    let dir_uv = select(vec2<f32>(1.0, 0.0), delta / uv_dist, uv_dist > 1e-5);
    let perp_uv = vec2<f32>(-dir_uv.y / max(aspect, 0.5), dir_uv.x);
    let inv_steps = 1.0 / f32(steps);

    var accum = 0.0;
    var weight_sum = 0.0;
    var weight = 1.0;
    for (var i = 0; i < steps; i += 1) {
        let step_f = f32(i) + jitter;
        let frac = step_f * inv_steps;
        let angle = (f32(i) * 0.61803399 + jitter_t) * 6.2831853;
        let disc_spread = sin(angle) * (SHAFTS_SUN_DISC_RADIUS * frac);
        let sample_uv = uv + step_vec * step_f + perp_uv * disc_spread;
        let raw = raw_depth_uv(sample_uv);
        let sky = select(0.0, 1.0, raw <= sky_threshold);
        accum += sky * weight;
        weight_sum += weight;
        weight *= decay;
    }

    let shaft = (accum / max(weight_sum, 1e-5)) * radial;
    return vec4<f32>(shaft, 0.0, 0.0, 1.0);
}

@fragment
fn sun_shafts_composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.uv - u.viewport.xy) / u.viewport.zw;
    let half_texel = u.texel_steps.xy / u.viewport.zw;
    if (any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0))) {
        return vec4<f32>(0.0);
    }
    let center_depth = linear_depth_uv(uv);
    let aspect = u.sun_screen.z;

    // Anisotropic atmospheric blur: wider perpendicular to the sun ray so crepuscular edges
    // dissolve smoothly and envelop foreground silhouettes naturally, while staying compact
    // along the ray direction and softly depth-weighted.
    let delta = u.sun_screen.xy - uv;
    let uv_dist = length(delta);
    let ray_dir = select(vec2<f32>(1.0, 0.0), delta / uv_dist, uv_dist > 1e-5);
    let perp_dir = vec2<f32>(-ray_dir.y / max(aspect, 0.5), ray_dir.x);
    let step_unit = max(half_texel.x, half_texel.y);
    let perp_step = perp_dir * (step_unit * mix(2.2, 4.5, saturate(uv_dist * 1.4)));
    let ray_step = ray_dir * (step_unit * 1.75);

    var sum = 0.0;
    var weight_sum = 0.0;
    for (var dt = -2; dt <= 2; dt += 1) {
        for (var dr = -1; dr <= 1; dr += 1) {
            let tap_uv = uv + perp_step * f32(dt) + ray_step * f32(dr);
            let tap_depth = linear_depth_uv(tap_uv);
            let depth_denom = max(min(center_depth, tap_depth), 0.25);
            let rel_diff = abs(tap_depth - center_depth) / depth_denom;
            let spatial_w = exp(-0.28 * f32(dt * dt) - 0.5 * f32(dr * dr));
            let depth_w = mix(0.35, 1.0, exp(-SHAFTS_BILATERAL_SHARPNESS * rel_diff));
            let w = spatial_w * depth_w;
            sum += textureSampleLevel(shaft_tex, shaft_sampler, sample_target_uv(tap_uv, u.texel_steps.xy), 0.0).r * w;
            weight_sum += w;
        }
    }
    let shaft = sum / max(weight_sum, 1e-5);
    if (shaft <= 1e-5) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    // Physical Mie / Henyey-Greenstein forward-scattering aureole along the true 3D view ray.
    let view_dir = normalize(vec3<f32>(
        (uv.x - 0.5) * u.lens_proj.x,
        (0.5 - uv.y) * u.lens_proj.y,
        1.0,
    ));
    let cos_theta = clamp(dot(view_dir, u.sun_view_decay.xyz), -1.0, 1.0);
    let g2 = SHAFTS_HG_G * SHAFTS_HG_G;
    let hg_denom = max(1.0 + g2 - 2.0 * SHAFTS_HG_G * cos_theta, 0.08);
    let hg = (1.0 - g2) / (hg_denom * sqrt(hg_denom));
    let phase = 0.45 + 0.55 * saturate(hg / 12.0);

    // Gentle distance attenuation keeps close-up dialogue faces clean while giving distant
    // architecture, foliage, and sky full atmospheric volume.
    let depth_factor = mix(0.55, 1.0, smoothstep(1.5, 16.0, center_depth));
    let rgb = u.color_reach.rgb * (shaft * phase * depth_factor);
    return vec4<f32>(rgb, 0.0);
}
