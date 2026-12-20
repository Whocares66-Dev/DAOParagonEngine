// da_dof, the game's depth of field, ported from the game's own listings (DAOElgaraShaders,
// build/scratch/materials/listings: cocdownsample, twopassblurcochorizontl, twopassblurcocvertical, smallblur,
// composedof; da_dof.ffx.xml) and upgraded with depth-aware signed-CoC filtering to eliminate vanilla's
// foreground-to-background silhouette halo and point-sampled / MSAA sample-0 cutout shimmer.
// Colour follows the frame's compositing space (dao_frame.wesl).
//
// Paragon reads view depth directly from the main pass's reverse-Z depth buffer (infinite far plane: depth = near / z)
// instead of vanilla's oC1 depth packing; where nothing was drawn, distance is clamped to fFocalPlane.
//
// Half-resolution targets pack a signed Circle of Confusion into alpha (`0.5 + 0.5 * signed_coc`):
// - `> 0.5`: near out-of-focus (`near_coc = signed_coc`), dilated softly over in-focus geometry behind it.
// - `== 0.5`: in-focus (`near_coc = 0`, `far_coc = 0`), rejected from background gathers so crisp foreground
//   silhouettes never bleed halos into the blurred background.
// - `< 0.5`: far out-of-focus (`far_coc = -signed_coc`), blurred with `min(tap_far, center_far)` weighting and
//   upsampled with a 4-tap CoC-gated bilinear filter in `dof_compose`.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct PassValues {
    v: array<vec4<f32>, 6>,
};

@group(0) @binding(0) var first: texture_2d<f32>;    // the frame, or the stage's input
@group(0) @binding(1) var second: texture_2d<f32>;   // the downsampled circle (vertical blur)
@if(DAO_DOF_MSAA)
@group(0) @binding(2) var depth: texture_depth_multisampled_2d;
@if(!DAO_DOF_MSAA)
@group(0) @binding(2) var depth: texture_depth_2d;
@group(0) @binding(3) var point_sampler: sampler;
@group(0) @binding(4) var<uniform> values: PassValues;

const WEIGHTS: array<f32, 7> = array<f32, 7>(0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05);
const COC_DEADZONE: f32 = 0.005;

fn value(i: u32) -> f32 {
    return values.v[i / 4u][i % 4u];
}

// Keep in sync with dao_frame_compute.wgsl.
fn pack_coc(signed_coc: f32) -> f32 {
    return clamp(signed_coc, -1.0, 1.0) * 0.5 + 0.5;
}

fn unpack_coc(a: f32) -> f32 {
    return a * 2.0 - 1.0;
}

fn near_from_coc(c: f32) -> f32 {
    return select(c, 0.0, c <= COC_DEADZONE);
}

fn far_from_coc(c: f32) -> f32 {
    return select(-c, 0.0, -c <= COC_DEADZONE);
}

fn distance_from_depth(d: f32, near: f32, focal_plane: f32) -> f32 {
    if d <= 0.0 {
        return focal_plane;
    }
    return min(near / d, focal_plane);
}

// Per-pixel near/far CoC for downsampling: max near across MSAA samples, min far across MSAA samples so
// anti-aliased foreground silhouette pixels never contaminate the background blur with foreground colour.
fn downsample_pixel_coc(
    px: vec2<i32>,
    near_edge: f32,
    near_scale: f32,
    far_edge: f32,
    far_scale: f32,
    cam_near: f32,
    focal_plane: f32,
) -> vec2<f32> {
    @if(DAO_DOF_MSAA) {
        let samples = textureNumSamples(depth);
        var tap_near = 0.0;
        var tap_far_min = 1.0;
        for (var s = 0u; s < samples; s++) {
            let d = distance_from_depth(textureLoad(depth, px, i32(s)), cam_near, focal_plane);
            tap_near = max(tap_near, saturate((near_edge - d) * near_scale));
            tap_far_min = min(tap_far_min, saturate((d - far_edge) * far_scale));
        }
        return vec2<f32>(tap_near, tap_far_min);
    }
    @if(!DAO_DOF_MSAA) {
        let d = distance_from_depth(textureLoad(depth, px, 0), cam_near, focal_plane);
        let tap_near = saturate((near_edge - d) * near_scale);
        let tap_far_min = saturate((d - far_edge) * far_scale);
        return vec2<f32>(tap_near, tap_far_min);
    }
}

// Full-res far CoC averaged across all MSAA subsamples so silhouette edges transition smoothly instead of popping.
fn compose_far_coc(
    px: vec2<i32>,
    far_edge: f32,
    far_scale: f32,
    cam_near: f32,
    focal_plane: f32,
) -> f32 {
    @if(DAO_DOF_MSAA) {
        let samples = textureNumSamples(depth);
        var sum = 0.0;
        for (var s = 0u; s < samples; s++) {
            let d = distance_from_depth(textureLoad(depth, px, i32(s)), cam_near, focal_plane);
            sum += saturate((d - far_edge) * far_scale);
        }
        return sum / f32(samples);
    }
    @if(!DAO_DOF_MSAA) {
        let d = distance_from_depth(textureLoad(depth, px, 0), cam_near, focal_plane);
        return saturate((d - far_edge) * far_scale);
    }
}

fn dof_depth_scale() -> vec2<f32> {
    let sx = value(20u);
    let sy = value(21u);
    return select(vec2<f32>(1.0), vec2<f32>(sx, sy), sx > 0.0 && sy > 0.0);
}

// CreateDownsampledCoC (fNearFade, fFocusDistance, fFocalRadius, fFocalPlane, CameraNear, fFarFade).
@fragment
fn dof_downsample(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let full_size = vec2<i32>(textureDimensions(depth));
    let src_size = vec2<i32>(textureDimensions(first));
    let depth_scale = dof_depth_scale();
    let depth_limit = max(vec2<i32>(round(vec2<f32>(full_size) * depth_scale)), vec2<i32>(1));
    let center = vec2<i32>(round(in.uv * vec2<f32>(src_size)));
    let near_edge = value(1u) - value(2u);
    let far_edge = value(1u) + value(2u);
    let near_scale = 1.0 / max(value(0u), 0.001);
    let far_scale = 1.0 / max(value(5u), 0.001);
    let focal_plane = value(3u);
    let cam_near = value(4u);

    var unweighted_rgb = vec3<f32>(0.0);
    var near_max = 0.0;
    var near_rgb = vec3<f32>(0.0);
    var near_w = 0.0;
    var far_rgb = vec3<f32>(0.0);
    var far_w = 0.0;
    var far_coc_num = 0.0;
    let offsets = array<vec2<i32>, 4>(vec2<i32>(-1, -1), vec2<i32>(0, -1), vec2<i32>(-1, 0), vec2<i32>(0, 0));
    for (var k = 0; k < 4; k++) {
        let cpx = clamp(center + offsets[k], vec2<i32>(0), src_size - vec2<i32>(1));
        let dpx = clamp(vec2<i32>(floor((vec2<f32>(cpx) + 0.5) * depth_scale)), vec2<i32>(0), depth_limit - vec2<i32>(1));
        let rgb = textureLoad(first, cpx, 0).rgb;
        let coc = downsample_pixel_coc(dpx, near_edge, near_scale, far_edge, far_scale, cam_near, focal_plane);
        unweighted_rgb += rgb;
        near_max = max(near_max, coc.x);
        near_rgb += rgb * coc.x;
        near_w += coc.x;
        far_rgb += rgb * coc.y;
        far_w += coc.y;
        far_coc_num += coc.y * coc.y;
    }
    var out_rgb = unweighted_rgb * 0.25;
    var signed_coc = 0.0;
    if near_max > COC_DEADZONE && near_w > 0.0001 {
        out_rgb = near_rgb / near_w;
        signed_coc = near_max;
    } else if far_w > 0.0001 {
        out_rgb = far_rgb / far_w;
        signed_coc = -(far_coc_num / far_w);
    }
    return vec4<f32>(out_rgb, pack_coc(signed_coc));
}

// Depth-aware separable 7-tap Gaussian blur with CoC-gated sub-texel linear filtering.
fn blur_coc(uv: vec2<f32>, axis: vec2<f32>, orig: vec4<f32>) -> vec4<f32> {
    let dims = vec2<i32>(textureDimensions(first));
    let axis_i = vec2<i32>(i32(axis.x), i32(axis.y));
    let center_pos = uv * vec2<f32>(dims) - vec2<f32>(0.5);
    let step_texels = axis * (value(0u) / max(value(1u), 1.0)) * vec2<f32>(dims);

    let orig_coc = unpack_coc(orig.a);
    let orig_near = near_from_coc(orig_coc);
    let orig_far = far_from_coc(orig_coc);

    var near_coc_blur = 0.0;
    var near_rgb = vec3<f32>(0.0);
    var near_w = 0.0;
    var far_rgb = vec3<f32>(0.0);
    var far_w = 0.0;

    for (var k = 0; k < 7; k++) {
        let g = WEIGHTS[k];
        let pos = center_pos + f32(k - 3) * step_texels;
        let base_f = floor(pos);
        let base = vec2<i32>(base_f);
        let frac = clamp(dot(pos - base_f, axis), 0.0, 1.0);
        let p0 = clamp(base, vec2<i32>(0), dims - vec2<i32>(1));
        let p1 = clamp(base + axis_i, vec2<i32>(0), dims - vec2<i32>(1));

        let s0 = textureLoad(first, p0, 0);
        let w0 = g * (1.0 - frac);
        let c0 = unpack_coc(s0.a);
        let n0 = near_from_coc(c0);
        let f0 = far_from_coc(c0);
        near_coc_blur += n0 * w0;
        near_rgb += s0.rgb * (n0 * w0);
        near_w += n0 * w0;
        let wf0 = min(f0, orig_far) * w0;
        far_rgb += s0.rgb * wf0;
        far_w += wf0;

        let s1 = textureLoad(first, p1, 0);
        let w1 = g * frac;
        let c1 = unpack_coc(s1.a);
        let n1 = near_from_coc(c1);
        let f1 = far_from_coc(c1);
        near_coc_blur += n1 * w1;
        near_rgb += s1.rgb * (n1 * w1);
        near_w += n1 * w1;
        let wf1 = min(f1, orig_far) * w1;
        far_rgb += s1.rgb * wf1;
        far_w += wf1;
    }

    let out_near = saturate(2.0 * max(near_coc_blur, orig_near) - orig_near);
    var far_col = orig.rgb;
    if far_w > 0.0001 {
        far_col = far_rgb / far_w;
    }
    var out_rgb = orig.rgb;
    var out_coc = 0.0;
    if out_near > COC_DEADZONE && near_w > 0.0001 {
        let near_col = near_rgb / near_w;
        if orig_far > COC_DEADZONE && far_w > 0.0001 {
            out_rgb = mix(far_col, near_col, out_near);
        } else {
            out_rgb = near_col;
        }
        out_coc = out_near;
    } else if orig_far > COC_DEADZONE && far_w > 0.0001 {
        out_rgb = far_col;
        out_coc = -orig_far;
    }
    return vec4<f32>(out_rgb, pack_coc(out_coc));
}

// HBlurCoC (fBlurWidth, fWindowWidth).
@fragment
fn dof_hblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(first));
    let px = clamp(vec2<i32>(floor(in.uv * vec2<f32>(dims))), vec2<i32>(0), dims - vec2<i32>(1));
    return blur_coc(in.uv, vec2<f32>(1.0, 0.0), textureLoad(first, px, 0));
}

// VBlurCoC (fBlurWidth, fWindowHeight): original unblurred CoC/colour comes from `second` (DownsampledCoC).
@fragment
fn dof_vblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(second));
    let px = clamp(vec2<i32>(floor(in.uv * vec2<f32>(dims))), vec2<i32>(0), dims - vec2<i32>(1));
    return blur_coc(in.uv, vec2<f32>(0.0, 1.0), textureLoad(second, px, 0));
}

// SmallBlur (fBlurWidth, fWindowWidth, fWindowHeight): CoC-gated 4-corner bilinear smoothing.
@fragment
fn dof_small(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(first));
    let center_pos = in.uv * vec2<f32>(dims) - vec2<f32>(0.5);
    let center_px = clamp(vec2<i32>(floor(in.uv * vec2<f32>(dims))), vec2<i32>(0), dims - vec2<i32>(1));
    let orig = textureLoad(first, center_px, 0);
    let orig_coc = unpack_coc(orig.a);
    let orig_far = far_from_coc(orig_coc);
    let half_step = 0.5 * value(0u) / max(vec2<f32>(value(1u), value(2u)), vec2<f32>(1.0)) * vec2<f32>(dims);

    var near_coc_blur = 0.0;
    var near_rgb = vec3<f32>(0.0);
    var near_w = 0.0;
    var far_rgb = vec3<f32>(0.0);
    var far_w = 0.0;

    for (var k = 0; k < 4; k++) {
        let corner = vec2<f32>(select(-1.0, 1.0, (k & 1) == 1), select(-1.0, 1.0, (k & 2) == 2));
        let pos = center_pos + corner * half_step;
        let base_f = floor(pos);
        let base = vec2<i32>(base_f);
        let f = pos - base_f;
        let wx = vec2<f32>(1.0 - f.x, f.x);
        let wy = vec2<f32>(1.0 - f.y, f.y);
        for (var dy = 0; dy < 2; dy++) {
            for (var dx = 0; dx < 2; dx++) {
                let px = clamp(base + vec2<i32>(dx, dy), vec2<i32>(0), dims - vec2<i32>(1));
                let w = 0.25 * wx[dx] * wy[dy];
                let s = textureLoad(first, px, 0);
                let sc = unpack_coc(s.a);
                let sn = near_from_coc(sc);
                let sf = far_from_coc(sc);
                near_coc_blur += sn * w;
                near_rgb += s.rgb * (sn * w);
                near_w += sn * w;
                let wf = min(sf, orig_far) * w;
                far_rgb += s.rgb * wf;
                far_w += wf;
            }
        }
    }

    var far_col = orig.rgb;
    if far_w > 0.0001 {
        far_col = far_rgb / far_w;
    }
    var out_rgb = orig.rgb;
    var out_coc = 0.0;
    if near_coc_blur > COC_DEADZONE && near_w > 0.0001 {
        let near_col = near_rgb / near_w;
        if orig_far > COC_DEADZONE && far_w > 0.0001 {
            out_rgb = mix(far_col, near_col, near_coc_blur);
        } else {
            out_rgb = near_col;
        }
        out_coc = near_coc_blur;
    } else if orig_far > COC_DEADZONE && far_w > 0.0001 {
        out_rgb = far_col;
        out_coc = -orig_far;
    }
    return vec4<f32>(out_rgb, pack_coc(out_coc));
}

// ComposeOnScreenDoF (fFarFade, fFocusDistance, fFocalRadius, fFocalPlane, fMaxBlur, Debug_RenderBlurRadius,
// CameraNear): MSAA-averaged far CoC + CoC-gated 4-tap bilinear upsample of the blurred buffer.
@fragment
fn dof_compose(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let dsize = vec2<i32>(textureDimensions(depth));
    let depth_scale = dof_depth_scale();
    let depth_limit = max(vec2<i32>(round(vec2<f32>(dsize) * depth_scale)), vec2<i32>(1));
    let dpx = clamp(vec2<i32>(floor(in.uv * vec2<f32>(depth_limit))), vec2<i32>(0), depth_limit - vec2<i32>(1));
    let far_edge = value(1u) + value(2u);
    let far_scale = 1.0 / max(value(0u), 0.001);
    let far = compose_far_coc(dpx, far_edge, far_scale, value(6u), value(3u));

    let bsize = vec2<i32>(textureDimensions(first));
    let pos = in.uv * vec2<f32>(bsize) - vec2<f32>(0.5);
    let base_f = floor(pos);
    let base = vec2<i32>(base_f);
    let f = pos - base_f;
    let wx = vec2<f32>(1.0 - f.x, f.x);
    let wy = vec2<f32>(1.0 - f.y, f.y);

    var near_a = 0.0;
    var near_rgb = vec3<f32>(0.0);
    var near_w = 0.0;
    var far_rgb = vec3<f32>(0.0);
    var far_w = 0.0;
    for (var dy = 0; dy < 2; dy++) {
        for (var dx = 0; dx < 2; dx++) {
            let px = clamp(base + vec2<i32>(dx, dy), vec2<i32>(0), bsize - vec2<i32>(1));
            let bw = wx[dx] * wy[dy];
            let s = textureLoad(first, px, 0);
            let sc = unpack_coc(s.a);
            let sn = near_from_coc(sc);
            let sf = far_from_coc(sc);
            near_a += sn * bw;
            near_rgb += s.rgb * (sn * bw);
            near_w += sn * bw;
            let wf = sf * bw;
            far_rgb += s.rgb * wf;
            far_w += wf;
        }
    }

    let has_near = near_a > COC_DEADZONE && near_w > 0.0001;
    let has_far = far > COC_DEADZONE && far_w > 0.0001;
    let effective_near = select(0.0, near_a, has_near);
    let effective_far = select(0.0, far, has_far);
    let a = saturate(max(effective_near, effective_far) * value(4u));
    if value(5u) == 1.0 {
        return vec4<f32>(a, a, a, 1.0);
    }
    var out_rgb = vec3<f32>(0.0);
    if has_near && has_far {
        let near_col = near_rgb / near_w;
        let far_col = far_rgb / far_w;
        let t = saturate(effective_near / max(max(effective_near, effective_far), 0.0001));
        out_rgb = mix(far_col, near_col, t);
    } else if has_near {
        out_rgb = near_rgb / near_w;
    } else if has_far {
        out_rgb = far_rgb / far_w;
    } else {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return vec4<f32>(out_rgb, a);
}
