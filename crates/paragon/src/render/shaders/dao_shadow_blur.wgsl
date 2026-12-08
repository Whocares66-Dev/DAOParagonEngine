// twopassblurshadows.psh (0x00454510 / 0x004518E0), near cover only.
// Bind the selected near cascade as a one-layer D2Array depth view.
@group(0) @binding(0) var depth: texture_depth_2d_array;
@group(0) @binding(1) var horizontal: texture_storage_2d<r32float, write>;
@group(0) @binding(2) var horizontal_input: texture_2d<f32>;
@group(0) @binding(3) var output_cover: texture_storage_2d<r32float, write>;

var<workgroup> tile: array<f32, 68>;

fn blur_once(s: f32) -> f32 {
    return saturate(s * s * 0.142857149);
}

fn filtered(i: u32) -> f32 {
    let s = 1.6 * tile[i + 2u] + 2.25 * (tile[i + 1u] + tile[i + 3u])
        + 0.45 * (tile[i] + tile[i + 4u]);
    return blur_once(s);
}

@compute @workgroup_size(64, 1, 1)
fn shadow_blur_h(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let size = vec2<i32>(textureDimensions(depth));
    let origin = vec2<i32>(i32(group.x) * 64, i32(group.y));
    // All lanes, including the partial last group, load clamped texels and reach the barrier.
    for (var i = lane; i < 68u; i += 64u) {
        let at = clamp(origin + vec2<i32>(i32(i) - 2, 0), vec2<i32>(0), size - 1);
        let stored = 1.0 - textureLoad(depth, at, 0, 0);
        tile[i] = select(0.0, 1.0, stored >= 1.0);
    }
    workgroupBarrier();
    let value = filtered(lane);
    let at = origin + vec2<i32>(i32(lane), 0);
    if (all(at < size)) {
        textureStore(horizontal, at, vec4<f32>(value, 0.0, 0.0, 0.0));
    }
}

@compute @workgroup_size(1, 64, 1)
fn shadow_blur_v(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let size = vec2<i32>(textureDimensions(horizontal_input));
    let origin = vec2<i32>(i32(group.x), i32(group.y) * 64);
    for (var i = lane; i < 68u; i += 64u) {
        let at = clamp(origin + vec2<i32>(0, i32(i) - 2), vec2<i32>(0), size - 1);
        tile[i] = textureLoad(horizontal_input, at, 0).x;
    }
    workgroupBarrier();
    let value = filtered(lane);
    let at = origin + vec2<i32>(0, i32(lane));
    if (all(at < size)) {
        textureStore(output_cover, at, vec4<f32>(value, 0.0, 0.0, 0.0));
    }
}
