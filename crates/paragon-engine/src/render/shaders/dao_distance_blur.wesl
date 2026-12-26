// Far-Only Exploration Distance Blur running in Core3d after Sun Glare and before Super Resolution
// / HDR Bloom. Softens distant silhouettes and far horizons using a foreground-protected 19-tap
// 3-ring hexagonal disc gather in linear HDR, leaving close gameplay, party, and foreground edges
// 100% crisp with zero foreground-to-background bleed.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct DistanceBlurUniform {
    // x: lens_x, y: lens_y, z: proj_c22, w: proj_c32
    lens_proj: vec4<f32>,
    // xy: camera origin, zw: camera size in target UV
    viewport: vec4<f32>,
    // x: start_distance (m), y: 1.0 / far_span (1/m), z: max_radius_px, w: strength (0..1)
    blur_params: vec4<f32>,
    // x: sky_depth_threshold, yzw: unused
    sky_params: vec4<f32>,
};

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;
@if(DISTANCE_BLUR_MSAA)
@group(0) @binding(2) var depth_tex: texture_depth_multisampled_2d;
@else
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var<uniform> u: DistanceBlurUniform;

const DIST_SKY: f32 = 10000.0;
const COC_DEADZONE: f32 = 0.005;

// 18 hexagonal taps arranged in 3 concentric rings (radii 0.36, 0.68, 1.00) with alternating 30 deg
// rotation so the disc stays smooth and noise-free without temporal jitter.
const DISC_OFFSETS: array<vec2<f32>, 18> = array<vec2<f32>, 18>(
    // Ring 1 (r = 0.36)
    vec2<f32>(0.3600, 0.0000),
    vec2<f32>(0.1800, 0.3118),
    vec2<f32>(-0.1800, 0.3118),
    vec2<f32>(-0.3600, 0.0000),
    vec2<f32>(-0.1800, -0.3118),
    vec2<f32>(0.1800, -0.3118),
    // Ring 2 (r = 0.68, rotated 30 deg)
    vec2<f32>(0.5889, 0.3400),
    vec2<f32>(0.0000, 0.6800),
    vec2<f32>(-0.5889, 0.3400),
    vec2<f32>(-0.5889, -0.3400),
    vec2<f32>(0.0000, -0.6800),
    vec2<f32>(0.5889, -0.3400),
    // Ring 3 (r = 1.00)
    vec2<f32>(1.0000, 0.0000),
    vec2<f32>(0.5000, 0.8660),
    vec2<f32>(-0.5000, 0.8660),
    vec2<f32>(-1.0000, 0.0000),
    vec2<f32>(-0.5000, -0.8660),
    vec2<f32>(0.5000, -0.8660),
);

const DISC_WEIGHTS: array<f32, 18> = array<f32, 18>(
    0.92, 0.92, 0.92, 0.92, 0.92, 0.92,
    0.68, 0.68, 0.68, 0.68, 0.68, 0.68,
    0.42, 0.42, 0.42, 0.42, 0.42, 0.42,
);

fn linear_depth_from_raw(raw: f32) -> f32 {
    if (raw <= u.sky_params.x) {
        return DIST_SKY;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
}

// Conservative minimum linear depth across MSAA subsamples so any pixel touching a crisp
// foreground silhouette (village roof, post, hero) evaluates to foreground depth and is never
// blurred or bled into the background.
fn min_linear_depth(px: vec2<i32>) -> f32 {
    @if(DISTANCE_BLUR_MSAA) {
        let samples = textureNumSamples(depth_tex);
        var min_d = DIST_SKY;
        for (var s = 0u; s < samples; s++) {
            min_d = min(min_d, linear_depth_from_raw(textureLoad(depth_tex, px, i32(s))));
        }
        return min_d;
    }
    @else {
        return linear_depth_from_raw(textureLoad(depth_tex, px, 0));
    }
}

fn far_coc(dist: f32) -> f32 {
    let t = saturate((dist - u.blur_params.x) * u.blur_params.y);
    return t * t * (3.0 - 2.0 * t);
}

@fragment
fn distance_blur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let tex_size = vec2<i32>(textureDimensions(scene_tex));
    let tex_size_f = vec2<f32>(tex_size);
    let px = clamp(vec2<i32>(floor(in.uv * tex_size_f)), vec2<i32>(0), tex_size - vec2<i32>(1));
    let center = textureLoad(scene_tex, px, 0);

    let local_uv = (in.uv - u.viewport.xy) / u.viewport.zw;
    if (any(local_uv < vec2<f32>(0.0)) || any(local_uv >= vec2<f32>(1.0))
        || u.blur_params.z <= 0.05 || u.blur_params.w <= 0.001)
    {
        return center;
    }

    let center_coc = far_coc(min_linear_depth(px));
    if (center_coc <= COC_DEADZONE) {
        return center;
    }

    let vp_min_f = u.viewport.xy * tex_size_f;
    let vp_max_f = (u.viewport.xy + u.viewport.zw) * tex_size_f - vec2<f32>(1.0);
    let vp_min = clamp(vec2<i32>(ceil(vp_min_f)), vec2<i32>(0), tex_size - vec2<i32>(1));
    let vp_max = clamp(vec2<i32>(floor(vp_max_f)), vp_min, tex_size - vec2<i32>(1));
    let uv_min = (vec2<f32>(vp_min) + vec2<f32>(0.5)) / tex_size_f;
    let uv_max = (vec2<f32>(vp_max) + vec2<f32>(0.5)) / tex_size_f;

    let radius_px = u.blur_params.z * max(center_coc, 0.25);
    let inv_size = vec2<f32>(1.0) / tex_size_f;

    var color_sum = center.rgb;
    var w_sum = 1.0;

    for (var i = 0; i < 18; i++) {
        let delta_px = DISC_OFFSETS[i] * radius_px;
        let tap_px = clamp(vec2<i32>(round(vec2<f32>(px) + delta_px)), vp_min, vp_max);
        let tap_coc = far_coc(min_linear_depth(tap_px));
        if (tap_coc > 0.01) {
            let tap_uv = clamp(in.uv + delta_px * inv_size, uv_min, uv_max);
            let tap_rgb = textureSampleLevel(scene_tex, scene_sampler, tap_uv, 0.0).rgb;
            let w = DISC_WEIGHTS[i] * min(tap_coc, center_coc);
            color_sum += tap_rgb * w;
            w_sum += w;
        }
    }

    let blurred = color_sum / w_sum;
    let blend = saturate(center_coc * u.blur_params.w);
    return vec4<f32>(mix(center.rgb, blurred, blend), center.a);
}
