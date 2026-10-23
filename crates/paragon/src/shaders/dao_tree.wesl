// The game's SpeedTree shaders (SPT_Branch.mat, SPT_Fronds.mat, SPT_LeafCards.mat and the
// billboards'): spt_branch.vsh and .psh, spt_fronds.vsh and .psh, spt_leafcards.vsh and .psh,
// spt_billboards0.vsh and .psh, ported from the listings
// elgara-agent's tools/shader_hlsl.py work from (`fxc /dumpbin` of the game's own; DAOElgaraShaders,
// build/scratch/materials/listings/spt_*.asm, read 2026-10-18). Their registers are named beside
// the lines that read them.
//
// A tree's mesh is in its own space (Z up, the .spt's units), baked once by the game's
// speedtreert.dll (tools/spt_bake); the instance's transform places, turns about Z and scales it
// (g_vTreePos, g_vRotationTrigValues, g_fTreeScale), here Bevy's mesh transform.
//
// Lighting is the game's, in its gamma space (textures sampled as stored, the colour written as it
// is, gamma.rs): the sun by N.L over g_vColorMultiplier's colour, times a darkening toward the
// ground by height that g_vColorMultiplier's w scales, times the texture; then the fog.
//
// The level of detail is the engine's, kept per instance by trees.rs's tree_levels: the mesh of the
// part's level, and in the instance's MeshTag (a float's bits) the fronds' and leaves' alpha
// reference (the renderer's state 9, set per draw by 0x00530C20 and 0x0052DE10) or the billboard's
// fade (its vertex's v1.w, 0x0052CE50). The alpha tests pass where the alpha, as a byte, is above
// the reference (SPT_Billboards.sta's CMP_GREATER; the fronds' and leaves' states name no function,
// so theirs is inferred the same).
//
// Not yet: the wind (g_amWindMatrices, the vertex's two matrices and weights, and the leaves'
// rocking, g_vLeafAngles), the branches' fade near the eye (oC0.w), the depth for depth of field
// (oC1), the billboards' own normals per image (g_amBBNormals).

import bevy_pbr::render::mesh_functions::{get_world_from_local, get_tag, mesh_normal_local_to_world, mesh_tangent_local_to_world};
import bevy_pbr::render::mesh_view_bindings::{view, lights};
import bevy_pbr::render::shadows::fetch_directional_shadow;

struct DaoTree {
    color_multiplier: vec4<f32>, // g_vColorMultiplier
    sun_direction: vec4<f32>,    // g_vLightDir, as the way the light travels; w > 0 for a sun
    sun_color: vec4<f32>,        // g_vLightDiffuse
    fog_colour: vec4<f32>,       // mml_vFogParams[0]: rgb, and w the intensity squared
    fog: vec4<f32>,              // x one less the cap; y 1 where the level has fog
    variant: vec4<f32>,          // x 0 branch, 1 frond, 2 leaf card, 3 billboard; y > 0 alpha tested
    billboard_size: vec4<f32>,   // the billboard's width, height, number of images and their cross-fade
    billboard: array<vec4<f32>, 32>, // g_v360TexCoords: per image right top, left top; left bottom, right bottom
};

const TAU: f32 = 6.28318548;
// The billboards' alpha reference, 84 of 255 (SPT_Billboards.sta's DS_ALPHAREF).
const BILLBOARD_ALPHA: f32 = 0.329411775;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoTree;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var diffuse_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var diffuse_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var normal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var normal_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // A leaf card's corner about its centre: right and up of the eye, in the tree's units (the
    // card's corners as the DLL gives them; spt_leafcards.vsh's v3 by its corner table c60..c63).
    // A billboard's corner about the tree's foot: right of the eye and up.
    @location(3) corner: vec2<f32>,
    @location(4) tangent: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    // The height above the tree's foot, in metres: the vsh's z after g_fTreeScale (spt_branch's
    // o1.w, spt_fronds' o1.z, spt_leafcards' o1.z), which the darkening goes by.
    @location(4) height: f32,
    // A billboard's two images: spt_billboards0.vsh's (x) and spt_billboards1.vsh's (y) a0.x.
    @location(5) @interpolate(flat) images: vec2<u32>,
    // The fronds' and leaves' alpha reference, 0 to 1; a billboard's two images' fade terms (o1.z of
    // each vsh).
    @location(6) @interpolate(flat) alpha: vec2<f32>,
};

// The alpha test of the SpeedTree states: the alpha written, as a byte, above the reference.
fn alpha_passes(alpha: f32, reference: f32) -> bool {
    return round(saturate(alpha) * 255.0) > round(reference * 255.0);
}

// A billboard's image's fade term (spt_billboards0.vsh and 1, o1.z): whole while the eye's angle is
// within the cross-fade t of the image's own (w is the distance in images), then gone by
// ((w - t)/(1 - t))^1.7, all scaled by the instance's fade.
fn billboard_fade(w: f32, t: f32, fade: f32) -> f32 {
    let p = pow((max(w, t) - t) / (1.0 - t), 1.7);
    return fade * (1.0 - p);
}

// A point of a billboard's quad (u left to right, v bottom to top) in an image's atlas rectangle.
fn billboard_uv(image: u32, uv: vec2<f32>) -> vec2<f32> {
    let top = mix(material.billboard[image * 2u].zw, material.billboard[image * 2u].xy, uv.x);
    let bottom = mix(material.billboard[image * 2u + 1u].xy, material.billboard[image * 2u + 1u].zw, uv.x);
    return mix(bottom, top, uv.y);
}

// The side a card's corners lie along where it stands still (the mesh's own positions, which the
// enhanced path draws): level, and across the leaf's normal. trees.rs places them by the same rule.
fn card_right(normal: vec3<f32>) -> vec3<f32> {
    let across = cross(vec3<f32>(0.0, 0.0, 1.0), normal);
    return select(vec3<f32>(1.0, 0.0, 0.0), normalize(across), length(across) > 0.001);
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(in.instance_index);
    let scale = length(world_from_local[0].xyz); // g_fTreeScale: an instance scales evenly
    var world: vec4<f32>;
    out.uv = in.uv;
    out.images = vec2<u32>(0u);
    // The instance's alpha reference or billboard fade (trees.rs's tree_levels).
    let lod = bitcast<f32>(get_tag(in.instance_index));
    out.alpha = vec2<f32>(lod);
    let part = u32(material.variant.x);
    if (part == 3u) {
        // spt_billboards0.vsh and spt_billboards1.vsh: the quad turned about the tree's Z to the
        // eye's azimuth (g_vCameraAngles.x, the same for every billboard: the eye's right, level),
        // and two images drawn on it by the bearing theta, the game's atan2 of tree - eye in its xy
        // plane plus the instance's yaw (v2.w, the heading its mesh is turned by): s = theta N / 2pi,
        // i = floor(s), f = s - i; billboards1 draws image i, f from it, and billboards0 image i + 1,
        // 1 - f from it, each fading by its distance (billboard_fade). That v2.w is the mesh's own
        // heading, with that sign, is inferred, and borne out against the game's picture of
        // Lothering. Its texture coordinates are each image's corners.
        let foot = world_from_local * vec4<f32>(0.0, 0.0, 0.0, 1.0);
        let up = normalize(world_from_local[2].xyz);
        let eye_right = view.world_from_view[0].xyz;
        let right = normalize(eye_right - up * dot(eye_right, up));
        world = vec4<f32>(foot.xyz + (right * in.corner.x + up * in.corner.y) * scale, 1.0);
        let images = max(material.billboard_size.z, 1.0);
        // The game's (x, y) is Bevy's (x, -z); the heading is that of the mesh's own x axis.
        let to_tree = foot.xyz - view.world_position;
        let x_axis = world_from_local[0].xyz;
        let s = fract((atan2(-to_tree.z, to_tree.x) + atan2(-x_axis.z, x_axis.x)) / TAU) * images;
        let f = fract(s);
        let i = u32(floor(s)) % u32(images);
        out.images = vec2<u32>((i + 1u) % u32(images), i);
        let t = material.billboard_size.w;
        out.alpha = vec2<f32>(billboard_fade(1.0 - f, t, lod), billboard_fade(f, t, lod));
        // Left to right and bottom to top across the quad.
        out.uv = vec2<f32>(in.corner.x / material.billboard_size.x + 0.5, in.corner.y / material.billboard_size.y);
        out.height = in.corner.y * scale;
        out.world_normal = normalize(cross(right, up));
        out.world_tangent = vec4<f32>(right, 1.0);
    } else if (part == 2u) {
        // spt_leafcards.vsh: the card's corner, turned by the eye's azimuth and pitch
        // (g_vCameraAngles), added to its centre. Here the eye's own right and up.
        let centre = in.position - (in.corner.x * card_right(in.normal) + vec3<f32>(0.0, 0.0, in.corner.y));
        let right = normalize(view.world_from_view[0].xyz);
        let up = normalize(view.world_from_view[1].xyz);
        world = world_from_local * vec4<f32>(centre, 1.0);
        world = vec4<f32>(world.xyz + (right * in.corner.x + up * in.corner.y) * scale, 1.0);
        out.height = (centre.z + in.corner.y) * scale;
    } else {
        world = world_from_local * vec4<f32>(in.position, 1.0);
        out.height = in.position.z * scale;
    }
    out.world_position = world.xyz;
    out.clip_position = view.clip_from_world * world;
    if (part != 3u) {
        out.world_normal = mesh_normal_local_to_world(in.normal, in.instance_index);
        out.world_tangent = mesh_tangent_local_to_world(world_from_local, in.tangent, in.instance_index);
    }
    return out;
}

// The darkening toward the ground: 1 + 0.6 (w sh - 1), where sh is the sun's shadow factor, raised
// by a smoothstep over 2 to 10 m (spt_branch.psh c20/c21, spt_fronds.psh c15/c18), saturated.
fn darkening(height: f32, sh: f32) -> f32 {
    let w = material.color_multiplier.w;
    let s = saturate((height - 2.0) * 0.125);
    return saturate(s * s * (3.0 - 2.0 * s) + (w * sh - 1.0) * 0.6 + 1.0);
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
    let part = u32(material.variant.x);
    var uv = in.uv;
    var decal: vec4<f32>;
    if (part == 3u) {
        // Both images, each alpha tested as its own draw, alpha = texture alpha x fade term
        // (spt_billboards0.psh's oC0.w) above 84 (SPT_Billboards.sta). Where both pass, the later
        // draw's, billboards1, is kept (the order of the two draws is inferred).
        let uv0 = billboard_uv(in.images.x, in.uv);
        let uv1 = billboard_uv(in.images.y, in.uv);
        let decal0 = textureSample(diffuse_texture, diffuse_sampler, uv0);
        let decal1 = textureSample(diffuse_texture, diffuse_sampler, uv1);
        let pass0 = alpha_passes(decal0.a * in.alpha.x, BILLBOARD_ALPHA);
        let pass1 = alpha_passes(decal1.a * in.alpha.y, BILLBOARD_ALPHA);
        if (!pass0 && !pass1) {
            discard;
        }
        uv = select(uv0, uv1, pass1);
        decal = select(decal0, decal1, pass1);
    } else {
        decal = textureSample(diffuse_texture, diffuse_sampler, uv);
        // The fronds and leaves by the instance's alpha reference; the branch writes 1 and is not cut.
        if (material.variant.y > 0.0 && !alpha_passes(decal.a, in.alpha.x)) {
            discard;
        }
    }
    let sun = select(vec3<f32>(0.0), material.sun_color.rgb, material.sun_direction.w > 0.0);
    let l = -material.sun_direction.xyz;                                       // g_vLightDir
    // The geometric normal as the vertex shader gives it, whichever side is seen: none of the listings reads
    // the face (no vFace register), so a frond or card seen from behind is lit as from the front.
    let geometric = normalize(in.world_normal);
    var lit: vec3<f32>;
    var kept: f32;
    if (part == 3u) {
        // spt_billboards0.psh: the atlas's normal (x y z, * 2 - 1) in the quad's frame, by the
        // sun, over the colour (v5) by the darkening's w term alone.
        let t = normalize(in.world_tangent.xyz);
        let b = cross(geometric, t);
        let nm = textureSample(normal_texture, normal_sampler, uv).xyz * 2.0 - 1.0;
        let n = normalize(nm.x * t + nm.y * b + nm.z * geometric);
        let w = material.color_multiplier.w;
        lit = material.color_multiplier.rgb * ((w - 1.0) * 0.6 + 1.0) + max(dot(n, l), 0.0) * sun;
        kept = 1.0;
    } else if (part == 0u) {
        // spt_branch.psh: the normal map (x y z, * 2 - 1) in the tangent frame (v0, v1, v2), N.L at
        // least 0.05 (c17.w); the darkening then scaled up the trunk by (h - 0.5) 0.157 + 0.45
        // (c21.w, c22.x, c22.y) as much as w says.
        let t = normalize(in.world_tangent.xyz);
        let b = cross(geometric, t) * in.world_tangent.w;
        let nm = textureSample(normal_texture, normal_sampler, in.uv).xyz * 2.0 - 1.0;
        let n = normalize(nm.x * t + nm.y * b + nm.z * geometric);
        lit = material.color_multiplier.rgb + max(dot(n, l), 0.05) * sun;
        let w = material.color_multiplier.w;
        // The shadow lerped toward lit by minus the geometric normal's N.L (lrp r1.x, -r0.z, 1, r0.x),
        // and what it takes from the darkening again, half of its lack (c21.w).
        let shadow = sun_shadow(in.world_position, geometric, in.clip_position.xy);
        let sh = -dot(geometric, l) + (1.0 + dot(geometric, l)) * shadow;
        let d = darkening(in.height, sh);
        let up_trunk = (in.height - 0.5) * 0.157142863 + 0.45;
        kept = max(saturate(w * (d * up_trunk - d) + d) - 0.5 * (1.0 - sh), 0.25);
    } else {
        // spt_fronds.vsh lights per vertex (o2: max(N.L, 0) by g_vLightDiffuse) and
        // spt_leafcards.psh per pixel, both on the geometric normal; the darkening alone.
        lit = material.color_multiplier.rgb + max(dot(geometric, l), 0.0) * sun;
        // The fronds' shadow is the maps' alone, and takes half its lack from the darkening again.
        let sh = sun_shadow(in.world_position, geometric, in.clip_position.xy);
        kept = max(darkening(in.height, sh) - 0.5 * (1.0 - sh), 0.25);
    }
    var colour = saturate(decal.rgb * lit * kept);
    if (material.fog.y > 0.0) {
        let to_eye = view.world_position - in.world_position;
        let d2 = dot(to_eye, to_eye);
        let fogged = max(min(exp(-d2 * material.fog_colour.w), 1.0), material.fog.x);
        colour = material.fog_colour.rgb + fogged * (colour - material.fog_colour.rgb);
    }
    // The branch writes g_fAlphaMultiplier (1) as its alpha; fronds and cards the texture's by it.
    let alpha = select(decal.a, 1.0, part == 0u);
    return vec4<f32>(colour, alpha);
}
