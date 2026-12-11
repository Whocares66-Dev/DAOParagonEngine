// All records have explicit 16-byte lanes. No atomics; a single workgroup steps one cloth sheet
// across all substeps, constraint iterations, color batches, normals, and vertex writes using
// storageBarrier() between dependent phases.
struct ClothUniforms {
    // Particle count, vertex stride, position offset, normal offset (vertex layout in words).
    counts: vec4<u32>,
    acceleration: vec4<f32>,
    // dt, velocity retention, reserved, reserved
    integration: vec4<f32>,
    local_from_game: mat4x4<f32>,
    // steps, iterations, batch_count, reserved
    schedule: vec4<u32>,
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
@group(0) @binding(6) var<storage, read> batches: array<vec4<u32>>;
@group(0) @binding(7) var<storage, read> anchors: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> vertices: array<u32>;

fn write_vec3(offset: u32, value: vec3<f32>) {
    vertices[offset] = bitcast<u32>(value.x);
    vertices[offset + 1u] = bitcast<u32>(value.y);
    vertices[offset + 2u] = bitcast<u32>(value.z);
}

// Each sheet runs in one 64-thread workgroup so all substeps, constraint colors, normals, and
// mesh writes execute in a single dispatch with storageBarrier() between dependent phases.
@compute @workgroup_size(64, 1, 1)
fn cloth_step(@builtin(local_invocation_id) local_id: vec3<u32>) {
    let lid = local_id.x;
    let particle_count = uniforms.counts.x;
    let steps = uniforms.schedule.x;
    let iterations = uniforms.schedule.y;
    let batch_count = uniforms.schedule.z;
    let dt = uniforms.integration.x;
    let retention = uniforms.integration.y;
    let accel = uniforms.acceleration.xyz * (dt * dt);

    for (var step = 0u; step < steps; step += 1u) {
        for (var i = lid; i < particle_count; i += 64u) {
            let p = particles[i];
            if p.held_pos.w > 0.5 {
                let anchor = anchors[u32(p.held_pos.w) - 1u];
                particles[i].pos = anchor;
                particles[i].prev_pos = anchor;
            } else {
                particles[i].pos = vec4<f32>(
                    p.pos.xyz + (p.pos.xyz - p.prev_pos.xyz) * retention + accel,
                    0.0,
                );
                particles[i].prev_pos = p.pos;
            }
        }
        storageBarrier();

        for (var iter = 0u; iter < iterations; iter += 1u) {
            for (var b = 0u; b < batch_count; b += 1u) {
                let range = batches[b];
                let batch_offset = range.x;
                let count = range.y;
                for (var k = lid; k < count; k += 64u) {
                    let c = constraints[batch_offset + k];
                    let a = particles[c.a];
                    let b_part = particles[c.b];
                    let delta = b_part.pos.xyz - a.pos.xyz;
                    let distance = length(delta);
                    if distance >= 0.000001 {
                        let wa = select(1.0, 0.0, a.held_pos.w > 0.5);
                        let wb = select(1.0, 0.0, b_part.pos.w > 0.5);
                        if wa + wb > 0.0 {
                            let correction = delta * ((distance - c.rest_len) / distance * c.stiffness);
                            // Do not even write held vertices, including constraints with two held ends.
                            if wa > 0.0 {
                                particles[c.a].pos = vec4<f32>(a.pos.xyz + correction / (wa + wb), 0.0);
                            }
                            if wb > 0.0 {
                                particles[c.b].pos = vec4<f32>(b_part.pos.xyz - correction / (wa + wb), 0.0);
                            }
                        }
                    }
                }
                storageBarrier();
            }
        }
    }

    let local = uniforms.local_from_game;
    for (var i = lid; i < particle_count; i += 64u) {
        let range = normals[i].adjacency;
        var sum = vec3<f32>(0.0);
        for (var j = 0u; j < range.y; j += 1u) {
            let t = triangles[adjacency[range.x + j].x].vertices;
            let a = particles[t.x].pos.xyz;
            sum += cross(particles[t.y].pos.xyz - a, particles[t.z].pos.xyz - a);
        }
        var n = vec3<f32>(0.0, 0.0, 1.0);
        if dot(sum, sum) > 0.0 { n = normalize(sum); }
        normals[i].normal = vec4<f32>(n, 0.0);

        let start = i * uniforms.counts.y;
        let position = (local * vec4<f32>(particles[i].pos.xyz, 1.0)).xyz;
        let direction = (local * vec4<f32>(n, 0.0)).xyz;
        var out_normal = vec3<f32>(0.0, 1.0, 0.0);
        if dot(direction, direction) > 0.0 { out_normal = normalize(direction); }
        write_vec3(start + uniforms.counts.z, position);
        write_vec3(start + uniforms.counts.w, out_normal);
    }
}
