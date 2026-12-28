// The game's flowing water, Water.mat's "FlowingWater" semantic: WaterFlowing0.psh with
// WaterFlowing0.vsh, ported from the listings elgara-agent's tools/shader_hlsl.py made of the
// game's own (DAOElgaraShaders, build/scratch/materials/listings/waterflowing0.vsh.asm and
// waterflowing0.psh.asm, decompiled 2026-10-19). Its registers, where it reads them, are named
// beside each line.
//
// Paragon keeps the material inputs and replaces the surface response with
// filtered waves, depth-dependent transmission and a shared ray reflection pass.

import paragon_engine::render::shaders::dao_common::{unpack_dx9_normal, bevy_axes, game_axes, frame_colour, SceneFog, srgb_to_linear_extended};
import paragon_engine::render::shaders::dao_shadow::{sun_shadow_replaces_baked, sun_shadow_taps};
import paragon_engine::render::shaders::dao_ssr::{water_ssr_reflection, water_refraction_and_shore, water_swell, water_fresnel, water_body, water_environment};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct DaoFlowingWater {
    sun_direction: vec4<f32>,     // g_vLightParams[2]: the way the sun's light travels, the game's axes
    sun_color: vec4<f32>,         // g_vLightParams[3]
    vsh: array<vec4<f32>, 3>,     // mat_vVSHWaterParams (c12..c14): drift (xy) and scale (z) of each copy
    psh: array<vec4<f32>, 2>,     // mat_vPSHWaterParams: the copies' weights, w the colour weight; then x Fresnel
                                  // power, y reflection multiplier, z highlight power, w alpha power
    diffuse: array<vec4<f32>, 2>, // mml_vVSHWaterDiffuseParams (c15, c16): drift (xy) and scale (zw)
    mask: vec4<f32>,              // mml_vVSHWaterAlphaMaskParams (c19): drift (xy) and scale (zw)
    fog_scene: vec4<u32>,         // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    water_fog: vec4<f32>,         // mml_vWaterFogParams: x the density, y the least kept
    vertex_colour: vec4<f32>,     // v2 where the mesh has no colour: Direct3D's (0, 0, 0, 1)
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoFlowingWater;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var normal_texture: texture_2d<f32>; // s2, smpNormalMap
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var normal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var reflection_texture: texture_cube<f32>; // s10, smpCubemap0
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var decal_texture: texture_2d<f32>; // s0, smpDecal
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var mask_texture: texture_2d<f32>; // s6, smpWaterMask
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var mask_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var ssr_scene_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var ssr_scene_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(11) var water_surface: texture_storage_2d<rgba16float, write>;

// One copy of the normal map as the shader unpacks it: x in alpha, y in green, z made up, less (0, 0, 1).
fn unpack(uv: vec2<f32>) -> vec3<f32> {
    return unpack_dx9_normal(textureSampleBias(normal_texture, normal_sampler, uv, 0.35)) - vec3<f32>(0.0, 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let world = game_axes(in.world_position.xyz);
    let eye = game_axes(view.world_position);
    let to_eye = eye - world;                                  // v1.xyz (o2.xyz)
    let d2 = dot(to_eye, to_eye);
    let fog_kept = min(exp(-d2 * material.water_fog.x), 1.0);  // v6.w (o7.w)

    // The vertex shader's scrolling uvs: the mesh's uv by a scale, drifting with the clock.
    let t = globals.time;
    let uv = in.uv;
    let uv0 = uv * material.vsh[0].z + t * material.vsh[0].xy;                  // v3.xy (o4.xy)
    let uv1 = uv * material.vsh[1].z + t * material.vsh[1].xy;                  // v3.zw
    let uv2 = uv * material.vsh[2].z + t * material.vsh[2].xy;                  // v4.xy (o5.xy)
    let uv_mask = uv * material.mask.zw + t * material.mask.xy;                 // v4.zw (o5.zw)
    let uv_foam0 = uv * material.diffuse[0].zw + t * material.diffuse[0].xy;    // v5.xy (o6.xy)
    let uv_foam1 = uv * material.diffuse[1].zw + t * material.diffuse[1].xy;    // v5.zw (o6.zw)

    var vertex_colour = material.vertex_colour;                // v2
    @if(VERTEX_COLORS)
    vertex_colour = in.color;
    let vertex_authored = vertex_colour.rgb;

    // The normal: the three copies weighted about (0, 0, 3), normalised, flattened by sqrt(alpha).
    var sum = material.psh[0].x * unpack(uv0) + vec3<f32>(0.0, 0.0, 1.0);
    sum += material.psh[0].y * unpack(uv1);
    sum += material.psh[0].z * unpack(uv2);
    let flat_mix = normalize(sum + vec3<f32>(0.0, 0.0, 2.0)) - vec3<f32>(0.0, 0.0, 1.0);
    let alpha_in = saturate(vertex_colour.w);
    let wave = flat_mix.xy*0.86 + water_swell(uv*5.,t*1.4);
    let n_tangent = normalize(vec3<f32>(sqrt(alpha_in)*wave,1.));
    let depth_alpha = pow(alpha_in, material.psh[1].w);        // r1.y

    // To the world: y along the tangent (v6), x along the binormal (v7), z along the normal (v0).
    let geometric = game_axes(normalize(in.world_normal));
    let tangent = game_axes(normalize(in.world_tangent.xyz));
    let binormal = cross(geometric, tangent) * in.world_tangent.w;
    let n = normalize(n_tangent.y * tangent + n_tangent.x * binormal + n_tangent.z * geometric);

    var water_sh = 1.0;
    if (material.sun_direction.w > 0.0 && sun_shadow_replaces_baked()) {
        water_sh = sun_shadow_taps(in.world_position.xyz + vec3<f32>(0.0, 0.04, 0.0), false);
    }

    let sun = -material.sun_direction.xyz;
    let v = normalize(to_eye);
    let h = normalize(v + sun);
    let n_dot_l = dot(n, sun);
    let highlight = select(0.0, max(dot(n, h), 0.0), n_dot_l >= 0.0);
    let sun_authored = material.sun_color.rgb;
    let diffuse_authored = vertex_authored*(0.32+0.68*saturate(n_dot_l)*water_sh);

    // The Fresnel term, from the eye's angle to the normal; none from below.
    let n_dot_v = dot(v, n);
    let fresnel = water_fresnel(n_dot_v, material.psh[1].x);

    let reflected = normalize(2.0 * n_dot_v * n - v);
    let cube_authored = textureSample(reflection_texture, reflection_sampler, reflected).rgb;
    let ssr = water_ssr_reflection(
        in.world_position.xyz,
        bevy_axes(reflected),
        in.position,
        ssr_scene_texture,
        ssr_scene_sampler,
    );
    let relight = scene_fog[material.fog_scene.x].params.w>0.5;
    let environment = water_environment(srgb_to_linear_extended(cube_authored),ssr,relight,material.psh[1].y);
    let glint = pow(highlight,max(1.,material.psh[1].z))*sun_authored*water_sh*material.psh[1].y;
    let foam0 = textureSample(decal_texture, decal_sampler, uv_foam0);
    let foam1 = textureSample(decal_texture, decal_sampler, uv_foam1);
    let foam_alpha = foam0.a * foam1.a;
    let mask = textureSample(mask_texture, mask_sampler, uv_mask).a;
    let coverage_mask = saturate(max(depth_alpha,material.psh[0].w)*mask);
    let refr = water_refraction_and_shore(
        in.world_position.xyz,
        bevy_axes(n - geometric),
        in.position,
        ssr_scene_texture,
        ssr_scene_sampler,
    );
    var transmitted = water_body(refr,srgb_to_linear_extended(diffuse_authored),coverage_mask);
    // In replacement mode the opaque snapshot contains unlit albedo.
    // Attenuate it before refraction. Preserve the authored shore transition.
    if relight && refr.has_scene>0.5 {
        transmitted *= vec3<f32>(0.28,0.39,0.44)*(0.46+0.54*water_sh);
    }
    let reflection = environment + srgb_to_linear_extended(glint);
    let shallow = 1.-smoothstep(0.04,0.65,refr.depth);
    let froth = saturate(foam_alpha*(1.25+shallow)+0.12*shallow*foam0.a);
    let foam_light = srgb_to_linear_extended((foam0.rgb+foam1.rgb)*0.68)*(0.45+0.55*water_sh);
    var colour = mix(mix(transmitted,reflection,fresnel),foam_light,froth);
    let coverage = refr.shore_fade*max(coverage_mask,froth*mask);
    let surface_alpha = 1.;
    let strength = coverage*(1.-froth)*saturate(material.psh[1].y)*(0.18+0.62*fresnel);
    var kept = 1.;
    if material.water_fog.x>0. && material.fog_scene.x!=0u {
        kept = saturate(max(fog_kept,material.water_fog.y));
        colour = mix(srgb_to_linear_extended(scene_fog[material.fog_scene.x].colour.rgb),colour,kept);
    }
    // Sparse shore pixels are mostly terrain. Keep them in the terrain
    // lighting pass so the exposed bed does not form an unlit bright border.
    let marked = textureDimensions(water_surface).x>1u && coverage>0.65 && n_dot_v>0.;
    if marked {
        let z = -(view.view_from_world*in.world_position).z;
        textureStore(water_surface,vec2<i32>(in.position.xy),vec4<f32>(bevy_axes(n)*strength*kept*smoothstep(0.65,0.95,coverage),z));
    }
    // The composite bypasses bed lighting for marked pixels. Do not
    // blend unlit terrain albedo into those pixels in replacement mode.
    let opaque_water = relight && marked;
    return vec4<f32>(colour,select(coverage*surface_alpha,1.,opaque_water));
}
