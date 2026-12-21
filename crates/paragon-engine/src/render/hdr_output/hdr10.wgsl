// The HDR10 swapchain's last pass (hdr10.rs): the finished frame, linear scRGB, to BT.2020 primaries and the
// SMPTE ST 2084 (PQ) curve.

@group(0) @binding(0) var frame: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole target.
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

// BT.709 to BT.2020 primaries, both D65 (ITU-R BT.2087-0, M2).
fn bt2020(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(rgb, vec3<f32>(0.6274, 0.3293, 0.0433)),
        dot(rgb, vec3<f32>(0.0691, 0.9195, 0.0114)),
        dot(rgb, vec3<f32>(0.0164, 0.0880, 0.8956)),
    );
}

// The inverse EOTF of ST 2084: 1.0 is 10,000 nits.
fn pq(luminance: vec3<f32>) -> vec3<f32> {
    let y = pow(luminance, vec3<f32>(2610.0 / 16384.0));
    return pow(
        (3424.0 / 4096.0 + 2413.0 / 128.0 * y) / (1.0 + 2392.0 / 128.0 * y),
        vec3<f32>(2523.0 / 32.0),
    );
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let scrgb = textureLoad(frame, vec2<i32>(position.xy), 0).rgb;
    // scRGB's 1.0 is 80 nits.
    return vec4<f32>(pq(saturate(bt2020(scrgb) * (80.0 / 10000.0))), 1.0);
}
