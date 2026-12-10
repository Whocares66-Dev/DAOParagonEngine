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

const MAX_HALO_LIGHTS: u32 = 32u;

fn linear_depth_uv(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(depth_tex));
    let px = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - vec2<i32>(1));
    let raw = textureLoad(depth_tex, px, 0);
    if (raw <= 1e-6) {
        return u.params.z;
    }
    return u.lens_proj.w / max(raw + u.lens_proj.z, 1e-6);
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
    return max(integral, 0.0) * core;
}

@fragment
fn light_halos(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let count = min(u32(u.params.x), MAX_HALO_LIGHTS);
    if (count == 0u) {
        return vec4<f32>(0.0);
    }

    let ray_unnorm = vec3<f32>((in.uv.x - 0.5) * u.lens_proj.x, (0.5 - in.uv.y) * u.lens_proj.y, 1.0);
    let ray_len = length(ray_unnorm);
    let ray_dir = ray_unnorm / ray_len;
    let t_max = linear_depth_uv(in.uv) * ray_len;

    var accum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i += 1u) {
        let light = u.lights[i];
        let scatter = point_light_scatter(light.pos_radius.xyz, light.pos_radius.w, light.color_core.w, ray_dir, t_max);
        accum += light.color_core.rgb * scatter;
    }

    let scaled = accum * u.params.y;
    // Soft roll-off on overlapping intense halos so clustered torches stay rich without blowing out.
    let halo = scaled / (vec3<f32>(1.0) + scaled * 0.45);
    return vec4<f32>(halo, 0.0);
}
