// The game's character shaders, Character.mat's ArmourSkinTint, NoTint and LerpedTint semantics: Char1.vsh
// with Ch1ArmTnt.psh, Ch1NoTnt.psh or Ch1.psh, ported from the listings elgara-agent's
// tools/shader_hlsl.py makes of the game's own (DAOElgaraShaders build/scratch/materials/listings,
// char1.vsh.asm, ch1armtnt.psh.asm, ch1notnt.psh.asm, read 2026-10-17; ch1.psh.asm, read 2026-10-20). Bevy's own vertex stage
// skins the mesh; what Char1.vsh hands the pixel shader is worked out here per pixel:
//
// - the ambient (COLOR1): the room probe's irradiance, n^T M n for each of three 4x4 matrices of
//   the normal (x, y, z, 1) in the game's space (g_mLightParams), raised at the rim by
//   mml_vFalloffParams (its x the start, y how much, times g_vCameraPosition.w), plus the area's
//   ambient colour (g_vLightParams[4]);
// - the rim falloff (TEXCOORD4.w): smoothstep of one less N.V from one less mml_vFalloffParams.z,
//   times its w, which the highlight is scaled by;
// - the fog (TEXCOORD7.x): exp(-d^2 I^2), at most 1, against one less the fog's cap.
//
// The pixel shader, in the game's gamma space as the game draws: the normal map (x in alpha, y in
// green) along the tangent and binormal; the figure's point lights from the shared storage buffer
// (the original registers were g_vLightParams [0]/[1], [5]/[6], [7]/[8]), each cos^2 of a quarter
// turn over its reach, by N.L, with a Blinn highlight of
// exponent the specular mask's alpha x 255 + 1; the sun (g_vLightParams[2]/[3]). Ch1ArmTnt's
// colour is the diffuse texture times the skin's colour by the tint mask's alpha (1 to C8, by
// the mask's alpha times C0's), then lerped to the tint's colour (C2, C4, C6 by the mask's red,
// green and blue times C0) by their sum; the highlight's colour the specular mask's, lerped to
// the tint's specular (C3, C5, C7 by the mask times C1) by their sum. Ch1NoTnt takes the texture
// and the mask as they are. Then diffuse x colour + (highlight x 3 + reflection) x its colour x
// the rim, the tint colour's divide (mml_vTintColor), the fog, and the opacity as alpha.
//
// The Ch2 family (`family.x` 1), Character.mat's L2 and L3 semantics, the lower models a creature is drawn with further
// off (model_lod.rs): Char2.vsh with Ch2.psh, Ch2ArmTnt.psh, Ch2NoTnt.psh and their Alph and Em twins (the same listings,
// char2.vsh.asm and ch2*.psh.asm, read 2026-10-23). Char2.vsh is Char1.vsh with no tangent or binormal in or out (its
// ambient, rim falloff and fog the same lines) and skinned by two bones, their weights over their sum (the mesh's,
// level.rs `Loader::two_bone`); each Ch2 pixel shader is its Ch1 twin with the normal map's eight lines out and
// `nrm` of the vertex's normal in their place, every other line the same.
//
// Hair (variant 3), the face (variant 4, Face0.psh: face_light below), the eyeball (variant 6, Eye0.psh: `eye`)
// and the lashes (variant 7, Eyelash0.psh: `eyelash`) have their own, and so do a head's lower models (model_lod.rs):
// Face.mat's LOD2 and LOD3 semantics, Char2.vsh with Face2.psh (variant 4 with `family.x` 1: face2.psh.asm against
// face0.psh.asm, read 2026-10-23), and HairAlpha.mat's, Hair2.vsh with Hair2.psh (variant 8, `hair2`).
//
// Face2.psh is Face0.psh with the four normal maps' lines out (the face's, the age's, the emotions' and the brow and
// stubble's: no s2, s4, s9 or s12), the vertex's normal in their place, used as it comes (Char2.vsh's TEXCOORD1, no
// `nrm` in the pixel shader); no self-shadow about the head bone (Face1.vsh's TEXCOORD.z is not there: the shadow is
// 1); and the rim's view factor from Char2.vsh's TEXCOORD0.w, which is 0 (`mul o3, c233.yyzz, v2.xyxx`), so
// max(0, 0.01) x sat(1.5 - distance): both what `face_lit` does with no head bone given. The colour (the diffuse lerped
// to the age's, the skin, tattoo, facial hair and tint) is Face0's line for line, the brow and stubble texture read
// at its own mip (`texld`, not `texldb` at -1); the highlight, the gore, the remote material, the tint's divide and
// the fog are Face0's. A figure's flat ambient colour
// (g_vLightParams[4]) is 0 in the game's draws (elgara-agent's capture on the character-creation stage,
// 2026-10-19); only the probe lights it.
//
// Cloth.mat's Default and Blend semantics (variant 9), Cloth1.vsh with Cloth1.psh (DAOElgaraShaders out-asm,
// cloth1.vsh.fxo and cloth1.psh.fxo through fxc /dumpbin, read 2026-10-24): a level's banners, flags and tent cloth.
// Cloth1.vsh is Char1.vsh's ambient, rim falloff and fog (the same lines) with the vertex's normal handed on as
// TEXCOORD1; Cloth1.psh is Ch1.psh (variant 5) with the normal map's lines out and `nrm` of that normal in their place
// (as Ch2), the lights, highlight, probe reflection, tint divide and fog the same lines, and a heraldry map
// (smpHeraldry, s6, bound in the noise slot; Cloth.mat's default Default_Black) read at the UV times (1, 2), under the
// colour: the colour lerped to it by its alpha (`lrp r5, r2.w, r4, r2`: the tinted colour where it is 1, the map's rgb
// where 0) and the highlight's colour scaled by that alpha. Cloth.mat's default heraldry is Default_Black,
// default_black.dds (4x4, alpha 255), so with no map named the lerp leaves the colour as it is. The remote material's block is not in it. DAMshOpqe2S.sta
// (Default) and DAMshNorm2S.sta (Blend: source alpha, one less it; alpha the diffuse's times the opacity) cull nothing.
//
// Gore (creature/gore.rs has the reading; ch1armtnt.psh.asm lines 237-249 for Ch1, Ch2 and Cloth1 alike, weapon1.psh.asm
// for Weapon1, face0.psh.asm and face2.psh.asm for the face; fxc /dumpbin listings of the install's shaders.erf, read
// 2026-11-04): the lit colour, the highlights in it, times (0.56, 0.09, 0) + t (0.44, 0.91, 1) where t is smpGore, a 3D map,
// at (the UV, mirrored by the vertex's model-space x and y, times two; one third and two thirds of the level) for the body, the
// UV times two for a weapon, and (the UV, the level) for the face; 1 where the creature has no gore. The level reaches the
// shader as the instance's MeshTag, the two depths packed (`gore::tag`), where the game sets mml_fGoreThreshold on each mesh.
//
// Not yet: the effects'
// light in [9]/[11] (g_bShaderControlBooleans[0]),
// the remote material decal (g_bShaderControlBooleans[4]), the depth for depth of field (oC1).

import paragon_engine::render::shaders::dao_common::{hybrid_alpha, native_profile, hybrid_profile, game_axes, PbrSurface, pbr_incident, pbr_specular, pbr_indirect, pbr_reflection_mip, pbr_normal_texel, PI, Lit, blinn_phong_light, dao_specular_light_linear, dao_env_fresnel_boost, apply_scene_fog, mix_toward_authored, SceneFog, SceneLight, lamp_falloff_dist, authored_or_linear_output, alpha_test_discard, alpha_test_is_greater, sharpen_cutout_alpha_fw, unpack_dx9_normal, tint_divide, linear_to_srgb_extended, srgb_to_linear_extended, authored_relief, dao_relief_factor, dao_calmed_exponent, dao_skin_subsurface, dao_gore_wet_sheen};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::mesh_functions::get_tag;
import paragon_engine::render::shaders::dao_shadow::{sun_shadow_biased, sun_shadow_replaces_baked, sun_shadow_to_light, point_light_shadow_at};
@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d, bindless_textures_3d, bindless_textures_cube};
@if(BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

struct DaoCharacter {
    ambient: vec4<f32>,       // g_vLightParams[4]
    sun_direction: vec4<f32>, // g_vLightParams[2], the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,     // g_vLightParams[3]
    tint_factors: vec4<f32>,  // precomputed tint_divide factors from mml_vTintColor
    falloff: vec4<f32>,       // mml_vFalloffParams
    // x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult, w g_vCameraPosition.w
    misc: vec4<f32>,
    // x: 0 Ch1ArmTnt, 1 Ch1NoTnt, 2 a colour baked in its family's way; y 1 where cut out below
    // half the texture's alpha; z 1 where the alpha written is the decal's times the opacity (Ch1Alph); w 1
    // where the emissive mask is added
    variant: vec4<f32>,
    tint_mask: array<vec4<f32>, 10>,  // mml_vTintMaskColours
    fog_scene: vec4<u32>, // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    hair: vec4<f32>,                  // mml_vHairParameters (variant 3)
    // Face0.psh (variant 4): g_vScatterData; x g_fRimPower, y g_fBaseMultiplier.
    // Per-frame face head bone position and emotion weights live in CharacterSlot (binding 32).
    scatter: vec4<f32>,
    face: vec4<f32>,
    specular_exponents: array<vec4<f32>, 3>, // g_vSpecularExponents
    eye: vec4<f32>,                     // mml_vEyeSpecularParameters (variant 6)
    facial_hair: array<vec4<f32>, 2>,   // g_vFacialHairWeights (variant 4)
    age_normal: array<vec4<f32>, 3>,    // mml_fAgeBlendWeight[3] to [5] (variant 4)
    family: vec4<f32>,                  // x 1 for Ch2: the vertex's normal, no normal map
    alpha_test: vec4<f32>,              // the pass state's alpha test: x the function (26 to 33), y the reference, z 1 if tested
    light_slice: vec4<u32>,             // x permanent slot index in character_light_slices (0 = unlit sentinel)
};

struct CharacterSlot {
    light_slice: vec4<u32>,
    head: vec4<f32>,
    emotions: array<vec4<f32>, 2>,
    // mml_vRMPSettings (the remote material, c22 and c23): (tint.rgb x the effect's tint.rgb, the effect's tint.w),
    // then (alpha, fresnel falloff, inverted fresnel 0 or 1, 1). Alpha 0 is none.
    rmp: array<vec4<f32>, 2>,
    irradiance: array<vec4<f32>, 12>, // g_mLightParams: red, green and blue matrix rows
};

@if(BINDLESS) {
struct DaoCharacterBindings {
    material: u32,                    // 0
    decal_texture: u32,               // 1
    decal_sampler: u32,               // 2
    tint_texture: u32,                // 3
    tint_sampler: u32,                // 4
    normal_texture: u32,              // 5
    normal_sampler: u32,              // 6
    specular_texture: u32,            // 7
    specular_sampler: u32,            // 8
    noise_texture: u32,               // 9
    noise_sampler: u32,               // 10
    reflection_texture: u32,          // 11
    reflection_sampler: u32,          // 12
    emissive_texture: u32,            // 13
    emissive_sampler: u32,            // 14
    emotions_mask0_texture: u32,      // 15
    emotions_mask0_sampler: u32,      // 16
    emotions_mask1_texture: u32,      // 17
    _pad18: u32,                      // 18
    emotions_normal_texture: u32,     // 19
    _pad20: u32,                      // 20
    age_normal_texture: u32,          // 21
    _pad22: u32,                      // 22
    brow_stubble_texture: u32,        // 23
    _pad24: u32,                      // 24
    brow_stubble_normal_texture: u32, // 25
    _pad26: u32,                      // 26
    gore_texture: u32,                // 27
    gore_sampler: u32,                // 28
    remote_decal_texture: u32,        // 29
    remote_decal_sampler: u32,        // 30
    character_lights: u32,            // 31
    character_light_slices: u32,      // 32
    scene_fog: u32,                   // 33
};

struct CharacterLightsBuffer {
    rows: array<SceneLight>,
};

struct CharacterSlotsBuffer {
    rows: array<CharacterSlot>,
};

struct SceneFogBuffer {
    rows: array<SceneFog>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage> material_indices: array<DaoCharacterBindings>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<storage> material_array: array<DaoCharacter>;
@group(constants::MATERIAL_BIND_GROUP) @binding(31) var<storage, read> character_lights_array: binding_array<CharacterLightsBuffer>;
@group(constants::MATERIAL_BIND_GROUP) @binding(32) var<storage, read> character_light_slices_array: binding_array<CharacterSlotsBuffer>;
@group(constants::MATERIAL_BIND_GROUP) @binding(33) var<storage, read> scene_fog_array: binding_array<SceneFogBuffer>;

var<private> g_slot: u32;
var<private> g_mat: u32;
}
@else {
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoCharacter;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var tint_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var tint_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var normal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var specular_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var specular_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var noise_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var noise_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var reflection_texture: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var emissive_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var emissive_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var emotions_mask0_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var emotions_mask0_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var emotions_mask1_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(19) var emotions_normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var age_normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(23) var brow_stubble_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(25) var brow_stubble_normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(27) var gore_texture: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(28) var gore_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(29) var remote_decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(30) var remote_decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(31) var<storage, read> character_lights: array<SceneLight>;
@group(constants::MATERIAL_BIND_GROUP) @binding(32) var<storage, read> character_light_slices: array<CharacterSlot>;
@group(constants::MATERIAL_BIND_GROUP) @binding(33) var<storage, read> scene_fog: array<SceneFog>;
}

fn mat_ambient() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].ambient; } @else { return material.ambient; } }
fn mat_sun_direction() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].sun_direction; } @else { return material.sun_direction; } }
fn mat_sun_color() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].sun_color; } @else { return material.sun_color; } }
fn mat_tint_factors() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].tint_factors; } @else { return material.tint_factors; } }
fn mat_falloff() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].falloff; } @else { return material.falloff; } }
fn mat_misc() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].misc; } @else { return material.misc; } }
fn mat_variant() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].variant; } @else { return material.variant; } }
fn mat_tint_mask() -> array<vec4<f32>, 10> { @if(BINDLESS) { return material_array[g_mat].tint_mask; } @else { return material.tint_mask; } }
fn mat_fog_scene() -> vec4<u32> { @if(BINDLESS) { return material_array[g_mat].fog_scene; } @else { return material.fog_scene; } }
fn mat_hair() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].hair; } @else { return material.hair; } }
fn mat_scatter() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].scatter; } @else { return material.scatter; } }
fn mat_face() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].face; } @else { return material.face; } }
fn mat_specular_exponents() -> array<vec4<f32>, 3> { @if(BINDLESS) { return material_array[g_mat].specular_exponents; } @else { return material.specular_exponents; } }
fn mat_eye() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].eye; } @else { return material.eye; } }
fn mat_facial_hair(i: u32) -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].facial_hair[i]; } @else { return material.facial_hair[i]; } }
fn mat_age_normal() -> array<vec4<f32>, 3> { @if(BINDLESS) { return material_array[g_mat].age_normal; } @else { return material.age_normal; } }
fn mat_family() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].family; } @else { return material.family; } }
fn mat_alpha_test() -> vec4<f32> { @if(BINDLESS) { return material_array[g_mat].alpha_test; } @else { return material.alpha_test; } }
fn mat_light_slice_slot() -> u32 { @if(BINDLESS) { return material_array[g_mat].light_slice.x; } @else { return material.light_slice.x; } }

fn load_scene_fog(idx: u32) -> SceneFog {
    @if(BINDLESS) { return scene_fog_array[material_indices[g_slot].scene_fog].rows[idx]; }
    @else { return scene_fog[idx]; }
}

fn load_character_light(idx: u32) -> SceneLight {
    @if(BINDLESS) { return character_lights_array[material_indices[g_slot].character_lights].rows[idx]; }
    @else { return character_lights[idx]; }
}

fn sample_decal(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleBias(bindless_textures_2d[b.decal_texture], bindless_samplers_filtering[b.decal_sampler], uv, view.mip_bias); }
    @else { return textureSampleBias(decal_texture, decal_sampler, uv, view.mip_bias); }
}
fn sample_decal_bias(uv: vec2<f32>, bias: f32) -> vec4<f32> {
    let total_bias = bias + view.mip_bias;
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleBias(bindless_textures_2d[b.decal_texture], bindless_samplers_filtering[b.decal_sampler], uv, total_bias); }
    @else { return textureSampleBias(decal_texture, decal_sampler, uv, total_bias); }
}
fn sample_tint(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleBias(bindless_textures_2d[b.tint_texture], bindless_samplers_filtering[b.tint_sampler], uv, view.mip_bias); }
    @else { return textureSampleBias(tint_texture, tint_sampler, uv, view.mip_bias); }
}
fn sample_normal(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleBias(bindless_textures_2d[b.normal_texture], bindless_samplers_filtering[b.normal_sampler], uv, view.mip_bias); }
    @else { return textureSampleBias(normal_texture, normal_sampler, uv, view.mip_bias); }
}
fn sample_specular(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleBias(bindless_textures_2d[b.specular_texture], bindless_samplers_filtering[b.specular_sampler], uv, view.mip_bias); }
    @else { return textureSampleBias(specular_texture, specular_sampler, uv, view.mip_bias); }
}
fn sample_noise(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.noise_texture], bindless_samplers_filtering[b.noise_sampler], uv); }
    @else { return textureSample(noise_texture, noise_sampler, uv); }
}
fn sample_noise_level(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleLevel(bindless_textures_2d[b.noise_texture], bindless_samplers_filtering[b.noise_sampler], uv, lod); }
    @else { return textureSampleLevel(noise_texture, noise_sampler, uv, lod); }
}
@if(DAO_PBR)
fn reflection_levels() -> u32 {
    @if(BINDLESS) { return textureNumLevels(bindless_textures_cube[material_indices[g_slot].reflection_texture]); }
    @else { return textureNumLevels(reflection_texture); }
}

@if(DAO_PBR)
fn indirect_light(surface: PbrSurface, ao: f32, n: vec3<f32>, v: vec3<f32>, ambient: vec3<f32>, strength: f32) -> vec3<f32> {
    let mip = pbr_reflection_mip(surface.roughness, reflection_levels());
    let env = srgb_to_linear_extended(sample_reflection_level(game_axes(reflect(-v, n)), mip).rgb) * strength;
    return pbr_indirect(surface, ao, saturate(dot(n, v)), ambient, env);
}

fn sample_reflection_level(dir: vec3<f32>, lod: f32) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleLevel(bindless_textures_cube[b.reflection_texture], bindless_samplers_filtering[b.reflection_sampler], dir, lod); }
    @else { return textureSampleLevel(reflection_texture, reflection_sampler, dir, lod); }
}
fn sample_emissive(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.emissive_texture], bindless_samplers_filtering[b.emissive_sampler], uv); }
    @else { return textureSample(emissive_texture, emissive_sampler, uv); }
}
fn sample_emotions_mask0(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.emotions_mask0_texture], bindless_samplers_filtering[b.emotions_mask0_sampler], uv); }
    @else { return textureSample(emotions_mask0_texture, emotions_mask0_sampler, uv); }
}
fn sample_emotions_mask1(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.emotions_mask1_texture], bindless_samplers_filtering[b.emotions_mask0_sampler], uv); }
    @else { return textureSample(emotions_mask1_texture, emotions_mask0_sampler, uv); }
}
fn sample_emotions_normal(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.emotions_normal_texture], bindless_samplers_filtering[b.emotions_mask0_sampler], uv); }
    @else { return textureSample(emotions_normal_texture, emotions_mask0_sampler, uv); }
}
fn sample_age_normal(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.age_normal_texture], bindless_samplers_filtering[b.emotions_mask0_sampler], uv); }
    @else { return textureSample(age_normal_texture, emotions_mask0_sampler, uv); }
}
fn sample_brow_stubble_bias(uv: vec2<f32>, bias: f32) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleBias(bindless_textures_2d[b.brow_stubble_texture], bindless_samplers_filtering[b.emotions_mask0_sampler], uv, bias); }
    @else { return textureSampleBias(brow_stubble_texture, emotions_mask0_sampler, uv, bias); }
}
fn sample_brow_stubble_normal(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.brow_stubble_normal_texture], bindless_samplers_filtering[b.emotions_mask0_sampler], uv); }
    @else { return textureSample(brow_stubble_normal_texture, emotions_mask0_sampler, uv); }
}
fn sample_gore_level(uvw: vec3<f32>, lod: f32) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSampleLevel(bindless_textures_3d[b.gore_texture], bindless_samplers_filtering[b.gore_sampler], uvw, lod); }
    @else { return textureSampleLevel(gore_texture, gore_sampler, uvw, lod); }
}
fn sample_remote_decal(uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) { let b = material_indices[g_slot]; return textureSample(bindless_textures_2d[b.remote_decal_texture], bindless_samplers_filtering[b.remote_decal_sampler], uv); }
    @else { return textureSample(remote_decal_texture, remote_decal_sampler, uv); }
}

fn character_slot() -> CharacterSlot {
    let slot = mat_light_slice_slot();
    @if(BINDLESS) {
        let buf = material_indices[g_slot].character_light_slices;
        if (slot >= arrayLength(&character_light_slices_array[buf].rows)) {
            return CharacterSlot();
        }
        return character_light_slices_array[buf].rows[slot];
    }
    @else {
        if (slot >= arrayLength(&character_light_slices)) {
            return CharacterSlot();
        }
        return character_light_slices[slot];
    }
}

fn character_light_slice() -> vec2<u32> {
    let raw = character_slot().light_slice.xy;
    @if(BINDLESS) {
        let buf = material_indices[g_slot].character_lights;
        let lights_len = arrayLength(&character_lights_array[buf].rows);
        if (raw.x >= lights_len) {
            return vec2<u32>(0u, 0u);
        }
        return vec2<u32>(raw.x, min(raw.y, lights_len - raw.x));
    }
    @else {
        let lights_len = arrayLength(&character_lights);
        if (raw.x >= lights_len) {
            return vec2<u32>(0u, 0u);
        }
        return vec2<u32>(raw.x, min(raw.y, lights_len - raw.x));
    }
}

// Characters, armor, faces, eyes, and hair receive real-time sun shadows on direct sunlight
// in Paragon real-time shadow mode (`sun_shadow_replaces_baked()`); in vanilla shadow mode
// (`PARAGON_SHADOWS=0`), character shaders do not sample shadow maps.
fn character_sun_shadow(p: vec3<f32>, geometric: vec3<f32>, to_light: vec3<f32>) -> f32 {
    if (!sun_shadow_replaces_baked()) {
        return 1.0;
    }
    return sun_shadow_biased(p, geometric, to_light);
}

// n^T M n, with the rows of the red, green and blue matrices in that order, in baked root-irradiance units.
// The final row is added directly, matching the original homogeneous normal (n.w == 1).
fn probe_authored(n: vec4<f32>) -> vec3<f32> {
    let m = character_slot().irradiance;
    let red = n.x * m[0] + n.y * m[1] + n.z * m[2] + m[3];
    let green = n.x * m[4] + n.y * m[5] + n.z * m[6] + m[7];
    let blue = n.x * m[8] + n.y * m[9] + n.z * m[10] + m[11];
    return vec3<f32>(dot(red, n), dot(green, n), dot(blue, n));
}

// The creature's gore on this mesh (`gore::tag`): x the body's depth, y the face's, 0 for none.
fn gore_depths(in: VertexOutput) -> vec2<f32> {
    return unpack2x16unorm(get_tag(in.instance_index));
}

// The model-space x and y of the vertex (`creature/gore.rs`: the second UV set of a figure's mesh), the game's v0.xy.
fn model_xy(in: VertexOutput) -> vec2<f32> {
    @if(VERTEX_UVS_B && !VERTEX_UVS_B_COMPRESSED)
    {
        return in.uv_b;
    }
    @if(!VERTEX_UVS_B || VERTEX_UVS_B_COMPRESSED)
    {
        return vec2<f32>(1.0);
    }
}

// The factor the lit colour is multiplied by (rgb) and wet-blood coverage in w:
// (1, 1, 1, 0) where the mesh has no gore, else the map's dark made blood plus wetness = 1 - t.
fn gore_factor(in: VertexOutput, face: bool, weapon: bool) -> vec4<f32> {
    let depths = gore_depths(in);
    let z = select(depths.x, depths.y, face);
    // The baked stand-ins (variant 2) are no family of the listings'.
    let variant = mat_variant();
    if (z <= 0.0 || (variant.x > 1.5 && variant.x < 2.5)) {
        return vec4<f32>(1.0, 1.0, 1.0, 0.0);
    }
    var uv = in.uv;
    if (face) {
        // Face0.psh and Face2.psh: the UV as it is.
    } else if (weapon) {
        uv = in.uv * 2.0;
    } else {
        // `cmp -v7.zyyz`, `lrp`: mirrored in u where the model-space x is not above 0, in v where the y is not.
        let xy = model_xy(in);
        let u = select(in.uv.x, 1.0 - in.uv.x, xy.x <= 0.0);
        let v = select(in.uv.y, 1.0 - in.uv.y, xy.y <= 0.0);
        uv = vec2<f32>(u, v) * 2.0;
    }
    // At level 0 (the map has no mips), which keeps the read out of the uniformity analysis: the tag is per instance.
    let t = sample_gore_level(vec3<f32>(uv, z), 0.0).x;
    let rgb = srgb_to_linear_extended(vec3<f32>(0.56, 0.09, 0.0) + t * vec3<f32>(0.44, 0.91, 1.0));
    return vec4<f32>(rgb, saturate(1.0 - t));
}

fn smooth3(x: f32) -> f32 {
    return x * x * (3.0 - 2.0 * x);
}

// Face0.psh's lights (DAOElgaraShaders listings, face0.psh.asm lines 160-330 for the three point
// lights and the sun alike), in the game's gamma space. For a light of direction `l` (to it),
// colour and fall-off `att` (cos^2 of a quarter turn over its reach; 1 for the sun):
// (Face1.vsh's TEXCOORD.z is read here from face1.vsh.asm lines 213-237, by this port's own reading, not
// by elgara-agent's: |P - c231.xyz| less c235.z = 0.08, mad_sat by -c236.x = -16.667 and c236.y = 1.)
// - a self-shadow about the head bone: k = clamp(5 sat(L.u + 0.5), 0.2, 1) with u from the head
//   to the point, weighted by Face1.vsh's TEXCOORD.z (sat of 1 - (|P - head| - 0.08) / 0.06): the
//   shadow is 1 + z (k - 1), so under the chin and on the neck, facing away from the light, 0.2;
// - a wrapped diffuse: N.L + sat(0.5 S (smoothstep(sat((N.L + s) / (1 + s))) - smoothstep(sat
//   (N.L)))) with g_vScatterData (S, s), only where N.L is above 0;
// - the highlight: Beckmann(N.H) x the diffuse alpha (the specular strength, less the facial
//   hair's) x shadow, plus a rim, (1 - V.H)^4 x g_fRimPower x its view factor; times N.L.
// smpBeckmann (s15) is the install's beckmann.dds (0.25 PH^0.2 by N.H across and the roughness m
// down; elgara-agent), bound in the noise slot and read as stored. STAND-IN: the head bone's axis (Face1.vsh's TEXCOORD.w, the rim's pseudo-normal) is the
// vertical, not the bone's z column.
fn face_light(
    p: vec3<f32>, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, att: f32,
    strength: f32, rim_view: f32, m: f32,
) -> Lit {
    var out: Lit;
    out.diffuse = vec3<f32>(0.0);
    out.specular = vec3<f32>(0.0);
    let n_dot_l = dot(n, l);
    if (n_dot_l <= -0.32) {
        return out;
    }
    var shadow = 1.0;
    let head = character_slot().head;
    if (head.w > 0.0) {
        let from_head = p - head.xyz;
        let z = saturate((length(from_head) - 0.08) * -16.666666 + 1.0);
        let k = clamp(5.0 * saturate(dot(l, normalize(from_head)) + 0.5), 0.2, 1.0);
        shadow = 1.0 + z * (k - 1.0);
    }
    let sc = mat_scatter();
    let s = sc.w;
    let skin_sss = dao_skin_subsurface(n_dot_l, s);
    if (n_dot_l <= 0.0) {
        out.diffuse = att * shadow * skin_sss * colour;
        return out;
    }
    let t = saturate((n_dot_l + s) / (1.0 + s));
    let scatter = smooth3(t) - smooth3(saturate(n_dot_l));
    let wrapped = n_dot_l + saturate(0.5 * scatter * sc.xyz) + skin_sss;
    out.diffuse = att * shadow * wrapped * colour;
    let h = normalize(v + l);
    let nh = clamp(dot(n, h), 0.001, 1.0);
    let beckmann = sample_noise_level(vec2<f32>(nh, m), 0.0).r;
    let fresnel = pow(1.0 - saturate(dot(v, h)), 4.0) * mat_face().x;
    out.specular = att * n_dot_l * (beckmann * strength * shadow + rim_view * fresnel) * colour;
    return out;
}

struct SplitLit {
    diffuse_authored: vec3<f32>,
    specular_authored: vec3<f32>,
    diffuse_linear: vec3<f32>,
    specular_linear: vec3<f32>,
};

fn face_lit(
    p: vec3<f32>, n: vec3<f32>, geometric: vec3<f32>, v: vec3<f32>, to_eye: vec3<f32>,
    strength: f32, m: f32, pixel: vec2<f32>,
) -> SplitLit {
    // The rim's view factor: sat(1.5 - distance to the eye) x max(sat(w), 0.01), w from the head
    // axis (the vertical here): pow(sat(1 - V.radial), 1.5).
    var radial_view = 0.0;
    let head = character_slot().head;
    if (head.w > 0.0) {
        let from_head = p - head.xyz;
        let radial = normalize(from_head - dot(from_head, vec3<f32>(0.0, 1.0, 0.0)) * vec3<f32>(0.0, 1.0, 0.0));
        radial_view = pow(saturate(1.0 - dot(v, radial)), 1.5);
    }
    let rim_view = max(radial_view, 0.01) * saturate(1.5 - length(to_eye));
    var total: SplitLit;
    total.diffuse_authored = vec3<f32>(0.0);
    total.specular_authored = vec3<f32>(0.0);
    total.diffuse_linear = vec3<f32>(0.0);
    total.specular_linear = vec3<f32>(0.0);
    let light_slice = character_light_slice();
    for (var i = 0u; i < light_slice.y; i++) {
        let light = load_character_light(light_slice.x + i);
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - p;
        let dist_sq = dot(to_light, to_light);
        if (reach <= 0.0 || dist_sq >= reach * reach) {
            continue;
        }
        let d = max(sqrt(dist_sq), 0.001);
        let l = to_light / d;
        var pt_sh = 1.0;
        if (dot(n, l) > -0.32) {
            pt_sh = point_light_shadow_at(p, geometric, light.pos_reach.xyz, pixel);
        }
        let f = lamp_falloff_dist(d, reach) * pt_sh;
        if (light.color.w >= 0.5) {
            let lit = face_light(p, n, v, l, light.color.rgb, f, strength, rim_view, m);
            total.diffuse_linear += lit.diffuse;
            total.specular_linear += lit.specular;
        } else {
            let lit = face_light(p, n, v, l, light.color.rgb, f, strength, rim_view, m);
            total.diffuse_authored += lit.diffuse;
            total.specular_authored += lit.specular;
        }
    }
    let sun_dir = mat_sun_direction();
    if (sun_dir.w > 0.0 && load_scene_fog(mat_fog_scene().x).params.w <= 0.5) {
        let l = -sun_dir.xyz;
        let lit = face_light(p, n, v, l, mat_sun_color().rgb, 1.0, strength, rim_view, m);
        var sun_sh = 1.0;
        if (dot(n, l) > -0.32) {
            sun_sh = character_sun_shadow(p, geometric, sun_shadow_to_light());
        }
        total.diffuse_authored += lit.diffuse * sun_sh;
        total.specular_authored += lit.specular * sun_sh;
    }
    return total;
}

// The rise of mml_vFalloffParams's rim: smoothstep of one less N.V from one less `width`.
fn rim(edge: f32, width: f32) -> f32 {
    let s = saturate((edge - (1.0 - width)) / width);
    return s * s * (3.0 - 2.0 * s);
}

// HairAlpha.mat's hair cards, Hair0.vsh and Hair0.psh (from the same listings, hair0.psh.asm):
// the packed texture's red shifts the strand's direction along the normal (x 0.4 - 0.2), its green
// chooses between the tint's colours, its blue is the card's cover and its alpha the highlight's
// mask. Each light gives a wrapped diffuse (N.L x 0.75 + 0.25) and two highlights along the strand,
// sin(T', H) to the 8 x y and to the z of mml_vHairParameters, the first white times its x, the
// second in the tint's specular colours; the ambient is the probe's and the area's, as Char1's but
// with no rim. The colours: C2 x green + C4 x noise + C6 x (1 - green) for the diffuse, C3, C5, C7
// the same for the second highlight; the noise is the tint noise texture at the coordinates times
// w.
fn hair(in: VertexOutput) -> vec4<f32> {
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;
    let v = normalize(to_eye);
    let n = normalize(in.world_normal);
    let packed = sample_decal(in.uv);
    // The strand's way: the mesh's tangent (a card's author-given direction), shifted along the
    // normal; where a mesh gives none, a way across the normal (no NaN into the colour).
    let given = in.world_tangent.xyz;
    let across = normalize(cross(n, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9)));
    let tangent = select(across, normalize(given), dot(given, given) > 1e-8);
    let shifted = n * (packed.r * 0.4 - 0.2) + tangent;
    let strand = select(tangent, normalize(shifted), dot(shifted, shifted) > 1e-8);
    var diffuse_authored = vec3<f32>(0.0);
    var first_authored = vec3<f32>(0.0);
    var second_authored = vec3<f32>(0.0);
    var diffuse_linear = vec3<f32>(0.0);
    var first_linear = vec3<f32>(0.0);
    var second_linear = vec3<f32>(0.0);
    let hair_p = mat_hair();
    let light_slice = character_light_slice();
    for (var i = 0u; i < light_slice.y; i++) {
        let light = load_character_light(light_slice.x + i);
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - p;
        let dist_sq = dot(to_light, to_light);
        if (reach <= 0.0 || dist_sq >= reach * reach) {
            continue;
        }
        let d = max(sqrt(dist_sq), 0.001);
        let l = to_light / d;
        let fall = lamp_falloff_dist(d, reach) * point_light_shadow_at(p, n, light.pos_reach.xyz, in.position.xy);
        let along = dot(strand, normalize(v + l));
        let s = sqrt(max(1.0 - along * along, 1e-6));
        let wrap = fall * max(dot(n, l) * 0.75 + 0.25, 0.0);
        let hi1 = fall * pow(s, 8.0 * hair_p.y);
        let hi2 = fall * pow(s, hair_p.z);
        if (light.color.w >= 0.5) {
            diffuse_linear += wrap * light.color.rgb;
            first_linear += hi1 * light.color.rgb;
            second_linear += hi2 * light.color.rgb;
        } else {
            let colour = light.color.rgb;
            diffuse_authored += wrap * colour;
            first_authored += hi1 * colour;
            second_authored += hi2 * colour;
        }
    }
    let sun_dir = mat_sun_direction();
    if (sun_dir.w > 0.0 && load_scene_fog(mat_fog_scene().x).params.w <= 0.5) {
        let l = -sun_dir.xyz;
        let colour = mat_sun_color().rgb;
        let along = dot(strand, normalize(v + l));
        let s = sqrt(max(1.0 - along * along, 1e-6));
        let sun_sh = character_sun_shadow(p, n, sun_shadow_to_light());
        diffuse_authored += max(dot(n, l) * 0.75 + 0.25, 0.0) * colour * sun_sh;
        first_authored += pow(s, 8.0 * hair_p.y) * colour * sun_sh;
        second_authored += pow(s, hair_p.z) * colour * sun_sh;
    }
    let g = vec4<f32>(n.x, -n.z, n.y, 1.0);
    let tm = mat_tint_mask();
    let noise = sample_noise(in.uv * hair_p.w).r;
    let green = packed.g;
    // Tint colours, packed alpha, and primary highlight strength are authored in Î³=2.2 space.
    // Sum authored diffuse and specular before the single working-linear decode (matching DX9 Hair0.psh and Ch1).
    let diffuse_of_authored = max(
        tm[2].rgb * green + tm[4].rgb * noise + tm[6].rgb * (1.0 - green),
        vec3<f32>(0.0),
    );
    let highlight_of_authored = max(
        tm[3].rgb * green + tm[5].rgb * noise + tm[7].rgb * (1.0 - green),
        vec3<f32>(0.0),
    );
    let authored_diffuse = max(diffuse_authored + probe_authored(g) + mat_ambient().rgb, vec3<f32>(0.0)) * diffuse_of_authored;
    let authored_specular = packed.a * (max(first_authored, vec3<f32>(0.0)) * hair_p.x + max(second_authored, vec3<f32>(0.0)) * highlight_of_authored);
    var colour = srgb_to_linear_extended(authored_diffuse + authored_specular);
    if (any(diffuse_linear != vec3<f32>(0.0)) || any(first_linear != vec3<f32>(0.0)) || any(second_linear != vec3<f32>(0.0))) {
        let specular = srgb_to_linear_extended(vec3<f32>(packed.a, hair_p.x, 0.0));
        colour = max(
            colour
                + diffuse_linear * srgb_to_linear_extended(diffuse_of_authored)
                + specular.x * (first_linear * specular.y + second_linear * srgb_to_linear_extended(highlight_of_authored)),
            vec3<f32>(0.0),
        );
    }
    if load_scene_fog(mat_fog_scene().x).params.w > 0.5 {
        figure_fill = diffuse_authored + probe_authored(g) + mat_ambient().rgb;
        colour = srgb_to_linear_extended(diffuse_of_authored);
    }
    colour = tint_divide(colour, mat_tint_factors());
    colour = remote(colour, n, v, in.uv * 0.5);
    colour = apply_scene_fog(colour, to_eye, load_scene_fog(mat_fog_scene().x));
    // The cover (oC0.w): the packed texture's blue times mml_fOpacityMultiplier (Hair0.vsh's COLOR.w).
    return character_output(colour, packed.b * mat_misc().x);
}

// Outputs working-linear HDR normally, or authored Î³=2.2 when blending in the composite pass
// (`VFX_AUTHORED`, used by `FadeoutGeometry` / `FadeoutGeometry2` so faded characters like Stealth
// blend identically to vanilla DX9).
// Keep the authored figure lamps and the probe/rim fill separate from
// traced sun and dynamic lamps. Alpha is available only on opaque HDR draws.
var<private> figure_receiver: f32;
var<private> figure_fill: vec3<f32>;
fn character_output(colour: vec3<f32>, alpha: f32) -> vec4<f32> {
    @if(VFX_AUTHORED) {
        return vec4<f32>(linear_to_srgb_extended(colour), saturate(alpha));
    }
    @else {
        @if(NO_DISCARD) {
            @if(!ALPHA_TO_COVERAGE) {
                if load_scene_fog(mat_fog_scene().x).params.w < -1.5 && figure_receiver < 0. {
                    return vec4<f32>(colour,figure_receiver);
                }
            }
            if load_scene_fog(mat_fog_scene().x).params.w > 0.5 {
                let fill = srgb_to_linear_extended(max(figure_fill,vec3<f32>(0.)));
                return vec4<f32>(colour,-dot(fill,vec3<f32>(0.2126,0.7152,0.0722)));
            }
        }
        return vec4<f32>(colour, saturate(alpha));
    }
}

struct RemoteBlend {
    colour: vec3<f32>,
    weight: f32,
};

// The remote material's lerp (Ch1.psh's block under g_bShaderControlBooleans[4]; Eye0.psh's and Eyelash0.psh's are
// the same, by the vertex normal): the lit colour toward the decal times the tint by a fresnel weight times the decal's
// alpha (ch1armtnt.psh listing, shaders.erf, lines 253-263: `texld r3, v1, s11`, `mul r3.xyz, r3, c21`,
// `mul r0.y, r3.w, c22.x`). The decal is the model's (`mml_tRMPDecal`): White.dds in most, rock_body in Rock Armor's
// fxa_crt_pet_c.
fn remote_blend(n: vec3<f32>, v: vec3<f32>, uv: vec2<f32>) -> RemoteBlend {
    let rmp = character_slot().rmp;
    let rmp1 = rmp[1u];
    if (rmp1.x <= 0.0) {
        return RemoteBlend(vec3<f32>(0.0), 0.0);
    }
    let rmp0 = rmp[0u];
    let falloff = rmp1.y;
    let invert = rmp1.z;
    let x = saturate(abs(dot(n, v) / falloff) - invert);
    let decal = sample_remote_decal(uv);
    let w = abs((1.0 - invert) - x) * decal.a * rmp1.x * rmp0.w;
    return RemoteBlend(decal.rgb * rmp0.rgb, w);
}

fn remote(colour: vec3<f32>, n: vec3<f32>, v: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let blend = remote_blend(n, v, uv);
    if (blend.weight <= 0.0) {
        return colour;
    }
    // Match DX9 ch1armtnt.psh (`lrp r2, r0.x, r3, r1`) by interpolating in authored space;
    // lerping in linear space over-brightens dark folds/robes under wide-falloff overlays like Fade Shroud.
    return mix_toward_authored(colour, blend.colour, blend.weight);
}

fn remote_authored(colour_auth: vec3<f32>, n: vec3<f32>, v: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let blend = remote_blend(n, v, uv);
    if (blend.weight <= 0.0) {
        return colour_auth;
    }
    return mix(colour_auth, blend.colour, blend.weight);
}

// The probe's irradiance (Eye0.vsh's COLOR, as Char1.vsh's but with no rim raise) on the vertex's normal, in the
// game's space, plus the area's ambient (g_vLightParams[4]).
fn probe_ambient_authored(geometric: vec3<f32>) -> vec3<f32> {
    let g = vec4<f32>(geometric.x, -geometric.z, geometric.y, 1.0);
    return probe_authored(g) + mat_ambient().rgb;
}

// Eye.mat's Default semantic (variant 6): Eye0.vsh with Eye0.psh (DAOElgaraShaders listings, eye0.vsh.asm and
// eye0.psh.asm, read 2026-10-23), in the game's gamma space. Two normals from two maps: the iris's and sclera's
// (smpNormalMap, DXT5nm x in alpha, y in green) and the cornea's (smpCorneaNormalMap, bound in the specular mask's
// slot; eye0.psh:59-60 `mad r1.zw, r2.xywy` reads x in red, y in green).
// The diffuse: the figure's point lights (Eye0.psh originally used [0]/[1], [5]/[6], [7]/[8]),
// each cos^2 of a quarter turn over its reach by max(N.L, 0) with the iris's normal, and the sun the same, plus the
// probe's ambient; the colour: the diffuse texture lerped to the tint's C2, C4, C6 by the tint mask's channels
// times C0 (unclamped, `lrp_pp`). The highlight is white and needs no light: (N.V)^z x (1 - a) x w for the sclera
// and (N_cornea.V)^x x a x y for the cornea, mml_vEyeSpecularParameters (x, y, z, w) and a the diffuse's alpha,
// faded by Eye0.vsh's TEXCOORD0.z, 1 - min(|camera - P| / 4, 1)^4. No fog, no mml_vTintColor; the alpha is
// mml_fOpacityMultiplier (Eye0.vsh's COLOR.w).
fn eye(in: VertexOutput) -> vec4<f32> {
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;
    let v = normalize(to_eye);
    let geometric = normalize(in.world_normal);
    let t = normalize(in.world_tangent.xyz);
    let b = cross(geometric, t) * in.world_tangent.w;
    let nm = sample_normal(in.uv).ag * 2.0 - 1.0;
    let n = normalize(nm.x * t + nm.y * b + sqrt(max(1.0 - dot(nm, nm), 0.0)) * geometric);
    // eye0.psh:59-60 (`mad r1.zw, r2.xywy`): cornea normal stores X in red and Y in green (not DXT5nm .ag).
    let cm = sample_specular(in.uv).rg * 2.0 - 1.0;
    let cornea = normalize(cm.x * t + cm.y * b + sqrt(max(1.0 - dot(cm, cm), 0.0)) * geometric);

    var diffuse_authored = vec3<f32>(0.0);
    var diffuse_linear = vec3<f32>(0.0);
    let light_slice = character_light_slice();
    for (var i = 0u; i < light_slice.y; i++) {
        let light = load_character_light(light_slice.x + i);
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - p;
        let dist_sq = dot(to_light, to_light);
        if (reach <= 0.0 || dist_sq >= reach * reach) {
            continue;
        }
        let d = max(sqrt(dist_sq), 0.001);
        let ndotl = dot(n, to_light / d);
        if (ndotl <= 0.0) {
            continue;
        }
        let f = lamp_falloff_dist(d, reach) * point_light_shadow_at(p, geometric, light.pos_reach.xyz, in.position.xy);
        let weight = f * ndotl;
        if (light.color.w >= 0.5) {
            diffuse_linear += weight * light.color.rgb;
        } else {
            diffuse_authored += weight * light.color.rgb;
        }
    }
    let sun_dir = mat_sun_direction();
    if (sun_dir.w > 0.0 && load_scene_fog(mat_fog_scene().x).params.w <= 0.5) {
        let l = -sun_dir.xyz;
        let ndotl = max(dot(n, l), 0.0);
        var sun_sh = 1.0;
        if (ndotl > 0.0) {
            sun_sh = character_sun_shadow(p, geometric, sun_shadow_to_light());
        }
        diffuse_authored += ndotl * mat_sun_color().rgb * sun_sh;
    }

    let decal = sample_decal(in.uv);
    let decal_srgb = decal.rgb;
    let tm = mat_tint_mask();
    let w = sample_tint(in.uv).rgb * tm[0].rgb;
    let iris = tm[2].rgb * w.r + tm[4].rgb * w.g + tm[6].rgb * w.b;
    let albedo_authored = max(mix(decal_srgb, iris, w.r + w.g + w.b), vec3<f32>(0.0));

    let e = mat_eye();
    let near = min(length(to_eye) * 0.25, 1.0);
    let fade = 1.0 - near * near * near * near;
    let sclera = pow(max(dot(n, v), 0.0), e.z) * (1.0 - decal.a) * e.w;
    let shine = pow(max(dot(cornea, v), 0.0), e.x) * decal.a * e.y;
    let authored_diffuse = max(diffuse_authored + probe_ambient_authored(geometric), vec3<f32>(0.0)) * albedo_authored;
    let authored_specular = vec3<f32>((sclera + shine) * fade);
    var colour = srgb_to_linear_extended(authored_diffuse + authored_specular);
    if (any(diffuse_linear != vec3<f32>(0.0))) {
        colour = max(colour + diffuse_linear * srgb_to_linear_extended(albedo_authored), vec3<f32>(0.0));
    }
    if load_scene_fog(mat_fog_scene().x).params.w > 0.5 {
        figure_fill = diffuse_authored + probe_ambient_authored(geometric);
        colour = srgb_to_linear_extended(albedo_authored);
    }
    figure_receiver = hybrid_alpha(n,8u);
    return character_output(remote(colour, geometric, v, in.uv), mat_misc().x);
}

// Eye.mat's Eyelash semantic (variant 7): Eye0.vsh with Eyelash0.psh (eyelash0.psh.asm, read 2026-10-23): the diffuse
// read a mip and a half sharper (`texldb` at -2.5) times the probe's ambient alone, no light, no highlight, no fog; the
// alpha the diffuse's times mml_fOpacityMultiplier. EyelashPnch.sta blends it (source alpha, one less it), keeps what is
// over 20 of 255 (DS_ALPHAREF 20, CMP_GREATER: the alpha test), writes depth and culls nothing.
fn eyelash(in: VertexOutput) -> vec4<f32> {
    let decal = sample_decal_bias(in.uv, -2.5);
    let alpha = decal.a * mat_misc().x;
    var out_alpha = saturate(alpha);
    @if(ALPHA_TO_COVERAGE) {
        let fw = fwidth(alpha);
        let at = mat_alpha_test();
        if (alpha_test_is_greater(at)) {
            out_alpha = sharpen_cutout_alpha_fw(alpha, at.y, fw);
            if (out_alpha <= 0.0) {
                discard;
            }
        } else if (alpha_test_discard(alpha, at)) {
            discard;
        } else {
            out_alpha = 1.0;
        }
    }
    @else {
        @if(!NO_DISCARD) {
            if (alpha_test_discard(alpha, mat_alpha_test())) {
                discard;
            }
        }
    }
    let geometric = normalize(in.world_normal);
    let v = normalize(view.world_position - in.world_position.xyz);
    // Eyelash0.psh applies the remote material lerp to unlit decal.rgb in authored space before multiplying by probe ambient.
    let base_authored = max(remote_authored(decal.rgb, geometric, v, in.uv), vec3<f32>(0.0));
    let amb_authored = max(probe_ambient_authored(geometric), vec3<f32>(0.0));
    figure_fill = amb_authored;
    return character_output(srgb_to_linear_extended(select(base_authored * amb_authored, base_authored, load_scene_fog(mat_fog_scene().x).params.w > 0.5)), out_alpha);
}

// HairAlpha.mat's LOD2 and LOD3 semantics (variant 8): Hair2.vsh with Hair2.psh (hair2.vsh.asm, hair2.psh.asm, read
// 2026-10-23), drawn in one pass by Character.sta (opaque: no blending, no alpha test, depth written; "the low-LOD hair
// only renders the opaque bits", the .mat says), where Hair0's are four. No highlight: the figure's point lights,
// each cos^2 of a quarter turn over its reach by max(N.L x 0.75 + 0.25, 0), and
// the sun the same with no fall-off, plus Hair2.vsh's COLOR (the probe's irradiance and g_vLightParams[4], no rim
// raise), times the colour Hair0 takes: C2 x green + C4 x noise + C6 x (1 - green) of the packed texture and the tint
// noise at the coordinates times mml_vHairParameters.w. Then the remote material, the tint's divide and the fog; the
// alpha (the packed texture's blue times mml_fOpacityMultiplier) is written and not used.
fn hair2(in: VertexOutput) -> vec4<f32> {
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;
    let v = normalize(to_eye);
    let n = normalize(in.world_normal);
    let packed = sample_decal(in.uv);
    var lit_authored = vec3<f32>(0.0);
    var lit_linear = vec3<f32>(0.0);
    let light_slice = character_light_slice();
    for (var i = 0u; i < light_slice.y; i++) {
        let light = load_character_light(light_slice.x + i);
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - p;
        let dist_sq = dot(to_light, to_light);
        if (reach <= 0.0 || dist_sq >= reach * reach) {
            continue;
        }
        let d = max(sqrt(dist_sq), 0.001);
        let wrap = dot(n, to_light / d) * 0.75 + 0.25;
        if (wrap <= 0.0) {
            continue;
        }
        let f = lamp_falloff_dist(d, reach) * point_light_shadow_at(p, n, light.pos_reach.xyz, in.position.xy);
        let weight = f * wrap;
        if (light.color.w >= 0.5) {
            lit_linear += weight * light.color.rgb;
        } else {
            lit_authored += weight * light.color.rgb;
        }
    }
    let sun_dir = mat_sun_direction();
    if (sun_dir.w > 0.0 && load_scene_fog(mat_fog_scene().x).params.w <= 0.5) {
        let sun_sh = character_sun_shadow(p, n, sun_shadow_to_light());
        lit_authored += max(dot(n, -sun_dir.xyz) * 0.75 + 0.25, 0.0) * mat_sun_color().rgb * sun_sh;
    }
    let tm = mat_tint_mask();
    let noise = sample_noise(in.uv * mat_hair().w).r;
    let green = packed.g;
    let colour_of_authored = max(
        tm[2].rgb * green + tm[4].rgb * noise + tm[6].rgb * (1.0 - green),
        vec3<f32>(0.0),
    );
    // Hair2 has diffuse and ambient lighting only.
    let authored_diffuse = max(lit_authored + probe_ambient_authored(n), vec3<f32>(0.0)) * colour_of_authored;
    var colour = srgb_to_linear_extended(authored_diffuse);
    if (any(lit_linear != vec3<f32>(0.0))) {
        colour = max(colour + lit_linear * srgb_to_linear_extended(colour_of_authored), vec3<f32>(0.0));
    }
    if load_scene_fog(mat_fog_scene().x).params.w > 0.5 {
        figure_fill = lit_authored + probe_ambient_authored(n);
        colour = srgb_to_linear_extended(colour_of_authored);
    }
    colour = tint_divide(colour, mat_tint_factors());
    colour = remote(colour, n, v, in.uv * 0.5);
    colour = apply_scene_fog(colour, to_eye, load_scene_fog(mat_fog_scene().x));
    return character_output(colour, packed.b * mat_misc().x);
}

// Transfer the palette's change from the native atlas to the authored reflectance.
// A soft limit in stops keeps a dark source texel or an HDR palette entry from overpowering the bake.
@if(DAO_PBR)
fn transfer_palette(baked: vec3<f32>, original: vec3<f32>, tinted: vec3<f32>) -> vec3<f32> {
    let source = srgb_to_linear_extended(max(original, vec3<f32>(0.0)));
    let dyed = srgb_to_linear_extended(max(tinted, vec3<f32>(0.0)));
    let stops = log2((dyed + 0.04) / (source + 0.04));
    return baked * exp2(stops / (1.0 + abs(stops) * 0.5));
}

@if(DAO_PBR)
struct CharacterPbrSurface {
    surface: PbrSurface,
    palette_diffuse: vec3<f32>,
    palette_highlight: vec3<f32>,
    metal_tint: f32,
}

@if(DAO_PBR)
fn pbr_surface(
    base_color: vec3<f32>, native_base: vec3<f32>, native_highlight: vec3<f32>, orm: vec3<f32>,
    tint_sample: vec4<f32>, heraldry: vec4<f32>, palette_weight: f32,
) -> CharacterPbrSurface {
    let weapon = mat_family().z > 0.5;
    let cloth = mat_variant().x > 8.5 && mat_variant().x < 9.5;
    let lerped_tint = (mat_variant().x > 4.5 && mat_variant().x < 5.5) || cloth;
    let armour_tint = mat_variant().x < 0.5;
    let authored_weapon_heraldry = weapon && lerped_tint && !cloth && palette_weight > 0.0;
    let baked = srgb_to_linear_extended(base_color);
    var albedo = baked;
    var metal_color = baked;
    var palette_diffuse = vec3<f32>(0.0);
    var palette_highlight = vec3<f32>(0.0);
    var metal_tint = 0.0;
    if (armour_tint || lerped_tint) {
        let tm = mat_tint_mask();
        let w = tint_sample * tm[0];
        let tint = vec4<f32>(w.rgb, select(0.0, w.a, lerped_tint));
        let tint_weight = dot(tint, vec4<f32>(1.0));
        let palette = tm[2].rgb * tint.r + tm[4].rgb * tint.g + tm[6].rgb * tint.b + tm[8].rgb * tint.a;
        let skin = mix(vec3<f32>(1.0), tm[8].rgb, select(0.0, w.a, armour_tint));
        let dyed_srgb = mix(native_base * skin, palette, tint_weight);
        palette_diffuse = srgb_to_linear_extended(max(dyed_srgb, vec3<f32>(0.0)));
        albedo = transfer_palette(baked, native_base, dyed_srgb);
        if (palette_weight > 0.0) {
            let dyed_bake = mix(base_color * skin, palette, tint_weight);
            albedo = mix(albedo, srgb_to_linear_extended(max(dyed_bake, vec3<f32>(0.0))), palette_weight);
        }

        let s = tint_sample * tm[1];
        let highlight_weights = vec4<f32>(s.rgb, select(0.0, s.a, lerped_tint));
        let highlights = tm[3].rgb * highlight_weights.r + tm[5].rgb * highlight_weights.g
            + tm[7].rgb * highlight_weights.b + tm[9].rgb * highlight_weights.a;
        let highlight_weight = dot(highlight_weights, vec4<f32>(1.0));
        let dyed_highlight = mix(native_highlight, highlights, highlight_weight);
        palette_highlight = srgb_to_linear_extended(max(dyed_highlight, vec3<f32>(0.0)));
        if (cloth) {
            // Cloth's dyes and heraldry composite in authored color space, including the fourth tint channel.
            let dyed_bake = mix(base_color, palette, tint_weight);
            albedo = srgb_to_linear_extended(max(mix(heraldry.rgb, dyed_bake, heraldry.a), vec3<f32>(0.0)));
            palette_diffuse = srgb_to_linear_extended(max(mix(heraldry.rgb, dyed_srgb, heraldry.a), vec3<f32>(0.0)));
            palette_highlight = srgb_to_linear_extended(max(dyed_highlight * heraldry.a, vec3<f32>(0.0)));
        }
        if (authored_weapon_heraldry) {
            // Apply the printed crest to the native reflection floor as well
            // as the PBR diffuse. Opaque paint covers the metal highlights.
            palette_diffuse = srgb_to_linear_extended(max(mix(heraldry.rgb, dyed_srgb, heraldry.a), vec3<f32>(0.0)));
            palette_highlight = srgb_to_linear_extended(max(dyed_highlight * heraldry.a, vec3<f32>(0.0)));
        }
        metal_color = transfer_palette(baked, native_highlight, dyed_highlight);
        metal_tint = saturate(2.0 * max(tint_weight, highlight_weight));
    }
    albedo = clamp(albedo, vec3<f32>(0.0), vec3<f32>(1.0));
    metal_color = clamp(metal_color, vec3<f32>(0.0), vec3<f32>(1.0));
    var metallic = orm.b;
    if (weapon) {
        // Heraldry covers both the underlying color and the exposed metal.
        albedo = mix(srgb_to_linear_extended(heraldry.rgb), albedo, heraldry.a);
        metallic *= heraldry.a;
    }
    let crest_reflectance = select(1.0, heraldry.a, authored_weapon_heraldry);
    return CharacterPbrSurface(
        PbrSurface(albedo * (1.0 - metallic), mix(vec3<f32>(0.04), metal_color, metallic) * crest_reflectance, clamp(orm.g, 0.12, 1.0)),
        palette_diffuse,
        palette_highlight,
        metal_tint * metallic,
    );
}

// The simulated sheet has no UV-aligned vertex tangents. Reconstruct its local frame from the deformed surface.
@if(DAO_PBR)
fn cloth_surface_normal(position: vec3<f32>, uv: vec2<f32>, geometric: vec3<f32>, detail: vec3<f32>) -> vec3<f32> {
    let px = dpdx(position);
    let py = dpdy(position);
    let ux = dpdx(uv);
    let uy = dpdy(uv);
    let determinant = ux.x * uy.y - ux.y * uy.x;
    let along_u = (px * uy.y - py * ux.y) * sign(determinant);
    let along_v = (py * ux.x - px * uy.x) * sign(determinant);
    let projected = along_u - geometric * dot(geometric, along_u);
    if (abs(determinant) < 1e-12 || dot(projected, projected) < 1e-16) {
        return geometric;
    }
    let tangent = normalize(projected);
    let cross_axis = cross(geometric, tangent);
    let bitangent = select(-cross_axis, cross_axis, dot(cross_axis, along_v) >= 0.0);
    return normalize(geometric * detail.z + tangent * detail.x + bitangent * detail.y);
}

@if(DAO_PBR)
struct EquipmentLight {
    specular: vec3<f32>,
    coat: vec3<f32>,
}

// Keep the wax lobe separate so the clearcoat attenuates the underlying hide once.
@if(DAO_PBR)
fn add_equipment_light(
    sum: EquipmentLight, surface: PbrSurface, coat: f32, n: vec3<f32>, v: vec3<f32>,
    l: vec3<f32>, incident: vec3<f32>,
) -> EquipmentLight {
    var result = EquipmentLight(sum.specular + pbr_specular(n, v, l, incident, surface), sum.coat);
    if (coat > 0.0) {
        let wax = PbrSurface(vec3<f32>(0.0), vec3<f32>(0.04), 0.29 + surface.roughness * 0.35);
        result.coat += pbr_specular(n, v, l, incident, wax);
    }
    return result;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    @if(BINDLESS) {
        g_slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
        g_mat = material_indices[g_slot].material;
    }
    let variant = mat_variant();
    let misc = mat_misc();
    let family = mat_family();
    if (variant.x > 7.5 && variant.x < 8.5) {
        return hair2(in);
    }
    if (variant.x > 5.5 && variant.x < 6.5) {
        return eye(in);
    }
    if (variant.x > 6.5 && variant.x < 7.5) {
        return eyelash(in);
    }
    if (variant.x > 2.5 && variant.x < 3.5) {
        // HairAlpha.mat's Default semantic draws a card in four passes, each under its own state, each a draw of the
        // mesh: pass 1 (Hair0_Pass1.psh) writes only depth where the cover passes HairAlphaPass1.sta's test (DS_ALPHAREF
        // 255, CMP_GREATEREQUAL: the cover as written in eight bits, all of it), pass 2 the colour where the depth is
        // equal to that (CMP_EQUAL), and passes 3 and 4 blend the rest by the cover (source alpha, one less it), the
        // back faces and then the front. The tests are the states', here and in the pipeline.
        let cover = sample_decal(in.uv).b * misc.x;
        @if(!NO_DISCARD) {
            if (alpha_test_discard(cover, mat_alpha_test())) {
                discard;
            }
        }
        return hair(in);
    }
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p; // TEXCOORD4.xyz, the camera less the place
    let v = normalize(to_eye);
    let geometric = normalize(in.world_normal);

    // The normal map: x in alpha, y in green, z made up to length 1; x along the tangent, y along
    // the binormal.
    let t = normalize(in.world_tangent.xyz);
    let b = cross(geometric, t) * in.world_tangent.w;
    let cloth = variant.x > 8.5 && variant.x < 9.5;
    var nm = sample_normal(in.uv);
    let specular_sample = sample_specular(in.uv);
    let source_decal = sample_decal(in.uv);
    var mask = specular_sample;
    var decal = source_decal;
    @if(DAO_PBR)
    let pbr_enabled = family.w > 0.5;
    @if(DAO_PBR)
    var use_pbr = pbr_enabled;
    @if(DAO_PBR)
    var pbr_tint = vec4<f32>(0.0);
    @if(DAO_PBR)
    let orm = specular_sample.rgb;
    @if(DAO_PBR)
    let authored_mask = family.w > 1.5;
    @if(DAO_PBR)
    let uses_palette = cloth || variant.x < 0.5 || (variant.x > 4.5 && variant.x < 5.5);
    @if(DAO_PBR)
    let native_floor = authored_mask && variant.x > 0.5 && variant.x < 1.5;
    @if(DAO_PBR)
    var native_base = source_decal;
    @if(DAO_PBR)
    var material_mask = vec3<f32>(0.0);
    @if(DAO_PBR)
    var coat = 0.0;
    @if(DAO_PBR) {
        if (pbr_enabled) {
            pbr_tint = sample_tint(in.uv);
        }
        nm = pbr_normal_texel(nm, misc.w);
        // The specular slot holds ORM on upgraded materials. Keep the native highlight
        // separate for exposed skin, palette matching, and the original probe mip.
        let native_alpha = pbr_enabled && variant.z > 0.5;
        if (pbr_enabled && (uses_palette || native_floor)) {
            if (!native_alpha) {
                native_base = sample_emotions_mask1(in.uv);
            }
            mask = sample_emotions_mask0(in.uv);
        }
        if (native_alpha) {
            let base = sample_emotions_mask1(in.uv);
            decal = vec4<f32>(base.rgb, source_decal.a);
        }
        if (authored_mask) {
            let weights = sample_age_normal(in.uv);
            material_mask = weights.rgb;
            // ArmourSkinTint masks store uncoated coverage in A. Existing RGB masks read as fully uncoated.
            coat = select(0.0, 1.0 - weights.a, variant.x < 0.5);
        }
        if (pbr_enabled && variant.x < 0.5) {
            let skin_normal = sample_emotions_normal(in.uv);
            // Some armour tint atlases use alpha over cloth as well as skin.
            let skin_coverage = select(pbr_tint.a, material_mask.r, authored_mask);
            if (skin_coverage >= 0.5) {
                use_pbr = false;
                nm = skin_normal;
                decal = native_base;
            }
        }
    }
    var raw = nm.ag;
    // Face0.psh (variant 4; face0.psh.asm lines 103-116), before the pair is widened to -1 to 1: the face's own
    // lerped to the age normal map by min(mask0 . age[3] + mask1 . age[4] + age[5].w, 1) (mml_fAgeBlendWeight); the
    // emotions' normal map, less a half, added by the emotion weights against the two masks; the brow and stubble
    // normal map, less a half, added by the facial hair's weight: the brow and stubble texture (read a mip sharper,
    // `texldb` at -1) by g_vFacialHairWeights[0] where the second mask's colour covers (the brows), by [1] elsewhere.
    let face = variant.x > 3.5 && variant.x < 4.5;
    var mask0 = vec4<f32>(0.0);
    var mask1 = vec4<f32>(0.0);
    if (face) {
        mask0 = sample_emotions_mask0(in.uv);
        mask1 = sample_emotions_mask1(in.uv);
        let an = mat_age_normal();
        let aged = min(dot(mask0, an[0]) + dot(mask1, an[1]) + an[2].w, 1.0);
        raw = mix(raw, sample_age_normal(in.uv).ag, aged);
        let crease = sample_emotions_normal(in.uv).ag - vec2<f32>(0.5);
        let emotions = character_slot().emotions;
        raw += crease * (dot(mask0, emotions[0]) + dot(mask1, emotions[1]));
        let stubble = sample_brow_stubble_bias(in.uv, -1.0);
        let brows = saturate(dot(mask1.rgb, vec3<f32>(1.0)));
        let hair = saturate(mix(dot(stubble, mat_facial_hair(1u)), dot(stubble, mat_facial_hair(0u)), brows));
        let bristle = sample_brow_stubble_normal(in.uv).ag - vec2<f32>(0.5);
        raw += bristle * hair;
    }
    let normal = unpack_dx9_normal(vec4<f32>(0.0, raw.y, 0.0, raw.x));
    // Ch2 (ch2armtnt.psh.asm line 69, `nrm r1.xyz, v2`): the vertex's normal. Face2 (face2.psh.asm: `dp3 r2.w, v2, r5`)
    // takes it as it was interpolated.
    let lower = select(geometric, in.world_normal, face);
    var n = select(normalize(normal.z * geometric + normal.x * t + normal.y * b), lower, family.x > 0.5 || cloth);
    @if(DAO_PBR)
    var pbr: CharacterPbrSurface;
    @if(DAO_PBR) {
        let has_heraldry = cloth || (variant.x > 4.5 && variant.w > 0.5);
        var heraldry = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        if (has_heraldry && pbr_enabled) {
            heraldry = sample_noise(in.uv * vec2<f32>(1.0, 2.0));
        }
        if (cloth && pbr_enabled) {
            n = cloth_surface_normal(p, in.uv, geometric, normal);
        }
        if (use_pbr) {
            pbr = pbr_surface(decal.rgb, native_base.rgb, mask.rgb, orm, pbr_tint, heraldry, material_mask.g);
        }
    }
    @if(DAO_PBR)
    let surface = pbr.surface;
    @if(DAO_PBR)
    var lights: EquipmentLight;
    // The mask selects a probe mip. Only direct lights see the screen-space AA filter.
    let authored_exponent = mask.a * 255.0 + 1.0;
    let direct_exponent = dao_calmed_exponent(authored_exponent, n);

    var diffuse_authored = vec3<f32>(0.0);
    var specular_authored = vec3<f32>(0.0);
    var diffuse_linear = vec3<f32>(0.0);
    var specular_linear = vec3<f32>(0.0);
    let light_slice = character_light_slice();
    for (var i = 0u; i < light_slice.y; i++) {
        let light = load_character_light(light_slice.x + i);
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - p;
        let dist_sq = dot(to_light, to_light);
        if (reach <= 0.0 || dist_sq >= reach * reach) {
            continue;
        }
        let d = max(sqrt(dist_sq), 0.001);
        let l = to_light / d;
        if (dot(n, l) < 0.0) {
            continue;
        }
        let fall = lamp_falloff_dist(d, reach) * point_light_shadow_at(p, geometric, light.pos_reach.xyz, in.position.xy);
        @if(DAO_PBR) {
            if (use_pbr) {
                lights = add_equipment_light(lights, surface, coat, n, v, l, pbr_incident(light.color.rgb, light.color.w >= 0.5) * fall);
            }
        }
        if (light.color.w >= 0.5) {
            let lit = dao_specular_light_linear(n, v, l, light.color.rgb, direct_exponent);
            diffuse_linear += fall * lit.diffuse;
            specular_linear += fall * lit.specular;
        } else {
            let lit = blinn_phong_light(n, v, l, light.color.rgb, direct_exponent);
            diffuse_authored += fall * lit.diffuse;
            specular_authored += fall * lit.specular;
        }
    }
    let sun_dir = mat_sun_direction();
    if (sun_dir.w > 0.0 && load_scene_fog(mat_fog_scene().x).params.w <= 0.5) {
        let l = -sun_dir.xyz;
        let lit = blinn_phong_light(n, v, l, mat_sun_color().rgb, direct_exponent);
        var sun_sh = 1.0;
        if (dot(n, l) > 0.0) {
            sun_sh = character_sun_shadow(p, geometric, sun_shadow_to_light());
        }
        @if(DAO_PBR) {
            if (use_pbr) {
                lights = add_equipment_light(lights, surface, coat, n, v, l, pbr_incident(mat_sun_color().rgb, false) * sun_sh);
            }
        }
        diffuse_authored += lit.diffuse * sun_sh;
        specular_authored += lit.specular * sun_sh;
    }

    // Char1.vsh's ambient, on the vertex's normal (the geometric one, here per pixel), in the
    // game's space: Bevy's (x, y, z) is the game's (x, -z, y).
    let edge = 1.0 - dot(geometric, v);
    let g = vec4<f32>(geometric.x, -geometric.z, geometric.y, 1.0);
    let probe = probe_authored(g);
    let char_relief_raw = dao_relief_factor(n, geometric, vec3<f32>(0.0), false);
    let char_relief = select(char_relief_raw, mix(1.0, char_relief_raw, 0.5), face);
    let fo = mat_falloff();
    let split_blend = load_scene_fog(mat_fog_scene().x).params.z;
    let raise = rim(edge, fo.x) * fo.y * split_blend;
    let ambient_authored = probe * (1.0 + raise) * authored_relief(char_relief) + mat_ambient().rgb;
    let falloff = rim(edge, fo.z) * fo.w;

    // A baked colour (a face's, a hair card's) cut out where its alpha is under a half.
    var a2c_cov = 1.0;
    @if(ALPHA_TO_COVERAGE) {
        let decal_fw = fwidth(decal.a);
        if (variant.y > 0.5) {
            a2c_cov = sharpen_cutout_alpha_fw(decal.a, 0.5, decal_fw);
            if (a2c_cov <= 0.0) {
                discard;
            }
        }
    }
    @else {
        @if(!NO_DISCARD) {
            if (variant.y > 0.5 && decal.a < 0.5) {
                discard;
            }
        }
    }
    let decal_srgb = decal.rgb;
    let mask_srgb = mask.rgb;
    var albedo_authored = decal_srgb;
    var highlight_authored = mask_srgb;
    var skip_tint = false;
    @if(DAO_PBR) {
        skip_tint = use_pbr;
    }
    if (skip_tint) {
        // pbr_surface has composited the tints over the authored maps.
    } else if (variant.x < 0.5) {
        // Ch1ArmTnt: composite authored sRGB albedo & tint colours (including .tnt values > 1.0 scaled by w^2),
        // keeping the scalar tint weights and highlight in the same domain as the DX9 lighting.
        let tm = mat_tint_mask();
        let tint = sample_tint(in.uv);
        let w = tint * tm[0];                                   // r6
        let skin = (tm[8].rgb - vec3<f32>(1.0)) * w.a + vec3<f32>(1.0);
        let skinned = decal_srgb * skin;                        // r9
        let tinted = tm[2].rgb * w.r + tm[4].rgb * w.g + tm[6].rgb * w.b;
        albedo_authored = max(
            skinned + (w.r + w.g + w.b) * (tinted - skinned),
            vec3<f32>(0.0),
        );
        let s = tint.rgb * tm[1].rgb;                           // r5
        let tinted_highlight = tm[3].rgb * s.r + tm[5].rgb * s.g + tm[7].rgb * s.b;
        highlight_authored = max(
            mix(mask_srgb, tinted_highlight, s.r + s.g + s.b),
            vec3<f32>(0.0),
        );
    } else if (variant.x > 9.5) {
        // Ch1MulTnt.psh (variant 10; ch1multnt.psh from the install, read against ch1notnt.psh and ch1.psh): the skin and
        // the three tinted colours of Ch1ArmTnt, but multiplied on the texture, decal x skin x ((tinted - 1) x (w.r + w.g
        // + w.b) + 1), and Ch1's highlight over all four channels.
        let tm = mat_tint_mask();
        let tint = sample_tint(in.uv);
        let w = tint * tm[0];
        let skin = (tm[8].rgb - vec3<f32>(1.0)) * w.a + vec3<f32>(1.0);
        let tinted = tm[2].rgb * w.r + tm[4].rgb * w.g + tm[6].rgb * w.b;
        albedo_authored = max(
            decal_srgb * skin * ((tinted - vec3<f32>(1.0)) * (w.r + w.g + w.b) + vec3<f32>(1.0)),
            vec3<f32>(0.0),
        );
        let s = tint * tm[1];
        let tinted_highlight = tm[3].rgb * s.r + tm[5].rgb * s.g + tm[7].rgb * s.b + tm[9].rgb * s.a;
        highlight_authored = max(
            mix(mask_srgb, tinted_highlight, s.r + s.g + s.b + s.a),
            vec3<f32>(0.0),
        );
    } else if (variant.x > 4.5) {
        // Ch1 (LerpedTint, and Cloth1.psh's, the same lines; ch1.psh.asm lines 219-232): the mask's alpha is a fourth tint like the others (C8, C9),
        // its colour put in the texture's place by the four channels' sum rather than multiplying it as
        // Ch1ArmTnt's skin does: the helmets' and weapons' metal (DAOLib dev/CHARACTERS.md, "Skin on a body part").
        let tm = mat_tint_mask();
        let tint = sample_tint(in.uv);
        let w = tint * tm[0];                                   // r6
        let tinted = tm[2].rgb * w.r + tm[4].rgb * w.g + tm[6].rgb * w.b + tm[8].rgb * w.a;
        var colour_srgb = mix(decal_srgb, tinted, w.r + w.g + w.b + w.a);
        let s = tint * tm[1];                                   // r5
        let tinted_highlight = tm[3].rgb * s.r + tm[5].rgb * s.g + tm[7].rgb * s.b + tm[9].rgb * s.a;
        var highlight_srgb = mix(mask_srgb, tinted_highlight, s.r + s.g + s.b + s.a);
        if (cloth || variant.w > 0.5) {
            // Cloth1.psh and Weapon1.psh (variant.w, whose other users, the ch1em shaders, bind Default_Black with alpha
            // 1, which changes nothing): the heraldry map (s6) at the UV times (1, 2) under the colour, its alpha scaling
            // the highlight (weapon1.psh.asm, `mul r1.xy, c31.zxzw, v1`: c31 is 2, -1, 1, 255).
            let heraldry = sample_noise(in.uv * vec2<f32>(1.0, 2.0));
            colour_srgb = mix(heraldry.rgb, colour_srgb, heraldry.a);
            highlight_srgb = highlight_srgb * heraldry.a;
        }
        albedo_authored = max(colour_srgb, vec3<f32>(0.0));
        highlight_authored = max(highlight_srgb, vec3<f32>(0.0));
    }

    // The room probe's cube, by the reflection of the eye about the normal in the level's axes (z
    // up; Bevy's (x, y, z) is the game's (x, -z, y)), at a picture as rough as the highlight is
    // broad: (1 - exponent / 255) x 9 (Ch1ArmTnt's texldl), times mml_fSpecularReflectionMult.
    let n_game = game_axes(n);
    let v_game = game_axes(v);
    let r_game = 2.0 * dot(n_game, v_game) * n_game - v_game;
    let lod = (1.0 - authored_exponent / 255.0) * 9.0;
    let reflection_authored = sample_reflection_level(r_game, lod).rgb * misc.y * dao_env_fresnel_boost(n, v, authored_exponent);
    // The `em` variants and Weapon1 (variant.w 1): smpEmissiveMask's rgb added as light in authored
    // space before the single working-linear transfer (ch1emnotnt, weapon1.psh.asm: `mad r3, r3, r7, r5`).
    var emissive_authored = vec3<f32>(0.0);
    if (variant.w > 0.5) {
        emissive_authored = sample_emissive(in.uv).rgb;
    }

    let gore = gore_factor(in, face, family.z > 0.5);
    var colour: vec3<f32>;
    figure_fill = ambient_authored + diffuse_authored;
    var active_irradiance = vec3<f32>(0.0);
    var pbr_shaded = false;
    @if(DAO_PBR) {
        if (use_pbr) {
            pbr_shaded = true;
            active_irradiance = max(srgb_to_linear_extended(ambient_authored + diffuse_authored) + diffuse_linear, vec3<f32>(0.0));
            let authored_floor_weight = select(0.0, material_mask.b, native_floor || uses_palette);
            let broad_floor_weight = max(0.84 * pbr.metal_tint, authored_floor_weight);
            let ambient = srgb_to_linear_extended(probe * authored_relief(char_relief) + mat_ambient().rgb);
            // The game's own light sum, less its ambient part, which the baked AO shades. The green mask keeps the native
            // weight of the ambient for the replacement palettes, which were authored for it.
            let ambient_irradiance = srgb_to_linear_extended(ambient_authored);
            let direct_irradiance = active_irradiance - ambient_irradiance;
            let diffuse = (direct_irradiance + ambient_irradiance * orm.r * material_mask.g) * surface.diffuse;
            let pbr_ambient = ambient * (1.0 - material_mask.g);
            // NoTint can damp GGX on painted cloth without losing the native highlight or the authored diffuse.
            // ArmourSkinTint uses the same mask channel for its native skin path.
            let specular_weight = select(1.0, 1.0 - material_mask.r, native_floor || (cloth && authored_mask));
            let direct_highlight = lights.specular * specular_weight;
            let indirect = indirect_light(surface, orm.r, n, v, pbr_ambient, specular_weight);
            let broad_light = max(diffuse + indirect, vec3<f32>(0.0));
            colour = broad_light + direct_highlight;
            if (broad_floor_weight > 0.0) {
                // Keep the native material's broad value where the prefiltered probe is too dark.
                // Direct highlights can still come from the authored GGX finish.
                let native_specular = srgb_to_linear_extended(specular_authored * 3.0 + reflection_authored) + specular_linear * 1.5;
                var native_diffuse_color = pbr.palette_diffuse;
                var native_highlight_color = pbr.palette_highlight;
                if (native_floor) {
                    native_diffuse_color = srgb_to_linear_extended(native_base.rgb);
                    native_highlight_color = srgb_to_linear_extended(mask.rgb);
                }
                let native = active_irradiance * native_diffuse_color + native_specular * native_highlight_color * falloff;
                let delta = max(native - direct_highlight, vec3<f32>(0.0)) - broad_light;
                colour += max(delta, vec3<f32>(0.0)) * broad_floor_weight;
                // An author can match the tier's broad color on a particular dyed region as well as its light level.
                // Direct GGX glints still come from the new finish.
                colour += min(delta, vec3<f32>(0.0)) * (material_mask.g * saturate(2.0 * pbr.metal_tint));
            }
            if (coat > 0.0) {
                let fresnel = 0.04 + 0.96 * pow(1.0 - saturate(dot(n, v)), 5.0);
                let transmission = 1.0 - coat * fresnel;
                // Near the authored highlight's exposure (3x before gamma conversion): nine times the game's light, of which
                // `pbr_incident` gives pi times.
                // Use the sharper outer reflection for intact wax, including at grazing angles.
                let glossy = PbrSurface(vec3<f32>(0.0), vec3<f32>(0.04), max(0.13, surface.roughness * 0.6));
                let reflected = indirect_light(glossy, orm.r, n, v, vec3<f32>(0.0), 1.0);
                colour = colour * transmission * transmission + coat * (9.0 / PI * lights.coat + reflected);
            }
            colour += srgb_to_linear_extended(emissive_authored);
        }
    }
    if (pbr_shaded) {
        // Shaded above under DAO_PBR.
    } else if (face) {
        // Face0.psh: the baked diffuse's alpha is the highlight's strength (convert.rs).
        // The roughness (lines 154-163): each emotion mask's channel and the tint mask's red (the lips) give their
        // region's g_vSpecularExponents, and what none covers the last: sat(e0 . m0 + e1 . m1 + red e2.x +
        // (1 - sat(red + m0 . 1 + m1 . 1)) e2.y).
        // Face0.psh / Face2.psh multiply face specular by `lerp(1, mml_vTintMaskColours[9], tintMask.a)`
        // and sum diffuse, highlight, and emissive in authored space before the framebuffer transfer.
        let tint_sample = sample_tint(in.uv);
        let red = tint_sample.r;
        let skin_spec = mix(vec3<f32>(1.0), mat_tint_mask()[9].rgb, tint_sample.a);
        let se = mat_specular_exponents();
        let rest = 1.0 - saturate(red + dot(mask0, vec4<f32>(1.0)) + dot(mask1, vec4<f32>(1.0)));
        let roughness = saturate(dot(mask0, se[0]) + dot(mask1, se[1]) + red * se[2].x + rest * se[2].y);
        let f = face_lit(p, n, geometric, v, to_eye, decal.a * mat_face().y, roughness, in.position.xy);
        figure_fill = ambient_authored + f.diffuse_authored;
        let face_authored_diffuse = max(ambient_authored + f.diffuse_authored, vec3<f32>(0.0)) * albedo_authored;
        let face_authored_specular = max(f.specular_authored * skin_spec, vec3<f32>(0.0));
        colour = srgb_to_linear_extended(face_authored_diffuse + face_authored_specular + emissive_authored);
        if (any(f.diffuse_linear != vec3<f32>(0.0))) {
            colour = max(colour + f.diffuse_linear * srgb_to_linear_extended(albedo_authored), vec3<f32>(0.0));
        }
        if (any(f.specular_linear != vec3<f32>(0.0))) {
            colour = max(colour + f.specular_linear * srgb_to_linear_extended(skin_spec), vec3<f32>(0.0));
        }
        if (gore.w > 0.01) {
            active_irradiance = max(srgb_to_linear_extended(ambient_authored + f.diffuse_authored) + f.diffuse_linear, vec3<f32>(0.0));
        }
    } else {
        // Ch1ArmTnt / Ch1 / Ch1NoTnt / Ch1Em / Weapon1 add diffuse, masked highlight, and emissive
        // in authored space before the single working-linear transfer.
        let authored_diffuse = max(ambient_authored + diffuse_authored, vec3<f32>(0.0)) * albedo_authored;
        let authored_specular = (3.0 * specular_authored + reflection_authored) * highlight_authored * falloff;
        colour = srgb_to_linear_extended(authored_diffuse + authored_specular + emissive_authored);
        if (any(diffuse_linear != vec3<f32>(0.0))) {
            colour = max(colour + diffuse_linear * srgb_to_linear_extended(albedo_authored), vec3<f32>(0.0));
        }
        if (any(specular_linear != vec3<f32>(0.0))) {
            let falloff_linear = srgb_to_linear_extended(vec3<f32>(falloff)).x;
            colour = max(colour + specular_linear * 1.5 * srgb_to_linear_extended(highlight_authored) * falloff_linear, vec3<f32>(0.0));
        }
        if (gore.w > 0.01) {
            active_irradiance = max(srgb_to_linear_extended(ambient_authored + diffuse_authored) + diffuse_linear, vec3<f32>(0.0));
        }
    }

    if load_scene_fog(mat_fog_scene().x).params.w < -1.5 {
        var profile = native_profile(highlight_authored,direct_exponent);
        @if(DAO_PBR) {
            if use_pbr { profile = hybrid_profile(surface.roughness,1.,orm.b); }
        }
        if cloth { profile = 15u; }
        if face { profile = 16u; }
        if gore.w>0.5 { profile = 8u; }
        figure_receiver = hybrid_alpha(n,profile);
        let config=u32(max(0.,-load_scene_fog(mat_fog_scene().x).params.w-2.));
        let inspect=(config>>4u)&15u;
        if inspect==9u {return vec4<f32>(srgb_to_linear_extended(ambient_authored),-1.);}
        if inspect==4u {return vec4<f32>(srgb_to_linear_extended(emissive_authored),-1.);}
        if inspect==3u {return vec4<f32>(0.,0.,0.,-1.);}
        if ((config>>8u)&256u)!=0u {
            colour=max(vec3<f32>(0.),colour-srgb_to_linear_extended(ambient_authored*albedo_authored));
        }
    }

    // Gore (see the head): the lit colour times the blood's factor, plus wet clearcoat sheen, before the remote material.
    if load_scene_fog(mat_fog_scene().x).params.w > 0.5 {
        colour = srgb_to_linear_extended(albedo_authored) + srgb_to_linear_extended(emissive_authored);
        active_irradiance = vec3<f32>(0.);
    }
    colour *= gore.rgb;
    colour += dao_gore_wet_sheen(gore.w, n, v, reflection_authored, active_irradiance);

    // The remote material (Ch1.psh's block under g_bShaderControlBooleans[4], lib-agent-2's ghost-remote note from
    // ch1.asm lines 245-262): Cloth1.psh has no remote material block; Face0.psh / Face2.psh sample at 0.5 * uv.
    if (!cloth) {
        let rmp_uv = select(in.uv, in.uv * 0.5, face);
        colour = remote(colour, n, v, rmp_uv);
    }

    colour = tint_divide(colour, mat_tint_factors());
    let lab_code=u32(max(0.,-load_scene_fog(mat_fog_scene().x).params.w-2.));
    if (lab_code&15u)>=8u && variant.z<=0.5 {
        // Reserve bit 14 of the half-float payload for animated receivers.
        // Keep the native BRDF profile, including metal armour and leather.
        if figure_receiver<0. && figure_receiver> -1. {
            figure_receiver=-unpack2x16float(pack2x16float(vec2<f32>(-figure_receiver,0.)) | 16384u).x;
        }
        colour=srgb_to_linear_extended(albedo_authored)*gore.rgb;
        if ((lab_code>>8u)&8u)==0u && length(emissive_authored)>0.15 {
            colour=srgb_to_linear_extended(emissive_authored);
            figure_receiver=-2.;
        }
    } else {colour = apply_scene_fog(colour, to_eye, load_scene_fog(mat_fog_scene().x));}
    // Ch1Alph's alpha: the decal's times the opacity; the state (Character_alpha.sta) blends it and tests it, GREATEREQUAL 8.
    @if(ALPHA_TO_COVERAGE) {
        let alpha = decal.a * misc.x;
        let alpha_fw = fwidth(alpha);
        var cov = a2c_cov;
        if (variant.z > 0.5) {
            let at = mat_alpha_test();
            if (alpha_test_is_greater(at)) {
                cov = min(cov, sharpen_cutout_alpha_fw(alpha, at.y, alpha_fw));
            } else if (alpha_test_discard(alpha, at)) {
                discard;
            }
        }
        if (cov <= 0.0) {
            discard;
        }
        return character_output(colour, cov);
    }
    @else {
        if (variant.z > 0.5) {
            let alpha = decal.a * misc.x;
            @if(!NO_DISCARD) {
                if (alpha_test_discard(alpha, mat_alpha_test())) { discard; }
            }
            return character_output(colour, alpha);
        }
        return character_output(colour, misc.x);
    }
}
