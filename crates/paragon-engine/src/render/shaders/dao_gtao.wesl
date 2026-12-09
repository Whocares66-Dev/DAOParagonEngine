// Ground-Truth Ambient Occlusion (Jimenez et al. 2016 / Intel XeGTAO), ported from
// DAOElgaraShaders (occlusion.hlsl + occlusion_blur.hlsl) to Bevy's reverse-Z depth buffer
// and linear HDR view target.
//
// Three passes:
// 1. `gtao_trace`             -> R16Float scratch A (cosine-weighted 4-slice x 3-step horizon AO)
// 2. `gtao_blur_h`            -> R16Float scratch B (9-tap depth-aware horizontal bilateral blur)
// 3. `gtao_blur_v_composite`  -> ViewTarget HDR     (9-tap vertical bilateral blur + emissive-safe multiply)

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct GtaoUniform {
    // x: lens_x = 2 / clip_from_view[0].x
    // y: lens_y = 2 / clip_from_view[1].y
    // z: proj_c22 = clip_from_view[2].z
    // w: proj_c32 = clip_from_view[3].z
    lens_proj: vec4<f32>,
    // x: strength exponent
    // y: world-space search radius in meters
    // z: 1.0 / width
    // w: 1.0 / height
    params: vec4<f32>,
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

fn raw_depth_at(px: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(depth_tex));
    let p = clamp(px, vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(depth_tex, p, 0);
}

fn linear_depth_from_raw(raw: f32) -> f32 {
    if (raw <= 1e-6) {
        return GTAO_SKY_DEPTH;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
}

fn linear_depth_uv(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_tex));
    let px = vec2<i32>(floor(uv * size));
    return linear_depth_from_raw(raw_depth_at(px));
}

// View-space point: x right, y up, z into the screen, in meters.
fn view_point(uv: vec2<f32>) -> vec3<f32> {
    let depth = linear_depth_uv(uv);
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

@fragment
fn gtao_trace(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let texel = u.params.zw;
    let here = view_point(uv);
    if (here.z >= GTAO_FAR) {
        return vec4<f32>(1.0, 0.0, 0.0, 1.0);
    }

    let across = vec2<f32>(texel.x, 0.0);
    let down = vec2<f32>(0.0, texel.y);
    let dx = surface_along(here, view_point(uv - across), view_point(uv + across));
    let dy = surface_along(here, view_point(uv - down), view_point(uv + down));
    let raw_n = cross(dx, dy);
    let n_len = length(raw_n);
    if (n_len < 1e-6) {
        return vec4<f32>(1.0, 0.0, 0.0, 1.0);
    }
    var normal = raw_n / n_len;
    if (normal.z > 0.0) {
        normal = -normal;
    }

    let view_dir = normalize(-here);
    let lens_x = u.lens_proj.x;
    let lens_y = u.lens_proj.y;
    let radius = min(u.params.y, GTAO_MOST_OF_SCREEN * lens_y * here.z);
    let reach = radius / max(lens_y * here.z, 1e-5);
    if (reach < 2.0 * texel.y) {
        return vec4<f32>(1.0, 0.0, 0.0, 1.0);
    }

    let rise = 0.004 + 0.001 * here.z;
    let pixel = in.position.xy;
    let ig = vec2<f32>(0.06711056, 0.00583715);
    let turn = fract(52.9829189 * fract(dot(pixel, ig)));
    let shift = fract(52.9829189 * fract(dot(pixel + vec2<f32>(47.0), ig)));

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
            let offset = along * max(part * part, 1.5 * texel.y / max(reach, 1e-5));
            on = max(on, horizon_cos(view_point(uv + offset) - here, view_dir, normal, low_on, radius, rise));
            back = max(back, horizon_cos(view_point(uv - offset) - here, view_dir, normal, low_back, radius, rise));
        }

        open += share * (
            horizon_arc(-acos(clamp(back, -1.0, 1.0)), n, cos_n)
            + horizon_arc(acos(clamp(on, -1.0, 1.0)), n, cos_n)
        );
    }

    let normalized = max(saturate(open / f32(GTAO_SLICES)), 1e-4);
    var ao = max(pow(normalized, u.params.x), GTAO_LEAST);
    ao = mix(ao, 1.0, saturate(here.z / GTAO_FAR));
    return vec4<f32>(ao, 0.0, 0.0, 1.0);
}

fn bilateral_blur(uv: vec2<f32>, step_uv: vec2<f32>) -> f32 {
    let center_depth = linear_depth_uv(uv);
    if (center_depth >= GTAO_FAR) {
        return 1.0;
    }
    var sum = 0.0;
    var weights = 0.0;
    for (var i = -GTAO_BLUR_REACH; i <= GTAO_BLUR_REACH; i += 1) {
        let fi = f32(i);
        let at = uv + step_uv * fi;
        let apart = abs(linear_depth_uv(at) - center_depth) / max(center_depth, 1e-4);
        let weight = exp(-0.18 * fi * fi - GTAO_BLUR_SHARPNESS * apart);
        sum += textureSampleLevel(ao_tex, ao_sampler, at, 0.0).r * weight;
        weights += weight;
    }
    return sum / max(weights, 1e-5);
}

@fragment
fn gtao_blur_h(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let ao = bilateral_blur(in.uv, vec2<f32>(u.params.z, 0.0));
    return vec4<f32>(ao, 0.0, 0.0, 1.0);
}

@fragment
fn gtao_blur_v_composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let ao = bilateral_blur(in.uv, vec2<f32>(0.0, u.params.w));
    let color = textureSampleLevel(scene_tex, ao_sampler, in.uv, 0.0);
    // Protect bright emissive/HDR pixels (magic flames, spells, sky glow) from AO darkening.
    let luma = max(dot(color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
    let protect = 1.0 / (1.0 + luma * 2.0);
    let factor = mix(1.0, ao, protect);
    return vec4<f32>(color.rgb * factor, color.a);
}
