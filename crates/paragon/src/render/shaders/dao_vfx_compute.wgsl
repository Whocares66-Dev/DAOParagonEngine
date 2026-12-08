// All host-shareable members occupy 16 bytes; no backend-dependent vec3 strides.
struct Particle {
    position_age: vec4<f32>,
    velocity_lifetime: vec4<f32>,
    acceleration_drag: vec4<f32>,
    // rotation, angular velocity, angular acceleration, gravity multiplier
    angular: vec4<f32>,
    // half width, half height, normalized life, alive (0 or 1)
    size_life: vec4<f32>,
    color: vec4<f32>,
    // atlas origin xy and cell size zw; UVs are already atlas-adjusted
    atlas: vec4<f32>,
    // normalized frame and alternate weight, retained for volume/alternate material variants
    frame_uv: vec4<f32>,
    // quaternion rotating the camera's axes (identity = camera facing)
    orientation: vec4<f32>,
};

struct BillboardVertex {
    position: vec4<f32>,
    normal: vec4<f32>,
    uv: vec4<f32>,
    color: vec4<f32>,
    // normalized frame and alternate weight (UVs above are already atlas-adjusted)
    frame_uv: vec4<f32>,
    binormal: vec4<f32>,
};

struct Frame {
    // dt, particle count, reserved, reserved
    step: vec4<f32>,
    gravity: vec4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> vertices: array<BillboardVertex>;

@compute @workgroup_size(64, 1, 1)
fn vfx_step_particles(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let i = invocation.x;
    if (i >= u32(frame.step.y) || i >= arrayLength(&particles)) { return; }
    var p = particles[i];
    if (p.size_life.w <= 0.0) { return; }
    let dt = max(frame.step.x, 0.0);
    let acceleration = p.acceleration_drag.xyz + frame.gravity.xyz * p.angular.w;
    let velocity = (p.velocity_lifetime.xyz + acceleration * dt)
        * max(1.0 - max(p.acceleration_drag.w, 0.0) * dt, 0.0);
    p.position_age = vec4<f32>(p.position_age.xyz + velocity * dt, p.position_age.w + dt);
    p.velocity_lifetime = vec4<f32>(velocity, p.velocity_lifetime.w);
    p.angular.y += p.angular.z * dt;
    p.angular.x += p.angular.y * dt;
    p.size_life.z = clamp(p.position_age.w / max(p.velocity_lifetime.w, 1e-5), 0.0, 1.0);
    p.size_life.w = select(0.0, 1.0, p.position_age.w < p.velocity_lifetime.w);
    particles[i] = p;
}

fn rotate_axis(q: vec4<f32>, axis: vec3<f32>) -> vec3<f32> {
    return axis + 2.0 * cross(q.xyz, cross(q.xyz, axis) + q.w * axis);
}

@compute @workgroup_size(64, 1, 1)
fn vfx_expand_billboards(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let i = invocation.x;
    if (i >= u32(frame.step.y) || i >= arrayLength(&particles) || i >= arrayLength(&vertices) / 4u) { return; }
    let p = particles[i];
    let q = p.orientation / max(length(p.orientation), 1e-5);
    let right = rotate_axis(q, frame.camera_right.xyz);
    let up = rotate_axis(q, frame.camera_up.xyz);
    let c = cos(p.angular.x);
    let s = sin(p.angular.x);
    let across = c * right + s * up;
    let along = c * up - s * right;
    let normal = normalize(cross(across, along));
    let alive = select(0.0, 1.0, p.size_life.w > 0.0);
    // Same winding as fill.rs: triangles (0,1,2), (0,2,3).
    let corners = array<vec2<f32>, 4>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let uv = corners[corner];
        let offset = (uv * 2.0 - 1.0) * p.size_life.xy * alive;
        var vertex: BillboardVertex;
        vertex.position = vec4<f32>(p.position_age.xyz + across * offset.x + along * offset.y, 1.0);
        vertex.normal = vec4<f32>(normal, 0.0);
        vertex.uv = vec4<f32>(p.atlas.xy + uv * p.atlas.zw, 0.0, 0.0);
        vertex.color = p.color * alive;
        vertex.frame_uv = p.frame_uv;
        vertex.binormal = vec4<f32>(along, 0.0);
        vertices[i * 4u + corner] = vertex;
    }
}
