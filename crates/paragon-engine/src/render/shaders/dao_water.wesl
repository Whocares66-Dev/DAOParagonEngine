// The game's water, Water.mat's Water0.psh ("Default" semantic) and Water0NoSpec.psh ("NoSpec"),
// with Water0.vsh, ported from the listings elgara-agent's tools/shader_hlsl.py made of the
// game's own (DAOElgaraShaders, build/scratch/materials/listings/water0.vsh.asm, water0.psh.asm
// and water0nospec.psh.asm, decompiled 2026-10-19). Its registers, where it reads them, are
// named beside each line.
//
// What the pair does: three scrolling copies of one normal map (the vertex shader's TEXCOORD3 and
// TEXCOORD4, the world's xy by a scale plus a drift by the clock) are weighted and summed to a
// normal, flattened toward up by the square root of the vertex alpha; the colour is the water's
// body (the sky's in-scattering along the sun's angle, as Sky.psh has it, by the vertex colour)
// lit by N.L, mixed toward the probe's cube read along the reflected eye (times c5.y, plus the
// sun's Blinn highlight in Water0) by a Fresnel term; the alpha is that term raised toward the
// vertex alpha to a power (c5.w); fogged to the fog's colour by exp(-d^2 k), at least a floor.
// In the game's gamma space, the colour written as it is (frame_space.rs).
//
// Departures, marked: the vertex shader's work is done per pixel (it is smooth over a triangle);
// its model-space position (the atan term, a factor of cos(1e-7 (1 - x^2 - y^2)), near 1) is
// taken from the world's; the cube is the level's nearest probe's, as Static1's.
// Not yet: the second render target (oC1, the depth for depth of field).

import paragon_engine::render::shaders::dao_common::{unpack_dx9_normal, game_axes, frame_colour, mix_hdr_fog, SceneFog, iec_linear_to_srgb, linear_to_srgb_extended, linear_to_authored_signed, srgb_to_linear_extended};
import paragon_engine::render::shaders::dao_shadow::{sun_shadow_replaces_baked, sun_shadow_taps};
import paragon_engine::render::shaders::dao_ssr::{bevy_axes, water_ssr_reflection, water_refraction_and_shore};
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

// One copy of the normal map as the shader unpacks it: x in alpha, y in green, z made up, less (0, 0, 1).
fn unpack(uv: vec2<f32>) -> vec3<f32> {
    return unpack_dx9_normal(textureSample(normal_texture, normal_sampler, uv)) - vec3<f32>(0.0, 0.0, 1.0);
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
    let dir = normalize(world);                                // r3: the world position's direction, as written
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
    let alpha_in = max(vertex_colour.w, 0.0);
    let n = normalize(sqrt(alpha_in) * flat_mix + vec3<f32>(0.0, 0.0, 1.0));
    let floor_alpha = pow(alpha_in, material.psh[1].w);         // r1.y

    // The Fresnel term, from the eye's angle to the normal; none from below.
    let v = normalize(to_eye);
    let n_dot_v = dot(v, n);
    let fresnel_raw = pow(1.0 - saturate(n_dot_v), material.psh[1].x);
    let fresnel = select(0.0, fresnel_raw * 0.980000019 + 0.0199999996, n_dot_v >= 0.0);
    let alpha = fresnel * (1.0 - floor_alpha) + floor_alpha;

    // The probe's cube along the eye reflected about the normal (the game's axes both), blended
    // with real-time screen-space reflections where the depth march hits opaque geometry.
    let reflected = normalize(2.0 * n_dot_v * n - v);
    let cube_authored = iec_linear_to_srgb(textureSample(reflection_texture, reflection_sampler, reflected).rgb);
    let ssr = water_ssr_reflection(wp, bevy_axes(reflected), in.position, ssr_scene_texture, ssr_scene_sampler);
    let env_authored = mix(cube_authored, linear_to_srgb_extended(ssr.rgb), ssr.a);

    var water_sh = 1.0;
    if (material.sun_direction.w > 0.0 && sun_shadow_replaces_baked()) {
        water_sh = sun_shadow_taps(wp + vec3<f32>(0.0, 0.04, 0.0), false);
    }

    let sun_authored = linear_to_authored_signed(material.sun_color.rgb);
    let n_dot_l = dot(n, sun);
    let diffuse_authored = n_dot_l * body_authored * mix(0.45, 1.0, water_sh);
    var mirrored_authored = env_authored * material.psh[1].y;
    if (material.variant.x > 0.5) {
        let h = normalize(v + sun);
        let highlight = select(0.0, max(dot(n, h), 0.0), n_dot_l >= 0.0);
        mirrored_authored = (pow(highlight, material.psh[1].z) * sun_authored * water_sh + env_authored) * material.psh[1].y;
    }
    // Mixed by the Fresnel term, not the alpha (mad_sat r0.xyz, r0.x: r0.x is the cmp's): the
    // alpha's floor, the vertex alpha to a power, runs far past 1 in deep water.
    var colour = srgb_to_linear_extended(frame_colour(fresnel * (mirrored_authored - diffuse_authored) + diffuse_authored));

    if (material.water_fog.x > 0.0 && material.fog_scene.x != 0u) {
        let fog = scene_fog[material.fog_scene.x];
        let kept = max(fog_kept, material.water_fog.y);
        colour = mix_hdr_fog(colour, fog.colour.rgb, kept);
    }

    let refr = water_refraction_and_shore(
        wp,
        bevy_axes(vec3<f32>(n.x, n.y, 0.0)),
        in.position,
        ssr_scene_texture,
        ssr_scene_sampler,
    );
    let surface_alpha = saturate(alpha);
    if (refr.has_scene > 0.5) {
        return vec4<f32>(mix(refr.colour, colour, surface_alpha), refr.shore_fade);
    }
    // The game's 8-bit target clamped the alpha; a float target must (elgara-agent).
    return vec4<f32>(colour, surface_alpha * refr.shore_fade);
}
