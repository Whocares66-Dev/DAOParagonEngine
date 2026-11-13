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

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions::get_tag;
import bevy_pbr::render::mesh_view_bindings::{view, lights};
import paragon::render::shaders::dao_shadow::sun_shadow_taps;

const PI: f32 = 3.14159274;

struct DaoStatic {
    ambient: vec4<f32>,               // g_vLightParams[4]: the area's ambient colour
    sun_direction: vec4<f32>,         // g_vLightParams[2], the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,             // g_vLightParams[3]
    tint: vec4<f32>,                  // mml_vTintColor
    falloff: vec4<f32>,               // mml_vFalloffParams
    // x mml_fOpacityMultiplier, y mml_fSpecularReflectionMult,
    // w g_vCameraPosition.w (how far the dynamic shadow darkens the lightmap)
    misc: vec4<f32>,
    // x: which of the game's shaders: 0 Static1, 1 Static1_Alpha, 2 Static1_Punch, 3 Black,
    // 4 Prop1, 5 PropAlpha1, 6 Prop1_Punch, 7 Static1_Relief, 8 Static3, 9 Static3_Alpha; y: mml_fReliefAspect;
    // z: the model, 0 the SM3 listings, 1 Static1_Fast.psh, 2 the SM2 shaders
    variant: vec4<f32>,
    fog_colour: vec4<f32>, // mml_vFogParams[0]: rgb, and w the intensity squared
    fog: vec4<f32>,        // mml_vFogParams[1].x: one less the cap; y 1 where the level has fog
    // g_vLightParams[9] (place, reach) and [11] (colour; w 1 where there is one)
    dynamic_light: array<vec4<f32>, 2>,
    // The pass state's alpha test (ALPHATESTENABLE, ALPHAFUNC, ALPHAREF): x the function's code (26 never, 27 less,
    // 28 equal, 29 less or equal, 30 greater, 31 not equal, 32 greater or equal, 33 always), y the reference over 255,
    // z 1 where there is a test.
    alpha_test: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoStatic;

// What the game sets per draw on the mesh drawn rather than on its material (material.rs's `StaticInstance`): a row of the
// buffer, found by the mesh's tag.
struct StaticInstance {
    lightmap_offset_scale: vec4<f32>, // mml_vLightmapOffsetAndScale: u and v offset, u and v scale
    // The point lights the engine chose for this object: place and reach, colour
    // (g_vLightParams[0]/[1], [5]/[6], [7]/[8]).
    light_position_reach: array<vec4<f32>, 4>,
    light_color: array<vec4<f32>, 4>,
    // The probe's irradiance, rows of the red, then green, then blue matrix (g_mLightParams).
    irradiance: array<vec4<f32>, 12>,
    lamp_count: vec4<f32>, // x: the point lights given
};
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var<storage, read> instances: array<StaticInstance>;
var<private> inst: StaticInstance;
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

// What a light adds: diffuse in xyz of the first, the highlight in the second. The game's
// highlight counts only where the surface faces the light (its cmp on N.L).
struct Lit {
    diffuse: vec3<f32>,
    specular: vec3<f32>,
};

fn light(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, exponent: f32) -> Lit {
    var out: Lit;
    let n_dot_l = dot(n, l);
    if (n_dot_l >= 0.0) {
        let h = normalize(v + l);
        out.diffuse = n_dot_l * colour;
        out.specular = pow(max(dot(n, h), 0.0), exponent) * colour;
    } else {
        out.diffuse = vec3<f32>(0.0);
        out.specular = vec3<f32>(0.0);
    }
    return out;
}

// n^T M n for one of the probe's matrices, rows at `first`; n = (normal, 1) in the game's space.
fn irradiance(first: u32, n: vec4<f32>) -> f32 {
    let m = inst.irradiance;
    let row = n.x * m[first] + n.y * m[first + 1u] + n.z * m[first + 2u] + m[first + 3u];
    return dot(row, n);
}

// The fog a surface takes (Static1.psh's and Static3.psh's last lines).
fn fogged(colour: vec3<f32>, to_eye: vec3<f32>) -> vec3<f32> {
    if (material.fog.y > 0.0) {
        let d2 = dot(to_eye, to_eye);
        let kept = max(min(exp(-d2 * material.fog_colour.w), 1.0), material.fog.x);
        return material.fog_colour.rgb + kept * (colour - material.fog_colour.rgb);
    }
    return colour;
}

// SM2's diffuse term: the half-lambert squared (`mad_pp x, 0.5, 0.5` then `mul_sat_pp x, x`; SM2_Static3.vsh's `min` 1).
fn half_lambert_squared(n_dot_l: f32) -> f32 {
    let h = n_dot_l * 0.5 + 0.5;
    return saturate(h * h);
}

// The lamp's reach falloff, cos^2 of a quarter turn over it (every listing's sincos).
fn lamp_fall(i: u32, p: vec3<f32>) -> f32 {
    let to_light = inst.light_position_reach[i].xyz - p;
    let d = max(length(to_light), 0.001);
    let fall = cos(saturate(d / inst.light_position_reach[i].w) * PI * 0.5);
    return fall * fall;
}

// The tint, the fog and the alpha test at the end of every listing: a divide by one less the tint's colour, then its
// alpha takes away; the fog; the opacity or the texture's alpha as the alpha.
fn finish(colour_in: vec3<f32>, to_eye: vec3<f32>, out_alpha: f32) -> vec4<f32> {
    var colour = saturate(colour_in / (vec3<f32>(1.0) - material.tint.rgb));
    colour = colour * (1.0 - material.tint.a);
    colour = fogged(colour, to_eye);
    if (alpha_test_discards(out_alpha)) {
        discard;
    }
    return vec4<f32>(colour, out_alpha);
}

// Static1_Relief.psh's walk (lines 83-118 of its listing): where the surface is seen through the
// height map. `eye` is Static1_Relief.vsh's TEXCOORD6, the vector to the eye in the tangent frame
// and in w one less the cosine to the normal; `depth` is the distance along the view axis (TEXCOORD5.w).
fn relief_uv(uv: vec2<f32>, eye: vec4<f32>, depth: f32) -> vec2<f32> {
    // The depth of the relief fades out from 2 to 9 m: 0.05 near, smoothstep to nothing.
    let fade = saturate((depth - 2.0) / 7.0);
    let scale = (1.0 - fade * fade * (3.0 - 2.0 * fade)) * 0.05;
    if (scale <= 0.0) {
        return uv;
    }
    let e = eye.xyz / length(eye); // dp4 v6, v6: the w counts in the length, as the game's does
    let slope = e.xy * (scale / e.z);
    let shift = vec2<f32>(slope.x, slope.y * material.variant.y); // mml_fReliefAspect on y
    var found = uv + shift * 0.5;
    var march = vec3<f32>(-shift / 3.0, -1.0 / 3.0);
    var level = 1.0;
    for (var i = 0; i < 6; i++) {
        let next = found + march.xy;
        let next_level = level + march.z;
        let height = textureSampleLevel(relief_texture, relief_sampler, next, 0.0).x;
        if (height <= next_level) {
            found = next;
            level = next_level;
        } else {
            march = march * 0.5;
        }
    }
    return found;
}

// The pixel shader's alpha test (the render state's, after the shader's own texkill): the alpha as 8 bits against the
// reference.
fn alpha_test_discards(alpha: f32) -> bool {
    if (material.alpha_test.z == 0.0) {
        return false;
    }
    let a = u32(round(saturate(alpha) * 255.0));
    let r = u32(round(material.alpha_test.y * 255.0));
    let function = u32(material.alpha_test.x);
    var passes = true;
    if (function == 26u) {
        passes = false;
    } else if (function == 27u) {
        passes = a < r;
    } else if (function == 28u) {
        passes = a == r;
    } else if (function == 29u) {
        passes = a <= r;
    } else if (function == 30u) {
        passes = a > r;
    } else if (function == 31u) {
        passes = a != r;
    } else if (function == 32u) {
        passes = a >= r;
    }
    return !passes;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    inst = instances[get_tag(in.instance_index)];
    let variant = u32(material.variant.x);
    let prop = variant == 4u || variant == 5u || variant == 6u;
    if (variant == 3u) {
        if (alpha_test_discards(1.0)) {
            discard;
        }
        return vec4<f32>(0.0, 0.0, 0.0, 1.0); // Black.psh
    }
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;           // v4.xyz, the vertex shader's c17 - position
    let v = normalize(to_eye);
    let geometric = normalize(in.world_normal);    // v1
    let t = normalize(in.world_tangent.xyz);
    let b = cross(geometric, t) * in.world_tangent.w;

    // Static1_Relief: the uv every texture but the lightmap is read at.
    var uv = in.uv;
    if (variant == 7u) {
        let view_z = dot(
            vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
            vec4<f32>(p, 1.0),
        );
        let eye = vec4<f32>(dot(t, to_eye), dot(b, to_eye), dot(geometric, to_eye), 1.0 - dot(geometric, v));
        uv = relief_uv(in.uv, eye, abs(view_z));
    }

    // The diffuse half a mip sharper than the rest: the game sets smpDecal's MIPMAPLODBIAS to -0.5 (the normal map's 0;
    // elgara-agent's capture of the unmodified game's static draws, capture.frieze.jsonl, 2026-10-20; issue #105).
    let decal = textureSampleBias(decal_texture, decal_sampler, uv, -0.5);
    // Static1_Punch's and Prop1_Punch's texkill: gone where the texture's alpha times the opacity
    // is under 0.3.
    let alpha = decal.a * material.misc.x;
    if ((variant == 2u || variant == 6u) && alpha < 0.3) {
        discard;
    }

    let model = u32(material.variant.z);
    let sm2 = model == 2u;
    let fast = model == 1u;
    if (variant == 8u || variant == 9u) {
        // Static3.psh: lightmap, ambient, and the lamps' and sun's diffuse (Static3.vsh's COLOR0) by
        // the lightmap's alpha, times the diffuse texture; the tint is a lerp towards its colour. Static3_Alpha.psh
        // writes the texture's alpha times the opacity, not the opacity.
        let lm = textureSample(lightmap_texture, lightmap_sampler, in.uv_b * inst.lightmap_offset_scale.zw + inst.lightmap_offset_scale.xy);
        var vertex = vec3<f32>(0.0);
        let sun_on = select(0.0, 1.0, material.sun_direction.w > 0.0);
        if (sm2) {
            // SM2_Static3.vsh: the first lamp and the sun, each by the half-lambert squared.
            if (inst.lamp_count.x >= 1.0) {
                let to_light = inst.light_position_reach[0].xyz - p;
                vertex += half_lambert_squared(dot(geometric, normalize(to_light))) * lamp_fall(0u, p) * inst.light_color[0].rgb;
            }
            vertex += half_lambert_squared(dot(geometric, -material.sun_direction.xyz)) * material.sun_color.rgb * sun_on;
        } else {
            for (var i = 0u; i < min(u32(inst.lamp_count.x), 2u); i++) {
                let to_light = inst.light_position_reach[i].xyz - p;
                vertex += saturate(dot(geometric, normalize(to_light))) * lamp_fall(i, p) * inst.light_color[i].rgb;
            }
            vertex += saturate(dot(geometric, -material.sun_direction.xyz)) * material.sun_color.rgb * sun_on;
        }
        var lit = (lm.rgb + material.ambient.rgb + lm.a * vertex) * decal.rgb;
        lit = mix(lit, material.tint.rgb, material.tint.a);
        let out_alpha = select(material.misc.x, alpha, variant == 9u);
        if (alpha_test_discards(out_alpha)) {
            discard;
        }
        return vec4<f32>(fogged(lit, to_eye), out_alpha);
    }

    if (sm2) {
        // The SM2 listings of Static1, Static1_Alpha, Static1_Punch, Static1_Relief, Prop1, Prop1_Punch and PropAlpha1.
        let mask = textureSample(specular_texture, specular_sampler, uv);
        let power = mask.a * 255.0 + 1.0;
        var lights = vec3<f32>(0.0);
        if (inst.lamp_count.x >= 1.0) {
            let to_light = inst.light_position_reach[0].xyz - p;
            lights += half_lambert_squared(dot(geometric, normalize(to_light))) * lamp_fall(0u, p) * inst.light_color[0].rgb;
        }
        if (material.sun_direction.w > 0.0) {
            lights += half_lambert_squared(dot(geometric, -material.sun_direction.xyz)) * material.sun_color.rgb;
        }
        var lit: vec3<f32>;
        var emissive = vec3<f32>(0.0);
        if (prop) {
            // Prop1.vsh's COLOR (v1): the ambient and the probe's irradiance, no lightmap, the lights whole.
            let g = vec4<f32>(geometric.x, -geometric.z, geometric.y, 1.0);
            let probe = vec3<f32>(irradiance(0u, g), irradiance(4u, g), irradiance(8u, g));
            lit = lights + material.ambient.rgb + probe;
            emissive = textureSample(emissive_texture, emissive_sampler, in.uv).rgb;
        } else {
            let lightmap = textureSample(lightmap_texture, lightmap_sampler, in.uv_b * inst.lightmap_offset_scale.zw + inst.lightmap_offset_scale.xy);
            lit = lights * lightmap.a + lightmap.rgb + material.ambient.rgb;
        }
        let rim_edge = 1.0 - dot(geometric, v);
        let rim_start = 1.0 - material.falloff.z;
        let rim_s = saturate((rim_edge - rim_start) / (1.0 - rim_start));
        let rim_sm2 = rim_s * rim_s * (3.0 - 2.0 * rim_s) * material.falloff.w;
        let n_game = vec3<f32>(geometric.x, -geometric.z, geometric.y);
        let v_game = vec3<f32>(v.x, -v.z, v.y);
        let r_game = 2.0 * dot(n_game, v_game) * n_game - v_game;
        let cube = textureSampleBias(reflection_texture, reflection_sampler, r_game, 8.49435329 - log2(power)).rgb * material.misc.y;
        let colour_sm2 = lit * decal.rgb + emissive + mask.rgb * cube * rim_sm2 * 1.5;
        let sm2_alpha = select(alpha, material.misc.x, variant == 0u || variant == 4u || variant == 7u);
        return finish(colour_sm2, to_eye, sm2_alpha);
    }

    // The normal map keeps x in alpha and y in green (r1.xy = r1.wy * 2 - 1), z made up to length 1;
    // x runs along the tangent (v3) and y along the binormal (v2).
    let nm = textureSample(normal_texture, normal_sampler, uv);
    let nx = nm.a * 2.0 - 1.0;
    let ny = nm.g * 2.0 - 1.0;
    let nz = sqrt(max(1.0 - nx * nx - ny * ny, 0.0));
    let n = normalize(nz * geometric + nx * t + ny * b);

    let mask = textureSample(specular_texture, specular_sampler, uv);
    let exponent = mask.a * 255.0 + 1.0;           // r1.w

    // The point lights: cos^2 of a quarter turn over the reach, by N.L, and a Blinn highlight.
    var diffuse = vec3<f32>(0.0);
    var specular = vec3<f32>(0.0);
    let count = u32(inst.lamp_count.x);
    for (var i = 0u; i < count; i++) {
        let to_light = inst.light_position_reach[i].xyz - p;
        let d = max(length(to_light), 0.001);
        let fall = cos(saturate(d / inst.light_position_reach[i].w) * PI * 0.5);
        let lit = light(n, v, to_light / d, inst.light_color[i].rgb, exponent);
        diffuse += fall * fall * lit.diffuse;
        // Static1_Fast.psh works out no highlight for the lamps.
        if (!fast) {
            specular += fall * fall * lit.specular;
        }
    }
    if (material.sun_direction.w > 0.0) {
        let lit = light(n, v, -material.sun_direction.xyz, material.sun_color.rgb, exponent);
        diffuse += lit.diffuse;
        specular += lit.specular;
    }
    var dynamic_diffuse = vec3<f32>(0.0);
    var dynamic_specular = vec3<f32>(0.0);
    // A mesh with no dynamic light has both registers zeroed (LightState::Fill, 0x0046B504-0x0046B53E): no reach.
    if (material.dynamic_light[0].w > 0.0) {
        let to_light = material.dynamic_light[0].xyz - p;
        let d = max(length(to_light), 0.001);
        let fall = cos(saturate(d / material.dynamic_light[0].w) * PI * 0.5);
        let lit = light(n, v, to_light / d, material.dynamic_light[1].rgb, exponent);
        dynamic_diffuse = fall * fall * lit.diffuse;
        if (!fast) {
            dynamic_specular = fall * fall * lit.specular;
        }
    }

    // The dynamic shadow, from the sun's maps, is 1 until they're drawn; the game never shadows a
    // surface facing away from the sun (r2.x = max(shadow, 1 - saturate(N.-sun * 10))).
    let shadow = max(sun_shadow_taps(p, fast), 1.0 - saturate(dot(n, -material.sun_direction.xyz) * 10.0));
    let lightmap_uv = in.uv_b * inst.lightmap_offset_scale.zw + inst.lightmap_offset_scale.xy;
    // A prop has no lightmap: its lamps and sun count whole, as under a lightmap of alpha 1 and no
    // colour (Prop1.psh adds them to the ambient straight, and its highlight is not lowered).
    let lightmap = select(textureSample(lightmap_texture, lightmap_sampler, lightmap_uv), vec4<f32>(0.0, 0.0, 0.0, 1.0), prop);
    let darken = saturate(material.misc.w) * 0.35 + 0.15;
    let lightmap_kept = darken * (shadow - 1.0) + 1.0;

    // The lamps and sun count where the lightmap's alpha says the sun reached; the lightmap itself,
    // and the ambient colour, everywhere.
    var ambient = material.ambient.rgb + dynamic_diffuse;
    if (prop) {
        // The probe in the game's space: Bevy's (x, y, z) is the game's (x, -z, y). Prop1.vsh works
        // per vertex on the vertex's normal; per pixel on the same normal here.
        let g = vec4<f32>(geometric.x, -geometric.z, geometric.y, 1.0);
        ambient += vec3<f32>(irradiance(0u, g), irradiance(4u, g), irradiance(8u, g));
    }
    let total_diffuse = diffuse * shadow * lightmap.a + lightmap.rgb * lightmap_kept + ambient;

    // The rim falloff the vertex shader works out (v4.w) from mml_vFalloffParams.
    let edge = 1.0 - dot(geometric, v);
    let start = 1.0 - material.falloff.z;
    let s = saturate((edge - start) / (1.0 - start));
    let rim = s * s * (3.0 - 2.0 * s) * material.falloff.w;

    // The room probe's cube by the eye reflected about the normal in the level's axes (Bevy's
    // (x, y, z) is the game's (x, -z, y)), at a picture of (1 - exponent / 255) x 9 (Static1's and
    // Prop1's texldl), times mml_fSpecularReflectionMult.
    let n_game = vec3<f32>(n.x, -n.z, n.y);
    let v_game = vec3<f32>(v.x, -v.z, v.y);
    let r_game = 2.0 * dot(n_game, v_game) * n_game - v_game;
    let lod = (1.0 - exponent / 255.0) * 9.0;
    let reflection = textureSampleLevel(reflection_texture, reflection_sampler, r_game, lod).rgb * material.misc.y;
    let total_specular = (specular * shadow * max(lightmap.a, 0.2) + dynamic_specular) * 3.0 + reflection;

    var colour = total_specular * mask.rgb * rim + total_diffuse * decal.rgb;
    if (prop) {
        colour += textureSample(emissive_texture, emissive_sampler, in.uv).rgb;
    }

    // The tint: a divide by one less its colour, then its alpha takes away.
    colour = saturate(colour / (vec3<f32>(1.0) - material.tint.rgb));
    colour = colour * (1.0 - material.tint.a);
    colour = fogged(colour, to_eye);

    // Static1 writes the opacity multiplier as its alpha; the variants the texture's alpha by it.
    let out_alpha = select(alpha, material.misc.x, variant == 0u || variant == 4u || variant == 7u);
    if (alpha_test_discards(out_alpha)) {
        discard;
    }
    return vec4<f32>(colour, out_alpha);
}
