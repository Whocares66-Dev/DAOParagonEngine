// Expand indexed triangles into a world-space BLAS stream. Attribute offsets
// and the interleaved vertex stride are in 32-bit words, not bytes.
struct Draw {
    mesh: vec4<u32>, // base, stride, first index, index count
    output_info: vec4<u32>, // first output, 16 bit indices, MeshTag, atlas
    attr: vec4<u32>, // position, joints/wind, weights/leaf, UV0
    extra: vec4<u32>, // corner, tangent, centre, reserved
    frame: vec4<f32>, // time, camera azimuth, pitch, part
    model: mat4x4<f32>,
    joints: array<mat4x4<f32>>,
}
struct Vertex { position: vec3<f32>, uv: u32, mask: u32, diffuse: u32, }
struct TreeInstance { tint: vec4<f32>, wind: vec4<u32> }
@group(0) @binding(0) var<storage, read> vertices: array<u32>;
@group(0) @binding(1) var<storage, read> indices: array<u32>;
@group(0) @binding(2) var<storage, read> draw: Draw;
@group(0) @binding(3) var<storage, read_write> result: array<Vertex>;
@group(0) @binding(4) var wind_table: texture_2d_array<f32>;
@group(0) @binding(5) var<storage, read> trees: array<TreeInstance>;

// Use a formerly unused word in the 32-byte stream. Interpolate these
// low-frequency reflectance samples at hits on moving triangles.
@group(0) @binding(6) var diffuse_map: texture_2d<f32>;
fn diffuse_at(v:u32)->u32{
    if draw.extra.w==0u {return 0u;}
    let uv=fract(read2(v+draw.attr.w));
    let mip=min(3u,textureNumLevels(diffuse_map)-1u);
    let dim=textureDimensions(diffuse_map,mip);
    let rgb=textureLoad(diffuse_map,vec2<i32>(uv*vec2<f32>(dim)),i32(mip)).rgb;
    return pack4x8unorm(vec4<f32>(rgb,1.));
}

fn source(i: u32) -> u32 {
    let idx = draw.mesh.z + i;
    var v = 0u;
    if draw.output_info.y != 0u {
        v = (indices[idx / 2u] >> ((idx & 1u) * 16u)) & 65535u;
    } else { v = indices[idx]; }
    return draw.mesh.x + v * draw.mesh.y;
}
fn read2(o: u32) -> vec2<f32> {
    return bitcast<vec2<f32>>(vec2<u32>(vertices[o], vertices[o+1u]));
}
fn read3(o: u32) -> vec3<f32> { return vec3<f32>(read2(o), bitcast<f32>(vertices[o+2u])); }
fn read4(o: u32) -> vec4<f32> { return vec4<f32>(read2(o), read2(o+2u)); }

@compute @workgroup_size(64)
fn skin(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= draw.mesh.w { return; }
    let v = source(gid.x);
    let p = vec4<f32>(read3(v + draw.attr.x), 1.0);
    let j = v + draw.attr.y;
    let weights = read4(v + draw.attr.z);
    var world = vec4<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let joint = (vertices[j+i/2u] >> ((i & 1u)*16u)) & 65535u;
        if weights[i] > 0.0 && joint < arrayLength(&draw.joints) {
            world += weights[i] * (draw.joints[joint] * p);
        }
    }
    result[draw.output_info.x + gid.x] = Vertex(world.xyz / max(world.w, 0.00001), 0u, 0u, diffuse_at(v));
}

// Match dao_tree.wesl's two SpeedTree matrix blends and card rotations.
const WIND_RATE = 30.0;
fn game_axes(v: vec3<f32>) -> vec3<f32> { return vec3<f32>(v.x, -v.z, v.y); }
fn from_game(v: vec3<f32>) -> vec3<f32> { return vec3<f32>(v.x, v.z, -v.y); }
struct WindFrame {
    a: i32,
    b: i32,
    t: f32,
};

fn wind_frame_at(time: f32) -> WindFrame {
    let samples = f32(textureDimensions(wind_table).y);
    let s = max(time, 0.0) * WIND_RATE;
    let at = s - floor(s / samples) * samples;
    let a = i32(floor(at));
    return WindFrame(a, (a + 1) % i32(samples), fract(at));
}

fn wind_texel(frame: WindFrame, wind: u32, texel: i32) -> vec4<f32> {
    return mix(
        textureLoad(wind_table, vec2<i32>(texel, frame.a), i32(wind), 0),
        textureLoad(wind_table, vec2<i32>(texel, frame.b), i32(wind), 0),
        frame.t,
    );
}

// p M for the matrix `m` of the wind: the row vector times the rows c(4m) to c(4m + 3).
fn wind_apply(frame: WindFrame, wind: u32, m: u32, p: vec4<f32>) -> vec4<f32> {
    let row = i32(m) * 4;
    return p.x * wind_texel(frame, wind, row) + p.y * wind_texel(frame, wind, row + 1)
        + p.z * wind_texel(frame, wind, row + 2) + p.w * wind_texel(frame, wind, row + 3);
}

// The vertex shaders' two lerps: p toward p M[idx0] by weight0, then that toward its M[idx1] by weight1. The matrix is
// 4 fmod(idx + g_fWindMatrixOffset, 6); `wind_info` carries (wind_layer, wind_offset) from `tree_instances`.
fn wind_move_at(frame: WindFrame, p: vec3<f32>, vertex_wind: vec4<f32>, wind_info: vec2<u32>) -> vec3<f32> {
    if (vertex_wind.y == 0.0 && vertex_wind.w == 0.0) {
        return p;
    }
    let wind = wind_info.x;
    let offset = wind_info.y;
    var p_cur = vec4<f32>(p, 1.0);
    if (vertex_wind.y != 0.0) {
        p_cur = mix(p_cur, wind_apply(frame, wind, (u32(vertex_wind.x) + offset) % 6u, p_cur), vertex_wind.y);
    }
    if (vertex_wind.w != 0.0) {
        p_cur = mix(p_cur, wind_apply(frame, wind, (u32(vertex_wind.z) + offset) % 6u, p_cur), vertex_wind.w);
    }
    return p_cur.xyz;
}

fn leaf_angles_at(frame: WindFrame, wind_layer: u32, index: u32) -> vec2<f32> {
    let texel = wind_texel(frame, wind_layer, 24 + i32(index / 2u));
    return select(texel.xy, texel.zw, (index & 1u) == 1u);
}

fn card_corner_at(frame: WindFrame, corner: vec2<f32>, leaf: vec4<f32>, wind_layer: u32, leaf_scalars: vec2<f32>) -> vec3<f32> {
    let angles = leaf_angles_at(frame, wind_layer, u32(leaf.z));
    let rock = leaf_scalars.x * angles.x;
    let rustle = leaf_scalars.y * angles.y;
    let eye = draw.frame.yz;
    let phi = eye.x + leaf.x + rustle;
    let theta = eye.y + leaf.y;
    let cr = cos(rock); let sr = sin(rock);
    let cp = cos(phi); let sp = sin(phi);
    let ct = cos(theta); let st = sin(theta);
    let ra = vec3<f32>(cp * ct, -sp * cr + cp * st * sr, sp * sr + cp * st * cr);
    let rb = vec3<f32>(sp * ct, cp * cr + sp * st * sr, -cp * sr + sp * st * cr);
    let rc = vec3<f32>(-st, sr * ct, cr * ct);
    let o = vec3<f32>(0.0, corner.x, corner.y);
    return vec3<f32>(dot(ra, o), dot(rb, o), dot(rc, o));
}

@compute @workgroup_size(64)
fn foliage(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= draw.mesh.w { return; }
    let v = source(gid.x);
    let pos = read3(v + draw.attr.x);
    let wind = read4(v + draw.attr.y);
    let leaf = read4(v + draw.attr.z);
    let part = u32(draw.frame.w);
    let corner = read2(v + draw.extra.x);
    let tuft = part < 2u && corner.y > 0.5;
    let row = select(draw.output_info.z >> 16u, u32(corner.x), tuft);
    let info = trees[min(row, arrayLength(&trees)-1u)].wind;
    let angles = bitcast<vec2<f32>>(info.zw);
    let frame = wind_frame_at(draw.frame.x);
    let m = draw.model;
    let scale = max(length(m[0].xyz), 0.00001);
    var p = (m * vec4<f32>(pos,1.0)).xyz;
    let foot = m[3].xyz;
    if part == 2u {
        let centre = pos - corner.x * read3(v+draw.extra.y) - vec3<f32>(0.,0.,corner.y);
        let rel = game_axes((m * vec4<f32>(centre,0.0)).xyz) / scale;
        let moved = wind_move_at(frame, rel, wind, info.xy);
        p = foot + from_game((moved + card_corner_at(frame,corner,leaf,info.x,angles)) * scale);
    } else if part == 4u {
        let centre = read3(v+draw.extra.z);
        let rel = game_axes((m * vec4<f32>(centre,0.0)).xyz) / scale;
        let moved = wind_move_at(frame, rel, wind, info.xy);
        let rock = angles.x * leaf_angles_at(frame, info.x, u32(leaf.z)).x;
        let axis = read3(v+draw.extra.y);
        let d = pos-centre;
        let rotated = d*cos(rock) + cross(axis,d)*sin(rock) + axis*dot(axis,d)*(1.0-cos(rock));
        p = foot + from_game(moved*scale) + (m*vec4<f32>(rotated,0.0)).xyz;
    } else {
        let pivot = select(foot, (m*vec4<f32>(leaf.xyz,1.)).xyz, tuft);
        p = pivot + from_game(wind_move_at(frame,game_axes(p-pivot),wind,info.xy));
    }
    let uv = pack2x16float(read2(v+draw.attr.w));
    let mask = (draw.output_info.w << 16u) | (draw.output_info.z & 65535u);
    result[draw.output_info.x + gid.x] = Vertex(p,uv,mask,diffuse_at(v));
}
