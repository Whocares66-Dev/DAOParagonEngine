// Depth/normal prepass fragment shader for alpha-tested and cutout DaoCharacter surfaces
// (HairAlpha.mat pass 1 solid cores, variant.y baked cutouts, unblended eyelashes, and .sta passes
// with ALPHATESTENABLE). Matches the discard rules in dao_character.wesl so semi-transparent hair
// strands and alpha-cutout armor never write solid quad depth into DepthPrepass or shadow maps.

import bevy_pbr::prepass::io as prepass_io;
import paragon_engine::render::shaders::dao_common::alpha_test_discard;

struct DaoCharacter {
    ambient: vec4<f32>,
    sun_direction: vec4<f32>,
    sun_color: vec4<f32>,
    tint: vec4<f32>,
    falloff: vec4<f32>,
    misc: vec4<f32>,
    variant: vec4<f32>,
    irradiance: array<vec4<f32>, 12>,
    tint_mask: array<vec4<f32>, 10>,
    fog_colour: vec4<f32>,
    fog: vec4<f32>,
    hair: vec4<f32>,
    dynamic_light: array<vec4<f32>, 2>,
    head: vec4<f32>,
    scatter: vec4<f32>,
    face: vec4<f32>,
    emotions: array<vec4<f32>, 2>,
    specular_exponents: array<vec4<f32>, 3>,
    rmp: array<vec4<f32>, 2>,
    eye: vec4<f32>,
    facial_hair: array<vec4<f32>, 2>,
    age_normal: array<vec4<f32>, 3>,
    family: vec4<f32>,
    alpha_test: vec4<f32>,
    light_slice: vec4<u32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoCharacter;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;

fn character_prepass_discard(in: prepass_io::VertexOutput) {
    // Variant 8 (Hair2 LOD2/3) and variant 6 (Eye0) are solid and never discard.
    if ((material.variant.x > 7.5 && material.variant.x < 8.5)
        || (material.variant.x > 5.5 && material.variant.x < 6.5)) {
        return;
    }
    var uv = vec2<f32>(0.0);
    @if(VERTEX_UVS_A) {
        uv = in.uv;
    }
    // Variant 7 (Eyelash0.psh): diffuse sampled at -2.5 mip bias, alpha scaled by opacity.
    if (material.variant.x > 6.5 && material.variant.x < 7.5) {
        let alpha = textureSampleBias(decal_texture, decal_sampler, uv, -2.5).a * material.misc.x;
        if (alpha_test_discard(alpha, material.alpha_test)) {
            discard;
        }
        return;
    }
    // Variant 3 (Hair0.psh): packed texture's blue channel holds the strand cover.
    if (material.variant.x > 2.5 && material.variant.x < 3.5) {
        let cover = textureSample(decal_texture, decal_sampler, uv).b * material.misc.x;
        if (alpha_test_discard(cover, material.alpha_test)) {
            discard;
        }
        return;
    }
    let decal = textureSample(decal_texture, decal_sampler, uv);
    if (material.variant.y > 0.5 && decal.a < 0.5) {
        discard;
    }
    if (material.variant.z > 0.5) {
        let alpha = decal.a * material.misc.x;
        if (alpha_test_discard(alpha, material.alpha_test)) {
            discard;
        }
    }
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: prepass_io::VertexOutput) -> prepass_io::FragmentOutput {
    character_prepass_discard(in);
    var out: prepass_io::FragmentOutput;
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    @if(NORMAL_PREPASS)
    out.normal = vec4<f32>(in.world_normal * 0.5 + vec3<f32>(0.5), 1.0);
    return out;
}
@else
@fragment
fn fragment(in: prepass_io::VertexOutput) {
    character_prepass_discard(in);
}
