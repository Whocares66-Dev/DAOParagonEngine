// The game's SpeedTree shaders (SPT_Branch.mat, SPT_Fronds.mat, SPT_LeafCards.mat and the
// billboards'): spt_branch.vsh and .psh, spt_fronds.vsh and .psh, spt_leafcards.vsh and .psh,
// spt_billboards0.vsh and .psh, ported from the listings
// elgara-agent's tools/shader_hlsl.py work from (`fxc /dumpbin` of the game's own; DAOElgaraShaders,
// build/scratch/materials/listings/spt_*.asm, read 2026-10-18). Their registers are named beside
// the lines that read them.
//
// A tree's mesh is in its own space (Z up, the .spt's units), generated in memory from the .spt
// parameters (`paragon_formats::speedtree`); the instance's transform places, turns about Z and scales it
// (g_vTreePos, g_vRotationTrigValues, g_fTreeScale), here Bevy's mesh transform.
//
// Lighting is the game's, in its gamma space (textures sampled as stored, the colour written as it
// is, frame_space.rs): the sun by N.L over g_vColorMultiplier's colour, times a darkening toward the
// ground by height that g_vColorMultiplier's w scales, times the texture; then the fog.
//
// The level of detail is the engine's, kept per instance by trees.rs's tree_levels: the mesh of the
// part's level, and in the instance's MeshTag (a float's bits) the fronds' and leaves' alpha
// reference (the renderer's state 9, set per draw by 0x00530C20 and 0x0052DE10) or the billboard's
// fade (its vertex's v1.w, 0x0052CE50). The alpha tests pass where the alpha, as a byte, is above
// the reference (SPT_Billboards.sta's CMP_GREATER; the fronds' and leaves' states name no function,
// so theirs is inferred the same).
//
// The wind (issue #382) is SpeedTree's CSpeedWind simulated in memory into a table (trees.rs's wind_table):
// the matrix rows and leaf angles of g_amWindMatrices and g_vLeafAngles, read here by time. The vertex's two
// matrices and weights move a branch or frond point as the vsh does (lrp of p and p M by the weight, twice), in the
// game's axes (Z up) about the tree's foot; a leaf card's centre the same, and its corner is turned by the eye's
// azimuth and pitch plus the card's offsets and the leaf's rustle, with the rock about the card's axis
// (spt_leafcards.vsh).
//
// No light probe: each tree model is given the room probe's irradiance (g_mIrradianceParams, chosen per forest by the
// light manager), but none of the spt_* vertex or pixel shaders reads it (their constant tables, SM2 and SM3, hold no such
// register), so trees take the sun and the level tint alone, as here.
//
// The hardware depth buffer supplies cutscene DoF depth instead of vanilla's oC1; `speedtreert.dll`
// populates g_amBBNormals/Tangents/Binormals with the same flat camera-facing basis built here per quad.

import paragon_engine::render::shaders::dao_common::{game_axes, fog_authored, SceneFog, alpha_test_discard, frame_colour, srgb_to_linear_extended, lamp_falloff, dao_foliage_translucency, sharpen_cutout_alpha};
import bevy_pbr::render::mesh_functions::{get_world_from_local, get_previous_world_from_local, get_tag, mesh_normal_local_to_world, mesh_tangent_local_to_world};
@if(PREPASS_PIPELINE)
import bevy_render::{view::View, globals::Globals};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::prepass::bindings as prepass_bindings;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::{view, globals};
@if(!PREPASS_PIPELINE)
import paragon_engine::render::shaders::dao_shadow::{sun_shadow_biased, sun_shadow_foliage, sun_shadow_replaces_baked, point_light_shadow};

@if(PREPASS_PIPELINE)
@group(0) @binding(0) var<uniform> view: View;
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

struct SceneLight {
    pos_reach: vec4<f32>,
    color: vec4<f32>,
};

struct DynamicLights {
    count: vec4<u32>,
    lights: array<SceneLight>,
};

struct DaoTree {
    color_multiplier: vec4<f32>, // g_vColorMultiplier
    sun_direction: vec4<f32>,    // g_vLightDir, as the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,        // g_vLightDiffuse
    fog_scene: vec4<u32>, // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    variant: vec4<f32>,          // x 0 branch, 1 frond, 2 leaf card, 3 billboard; y > 0 alpha tested; z the billboards' alpha reference (trees.rs's OPAQUE_ALPHA, SPT_Billboards.sta)
    receives_sun_shadow: u32,
    billboard_size: vec4<f32>,   // the billboard's width, height, number of images and their cross-fade
    billboard_light: vec4<f32>,  // the billboards' lighting scalars, v6.x and v6.y of spt_billboards0.psh
    billboard: array<vec4<f32>, 32>, // g_v360TexCoords: per image right top, left top; left bottom, right bottom
};

struct TreeInstance {
    color_multiplier: vec4<f32>, // decoded g_vColorMultiplier: linear RGB + shadow weight w
    wind: vec4<u32>,             // x: wind layer (0..5), y: wind offset (0..6), z/w: leaf_scalars (rock, rustle) bits
};

const TAU: f32 = 6.28318548;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoTree;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var diffuse_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var diffuse_sampler: sampler;
// The wind table: layer = which of the five winds, x = texel (24 matrix rows, 4 of leaf angles), y = sample at 30 Hz.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var wind_table: texture_2d_array<f32>;
// Per-instance tint and wind parameters, indexed by `get_tag(instance_index) >> 16` (row 0 = sentinel fallback).
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<storage, read> tree_instances: array<TreeInstance>;
@if(!PREPASS_PIPELINE)
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var normal_texture: texture_2d<f32>;
@if(!PREPASS_PIPELINE)
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var normal_sampler: sampler;
@if(!PREPASS_PIPELINE)
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var<storage, read> dynamic_lights: DynamicLights;
@if(!PREPASS_PIPELINE)
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;

const WIND_RATE: f32 = 30.0;

@if(LEAF_MESH)
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) wind: vec4<f32>,
    @location(6) leaf: vec4<f32>,
    // spt_leafmeshes.vsh: the leaf's frame (tangent above, binormal, normal) and its centre.
    @location(7) frame_b: vec3<f32>,
    @location(8) frame_n: vec3<f32>,
    @location(9) centre: vec3<f32>,
};

@if(!LEAF_MESH)
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // A leaf card's planar corner offset `(right, up)` about its centre from `(width, height, pivot)`,
    // matching spt_leafcards.vsh's v3 by its corner table c60..c63.
    // A billboard's corner about the tree's foot: right of the eye and up.
    @location(3) corner: vec2<f32>,
    @location(4) tangent: vec4<f32>,
    // The vertex's wind: the two matrices' indices and weights (spt_branch.vsh v3, spt_leafcards.vsh v5).
    @location(5) wind: vec4<f32>,
    // A leaf card's angle offsets (radians), leaf angle index and dimming (spt_leafcards.vsh v4).
    @location(6) leaf: vec4<f32>,
};

struct VertexOutput {
    @invariant @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    // The height above the tree's foot, in metres: the vsh's z after g_fTreeScale (spt_branch's
    // o1.w, spt_fronds' o1.z, spt_leafcards' o1.z), which the darkening goes by.
    @location(4) height: f32,
    // A billboard's two images: spt_billboards0.vsh's (x) and spt_billboards1.vsh's (y) a0.x.
    @location(5) @interpolate(flat) images: vec2<u32>,
    // The fronds' and leaves' alpha reference, 0 to 1; a billboard's two images' fade terms (o1.z of
    // each vsh).
    @location(6) @interpolate(flat) alpha: vec2<f32>,
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    @location(7) unclipped_depth: f32,
    @if(!PREPASS_PIPELINE)
    @location(8) @interpolate(flat) color_multiplier: vec4<f32>,
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    @location(9) previous_world_position: vec3<f32>,
};

// The alpha test of the SpeedTree states: the alpha written, as a byte, above the reference.
fn alpha_passes(alpha: f32, reference: f32) -> bool {
    return !alpha_test_discard(alpha, vec4<f32>(30.0, reference, 1.0, 0.0));
}

// A billboard's image's fade term (spt_billboards0.vsh and 1, o1.z): whole while the eye's angle is
// within the cross-fade t of the image's own (w is the distance in images), then gone by
// ((w - t)/(1 - t))^1.7, all scaled by the instance's fade.
fn billboard_fade(w: f32, t: f32, fade: f32) -> f32 {
    let p = pow((max(w, t) - t) / (1.0 - t), 1.7);
    return fade * (1.0 - p);
}

// A point of a billboard's quad (u left to right, v bottom to top) in an image's atlas rectangle.
fn billboard_uv(image: u32, uv: vec2<f32>) -> vec2<f32> {
    let top = mix(material.billboard[image * 2u].zw, material.billboard[image * 2u].xy, uv.x);
    let bottom = mix(material.billboard[image * 2u + 1u].xy, material.billboard[image * 2u + 1u].zw, uv.x);
    return mix(bottom, top, uv.y);
}

// The wind table's sample for now: its two rows and the blend between them.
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

fn wind_frame() -> WindFrame {
    return wind_frame_at(globals.time);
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

fn wind_move(p: vec3<f32>, vertex_wind: vec4<f32>, wind_info: vec2<u32>) -> vec3<f32> {
    return wind_move_at(wind_frame(), p, vertex_wind, wind_info);
}

// Bevy's axes (Y up) in the game's (Z up) and back, for the wind matrices are the game's.
fn from_game(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(v.x, v.z, -v.y);
}

// A leaf angle (rock, rustle) in radians at the sample.
fn leaf_angles_at(frame: WindFrame, wind_layer: u32, index: u32) -> vec2<f32> {
    let texel = wind_texel(frame, wind_layer, 24 + i32(index / 2u));
    return select(texel.xy, texel.zw, (index & 1u) == 1u);
}

fn leaf_angles(wind_layer: u32, index: u32) -> vec2<f32> {
    return leaf_angles_at(wind_frame(), wind_layer, index);
}

// The eye's azimuth and pitch as spt_leafcards.vsh takes them (g_vCameraAngles): the card's right is (-sin a, cos a, 0)
// and its up (cos a sin t, sin a sin t, cos t), in the game's axes; INFERRED (#169) from the cards having faced the eye
// by its right and up before the angles (0x0052D810 fills the constant; its convention is not read).
fn eye_angles() -> vec2<f32> {
    let right = game_axes(view.world_from_view[0].xyz);
    let up = game_axes(view.world_from_view[1].xyz);
    let a = atan2(-right.x, right.y);
    let pitch = atan2(dot(up.xy, vec2<f32>(cos(a), sin(a))), up.z);
    return vec2<f32>(a, pitch);
}

// A leaf card's corner (right, up) about its centre, in the game's axes: spt_leafcards.vsh's rotation by the eye's
// azimuth and pitch plus the card's offsets (v4.xy), the rustle added to the azimuth, and the rock about the card's
// axis.
fn card_corner_at(frame: WindFrame, corner: vec2<f32>, leaf: vec4<f32>, wind_layer: u32, leaf_scalars: vec2<f32>) -> vec3<f32> {
    let angles = leaf_angles_at(frame, wind_layer, u32(leaf.z));
    let rock = leaf_scalars.x * angles.x;
    let rustle = leaf_scalars.y * angles.y;
    let eye = eye_angles();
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

fn card_corner(corner: vec2<f32>, leaf: vec4<f32>, wind_layer: u32, leaf_scalars: vec2<f32>) -> vec3<f32> {
    return card_corner_at(wind_frame(), corner, leaf, wind_layer, leaf_scalars);
}

// The vertex's corner (cards and billboards); a leaf mesh has none.
@if(LEAF_MESH)
fn corner_of(in: Vertex) -> vec2<f32> {
    return vec2<f32>(0.0);
}

@if(!LEAF_MESH)
fn corner_of(in: Vertex) -> vec2<f32> {
    return in.corner;
}

// spt_leafmeshes.vsh: the mesh vertex (its own space, recovered from the placed position by the frame) rocked about
// the mesh's x axis by the leaf's rock, set into the leaf's frame (x T + y B + z N), and added to the leaf's wind-moved
// centre. Returns the world position and the height above the foot (metres).
@if(LEAF_MESH)
fn leaf_mesh_world_at(frame: WindFrame, in: Vertex, world_from_local: mat4x4<f32>, scale: f32, wind_info: vec2<u32>, leaf_scalars: vec2<f32>) -> vec4<f32> {
    let d = in.position - in.centre;
    let local = vec3<f32>(dot(d, in.tangent.xyz), dot(d, in.frame_b), dot(d, in.frame_n));
    let rock = leaf_scalars.x * leaf_angles_at(frame, wind_info.x, u32(in.leaf.z)).x;
    let c = cos(rock);
    let s = sin(rock);
    let m = vec3<f32>(local.x, c * local.y - s * local.z, s * local.y + c * local.z);
    let v = m.x * in.tangent.xyz + m.y * in.frame_b + m.z * in.frame_n;
    let foot = world_from_local[3].xyz;
    let at = world_from_local * vec4<f32>(in.centre, 1.0);
    let moved = wind_move_at(frame, game_axes(at.xyz - foot) / scale, in.wind, wind_info);
    let offset = (world_from_local * vec4<f32>(v, 0.0)).xyz;
    return vec4<f32>(foot + from_game(moved * scale) + offset, (in.centre.z + v.z) * scale);
}

@if(!LEAF_MESH)
fn leaf_mesh_world_at(frame: WindFrame, in: Vertex, world_from_local: mat4x4<f32>, scale: f32, wind_info: vec2<u32>, leaf_scalars: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(0.0);
}

fn leaf_mesh_world(in: Vertex, world_from_local: mat4x4<f32>, scale: f32, wind_info: vec2<u32>, leaf_scalars: vec2<f32>) -> vec4<f32> {
    return leaf_mesh_world_at(wind_frame(), in, world_from_local, scale, wind_info, leaf_scalars);
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(in.instance_index);
    let scale = length(world_from_local[0].xyz); // g_fTreeScale: an instance scales evenly
    var world: vec4<f32>;
    out.uv = in.uv;
    out.images = vec2<u32>(0u);
    // Low 16 bits: instance alpha reference or billboard fade (`tree_levels`); high 16 bits: row in `tree_instances`.
    let tag = get_tag(in.instance_index);
    let lod = f32(tag & 0xffffu) / 65535.0;
    let part = u32(material.variant.x);
    // Merged static grass chunks pack per-tuft `TreeInstances` row in `corner.x` with `corner.y > 0.5`,
    // and per-tuft foot offset + local height in `in.leaf`.
    let chunked_tuft = part != 2u && part != 3u && part != 4u && corner_of(in).y > 0.5;
    let row = select(tag >> 16u, u32(corner_of(in).x), chunked_tuft);
    var wind_info = vec2<u32>(0u, 0u);
    var leaf_scalars = vec2<f32>(0.0);
    @if(!PREPASS_PIPELINE)
    var color_multiplier = material.color_multiplier;
    if (row > 0u && row < arrayLength(&tree_instances)) {
        let inst = tree_instances[row];
        wind_info = inst.wind.xy;
        leaf_scalars = vec2<f32>(bitcast<f32>(inst.wind.z), bitcast<f32>(inst.wind.w));
        @if(!PREPASS_PIPELINE) {
            color_multiplier = inst.color_multiplier;
        }
    }
    @if(!PREPASS_PIPELINE) {
        out.color_multiplier = color_multiplier;
    }
    out.alpha = vec2<f32>(lod);
    if (part == 3u) {
        // spt_billboards0.vsh and spt_billboards1.vsh: the quad turned about the tree's Z to the
        // eye's azimuth (g_vCameraAngles.x, the same for every billboard: the eye's right, level),
        // and two images drawn on it by the bearing theta, the game's atan2 of tree - eye in its xy
        // plane plus the instance's yaw (v2.w, the heading its mesh is turned by): s = theta N / 2pi,
        // i = floor(s), f = s - i; billboards1 draws image i, f from it, and billboards0 image i + 1,
        // 1 - f from it, each fading by its distance (billboard_fade). That v2.w is the mesh's own
        // heading, with that sign, is inferred, and borne out against the game's picture of
        // Lothering. Its texture coordinates are each image's corners.
        let foot = world_from_local * vec4<f32>(0.0, 0.0, 0.0, 1.0);
        let up = normalize(world_from_local[2].xyz);
        let eye_right = view.world_from_view[0].xyz;
        let right = normalize(eye_right - up * dot(eye_right, up));
        world = vec4<f32>(foot.xyz + (right * corner_of(in).x + up * corner_of(in).y) * scale, 1.0);
        let images = max(material.billboard_size.z, 1.0);
        // The game's (x, y) is Bevy's (x, -z); the heading is that of the mesh's own x axis.
        let to_tree = foot.xyz - view.world_position;
        let x_axis = world_from_local[0].xyz;
        let s = fract((atan2(-to_tree.z, to_tree.x) + atan2(-x_axis.z, x_axis.x)) / TAU) * images;
        let f = fract(s);
        let i = u32(floor(s)) % u32(images);
        out.images = vec2<u32>((i + 1u) % u32(images), i);
        let t = material.billboard_size.w;
        out.alpha = vec2<f32>(billboard_fade(1.0 - f, t, lod), billboard_fade(f, t, lod));
        // Left to right and bottom to top across the quad.
        out.uv = vec2<f32>(corner_of(in).x / material.billboard_size.x + 0.5, corner_of(in).y / material.billboard_size.y);
        out.height = corner_of(in).y * scale;
        out.world_normal = normalize(cross(right, up));
        out.world_tangent = vec4<f32>(right, 1.0);
    } else if (part == 4u) {
        let placed = leaf_mesh_world(in, world_from_local, scale, wind_info, leaf_scalars);
        world = vec4<f32>(placed.xyz, 1.0);
        out.height = placed.w;
    } else if (part == 2u) {
        // spt_leafcards.vsh: the card's corner, turned by the eye's azimuth and pitch
        // (g_vCameraAngles), added to its centre. Here the eye's own right and up.
        let centre = in.position - (corner_of(in).x * in.tangent.xyz + vec3<f32>(0.0, 0.0, corner_of(in).y));
        let foot = world_from_local[3].xyz;
        let at = world_from_local * vec4<f32>(centre, 1.0);
        // The centre is moved by the wind before the scale and the corner added to it (the vsh's r1, then r0 * c55).
        let moved = wind_move(game_axes(at.xyz - foot) / scale, in.wind, wind_info);
        let game = moved + card_corner(corner_of(in), in.leaf, wind_info.x, leaf_scalars);
        world = vec4<f32>(foot + from_game(game * scale), 1.0);
        out.height = (centre.z + corner_of(in).y) * scale;
    } else {
        world = world_from_local * vec4<f32>(in.position, 1.0);
        // The branch and frond vsh scale, turn and then move the point by the wind, about the foot.
        // Merged grass chunks store each tuft's chunk-local foot in `in.leaf.xyz` and height in `in.leaf.w`.
        let foot = select(
            world_from_local[3].xyz,
            (world_from_local * vec4<f32>(in.leaf.xyz, 1.0)).xyz,
            chunked_tuft,
        );
        world = vec4<f32>(foot + from_game(wind_move(game_axes(world.xyz - foot), in.wind, wind_info)), 1.0);
        out.height = select(in.position.z * scale, in.leaf.w, chunked_tuft);
    }
    out.world_position = world.xyz;
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
        let prev_world_from_local = get_previous_world_from_local(in.instance_index);
        let prev_scale = length(prev_world_from_local[0].xyz);
        let prev_frame = wind_frame_at(globals.time - globals.delta_time);
        var prev_world: vec3<f32>;
        if (part == 3u) {
            let prev_foot = (prev_world_from_local * vec4<f32>(0.0, 0.0, 0.0, 1.0)).xyz;
            let prev_up = normalize(prev_world_from_local[2].xyz);
            let eye_right = view.world_from_view[0].xyz;
            let prev_right = normalize(eye_right - prev_up * dot(eye_right, prev_up));
            prev_world = prev_foot + (prev_right * corner_of(in).x + prev_up * corner_of(in).y) * prev_scale;
        } else if (part == 4u) {
            prev_world = leaf_mesh_world_at(prev_frame, in, prev_world_from_local, prev_scale, wind_info, leaf_scalars).xyz;
        } else if (part == 2u) {
            let centre = in.position - (corner_of(in).x * in.tangent.xyz + vec3<f32>(0.0, 0.0, corner_of(in).y));
            let prev_foot = prev_world_from_local[3].xyz;
            let prev_at = prev_world_from_local * vec4<f32>(centre, 1.0);
            let prev_moved = wind_move_at(prev_frame, game_axes(prev_at.xyz - prev_foot) / prev_scale, in.wind, wind_info);
            let prev_game = prev_moved + card_corner_at(prev_frame, corner_of(in), in.leaf, wind_info.x, leaf_scalars);
            prev_world = prev_foot + from_game(prev_game * prev_scale);
        } else {
            let prev_pos = (prev_world_from_local * vec4<f32>(in.position, 1.0)).xyz;
            let prev_foot = select(
                prev_world_from_local[3].xyz,
                (prev_world_from_local * vec4<f32>(in.leaf.xyz, 1.0)).xyz,
                chunked_tuft,
            );
            prev_world = prev_foot + from_game(wind_move_at(prev_frame, game_axes(prev_pos - prev_foot), in.wind, wind_info));
        }
        out.previous_world_position = prev_world;
    }
    out.clip_position = view.clip_from_world * world;
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.clip_position.z;
        out.clip_position.z = min(out.clip_position.z, 1.0);
    }
    if (part != 3u) {
        out.world_normal = mesh_normal_local_to_world(in.normal, in.instance_index);
        out.world_tangent = mesh_tangent_local_to_world(world_from_local, in.tangent, in.instance_index);
    }
    return out;
}

// Temporal upscaling's negative mip bias aliases narrow cutouts. Keep the
// same footprint in the colour, depth and velocity passes.
fn foliage_bias(part: u32) -> f32 {
    return select(max(view.mip_bias,-0.65), max(view.mip_bias,-0.15), part != 0u);
}

@if(PREPASS_PIPELINE)
fn tree_prepass_discard(in: VertexOutput) {
    let part = u32(material.variant.x);
    if (part == 3u) {
        let uv0 = billboard_uv(in.images.x, in.uv);
        let uv1 = billboard_uv(in.images.y, in.uv);
        let decal0 = textureSampleBias(diffuse_texture, diffuse_sampler, uv0, foliage_bias(part));
        let decal1 = textureSampleBias(diffuse_texture, diffuse_sampler, uv1, foliage_bias(part));
        @if(A2C_PREPASS_CORE) {
            let cov0 = sharpen_cutout_alpha(decal0.a * in.alpha.x, material.variant.z);
            let cov1 = sharpen_cutout_alpha(decal1.a * in.alpha.y, material.variant.z);
            if (max(cov0, cov1) < 0.99) {
                discard;
            }
        }
        @else {
            let pass0 = alpha_passes(decal0.a * in.alpha.x, material.variant.z);
            let pass1 = alpha_passes(decal1.a * in.alpha.y, material.variant.z);
            if (!pass0 && !pass1) {
                discard;
            }
        }
    } else if (material.variant.y > 0.0) {
        let decal = textureSampleBias(diffuse_texture, diffuse_sampler, in.uv, foliage_bias(part));
        let opacity = decal.a * select(material.variant.w,1.0,part==0u);
        @if(A2C_PREPASS_CORE) {
            if (sharpen_cutout_alpha(opacity, in.alpha.x) < 0.99) {
                discard;
            }
        }
        @else {
            if (!alpha_passes(opacity, in.alpha.x)) {
                discard;
            }
        }
    }
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    tree_prepass_discard(in);
    var out: FragmentOutput;
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    @if(NORMAL_PREPASS)
    out.normal = vec4<f32>(normalize(in.world_normal) * 0.5 + vec3<f32>(0.5), 1.0);
    @if(MOTION_VECTOR_PREPASS) {
        let clip_position_t = view.unjittered_clip_from_world * vec4<f32>(in.world_position, 1.0);
        let clip_position = clip_position_t.xy / clip_position_t.w;
        let previous_clip_position_t =
            prepass_bindings::previous_view_uniforms.unjittered_clip_from_world * vec4<f32>(in.previous_world_position, 1.0);
        let previous_clip_position = previous_clip_position_t.xy / previous_clip_position_t.w;
        out.motion_vector = (clip_position - previous_clip_position) * vec2<f32>(0.5, -0.5);
    }
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    tree_prepass_discard(in);
}

// The darkening toward the ground: 1 + 0.6 (w sh - 1), raised by a smoothstep over 2 to 10 m of height and saturated
// (spt_branch.psh c20/c21, spt_fronds.psh c15/c18, spt_leafcards.psh c7/c8). `w` is g_vColorMultiplier.w and `sh`
// what the shadow maps cast on the pixel: a tree whose w is 0 keeps 0.4 of its light at the ground and all of it
// from about 8 m up, with no shadow map read at all.
@if(!PREPASS_PIPELINE)
fn darkening(height: f32, sh: f32, w: f32) -> f32 {
    let s = saturate((height - 2.0) * 0.125);
    return saturate(s * s * (3.0 - 2.0 * s) + (w * sh - 1.0) * 0.6 + 1.0);
}

// What the fronds, leaf cards and leaf meshes keep of their light (ambient and sun alike): the darkening less half of
// what the shadow maps take (spt_fronds.psh c18.w), never under a quarter (c14.w; spt_leafcards.psh c8.w, which
// reads no map: `sh` 1).
@if(!PREPASS_PIPELINE)
fn foliage_kept(height: f32, sh: f32, w: f32) -> f32 {
    return max(darkening(height, sh, w) - 0.5 * (1.0 - sh), 0.25);
}

// What a branch keeps (spt_branch.psh): the maps' shadow first lerped toward lit by minus the geometric normal's N.L
// (lrp r1.x, -r0.z, c16.y, r0.x: none on a face turned from the sun, twice over on one turned to it), the darkening
// scaled up the trunk by (h - 0.5) 0.157 + 0.45 (c22.x, c22.y) as much as w says, less half of what the shadow takes
// (c21.w), never under a quarter (c16.w).
@if(!PREPASS_PIPELINE)
fn branch_kept(height: f32, n_dot_l: f32, shadow: f32, w: f32) -> f32 {
    let sh = -n_dot_l + (1.0 + n_dot_l) * shadow;
    let d = darkening(height, sh, w);
    let up_trunk = (height - 0.5) * 0.157142863 + 0.45;
    return max(saturate(w * (d * up_trunk - d) + d) - 0.5 * (1.0 - sh), 0.25);
}

// The least of its sun a shaded tree part keeps, from the listings' own shade terms: the fronds', leaf cards' and leaf
// meshes' darkening 1 + 0.6 (w - 1), 0.4 at w 0 (spt_fronds.psh c15.y, spt_leafcards.psh c7.z), and the trunk's scale
// (h - 0.5) 0.157 + 0.45 at its foot, 0.45 (spt_branch.psh c22.y).
const FOLIAGE_SHADE_FLOOR: f32 = 0.4;
const BRANCH_SHADE_FLOOR: f32 = 0.45;

// What Paragon's real-time sun maps leave of a tree part's sun (not of its tint): the visibility floored, floor + (1 -
// floor) v, so nothing in a shadow goes black. Every caster counts, the part's own tree or clump among them. `baked`
// (g_vColorMultiplier.w) has darkened the part in the listing already, so the sun is shaded once, by the lesser of the
// two visibilities: a part the bake found in shade is at the floor and a real-time shadow takes it no lower; a part
// the bake found lit takes every real-time shadow down to the floor.
@if(!PREPASS_PIPELINE)
fn sun_shade(shade_floor: f32, maps: f32, baked: f32) -> f32 {
    let w = saturate(baked);
    let at_both = shade_floor + (1.0 - shade_floor) * min(saturate(maps), w);
    let at_baked = shade_floor + (1.0 - shade_floor) * w;
    return at_both / at_baked;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let part = u32(material.variant.x);
    var uv = in.uv;
    var decal: vec4<f32>;
    @if(ALPHA_TO_COVERAGE)
    var a2c_alpha = 1.0;
    if (part == 3u) {
        // Both images, each alpha tested as its own draw, alpha = texture alpha x fade term
        // (spt_billboards0.psh's oC0.w) above 84 (SPT_Billboards.sta). Where both pass, the later
        // draw's, billboards1, is kept (the order of the two draws is inferred).
        let uv0 = billboard_uv(in.images.x, in.uv);
        let uv1 = billboard_uv(in.images.y, in.uv);
        let decal0 = textureSampleBias(diffuse_texture, diffuse_sampler, uv0, foliage_bias(part));
        let decal1 = textureSampleBias(diffuse_texture, diffuse_sampler, uv1, foliage_bias(part));
        @if(ALPHA_TO_COVERAGE) {
            let cov0 = sharpen_cutout_alpha(decal0.a * in.alpha.x, material.variant.z);
            let cov1 = sharpen_cutout_alpha(decal1.a * in.alpha.y, material.variant.z);
            let cov = max(cov0, cov1);
            if (cov <= 0.0) {
                discard;
            }
            let pick1 = cov1 >= cov0;
            uv = select(uv0, uv1, pick1);
            decal = select(decal0, decal1, pick1);
            a2c_alpha = cov;
        }
        @else {
            let pass0 = alpha_passes(decal0.a * in.alpha.x, material.variant.z);
            let pass1 = alpha_passes(decal1.a * in.alpha.y, material.variant.z);
            @if(!PREPASS_ALPHA_TESTED) {
                if (!pass0 && !pass1) {
                    discard;
                }
            }
            uv = select(uv0, uv1, pass1);
            decal = select(decal0, decal1, pass1);
        }
    } else {
        decal = textureSampleBias(diffuse_texture, diffuse_sampler, uv, foliage_bias(part));
        if (part == 0u) {
            // Keep the trunk visible over bright terrain in linear HDR, preserving spt_branch's
            // height fade (`max(smoothstep(5.0, 14.0, cam_z - world_z), fade)`). Branches have no alpha test.
            let trunk_fade = select(
                material.variant.w,
                mix(0.38, 1.0, saturate((material.variant.w - 0.12) / 0.88)),
                material.variant.w < 0.999,
            );
            let cam_below = game_axes(view.world_position - in.world_position).z;
            decal.a = max(smoothstep(5.0, 14.0, cam_below), trunk_fade);
        } else {
            // D3D9 tests the output of spt_fronds, spt_leafcards and spt_leafmeshes against the LOD
            // reference. Apply g_fAlphaMultiplier before that test so faded leaves cannot stack up.
            decal.a *= material.variant.w;
        }
        // When `PREPASS_ALPHA_TESTED` is set, the depth prepass already alpha-tested this pixel and the
        // main pass runs with `depth_compare = Equal`, restoring hardware Early-Z / TBDR HSR.
        @if(ALPHA_TO_COVERAGE) {
            if (material.variant.y > 0.0) {
                let cov = sharpen_cutout_alpha(decal.a, in.alpha.x);
                if (cov <= 0.0) {
                    discard;
                }
                a2c_alpha = cov;
            }
        }
        @else {
            @if(!PREPASS_ALPHA_TESTED) {
                if (material.variant.y > 0.0 && !alpha_passes(decal.a, in.alpha.x)) {
                    discard;
                }
            }
        }
    }
    let fog_row = scene_fog[material.fog_scene.x];
    let sun = select(vec3<f32>(0.0), material.sun_color.rgb, material.sun_direction.w > 0.0);
    let color_multiplier = in.color_multiplier;
    let ambient = color_multiplier.rgb;
    let l = -material.sun_direction.xyz;                                       // g_vLightDir
    // The geometric normal as the vertex shader gives it, whichever side is seen: none of the listings reads
    // the face (no vFace register), so a frond or card seen from behind is lit as from the front.
    let geometric = normalize(in.world_normal);
    var shade_normal = geometric;
    var lit: vec3<f32>;
    var kept: f32;
    // The shadow maps the listings read hold only what is flagged to cast at run time, the figures and their like
    // (shadow.rs's CastsShadow): a SpeedTree forest draws into no shadow map and no partition takes it for a caster
    // (0x005370D0, its vtable's slot +0x20 0x005C5E80; DAOLib dev/TREES.md), nor the terrain. Their shadow goes into
    // the listings' own term (`sh`), down to a quarter of the part's light. Under an outdoor sun Paragon's real-time
    // maps hold the terrain, the architecture and the trees themselves: read into that term they put every tree under
    // a crown or behind a hill at the quarter. There every part reads them (grass blade on grass blade, tree on tree)
    // and they dim the sun alone, never under the listings' shade floor (`sun_shade`); the listings' term takes none.
    let world_in_maps = material.sun_direction.w > 0.0 && sun_shadow_replaces_baked();
    let reads_sun_maps = material.receives_sun_shadow != 0u || world_in_maps;
    if (part == 3u) {
        // spt_billboards0.psh: the atlas's normal (x y z, * 2 - 1) in the quad's frame, by the sun (c4) times the
        // lighting scalars lerped by UpdateShaderConstants' (0x00530DB0) horizontal sun-vs-camera-back weight,
        // times the tint's w term ((v5.w - 1) 0.6 + 1), over the colour (v5).
        let t = normalize(in.world_tangent.xyz);
        let b = cross(geometric, t);
        let nm = textureSampleBias(normal_texture, normal_sampler, uv, view.mip_bias).xyz * 2.0 - 1.0;
        let n = normalize(nm.x * t + nm.y * b + nm.z * geometric);
        shade_normal = n;
        let w = color_multiplier.w;
        let toward_sun = game_axes(l);
        let camera_back = game_axes(view.world_from_view[2].xyz);
        let weight = 1.0 - (toward_sun.y * camera_back.y + toward_sun.x * camera_back.x + 1.0) * 0.5;
        let scalar = mix(material.billboard_light.x, material.billboard_light.y, weight);
        lit = ambient + max(dot(n, l), 0.0) * sun * scalar * ((w - 1.0) * 0.6 + 1.0);
        kept = 1.0;
    } else if (part == 0u) {
        // spt_branch.psh: the normal map (x y z, * 2 - 1) in the tangent frame (v0, v1, v2), N.L at
        // least 0.05 (c17.w); the darkening then scaled up the trunk by (h - 0.5) 0.157 + 0.45
        // (c21.w, c22.x, c22.y) as much as w says.
        let t = normalize(in.world_tangent.xyz);
        let b = cross(geometric, t) * in.world_tangent.w;
        let nm = textureSampleBias(normal_texture, normal_sampler, in.uv, view.mip_bias).xyz * 2.0 - 1.0;
        let n = normalize(nm.x * t + nm.y * b + nm.z * geometric);
        shade_normal = n;
        var shadow = 1.0;
        if (reads_sun_maps) {
            shadow = sun_shadow_biased(in.world_position, geometric, l);
        }
        var sun_kept = 1.0;
        if (world_in_maps) {
            sun_kept = sun_shade(BRANCH_SHADE_FLOOR, shadow, color_multiplier.w);
            shadow = 1.0;
        }
        lit = ambient + max(dot(n, l), 0.05) * sun * sun_kept;
        kept = branch_kept(in.height, dot(geometric, l), shadow, color_multiplier.w);
    } else {
        // spt_fronds.vsh lights per vertex (o2: max(N.L, 0) by g_vLightDiffuse) and spt_leafcards.psh per pixel, both
        // on the geometric normal. The fronds read the shadow maps; the leaf cards and leaf meshes read none
        // (`receives_sun_shadow` 0).
        var sh = 1.0;
        if (reads_sun_maps) {
            sh = sun_shadow_foliage(in.world_position);
        }
        var sun_kept = 1.0;
        if (world_in_maps) {
            sun_kept = sun_shade(FOLIAGE_SHADE_FLOOR, sh, color_multiplier.w);
            sh = 1.0;
        }
        lit = ambient + max(dot(geometric, l), 0.0) * sun * sun_kept
            + dao_foliage_translucency(geometric, view.world_position - in.world_position, l, sun, sh * sun_kept);
        kept = foliage_kept(in.height, sh, color_multiplier.w);
    }
    var dynamic_diffuse = vec3<f32>(0.0);
    let two_sided = part != 0u && part != 3u;
    let dyn_count = min(dynamic_lights.count.x, arrayLength(&dynamic_lights.lights));
    for (var i = 0u; i < dyn_count; i++) {
        let light = dynamic_lights.lights[i];
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - in.world_position;
        if (reach <= 0.0 || dot(to_light, to_light) >= reach * reach) {
            continue;
        }
        let d = max(length(to_light), 0.001);
        let ndotl = dot(shade_normal, to_light / d);
        let diffuse_term = select(max(ndotl, 0.0), abs(ndotl), two_sided);
        let pt_normal = select(geometric, -geometric, two_sided && dot(geometric, to_light) < 0.0);
        let fall = lamp_falloff(to_light, reach) * point_light_shadow(in.world_position, pt_normal, light.pos_reach.xyz);
        dynamic_diffuse += diffuse_term * fall * light.color.rgb;
    }
    let colour_authored = fog_authored(
        select(decal.rgb * frame_colour(lit * kept + dynamic_diffuse), decal.rgb, fog_row.params.w > 0.5),
        view.world_position - in.world_position,
        fog_row,
    );
    let colour = srgb_to_linear_extended(colour_authored);
    @if(ALPHA_TO_COVERAGE) {
        return vec4<f32>(colour, a2c_alpha);
    }
    @else {
        return vec4<f32>(colour, decal.a);
    }
}
