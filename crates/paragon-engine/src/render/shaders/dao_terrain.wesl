// Terrain3.psh with Terrain3.vsh (Terrain.mat's LowLod, and HighLod at graphics detail 1) and SM2_Terrain3.psh with
// SM2_Terrain3.vsh (every terrain semantic at detail 0) are the same painting with the lightmap and one light in its
// place (`terrain3`, below; DAOElgaraShaders' tools/shader_hlsl.py over the install's shaders.erf, read 2026-11-03): no
// normal map, no highlight, no ambient (the vertex shader's COLOR, c4 + mml_vTintAddValue, is written and the pixel
// shader never reads it).
//
// The game's ground shader out of doors: Terrain1.psh with Terrain2.vsh (Terrain.mat's "HighLod" draw: the SM3
// block with Detail="MEDIUM" is Terrain2.vsh with Terrain1.psh, the first block, and detail 3 takes it as detail 2
// does: `MaterialLogicBlock::TestsPass` 0x00507280 admits a block of its own level or any lower).
// Ported from the listing elgara-agent's tools made of the game's own pixel shader (DAOElgaraShaders,
// build/scratch/fog/terrain1.psh.txt, the fxc dump with its constant table, read 2026-10-18); the vertex shader's
// outputs as reviewed on #370 (o8.w the specular's fade, v1 the tint). Its registers, where it reads them, are named
// beside each line.
//
// A tile's ground is painted from the level's palette, an atlas of up to eight textures (cols x
// rows cells, each with a border), by three masks over the tile: MaskV's red, green and blue each
// name a palette layer (0 to 7, as k * 2/15), and MaskA and MaskA2 hold the eight layers' weights,
// of which the three named are taken and made to sum to one. Each layer is tiled over the tile by
// its own scale (mml_mUVScaleValues, eight numbers). The first layer is sampled with the slopes of its own tiling,
// so its mipmaps follow the tiling and not the wrap, except that its normal is read (listing line 119, texldd
// r8, r6, s5, r3, r3) with the x slope as both gradients; the second and third by the hardware's own slopes (texld),
// the wrap's seams taking the smallest mipmap. The normal comes the same way from the normal palette (x in alpha,
// y in green). Terrain2.vsh lights the vertices with one static lamp. Terrain1.psh adds the lightmap and the tint
// (Terrain2.vsh's v1, c4 + mml_vTintAddValue) added after; then the specular, then the fog.
//
// The specular (listing lines 165-201, 263-273): the layers' mml_vSpecularColor by the raw masks (MaskA and MaskA2),
// its power 255 w + 1; the sun's Blinn lobe times 3 plus the probe's cube at the lod 9 (1 - power / 255), times the
// colour, the palette's alpha, 0.25 + 0.75 (shadow lightmap alpha), and Terrain2.vsh's o8.w = 1 - sat((d - 32) / 32)
// with d the eye's distance: whole to 32 m, gone at 64. Per pixel here, per vertex in the game.
//
// DATerrain.sta clamps the palette, normal palette, masks and lightmap: the coordinates are held half a texel in,
// which is what clamping does at the base level of a bilinear read (the textures here are bound with Repeat).
//
// The game works in gamma space: textures bound as stored, the colour written as it is (frame_space.rs).
//
// Departures, marked: MaskV is read as its texels are (textureLoad): a filtered layer number between two would
// name no layer. The binormal is the tile's tangent crossed with its normal on the side the file's binormal lies
// (Bevy keeps a tangent's w, not a binormal), so a file binormal off the right angle is squared to it. The dynamic
// lights are evaluated per fragment instead of Terrain2.vsh's single dynamic light (c9/c11 in COLOR1).
//
// Not the game's: a palette may have authored maps beside it, laid out as it is (docs/PBR.md), and without them none of
// this runs. A height map moves the place the layers are read at to where the eye's ray meets the ground
// (`ground_walk`), shades the sun by it (`ground_shadow`) and lets the higher layer show where two meet. An occlusion,
// roughness and metallic map lights the ground as dao_static.wesl's authored materials are.
//
// The sun's shadow maps (smpShadowPartition1 and 2) are read as the game reads them (dao_shadow.wesl),
// drawn from the figures alone and fitted to them as the game's are (shadow.rs). Not yet: the depth for depth of
// field (oC1).

import paragon_engine::render::shaders::dao_common::{linear_to_srgb_extended, hybrid_alpha, native_profile, hybrid_profile, game_axes, HEIGHT_DEPTH, PbrSurface, metallic_roughness, pbr_incident, pbr_specular, pbr_indirect, pbr_reflection_mip, pbr_reflection_share, pbr_normal_texel, apply_scene_fog, fog_authored, SceneFog, SceneLight, DynamicLights, half_lambert_squared, dao_relief_factor, dao_calmed_exponent, dao_terrain_detail, dao_sample_lightmap, srgb_to_linear_extended, authored_relief, lamp_falloff_dist, blinn_phong_light};
import bevy_pbr::render::forward_io::{Vertex, decompress_vertex};
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_normal_local_to_world, mesh_tangent_local_to_world};
import bevy_pbr::render::mesh_view_bindings::{view, lights};
import paragon_engine::render::shaders::dao_shadow::{REALTIME_LIGHTMAP_DARKEN, sun_shadow_biased_fallback_at, sun_shadow_biased_visibility_at, sun_shadow_replaces_baked, sun_shadow_to_light, point_light_shadow_at};

struct DaoTerrain {
    lightmap_offset_scale: vec4<f32>, // c27, mml_vLightmapOffsetAndScale
    ambient: vec4<f32>,               // Terrain1.vsh's COLOR: g_vLightParams[4] + mml_vTintAddValue
    sun_direction: vec4<f32>,         // c19, g_vLightParams[2], the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,             // c20, g_vLightParams[3]
    palette_dimensions: vec4<f32>,    // c28: a cell's width and height, the columns and rows
    palette_parameters: vec4<f32>,    // c29: the border's width and height, the inside's width and height
    uv_scale: array<vec4<f32>, 2>,    // c23, c24: mml_mUVScaleValues' first two rows, the eight layers'
    fog_scene: vec4<u32>, // which scene's fog the material takes: its row of scene_fog (render/material/scene_fog.rs)
    specular: array<vec4<f32>, 8>,    // c9 to c16, mml_vSpecularColor: the eight layers' colour, w the power
    // x: which shader: 0 Terrain1.psh, 1 Terrain3.psh, 2 SM2_Terrain3.psh; y: 1 with an authored height map, z: 1 with
    // an authored occlusion, roughness and metallic map, w: the normal palette's layout (NormalLayout)
    model: vec4<f32>,
    height_ranges: array<vec4<f32>, 4>, // the lowest and highest of each layer in the height map, two layers a row
    static_lamp: u32,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoTerrain;
@group(constants::MATERIAL_BIND_GROUP) @binding(40) var<storage, read> scene_fog: array<SceneFog>;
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
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var reflection_texture: texture_cube<f32>; // s10, smpCubemap0
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var<storage, read> scene_lights: array<SceneLight>;
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var<storage, read> dynamic_lights: DynamicLights;
@group(constants::MATERIAL_BIND_GROUP) @binding(18) var orm_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(19) var height_texture: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) static_diffuse: vec3<f32>,
    @location(4) world_tangent: vec4<f32>,
};

// Terrain2.vsh COLOR0, c0 and c1 (LightState::Fill 0x0046B260). Terrain3 has no such term.
fn terrain_lamp(p: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    if (material.model.x > 0.5 || material.static_lamp == 0u || material.static_lamp > arrayLength(&scene_lights)) {
        return vec3<f32>(0.0);
    }
    let light = scene_lights[material.static_lamp - 1u];
    let to_light = light.pos_reach.xyz - p;
    let reach = light.pos_reach.w;
    let dist_sq = dot(to_light, to_light);
    if (reach <= 0.0 || dist_sq >= reach * reach) {
        return vec3<f32>(0.0);
    }
    let d = max(sqrt(dist_sq), 0.001);
    let cosine = saturate(dot(normal, to_light) / d);
    return light.color.rgb * cosine * lamp_falloff_dist(d, reach);
}

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let world = get_world_from_local(input.instance_index);
    var out: VertexOutput;
    out.world_position = world * vec4<f32>(v.position, 1.0);
    out.position = view.clip_from_world * vec4<f32>(out.world_position.xyz, 1.0);
    out.world_normal = mesh_normal_local_to_world(v.normal, input.instance_index);
    out.world_tangent = mesh_tangent_local_to_world(world, v.tangent, input.instance_index);
    out.uv = v.uv;
    out.static_diffuse = terrain_lamp(out.world_position.xyz, out.world_normal);
    return out;
}

fn terrain_sun_shadow(p: vec3<f32>, geometric: vec3<f32>, to_light: vec3<f32>, baked: f32, pixel: vec2<f32>) -> f32 {
    return sun_shadow_biased_fallback_at(p, geometric, to_light, baked, pixel);
}

// DATerrain.sta's clamp: a coordinate held half a texel in from the edge.
fn clamped(uv: vec2<f32>, size: vec2<u32>) -> vec2<f32> {
    let half_texel = 0.5 / vec2<f32>(size);
    return clamp(uv, half_texel, vec2<f32>(1.0) - half_texel);
}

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
    @if(DAO_PBR)
    orm: vec3<f32>,
};

// A layer's place in the palette, the tile's coordinates tiled by its scale into its cell.
fn layer_at(v: f32, uv: vec2<f32>) -> vec2<f32> {
    let scale = scale_of(pick(v));
    return fract(uv * scale) * material.palette_parameters.zw + cell_of(v);
}

// Sample a palette layer (diffuse + normal) with analytic tiling gradients so wrapped atlas cells
// never suffer a `fract()` derivative spike at cell boundaries (which causes grid seam lines at
// grazing/tactical angles, especially under anisotropic filtering).
fn layer_sample(v: f32, uv: vec2<f32>, ddx_uv: vec2<f32>, ddy_uv: vec2<f32>) -> Layer {
    let scale = scale_of(pick(v));
    let inside = material.palette_parameters.zw;
    let at = layer_at(v, uv);
    let mip_scale = exp2(max(view.mip_bias,-0.75));
    let gx = ddx_uv * inside * scale * mip_scale;
    let gy = ddy_uv * inside * scale * mip_scale;
    var out: Layer;
    out.colour = textureSampleGrad(palette_texture, palette_sampler, clamped(at, textureDimensions(palette_texture)), gx, gy);
    let n = textureSampleGrad(normal_texture, normal_sampler, clamped(at, textureDimensions(normal_texture)), gx, gy);
    @if(DAO_PBR) {
        let stored = pbr_normal_texel(n, material.model.w);
        out.normal = vec2<f32>(stored.a, stored.g);
        out.orm = vec3<f32>(1.0, 1.0, 0.0);
        if (material.model.z > 0.5) {
            out.orm = textureSampleGrad(orm_texture, palette_sampler, clamped(at, textureDimensions(orm_texture)), gx, gy).rgb;
        }
    }
    @else {
        out.normal = vec2<f32>(n.a, n.g);
    }
    return out;
}

// Where the walk fades out, in metres from the eye.
@if(DAO_HEIGHT)
const HEIGHT_NEAR: f32 = 9.0;
@if(DAO_HEIGHT)
const HEIGHT_FAR: f32 = 26.0;
// How strongly the higher of two layers shows where they meet: doublings of its weight from black to white.
@if(DAO_HEIGHT)
const HEIGHT_BLEND: f32 = 8.0;

// The three layers a pixel's ground is made of. Their weights and mipmaps are the pixel's own along the whole walk.
@if(DAO_HEIGHT)
struct Ground {
    layers: vec3<f32>,
    weights: vec3<f32>,
    scales: vec3<f32>,
    lods: vec3<f32>,
};

@if(DAO_HEIGHT)
fn ground_of(layers: vec3<f32>, weights: vec3<f32>, ddx_uv: vec2<f32>, ddy_uv: vec2<f32>) -> Ground {
    var g: Ground;
    g.layers = layers;
    g.weights = weights;
    g.scales = vec3<f32>(scale_of(pick(layers.x)), scale_of(pick(layers.y)), scale_of(pick(layers.z)));
    // The mean of the footprint's two sides. Its longer side would flatten the heights at grazing angles.
    let across = vec2<f32>(textureDimensions(height_texture)) * material.palette_parameters.zw;
    let footprint = max(length(ddx_uv * across) * length(ddy_uv * across), 1e-12);
    g.lods = max(0.5 * log2(footprint) + log2(max(g.scales, vec3<f32>(1e-3))), vec3<f32>(0.0));
    return g;
}

// A layer's height at a place of the tile, from -0.5 to 0.5. Mid grey is the tile's own surface.
@if(DAO_HEIGHT)
fn layer_height(g: Ground, i: i32, uv: vec2<f32>) -> f32 {
    let at = fract(uv * g.scales[i]) * material.palette_parameters.zw + cell_of(g.layers[i]);
    return textureSampleLevel(height_texture, palette_sampler, clamped(at, textureDimensions(height_texture)), g.lods[i]).r - 0.5;
}

@if(DAO_HEIGHT)
fn ground_shows(g: Ground, i: i32) -> bool {
    return g.weights[i] > 0.02 && g.scales[i] > 0.0;
}

// The ground's height over the tile's surface, in the tile's own coordinates: a layer tiled finer is as much shallower.
@if(DAO_HEIGHT)
fn ground_height(g: Ground, uv: vec2<f32>) -> f32 {
    var h = 0.0;
    for (var i = 0; i < 3; i++) {
        if (ground_shows(g, i)) {
            h += g.weights[i] * layer_height(g, i, uv) / g.scales[i];
        }
    }
    return h * HEIGHT_DEPTH;
}

// The lowest and highest height of a layer in the palette's height map.
@if(DAO_HEIGHT)
fn height_range(v: f32) -> vec2<f32> {
    let layer = clamp(i32(round(v * 7.5)), 0, 7);
    let row = material.height_ranges[layer / 2];
    return select(row.zw, row.xy, layer % 2 == 0);
}

@if(DAO_HEIGHT)
struct GroundHit {
    uv: vec2<f32>,
    height: f32, // over the tile's surface, as ground_height gives it
    top: f32,    // the highest the ground here can be
    reach: f32,  // how high white is
};

// Parallax occlusion mapping: the eye's ray followed from the highest the ground can be down to where it meets it.
// `eye` is the way to the eye along the tangent, the binormal and the normal. `fade` flattens the ground far away.
@if(DAO_HEIGHT)
fn ground_walk(g: Ground, uv: vec2<f32>, eye: vec3<f32>, fade: f32) -> GroundHit {
    var ends = vec2<f32>(0.0); // the lowest and highest the layers' mix can be
    var widest = 0.0;
    var finest = 0.0;
    let across = vec2<f32>(textureDimensions(height_texture)) * material.palette_parameters.zw;
    for (var i = 0; i < 3; i++) {
        if (ground_shows(g, i)) {
            ends += (height_range(g.layers[i]) - 0.5) * g.weights[i] / g.scales[i];
            widest = max(widest, 1.0 / g.scales[i]);
            finest = max(finest, g.scales[i] / exp2(g.lods[i]));
        }
    }
    ends *= HEIGHT_DEPTH * fade;
    let reach = 0.5 * HEIGHT_DEPTH * widest * fade;
    if (reach <= 0.0) {
        return GroundHit(uv, 0.0, 0.0, 0.0);
    }
    let along = eye.xy / max(eye.z, 0.28);
    // A step for each texel the ray crosses. Where that is too many, a smaller mipmap, or the walk would miss thin
    // joints and stones and comb their edges.
    let texels = length(along * across) * (ends.y - ends.x) * finest;
    let steps = i32(clamp(ceil(texels), 4.0, 20.0));
    let drop = (ends.y - ends.x) / f32(steps);
    var coarse = g;
    coarse.lods += max(log2(max(texels, 1e-6) / f32(steps)), 0.0);
    var above = ends.y;                                                          // the ray's height, still over the ground
    var above_gap = above - ground_height(coarse, uv + along * above) * fade; // how far over it
    var below = above;
    var below_gap = above_gap;
    for (var i = 0; i < steps && below_gap > 0.0; i++) {
        above = below;
        above_gap = below_gap;
        below -= drop;
        below_gap = below - ground_height(coarse, uv + along * below) * fade;
    }
    // The two lie on either side of the ground. Close in on it by the secant, twice.
    var level = below;
    for (var i = 0; i < 2; i++) {
        let span = above_gap - below_gap;
        if (span <= 1e-9) {
            break;
        }
        level = mix(above, below, saturate(above_gap / span));
        let gap = level - ground_height(coarse, uv + along * level) * fade;
        if (gap > 0.0) {
            above = level;
            above_gap = gap;
        } else {
            below = level;
            below_gap = gap;
        }
    }
    return GroundHit(uv + along * level, level, ends.y, reach);
}

// How much of the sun reaches the ground the eye sees, past the ground around it. `light` is the way to the sun in the
// frame of `ground_walk`'s eye.
@if(DAO_HEIGHT)
fn ground_shadow(g: Ground, hit: GroundHit, light: vec3<f32>, fade: f32) -> f32 {
    if (hit.reach <= 0.0 || light.z <= 0.05) {
        return 1.0;
    }
    let along = light.xy / max(light.z, 0.25);
    let rise = max(hit.top - hit.height, 0.0);
    var hidden = 0.0;
    for (var i = 1; i <= 6; i++) {
        let t = f32(i) / 6.0;
        let up = rise * t * t; // closer steps near the ground, whose shadow is sharper
        let over = ground_height(g, hit.uv + along * up) * fade - (hit.height + up);
        hidden = max(hidden, over / (2.0 * hit.reach) * (1.0 - 0.5 * t));
    }
    return mix(1.0, max(1.0 - 5.0 * hidden, 0.25), fade);
}

// The weights with the higher layer in front. Layers without heights of their own (mid grey) keep the masks' blend.
@if(DAO_HEIGHT)
fn ground_weights(g: Ground, uv: vec2<f32>) -> vec3<f32> {
    var w = vec3<f32>(0.0);
    for (var i = 0; i < 3; i++) {
        if (ground_shows(g, i)) {
            w[i] = g.weights[i] * exp2(HEIGHT_BLEND * layer_height(g, i, uv));
        }
    }
    let sum = w.x + w.y + w.z;
    return select(g.weights, w / max(sum, 1e-6), sum > 1e-6);
}

// Terrain3.psh / SM2_Terrain3.psh layer sample (diffuse alone) with analytic tiling gradients.
fn colour_sample(v: f32, uv: vec2<f32>, ddx_uv: vec2<f32>, ddy_uv: vec2<f32>) -> vec4<f32> {
    let scale = scale_of(pick(v));
    let inside = material.palette_parameters.zw;
    let at = layer_at(v, uv);
    return textureSampleGrad(palette_texture, palette_sampler, clamped(at, textureDimensions(palette_texture)),
        ddx_uv * inside * scale, ddy_uv * inside * scale);
}

// Terrain3.psh (model 1) and SM2_Terrain3.psh (model 2): the three layers, the lightmap, and the sun's diffuse the
// vertex shader works out (Terrain3.vsh o3: sat(N.-sun) c3; SM2_Terrain3.vsh oT1: the half-lambert squared,
// min((0.5 N.-sun + 0.5)^2, 1) c3), per pixel here on the interpolated normal. Terrain3 shadows the sun's light by the
// maps and darkens the lightmap by `0.15 + 0.35 * saturate(g_vCameraPosition.w)`; SM2 has no maps.
fn terrain3(in: VertexOutput, sm2: bool) -> vec4<f32> {
    let uv = in.uv;
    let size = vec2<f32>(textureDimensions(mask_v_texture));
    let texel = clamp(vec2<i32>(uv * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
    let mask_v = textureLoad(mask_v_texture, texel, 0);
    let mask_a = textureSample(mask_a_texture, mask_a_sampler, clamped(uv, textureDimensions(mask_a_texture)));
    let mask_a2 = textureSample(mask_a2_texture, mask_a2_sampler, clamped(uv, textureDimensions(mask_a2_texture)));
    let ddx_uv = dpdx(uv);
    let ddy_uv = dpdy(uv);
    let first = colour_sample(mask_v.r, uv, ddx_uv, ddy_uv);
    let second = colour_sample(mask_v.g, uv, ddx_uv, ddy_uv);
    let third = colour_sample(mask_v.b, uv, ddx_uv, ddy_uv);
    var w = vec3<f32>(
        weight_of(pick(mask_v.r), mask_a, mask_a2),
        weight_of(pick(mask_v.g), mask_a, mask_a2),
        weight_of(pick(mask_v.b), mask_a, mask_a2),
    );
    w = w / max(w.x + w.y + w.z, 0.0001);
    let albedo = first.rgb * w.x + second.rgb * w.y + third.rgb * w.z;

    let p = in.world_position.xyz;
    let detail = dao_terrain_detail(p.xz, distance(view.world_position, p));
    let n = normalize(in.world_normal);
    var sun = vec3<f32>(0.0);
    if (material.sun_direction.w > 0.0) {
        let n_dot_l = dot(n, -material.sun_direction.xyz);
        let sun_authored = material.sun_color.rgb;
        if (sm2) {
            sun = half_lambert_squared(n_dot_l) * sun_authored;
        } else {
            sun = saturate(n_dot_l) * sun_authored;
        }
    }
    let lightmap_uv = uv * material.lightmap_offset_scale.zw + material.lightmap_offset_scale.xy;
    let lightmap_raw = dao_sample_lightmap(lightmap_texture, lightmap_sampler, lightmap_uv, material.lightmap_offset_scale);
    let lm_srgb = lightmap_raw.rgb;
    var dynamic_diffuse = vec3<f32>(0.0);
    let dyn_count = min(dynamic_lights.count.x, arrayLength(&dynamic_lights.lights));
    for (var i = 0u; i < dyn_count; i++) {
        let light = dynamic_lights.lights[i];
        let reach = light.pos_reach.w;
        let to_light = light.pos_reach.xyz - p;
        let dist_sq = dot(to_light, to_light);
        if (reach <= 0.0 || dist_sq >= reach * reach) {
            continue;
        }
        let d = max(sqrt(dist_sq), 0.001);
        let ndotl = dot(n, to_light / d);
        let brightness = select(saturate(ndotl), half_lambert_squared(ndotl), sm2);
        if (brightness <= 0.0) {
            continue;
        }
        let fall = lamp_falloff_dist(d, reach) * point_light_shadow_at(p, n, light.pos_reach.xyz, in.position.xy);
        dynamic_diffuse += brightness * fall * light.color.rgb;
    }
    if (u32(max(0.,-scene_fog[material.fog_scene.x].params.w-2.))&15u)>=8u {
        return vec4<f32>(srgb_to_linear_extended(albedo*authored_relief(detail.z)),hybrid_alpha(n,17u));
    }
    // Match Terrain1 when the ray pass supplies all lighting, including
    // when distant terrain switches to an older material permutation.
    if scene_fog[material.fog_scene.x].params.w > 0.5 {
        let base = srgb_to_linear_extended(albedo * authored_relief(detail.z));
        return vec4<f32>(apply_scene_fog(base,view.world_position-p,scene_fog[material.fog_scene.x]),1.);
    }
    var lit_authored: vec3<f32>;
    if (sm2) {
        lit_authored = lm_srgb + lightmap_raw.a * sun + dynamic_diffuse;
    } else if (sun_shadow_replaces_baked()) {
        let lit_shadow = terrain_sun_shadow(p, n, sun_shadow_to_light(), lightmap_raw.a, in.position.xy);
        let extra_darken = max(lightmap_raw.a - lit_shadow, 0.0);
        lit_authored = lm_srgb * (1.0 - REALTIME_LIGHTMAP_DARKEN * extra_darken) + sun * lit_shadow + dynamic_diffuse;
    } else {
        let split_blend = scene_fog[material.fog_scene.x].params.z;
        let darken = saturate(split_blend) * 0.35 + 0.15;
        let char_shadow = terrain_sun_shadow(p, n, sun_shadow_to_light(), 1.0, in.position.xy);
        lit_authored = lm_srgb * (darken * (char_shadow - 1.0) + 1.0) + sun * (char_shadow * lightmap_raw.a) + dynamic_diffuse;
    }
    let colour_authored = fog_authored(
        max(lit_authored, vec3<f32>(0.0)) * (albedo * authored_relief(detail.z)),
        view.world_position - p,
        scene_fog[material.fog_scene.x],
    );
    let colour = srgb_to_linear_extended(colour_authored);
    return vec4<f32>(colour, select(1.,hybrid_alpha(n,0u),scene_fog[material.fog_scene.x].params.w < -1.5));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (material.model.x > 0.5) {
        return terrain3(in, material.model.x > 1.5);
    }
    let uv = in.uv;                                     // v2: the tile's one set of coordinates
    let size = vec2<f32>(textureDimensions(mask_v_texture));
    let texel = clamp(vec2<i32>(uv * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
    let mask_v = textureLoad(mask_v_texture, texel, 0);
    let mask_a = textureSample(mask_a_texture, mask_a_sampler, clamped(uv, textureDimensions(mask_a_texture)));    // r10
    let mask_a2 = textureSample(mask_a2_texture, mask_a2_sampler, clamped(uv, textureDimensions(mask_a2_texture))); // r4

    let ddx_uv = dpdx(uv);
    let ddy_uv = dpdy(uv);
    var w = vec3<f32>(
        weight_of(pick(mask_v.r), mask_a, mask_a2),
        weight_of(pick(mask_v.g), mask_a, mask_a2),
        weight_of(pick(mask_v.b), mask_a, mask_a2),
    );
    w = w / max(w.x + w.y + w.z, 0.0001);              // rcp of their sum

    // The normal in the tile's frame, then the world's: the tile's own tangent (v5, x) and binormal (v4, y), each
    // normalised, as Terrain1.psh takes them (the binormal kept as the tangent's w, the side it lies on: level.rs).
    let geometric = normalize(in.world_normal);        // v3
    let tangent = normalize(in.world_tangent.xyz);
    let binormal = normalize(cross(geometric, tangent)) * in.world_tangent.w;
    let p = in.world_position.xyz;
    let eye_dist = distance(view.world_position, p);
    let to_eye_unit = normalize(view.world_position - p);        // v6 normalised

    // Where the layers are read: here, or where the eye meets the authored heights. The masks and the lightmap stay.
    var ground_uv = uv;
    @if(DAO_HEIGHT)
    var ground: Ground;
    @if(DAO_HEIGHT)
    var ground_hit = GroundHit(uv, 0.0, 0.0, 0.0);
    @if(DAO_HEIGHT)
    let ground_fade = 1.0 - smoothstep(HEIGHT_NEAR, HEIGHT_FAR, eye_dist);
    @if(DAO_HEIGHT)
    let has_height = material.model.y > 0.5;
    @if(DAO_HEIGHT) {
        if (has_height) {
            ground = ground_of(mask_v.rgb, w, ddx_uv, ddy_uv);
            if (ground_fade > 0.001) {
                let eye = vec3<f32>(dot(tangent, to_eye_unit), dot(binormal, to_eye_unit), dot(geometric, to_eye_unit));
                ground_hit = ground_walk(ground, uv, eye, ground_fade);
                ground_uv = ground_hit.uv;
            }
            w = ground_weights(ground, ground_uv);
        }
    }
    let a = layer_sample(mask_v.r, ground_uv, ddx_uv, ddy_uv);
    let b = layer_sample(mask_v.g, ground_uv, ddx_uv, ddy_uv);
    let c = layer_sample(mask_v.b, ground_uv, ddx_uv, ddy_uv);
    let albedo = a.colour * w.x + b.colour * w.y + c.colour * w.z; // r0

    let detail = dao_terrain_detail(p.xz, eye_dist);
    var nm = (a.normal * w.x + b.normal * w.y + c.normal * w.z) * 2.0 - 1.0 + detail.xy;
    let nm_len2 = dot(nm, nm);
    if (nm_len2 > 0.96) {
        nm *= sqrt(0.96 / nm_len2);
    }
    let nz = sqrt(max(1.0 - dot(nm, nm), 0.0));
    let n = normalize(nz * geometric + nm.x * tangent + nm.y * binormal);

    // Terrain1.psh lights the sun with the normal map. COLOR0 arrives already lit.
    let sun_authored = material.sun_color.rgb;
    var lit = vec3<f32>(0.0);
    if (material.sun_direction.w > 0.0) {
        lit += max(dot(n, -material.sun_direction.xyz), 0.0) * sun_authored;
    }
    let lightmap_uv = uv * material.lightmap_offset_scale.zw + material.lightmap_offset_scale.xy;
    let lightmap_raw = dao_sample_lightmap(lightmap_texture, lightmap_sampler, lightmap_uv, material.lightmap_offset_scale);
    let lm_srgb = lightmap_raw.rgb; // r3
    // Real-time 3-cascade sun shadows (terrain, architecture, foliage, cloth, characters) replace
    // baked lightmap sun visibility inside cascade reach, smoothly blending back to `lightmap_raw.a`
    // beyond the outer cascade or when shadows are disabled. This eliminates baked chunk-border
    // shadow seams while keeping continuous baked RGB indirect light (`lm_srgb`).
    let replaces_baked = sun_shadow_replaces_baked();
    let to_shadow_light = sun_shadow_to_light();
    let has_shadow_dir = dot(to_shadow_light, to_shadow_light) > 0.01;
    let back_face = select(0.0, 1.0 - saturate(dot(n, to_shadow_light) * 10.0), has_shadow_dir);
    var lit_shadow = select(1.0, lightmap_raw.a, replaces_baked);
    var lamp_shadow = 1.0;
    if (has_shadow_dir) {
        if (back_face < 1.0) {
            let shadows = sun_shadow_biased_visibility_at(p, geometric, to_shadow_light, select(1.0, lightmap_raw.a, replaces_baked), in.position.xy);
            lit_shadow = shadows.x;
            lamp_shadow = max(shadows.y, back_face);
        } else {
            lit_shadow = select(1.0, 0.0, replaces_baked);
        }
    }
    // The specular: the layers' colours by the raw masks, the power in its w.
    let s = mask_a.x * material.specular[0] + mask_a.y * material.specular[1] + mask_a.z * material.specular[2]
        + mask_a.w * material.specular[3] + mask_a2.x * material.specular[4] + mask_a2.y * material.specular[5]
        + mask_a2.z * material.specular[6] + mask_a2.w * material.specular[7];
    let authored_power = 255.0 * s.w + 1.0;
    let power = dao_calmed_exponent(authored_power, n);

    let config=u32(max(0.,-scene_fog[material.fog_scene.x].params.w-2.));
    let study=config&15u;
    let inspect=(config>>4u)&15u;
    let omit=config>>8u;
    if inspect==3u {return vec4<f32>(srgb_to_linear_extended(lightmap_raw.rgb),-1.);}
    if inspect==4u {return vec4<f32>(0.,0.,0.,-1.);}
    if inspect==9u {return vec4<f32>(srgb_to_linear_extended(material.ambient.rgb),-1.);}
    let albedo_authored = albedo.rgb * authored_relief(detail.z);
    if scene_fog[material.fog_scene.x].params.w > 0.5 {
        return vec4<f32>(apply_scene_fog(srgb_to_linear_extended(albedo_authored),view.world_position-p,scene_fog[material.fog_scene.x]),1.);
    }
    @if(DAO_PBR)
    let use_pbr = material.model.z > 0.5;
    @if(DAO_PBR)
    let orm = a.orm * w.x + b.orm * w.y + c.orm * w.z;
    @if(DAO_PBR)
    let surface = metallic_roughness(srgb_to_linear_extended(albedo_authored), orm.b, orm.g);
    @if(DAO_PBR)
    var pbr_dynamic = vec3<f32>(0.0);

    var dynamic_diffuse = vec3<f32>(0.0);
    var dynamic_specular = vec3<f32>(0.0);
    let dyn_count = min(dynamic_lights.count.x, arrayLength(&dynamic_lights.lights));
    for (var i = 0u; i < dyn_count; i++) {
        let light = dynamic_lights.lights[i];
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
        let dl = blinn_phong_light(n, to_eye_unit, l, light.color.rgb, power);
        dynamic_diffuse += fall * dl.diffuse;
        dynamic_specular += fall * dl.specular;
        @if(DAO_PBR) {
            if (use_pbr) {
                pbr_dynamic += pbr_specular(n, to_eye_unit, l, pbr_incident(light.color.rgb * fall, false), surface);
            }
        }
    }

    // In real-time shadow mode, dim baked sunlit bounce uniformly (`REALTIME_LIGHTMAP_DARKEN`)
    // across all camera zooms where dynamic casters shadow ground that was baked sunlit.
    // In vanilla shadow mode (`!replaces_baked`), match `terrain1.psh`: zoom-dependent character
    // shadow darkening on the lightmap (`0.15 + 0.35 * split_blend`) and `char_shadow * lm.a * lm.a`
    // on sun diffuse and static lamps.
    var sun_diffuse_shadow: f32;
    var spec_shadow: f32;
    var lm_kept: f32;
    if (replaces_baked) {
        let extra_darken = max(lightmap_raw.a - max(lit_shadow, back_face), 0.0);
        lm_kept = 1.0 - REALTIME_LIGHTMAP_DARKEN * extra_darken;
        sun_diffuse_shadow = lit_shadow;
        spec_shadow = lit_shadow;
    } else {
        let split_blend = scene_fog[material.fog_scene.x].params.z;
        let darken = saturate(split_blend) * 0.35 + 0.15;
        let char_shadow = max(lamp_shadow, back_face);
        lm_kept = darken * (char_shadow - 1.0) + 1.0;
        sun_diffuse_shadow = char_shadow * lightmap_raw.a * lightmap_raw.a;
        spec_shadow = char_shadow * lightmap_raw.a;
    }
    @if(DAO_HEIGHT) {
        if (has_height && ground_hit.reach > 0.0) {
            let light = select(to_shadow_light, -material.sun_direction.xyz, material.sun_direction.w > 0.0);
            if (dot(light, light) > 0.01) {
                let light_ts = vec3<f32>(dot(tangent, light), dot(binormal, light), dot(geometric, light));
                let open = ground_shadow(ground, ground_hit, light_ts, ground_fade);
                sun_diffuse_shadow *= open;
                spec_shadow *= open;
                lm_kept *= mix(1.0, open, 0.35);
            }
        }
    }
    let relief = authored_relief(dao_relief_factor(n, geometric, material.sun_direction.xyz, material.sun_direction.w > 0.0));
    // Terrain1.psh adds COLOR0 before both lightmap-alpha multiplies and the sun's shadow.
    let guide_lm=select(lm_srgb,vec3<f32>(0.),(omit&4u)!=0u);
    let guide_ambient=select(material.ambient.rgb,vec3<f32>(0.),(omit&256u)!=0u);
    var irradiance_authored = lit * sun_diffuse_shadow
        + in.static_diffuse * lamp_shadow * lightmap_raw.a * lightmap_raw.a
        + guide_lm * lm_kept * relief
        + guide_ambient
        + dynamic_diffuse;
    if scene_fog[material.fog_scene.x].params.w < -1.5 {
        let fill = guide_lm*lm_kept*relief + guide_ambient + dynamic_diffuse;
        var fraction=0.55;
        if study==2u {fraction=0.80;}
        if study==3u || study==5u {fraction=1.;}
        if study==4u || study>=6u {fraction=0.;}
        if (omit&1u)!=0u {fraction=1.;}
        let share = fraction*(1.-smoothstep(14.,28.,eye_dist));
        irradiance_authored = linear_to_srgb_extended(mix(srgb_to_linear_extended(irradiance_authored),
            srgb_to_linear_extended(fill),share));
        if study==3u || study==5u {
            let guide=srgb_to_linear_extended(guide_lm*relief+guide_ambient+dynamic_diffuse);
            let target_light=select(0.82,0.19,study==5u)*guide+vec3<f32>(select(0.016,0.075,study==5u));
            irradiance_authored=linear_to_srgb_extended(mix(srgb_to_linear_extended(irradiance_authored),target_light,share));
        }
    }
    let diffuse_authored = irradiance_authored * albedo_authored;
    let fade = 1.0 - saturate((eye_dist - 32.0) * 0.03125); // Terrain2.vsh's o8.w
    var receiver = 1.;
    if scene_fog[material.fog_scene.x].params.w < -1.5 {
        var profile = native_profile(s.rgb*albedo.a*detail.w,power);
        @if(DAO_PBR) {
            if use_pbr { profile = hybrid_profile(surface.roughness,1.,orm.b); }
        }
        receiver = hybrid_alpha(n,profile+17u);
    }

    if study>=8u {
        var base=srgb_to_linear_extended(albedo_authored);
        if study==12u && (omit&4u)==0u {base*=clamp(0.5+lightmap_raw.rgb*1.5,vec3<f32>(0.5),vec3<f32>(1.8));}
        return vec4<f32>(base,receiver);
    }
    let half_vector = normalize(to_eye_unit - material.sun_direction.xyz);
    let n_dot_l = dot(n, -material.sun_direction.xyz);
    let lobe = select(0.0, pow(max(dot(n, half_vector), 0.0), power), n_dot_l >= 0.0 && material.sun_direction.w > 0.0);
    // The probe's cube by the eye reflected about the normal, in the game's axes (Bevy's (x, y, z) is the game's
    // (x, -z, y)), at the lod 9 (1 - authored_power / 255).
    let reflected = 2.0 * dot(n, to_eye_unit) * n - to_eye_unit;
    let cube_lod = 9.0 * (1.0 - authored_power / 255.0);
    let cube_authored = textureSampleLevel(reflection_texture, reflection_sampler, game_axes(reflected), cube_lod).rgb;
    // Terrain1.psh scales specular by `s.rgb * albedo.a * fade` and adds it to diffuse in authored
    // space before the framebuffer transfer; keeping `albedo.a * fade` linear outside `^2.2` blew
    // out glossy rock layers (`s = 1`, low `albedo.a`) by 4x-13x in linear light.
    let specular_in_authored = (lobe * 3.0 * sun_authored + cube_authored) * (spec_shadow * 0.75 + 0.25) + dynamic_specular * 3.0;
    let specular_authored = specular_in_authored * (s.rgb * albedo.a * detail.w * fade);
    @if(DAO_PBR) {
        if (use_pbr) {
            // As dao_static.wesl lights an authored surface: the game's own sum of its lights, the baked occlusion on the
            // indirect part of it, and the highlights of the authored roughness, which fade where the game's do. The falloff and
            // the shadow act on the lights' roots, as they do on the diffuse light.
            let ambient = srgb_to_linear_extended(lm_srgb * lm_kept * relief + material.ambient.rgb);
            let direct = max(srgb_to_linear_extended(irradiance_authored) - ambient, vec3<f32>(0.0));
            let mip = pbr_reflection_mip(surface.roughness, textureNumLevels(reflection_texture));
            let probe = textureSampleLevel(reflection_texture, reflection_sampler, game_axes(reflect(-to_eye_unit, n)), mip).rgb;
            let last = f32(textureNumLevels(reflection_texture) - 1u);
            let room = srgb_to_linear_extended(textureSampleLevel(reflection_texture, reflection_sampler, game_axes(n), last).rgb);
            let share = pbr_reflection_share(surface.roughness, srgb_to_linear_extended(irradiance_authored), room);
            let env = srgb_to_linear_extended(probe) * fade * share;
            let indirect = pbr_indirect(surface, orm.r, saturate(dot(n, to_eye_unit)), ambient, env);
            var highlight = pbr_dynamic;
            if (material.sun_direction.w > 0.0) {
                highlight += pbr_specular(n, to_eye_unit, -material.sun_direction.xyz, pbr_incident(sun_authored * sun_diffuse_shadow, false), surface);
            }
            let lit_ground = max(direct * surface.diffuse + indirect + highlight * fade, vec3<f32>(0.0));
            return vec4<f32>(apply_scene_fog(lit_ground, view.world_position - p, scene_fog[material.fog_scene.x]), receiver);
        }
    }
    let colour_authored = fog_authored(
        max(diffuse_authored + specular_authored, vec3<f32>(0.0)),
        view.world_position - p,
        scene_fog[material.fog_scene.x],
    );
    let colour = srgb_to_linear_extended(colour_authored);
    return vec4<f32>(colour, receiver);
}
