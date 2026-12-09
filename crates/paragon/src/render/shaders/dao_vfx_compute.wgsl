// Storage inputs use 16-byte fields. Output is Bevy's packed 84-byte mesh layout.
struct Particle {
    position_age: vec4<f32>,
    velocity: vec4<f32>,
    spin_frame: vec4<f32>,
};

struct ParticleInput {
    seed: Particle,
    // x = previous particle slot (or SEED_PARTICLE), y = frame index, z = local particle index.
    source: vec4<u32>,
    across: vec4<f32>,
    along: vec4<f32>,
    normal: vec4<f32>,
    color: vec4<f32>,
};

struct Frame {
    // x = particle count, y = drawn quads, z = mesh quads, w = previous state available.
    counts: vec4<u32>,
    // x = input offset, y = previous particle offset, z = current particle offset, w = vertex quad offset.
    offsets: vec4<u32>,
    motion: vec4<f32>,
    world_frame: vec4<f32>,
    camera_across: vec4<f32>,
    camera_along: vec4<f32>,
    camera_normal: vec4<f32>,
};

struct FrameBatch {
    // x = total step invocations, y = total expand invocations.
    counts: vec4<u32>,
    frames: array<Frame>,
};

@group(0) @binding(0) var<storage, read> batch: FrameBatch;
@group(0) @binding(1) var<storage, read> inputs: array<ParticleInput>;
@group(0) @binding(2) var<storage, read> expand_jobs: array<vec2<u32>>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(4) var<storage, read_write> vertices: array<f32>;

const SEED_PARTICLE: u32 = 0xffffffffu;
const VERTEX_WORDS: u32 = 21u;

@compute @workgroup_size(64, 1, 1)
fn vfx_step_particles(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let g = invocation.x;
    if (g >= batch.counts.x) { return; }
    let input = inputs[g];
    let frame = batch.frames[input.source.y];
    let i = input.source.z;
    let dst = frame.offsets.z + i;
    if (frame.counts.w == 0u || input.source.x == SEED_PARTICLE) {
        particles[dst] = input.seed;
        return;
    }

    // Mirrors Particle::advance and step_spin for the camera-facing, uncarried case.
    var p = particles[frame.offsets.y + input.source.x];
    let dt = frame.motion.x;
    let age = p.position_age.w + dt;
    let v = p.velocity.xyz;
    let along = frame.motion.y * dt;
    let world = frame.world_frame.xyz * dt;
    let velocity = v + v * along + world;
    let half_change = v * (0.5 * along) + world * 0.5;
    var position = p.position_age.xyz + (velocity + half_change * dt) * dt;
    let before = age - dt;
    position.z += (age * age - before * before) * 0.5 * -9.8 * frame.motion.z;
    p.position_age = vec4<f32>(position, age);
    p.velocity = vec4<f32>(velocity, 0.0);
    p.spin_frame.y += frame.motion.w * dt;
    p.spin_frame.x += p.spin_frame.y * dt * 6.283185307179586;
    p.spin_frame.z += frame.world_frame.w;
    particles[dst] = p;
}

fn rotate_axis(axis: vec3<f32>, normal: vec3<f32>, c: f32, s: f32) -> vec3<f32> {
    return axis * c + cross(normal, axis) * s + normal * dot(normal, axis) * (1.0 - c);
}

@compute @workgroup_size(64, 1, 1)
fn vfx_expand_billboards(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let g = invocation.x;
    if (g >= batch.counts.y) { return; }
    let job = expand_jobs[g];
    let frame = batch.frames[job.x];
    let i = job.y;
    let base = (frame.offsets.w + i) * 4u * VERTEX_WORDS;
    if (i >= frame.counts.y) {
        // Clear any previously drawn quads in this allocation.
        for (var word = 0u; word < 4u * VERTEX_WORDS; word += 1u) {
            vertices[base + word] = 0.0;
        }
        return;
    }

    let p = particles[frame.offsets.z + i];
    let input = inputs[frame.offsets.x + i];
    var across = input.across.xyz;
    var along = input.along.xyz;
    var normal = input.normal.xyz;
    if (frame.counts.w != 0u && input.source.x != SEED_PARTICLE) {
        across = frame.camera_across.xyz;
        along = frame.camera_along.xyz;
        if (p.spin_frame.x != 0.0) {
            normal = frame.camera_normal.xyz;
            let c = cos(p.spin_frame.x);
            let s = sin(p.spin_frame.x);
            across = normalize(rotate_axis(across, normal, c, s));
            along = normalize(rotate_axis(along, normal, c, s));
        }
    }

    // Match core's corner order and leave UVs in the material's contact-sheet space.
    let uvs = array<vec2<f32>, 4>(vec2<f32>(0.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0), vec2<f32>(1.0, 0.0));
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let uv = uvs[corner];
        let position = p.position_age.xyz + across * (uv.y * 2.0 - 1.0) * input.across.w
            + along * (uv.x * 2.0 - 1.0) * input.along.w;
        let packed = array<f32, VERTEX_WORDS>(
            position.x, position.y, position.z,
            normal.x, normal.y, normal.z,
            uv.x, uv.y,
            across.x, across.y, across.z, 1.0,
            input.color.x, input.color.y, input.color.z, input.color.w,
            p.spin_frame.z, input.normal.w,
            along.x, along.y, along.z
        );
        for (var word = 0u; word < VERTEX_WORDS; word += 1u) {
            vertices[base + corner * VERTEX_WORDS + word] = packed[word];
        }
    }
}
