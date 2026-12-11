// Storage inputs use 16-byte fields. Output is Bevy's packed 84-byte mesh layout.
struct ParticleInput {
    // xyz = position, w = flipbook frame.
    position_frame: vec4<f32>,
    // xyz = axis across, w = half width.
    across: vec4<f32>,
    // xyz = axis along, w = half height.
    along: vec4<f32>,
    // xyz = normal, w = alternate weight.
    normal: vec4<f32>,
    color: vec4<f32>,
};

struct Frame {
    // x = drawn quads, y = mesh quads, z = input offset, w = vertex quad offset.
    counts: vec4<u32>,
};

struct FrameBatch {
    // x = total expand invocations.
    counts: vec4<u32>,
    frames: array<Frame>,
};

@group(0) @binding(0) var<storage, read> batch: FrameBatch;
@group(0) @binding(1) var<storage, read> inputs: array<ParticleInput>;
@group(0) @binding(2) var<storage, read> expand_jobs: array<vec2<u32>>;
@group(0) @binding(3) var<storage, read_write> vertices: array<f32>;

const VERTEX_WORDS: u32 = 21u;

@compute @workgroup_size(64, 1, 1)
fn vfx_expand_billboards(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let g = invocation.x;
    if (g >= batch.counts.x) { return; }
    let job = expand_jobs[g];
    let frame = batch.frames[job.x];
    let i = job.y;
    let base = (frame.counts.w + i) * 4u * VERTEX_WORDS;
    if (i >= frame.counts.x) {
        // Clear any previously drawn quads in this allocation.
        for (var word = 0u; word < 4u * VERTEX_WORDS; word += 1u) {
            vertices[base + word] = 0.0;
        }
        return;
    }

    let input = inputs[frame.counts.z + i];
    let across = input.across.xyz;
    let along = input.along.xyz;
    let normal = input.normal.xyz;

    // Match core's corner order and leave UVs in the material's contact-sheet space.
    let uvs = array<vec2<f32>, 4>(vec2<f32>(0.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0), vec2<f32>(1.0, 0.0));
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let uv = uvs[corner];
        let position = input.position_frame.xyz + across * (uv.y * 2.0 - 1.0) * input.across.w
            + along * (uv.x * 2.0 - 1.0) * input.along.w;
        let packed = array<f32, VERTEX_WORDS>(
            position.x, position.y, position.z,
            normal.x, normal.y, normal.z,
            uv.x, uv.y,
            across.x, across.y, across.z, 1.0,
            input.color.x, input.color.y, input.color.z, input.color.w,
            input.position_frame.w, input.normal.w,
            along.x, along.y, along.z
        );
        for (var word = 0u; word < VERTEX_WORDS; word += 1u) {
            vertices[base + corner * VERTEX_WORDS + word] = packed[word];
        }
    }
}
