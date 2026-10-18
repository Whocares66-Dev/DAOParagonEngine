// The game's SpeedTree shaders (SPT_Branch.mat, SPT_Fronds.mat, SPT_LeafCards.mat): spt_branch.vsh
// and .psh, spt_fronds.vsh and .psh, spt_leafcards.vsh and .psh, ported from the listings
// elgara-agent's tools/shader_hlsl.py work from (`fxc /dumpbin` of the game's own; DAOElgaraShaders,
// build/scratch/materials/listings/spt_*.asm, read 2026-10-18). Their registers are named beside
// the lines that read them.
//
// A tree's mesh is in its own space (Z up, the .spt's units), baked once by the game's
// speedtreert.dll (tools/spt_bake); the instance's transform places, turns about Z and scales it
// (g_vTreePos, g_vRotationTrigValues, g_fTreeScale), here Bevy's mesh transform.
//
// Lighting is the game's, in its gamma space (textures sampled as stored, the colour turned linear
// at the end): the sun by N.L over g_vColorMultiplier's colour, times a darkening toward the
// ground by height that g_vColorMultiplier's w scales, times the texture; then the fog.
//
// Not yet: the wind (g_amWindMatrices, the vertex's two matrices and weights, and the leaves'
// rocking, g_vLeafAngles), the sun's shadow maps (smpShadowPartition1 and 2, taken as 1, which
// leaves the shadow's terms of the darkening at their lit values), the branches' fade near the eye
// (oC0.w), the depth for depth of field (oC1), the level of detail and the billboards.

import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_normal_local_to_world, mesh_tangent_local_to_world};
import bevy_pbr::render::mesh_view_bindings::view;

struct DaoTree {
    color_multiplier: vec4<f32>, // g_vColorMultiplier
    sun_direction: vec4<f32>,    // g_vLightDir, as the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,        // g_vLightDiffuse
    fog_colour: vec4<f32>,       // mml_vFogParams[0]: rgb, and w the intensity squared
    fog: vec4<f32>,              // x one less the cap; y 1 where the level has fog
    variant: vec4<f32>,          // x 0 branch, 1 frond, 2 leaf card; y the alpha cut, 0 none
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoTree;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var diffuse_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var diffuse_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var normal_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // A leaf card's corner about its centre: right and up of the eye, in the tree's units (the
    // card's corners as the DLL gives them; spt_leafcards.vsh's v3 by its corner table c60..c63).
    @location(3) corner: vec2<f32>,
    @location(4) tangent: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    // The height above the tree's foot, in metres: the vsh's z after g_fTreeScale (spt_branch's
    // o1.w, spt_fronds' o1.z, spt_leafcards' o1.z), which the darkening goes by.
    @location(4) height: f32,
};

// The side a card's corners lie along where it stands still (the mesh's own positions, which the
// enhanced path draws): level, and across the leaf's normal. trees.rs places them by the same rule.
fn card_right(normal: vec3<f32>) -> vec3<f32> {
    let across = cross(vec3<f32>(0.0, 0.0, 1.0), normal);
    return select(vec3<f32>(1.0, 0.0, 0.0), normalize(across), length(across) > 0.001);
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(in.instance_index);
    let scale = length(world_from_local[0].xyz); // g_fTreeScale: an instance scales evenly
    var world: vec4<f32>;
    if (u32(material.variant.x) == 2u) {
        // spt_leafcards.vsh: the card's corner, turned by the eye's azimuth and pitch
        // (g_vCameraAngles), added to its centre. Here the eye's own right and up.
        let centre = in.position - (in.corner.x * card_right(in.normal) + vec3<f32>(0.0, 0.0, in.corner.y));
        let right = normalize(view.world_from_view[0].xyz);
        let up = normalize(view.world_from_view[1].xyz);
        world = world_from_local * vec4<f32>(centre, 1.0);
        world = vec4<f32>(world.xyz + (right * in.corner.x + up * in.corner.y) * scale, 1.0);
        out.height = (centre.z + in.corner.y) * scale;
    } else {
        world = world_from_local * vec4<f32>(in.position, 1.0);
        out.height = in.position.z * scale;
    }
    out.world_position = world.xyz;
    out.clip_position = view.clip_from_world * world;
    out.world_normal = mesh_normal_local_to_world(in.normal, in.instance_index);
    out.world_tangent = mesh_tangent_local_to_world(world_from_local, in.tangent, in.instance_index);
    out.uv = in.uv;
    return out;
}

// The game's own sRGB: what its sum, written to a plain 8-bit target, meant on the screen.
fn gamma_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

// The darkening toward the ground, its shadow terms lit: 1 + 0.6 (w - 1) raised by a smoothstep
// over 2 to 10 m (c20/c21, c15/c18, c7/c8), at least a quarter.
fn darkening(height: f32) -> f32 {
    let w = material.color_multiplier.w;
    let s = saturate((height - 2.0) * 0.125);
    return saturate(s * s * (3.0 - 2.0 * s) + (w - 1.0) * 0.6 + 1.0);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let part = u32(material.variant.x);
    let decal = textureSample(diffuse_texture, diffuse_sampler, in.uv);
    if (material.variant.y > 0.0 && decal.a < material.variant.y) {
        discard;
    }
    let sun = select(vec3<f32>(0.0), material.sun_color.rgb, material.sun_direction.w > 0.0);
    let l = -material.sun_direction.xyz;                                       // g_vLightDir
    var geometric = normalize(in.world_normal);
    if (!front) {
        geometric = -geometric; // fronds and cards are seen from both sides
    }
    var lit: vec3<f32>;
    var kept: f32;
    if (part == 0u) {
        // spt_branch.psh: the normal map (x y z, * 2 - 1) in the tangent frame (v0, v1, v2), N.L at
        // least 0.05 (c17.w); the darkening then scaled up the trunk by (h - 0.5) 0.157 + 0.45
        // (c21.w, c22.x, c22.y) as much as w says.
        let t = normalize(in.world_tangent.xyz);
        let b = cross(geometric, t) * in.world_tangent.w;
        let nm = textureSample(normal_texture, normal_sampler, in.uv).xyz * 2.0 - 1.0;
        let n = normalize(nm.x * t + nm.y * b + nm.z * geometric);
        lit = material.color_multiplier.rgb + max(dot(n, l), 0.05) * sun;
        let w = material.color_multiplier.w;
        let d = darkening(in.height);
        let up_trunk = (in.height - 0.5) * 0.157142863 + 0.45;
        kept = max(saturate(w * (d * up_trunk - d) + d), 0.25);
    } else {
        // spt_fronds.vsh lights per vertex (o2: max(N.L, 0) by g_vLightDiffuse) and
        // spt_leafcards.psh per pixel, both on the geometric normal; the darkening alone.
        lit = material.color_multiplier.rgb + max(dot(geometric, l), 0.0) * sun;
        kept = max(darkening(in.height), 0.25);
    }
    var colour = saturate(decal.rgb * lit * kept);
    if (material.fog.y > 0.0) {
        let to_eye = view.world_position - in.world_position;
        let d2 = dot(to_eye, to_eye);
        let fogged = max(min(exp(-d2 * material.fog_colour.w), 1.0), material.fog.x);
        colour = material.fog_colour.rgb + fogged * (colour - material.fog_colour.rgb);
    }
    // The branch writes g_fAlphaMultiplier (1) as its alpha; fronds and cards the texture's by it.
    let alpha = select(decal.a, 1.0, part == 0u);
    return vec4<f32>(gamma_to_linear(colour), alpha);
}
