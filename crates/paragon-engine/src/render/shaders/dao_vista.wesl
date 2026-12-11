// The game's distant scenery, Vista3.psh with Vista3.vsh (Vista.mat's "Default" semantic, state
// DAMshOpqe1S.sta: opaque), ported from the listings elgara-agent's tools made of the game's own
// (DAOElgaraShaders, build/scratch/out-asm/vista3.vsh.fxo.asm and vista3.psh.fxo.asm, fxc /dumpbin of
// shaders.erf's Vista3.vsh and Vista3.psh, 892 and 544 bytes, read 2026-10-23). Its registers, where it
// reads them, are named beside each line.
//
// A vista is a flat picture of far country on a few triangles. Vista3.vsh lights it per vertex: the
// sun's colour (g_vLightParams[3]) by the saturated cosine of the world normal against the way the sun
// shines (g_vLightParams[2]), and the ambient (g_vLightParams[4]) plus mml_vTintAddValue; it passes the
// UV unchanged for both maps and the fog's kept share, min(exp(-d^2 * mml_vFogParams[0].w), 1) over the
// squared distance from the camera. Vista3.psh adds the sun's term times the lightmap's alpha to the
// lightmap's colour, adds the ambient, multiplies by the diffuse (smpLowLodDiffuse, s6) and fogs it:
// fog_colour + max(kept, cap) * (colour - fog_colour). Alpha is mml_fOpacityMultiplier.
//
// The game works in gamma space: textures bound as stored, the colour written as it is (frame_space.rs).
//
// Departures, marked: the light is taken per fragment from the interpolated normal, not per vertex
// (the vertex's cosine is linear across a triangle and a vista's few large ones differ by it); the
// fog's share likewise (the squared distance is exact per fragment, the vertex's exp interpolated).
// Not yet: oC1, the constant (0.345, 0.996, 0.996, 1) the pixel shader writes to the second target
// (depth of field).

import paragon_engine::render::shaders::dao_common::{apply_scene_fog, SceneFog, iec_linear_to_srgb, iec_to_working_linear, srgb_to_linear_extended, linear_to_authored_signed};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;

struct DaoVista {
    ambient: vec4<f32>,       // Vista3.vsh's COLOR: g_vLightParams[4] + mml_vTintAddValue
    sun_direction: vec4<f32>, // c2, g_vLightParams[2], the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,     // c3, g_vLightParams[3]
    fog_scene: vec4<u32>, // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    opacity: vec4<f32>,       // c2 (pixel), x mml_fOpacityMultiplier
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoVista;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var diffuse_texture: texture_2d<f32>;   // s6, smpLowLodDiffuse
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var diffuse_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var lightmap_texture: texture_2d<f32>;  // s1, smpLightmap
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var lightmap_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let n = normalize(in.world_normal);
    // o3: the sun's colour by the saturated cosine (dp3_sat against -c2, times c3).
    var sun = vec3<f32>(0.0);
    if (material.sun_direction.w > 0.0) {
        sun = saturate(dot(n, -material.sun_direction.xyz)) * linear_to_authored_signed(material.sun_color.rgb);
    }
    let lightmap = textureSample(lightmap_texture, lightmap_sampler, uv);   // r0
    let lit = srgb_to_linear_extended(sun * lightmap.a + iec_linear_to_srgb(lightmap.rgb) + linear_to_authored_signed(material.ambient.rgb)); // mad_pp, add_pp v0
    let diffuse = textureSample(diffuse_texture, diffuse_sampler, uv);      // r1
    var colour = lit * iec_to_working_linear(diffuse.rgb);
    colour = apply_scene_fog(colour, view.world_position - in.world_position.xyz, scene_fog[material.fog_scene.x]);
    return vec4<f32>(colour, material.opacity.x);
}
