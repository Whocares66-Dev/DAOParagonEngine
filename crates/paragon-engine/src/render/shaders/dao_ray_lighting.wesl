import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon_engine::render::shaders::dao_gtao::{
    u, linear_depth_tex, scene_tex, prefiltered_view_point_px, surface_along,
    GTAO_FAR, GTAO_LEAST, CONTACT_VIS_FLOOR, CONTACT_FADE_START, CONTACT_FADE_END,
    BOUNCE_FADE_START, BOUNCE_FADE_END
};

enable wgpu_ray_query;

@group(0) @binding(6) var world: acceleration_structure;

// All BLAS triangles are opaque. One proceed runs traversal to completion.
// Directions and receiver positions use GTAO's positive-forward view coordinates.
fn trace_distance(origin: vec3<f32>, dir: vec3<f32>, limit: f32, flags: u32) -> f32 {
    let direction = normalize((u.world_from_gtao * vec4<f32>(dir, 0.0)).xyz);
    var query: ray_query;
    rayQueryInitialize(&query, world, RayDesc(flags, 0xffu, 0.001, limit, origin, direction));
    rayQueryProceed(&query);
    let hit = rayQueryGetCommittedIntersection(&query);
    if hit.kind == 0u { return limit; }
    return hit.t;
}

// Only borrow color when the actual ray hit agrees with the visible depth.
// Hidden and off-screen surfaces still occlude, but have no radiance estimate.
fn hit_radiance(hit: vec3<f32>) -> vec3<f32> {
    if hit.z <= 0.0 { return vec3<f32>(0.0); }
    let uv = vec2<f32>(0.5) + vec2<f32>(hit.x, -hit.y) / (u.lens_proj.xy * hit.z);
    if any(uv <= vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) { return vec3<f32>(0.0); }
    let px = vec2<i32>((u.viewport.xy + uv * u.viewport.zw) * vec2<f32>(textureDimensions(scene_tex)));
    let delta = abs(textureLoad(linear_depth_tex, px, 0).r - hit.z);
    if delta > 0.025 + hit.z * 0.002 { return vec3<f32>(0.0); }
    return textureLoad(scene_tex, px, 0).rgb;
}

fn light_visibility(origin: vec3<f32>, p: vec3<f32>, n: vec3<f32>) -> f32 {
    var dir = u.sun_view_dir.xyz;
    // Limit added sun shadows to nearby occluders to complement the cascades.
    var reach = 8.0 * u.lighting.y;
    var weight = 1.0;
    if u.sun_view_dir.w == 0.0 {
        let delta = u.point_view_pos.xyz - p;
        let dist = length(delta);
        if dist >= u.point_view_pos.w || dist < 0.04 { return 1.0; }
        dir = delta / dist;
        reach = dist - 0.02;
        weight = 1.0 - smoothstep(0.0, u.point_view_pos.w, dist);
    }
    weight *= smoothstep(0.0, 0.35, dot(n, dir));
    weight *= 1.0 - smoothstep(CONTACT_FADE_START, CONTACT_FADE_END, p.z);
    if weight <= 0.0 { return 1.0; }
    // Terminate on first opaque intersection for binary light visibility.
    let blocked = trace_distance(origin, dir, reach, 4u) < reach;
    return select(1.0, 1.0 - weight * u.lighting.x, blocked);
}

@fragment
fn ray_lighting(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(linear_depth_tex));
    let px = vec2<i32>(in.position.xy);
    let here = prefiltered_view_point_px(px, size);
    let neutral = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if here.z >= GTAO_FAR || here.z <= 0.0 { return neutral; }
    let x = vec2<i32>(1, 0);
    let y = vec2<i32>(0, 1);
    let dx = surface_along(here, prefiltered_view_point_px(px-x, size), prefiltered_view_point_px(px+x, size));
    let dy = surface_along(here, prefiltered_view_point_px(px-y, size), prefiltered_view_point_px(px+y, size));
    let raw = cross(dx, dy);
    if length(raw) < 1e-10 { return neutral; }
    let n = normalize(select(raw, -raw, dot(raw, here) > 0.0));
    let axis = select(vec3<f32>(0., 0., 1.), vec3<f32>(1., 0., 0.), abs(n.z) > 0.95);
    let tangent = normalize(cross(axis, n));
    let bitangent = cross(n, tangent);
    let biased = here + n * (0.006 + 0.0007 * here.z);
    let origin = (u.world_from_gtao * vec4<f32>(biased, 1.0)).xyz;
    let radius = u.params.y;
    let samples = i32(u.lighting.w);
    let spin = fract(52.9829189 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715))));
    var occlusion = 0.0;
    var bounce = vec3<f32>(0.0);
    // Rotated cosine-weighted hemisphere with stratified elevation.
    for (var i = 0; i < samples; i++) {
        let r2 = (f32(i) + 0.5) / f32(samples);
        let phi = 6.28318531 * (spin + 0.61803399 * f32(i));
        let dir = sqrt(r2) * (cos(phi)*tangent + sin(phi)*bitangent) + sqrt(1.0-r2)*n;
        let d = trace_distance(origin, dir, radius, 0u);
        if d < radius {
            let weight = 1.0 - smoothstep(0.0, radius, d);
            occlusion += weight;
            if here.z < BOUNCE_FADE_END {
                bounce += weight * hit_radiance(biased + dir*d);
            }
        }
    }
    let open = max(0.001, 1.0 - occlusion / f32(samples));
    let ao = mix(max(GTAO_LEAST, pow(open, u.params.x)), 1.0, here.z / GTAO_FAR);
    let vis = max(CONTACT_VIS_FLOOR, ao * light_visibility(origin, biased, n));
    let fade = 1.0 - smoothstep(BOUNCE_FADE_START, BOUNCE_FADE_END, here.z);
    return vec4<f32>(bounce * (fade / f32(samples)), vis);
}
