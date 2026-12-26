// The game's water, Water.mat's Water0.psh ("Default" semantic) and Water0NoSpec.psh ("NoSpec"),
// with Water0.vsh, ported from the listings elgara-agent's tools/shader_hlsl.py made of the
// game's own (DAOElgaraShaders, build/scratch/materials/listings/water0.vsh.asm, water0.psh.asm
// and water0nospec.psh.asm, decompiled 2026-10-19). Its registers, where it reads them, are
// named beside each line.
//
// Paragon keeps the material inputs and replaces the surface response with
// filtered waves, depth-dependent transmission and a shared ray reflection pass.

import paragon_engine::render::shaders::dao_common::{unpack_dx9_normal, bevy_axes, game_axes, frame_colour, SceneFog, srgb_to_linear_extended};
import paragon_engine::render::shaders::dao_shadow::{sun_shadow_replaces_baked, sun_shadow_taps};
import paragon_engine::render::shaders::dao_ssr::{water_ssr_reflection, water_refraction_and_shore, water_swell, water_fresnel, water_body, water_environment};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct DaoWater {
    sky: array<vec4<f32>, 4>,     // c12..c15 of the vertex shader: mml_vSkyParams[0..3]
    sun_direction: vec4<f32>,     // g_vLightParams[2]: the way the sun's light travels, the game's axes
    sun_color: vec4<f32>,         // g_vLightParams[3]
    vsh: array<vec4<f32>, 3>,     // mat_vVSHWaterParams: drift (xy) and scale (z) of each copy
    psh: array<vec4<f32>, 2>,     // mat_vPSHWaterParams: the copies' weights; then x Fresnel power,
                                  // y reflection multiplier, z highlight power, w alpha power
    fog_scene: vec4<u32>,         // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    water_fog: vec4<f32>,         // mml_vWaterFogParams: x the density, y the least kept
    vertex_colour: vec4<f32>,     // v1 where the mesh has no colour: Direct3D's (0, 0, 0, 1)
    variant: vec4<f32>,           // x 1 Water0 (a highlight), 0 Water0NoSpec
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoWater;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var normal_texture: texture_2d<f32>; // s2, smpNormalMap
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var normal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var reflection_texture: texture_cube<f32>; // s10, smpCubemap0
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var ssr_scene_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var ssr_scene_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(11) var water_surface: texture_storage_2d<rgba16float, write>;

// One copy of the normal map as the shader unpacks it: x in alpha, y in green, z made up, less (0, 0, 1).
fn unpack(uv: vec2<f32>) -> vec3<f32> {
    return unpack_dx9_normal(textureSampleBias(normal_texture, normal_sampler, uv, 0.35)) - vec3<f32>(0.0, 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // The game's axes: Bevy's (x, y, z) is the game's (x, -z, y).
    let wp = in.world_position.xyz;
    let world = game_axes(wp);
    let eye = game_axes(view.world_position);
    let to_eye = eye - world;                                  // v0.xyz (o2.xyz)
    let d2 = dot(to_eye, to_eye);
    let fog_kept = min(exp(-d2 * material.water_fog.x), 1.0);  // v4.w (o6.w)

    // TEXCOORD3 and TEXCOORD4: the world's xy by each copy's scale, drifting with the clock.
    let t = globals.time;
    let uv0 = world.xy * material.vsh[0].z + t * material.vsh[0].xy;
    let uv1 = world.xy * material.vsh[1].z + t * material.vsh[1].xy;
    let uv2 = world.xy * material.vsh[2].z + t * material.vsh[2].xy;

    // The vertex shader's body colour (o3): the sky's in-scattering toward the sun along the path.
    let sun = -material.sun_direction.xyz;
    let c12 = material.sky[0];
    let c13 = material.sky[1];
    let c14 = material.sky[2];
    let c15 = material.sky[3];
    let dir = world / max(length(world),0.001);                                // r3: the world position's direction, as written
    let cos_sun = dot(sun, dir);
    let gamma = acos(clamp(cos_sun, -1.0, 1.0));
    let theta = saturate(cos_sun);
    // a = (1e7 - (x^2 + y^2)) 1e-7 (c25.w, c26.x), and the cosine is of twice atan(a): the listing
    // reduces the angle for sincos as frac(angle / pi + 0.5) 2 pi - pi (c31), as Sky.psh does
    // (#25), so cos(2 atan a) = (1 - a^2) / (1 + a^2).
    let atan_arg = 1.0 - (world.x * world.x + world.y * world.y) * 1.0e-7;
    let cos_phi = (1.0 - atan_arg * atan_arg) / (1.0 + atan_arg * atan_arg);
    let path = 170000.0 * (0.39 + 0.09 * cos_phi + 1.0 / (1.0 + 25.0 * gamma * gamma));
    let beta = c13.xyz;
    let extinction = exp(-(path * path) * beta * beta);
    let hg = pow(max(c12.x - c12.y * theta, 1e-6), 1.5);
    let scatter = (c15.xyz * (0.5 * theta * theta + 2.0) + c14.xyz / hg) / max(beta, vec3<f32>(1e-12));
    let body = (vec3<f32>(1.0) - extinction) * scatter * vec3<f32>(c13.w, c14.w, c15.w);
    // COLOR0: the mesh's own (rgb the water's tint, w a per-vertex shore and depth value).
    // Keep body & reflection lighting in authored DX9 gamma space before decoding once to working linear HDR.
    var vertex_colour = material.vertex_colour;
    @if(VERTEX_COLORS)
    vertex_colour = in.color;
    let body_authored = body * vertex_colour.rgb;

    // The normal: the three copies weighted about (0, 0, 3), normalised, and flattened by sqrt(alpha).
    var sum = material.psh[0].x * unpack(uv0) + vec3<f32>(0.0, 0.0, 1.0);
    sum += material.psh[0].y * unpack(uv1);
    sum += material.psh[0].z * unpack(uv2);
    let flat_mix = normalize(sum + vec3<f32>(0.0, 0.0, 2.0)) - vec3<f32>(0.0, 0.0, 1.0);
    let alpha_in = saturate(vertex_colour.w);
    let wave = flat_mix.xy*0.68 + water_swell(world.xy,t);
    let n = normalize(vec3<f32>(sqrt(max(0.22,alpha_in))*wave,1.));
    let floor_alpha = pow(alpha_in, material.psh[1].w);         // r1.y

    // The Fresnel term, from the eye's angle to the normal; none from below.
    let v = normalize(to_eye);
    let n_dot_v = dot(v, n);
    let fresnel = water_fresnel(n_dot_v, material.psh[1].x);
    let alpha = fresnel * (1.0 - floor_alpha) + floor_alpha;

    // The probe's cube along the eye reflected about the normal (the game's axes both), blended
    // with real-time screen-space reflections where the depth march hits opaque geometry.
    let reflected = normalize(2.0 * n_dot_v * n - v);
    let cube_authored = textureSample(reflection_texture, reflection_sampler, reflected).rgb;
    let ssr = water_ssr_reflection(wp, bevy_axes(reflected), in.position, ssr_scene_texture, ssr_scene_sampler);
    let relight = scene_fog[material.fog_scene.x].params.w>0.5;
    let environment = water_environment(srgb_to_linear_extended(cube_authored),ssr,relight,material.psh[1].y);

    var water_sh = 1.0;
    if (material.sun_direction.w > 0.0 && sun_shadow_replaces_baked()) {
        water_sh = sun_shadow_taps(wp + vec3<f32>(0.0, 0.04, 0.0), false);
    }

    let sun_authored = material.sun_color.rgb;
    let n_dot_l = dot(n, sun);
    let diffuse_authored = max(body_authored,vertex_colour.rgb*0.22)
        * (0.22+0.78*saturate(n_dot_l)*water_sh);
    var glint = vec3<f32>(0.);
    if (material.variant.x > 0.5) {
        let h = normalize(v + sun);
        let highlight = select(0.0, max(dot(n, h), 0.0), n_dot_l >= 0.0);
        glint = pow(highlight,max(1.,material.psh[1].z))*sun_authored*water_sh*material.psh[1].y;
    }
    let refr = water_refraction_and_shore(
        wp,
        bevy_axes(vec3<f32>(n.x, n.y, 0.0)),
        in.position,
        ssr_scene_texture,
        ssr_scene_sampler,
    );
    let body_linear = srgb_to_linear_extended(max(diffuse_authored,vec3<f32>(0.)));
    var transmitted = water_body(refr,body_linear,saturate(floor_alpha));
    // In replacement mode the opaque snapshot contains unlit albedo.
    // Attenuate it before refraction. Preserve the authored shore transition.
    if relight && refr.has_scene>0.5 {
        transmitted *= vec3<f32>(0.28,0.39,0.44)*(0.46+0.54*water_sh);
    }
    let reflection = environment + srgb_to_linear_extended(glint);
    var colour = mix(transmitted,reflection,fresnel);
    let coverage = refr.shore_fade;
    let surface_alpha = select(saturate(alpha),1.,refr.has_scene>0.5);
    let near_normal = sqrt(max(0.45,alpha_in))*clamp(material.psh[1].y,0.75,1.)*0.34;
    let strength = coverage*mix(near_normal,0.98,fresnel);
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
