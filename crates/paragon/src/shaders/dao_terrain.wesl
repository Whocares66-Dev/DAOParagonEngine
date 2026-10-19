// The game's ground shader out of doors, Terrain1.psh (Terrain.mat's "HighLod" semantic, with
// Terrain1.vsh), ported from the listings elgara-agent's tools made of the game's own
// (DAOElgaraShaders, build/scratch/fog/terrain1.psh.txt and terrain1.vsh.txt, the fxc dump with
// its constant table, read 2026-10-18). Its registers, where it reads them, are named beside each
// line.
//
// A tile's ground is painted from the level's palette, an atlas of up to eight textures (cols x
// rows cells, each with a border), by three masks over the tile: MaskV's red, green and blue each
// name a palette layer (0 to 7, as k * 2/15), and MaskA and MaskA2 hold the eight layers' weights,
// of which the three named are taken and made to sum to one. Each layer is tiled over the tile by
// its own scale (mml_mUVScaleValues, eight numbers) and sampled with the slopes of its own tiling,
// so its mipmaps follow the tiling and not the wrap. The normal comes the same way from the normal
// palette (x in alpha, y in green). The light is the sun alone (no lamp lights the ground) plus the
// area's ambient, both by the lightmap's alpha squared, and the lightmap's colour; then the fog.
//
// The game works in gamma space: textures bound as stored, the colour turned linear at the end.
//
// Departures, marked: the game samples its second and third layers without the slopes (texld, the
// wrap's seams taking the smallest mipmap); here all three take their own. MaskV is read as its
// texels are (textureLoad): a filtered layer number between two would name no layer. Terrain1.vsh's
// tangent frame (its tangent and binormal inputs) is made here from the slopes of the place and
// the texture coordinates.
//
// The sun's shadow maps (smpShadowPartition1 and 2) are Bevy's cascades of a shadow-only sun, drawn
// from the figures alone as the game's are (shadow.rs). Not yet: the depth for depth of field (oC1). The specular the listing reckons (per-layer colours, mml_vSpecularColor, the
// probe's cube) is multiplied by Terrain1.vsh's TEXCOORD6.w, a literal 0: the ground has none.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, lights};
import bevy_pbr::render::shadows::fetch_directional_shadow;

struct DaoTerrain {
    lightmap_offset_scale: vec4<f32>, // c27, mml_vLightmapOffsetAndScale
    ambient: vec4<f32>,               // Terrain1.vsh's COLOR: g_vLightParams[4] + mml_vTintAddValue
    sun_direction: vec4<f32>,         // c19, g_vLightParams[2], the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,             // c20, g_vLightParams[3]
    palette_dimensions: vec4<f32>,    // c28: a cell's width and height, the columns and rows
    palette_parameters: vec4<f32>,    // c29: the border's width and height, the inside's width and height
    uv_scale: array<vec4<f32>, 2>,    // c23, c24: mml_mUVScaleValues' first two rows, the eight layers'
    fog_colour: vec4<f32>,            // c21, mml_vFogParams[0]: rgb, w the intensity squared
    fog: vec4<f32>,                   // c22.x one less the cap; y 1 where the level has fog
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoTerrain;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var palette_texture: texture_2d<f32>;   // s0, smpDecal
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var palette_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var lightmap_texture: texture_2d<f32>;  // s1
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var lightmap_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var mask_v_texture: texture_2d<f32>;    // s2
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var mask_v_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var mask_a_texture: texture_2d<f32>;    // s3
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var mask_a_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var mask_a2_texture: texture_2d<f32>;   // s4
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var mask_a2_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var normal_texture: texture_2d<f32>;   // s5, smpNormalMapPalette
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var normal_sampler: sampler;

// c30, c31, c32.x: which of the eight layers a mask value names, as eight ones and noughts
// (|v - k * 2/15| < 1/16).
struct Pick {
    low: vec4<f32>,
    high: vec4<f32>,
};

fn pick(v: f32) -> Pick {
    let step = 2.0 / 15.0;
    let k = vec4<f32>(0.0, 1.0, 2.0, 3.0) * step;
    var p: Pick;
    p.low = select(vec4<f32>(0.0), vec4<f32>(1.0), abs(v - k) < vec4<f32>(0.0625));
    p.high = select(vec4<f32>(0.0), vec4<f32>(1.0), abs(v - (k + 4.0 * step)) < vec4<f32>(0.0625));
    return p;
}

// A layer's scale (c23, c24 by the pick) and its weight (MaskA and MaskA2 by the pick).
fn scale_of(p: Pick) -> f32 {
    return dot(material.uv_scale[0], p.low) + dot(material.uv_scale[1], p.high);
}

fn weight_of(p: Pick, a: vec4<f32>, a2: vec4<f32>) -> f32 {
    return dot(a, p.low) + dot(a2, p.high);
}

// The corner of a layer's cell in the palette: its column the whole of v * columns, its row the
// whole of what is left times the rows; each by the cell's size, and the border added (c28, c29).
fn cell_of(v: f32) -> vec2<f32> {
    let d = material.palette_dimensions;
    let p = material.palette_parameters;
    let across = v * d.z;
    let column = floor(across);
    let row = floor(fract(across) * d.w);
    return vec2<f32>(column * d.x + p.x, row * d.y + p.y);
}

struct Layer {
    colour: vec4<f32>,
    normal: vec2<f32>,
};

fn layer(v: f32, uv: vec2<f32>, ddx_uv: vec2<f32>, ddy_uv: vec2<f32>) -> Layer {
    let p = pick(v);
    let scale = scale_of(p);
    let inside = material.palette_parameters.zw;
    let at = fract(uv * scale) * inside + cell_of(v);
    let gx = ddx_uv * inside * scale;
    let gy = ddy_uv * inside * scale;
    var out: Layer;
    out.colour = textureSampleGrad(palette_texture, palette_sampler, at, gx, gy);
    let n = textureSampleGrad(normal_texture, normal_sampler, at, gx, gy);
    out.normal = vec2<f32>(n.a, n.g);
    return out;
}

fn gamma_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

// The sun's shadow, 1 where it reaches and 0 in a figure's shade (shadow.rs): the two maps
// smpShadowPartition1 and 2 of the listing, here Bevy's two cascades of the shadow-only sun (the
// engine's fit and filter are not read yet; shadow.rs says what stands in), the far one faded out
// over the last quarter of its reach as g_vShadowData[7].w and [8] do. 1 where there is no sun.
const SHADOW_REACH: f32 = 30.0;

fn sun_shadow(p: vec3<f32>, normal: vec3<f32>, frag: vec2<f32>) -> f32 {
    if (lights.n_directional_lights == 0u) {
        return 1.0;
    }
    let world = vec4<f32>(p, 1.0);
    let view_z = dot(
        vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z),
        world,
    );
    let lit = fetch_directional_shadow(0u, world, normal, view_z, frag);
    return mix(1.0, lit, saturate((SHADOW_REACH + view_z) / (0.25 * SHADOW_REACH)));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;                                     // v2: the tile's one set of coordinates
    let size = vec2<f32>(textureDimensions(mask_v_texture));
    let texel = clamp(vec2<i32>(uv * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
    let mask_v = textureLoad(mask_v_texture, texel, 0);
    let mask_a = textureSample(mask_a_texture, mask_a_sampler, uv);   // r10
    let mask_a2 = textureSample(mask_a2_texture, mask_a2_sampler, uv); // r4

    let ddx_uv = dpdx(uv);
    let ddy_uv = dpdy(uv);
    let a = layer(mask_v.r, uv, ddx_uv, ddy_uv);
    let b = layer(mask_v.g, uv, ddx_uv, ddy_uv);
    let c = layer(mask_v.b, uv, ddx_uv, ddy_uv);
    var w = vec3<f32>(
        weight_of(pick(mask_v.r), mask_a, mask_a2),
        weight_of(pick(mask_v.g), mask_a, mask_a2),
        weight_of(pick(mask_v.b), mask_a, mask_a2),
    );
    w = w / max(w.x + w.y + w.z, 0.0001);              // rcp of their sum
    let albedo = a.colour * w.x + b.colour * w.y + c.colour * w.z; // r0

    // The normal in the tile's frame, then the world's (the frame from the slopes here).
    let nm = (a.normal * w.x + b.normal * w.y + c.normal * w.z) * 2.0 - 1.0;
    let geometric = normalize(in.world_normal);        // v3
    let p = in.world_position.xyz;
    let dp_dx = dpdx(p);
    let dp_dy = dpdy(p);
    let across = cross(dp_dy, geometric);
    let up = cross(geometric, dp_dx);
    let tangent = across * ddx_uv.x + up * ddy_uv.x;   // v5's way: along u
    let binormal = across * ddx_uv.y + up * ddy_uv.y;  // v4's way: along v
    let frame = inverseSqrt(max(max(dot(tangent, tangent), dot(binormal, binormal)), 1e-12));
    let nz = sqrt(max(1.0 - dot(nm, nm), 0.0));
    let n = normalize(nz * geometric + nm.x * tangent * frame + nm.y * binormal * frame);

    // The sun and the ambient, by the lightmap's alpha squared (the shadow taken as 1), and the
    // lightmap's colour.
    var lit = material.ambient.rgb;                    // v0
    if (material.sun_direction.w > 0.0) {
        lit += max(dot(n, -material.sun_direction.xyz), 0.0) * material.sun_color.rgb;
    }
    let lightmap_uv = uv * material.lightmap_offset_scale.zw + material.lightmap_offset_scale.xy;
    let lightmap = textureSample(lightmap_texture, lightmap_sampler, lightmap_uv); // r3
    // Terrain1.psh's Sh: the maps' shadow, none on what faces away from the sun; it lowers the sun's light
    // and the bake by 15 percent of itself (0.15 + 0.35 sat(g_vCameraPosition.w), whose w is 0).
    let shadow = max(sun_shadow(p, geometric, in.position.xy), 1.0 - saturate(dot(n, -material.sun_direction.xyz) * 10.0));
    var colour = (lit * lightmap.a * (shadow * lightmap.a) + lightmap.rgb * mix(1.0, shadow, 0.15)) * albedo.rgb;

    if (material.fog.y > 0.0) {
        let to_eye = view.world_position - p;
        let kept = max(min(exp(-dot(to_eye, to_eye) * material.fog_colour.w), 1.0), material.fog.x);
        colour = material.fog_colour.rgb + kept * (colour - material.fog_colour.rgb);
    }
    return vec4<f32>(gamma_to_linear(colour), 1.0);
}
