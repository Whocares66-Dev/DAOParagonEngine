// Depth-aware analytical volumetric point-light atmospheric halos running in Core3d before bloom.
//
// Evaluates the exact closed-form windowed inverse-square scattering integral along each pixel's
// view ray from the camera to the scene's reverse-Z depth surface:
//
//   I(s0, s1) = integral_{s0}^{s1} (1 / (d_perp^2 + core^2 + s^2) - 1 / (R^2 + core^2)) ds
//             = (atan(s1 / a) - atan(s0 / a)) / a - (s1 - s0) / (R^2 + core^2)
//
// where a = sqrt(d_perp^2 + core^2) and [s0, s1] is the ray chord inside the light sphere clamped
// to [0, t_max]. Because [t0, t1] stops at t_max, halos naturally vanish behind foreground pillars,
// walls, and characters with zero raymarch banding.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct HaloLight {
    // xyz: camera-forward position (+X right, +Y up, +Z into screen, metres), w: halo radius (metres)
    pos_radius: vec4<f32>,
    // rgb: linear HDR light radiance (pre-scaled by distance/camera fade), w: soft core radius (metres)
    color_core: vec4<f32>,
};

struct LightHalosUniform {
    // x: lens_x = 2 / clip_from_view[0].x
    // y: lens_y = 2 / clip_from_view[1].y
    // z: proj_c22 = clip_from_view[2].z
    // w: proj_c32 = clip_from_view[3].z
    lens_proj: vec4<f32>,
    // x: active light count (as f32), y: scatter strength, z: sky fallback depth (metres), w: unused
    params: vec4<f32>,
    lights: array<HaloLight, 32>,
};

@if(HALOS_MSAA)
@group(0) @binding(0) var depth_tex: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var depth_tex: texture_depth_2d;

@group(0) @binding(1) var<uniform> u: LightHalosUniform;
@group(0) @binding(2) var halo_tex: texture_2d<f32>;

const MAX_HALO_LIGHTS: u32 = 32u;
const HALO_BILATERAL_SHARPNESS: f32 = 4.0;

fn linear_depth_px(px: vec2<i32>) -> f32 {
    let size = vec2<i32>(textureDimensions(depth_tex));
    let clamped = clamp(px, vec2<i32>(0), size - vec2<i32>(1));
    let raw = textureLoad(depth_tex, clamped, 0);
    if (raw <= 1e-6) {
        return u.params.z;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
}

fn linear_depth_uv(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_tex));
    return linear_depth_px(vec2<i32>(floor(uv * size)));
}

// Closed-form windowed volumetric scattering integral along the ray segment [0, t_max] inside
// a sphere of radius `radius` centered at `light_pos`.
fn point_light_scatter(light_pos: vec3<f32>, radius: f32, core: f32, ray_dir: vec3<f32>, t_max: f32) -> f32 {
    let t_closest = dot(light_pos, ray_dir);
    let d_perp_sq = max(dot(light_pos, light_pos) - t_closest * t_closest, 0.0);
    let r_sq = radius * radius;
    if (d_perp_sq >= r_sq) {
        return 0.0;
    }
    let half_chord = sqrt(r_sq - d_perp_sq);
    let t0 = max(0.0, t_closest - half_chord);
    let t1 = min(t_max, t_closest + half_chord);
    if (t1 <= t0) {
        return 0.0;
    }
    let s0 = t0 - t_closest;
    let s1 = t1 - t_closest;
    let core_sq = core * core;
    let a = sqrt(d_perp_sq + core_sq);
    let integral = (atan(s1 / a) - atan(s0 / a)) / a - (s1 - s0) / (r_sq + core_sq);
    // Smooth cubic radial feather dissolves the outer bounding sphere so halos melt organically
    // into surrounding air instead of showing a spherical/oval silhouette.
    let radial = saturate(1.0 - d_perp_sq / r_sq);
    let feather = radial * radial * radial;
    return max(integral, 0.0) * core * feather;
}

@fragment
fn light_halos(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let count = min(u32(u.params.x), MAX_HALO_LIGHTS);
    let scene_depth = linear_depth_uv(in.uv);
    if (count == 0u) {
        return vec4<f32>(0.0, 0.0, 0.0, scene_depth);
    }

    let ray_unnorm = vec3<f32>((in.uv.x - 0.5) * u.lens_proj.x, (0.5 - in.uv.y) * u.lens_proj.y, 1.0);
    let ray_len = length(ray_unnorm);
    let ray_dir = ray_unnorm / ray_len;
    let t_max = scene_depth * ray_len;

    var accum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i += 1u) {
        let light = u.lights[i];
        let scatter = point_light_scatter(light.pos_radius.xyz, light.pos_radius.w, light.color_core.w, ray_dir, t_max);
        accum += light.color_core.rgb * scatter;
    }

    let scaled = accum * u.params.y;
    // Soft roll-off on overlapping intense halos so clustered torches stay rich without blowing out.
    let halo = scaled / (vec3<f32>(1.0) + scaled * 0.45);
    // `.a` stores linear depth for bilateral upsampling on the >1080p half-res path;
    // the direct <=1080p path masks writes to ColorWrites::COLOR so ViewTarget alpha is untouched.
    return vec4<f32>(halo, scene_depth);
}

@fragment
fn light_halos_upsample(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let depth_size = vec2<i32>(textureDimensions(depth_tex));
    let full_px = clamp(vec2<i32>(in.position.xy), vec2<i32>(0), depth_size - vec2<i32>(1));
    let center_depth = linear_depth_px(full_px);

    let halo_size = vec2<i32>(textureDimensions(halo_tex));
    let coord = in.uv * vec2<f32>(halo_size) - vec2<f32>(0.5);
    let base = vec2<i32>(floor(coord));
    let f = clamp(coord - vec2<f32>(base), vec2<f32>(0.0), vec2<f32>(1.0));

    var sum = vec3<f32>(0.0);
    var weight_sum = 0.0;
    var best_rgb = vec3<f32>(0.0);
    var best_diff = 1e9;
    for (var dy = 0; dy <= 1; dy += 1) {
        let wy = select(1.0 - f.y, f.y, dy == 1);
        for (var dx = 0; dx <= 1; dx += 1) {
            let wx = select(1.0 - f.x, f.x, dx == 1);
            let tap_px = clamp(base + vec2<i32>(dx, dy), vec2<i32>(0), halo_size - vec2<i32>(1));
            let sample_val = textureLoad(halo_tex, tap_px, 0);
            let tap_depth = sample_val.a;
            let depth_denom = max(min(center_depth, tap_depth), 0.25);
            let rel_diff = abs(tap_depth - center_depth) / depth_denom;
            if (rel_diff < best_diff) {
                best_diff = rel_diff;
                best_rgb = sample_val.rgb;
            }
            let w = wx * wy * exp(-HALO_BILATERAL_SHARPNESS * rel_diff);
            sum += sample_val.rgb * w;
            weight_sum += w;
        }
    }
    let rgb = select(best_rgb, sum / max(weight_sum, 1e-5), weight_sum > 1e-5);
    return vec4<f32>(rgb, 0.0);
}
