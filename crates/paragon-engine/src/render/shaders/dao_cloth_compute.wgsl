// All records have explicit 16-byte lanes. No atomics or workgroup barriers.
struct ClothUniforms {
    // Particle count, vertex stride, position offset, normal offset (vertex layout in words).
    counts: vec4<u32>,
    acceleration: vec4<f32>,
    // dt, velocity retention, reserved, reserved
    integration: vec4<f32>,
    local_from_game: mat4x4<f32>,
}
struct ClothParticle {
    pos: vec4<f32>,
    prev_pos: vec4<f32>,
    // w is zero for a free particle or the one-based index into anchors.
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
@group(0) @binding(6) var<uniform> batch: vec4<u32>;
@group(0) @binding(7) var<storage, read> anchors: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> vertices: array<u32>;

@compute @workgroup_size(64, 1, 1)
fn cloth_verlet(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= uniforms.counts.x { return; }
    let p = particles[i];
    if p.held_pos.w > 0.5 {
        let anchor = anchors[u32(p.held_pos.w) - 1u];
        particles[i].pos = anchor;
        particles[i].prev_pos = anchor;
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
    let batch_offset = batch.x;
    let batch_count = batch.y;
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


fn write_vec3(offset: u32, value: vec3<f32>) {
    vertices[offset] = bitcast<u32>(value.x);
    vertices[offset + 1u] = bitcast<u32>(value.y);
    vertices[offset + 2u] = bitcast<u32>(value.z);
}

@compute @workgroup_size(64, 1, 1)
fn cloth_write_mesh(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= uniforms.counts.x { return; }
    let start = i * uniforms.counts.y;
    let local = uniforms.local_from_game;
    let position = (local * vec4<f32>(particles[i].pos.xyz, 1.0)).xyz;
    let direction = (local * normals[i].normal).xyz;
    var normal = vec3<f32>(0.0, 1.0, 0.0);
    if dot(direction, direction) > 0.0 { normal = normalize(direction); }
    write_vec3(start + uniforms.counts.z, position);
    write_vec3(start + uniforms.counts.w, normal);
}
