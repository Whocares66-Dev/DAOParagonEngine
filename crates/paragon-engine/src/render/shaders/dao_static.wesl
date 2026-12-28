// Graphics detail 1 and 0 (Static.mat's Default semantic, Prop.mat's, by `SelectTechnique` 0x005073C0; listings of the
// install's shaders.erf made by tools/shader_hlsl.py's fxc /dumpbin, read 2026-11-03):
//  - model 1, Static1_Fast.psh (detail 1, Default only): Static1.psh with the three lamps' and the dynamic light's
//    highlights left out (their diffuse stays), and each shadow map read once (dao_shadow.wesl's `single`).
//  - model 2, the SM2_ shaders (detail 0): the normal is the vertex normal, no normal map, no shadow; the diffuse is
//    the first lamp's and the sun's half-lambert squared, min((0.5 N.L + 0.5)^2, 1), the lamp by cos^2 of its reach as
//    before; the lightmap's alpha counts them; the highlight is the room probe's cube alone (read with a bias of
//    8.49435 - log2(power) where SM3 gives the level), times the mask, the rim and 1.5. SM2_Static1_Relief.psh is
//    SM2_Static1.psh instruction for instruction. Default and Punch are SM2_Static3.psh and SM2_Static3_Alpha.psh at
//    this level, whose lighting is SM2_Static3.vsh's (the half-lambert, one lamp), done per pixel as Static3's is.
//
// Every variant evaluates its full light slice from the shared scene buffers.
//
// Also, from the same listings of the game's own: Static1_Relief.psh and .vsh (static.mat's
// "LOD1Relief": the uv is walked through smpReliefMap before anything is read, six steps of a
// ray down the height map, the walk fading out between 2 and 9 m from the eye), Prop1_Punch.psh
// (Prop1 with Static1_Punch's texkill) and Static3.psh and .vsh ("LOD3", the far meshes:
// lightmap plus the two lamps' and the sun's diffuse, which the game works out at the vertices and
// this works out per pixel on the interpolated normal, times the diffuse texture; no normal map,
// no highlight).
//
// The game's level shader, Static1.psh (static.mat's "Default" semantic), and its variants
// Static1_Alpha.psh and Static1_Punch.psh (the same, but their alpha: the diffuse texture's times
// mml_fOpacityMultiplier, blended, or tested at 0.3 by a texkill) and Black.psh, and the props'
// Prop1.psh and PropAlpha1.psh (prop.mat): Static1 without a lightmap, the lamps and sun counted
// whole, an emissive mask added, and for ambient the room probe's irradiance (Prop1.vsh: three
// 4x4 matrices, g_mLightParams, each n^T M n of the normal (x, y, z, 1) in the game's space) plus
// the area's ambient colour; ported from the
// listing elgara-agent's tools/shader_hlsl.py made of the game's own (DAOElgaraShaders,
// build/scratch/fog/static1.psh.hlsl and static1.vsh.txt, read 2026-10-17). Its registers,
// where it reads them, are named beside each line.
//
// The game works in gamma space: its textures are sampled as stored and its sum goes to the
// screen as it is. So every texture here is bound without sRGB decoding, the sum is the game's,
// and the colour is written as it is, into the vanilla camera's 8-bit gamma target (frame_space.rs).
//
// Fog is the game's (mml_vFogParams, read with elgara-agent's notes): a surface keeps
// max(exp(-(I d)^2), 1 - cap) of its own colour and takes the rest of the fog's, d its distance
// from the eye (Static1.vsh's TEXCOORD7, exp2 of -d^2 I^2 log2(e), at most 1).
//
// The dynamic light in [9] and [11] (g_bShaderControlBooleans[0], an effect's light: vfx.rs) is lit
// as the lamps are, its diffuse added to the ambient and its highlight to theirs, outside the
// lightmap's and the shadow's weighting (Static1.psh's r3 and r4).
//
// The sun's shadow maps (smpShadowPartition1 and 2) are read as the game reads them (dao_shadow.wesl),
// drawn from the figures alone and fitted to them as the game's are (shadow.rs). Not yet: the depth for depth of field (oC1).

import paragon_engine::render::shaders::dao_common::{hybrid_alpha, native_profile, hybrid_profile, game_axes, HEIGHT_DEPTH, PbrSurface, pbr_incident, pbr_specular, pbr_indirect, pbr_reflection_mip, pbr_reflection_share, pbr_normal_texel, metallic_roughness, dao_specular_light_authored, dao_specular_light_linear, dao_env_fresnel_boost, dao_enhanced_relief, dao_bicubic_lightmap_taps, dao_sample_lightmap, dao_sample_lightmap_grad, apply_scene_fog, mix_toward_authored, SceneFog, SceneLight, DynamicLights, lamp_falloff_dist, rim_falloff, authored_or_linear_output, alpha_test_discard, alpha_test_is_greater, sharpen_cutout_alpha_fw, unpack_dx9_normal, tint_divide, half_lambert_squared, dao_relief_factor, dao_calmed_exponent, srgb_to_linear_extended, authored_relief};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions::get_tag;
import bevy_pbr::render::mesh_view_bindings::{view, lights};
import paragon_engine::render::shaders::dao_shadow::{REALTIME_LIGHTMAP_DARKEN, sun_shadow_biased_fallback_at, sun_shadow_replaces_baked, sun_shadow_to_light, point_light_shadow_at};
@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d, bindless_textures_cube};
@if(BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

struct DaoStatic {
    ambient: vec4<f32>,               // g_vLightParams[4]: the area's ambient colour
    sun_direction: vec4<f32>,         // g_vLightParams[2], the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,             // g_vLightParams[3]
    tint: vec4<f32>,                  // mml_vTintColor
    falloff: vec4<f32>,               // mml_vFalloffParams
    // x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult, z PBR mask active, w the PBR normal layout (g_vCameraPosition.w, how
    // far the dynamic shadow darkens the lightmap, is the scene fog row's params.z)
    misc: vec4<f32>,
    // x: which of the game's shaders: 0 Static1, 1 Static1_Alpha, 2 Static1_Punch, 3 Black,
    // 4 Prop1, 5 PropAlpha1, 6 Prop1_Punch, 7 Static1_Relief, 8 Static3, 9 Static3_Alpha; y: mml_fReliefAspect,
    // or below 0 for a surface with an authored height map, which says how it lies itself (authored_height);
    // z: the model, 0 the SM3 listings, 1 Static1_Fast.psh, 2 the SM2 shaders; w PBR mode (0 off, 1 baked, 2 native diffuse)
    variant: vec4<f32>,
    fog_scene: vec4<u32>, // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    // The pass state's alpha test (ALPHATESTENABLE, ALPHAFUNC, ALPHAREF): x the function's code (26 never, 27 less,
    // 28 equal, 29 less or equal, 30 greater, 31 not equal, 32 greater or equal, 33 always), y the reference over 255,
    // z 1 where there is a test.
    alpha_test: vec4<f32>,
    tint_factors: vec4<f32>,          // precomputed tint_divide factors from `tint`
};

// Per-draw data, addressed by the mesh's tag.
struct StaticInstance {
    lightmap_offset_scale: vec4<f32>, // mml_vLightmapOffsetAndScale: u and v offset, u and v scale
    // The probe's irradiance, rows of the red, then green, then blue matrix (g_mLightParams).
    irradiance: array<vec4<f32>, 12>,
    light_slice: vec4<u32>, // offset, count, moving Object selector, moving Object static count
    tint_factors: vec4<f32>, // precomputed tint_divide factors for per-instance glow RGB + darkness alpha
};

@if(BINDLESS) {
struct DaoStaticBindings {
    material: u32,           // 0
    decal_texture: u32,      // 1
    decal_sampler: u32,      // 2
    lightmap_texture: u32,   // 3
    lightmap_sampler: u32,   // 4
    normal_texture: u32,     // 5
    normal_sampler: u32,     // 6
    specular_texture: u32,   // 7
    specular_sampler: u32,   // 8
    emissive_texture: u32,   // 9
    emissive_sampler: u32,   // 10
    reflection_texture: u32, // 11
    reflection_sampler: u32, // 12
    relief_texture: u32,     // 13
    relief_sampler: u32,     // 14
    instances: u32,          // 15
    scene_lights: u32,       // 16
    light_indices: u32,      // 17
    dynamic_lights: u32,     // 18
    scene_fog: u32,          // 19
    pbr_mask_texture: u32,   // 20
};

struct StaticInstancesBuffer {
    rows: array<StaticInstance>,
};

struct SceneLightsBuffer {
    rows: array<SceneLight>,
};

struct LightIndicesBuffer {
    rows: array<u32>,
};

struct SceneFogBuffer {
    rows: array<SceneFog>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage> material_indices: array<DaoStaticBindings>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<storage> material_array: array<DaoStatic>;
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var<storage, read> instances_array: binding_array<StaticInstancesBuffer>;
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var<storage, read> scene_lights_array: binding_array<SceneLightsBuffer>;
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var<storage, read> light_indices_array: binding_array<LightIndicesBuffer>;
@group(constants::MATERIAL_BIND_GROUP) @binding(18) var<storage, read> dynamic_lights_array: binding_array<DynamicLights>;
@group(constants::MATERIAL_BIND_GROUP) @binding(19) var<storage, read> scene_fog_array: binding_array<SceneFogBuffer>;
}
@else {
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material_uniform: DaoStatic;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var lightmap_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var lightmap_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var normal_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var specular_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var specular_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var emissive_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var emissive_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var reflection_texture: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var relief_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var relief_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var<storage, read> instances: array<StaticInstance>;
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var<storage, read> scene_lights: array<SceneLight>;
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var<storage, read> light_indices: array<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(18) var<storage, read> dynamic_lights: DynamicLights;
@group(constants::MATERIAL_BIND_GROUP) @binding(19) var<storage, read> scene_fog: array<SceneFog>;
@group(constants::MATERIAL_BIND_GROUP) @binding(20) var pbr_mask_texture: texture_2d<f32>;
}

fn load_material(slot: u32) -> DaoStatic {
    @if(BINDLESS) {
        return material_array[material_indices[slot].material];
    }
    @else {
        return material_uniform;
    }
}

fn load_scene_fog(slot: u32, fog_idx: u32) -> SceneFog {
    @if(BINDLESS) {
        return scene_fog_array[material_indices[slot].scene_fog].rows[fog_idx];
    }
    @else {
        return scene_fog[fog_idx];
    }
}

fn instances_len(slot: u32) -> u32 {
    @if(BINDLESS) {
        return arrayLength(&instances_array[material_indices[slot].instances].rows);
    }
    @else {
        return arrayLength(&instances);
    }
}

fn instance_light_slice(slot: u32, idx: u32) -> vec4<u32> {
    @if(BINDLESS) {
        return instances_array[material_indices[slot].instances].rows[idx].light_slice;
    }
    @else {
        return instances[idx].light_slice;
    }
}

fn instance_lightmap_offset_scale(slot: u32, idx: u32) -> vec4<f32> {
    @if(BINDLESS) {
        return instances_array[material_indices[slot].instances].rows[idx].lightmap_offset_scale;
    }
    @else {
        return instances[idx].lightmap_offset_scale;
    }
}

fn instance_tint_factors(slot: u32, idx: u32) -> vec4<f32> {
    @if(BINDLESS) {
        return instances_array[material_indices[slot].instances].rows[idx].tint_factors;
    }
    @else {
        return instances[idx].tint_factors;
    }
}

fn dynamic_lights_count(slot: u32) -> u32 {
    @if(BINDLESS) {
        return dynamic_lights_array[material_indices[slot].dynamic_lights].count.x;
    }
    @else {
        return dynamic_lights.count.x;
    }
}

fn dynamic_lights_len(slot: u32) -> u32 {
    @if(BINDLESS) {
        return arrayLength(&dynamic_lights_array[material_indices[slot].dynamic_lights].lights);
    }
    @else {
        return arrayLength(&dynamic_lights.lights);
    }
}

fn load_dynamic_light(slot: u32, at: u32) -> SceneLight {
    @if(BINDLESS) {
        return dynamic_lights_array[material_indices[slot].dynamic_lights].lights[at];
    }
    @else {
        return dynamic_lights.lights[at];
    }
}

fn sample_decal_bias(slot: u32, uv: vec2<f32>, bias: f32) -> vec4<f32> {
    // Match the depth pass on cutouts. Do not stack the full FSR bias
    // with the original half-mip sharpening on opaque surfaces.
    let total_bias = bias;
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleBias(bindless_textures_2d[b.decal_texture], bindless_samplers_filtering[b.decal_sampler], uv, total_bias);
    }
    @else {
        return textureSampleBias(decal_texture, decal_sampler, uv, total_bias);
    }
}

fn sample_lightmap(slot: u32, uv: vec2<f32>, offset_scale: vec4<f32>) -> vec4<f32> {
    @if(BINDLESS) {
        // Sample `bindless_textures_2d[...]` directly rather than passing a `binding_array`
        // element into `dao_sample_lightmap`: Naga 30's SPIR-V backend emits a mismatched
        // `OpFunctionCall` argument type for runtime-indexed descriptor arrays
        // (`VUID-VkShaderModuleCreateInfo-pCode-08737`).
        @if(ENHANCED_RELIEF) {
            return sample_lightmap_grad(slot, uv, dpdx(uv), dpdy(uv), offset_scale);
        }
        @else {
            let b = material_indices[slot];
            return textureSample(
                bindless_textures_2d[b.lightmap_texture],
                bindless_samplers_filtering[b.lightmap_sampler],
                uv,
            );
        }
    }
    @else {
        return dao_sample_lightmap(lightmap_texture, lightmap_sampler, uv, offset_scale);
    }
}

fn sample_lightmap_grad(slot: u32, uv: vec2<f32>, ddx_lm: vec2<f32>, ddy_lm: vec2<f32>, offset_scale: vec4<f32>) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        @if(ENHANCED_RELIEF) {
            let tex_size = vec2<f32>(textureDimensions(bindless_textures_2d[b.lightmap_texture]));
            let taps = dao_bicubic_lightmap_taps(uv, tex_size, offset_scale);
            let s00 = textureSampleGrad(bindless_textures_2d[b.lightmap_texture], bindless_samplers_filtering[b.lightmap_sampler], vec2<f32>(taps.uv0.x, taps.uv0.y), ddx_lm, ddy_lm);
            let s10 = textureSampleGrad(bindless_textures_2d[b.lightmap_texture], bindless_samplers_filtering[b.lightmap_sampler], vec2<f32>(taps.uv1.x, taps.uv0.y), ddx_lm, ddy_lm);
            let s01 = textureSampleGrad(bindless_textures_2d[b.lightmap_texture], bindless_samplers_filtering[b.lightmap_sampler], vec2<f32>(taps.uv0.x, taps.uv1.y), ddx_lm, ddy_lm);
            let s11 = textureSampleGrad(bindless_textures_2d[b.lightmap_texture], bindless_samplers_filtering[b.lightmap_sampler], vec2<f32>(taps.uv1.x, taps.uv1.y), ddx_lm, ddy_lm);
            return mix(mix(s11, s01, taps.weight0.x), mix(s10, s00, taps.weight0.x), taps.weight0.y);
        }
        @else {
            return textureSampleGrad(
                bindless_textures_2d[b.lightmap_texture],
                bindless_samplers_filtering[b.lightmap_sampler],
                uv,
                ddx_lm,
                ddy_lm,
            );
        }
    }
    @else {
        return dao_sample_lightmap_grad(lightmap_texture, lightmap_sampler, uv, ddx_lm, ddy_lm, offset_scale);
    }
}

// Rebuild the RGB gradient at the receiver resolution. Use the original
// low frequencies as fill and reject depth/visibility edges in the atlas.
fn refine_chart(slot:u32,uv:vec2<f32>,dx:vec2<f32>,dy:vec2<f32>,rect:vec4<f32>,size:vec2<f32>,base:vec4<f32>) -> vec4<f32> {
    let span = abs(rect.zw)*size;
    let side = min(span.x,span.y);
    let footprint = max(length(dx*size),length(dy*size));
    let amount = (1.-smoothstep(32.,96.,side))*(1.-smoothstep(0.45,1.2,footprint));
    if amount<=0. || side<4. {return base;}
    let lo = min(rect.xy,rect.xy+rect.zw)+0.5/size;
    let hi = max(rect.xy,rect.xy+rect.zw)-0.5/size;
    if any(uv<lo) || any(uv>hi) {return base;}
    var mean = base.rgb;
    var count = 1.;
    for (var k=0; k<4; k++) {
        let step_uv = select(vec2<f32>(1.,0.),vec2<f32>(0.,1.),k>=2)*select(-1.,1.,k%2==0)/size;
        let other = sample_lightmap_grad(slot,clamp(uv+step_uv,lo,hi),dx,dy,rect);
        let weight = (1.-smoothstep(0.015,0.08,abs(other.a-base.a))) *
            (1.-smoothstep(0.12,0.32,length(other.rgb-base.rgb)));
        mean += other.rgb*weight;
        count += weight;
    }
    let y = vec3<f32>(0.2126,0.7152,0.0722);
    let contrast = dot(base.rgb-mean/count,y)/max(dot(base.rgb,y),0.04);
    return vec4<f32>(base.rgb*(1.+amount*clamp(0.55*contrast,-0.09,0.09)),base.a);
}


fn sample_normal(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleBias(bindless_textures_2d[b.normal_texture], bindless_samplers_filtering[b.normal_sampler], uv, max(view.mip_bias,-0.65));
    }
    @else {
        return textureSampleBias(normal_texture, normal_sampler, uv, max(view.mip_bias,-0.65));
    }
}

fn sample_specular(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleBias(bindless_textures_2d[b.specular_texture], bindless_samplers_filtering[b.specular_sampler], uv, max(view.mip_bias,-0.65));
    }
    @else {
        return textureSampleBias(specular_texture, specular_sampler, uv, max(view.mip_bias,-0.65));
    }
}

// On alpha-tested materials keep the original decal for coverage in both passes.
// The replacement color occupies the otherwise unused relief binding.
@if(DAO_PBR)
fn sample_replacement(slot: u32, uv: vec2<f32>) -> vec3<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleBias(bindless_textures_2d[b.relief_texture], bindless_samplers_filtering[b.decal_sampler], uv, -0.5).rgb;
    }
    @else {
        return textureSampleBias(relief_texture, decal_sampler, uv, -0.5).rgb;
    }
}

@if(DAO_PBR)
fn sample_pbr_mask(slot: u32, uv: vec2<f32>) -> vec3<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSample(bindless_textures_2d[b.pbr_mask_texture], bindless_samplers_filtering[b.decal_sampler], uv).rgb;
    }
    @else {
        return textureSample(pbr_mask_texture, decal_sampler, uv).rgb;
    }
}

// Props have no baked lightmap. The binding carries their original highlight atlas.
@if(DAO_PBR)
fn sample_prop_highlight(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSample(bindless_textures_2d[b.lightmap_texture], bindless_samplers_filtering[b.lightmap_sampler], uv);
    }
    @else {
        return textureSample(lightmap_texture, lightmap_sampler, uv);
    }
}

fn sample_emissive(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSample(bindless_textures_2d[b.emissive_texture], bindless_samplers_filtering[b.emissive_sampler], uv);
    }
    @else {
        return textureSample(emissive_texture, emissive_sampler, uv);
    }
}

fn sample_reflection_bias(slot: u32, dir: vec3<f32>, bias: f32) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleBias(bindless_textures_cube[b.reflection_texture], bindless_samplers_filtering[b.reflection_sampler], dir, bias);
    }
    @else {
        return textureSampleBias(reflection_texture, reflection_sampler, dir, bias);
    }
}

@if(DAO_PBR)
fn reflection_levels(slot: u32) -> u32 {
    @if(BINDLESS) { return textureNumLevels(bindless_textures_cube[material_indices[slot].reflection_texture]); }
    @else { return textureNumLevels(reflection_texture); }
}

@if(DAO_PBR)
fn indirect_light(slot: u32, surface: PbrSurface, ao: f32, n: vec3<f32>, v: vec3<f32>, ambient: vec3<f32>, strength: f32) -> vec3<f32> {
    let mip = pbr_reflection_mip(surface.roughness, reflection_levels(slot));
    let env = srgb_to_linear_extended(sample_reflection_level(slot, game_axes(reflect(-v, n)), mip).rgb) * strength;
    return pbr_indirect(surface, ao, saturate(dot(n, v)), ambient, env);
}

// The irradiance of a lamp at the share `fall` of its reach. The game multiplies the falloff into the light's root, so the
// light itself falls with its power of 2.2. The authored props were made under a light that falls with the root.
@if(DAO_PBR)
fn lamp_incident(color: vec3<f32>, linear: bool, fall: f32, prop: bool) -> vec3<f32> {
    if (prop || linear) {
        return pbr_incident(color, linear) * fall;
    }
    return pbr_incident(color * fall, false);
}

// The part of a light a highlight keeps under a shadow, which the game too multiplies into the light's root: a baked
// shadow of a tenth lets under a hundredth of the light through. Props as in `lamp_incident`.
@if(DAO_PBR)
fn highlight_visibility(shadow: f32, prop: bool) -> f32 {
    return select(srgb_to_linear_extended(vec3<f32>(shadow)).x, shadow, prop);
}

// `pbr_reflection_share` of the room probe, whose reflections are `strength` strong.
@if(DAO_PBR)
fn reflection_share(slot: u32, roughness: f32, n: vec3<f32>, light: vec3<f32>, strength: f32) -> f32 {
    let last = f32(reflection_levels(slot) - 1u);
    let room = srgb_to_linear_extended(sample_reflection_level(slot, game_axes(n), last).rgb) * strength;
    return pbr_reflection_share(roughness, light, room);
}

fn sample_reflection_level(slot: u32, dir: vec3<f32>, lod: f32) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleLevel(bindless_textures_cube[b.reflection_texture], bindless_samplers_filtering[b.reflection_sampler], dir, lod);
    }
    @else {
        return textureSampleLevel(reflection_texture, reflection_sampler, dir, lod);
    }
}

fn sample_relief_level(slot: u32, uv: vec2<f32>, lod: f32) -> vec4<f32> {
    @if(BINDLESS) {
        let b = material_indices[slot];
        return textureSampleLevel(bindless_textures_2d[b.relief_texture], bindless_samplers_filtering[b.relief_sampler], uv, lod);
    }
    @else {
        return textureSampleLevel(relief_texture, relief_sampler, uv, lod);
    }
}

@if(DAO_HEIGHT)
fn relief_size(slot: u32) -> vec2<f32> {
    @if(BINDLESS) {
        return vec2<f32>(textureDimensions(bindless_textures_2d[material_indices[slot].relief_texture]));
    }
    @else {
        return vec2<f32>(textureDimensions(relief_texture));
    }
}

fn static_sun_shadow(p: vec3<f32>, geometric: vec3<f32>, to_light: vec3<f32>, fallback: f32, pixel: vec2<f32>) -> f32 {
    return sun_shadow_biased_fallback_at(p, geometric, to_light, fallback, pixel);
}

// The least a prop's near-partition shadow leaves of the light (Prop1.psh's c31.z, `max r3.y, r2.w, c31.z`).
const PROP_NEAR_SHADOW_FLOOR: f32 = 0.35;

// The floor of a prop's sun shadow at `p`: `PROP_NEAR_SHADOW_FLOOR` where `p` is shadowed from the sun's near
// partition, the first cascade (its view depth short of that cascade's far bound, the test dao_shadow.wesl picks the
// cascade by), and none beyond it. Prop1.psh floors the near partition's sample alone and then picks the near or the
// far result (`cmp r0.w, -r0.w, r1.w, r3.y`): the far one is not floored.
fn prop_shadow_floor(p: vec3<f32>) -> f32 {
    if (lights.n_directional_lights == 0u || lights.directional_lights[0].num_cascades == 0u) {
        return 0.0;
    }
    let view_depth = -dot(
        vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
        vec4<f32>(p, 1.0),
    );
    let in_near = view_depth > 0.0 && view_depth < lights.directional_lights[0].cascades[0].far_bound;
    return select(0.0, PROP_NEAR_SHADOW_FLOOR, in_near);
}

var<private> receiver_alpha: f32;

// Applies scene fog, alpha-test/A2C cutout coverage, and linear/authored output encoding.
fn finish_fog_and_output(
    slot: u32,
    material: DaoStatic,
    colour_in: vec3<f32>,
    to_eye: vec3<f32>,
    out_alpha: f32,
    alpha_blended: bool,
    a2c_cov: f32,
    out_fw: f32,
) -> vec4<f32> {
    let colour = apply_scene_fog(colour_in, to_eye, load_scene_fog(slot, material.fog_scene.x));
    @if(ALPHA_TO_COVERAGE) {
        var cov = a2c_cov;
        if (alpha_test_is_greater(material.alpha_test)) {
            cov = min(cov, sharpen_cutout_alpha_fw(out_alpha, material.alpha_test.y, out_fw));
        } else if (alpha_test_discard(out_alpha, material.alpha_test)) {
            discard;
        }
        if (cov <= 0.0) {
            discard;
        }
        return authored_or_linear_output(colour, cov);
    }
    @else {
        @if(!NO_DISCARD) {
            if ((alpha_blended && out_alpha <= (1.0 / 255.0)) || alpha_test_discard(out_alpha, material.alpha_test)) {
                discard;
            }
        }
        @if(!VFX_AUTHORED) {
            if !alpha_blended && receiver_alpha < 0. {
                let code=u32(max(0.,-load_scene_fog(slot,material.fog_scene.x).params.w-2.));
                return vec4<f32>(select(colour,colour_in,(code&15u)>=8u),receiver_alpha);
            }
        }
        return authored_or_linear_output(colour, out_alpha);
    }
}

// The tint, the fog and the alpha test at the end of every listing: a divide by one less the tint's colour, then its
// alpha takes away; the fog; the opacity or the texture's alpha as the alpha.
fn finish(
    slot: u32,
    material: DaoStatic,
    colour_in: vec3<f32>,
    to_eye: vec3<f32>,
    out_alpha: f32,
    alpha_blended: bool,
    inst_tint_factors: vec4<f32>,
    a2c_cov: f32,
    out_fw: f32,
) -> vec4<f32> {
    let colour = tint_divide(tint_divide(colour_in, material.tint_factors), inst_tint_factors);
    return finish_fog_and_output(slot, material, colour, to_eye, out_alpha, alpha_blended, a2c_cov, out_fw);
}

// The ways the texture's u and v grow over the surface, by the width of the picture in metres, which is what a height
// map's depth is a share of. Unit vectors where the picture lies evenly. Where a kit stretches it one way, the shorter
// of the two widths counts: the depth of the longer would tear the picture.
@if(DAO_HEIGHT)
struct ReliefFrame {
    u: vec3<f32>,
    v: vec3<f32>,
};

@if(DAO_HEIGHT)
fn relief_frame(p: vec3<f32>, n: vec3<f32>, uv: vec2<f32>, size: vec2<f32>) -> ReliefFrame {
    let p_x = dpdx(p);
    let p_y = dpdy(p);
    let uv_x = dpdx(uv);
    let uv_y = dpdy(uv);
    let across = cross(p_y, n);
    let down = cross(n, p_x);
    let det = dot(p_x, across);
    if (abs(det) < 1e-14) {
        return ReliefFrame(vec3<f32>(0.0), vec3<f32>(0.0));
    }
    let u = (across * uv_x.x + down * uv_y.x) / det;
    let v = (across * uv_x.y + down * uv_y.y) / det;
    let width = 1.0 / max(max(length(u), length(v) * size.y / size.x), 1e-6);
    return ReliefFrame(u * width, v * width);
}

struct ReliefHit {
    uv: vec2<f32>,
    height: f32,
    fade: f32,
};

// Static1_Relief.psh's parallax height walk (`mml_tReliefMap`, `mml_fReliefAspect`).
// Under `ENHANCED_RELIEF`, upgrades DAO's coarse 6-step walk (2..9 m) to adaptive 8..16-layer
// Parallax Occlusion Mapping (POM) with secant interpolation and binary refinement out to 16 m.
fn relief_uv(slot: u32, relief_aspect: f32, uv: vec2<f32>, eye: vec4<f32>, depth: f32) -> ReliefHit {
    if (dao_enhanced_relief()) {
        let fade = 1.0 - smoothstep(5.0, 16.0, depth);
        let scale = fade * 0.055;
        if (scale <= 0.0001) {
            return ReliefHit(uv, 1.0, 0.0);
        }
        let e = eye.xyz / max(length(eye), 1e-4);
        let ez = max(e.z, 0.28);
        let slope = e.xy * (scale / ez);
        let raw_shift = vec2<f32>(slope.x, slope.y * relief_aspect);
        let shift_len = length(raw_shift);
        let shift = raw_shift * min(1.0, 0.14 / max(shift_len, 1e-4));

        // Adaptive layer count: 16 at oblique angles, 8 when viewed straight on.
        let n_dot_v = saturate(1.0 - eye.w);
        let layers = i32(round(mix(16.0, 8.0, n_dot_v)));
        let inv_layers = 1.0 / f32(layers);
        let step_uv = -shift * inv_layers;
        let step_h = -inv_layers;

        var curr_uv = uv + shift * 0.5;
        var curr_level = 1.0;
        var curr_h = sample_relief_level(slot, curr_uv, 0.0).x;
        var prev_uv = curr_uv;
        var prev_level = curr_level;
        var prev_h = curr_h;

        for (var i = 0; i < layers; i++) {
            if (curr_h >= curr_level) {
                break;
            }
            prev_uv = curr_uv;
            prev_level = curr_level;
            prev_h = curr_h;
            curr_uv += step_uv;
            curr_level += step_h;
            curr_h = sample_relief_level(slot, curr_uv, 0.0).x;
        }

        // Secant interpolation followed by 2 binary refinement steps to eliminate stair-stepping.
        let after_d = curr_h - curr_level;
        let before_d = prev_level - prev_h;
        let denom = after_d + before_d;
        let weight = select(0.5, saturate(before_d / denom), denom > 1e-4);
        var best_uv = mix(prev_uv, curr_uv, weight);
        var best_level = mix(prev_level, curr_level, weight);
        var lo_uv = prev_uv;
        var hi_uv = curr_uv;
        var lo_level = prev_level;
        var hi_level = curr_level;
        for (var b = 0; b < 2; b++) {
            let h = sample_relief_level(slot, best_uv, 0.0).x;
            if (h > best_level) {
                hi_uv = best_uv;
                hi_level = best_level;
            } else {
                lo_uv = best_uv;
                lo_level = best_level;
            }
            best_uv = 0.5 * (lo_uv + hi_uv);
            best_level = 0.5 * (lo_level + hi_level);
        }
        return ReliefHit(best_uv, saturate(best_level), fade);
    }

    // Vanilla Static1_Relief.psh's walk (lines 83-118 of its listing): 2..9 m, 0.05 scale, 6 steps.
    let fade = saturate((depth - 2.0) / 7.0);
    let scale = (1.0 - fade * fade * (3.0 - 2.0 * fade)) * 0.05;
    if (scale <= 0.0) {
        return ReliefHit(uv, 1.0, 0.0);
    }
    let e = eye.xyz / length(eye); // dp4 v6, v6: the w counts in the length, as the game's does
    let slope = e.xy * (scale / e.z);
    let shift = vec2<f32>(slope.x, slope.y * relief_aspect); // mml_fReliefAspect on y
    var found = uv + shift * 0.5;
    var march = vec3<f32>(-shift / 3.0, -1.0 / 3.0);
    var level = 1.0;
    for (var i = 0; i < 6; i++) {
        let next = found + march.xy;
        let next_level = level + march.z;
        let height = sample_relief_level(slot, next, 0.0).x;
        if (height <= next_level) {
            found = next;
            level = next_level;
        } else {
            march = march * 0.5;
        }
    }
    return ReliefHit(found, saturate(level), 0.0);
}

// 4-step parallax micro self-shadowing along the dominant light direction in tangent space,
// giving recessed brick/cobblestone mortar crisp contact occlusion without darkening tops.
fn relief_self_shadow(slot: u32, relief_aspect: f32, hit: ReliefHit, light_ts: vec3<f32>) -> f32 {
    if (hit.fade <= 0.001 || hit.height >= 0.96 || light_ts.z <= 0.05) {
        return 1.0;
    }
    let lz = max(light_ts.z, 0.25);
    let raw_dir = vec2<f32>(light_ts.x, light_ts.y * relief_aspect) * (0.045 * hit.fade / lz);
    let dir_len = length(raw_dir);
    let light_shift = raw_dir * min(1.0, 0.09 / max(dir_len, 1e-4));
    let head = 1.0 - hit.height;
    var max_occ = 0.0;
    for (var i = 1; i <= 4; i++) {
        let t = f32(i) * 0.25;
        let sample_h = sample_relief_level(slot, hit.uv + light_shift * t, 0.0).x;
        let ray_h = hit.height + head * t;
        let occ = (sample_h - ray_h) * (1.0 - t * 0.5);
        max_occ = max(max_occ, occ);
    }
    return mix(1.0, clamp(1.0 - max_occ * 1.4, 0.55, 1.0), hit.fade);
}

// The lowest and highest height of an authored height map (authored_height in render/material/static_mesh.rs).
@if(DAO_HEIGHT)
fn height_range(authored: f32) -> vec2<f32> {
    let packed = -authored - 1.0;
    let high = floor(packed / 256.0);
    return vec2<f32>(packed - 256.0 * high, high) / 255.0;
}

// Parallax occlusion mapping by an authored height map, whose mid grey is the model's surface: the eye's ray followed
// from the highest the map goes to where it meets it. `eye` is the way to the eye along ReliefFrame's u and v and the
// normal, `lod` the mipmap a pixel sees, `range` the lowest and highest of the map.
@if(DAO_HEIGHT)
fn height_walk(slot: u32, range: vec2<f32>, uv: vec2<f32>, eye: vec3<f32>, depth: f32, lod: f32) -> ReliefHit {
    // Flat far away, and where the surface is seen edge on.
    let fade = (1.0 - smoothstep(5.0, 16.0, depth)) * smoothstep(0.02, 0.35, eye.z);
    if (fade <= 0.001) {
        return ReliefHit(uv, 0.5, 0.0);
    }
    let along = eye.xy * (HEIGHT_DEPTH * fade / max(eye.z, 0.28));
    // A step for each texel the ray crosses. Where that is too many, a smaller mipmap, or the walk would miss thin
    // joints and comb their edges.
    let texels = length(along * relief_size(slot)) * (range.y - range.x) / exp2(lod);
    let steps = i32(clamp(ceil(texels), 4.0, 32.0));
    let walk_lod = lod + max(log2(max(texels, 1e-6) / f32(steps)), 0.0);
    let drop = (range.y - range.x) / f32(steps);
    var above = range.y;
    var above_gap = above - sample_relief_level(slot, uv + along * (above - 0.5), walk_lod).x;
    var below = above;
    var below_gap = above_gap;
    for (var i = 0; i < steps && below_gap > 0.0; i++) {
        above = below;
        above_gap = below_gap;
        below -= drop;
        below_gap = below - sample_relief_level(slot, uv + along * (below - 0.5), walk_lod).x;
    }
    // The two lie on either side of the surface. Close in on it by the secant, twice.
    var level = below;
    for (var i = 0; i < 2; i++) {
        let span = above_gap - below_gap;
        if (span <= 1e-6) {
            break;
        }
        level = mix(above, below, saturate(above_gap / span));
        let gap = level - sample_relief_level(slot, uv + along * (level - 0.5), walk_lod).x;
        if (gap > 0.0) {
            above = level;
            above_gap = gap;
        } else {
            below = level;
            below_gap = gap;
        }
    }
    return ReliefHit(uv + along * (level - 0.5), level, fade);
}

// How much of the light reaches the place `height_walk` found, past the heights around it, as dao_terrain.wesl's
// ground_shadow has it. `light` is the way to the light in the frame of the walk's eye.
@if(DAO_HEIGHT)
fn height_shadow(slot: u32, top: f32, hit: ReliefHit, light: vec3<f32>, lod: f32) -> f32 {
    let rise = top - hit.height;
    if (hit.fade <= 0.001 || rise <= 0.0 || light.z <= 0.05) {
        return 1.0;
    }
    let along = light.xy * (HEIGHT_DEPTH * hit.fade / max(light.z, 0.25));
    var hidden = 0.0;
    for (var i = 1; i <= 6; i++) {
        let t = f32(i) / 6.0;
        let up = rise * t * t; // closer steps near the surface, whose shadow is sharper
        let over = sample_relief_level(slot, hit.uv + along * up, lod).x - (hit.height + up);
        hidden = max(hidden, over * (1.0 - 0.5 * t));
    }
    return mix(1.0, max(1.0 - 5.0 * hidden, 0.25), hit.fade);
}

// Evaluate the room probe's 3x(4x4) irradiance directly from read-only storage without copying 192 bytes into private registers.
fn instance_irradiance(slot: u32, idx: u32, n: vec4<f32>) -> vec3<f32> {
    @if(BINDLESS) {
        let buf = material_indices[slot].instances;
        let r = dot(n.x * instances_array[buf].rows[idx].irradiance[0] + n.y * instances_array[buf].rows[idx].irradiance[1] + n.z * instances_array[buf].rows[idx].irradiance[2] + instances_array[buf].rows[idx].irradiance[3], n);
        let g = dot(n.x * instances_array[buf].rows[idx].irradiance[4] + n.y * instances_array[buf].rows[idx].irradiance[5] + n.z * instances_array[buf].rows[idx].irradiance[6] + instances_array[buf].rows[idx].irradiance[7], n);
        let b = dot(n.x * instances_array[buf].rows[idx].irradiance[8] + n.y * instances_array[buf].rows[idx].irradiance[9] + n.z * instances_array[buf].rows[idx].irradiance[10] + instances_array[buf].rows[idx].irradiance[11], n);
        return vec3<f32>(r, g, b);
    }
    @else {
        let r = dot(n.x * instances[idx].irradiance[0] + n.y * instances[idx].irradiance[1] + n.z * instances[idx].irradiance[2] + instances[idx].irradiance[3], n);
        let g = dot(n.x * instances[idx].irradiance[4] + n.y * instances[idx].irradiance[5] + n.z * instances[idx].irradiance[6] + instances[idx].irradiance[7], n);
        let b = dot(n.x * instances[idx].irradiance[8] + n.y * instances[idx].irradiance[9] + n.z * instances[idx].irradiance[10] + instances[idx].irradiance[11], n);
        return vec3<f32>(r, g, b);
    }
}

// The global dynamic lights occupy the prefix of the moving-light buffer.
fn mesh_lamp(slot: u32, slice: vec3<u32>, i: u32) -> SceneLight {
    if (slice.z != 0u) {
        let dyn_len = dynamic_lights_len(slot);
        let at = dynamic_lights_count(slot) + slice.x + i;
        if (at >= dyn_len) {
            return SceneLight(vec4<f32>(0.0), vec4<f32>(0.0));
        }
        return load_dynamic_light(slot, at);
    }
    let idx_at = slice.x + i;
    @if(BINDLESS) {
        let idx_buf = material_indices[slot].light_indices;
        if (idx_at >= arrayLength(&light_indices_array[idx_buf].rows)) {
            return SceneLight(vec4<f32>(0.0), vec4<f32>(0.0));
        }
        let light_idx = light_indices_array[idx_buf].rows[idx_at];
        let light_buf = material_indices[slot].scene_lights;
        if (light_idx >= arrayLength(&scene_lights_array[light_buf].rows)) {
            return SceneLight(vec4<f32>(0.0), vec4<f32>(0.0));
        }
        return scene_lights_array[light_buf].rows[light_idx];
    }
    @else {
        if (idx_at >= arrayLength(&light_indices)) {
            return SceneLight(vec4<f32>(0.0), vec4<f32>(0.0));
        }
        let light_idx = light_indices[idx_at];
        if (light_idx >= arrayLength(&scene_lights)) {
            return SceneLight(vec4<f32>(0.0), vec4<f32>(0.0));
        }
        return scene_lights[light_idx];
    }
}

struct SplitDiffuse {
    authored: vec3<f32>,
    linear: vec3<f32>,
};

// Static3 and SM2 use the geometric normal for their diffuse lighting, accumulated in root-irradiance units
// (with moving-object extra/dynamic figure lights accumulated directly in working linear HDR).
fn add_geometric_light(
    light: SceneLight,
    p: vec3<f32>,
    normal: vec3<f32>,
    sm2: bool,
    moving: bool,
    out: ptr<function, SplitDiffuse>,
) {
    let reach = light.pos_reach.w;
    let to_light = light.pos_reach.xyz - p;
    let dist_sq = dot(to_light, to_light);
    if (reach <= 0.0 || dist_sq >= reach * reach) {
        return;
    }
    let d = max(sqrt(dist_sq), 0.001);
    let ndotl = dot(normal, to_light / d);
    let brightness = select(saturate(ndotl), half_lambert_squared(ndotl), sm2);
    let weight = brightness * lamp_falloff_dist(d, reach);
    if (moving && light.color.w >= 0.5) {
        (*out).linear += weight * light.color.rgb;
    } else {
        (*out).authored += weight * light.color.rgb;
    }
}

fn geometric_lamps(slot: u32, light_slice: vec3<u32>, p: vec3<f32>, normal: vec3<f32>, sm2: bool) -> SplitDiffuse {
    var out = SplitDiffuse(vec3<f32>(0.0), vec3<f32>(0.0));
    let moving = light_slice.z != 0u;
    for (var i = 0u; i < light_slice.y; i++) {
        add_geometric_light(mesh_lamp(slot, light_slice, i), p, normal, sm2, moving, &out);
    }
    return out;
}

fn geometric_dynamic_lights(slot: u32, p: vec3<f32>, normal: vec3<f32>, sm2: bool, slice: vec2<u32>, moving: bool) -> SplitDiffuse {
    var out = SplitDiffuse(vec3<f32>(0.0), vec3<f32>(0.0));
    let dyn_len = dynamic_lights_len(slot);
    let count = select(min(slice.y, dyn_len - slice.x), 0u, slice.x >= dyn_len);
    for (var i = 0u; i < count; i++) {
        add_geometric_light(load_dynamic_light(slot, slice.x + i), p, normal, sm2, moving, &out);
    }
    return out;
}

struct StaticLightAccum {
    diffuse: vec3<f32>,
    specular: vec3<f32>,
    diffuse_linear: vec3<f32>,
    specular_linear: vec3<f32>,
};

// Evaluates one static or dynamic point light, updating `acc` and returning `(l_dir, fall)`
// (`fall == 0.0` when culled) so optional `@if(DAO_PBR)` callers can add GGX specular without
// duplicating culling, shadow lookup, or Blinn-Phong accumulation.
fn accumulate_static_light(
    light: SceneLight,
    p: vec3<f32>,
    n: vec3<f32>,
    v: vec3<f32>,
    geometric: vec3<f32>,
    pixel: vec2<f32>,
    exponent: f32,
    moving: bool,
    fast: bool,
    acc: ptr<function, StaticLightAccum>,
) -> vec4<f32> {
    let reach = light.pos_reach.w;
    let to_light = light.pos_reach.xyz - p;
    let dist_sq = dot(to_light, to_light);
    if (reach <= 0.0 || dist_sq >= reach * reach) {
        return vec4<f32>(0.0);
    }
    let d = max(sqrt(dist_sq), 0.001);
    let l_dir = to_light / d;
    if (dot(n, l_dir) <= 0.0) {
        return vec4<f32>(0.0);
    }
    let fall = lamp_falloff_dist(d, reach) * point_light_shadow_at(p, geometric, light.pos_reach.xyz, pixel);
    if (moving && light.color.w >= 0.5) {
        let lit = dao_specular_light_linear(n, v, l_dir, light.color.rgb, exponent);
        (*acc).diffuse_linear += fall * lit.diffuse;
        if (!fast) {
            (*acc).specular_linear += fall * lit.specular;
        }
    } else {
        let lit = dao_specular_light_authored(n, v, l_dir, light.color.rgb, exponent);
        (*acc).diffuse += fall * lit.diffuse;
        // Static1_Fast.psh works out no highlight for the lamps.
        if (!fast) {
            (*acc).specular += fall * lit.specular;
        }
    }
    return vec4<f32>(l_dir, fall);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    @if(BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
    @if(!BINDLESS)
    let slot = 0u;
    let material = load_material(slot);
    let inst_len = instances_len(slot);
    let idx = min(get_tag(in.instance_index), max(inst_len, 1u) - 1u);
    let variant = u32(material.variant.x);
    let prop = variant == 4u || variant == 5u || variant == 6u;
    let alpha_blended = variant == 1u || variant == 5u || variant == 9u;
    if (variant == 3u) {
        @if(!NO_DISCARD) {
            if (alpha_test_discard(1.0, material.alpha_test)) {
                discard;
            }
        }
        return vec4<f32>(0.0, 0.0, 0.0, 1.0); // Black.psh
    }
    let slice = instance_light_slice(slot, idx);
    let moving = slice.z != 0u;
    let level_count = dynamic_lights_count(slot);
    let light_slice = vec3<u32>(slice.x, select(slice.y, slice.w, moving), slice.z);
    let dynamic_slice = select(vec2<u32>(0u, level_count),
        vec2<u32>(level_count + slice.x + slice.w, slice.y - slice.w), moving);
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;           // v4.xyz, the vertex shader's c17 - position
    let v = normalize(to_eye);
    let geometric = normalize(in.world_normal);    // v1
    let t = normalize(in.world_tangent.xyz);
    let b = cross(geometric, t) * in.world_tangent.w;

    // Static1_Relief, or an authored height map: the uv every texture but the lightmap is read at.
    var uv = in.uv;
    var relief_hit = ReliefHit(in.uv, 1.0, 0.0);
    @if(DAO_HEIGHT)
    let authored_height = material.variant.y < 0.0;
    @if(DAO_HEIGHT)
    let height_size = relief_size(slot);
    @if(DAO_HEIGHT)
    let frame = relief_frame(p, geometric, in.uv, height_size);
    @if(DAO_HEIGHT)
    let texels_x = dpdx(in.uv) * height_size;
    @if(DAO_HEIGHT)
    let texels_y = dpdy(in.uv) * height_size;
    // The mean of the footprint's two sides. Its longer side would flatten the heights at grazing angles.
    @if(DAO_HEIGHT)
    let height_lod = max(0.5 * log2(max(length(texels_x) * length(texels_y), 1e-12)), 0.0);
    @if(DAO_HEIGHT) {
        if (variant == 7u || authored_height) {
            let view_z = dot(
                vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
                vec4<f32>(p, 1.0),
            );
            if (authored_height) {
                let eye = vec3<f32>(dot(frame.u, v), dot(frame.v, v), dot(geometric, v));
                relief_hit = height_walk(slot, height_range(material.variant.y), in.uv, eye, abs(view_z), height_lod);
            } else {
                let eye = vec4<f32>(dot(t, to_eye), dot(b, to_eye), dot(geometric, to_eye), 1.0 - dot(geometric, v));
                relief_hit = relief_uv(slot, material.variant.y, in.uv, eye, abs(view_z));
            }
            uv = relief_hit.uv;
        }
    }
    @else {
        if (variant == 7u) {
            let view_z = dot(
                vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
                vec4<f32>(p, 1.0),
            );
            let eye = vec4<f32>(dot(t, to_eye), dot(b, to_eye), dot(geometric, to_eye), 1.0 - dot(geometric, v));
            relief_hit = relief_uv(slot, material.variant.y, in.uv, eye, abs(view_z));
            uv = relief_hit.uv;
        }
    }

    // The diffuse half a mip sharper than the rest: the game sets smpDecal's MIPMAPLODBIAS to -0.5 (the normal map's 0;
    // elgara-agent's capture of the unmodified game's static draws, capture.frieze.jsonl, 2026-10-20; issue #105).
    let cutout = variant == 2u || variant == 6u || variant == 9u || material.alpha_test.z > 0.5;
    let decal_raw = sample_decal_bias(slot, uv, select(max(-0.5 + view.mip_bias,-0.85),-0.5,cutout));
    @if(DAO_PBR)
    let use_pbr = material.variant.w > 0.5;
    var base = decal_raw.rgb;
    @if(DAO_PBR) {
        if (use_pbr && material.variant.w < 1.5 && (alpha_blended || variant == 2u || variant == 6u)) {
            base = sample_replacement(slot, uv);
        }
    }
    let decal = vec4<f32>(srgb_to_linear_extended(base), decal_raw.a);
    // Static1_Punch's and Prop1_Punch's texkill: gone where the texture's alpha times the opacity
    // is under 0.3.
    let alpha = decal.a * material.misc.x;
    var a2c_cov = 1.0;
    var out_fw = 0.0;
    @if(ALPHA_TO_COVERAGE) {
        let alpha_fw = fwidth(alpha);
        out_fw = select(alpha_fw, 0.0, variant == 0u || variant == 4u || variant == 7u || variant == 8u);
        if (variant == 2u || variant == 6u) {
            a2c_cov = sharpen_cutout_alpha_fw(alpha, 0.3, alpha_fw);
            if (a2c_cov <= 0.0) {
                discard;
            }
        }
    }
    @else {
        @if(!NO_DISCARD) {
            if ((variant == 2u || variant == 6u) && alpha < 0.3) {
                discard;
            }
        }
    }

    let model = u32(material.variant.z);
    let sm2 = model == 2u;
    let fast = model == 1u;
    let ambient_authored = material.ambient.rgb;
    let sun_authored = material.sun_color.rgb;
    let lighting_mode = load_scene_fog(slot, material.fog_scene.x).params.w;
    let config = u32(max(0.,-lighting_mode-2.));
    let study = config & 15u;
    let inspect = (config>>4u)&15u;
    let omit = config>>8u;
    let relight = lighting_mode > 0.5 || (study>=8u && !alpha_blended);
    if lighting_mode < -1.5 { receiver_alpha = hybrid_alpha(geometric,0u); }
    let inst_lm_scale = instance_lightmap_offset_scale(slot, idx);
    let inst_tint_factors = instance_tint_factors(slot, idx);
    if (variant == 8u || variant == 9u) {
        // Static3.psh: lightmap, ambient, and the lamps' and sun's diffuse (Static3.vsh's COLOR0) by
        // the lightmap's alpha, times the diffuse texture; the tint is a lerp towards its colour. Static3_Alpha.psh
        // writes the texture's alpha times the opacity, not the opacity.
        let lm_raw = sample_lightmap(slot, in.uv_b * inst_lm_scale.zw + inst_lm_scale.xy, inst_lm_scale);
        let lm_srgb = lm_raw.rgb;
        let sun_dot = dot(geometric, -material.sun_direction.xyz);
        let sun_diffuse = select(saturate(sun_dot), half_lambert_squared(sun_dot), sm2);
        let sun_on = select(0.0, 1.0, material.sun_direction.w > 0.0);
        let lamp_sum = geometric_lamps(slot, light_slice, p, geometric, sm2);
        let vertex = lamp_sum.authored + sun_diffuse * sun_authored * sun_on;
        let dyn_sum = geometric_dynamic_lights(slot, p, geometric, sm2, dynamic_slice, moving);
        let irradiance = max(
            srgb_to_linear_extended(lm_srgb + ambient_authored + dyn_sum.authored + lm_raw.a * vertex)
                + dyn_sum.linear
                + lm_raw.a * lamp_sum.linear,
            vec3<f32>(0.0),
        );
        var lit = select(irradiance * decal.rgb, decal.rgb, relight);
        lit = mix_toward_authored(lit, material.tint.rgb, material.tint.a);
        lit = tint_divide(lit, inst_tint_factors);
        let out_alpha = select(material.misc.x, alpha, variant == 9u);
        return finish_fog_and_output(slot, material, lit, to_eye, out_alpha, alpha_blended, a2c_cov, out_fw);
    }

    if (sm2) {
        // The SM2 listings of Static1, Static1_Alpha, Static1_Punch, Static1_Relief, Prop1, Prop1_Punch and PropAlpha1.
        let mask_raw = sample_specular(slot, uv);
        let mask = vec4<f32>(srgb_to_linear_extended(mask_raw.rgb), mask_raw.a);
        let power = mask.a * 255.0 + 1.0;
        if lighting_mode < -1.5 { receiver_alpha = hybrid_alpha(geometric,native_profile(mask_raw.rgb,power)); }
        let lamp_sum = geometric_lamps(slot, light_slice, p, geometric, true);
        var lights = lamp_sum.authored;
        if (material.sun_direction.w > 0.0) {
            lights += half_lambert_squared(dot(geometric, -material.sun_direction.xyz)) * sun_authored;
        }
        let dyn_sum = geometric_dynamic_lights(slot, p, geometric, true, dynamic_slice, moving);
        var lit_authored: vec3<f32>;
        var lit_linear: vec3<f32>;
        var emissive = vec3<f32>(0.0);
        if (prop) {
            // Prop1.vsh's COLOR (v1): the ambient and the probe's irradiance, no lightmap, the lights whole.
            let g = vec4<f32>(geometric.x, -geometric.z, geometric.y, 1.0);
            let probe = instance_irradiance(slot, idx, g);
            lit_authored = lights + ambient_authored + probe + dyn_sum.authored;
            lit_linear = lamp_sum.linear + dyn_sum.linear;
            emissive = srgb_to_linear_extended(sample_emissive(slot, in.uv).rgb);
        } else {
            let lm_raw = sample_lightmap(slot, in.uv_b * inst_lm_scale.zw + inst_lm_scale.xy, inst_lm_scale);
            let lm_srgb = lm_raw.rgb;
            lit_authored = lights * lm_raw.a + lm_srgb + ambient_authored + dyn_sum.authored;
            lit_linear = lamp_sum.linear * lm_raw.a + dyn_sum.linear;
        }
        let lit = max(srgb_to_linear_extended(lit_authored) + lit_linear, vec3<f32>(0.0));
        let rim_sm2 = rim_falloff(dot(geometric, v), material.falloff.z, material.falloff.w);
        let n_game = game_axes(geometric);
        let v_game = game_axes(v);
        let r_game = 2.0 * dot(n_game, v_game) * n_game - v_game;
        let cube_authored = sample_reflection_bias(slot, r_game, 8.49435329 - log2(power)).rgb * material.misc.y * 1.5;
        let cube = srgb_to_linear_extended(cube_authored * rim_sm2);
        let colour_sm2 = select(lit * decal.rgb + mask.rgb * cube, decal.rgb, relight) + emissive;
        let sm2_alpha = select(alpha, material.misc.x, variant == 0u || variant == 4u || variant == 7u);
        return finish(slot, material, colour_sm2, to_eye, sm2_alpha, alpha_blended, inst_tint_factors, a2c_cov, out_fw);
    }

    // The normal map keeps x in alpha and y in green (r1.xy = r1.wy * 2 - 1), z made up to length 1;
    // x runs along the tangent (v3) and y along the binormal (v2).
    var nm = sample_normal(slot, uv);
    @if(DAO_PBR) {
        nm = pbr_normal_texel(nm, material.misc.w);
    }
    let normal = unpack_dx9_normal(nm);
    let n = normalize(normal.z * geometric + normal.x * t + normal.y * b);

    let mask_raw = sample_specular(slot, uv);
    @if(DAO_PBR)
    let surface = metallic_roughness(decal.rgb, mask_raw.b, mask_raw.g);
    @if(DAO_PBR)
    var weights = vec3<f32>(0.0);
    var highlight = mask_raw;
    @if(DAO_PBR) {
        if (use_pbr && material.misc.z > 0.5) {
            weights = sample_pbr_mask(slot, uv);
            if (prop) {
                highlight = sample_prop_highlight(slot, uv);
            } else {
                highlight = sample_emissive(slot, uv);
            }
        }
    }
    let mask = vec4<f32>(srgb_to_linear_extended(highlight.rgb), highlight.a);
    let exponent = dao_calmed_exponent(mask.a * 255.0 + 1.0, n); // r1.w
    @if(DAO_PBR)
    var pbr_lamps = vec3<f32>(0.0);
    @if(DAO_PBR)
    var pbr_sun = vec3<f32>(0.0);
    @if(DAO_PBR)
    var pbr_dynamic = vec3<f32>(0.0);

    // The point lights: cos^2 of a quarter turn over the reach, by N.L, and GGX/Blinn highlight.
    // Keep static point lamps separate from the directional sun so outdoor real-time sun/moon
    // shadow maps (and sun back-facing) never mask local static torches, lanterns, or braziers.
    var lamp_acc = StaticLightAccum(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    for (var i = 0u; i < light_slice.y; i++) {
        let light = mesh_lamp(slot, light_slice, i);
        let dir_fall = accumulate_static_light(light, p, n, v, geometric, in.position.xy, exponent, moving, fast, &lamp_acc);
        @if(DAO_PBR) {
            if (use_pbr && dir_fall.w > 0.0) {
                pbr_lamps += pbr_specular(n, v, dir_fall.xyz, lamp_incident(light.color.rgb, moving && light.color.w >= 0.5, dir_fall.w, prop), surface);
            }
        }
    }
    let lamp_diffuse = lamp_acc.diffuse;
    let lamp_specular = lamp_acc.specular;
    let lamp_diffuse_linear = lamp_acc.diffuse_linear;
    let lamp_specular_linear = lamp_acc.specular_linear;
    var sun_diffuse = vec3<f32>(0.0);
    var sun_specular = vec3<f32>(0.0);
    if (material.sun_direction.w > 0.0) {
        let lit = dao_specular_light_authored(n, v, -material.sun_direction.xyz, sun_authored, exponent);
        @if(DAO_PBR) {
            if (use_pbr) {
                pbr_sun = pbr_specular(n, v, -material.sun_direction.xyz, pbr_incident(sun_authored, false), surface);
            }
        }
        sun_diffuse = lit.diffuse;
        sun_specular = lit.specular;
    }
    var dyn_acc = StaticLightAccum(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    let dyn_len = dynamic_lights_len(slot);
    let dyn_count = select(min(dynamic_slice.y, dyn_len - dynamic_slice.x), 0u, dynamic_slice.x >= dyn_len);
    for (var i = 0u; i < dyn_count; i++) {
        let light = load_dynamic_light(slot, dynamic_slice.x + i);
        let dir_fall = accumulate_static_light(light, p, n, v, geometric, in.position.xy, exponent, moving, fast, &dyn_acc);
        @if(DAO_PBR) {
            if (use_pbr && dir_fall.w > 0.0) {
                pbr_dynamic += pbr_specular(n, v, dir_fall.xyz, lamp_incident(light.color.rgb, moving && light.color.w >= 0.5, dir_fall.w, prop), surface);
            }
        }
    }
    let dynamic_diffuse = dyn_acc.diffuse;
    let dynamic_specular = dyn_acc.specular;
    let dynamic_diffuse_linear = dyn_acc.diffuse_linear;
    let dynamic_specular_linear = dyn_acc.specular_linear;

    let lightmap_uv = in.uv_b * inst_lm_scale.zw + inst_lm_scale.xy;
    let ddx_lm = dpdx(lightmap_uv);
    let ddy_lm = dpdy(lightmap_uv);
    // A prop has no lightmap: its lamps and sun count whole, as under a lightmap of alpha 1 and no
    // colour (Prop1.psh adds them to the ambient straight, and its highlight is not lowered).
    var lm_raw = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if (!prop) {
        lm_raw = sample_lightmap_grad(slot, lightmap_uv, ddx_lm, ddy_lm, inst_lm_scale);
    }
    // Reconstruct only magnified small charts. Limit taps to this
    // placement and keep the baked visibility channel exactly as sampled.
    if lighting_mode < -0.5 && !prop {
        @if(BINDLESS) {
            let lm_size = vec2<f32>(textureDimensions(bindless_textures_2d[material_indices[slot].lightmap_texture]));
            lm_raw = refine_chart(slot, lightmap_uv, ddx_lm, ddy_lm, inst_lm_scale, lm_size, lm_raw);
        }
        @else {
            let lm_size = vec2<f32>(textureDimensions(lightmap_texture));
            lm_raw = refine_chart(slot, lightmap_uv, ddx_lm, ddy_lm, inst_lm_scale, lm_size, lm_raw);
        }
    }
    let lm_srgb = select(lm_raw.rgb, vec3<f32>(0.0), prop || (omit&4u)!=0u);

    // The dynamic shadow, from the sun's maps, is 1 until they're drawn; the game never shadows a
    // surface facing away from the shadow light (r2.x = max(shadow, 1 - saturate(N.to_light * 10))).
    // Reading the shadow-casting directional light preserves the live per-room shadow direction
    // (`GetShadowDirection` 0x00462290) even when room sunlight colour is black (`sun_direction.w == 0`).
    // Outdoors (`sun_direction.w > 0`), real-time 3-cascade shadows replace baked `lm_raw.a` inside
    // cascade reach and smoothly blend back to `lm_raw.a` at far range or when shadows are off.
    let to_shadow_light = sun_shadow_to_light();
    let has_shadow_dir = dot(to_shadow_light, to_shadow_light) > 0.01;
    let back_face = select(0.0, 1.0 - saturate(dot(n, to_shadow_light) * 10.0), has_shadow_dir);
    let replaces_baked = sun_shadow_replaces_baked();
    let outdoor_sun = material.sun_direction.w > 0.0;
    let replace_outdoor = outdoor_sun && replaces_baked;
    let shadow_fallback = select(1.0, lm_raw.a, replace_outdoor);
    var shadow = shadow_fallback;
    // In vanilla shadow mode (`!replaces_baked`), PropAlpha1 (variant 5) has no shadow-map samplers,
    // and Prop1 / Prop1_Punch (variants 4 and 6) floor the near partition's shadow, and not the far one's
    // (`prop_shadow_floor`).
    let samples_shadow = has_shadow_dir && (replaces_baked || variant != 5u);
    if (samples_shadow) {
        if (back_face < 1.0) {
            shadow = static_sun_shadow(p, geometric, to_shadow_light, shadow_fallback, in.position.xy);
            if (!replaces_baked && (variant == 4u || variant == 6u)) {
                shadow = max(shadow, prop_shadow_floor(p));
            }
            if (!replace_outdoor) {
                shadow = max(shadow, back_face);
            }
        } else if (replace_outdoor) {
            shadow = 0.0;
        }
    }
    var pom_shadow = 1.0;
    @if(DAO_HEIGHT) {
        if ((variant == 7u || authored_height) && relief_hit.fade > 0.001) {
            let pom_dir = select(to_shadow_light, -material.sun_direction.xyz, outdoor_sun);
            if (dot(pom_dir, pom_dir) > 0.01) {
                if (authored_height) {
                    let light = vec3<f32>(dot(frame.u, pom_dir), dot(frame.v, pom_dir), dot(geometric, pom_dir));
                    pom_shadow = height_shadow(slot, height_range(material.variant.y).y, relief_hit, light, height_lod);
                } else {
                    let light_ts = vec3<f32>(dot(t, pom_dir), dot(b, pom_dir), dot(geometric, pom_dir));
                    pom_shadow = relief_self_shadow(slot, material.variant.y, relief_hit, light_ts);
                }
            }
        }
    }
    @else {
        if (variant == 7u && relief_hit.fade > 0.001) {
            let pom_dir = select(to_shadow_light, -material.sun_direction.xyz, outdoor_sun);
            if (dot(pom_dir, pom_dir) > 0.01) {
                let light_ts = vec3<f32>(dot(t, pom_dir), dot(b, pom_dir), dot(geometric, pom_dir));
                pom_shadow = relief_self_shadow(slot, material.variant.y, relief_hit, light_ts);
            }
        }
    }
    let split_blend = load_scene_fog(slot, material.fog_scene.x).params.z;
    let darken = saturate(split_blend) * 0.35 + 0.15;
    var sun_diffuse_shadow = shadow * lm_raw.a;
    var sun_spec_shadow = shadow * max(lm_raw.a, 0.2);
    var lamp_diffuse_shadow = shadow * lm_raw.a;
    var lamp_spec_shadow = shadow * max(lm_raw.a, 0.2);
    var lightmap_kept = darken * (shadow - 1.0) + 1.0;
    if (replace_outdoor) {
        let extra_darken = max(lm_raw.a - max(shadow, back_face), 0.0);
        sun_diffuse_shadow = shadow;
        sun_spec_shadow = select(max(shadow, 0.2), shadow, prop);
        // Outdoors, local static point lamps (torches, lanterns, braziers) keep their baked
        // lightmap alpha visibility and are never shadowed by the directional sun/moon shadow map.
        lamp_diffuse_shadow = lm_raw.a;
        lamp_spec_shadow = max(lm_raw.a, 0.2);
        // Zoom-independent lightmap darkening (`REALTIME_LIGHTMAP_DARKEN`) so outdoor real-time
        // world shadows keep consistent depth from over-the-shoulder through tactical view.
        lightmap_kept = 1.0 - REALTIME_LIGHTMAP_DARKEN * extra_darken;
    }
    sun_diffuse_shadow *= pom_shadow;
    sun_spec_shadow *= pom_shadow;
    if (!replace_outdoor) {
        lamp_diffuse_shadow *= pom_shadow;
        lamp_spec_shadow *= pom_shadow;
    }
    lightmap_kept *= mix(1.0, pom_shadow, 0.45);

    // The lamps and sun count where the lightmap's alpha says direct light reached (with real-time
    // directional shadows replacing baked sun visibility outdoors); the lightmap itself, and the
    // ambient colour, everywhere.
    let relief = authored_relief(dao_relief_factor(n, geometric, material.sun_direction.xyz, material.sun_direction.w > 0.0));
    var ambient = ambient_authored + dynamic_diffuse;
    if (prop) {
        // The probe in the game's space: Bevy's (x, y, z) is the game's (x, -z, y). Prop1.vsh works
        // per vertex on the vertex's normal; per pixel on the same normal here.
        let g = vec4<f32>(geometric.x, -geometric.z, geometric.y, 1.0);
        ambient += instance_irradiance(slot, idx, g) * relief;
    }
    if (omit&256u)!=0u { ambient = dynamic_diffuse; }
    // Only opaque receivers resolved by the hybrid pass exchange direct
    // diffuse. Keep probes, authored fill, lightmap RGB and dynamic lights.
    var replace_direct = false;
    @if(!ALPHA_TO_COVERAGE && !VFX_AUTHORED) {
        replace_direct = lighting_mode < -1.5 && !alpha_blended && !cutout;
    }
    var total_diffuse = max(
        srgb_to_linear_extended(
            sun_diffuse * sun_diffuse_shadow
                + lamp_diffuse * lamp_diffuse_shadow
                + lm_srgb * lightmap_kept * relief
                + ambient,
        )
            + lamp_diffuse_linear * lamp_diffuse_shadow
            + dynamic_diffuse_linear,
        vec3<f32>(0.0),
    );

    if replace_direct {
        let fill = srgb_to_linear_extended(lm_srgb * lightmap_kept * relief + ambient) + dynamic_diffuse_linear;
        var fraction = 0.55;
        if study==2u {fraction=0.80;}
        if study==3u || study==5u {fraction=1.;}
        if study==4u || study>=6u {fraction=0.;}
        if (omit&1u)!=0u {fraction=1.;}
        let share = fraction*(1.-smoothstep(14.,28.,length(to_eye)));
        total_diffuse = mix(total_diffuse, max(fill,vec3<f32>(0.)),share);
    }

    // The rim falloff the vertex shader works out (v4.w) from mml_vFalloffParams.
    let rim = rim_falloff(dot(geometric, v), material.falloff.z, material.falloff.w);

    // The room probe's cube by the eye reflected about the normal in the level's axes (Bevy's
    // (x, y, z) is the game's (x, -z, y)), at a picture of (1 - exponent / 255) x 9 (Static1's and
    // Prop1's texldl), times mml_fSpecularReflectionMult.
    let n_game = game_axes(n);
    let v_game = game_axes(v);
    let r_game = 2.0 * dot(n_game, v_game) * n_game - v_game;
    let lod = (1.0 - exponent / 255.0) * 9.0;
    let reflection_authored = sample_reflection_level(slot, r_game, lod).rgb * material.misc.y * dao_env_fresnel_boost(n, v, exponent);
    let rim_linear = srgb_to_linear_extended(vec3<f32>(rim)).x;
    let total_specular = max(
        srgb_to_linear_extended(
            ((sun_specular * sun_spec_shadow + lamp_specular * lamp_spec_shadow + dynamic_specular) * 3.0
                + reflection_authored) * rim,
        )
            + (lamp_specular_linear * lamp_spec_shadow + dynamic_specular_linear) * (1.5 * rim_linear),
        vec3<f32>(0.0),
    );

    var colour = total_specular * mask.rgb + total_diffuse * decal.rgb;
    @if(DAO_PBR) {
        if (use_pbr) {
            // Keep the same lightmap, local-light visibility and parallax shadows as the stock shader.
            let ao = mask_raw.r;
            let root = lm_srgb * lightmap_kept * relief + ambient - dynamic_diffuse;
            let ambient_irradiance = srgb_to_linear_extended(root);
            let specular_weight = select(1.0, 1.0 - weights.r, material.variant.w > 1.5);
            var reflection = material.misc.y * specular_weight;
            if (!prop) {
                reflection *= reflection_share(slot, surface.roughness, n, total_diffuse, material.misc.y);
            }
            let indirect = indirect_light(slot, surface, ao, n, v, ambient_irradiance * (1.0 - weights.g), reflection);
            // The game's own light sum, less its indirect part, which the baked AO shades.
            let direct_irradiance = total_diffuse - ambient_irradiance;
            // The highlights take the visibility of the diffuse light, which the game applies to the lights' roots. It lets a
            // fifth of its own highlight through where the light is blocked, which its dark highlight maps hide.
            let specular = (pbr_sun * highlight_visibility(sun_diffuse_shadow, prop) + pbr_lamps * highlight_visibility(lamp_diffuse_shadow, prop)
                + pbr_dynamic) * specular_weight;
            // Some atlases carry painted detail in their native diffuse and highlight. Preserve it only where requested.
            let reflected = indirect + specular;
            let retained = max(total_specular * mask.rgb - reflected, vec3<f32>(0.0)) * weights.b;
            let diffuse = mix(direct_irradiance, total_diffuse * ao, weights.g) * surface.diffuse;
            colour = max(diffuse + reflected + retained, vec3<f32>(0.0));
        }
    }
    if lighting_mode < -1.5 {
        var profile = native_profile(highlight.rgb,exponent);
        @if(DAO_PBR) {
            if use_pbr { profile = hybrid_profile(surface.roughness,1.,mask_raw.b); }
        }
        receiver_alpha = hybrid_alpha(n,profile+select(0u,17u,replace_direct));
        // A transparent pane must keep its blend alpha. Strengthen only
        // the existing, view-dependent probe at grazing angles.
        if alpha_blended {
            let gloss = f32(profile%5u)*0.25;
            colour += mask.rgb*srgb_to_linear_extended(reflection_authored)*gloss*pow(1.-saturate(dot(n,v)),3.);
        }
    }
    if replace_direct && (study==3u || study==5u) {
        // Render a chromatic irradiance guide. Do not guess a unique
        // direct/indirect split from a three-channel lightmap.
        let guide = srgb_to_linear_extended(lm_srgb*relief + ambient)+dynamic_diffuse_linear;
        let near = 1.-smoothstep(14.,28.,length(to_eye));
        let weight = select(0.82,0.19,study==5u);
        let reference = decal.rgb*(weight*max(guide,vec3<f32>(0.))+vec3<f32>(select(0.016,0.075,study==5u)));
        colour=mix(colour,reference+total_specular*mask.rgb*0.45,near);
    }
    if relight { colour = decal.rgb; }
    if study>=8u && !alpha_blended && inspect!=3u && inspect!=4u && inspect!=9u {
        if study==12u && !prop && (omit&4u)==0u {
            let q=in.uv_b*inst_lm_scale.zw+inst_lm_scale.xy;
            let span=inst_lm_scale.zw*0.012;
            let guide=0.25*(sample_lightmap(slot,q+span,inst_lm_scale).rgb+sample_lightmap(slot,q-span,inst_lm_scale).rgb+
                sample_lightmap(slot,q+vec2<f32>(span.x,-span.y),inst_lm_scale).rgb+
                sample_lightmap(slot,q+vec2<f32>(-span.x,span.y),inst_lm_scale).rgb);
            colour*=clamp(vec3<f32>(0.48)+guide*1.7,vec3<f32>(0.48),vec3<f32>(1.9));
        }
        if prop && (omit&8u)==0u {
            let flux=srgb_to_linear_extended(sample_emissive(slot,uv).rgb);
            if max(flux.x,max(flux.y,flux.z))>0.012 {
                colour=flux+decal.rgb*0.04;
                receiver_alpha=-2.;
            }
        }
    } else if (prop && (omit&8u)==0u) {
        colour += srgb_to_linear_extended(sample_emissive(slot, uv).rgb);
    }

    if inspect==3u {return vec4<f32>(srgb_to_linear_extended(lm_raw.rgb),-1.);}
    if inspect==4u {return vec4<f32>(select(vec3<f32>(0.),srgb_to_linear_extended(sample_emissive(slot,uv).rgb),prop),-1.);}
    if inspect==9u {return vec4<f32>(srgb_to_linear_extended(ambient_authored),-1.);}
    let out_alpha = select(alpha, material.misc.x, variant == 0u || variant == 4u || variant == 7u);
    return finish(slot, material, colour, to_eye, out_alpha, alpha_blended, inst_tint_factors, a2c_cov, out_fw);
}
