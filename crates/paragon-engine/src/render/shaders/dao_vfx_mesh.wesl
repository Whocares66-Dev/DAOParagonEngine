// An effect model's meshes (vfx.rs): VFX.mat's Chunky semantics, VFXChunky0.vsh with VFXChunky0.psh, and
// GeneralGui.mat's, Reticle.vsh with Reticle.psh or ReticleTint.psh (the selection rings); ported from the listings
// elgara-agent's tools/shader_hlsl.py made of the game's own (DAOElgaraShaders,
// build/scratch/materials/listings/vfxchunky0.vsh.asm, vfxchunky0.psh.asm, reticle.vsh.asm, reticle.psh.asm,
// reticletint.psh.asm, read 2026-10-23). Uniforms retain the material ABI.
//
// Chunky meshes are unlit: the original lighting and specular contributions reduce to the decal
// times the external tint. Preserve its fog and Fresnel alpha independently of the user tint.
//
// Decals filter raw authored RGB. Tints and fog share the working-light ABI.
// Blended draws return authored RGB to the matching DX9 attachment. Alpha stays scalar.


import paragon_engine::render::shaders::dao_common::{apply_scene_fog, SceneFog, srgb_to_linear_extended, linear_to_srgb_extended, vfx_output, UNIVERSAL_SOFT_PARTICLE_BIAS, universal_soft_particle_fade, ground_decal_guard};
import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip, mesh_normal_local_to_world};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

struct DaoVfxMesh {
    user_colour: vec4<f32>,
    external_colour: vec4<f32>,
    // Which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs).
    fog_scene: vec4<u32>,
    // Unused x, opacity, and Fresnel start/end.
    misc: vec4<f32>,
    // Fresnel inversion, family (0 Chunky, 1 Reticle, 2 ReticleTint), alpha test flag, the test's reference (ALPHAREF
    // over 255).
    family: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoVfxMesh;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) to_eye: vec3<f32>,
    @location(3) world_pos: vec3<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(vertex.instance_index);
    out.clip_position = mesh_position_local_to_clip(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.uv = vertex.uv;
    out.normal = normalize(mesh_normal_local_to_world(vertex.normal, vertex.instance_index));
    let world = (world_from_local * vec4<f32>(vertex.position, 1.0)).xyz;
    out.to_eye = view.world_position - world;
    out.world_pos = world;
    return out;
}

@if(DEPTH_PREPASS)
fn soft_mesh_depth_factor(
    clip_position: vec4<f32>,
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
) -> f32 {
    @if(DISABLE_UNIVERSAL_SOFT_PARTICLES)
    return 1.0;
    @else {
        let raw_scene_depth = prepass_utils::prepass_depth(clip_position, 0u);
        if (raw_scene_depth <= 0.0) {
            return 1.0;
        }
        let depth_delta = depth_ndc_to_view_z(clip_position.z) - depth_ndc_to_view_z(raw_scene_depth);
        let fade = universal_soft_particle_fade(depth_delta, UNIVERSAL_SOFT_PARTICLE_BIAS);
        let decal_guard = ground_decal_guard(dwdx, dwdy, world_pos, view.world_position);
        return mix(fade, 1.0, decal_guard);
    }
}

@else
fn soft_mesh_depth_factor(
    clip_position: vec4<f32>,
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
) -> f32 {
    return 1.0;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Compute world-position derivatives in uniform control flow before any branches.
    let dwdx = dpdx(in.world_pos);
    let dwdy = dpdy(in.world_pos);
    let tex = textureSample(decal_texture, decal_sampler, in.uv);
    let tint = material.external_colour * material.user_colour;
    var out: vec4<f32>;
    if (material.family.y > 1.5) {
        // ReticleTint.psh: external tint followed by the user multiplier.
        out = tex * vec4<f32>(linear_to_srgb_extended(tint.rgb), tint.a);
    } else if (material.family.y > 0.5) {
        // Reticle.psh: the texture alone.
        out = tex;
    } else {
        let rgb = apply_scene_fog(srgb_to_linear_extended(tex.rgb) * tint.rgb, in.to_eye, scene_fog[material.fog_scene.x]);
        // The fresnel fade: x = |invert - n.v| - end, signed square over (start - end)^2, saturated.
        let facing = dot(normalize(in.normal), normalize(in.to_eye));
        let distance = abs(material.family.x - facing) - material.misc.w;
        let signed_square = abs(distance) * distance;
        let span = material.misc.z - material.misc.w;
        let span_squared = span * span;
        var fade = 0.0;
        if (span_squared > 0.0) {
            fade = saturate(signed_square / span_squared);
        } else if (signed_square > 0.0) {
            fade = 1.0;
        }
        let depth_fade = soft_mesh_depth_factor(in.clip_position, dwdx, dwdy, in.world_pos);
        out = vec4<f32>(
            linear_to_srgb_extended(rgb),
            tex.a * material.external_colour.a * material.misc.y * fade * depth_fade,
        );
    }
    if (material.family.z > 0.5 && out.a <= material.family.w) {
        discard;
    }
    return vfx_output(out.rgb, out.a);
}
