// An effect model's meshes (vfx.rs):
// - VFX.mat's Chunky semantics: VFXChunky0.vsh / VFXChunky0_scroll.vsh with VFXChunky0.psh
//   (shaders.erf::vfxchunky0.vsh.fxo, vfxchunky0_scroll.vsh.fxo, vfxchunky0.psh.fxo).
// - DistortionMaskDiffuse.mat's VFXChunkyDistortionDiffuse: VFXChunkyDD.vsh with VFXChunkyDD.psh
//   (shaders.erf::vfxchunkydd.vsh.fxo, vfxchunkydd.psh.fxo, sm2_vfxchunkydd.psh.fxo — Shale's crystals).
// - GeneralGui.mat's selection rings: Reticle.vsh with Reticle.psh or ReticleTint.psh.
//
// Chunky meshes are unlit: decal * external * user tint, fogged with Fresnel alpha.
// VFXChunkyDD meshes (compiled under `@if(VFX_CHUNKY_DD)`) are lit in authored γ=2.2 space:
//   diffuse  = decal.rgb * (ambient + diffuse_lights) * user_colour.rgb
//   emissive = emissive_mask.rgb * (user_colour.rgb + external_colour.rgb) * external_colour.a
//   specular = spec_mask.rgb * (3 * specular_lights + reflection) * user_colour.rgb * falloff
//   rgb      = fog_authored(tint_divide_authored(diffuse + emissive + specular))
//   alpha    = decal.a * mml_fOpacityMultiplier
//
// Decals, external/user tints, lighting, and fog all operate directly in authored γ=2.2 space.
// Blended draws return authored RGB to the matching DX9 attachment. Alpha stays scalar.

import paragon_engine::render::shaders::dao_common::{
    blinn_phong_light,
    fog_authored,
    game_axes,
    ground_decal_guard,
    lamp_falloff,
    SceneFog,
    UNIVERSAL_SOFT_PARTICLE_BIAS,
    universal_soft_particle_fade,
    vfx_output,
};
import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip, mesh_normal_local_to_world};
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

struct DaoVfxMesh {
    user_colour: vec4<f32>,
    external_colour: vec4<f32>,
    // Which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs).
    fog_scene: vec4<u32>,
    // Unused x, opacity, and Fresnel start/end (Chunky) or mml_vFalloffParams.zw (ChunkyDD).
    misc: vec4<f32>,
    // Fresnel inversion (Chunky) or mml_fSpecularReflectionMult (ChunkyDD),
    // family (0 Chunky, 1 Reticle, 2 ReticleTint, 3 ChunkyDD), alpha test flag, alpha test ref (ALPHAREF / 255).
    family: vec4<f32>,
    // mml_vUVScrollSpeed (xy per second for VFXChunky0_scroll.vsh, zw unused).
    uv_scroll: vec4<f32>,
    // VFXChunkyDD lighting uniforms (authored γ=2.2 space).
    ambient: vec4<f32>,
    sun_direction: vec4<f32>,
    sun_color: vec4<f32>,
    tint_factors: vec4<f32>,
    light_pos_reach: array<vec4<f32>, 3>,
    light_color: array<vec4<f32>, 3>,
};

struct SceneLight {
    pos_reach: vec4<f32>,
    color: vec4<f32>,
};

struct DynamicLights {
    count: vec4<u32>,
    lights: array<SceneLight>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoVfxMesh;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var specular_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var specular_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var emissive_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var emissive_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var reflection_texture: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;
@group(constants::MATERIAL_BIND_GROUP) @binding(41) var<storage, read> dynamic_lights: DynamicLights;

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
    // VFXChunky0_scroll.vsh: uv + mml_vUVScrollSpeed.xy * aur_fApplicationUptime (uv_scroll is 0 otherwise).
    out.uv = vertex.uv + material.uv_scroll.xy * globals.time;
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

@if(VFX_CHUNKY_DD)
fn accumulate_point_light(
    n: vec3<f32>,
    v: vec3<f32>,
    world_pos: vec3<f32>,
    pos_reach: vec4<f32>,
    color: vec3<f32>,
    exponent: f32,
    diffuse_light: ptr<function, vec3<f32>>,
    specular_light: ptr<function, vec3<f32>>,
) {
    let reach = pos_reach.w;
    if (reach <= 0.0) {
        return;
    }
    let to_light = pos_reach.xyz - world_pos;
    let d2 = dot(to_light, to_light);
    if (d2 >= reach * reach) {
        return;
    }
    let l_dir = to_light / max(sqrt(d2), 0.001);
    let fall = lamp_falloff(to_light, reach);
    let lit = blinn_phong_light(n, v, l_dir, color * fall, exponent);
    *diffuse_light += lit.diffuse;
    *specular_light += lit.specular;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(decal_texture, decal_sampler, in.uv);
    var out: vec4<f32>;

    @if(VFX_CHUNKY_DD) {
        // DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse (vfxchunkydd.vsh.fxo + vfxchunkydd.psh.fxo).
        // Vertex shader zeroes tangent/binormal outputs, so the interpolated vertex normal is used directly.
        let n = normalize(in.normal);
        let v = normalize(in.to_eye);
        let spec_sample = textureSample(specular_texture, specular_sampler, in.uv);
        let emissive_mask = textureSample(emissive_texture, emissive_sampler, in.uv);
        let exponent = spec_sample.a * 255.0 + 1.0;

        // Fresnel falloff (mml_vFalloffParams.zw in material.misc.zw, default 2.0, 1.0).
        let falloff_z = material.misc.z;
        let falloff_w = material.misc.w;
        let edge = 1.0 - falloff_z;
        let t = saturate(((1.0 - dot(n, v)) - edge) / max(falloff_z, 1.0e-5));
        let falloff = t * t * (3.0 - 2.0 * t) * falloff_w;

        var diffuse_light = material.ambient.rgb;
        var specular_light = vec3<f32>(0.0);
        if (material.sun_direction.w > 0.0) {
            let sun = blinn_phong_light(n, v, -material.sun_direction.xyz, material.sun_color.rgb, exponent);
            diffuse_light += sun.diffuse;
            specular_light += sun.specular;
        }
        for (var i = 0u; i < 3u; i++) {
            accumulate_point_light(
                n,
                v,
                in.world_pos,
                material.light_pos_reach[i],
                material.light_color[i].rgb,
                exponent,
                &diffuse_light,
                &specular_light,
            );
        }
        let dyn_count = min(dynamic_lights.count.x, arrayLength(&dynamic_lights.lights));
        for (var i = 0u; i < dyn_count; i++) {
            let light = dynamic_lights.lights[i];
            accumulate_point_light(
                n,
                v,
                in.world_pos,
                light.pos_reach,
                light.color.rgb,
                exponent,
                &diffuse_light,
                &specular_light,
            );
        }

        let n_game = game_axes(n);
        let v_game = game_axes(v);
        let r_game = 2.0 * dot(n_game, v_game) * n_game - v_game;
        let lod = (1.0 - exponent / 255.0) * 9.0;
        let reflection = textureSampleLevel(reflection_texture, reflection_sampler, r_game, lod).rgb * material.family.x;

        let user = max(material.user_colour.rgb, vec3<f32>(0.0));
        let ext = material.external_colour;
        let diffuse = tex.rgb * max(diffuse_light, vec3<f32>(0.0)) * user;
        let emissive = emissive_mask.rgb * max(user + ext.rgb, vec3<f32>(0.0)) * ext.a;
        let specular = spec_sample.rgb * (3.0 * specular_light + reflection) * user * falloff;
        let tinted = max((diffuse + emissive + specular) * material.tint_factors.rgb, vec3<f32>(0.0))
            * material.tint_factors.a;
        let rgb = fog_authored(tinted, in.to_eye, scene_fog[material.fog_scene.x]);
        out = vec4<f32>(rgb, tex.a * material.misc.y);
    }
    @else {
        // Compute world-position derivatives in uniform control flow before any branches.
        let dwdx = dpdx(in.world_pos);
        let dwdy = dpdy(in.world_pos);
        let tint = material.external_colour * material.user_colour;
        if (material.family.y > 1.5) {
            // ReticleTint.psh: external tint followed by the user multiplier.
            out = tex * vec4<f32>(max(tint.rgb, vec3<f32>(0.0)), tint.a);
        } else if (material.family.y > 0.5) {
            // Reticle.psh: the texture alone.
            out = tex;
        } else {
            let rgb = fog_authored(
                tex.rgb * max(tint.rgb, vec3<f32>(0.0)),
                in.to_eye,
                scene_fog[material.fog_scene.x],
            );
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
                rgb,
                tex.a * material.external_colour.a * material.misc.y * fade * depth_fade,
            );
        }
    }

    if (material.family.z > 0.5 && out.a <= material.family.w) {
        discard;
    }
    return vfx_output(out.rgb, out.a);
}
