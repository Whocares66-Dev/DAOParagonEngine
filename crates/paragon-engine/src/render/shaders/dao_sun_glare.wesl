// Optical Camera Lens Flare (Sun Glare) running in Core3d after Sun Shafts and before Super
// Resolution / HDR Bloom.
//
// Two linear HDR passes:
// 1. `sun_glare_visibility` -> 1x1 R16Float (64-tap Gaussian-weighted Vogel-disk depth occlusion
//                                            test around the projected sun, averaging all MSAA
//                                            subsamples when `SUN_GLARE_MSAA` is active, and
//                                            temporally smoothed against the previous frame's
//                                            visibility to eliminate foliage wind flicker)
// 2. `sun_glare_composite`  -> ViewTarget HDR (additive optical lens flare: inverse-square solar
//                                              bloom + constant-width tapered optical streaks,
//                                              compact curved prismatic halo arcs, hollow chromatic
//                                              rings, and translucent polygonal aperture bokeh)

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct SunGlareUniform {
    // xy: camera origin, zw: camera size in target UV.
    viewport: vec4<f32>,
    // x: sun_uv.x, y: sun_uv.y, z: aspect_ratio (width / height), w: sky_depth_threshold
    sun_screen: vec4<f32>,
    // rgb: conditioned linear HDR sun tint * intensity * visibility, w: offscreen_core_fade
    color_core: vec4<f32>,
    // x: ring_ghost_gain, y: occlusion_disc_radius (UV height units),
    // z: temporal_blend in [0, 1] (1.0 snaps immediately with no history), w: unused
    params: vec4<f32>,
};

@if(SUN_GLARE_MSAA)
@group(0) @binding(0) var depth_tex: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var depth_tex: texture_depth_2d;

@group(0) @binding(1) var<uniform> u: SunGlareUniform;
@group(0) @binding(2) var vis_tex: texture_2d<f32>;

const PI: f32 = 3.14159265;
const GOLDEN_ANGLE: f32 = 2.39996323;
const OCCLUSION_TAPS: i32 = 64;

// Convert camera-local UV into clamped full-target UV inside the active camera viewport.
fn sample_target_uv(uv: vec2<f32>, texel: vec2<f32>) -> vec2<f32> {
    let inset = min(0.5 * texel, 0.5 * u.viewport.zw);
    return u.viewport.xy + clamp(uv * u.viewport.zw, inset, u.viewport.zw - inset);
}

fn sky_fraction_at(px: vec2<i32>, sky_threshold: f32) -> f32 {
    @if(SUN_GLARE_MSAA) {
        let samples = textureNumSamples(depth_tex);
        var open = 0.0;
        for (var s = 0u; s < samples; s += 1u) {
            let raw = textureLoad(depth_tex, px, i32(s));
            open += select(0.0, 1.0, raw <= sky_threshold);
        }
        return open / f32(samples);
    }
    @if(!SUN_GLARE_MSAA) {
        let raw = textureLoad(depth_tex, px, 0);
        return select(0.0, 1.0, raw <= sky_threshold);
    }
}

@fragment
fn sun_glare_visibility(_in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(depth_tex));
    let texel = vec2<f32>(1.0) / size;
    let aspect = max(u.sun_screen.z, 0.5);
    let sky_threshold = u.sun_screen.w;
    let disc_radius = u.params.y;

    // When the sun sits slightly off-screen, clamp the probe disc to the nearest viewport edge so
    // solid roofs or cliffs along the border still occlude the glare cleanly.
    let probe_center = clamp(u.sun_screen.xy, vec2<f32>(0.015), vec2<f32>(0.985));
    let inv_taps = 1.0 / f32(OCCLUSION_TAPS);

    var vis_sum = 0.0;
    var weight_sum = 0.0;
    for (var i = 0; i < OCCLUSION_TAPS; i += 1) {
        let frac = (f32(i) + 0.5) * inv_taps;
        let r = sqrt(frac) * disc_radius;
        let angle = f32(i) * GOLDEN_ANGLE;
        let offset = vec2<f32>(cos(angle) * r / aspect, sin(angle) * r);
        let tap_uv = probe_center + offset;
        let target_uv = sample_target_uv(tap_uv, texel);
        let px = clamp(
            vec2<i32>(target_uv * size),
            vec2<i32>(0, 0),
            vec2<i32>(size) - vec2<i32>(1, 1),
        );
        let w = exp(-1.5 * frac);
        vis_sum += sky_fraction_at(px, sky_threshold) * w;
        weight_sum += w;
    }

    let raw_visibility = vis_sum / max(weight_sum, 1e-5);
    let temporal_blend = saturate(u.params.z);
    var visibility = raw_visibility;
    if (temporal_blend < 0.999) {
        let prev_visibility = textureLoad(vis_tex, vec2<i32>(0, 0), 0).r;
        visibility = mix(prev_visibility, raw_visibility, temporal_blend);
    }
    return vec4<f32>(visibility, 0.0, 0.0, 1.0);
}

// Signed distance to a regular N-gon of circumradius `r`, centered at the origin.
fn sd_ngon(p: vec2<f32>, r: f32, sides: f32) -> f32 {
    let len = length(p);
    let an = PI / sides;
    let he = r * cos(an);
    let angle = select(0.0, atan2(p.y, p.x), len > 1e-6);
    let sector = floor((angle + an) / (2.0 * an));
    let local_a = angle - sector * (2.0 * an);
    let q = vec2<f32>(cos(local_a) * len, abs(sin(local_a)) * len);
    let edge_half = r * sin(an);
    let d = vec2<f32>(q.x - he, max(q.y - edge_half, 0.0));
    return select(length(d), d.x, d.x < 0.0 && d.y <= 0.0);
}

fn rotate2d(p: vec2<f32>, c: f32, s: f32) -> vec2<f32> {
    return vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
}

// Translucent hollow/rim-lit polygonal aperture bokeh (never a solid white blob).
fn eval_iris_ghost(
    uv: vec2<f32>,
    center_uv: vec2<f32>,
    aspect: f32,
    radius: f32,
    softness: f32,
    interior_fill: f32,
    sides: f32,
    rot_cs: vec2<f32>,
) -> f32 {
    let delta = vec2<f32>((uv.x - center_uv.x) * aspect, uv.y - center_uv.y);
    let bound = radius + softness * 1.5;
    if (dot(delta, delta) > bound * bound) {
        return 0.0;
    }
    let p = rotate2d(delta, rot_cs.x, rot_cs.y);
    let d = sd_ngon(p, radius, sides);
    let mask = 1.0 - smoothstep(-softness, softness, d);
    // Airy hollow interior + crisp optical diaphragm rim.
    let rim_w = max(radius * 0.13, 0.0035);
    let rim = exp(-pow((d + radius * 0.07) / rim_w, 2.0)) * mask;
    let inner_grad = saturate(1.0 + d / max(radius, 1e-4));
    return mask * (interior_fill * (0.45 + 0.55 * inner_grad)) + rim * (1.0 - interior_fill);
}

// Chromatically-dispersed translucent polygonal aperture reflection along `center + axis * t`.
fn chromatic_iris_ghost(
    uv: vec2<f32>,
    axis_uv: vec2<f32>,
    aspect: f32,
    t: f32,
    radius: f32,
    softness: f32,
    interior_fill: f32,
    sides: f32,
    dispersion: f32,
    rot_cs: vec2<f32>,
    tint: vec3<f32>,
) -> vec3<f32> {
    let center = vec2<f32>(0.5, 0.5);
    let pos_r = center + axis_uv * (t * (1.0 + dispersion));
    let pos_g = center + axis_uv * t;
    let pos_b = center + axis_uv * (t * (1.0 - dispersion));
    let r = eval_iris_ghost(uv, pos_r, aspect, radius * 1.028, softness, interior_fill, sides, rot_cs);
    let g = eval_iris_ghost(uv, pos_g, aspect, radius, softness, interior_fill, sides, rot_cs);
    let b = eval_iris_ghost(uv, pos_b, aspect, radius * 0.972, softness, interior_fill, sides, rot_cs);
    return vec3<f32>(r, g, b) * tint;
}

// Thin chromatically-separated optical glass ring (optional crescent directional weighting).
fn prismatic_ring(
    uv: vec2<f32>,
    ring_center: vec2<f32>,
    aspect: f32,
    radius: f32,
    width: f32,
    chromatic_spread: f32,
    axis_dir: vec2<f32>,
    crescent_floor: f32,
) -> vec3<f32> {
    let p = vec2<f32>((uv.x - ring_center.x) * aspect, uv.y - ring_center.y);
    let r = length(p);
    let max_delta = radius * chromatic_spread + width * 3.5;
    if (abs(r - radius) > max_delta) {
        return vec3<f32>(0.0);
    }
    let dir = select(vec2<f32>(1.0, 0.0), p / r, r > 1e-5);
    let crescent = mix(crescent_floor, 1.0, smoothstep(-0.25, 0.65, dot(dir, axis_dir)));
    let dr = (r - radius * (1.0 + chromatic_spread)) / width;
    let dg = (r - radius) / width;
    let db = (r - radius * (1.0 - chromatic_spread)) / width;
    return vec3<f32>(exp(-dr * dr), exp(-dg * dg), exp(-db * db)) * crescent;
}

@fragment
fn sun_glare_composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.uv - u.viewport.xy) / u.viewport.zw;
    if (any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0))) {
        return vec4<f32>(0.0);
    }

    let sun_vis = textureLoad(vis_tex, vec2<i32>(0, 0), 0).r;
    if (sun_vis <= 1e-4) {
        return vec4<f32>(0.0);
    }

    let sun_uv = u.sun_screen.xy;
    let aspect = max(u.sun_screen.z, 0.5);
    let sun_tint = u.color_core.rgb;
    let core_fade = u.color_core.w;
    let ring_gain = u.params.x;

    // Aspect-corrected offset from the projected sun in screen-height units.
    let rel = vec2<f32>((uv.x - sun_uv.x) * aspect, uv.y - sun_uv.y);
    let dist = length(rel);

    // 1. Physical luminous solar bloom + tapered constant-width optical glare streaks.
    //    Uses inverse-square PSF bloom to melt DAO's hard DefaultSun.dds disc edge into blazing
    //    natural sunlight, plus constant-width tapered optical streaks (not fanning angular wedges).
    let peak_tint = max(max(sun_tint.r, sun_tint.g), sun_tint.b);
    let warm_white = mix(sun_tint, vec3<f32>(1.0, 0.96, 0.88) * peak_tint, 0.62);

    let glow_fade = 1.0 - smoothstep(0.28, 0.78, dist);
    // Rich golden-white aureole that softens and envelops the solar disc border.
    let psf_core = (0.0042 / (dist * dist + 0.0042)) * 0.72 * core_fade;
    let soft_halo = (exp(-dist * dist * 75.0) * 0.55 + exp(-dist * 7.5) * 0.24) * glow_fade * core_fade;

    // Constant-width tapered horizontal + subtle asymmetric diagonal optical lens streaks.
    let h_streak = exp(-abs(rel.y) * 52.0) * exp(-abs(rel.x) * 3.6) * 0.24
        + exp(-abs(rel.y) * 18.0) * exp(-abs(rel.x) * 5.8) * 0.14;
    let p_d1 = rotate2d(rel, 0.8829, 0.4695);   // +28 deg
    let p_d2 = rotate2d(rel, 0.8290, -0.5592);  // -34 deg
    let d1_streak = exp(-abs(p_d1.y) * 62.0) * exp(-abs(p_d1.x) * 5.2) * 0.14
        + exp(-abs(p_d1.y) * 22.0) * exp(-abs(p_d1.x) * 8.0) * 0.07;
    let d2_streak = exp(-abs(p_d2.y) * 68.0) * exp(-abs(p_d2.x) * 6.0) * 0.11
        + exp(-abs(p_d2.y) * 24.0) * exp(-abs(p_d2.x) * 9.0) * 0.055;
    let streaks = (h_streak + d1_streak + d2_streak) * glow_fade * core_fade;

    let burst_raw = warm_white * (psf_core + h_streak * 0.55 * glow_fade * core_fade)
        + sun_tint * (soft_halo + streaks);
    var rgb = burst_raw / (vec3<f32>(1.0) + burst_raw * 0.48);

    // 2. Optical axis from the sun through viewport center (0.5, 0.5) into the opposite quadrant.
    let axis_uv = vec2<f32>(0.5, 0.5) - sun_uv;
    let axis_aspect = vec2<f32>(axis_uv.x * aspect, axis_uv.y);
    let axis_len = length(axis_aspect);
    // Smoothly damp rings & ghosts when staring dead-center at the sun so reflections never pile up.
    let lens_vis = smoothstep(0.05, 0.22, axis_len) * ring_gain;

    if (lens_vis > 1e-4) {
        let axis_dir = axis_aspect / max(axis_len, 1e-5);
        let center = vec2<f32>(0.5, 0.5);

        // 2a. Compact curved prismatic halo arc opposite the sun (delicate, warm optical shimmer,
        //     fading smoothly to zero on the sun-facing half).
        let main_ring = prismatic_ring(
            uv,
            center + axis_uv * 0.14,
            aspect,
            0.22,
            0.0072,
            0.013,
            axis_dir,
            0.0,
        ) * vec3<f32>(1.06, 0.98, 0.90) * 0.088;

        // 2b. Secondary small hollow chromatic lens ring along the opposite optical axis.
        let mid_ring = prismatic_ring(
            uv,
            center + axis_uv * 0.44,
            aspect,
            0.082,
            0.0052,
            0.015,
            axis_dir,
            0.22,
        ) * vec3<f32>(1.05, 0.96, 0.88) * 0.072;

        // 2c. Small delicate outer optical ring further down the axis.
        let far_ring = prismatic_ring(
            uv,
            center + axis_uv * 0.84,
            aspect,
            0.044,
            0.0042,
            0.016,
            axis_dir,
            0.28,
        ) * vec3<f32>(0.98, 1.01, 1.04) * 0.062;

        // 2d. Compact, translucent polygonal aperture bokeh reflections (subtle glass coating tints).
        let hex_cs = vec2<f32>(0.9659258, 0.2588190);  // 15 deg diaphragm rotation
        let oct_cs = vec2<f32>(0.9238795, 0.3826834);  // 22.5 deg diaphragm rotation

        var ghosts = vec3<f32>(0.0);
        // Subtle warm translucent bokeh between sun and center.
        ghosts += chromatic_iris_ghost(
            uv, axis_uv, aspect, -0.32, 0.020, 0.008, 0.34, 6.0, 0.014, hex_cs,
            vec3<f32>(1.06, 0.90, 0.68) * 0.076,
        );
        // Delicate champagne aperture polygon just past center.
        ghosts += chromatic_iris_ghost(
            uv, axis_uv, aspect, 0.14, 0.028, 0.010, 0.36, 6.0, 0.016, hex_cs,
            vec3<f32>(0.94, 1.02, 0.98) * 0.068,
        );
        // Small translucent amber octagonal iris ghost.
        ghosts += chromatic_iris_ghost(
            uv, axis_uv, aspect, 0.34, 0.040, 0.012, 0.38, 8.0, 0.015, oct_cs,
            vec3<f32>(1.08, 0.86, 0.68) * 0.078,
        );
        // Compact crisp golden-amber hexagonal glint.
        ghosts += chromatic_iris_ghost(
            uv, axis_uv, aspect, 0.56, 0.018, 0.007, 0.38, 6.0, 0.016, hex_cs,
            vec3<f32>(1.06, 0.96, 0.76) * 0.092,
        );
        // Soft translucent golden octagon near opposite mirror point.
        ghosts += chromatic_iris_ghost(
            uv, axis_uv, aspect, 0.80, 0.048, 0.014, 0.34, 8.0, 0.017, oct_cs,
            vec3<f32>(1.02, 0.92, 0.70) * 0.070,
        );
        // Delicate outer aperture polygon.
        ghosts += chromatic_iris_ghost(
            uv, axis_uv, aspect, 1.08, 0.058, 0.017, 0.30, 8.0, 0.018, oct_cs,
            vec3<f32>(1.04, 0.90, 0.74) * 0.064,
        );

        let lens = (main_ring + mid_ring + far_ring + ghosts) * sun_tint * lens_vis;
        // Soft ceiling keeps every ring and ghost subtle and translucent, never clipping to white.
        rgb += lens / (vec3<f32>(1.0) + lens * 1.6);
    }

    // Apply smooth solar-disc occlusion visibility.
    return vec4<f32>(rgb * sun_vis, 0.0);
}
