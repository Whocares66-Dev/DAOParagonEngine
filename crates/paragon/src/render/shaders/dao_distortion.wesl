// The game's distortion for effects, its two passes in one: DADistortionMask.mat's Particle and
// Particle_CS semantics (DistortionVFX.vsh, DistortionVFX_CS.vsh with DistortionGeom.psh), which
// draw each particle's screen offset into the distortion mask, and DADistortion.mat's
// ApplyDistortion (PassThrough.vsh with Distortion.psh, PPQuadNoBlendMirror.sta), which redraws
// the frame from itself at each pixel's offset; ported from the listings elgara-agent's
// tools/shader_hlsl.py made of the game's own (DAOElgaraShaders, build/scratch/materials/listings/
// distortion*.asm and mat/dadistortion*.mat.xml, read 2026-10-18).
//
// Here the particle itself draws the frame from Bevy's copy of it taken after the opaque pass
// (the view transmission texture: this material is drawn in the transmissive phase, before the
// transparent geometry, as the game's distortion pass comes before its TransparentGeometry), at
// the offset its mask would have held. Its depth test stands for the mask's texkill against the
// scene's depth. Departures: the offset isn't quantised to the mask's eight bits; the composite's
// test that the pixel sampled is itself distorted (so a nearer object isn't pulled in) can't be
// made without the mask and is left out; the frame is sampled clamped, not mirrored.
//
// The particle's normal, tangent and binormal are the 68-byte vertex's (0x005506B0): its facing (+0x60), axis A
// (+0x40) and axis B (+0x50), the binormal made here from the first two and the tangent's w (vfx.rs).

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
@if(VIEW_TRANSMISSION_TEXTURE)
import bevy_pbr::render::mesh_view_bindings::{view_transmission_texture, view_transmission_sampler};

struct DaoDistortion {
    // mml_fdistortion_magnitude, mml_fdistortion_invert, mml_fdistortion_fade_distance,
    // mml_fdistortion_fade_multiplier
    params: vec4<f32>,
    // mml_vContactSheetParams (columns, rows, frames), w 1 for DistortionVFX_CS.vsh
    contact_sheet: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoDistortion;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var distortion_texture: texture_2d<f32>;  // smpDistortion
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var distortion_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var modifier_texture: texture_2d<f32>;    // smpDistortionModifiers
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var modifier_sampler: sampler;

// DistortionGeom.vsh (DADistortionMask.mat's Default semantic, a level's surface; DAOElgaraShaders out-asm
// distortiongeom.vsh.fxo and distortiongeom.psh.fxo, fxc /dumpbin, read 2026-10-24): the mesh's position, uv, normal
// and tangent; the colour is 1 (`mov o1, c10.x`), the uv passes unchanged, the fade and the axes are DistortionVFX.vsh's.
// The binormal is the mesh's own (the tangent's w gives it from the normal and tangent, as the model's loader made it).
@if(DISTORTION_GEOM)
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(4) normal: vec3<f32>,
    @location(5) tangent: vec4<f32>,
};

@if(!DISTORTION_GEOM)
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) frame: vec2<f32>,
    @location(3) colour: vec4<f32>,
    @location(4) normal: vec3<f32>,
    @location(5) tangent: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) colour: vec4<f32>,      // o1
    @location(1) uv: vec2<f32>,          // o2
    @location(2) normal: vec4<f32>,      // o3: the normal through the world-view-projection; w the fade
    @location(3) tangent: vec3<f32>,     // o4
    @location(4) binormal: vec3<f32>,    // o5
};

@if(DISTORTION_GEOM)
fn vertex_uv(vertex: Vertex) -> vec2<f32> {
    return vertex.uv;
}

@if(DISTORTION_GEOM)
fn vertex_colour(vertex: Vertex) -> vec4<f32> {
    return vec4<f32>(1.0);
}

@if(DISTORTION_GEOM)
fn vertex_binormal(vertex: Vertex) -> vec3<f32> {
    return cross(vertex.normal, vertex.tangent.xyz) * vertex.tangent.w;
}

@if(!DISTORTION_GEOM)
fn vertex_uv(vertex: Vertex) -> vec2<f32> {
    var uv = vertex.uv;
    if (material.contact_sheet.w > 0.0) {
        // DistortionVFX_CS.vsh: the contact sheet's frame, as vfx0_contactsheet.vsh picks it.
        let columns = material.contact_sheet.x;
        let rows = material.contact_sheet.y;
        let f = material.contact_sheet.z * vertex.frame.x / columns;
        uv = vertex.uv * vec2<f32>(1.0 / columns, 1.0 / rows) + vec2<f32>(floor(fract(f) * columns) / columns, floor(f) / rows);
    }
    return uv;
}

@if(!DISTORTION_GEOM)
fn vertex_colour(vertex: Vertex) -> vec4<f32> {
    return vertex.colour;
}

@if(!DISTORTION_GEOM)
fn vertex_binormal(vertex: Vertex) -> vec3<f32> {
    return cross(vertex.tangent.xyz, vertex.normal) * vertex.tangent.w;
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(vertex.instance_index);
    let world = world_from_local * vec4<f32>(vertex.position, 1.0);
    out.clip_position = view.clip_from_world * world;
    out.uv = vertex_uv(vertex);
    out.colour = vertex_colour(vertex);
    // The axes through the world-view-projection's first three rows (c8 to c10): directions in
    // clip space, unprojected.
    let clip_from_local = view.clip_from_world * world_from_local;
    let binormal = vertex_binormal(vertex);
    out.normal = vec4<f32>((clip_from_local * vec4<f32>(vertex.normal, 0.0)).xyz, 0.0);
    out.tangent = (clip_from_local * vec4<f32>(vertex.tangent.xyz, 0.0)).xyz;
    out.binormal = (clip_from_local * vec4<f32>(binormal, 0.0)).xyz;
    // The fade by the view's depth: max((distance - |z|) / distance, multiplier) (o3.w).
    let z = (view.view_from_world * world).z;
    out.normal.w = max((material.params.z - abs(z)) / material.params.z, material.params.w);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // DistortionGeom.psh: the normal map (x in alpha, y in green, z made up to length 1), turned
    // over by the invert, times the modifier's alpha, the vertex's alpha, the fade, the magnitude
    // and 0.1; the offset its components along the tangent, binormal and normal.
    let nm = textureSample(distortion_texture, distortion_sampler, in.uv);
    let x = nm.a * 2.0 - 1.0;
    let y = nm.g * 2.0 - 1.0;
    // (the z by rsq, which takes the absolute value)
    var n = vec3<f32>(x, y, sqrt(abs(1.0 - x * x - y * y)));
    let modifier = textureSample(modifier_texture, modifier_sampler, in.uv).a;
    // The alpha test: the pixel is written only where modifier * colour alpha * fade - 0.0001 >= 0
    // (the state's ALPHATEST > 0 drops the rest); the quad's corners write nothing. The listing (distortiongeom.psh,
    // fxc /dumpbin of shaders.erf's, DAOElgaraShaders tools/shader_hlsl.py's input, read 2026-11-05):
    // `mad r0.w, r0.w, v2.w, c5.y` is modifier * colour alpha * fade - 1e-4 and `cmp oC0.w, r0.w, 0.707107, 0` the
    // mask's alpha, 0 below the test. The xy are written as offset * 0.5 + 0.5 in 8 bits, so the offset is held to +-1.
    if (modifier * in.colour.a * in.normal.w - 0.0001 < 0.0) {
        discard;
    }
    n = n * (1.0 - 2.0 * material.params.y) * modifier * in.colour.a * in.normal.w * material.params.x * 0.1;
    // The mask saturates: the offset is held to +-1.
    let offset = clamp(n.y * in.tangent + n.x * in.binormal + n.z * in.normal.xyz, vec3<f32>(-1.0), vec3<f32>(1.0));
    // Distortion.psh: the frame at the pixel moved by the mask's (offset) * 0.1, its x by the
    // window's height over its width.
    let size = view.viewport.zw;
    let uv = in.clip_position.xy / size;
    let moved = uv + vec2<f32>(offset.x * 0.1 * size.y / size.x, offset.y * 0.1);
@if(VIEW_TRANSMISSION_TEXTURE)
    return textureSampleLevel(view_transmission_texture, view_transmission_sampler, moved, 0.0);
@if(!VIEW_TRANSMISSION_TEXTURE)
    discard;
}
