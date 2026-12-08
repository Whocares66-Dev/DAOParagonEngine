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

@compute @workgroup_size(64, 1, 1)
fn dof_hblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(1.0, 0.0), 2u);
}

@compute @workgroup_size(1, 64, 1)
fn dof_vblur(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    blur(id.xy, lane, vec2<f32>(0.0, 1.0), 3u);
}
fn depth_pixel(uv: vec2<f32>, size: vec2<u32>) -> vec2<i32> {
    return clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), vec2<i32>(size) - 1);
}

fn distance_from_depth(d: f32, near: f32, focal_plane: f32) -> f32 {
    if d <= 0.0 {
        return focal_plane;
    }
    return min(near / d, focal_plane);
}

fn downsample_uvs(coord: vec2<u32>, size: vec2<u32>) -> array<vec2<f32>, 4> {
    let texel = 1.0 / vec2<f32>(size);
    let taps = array<vec2<f32>, 4>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -0.5), vec2<f32>(1.0, -0.5));
    var uvs: array<vec2<f32>, 4>;
    for (var k = 0; k < 4; k++) {
        uvs[k] = uv_at(coord) + taps[k] * texel;
    }
    return uvs;
}

fn store_downsample(coord: vec2<u32>, uvs: array<vec2<f32>, 4>, depths: vec4<f32>) {
    let near = value(1u) - value(2u);
    let scale = 1.0 / max(value(0u), 0.001);
    var colour = vec3<f32>(0.0);
    var coc = 0.0;
    for (var k = 0; k < 4; k++) {
        colour += textureSampleLevel(source, point_sampler, uvs[k], 0.0).rgb;
        let distance = distance_from_depth(depths[k], value(4u), value(3u));
        coc = max(coc, saturate((near - distance) * scale));
    }
    store(coord, vec4<f32>(colour * 0.25, coc));
}

@compute @workgroup_size(8, 8, 1)
fn dof_downsample(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(depth);
    let uvs = downsample_uvs(id.xy, size);
    var depths = vec4<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        depths[k] = textureLoad(depth, depth_pixel(uvs[k], size), 0);
    }
    store_downsample(id.xy, uvs, depths);
}

@compute @workgroup_size(8, 8, 1)
fn dof_downsample_single(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(depth_single);
    let uvs = downsample_uvs(id.xy, size);
    var depths = vec4<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        depths[k] = textureLoad(depth_single, depth_pixel(uvs[k], size), 0);
    }
    store_downsample(id.xy, uvs, depths);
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
