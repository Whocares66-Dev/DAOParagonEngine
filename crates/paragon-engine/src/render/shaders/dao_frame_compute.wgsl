// Compute equivalents of dao_frame.wesl and dao_dof.wesl. UVs are output pixel centres.
// Keep both storage-format variants in sync.
// All sampling has explicit LOD; all lanes participate in shared-memory loads and barriers.
struct PassValues {
    v: array<vec4<f32>, 6>,
};
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var extra: texture_2d<f32>;
@group(0) @binding(2) var point_sampler: sampler;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var<uniform> values: PassValues;
@group(0) @binding(5) var destination: texture_storage_2d<rgba16float, write>;
// Each downsample entry point uses one of these depth views at binding 6.
@group(0) @binding(6) var depth: texture_depth_multisampled_2d;
@group(0) @binding(6) var depth_single: texture_depth_2d;
const LUMA: vec3<f32> = vec3<f32>(0.2125, 0.7154, 0.0721);
const WEIGHTS: array<f32, 7> = array<f32, 7>(0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05);
const COC_DEADZONE: f32 = 0.005;

fn value(i: u32) -> f32 {
    return values.v[i / 4u][i % 4u];
}
fn uv_at(coord: vec2<u32>) -> vec2<f32> {
    return (vec2<f32>(coord) + 0.5) / vec2<f32>(textureDimensions(destination));
}
fn store(coord: vec2<u32>, colour: vec4<f32>) {
    if all(coord < textureDimensions(destination)) {
        textureStore(destination, vec2<i32>(coord), colour);
    }
}

// Keep in sync with dao_dof.wesl.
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

// A 70-texel tile covers 64 lanes plus the three-texel halo on each side.
// Arbitrary widths and resampling use a per-tap shared cache to retain sampler parity.
var<workgroup> tile: array<vec4<f32>, 70>;
var<workgroup> taps: array<vec4<f32>, 448>;
fn blur(coord: vec2<u32>, lane: u32, axis: vec2<f32>, kind: u32) {
    let uv = uv_at(coord);
    let step = axis * (value(0u) / value(1u));
    let dims = textureDimensions(destination);
    let tiled = all(textureDimensions(source) == dims) &&
        value(0u) / value(1u) == 1.0 / dot(axis, vec2<f32>(dims));
    let origin = uv_at(coord - vec2<u32>(axis) * lane);
    // No barriers inside the branch: all lanes reach the same barrier even on edge groups.
    if tiled {
        for (var i = lane; i < 70u; i += 64u) {
            let at = origin + (f32(i) - 3.0) * axis / vec2<f32>(dims);
            if kind == 1u {
                tile[i] = textureSampleLevel(source, linear_sampler, at, 0.0);
            } else {
                tile[i] = textureSampleLevel(source, point_sampler, at, 0.0);
            }
        }
    } else {
        for (var k = 0u; k < 7u; k++) {
            let at = uv + (f32(k) - 3.0) * step;
            if kind == 1u {
                taps[k * 64u + lane] = textureSampleLevel(source, linear_sampler, at, 0.0);
            } else {
                taps[k * 64u + lane] = textureSampleLevel(source, point_sampler, at, 0.0);
            }
        }
    }
    workgroupBarrier();
    var sum = vec4<f32>(0.0);
    for (var k = 0u; k < 7u; k++) {
        var sample: vec4<f32>;
        if tiled {
            sample = tile[lane + k];
        } else {
            sample = taps[k * 64u + lane];
        }
        if kind == 0u {
            sum += sample;
        } else {
            sum += sample * WEIGHTS[k];
        }
    }
    var colour = sum;
    if kind == 0u {
        let average = sum / 7.0;
        let centre = textureSampleLevel(source, point_sampler, uv, 0.0);
        colour = select(average, centre, centre.a >= average.a);
    } else {
        colour = vec4<f32>(sum.rgb, 1.0);
    }
    store(coord, colour);
}

// Keep in sync with dao_frame.wesl. Bloom compositing is shared through the raster blend pass.
fn hdr_bloom_mask(c: vec4<f32>, brightness: f32, contrast: f32) -> vec4<f32> {
    let rgb = max(c.rgb, vec3<f32>(0.0));
    let energy = max(dot(rgb, LUMA), 0.6 * max(rgb.r, max(rgb.g, rgb.b)));
    let weight = max(energy + brightness, 0.0) * max(1.0 + contrast, 0.0);
    let mask_rgb = rgb * weight;
    return vec4<f32>(mask_rgb / (1.0 + 0.15 * mask_rgb), saturate(c.a * weight));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_mask(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = textureSampleLevel(source, point_sampler, uv_at(id.xy), 0.0);
    store(id.xy, hdr_bloom_mask(c, value(0u), value(1u)));
}

@compute @workgroup_size(64, 1, 1)
fn bloom_hblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(1.0, 0.0), 0u);
}

@compute @workgroup_size(1, 64, 1)
fn bloom_vblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(0.0, 1.0), 0u);
}

@compute @workgroup_size(64, 1, 1)
fn book_hblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(1.0, 0.0), 1u);
}

@compute @workgroup_size(1, 64, 1)
fn book_vblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(0.0, 1.0), 1u);
}

// Depth-aware separable 7-tap Gaussian blur matching dao_dof.wesl::blur_coc.
fn dof_blur(coord: vec2<u32>, axis: vec2<f32>, use_extra_orig: bool) {
    if any(coord >= textureDimensions(destination)) {
        return;
    }
    let uv = uv_at(coord);
    let dims = vec2<i32>(textureDimensions(source));
    let axis_i = vec2<i32>(i32(axis.x), i32(axis.y));
    let center_pos = uv * vec2<f32>(dims) - vec2<f32>(0.5);
    let step_texels = axis * (value(0u) / max(value(1u), 1.0)) * vec2<f32>(dims);

    var orig: vec4<f32>;
    if use_extra_orig {
        let edims = vec2<i32>(textureDimensions(extra));
        let epx = clamp(vec2<i32>(floor(uv * vec2<f32>(edims))), vec2<i32>(0), edims - vec2<i32>(1));
        orig = textureLoad(extra, epx, 0);
    } else {
        let cpx = clamp(vec2<i32>(floor(uv * vec2<f32>(dims))), vec2<i32>(0), dims - vec2<i32>(1));
        orig = textureLoad(source, cpx, 0);
    }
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

        let s0 = textureLoad(source, p0, 0);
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

        let s1 = textureLoad(source, p1, 0);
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
    textureStore(destination, vec2<i32>(coord), vec4<f32>(out_rgb, pack_coc(out_coc)));
}

@compute @workgroup_size(64, 1, 1)
fn dof_hblur(@builtin(global_invocation_id) id: vec3<u32>) {
    dof_blur(id.xy, vec2<f32>(1.0, 0.0), false);
}

@compute @workgroup_size(1, 64, 1)
fn dof_vblur(@builtin(global_invocation_id) id: vec3<u32>) {
    dof_blur(id.xy, vec2<f32>(0.0, 1.0), true);
}

fn finish_downsample(coord: vec2<u32>, dpxs: array<vec2<i32>, 4>, cocs: array<vec2<f32>, 4>) {
    let src_size = vec2<i32>(textureDimensions(source));
    var unweighted_rgb = vec3<f32>(0.0);
    var near_max = 0.0;
    var near_rgb = vec3<f32>(0.0);
    var near_w = 0.0;
    var far_rgb = vec3<f32>(0.0);
    var far_w = 0.0;
    var far_coc_num = 0.0;
    for (var k = 0; k < 4; k++) {
        let cpx = clamp(dpxs[k], vec2<i32>(0), src_size - vec2<i32>(1));
        let rgb = textureLoad(source, cpx, 0).rgb;
        let coc = cocs[k];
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
    textureStore(destination, vec2<i32>(coord), vec4<f32>(out_rgb, pack_coc(signed_coc)));
}

fn dof_depth_scale() -> vec2<f32> {
    let sx = value(20u);
    let sy = value(21u);
    return select(vec2<f32>(1.0), vec2<f32>(sx, sy), sx > 0.0 && sy > 0.0);
}

@compute @workgroup_size(8, 8, 1)
fn dof_downsample(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= textureDimensions(destination)) {
        return;
    }
    let full_size = vec2<i32>(textureDimensions(depth));
    let src_size = vec2<i32>(textureDimensions(source));
    let depth_scale = dof_depth_scale();
    let depth_limit = max(vec2<i32>(round(vec2<f32>(full_size) * depth_scale)), vec2<i32>(1));
    let center = vec2<i32>(round(uv_at(id.xy) * vec2<f32>(src_size)));
    let near_edge = value(1u) - value(2u);
    let far_edge = value(1u) + value(2u);
    let near_scale = 1.0 / max(value(0u), 0.001);
    let far_scale = 1.0 / max(value(5u), 0.001);
    let focal_plane = value(3u);
    let cam_near = value(4u);
    let samples = textureNumSamples(depth);
    let offsets = array<vec2<i32>, 4>(vec2<i32>(-1, -1), vec2<i32>(0, -1), vec2<i32>(-1, 0), vec2<i32>(0, 0));
    var cpxs: array<vec2<i32>, 4>;
    var cocs: array<vec2<f32>, 4>;
    for (var k = 0; k < 4; k++) {
        let cpx = clamp(center + offsets[k], vec2<i32>(0), src_size - vec2<i32>(1));
        let dpx = clamp(vec2<i32>(floor((vec2<f32>(cpx) + 0.5) * depth_scale)), vec2<i32>(0), depth_limit - vec2<i32>(1));
        cpxs[k] = cpx;
        var tap_near = 0.0;
        var tap_far_min = 1.0;
        for (var s = 0u; s < samples; s++) {
            let d = distance_from_depth(textureLoad(depth, dpx, i32(s)), cam_near, focal_plane);
            tap_near = max(tap_near, saturate((near_edge - d) * near_scale));
            tap_far_min = min(tap_far_min, saturate((d - far_edge) * far_scale));
        }
        cocs[k] = vec2<f32>(tap_near, tap_far_min);
    }
    finish_downsample(id.xy, cpxs, cocs);
}

@compute @workgroup_size(8, 8, 1)
fn dof_downsample_single(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= textureDimensions(destination)) {
        return;
    }
    let full_size = vec2<i32>(textureDimensions(depth_single));
    let src_size = vec2<i32>(textureDimensions(source));
    let depth_scale = dof_depth_scale();
    let depth_limit = max(vec2<i32>(round(vec2<f32>(full_size) * depth_scale)), vec2<i32>(1));
    let center = vec2<i32>(round(uv_at(id.xy) * vec2<f32>(src_size)));
    let near_edge = value(1u) - value(2u);
    let far_edge = value(1u) + value(2u);
    let near_scale = 1.0 / max(value(0u), 0.001);
    let far_scale = 1.0 / max(value(5u), 0.001);
    let focal_plane = value(3u);
    let cam_near = value(4u);
    let offsets = array<vec2<i32>, 4>(vec2<i32>(-1, -1), vec2<i32>(0, -1), vec2<i32>(-1, 0), vec2<i32>(0, 0));
    var cpxs: array<vec2<i32>, 4>;
    var cocs: array<vec2<f32>, 4>;
    for (var k = 0; k < 4; k++) {
        let cpx = clamp(center + offsets[k], vec2<i32>(0), src_size - vec2<i32>(1));
        let dpx = clamp(vec2<i32>(floor((vec2<f32>(cpx) + 0.5) * depth_scale)), vec2<i32>(0), depth_limit - vec2<i32>(1));
        cpxs[k] = cpx;
        let d = distance_from_depth(textureLoad(depth_single, dpx, 0), cam_near, focal_plane);
        cocs[k] = vec2<f32>(
            saturate((near_edge - d) * near_scale),
            saturate((d - far_edge) * far_scale),
        );
    }
    finish_downsample(id.xy, cpxs, cocs);
}

@compute @workgroup_size(8, 8, 1)
fn dof_small(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= textureDimensions(destination)) {
        return;
    }
    let uv = uv_at(id.xy);
    let dims = vec2<i32>(textureDimensions(source));
    let center_pos = uv * vec2<f32>(dims) - vec2<f32>(0.5);
    let center_px = clamp(vec2<i32>(floor(uv * vec2<f32>(dims))), vec2<i32>(0), dims - vec2<i32>(1));
    let orig = textureLoad(source, center_px, 0);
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
                let s = textureLoad(source, px, 0);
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
    textureStore(destination, vec2<i32>(id.xy), vec4<f32>(out_rgb, pack_coc(out_coc)));
}
