// Compute equivalents of dao_frame.wesl and dao_dof.wesl. UVs are output pixel centres.
// All sampling has explicit LOD; all lanes participate in shared-memory loads and barriers.
struct PassValues {
    v: array<vec4<f32>, 6>,
};
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var extra: texture_2d<f32>;
@group(0) @binding(2) var point_sampler: sampler;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var<uniform> values: PassValues;
@group(0) @binding(5) var destination: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var depth: texture_depth_multisampled_2d;
const LUMA: vec3<f32> = vec3<f32>(0.2125, 0.7154, 0.0721);
const WEIGHTS: array<f32, 7> = array<f32, 7>(0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05);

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
fn near_coc(blurred: vec4<f32>, original: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(blurred.rgb, 2.0 * max(blurred.a, original.a) - original.a);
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
    } else if kind == 1u {
        colour = vec4<f32>(sum.rgb, 1.0);
    } else if kind == 2u {
        colour = near_coc(sum, textureSampleLevel(source, point_sampler, uv, 0.0));
    } else {
        colour = near_coc(sum, textureSampleLevel(extra, point_sampler, uv, 0.0));
    }
    store(coord, colour);
}

@compute @workgroup_size(8, 8, 1)
fn bloom_mask(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = textureSampleLevel(source, point_sampler, uv_at(id.xy), 0.0);
    store(id.xy, saturate(c * (dot(c.rgb, LUMA) + value(0u)) * (1.0 + value(1u))));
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

@compute @workgroup_size(64, 1, 1)
fn dof_hblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(1.0, 0.0), 2u);
}

@compute @workgroup_size(1, 64, 1)
fn dof_vblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(0.0, 1.0), 3u);
}
fn distance_at(uv: vec2<f32>, near: f32, focal_plane: f32) -> f32 {
    let size = vec2<i32>(textureDimensions(depth));
    let at = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
    let d = textureLoad(depth, at, 0);
    if d <= 0.0 {
        return focal_plane;
    }
    return min(near / d, focal_plane);
}


@compute @workgroup_size(8, 8, 1)
fn dof_downsample(@builtin(global_invocation_id) id: vec3<u32>) {
    let texel = 1.0 / vec2<f32>(textureDimensions(depth));
    let taps = array<vec2<f32>, 4>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -0.5), vec2<f32>(1.0, -0.5));
    let near = value(1u) - value(2u);
    let scale = 1.0 / max(value(0u), 0.001);
    var colour = vec3<f32>(0.0);
    var coc = 0.0;
    for (var k = 0; k < 4; k++) {
        let at = uv_at(id.xy) + taps[k] * texel;
        colour += textureSampleLevel(source, point_sampler, at, 0.0).rgb;
        coc = max(coc, saturate((near - distance_at(at, value(4u), value(3u))) * scale));
    }
    store(id.xy, vec4<f32>(colour * 0.25, coc));
}

@compute @workgroup_size(8, 8, 1)
fn dof_small(@builtin(global_invocation_id) id: vec3<u32>) {
    let half_step = 0.5 * value(0u) / vec2<f32>(value(1u), value(2u));
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let corner = vec2<f32>(select(-1.0, 1.0, (k & 1) == 1), select(-1.0, 1.0, (k & 2) == 2));
        sum += textureSampleLevel(source, point_sampler, uv_at(id.xy) + corner * half_step, 0.0);
    }
    store(id.xy, sum * 0.25);
}
