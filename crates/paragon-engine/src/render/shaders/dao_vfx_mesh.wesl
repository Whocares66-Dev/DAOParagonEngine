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


import paragon_engine::render::shaders::dao_common::{apply_scene_fog, SceneFog, srgb_to_linear_extended, linear_to_srgb_extended, vfx_output};
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip, mesh_normal_local_to_world};
import bevy_pbr::render::mesh_view_bindings::view;

struct DaoVfxMesh {
    user_colour: vec4<f32>,
    external_colour: vec4<f32>,
    // Which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs).
    fog_scene: vec4<u32>,
    // Unused x, opacity, and Fresnel start/end.
    misc: vec4<f32>,
    // Fresnel inversion, family (0 Chunky, 1 Reticle, 2 ReticleTint), alpha test, unused.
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
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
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
        out = vec4<f32>(linear_to_srgb_extended(rgb), tex.a * material.external_colour.a * material.misc.y * fade);
    }
    if (material.family.z > 0.5 && out.a <= 0.0) {
        discard;
    }
    return vfx_output(out.rgb, out.a);
}
