// An effect model's meshes (vfx.rs): VFX.mat's Chunky semantics, VFXChunky0.vsh with VFXChunky0.psh, and
// GeneralGui.mat's, Reticle.vsh with Reticle.psh or ReticleTint.psh (the selection rings); ported from the listings
// elgara-agent's tools/shader_hlsl.py made of the game's own (DAOElgaraShaders,
// build/scratch/materials/listings/vfxchunky0.vsh.asm, vfxchunky0.psh.asm, reticle.vsh.asm, reticle.psh.asm,
// reticletint.psh.asm, read 2026-10-23). Their registers are named beside each line.
//
// VFXChunky0.vsh writes no light: its lighting outputs are constants (o4 0, o5 1, o6 0, o7 (0, 0, 0, 1), o8 0), so
// the pixel shader's sum is the decal times aur_vExternalColor, the specular mask's term times 0. What is left is the
// decal, the user multiplier, the fog as the particles take it, and the alpha's fresnel fade.
//
// The game works in gamma space: the texture is sampled as stored and the colour written as it is (dao_vfx.wesl).

import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip, mesh_normal_local_to_world};
import bevy_pbr::render::mesh_view_bindings::view;

// How far a ring is pulled toward the eye (metres, along the view direction). INFERRED (#169): vanilla draws the ring's
// group before the characters with no depth test, which Bevy's phases cannot do; this stands in for it.
const RING_PULL: f32 = 0.5;

struct DaoVfxMesh {
    user_colour: vec4<f32>,   // mml_vUserColorMultiplier (c4)
    external_colour: vec4<f32>,      // aur_vExternalColor (c3)
    fog_colour: vec4<f32>,    // mml_vFogParams[0]: rgb, and w the intensity squared
    // x mml_vFogParams[1].x, one less the fog's cap; y mml_fOpacityMultiplier (c2); z mml_fStartAlphaFresnel (c5);
    // w mml_fEndAlphaFresnel (c6)
    misc: vec4<f32>,
    // x mml_fInvertAlphaFresnel (c7); y the family: 0 VFXChunky0.psh, 1 Reticle.psh, 2 ReticleTint.psh; z 1 where
    // alpha is tested above 0
    family: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoVfxMesh;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,   // v1
    @location(2) uv: vec2<f32>,       // v2
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,       // o1.xy
    @location(1) normal: vec3<f32>,   // o2: the world normal, normalised
    @location(2) to_eye: vec3<f32>,   // o3: normalize(eye - P)
    @location(3) fog: f32,            // o9.x
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(vertex.instance_index);
    out.clip_position = mesh_position_local_to_clip(world_from_local, vec4<f32>(vertex.position, 1.0));
    if (material.family.y > 0.5) {
        // A selection ring (Reticle.sta draws it with no depth test, in 3dGUI before the characters, which then cover it):
        // here it is depth tested, so a figure covers it, and drawn RING_PULL nearer the eye in view space, so that the
        // ground's slope does not hide its far arc.
        let world_position = world_from_local * vec4<f32>(vertex.position, 1.0);
        var view_position = view.view_from_world * world_position;
        view_position.z += RING_PULL;
        out.clip_position = view.clip_from_view * view_position;
    }
    out.uv = vertex.uv;
    out.normal = normalize(mesh_normal_local_to_world(vertex.normal, vertex.instance_index));
    let world = (world_from_local * vec4<f32>(vertex.position, 1.0)).xyz;
    let from_eye = world - view.world_position;
    out.to_eye = normalize(-from_eye);
    // min(1, 1 / exp(|P - eye|^2 * I^2)): the listing's exp of the times log2(e), its rcp.
    out.fog = min(exp(-dot(from_eye, from_eye) * material.fog_colour.w), 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(decal_texture, decal_sampler, in.uv);   // texld r2, v0, s0
    var out: vec4<f32>;
    if (material.family.y > 1.5) {
        // ReticleTint.psh: tex * (c0 * c1).
        out = tex * material.external_colour * material.user_colour;
    } else if (material.family.y > 0.5) {
        // Reticle.psh: the texture alone.
        out = tex;
    } else {
        let c = tex * material.external_colour;                                  // mul_pp r2, r2, c3
        let kept = max(in.fog, material.misc.x);                          // max r1.x, v7.x, c1.x
        let fog = material.fog_colour.rgb;
        let rgb = kept * (c.rgb * material.user_colour.rgb - fog) + fog;  // mad oC0.xyz
        // The fresnel fade: x = |invert - n.v| - end, signed square over (start - end)^2, saturated.
        let d = dot(normalize(in.normal), normalize(in.to_eye));          // dp3 r0.x, r0, r1
        let x0 = abs(material.family.x - d) - material.misc.w;            // add, add r0_abs
        let x = abs(x0) * x0;                                             // mul r0.x, r0_abs.x, r0.x
        let span = material.misc.z - material.misc.w;
        let y = span * span;
        var fade = 0.0;
        if (y > 0.0) {
            fade = saturate(x / y);
        } else if (x > 0.0) {
            fade = 1.0;
        }
        out = vec4<f32>(rgb, c.a * material.misc.y * fade);               // mul_pp oC0.w, r0.w, r0.x
    }
    if (material.family.z > 0.5 && out.a <= 0.0) {
        discard;
    }
    return vec4<f32>(saturate(out.rgb), saturate(out.a));
}
