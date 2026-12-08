// All records have explicit 16-byte lanes. No atomics or workgroup barriers.
struct ClothUniforms {
    // particle count, batch offset, batch count, reserved
    counts: vec4<u32>,
    acceleration: vec4<f32>,
    // dt, velocity retention, reserved, reserved
    integration: vec4<f32>,
}
struct ClothParticle {
    pos: vec4<f32>,
    prev_pos: vec4<f32>,
    held_pos: vec4<f32>,
}
struct ClothConstraint {
    a: u32,
    b: u32,
    rest_len: f32,
    stiffness: f32,
}
struct ClothTriangle { vertices: vec4<u32> }
struct ClothNormalAccum {
    normal: vec4<f32>,
    // offset and count in the triangle adjacency buffer
    adjacency: vec4<u32>,
}
@group(0) @binding(0) var<uniform> uniforms: ClothUniforms;
@group(0) @binding(1) var<storage, read_write> particles: array<ClothParticle>;
@group(0) @binding(2) var<storage, read> constraints: array<ClothConstraint>;
@group(0) @binding(3) var<storage, read> triangles: array<ClothTriangle>;
@group(0) @binding(4) var<storage, read_write> normals: array<ClothNormalAccum>;
@group(0) @binding(5) var<storage, read> adjacency: array<vec4<u32>>;

@compute @workgroup_size(64, 1, 1)
fn cloth_verlet(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= uniforms.counts.x { return; }
    let p = particles[i];
    if p.held_pos.w > 0.5 {
        particles[i].pos = vec4<f32>(p.held_pos.xyz, 0.0);
        particles[i].prev_pos = vec4<f32>(p.held_pos.xyz, 0.0);
        return;
    }
    let dt = uniforms.integration.x;
    particles[i].pos = vec4<f32>(p.pos.xyz + (p.pos.xyz - p.prev_pos.xyz) * uniforms.integration.y
        + uniforms.acceleration.xyz * dt * dt, 0.0);
    particles[i].prev_pos = p.pos;
}

// The host dispatches each color separately; colors never overlap in flight.
@compute @workgroup_size(64, 1, 1)
fn cloth_solve_batch(@builtin(global_invocation_id) id: vec3<u32>) {
    let batch_offset = uniforms.counts.y;
    let batch_count = uniforms.counts.z;
    if id.x >= batch_count { return; }
    let c = constraints[batch_offset + id.x];
    let a = particles[c.a];
    let b = particles[c.b];
    let delta = b.pos.xyz - a.pos.xyz;
    let distance = length(delta);
    if distance < 0.000001 { return; }
    let wa = select(1.0, 0.0, a.held_pos.w > 0.5);
    let wb = select(1.0, 0.0, b.held_pos.w > 0.5);
    if wa + wb == 0.0 { return; }
    let correction = delta * ((distance - c.rest_len) / distance * c.stiffness);
    // Do not even write held vertices, including constraints with two held ends.
    if wa > 0.0 { particles[c.a].pos = vec4<f32>(a.pos.xyz + correction / (wa + wb), 0.0); }
    if wb > 0.0 { particles[c.b].pos = vec4<f32>(b.pos.xyz - correction / (wa + wb), 0.0); }
}

@compute @workgroup_size(64, 1, 1)
fn cloth_normals(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= uniforms.counts.x { return; }
    let range = normals[i].adjacency;
    var sum = vec3<f32>(0.0);
    for (var j = 0u; j < range.y; j += 1u) {
        let t = triangles[adjacency[range.x + j].x].vertices;
        let a = particles[t.x].pos.xyz;
        sum += cross(particles[t.y].pos.xyz - a, particles[t.z].pos.xyz - a);
    }
    var normal = vec3<f32>(0.0, 0.0, 1.0);
    if dot(sum, sum) > 0.0 { normal = normalize(sum); }
    normals[i].normal = vec4<f32>(normal, 0.0);
}
