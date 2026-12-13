// Depth/normal prepass fragment shader for alpha-tested and cutout DaoCharacter surfaces
// (HairAlpha.mat pass 1 solid cores, variant.y baked cutouts, unblended eyelashes, and .sta passes
// with ALPHATESTENABLE). Matches the discard rules in dao_character.wesl so semi-transparent hair
// strands and alpha-cutout armor never write solid quad depth into DepthPrepass or shadow maps.

import bevy_pbr::prepass::io as prepass_io;
import paragon_engine::render::shaders::dao_common::{alpha_test_discard, alpha_test_is_greater, sharpen_cutout_alpha_fw};
@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};
@if(BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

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
    fog_scene: vec4<u32>,
    hair: vec4<f32>,
    dynamic_light: array<vec4<f32>, 2>,
    scatter: vec4<f32>,
    face: vec4<f32>,
    specular_exponents: array<vec4<f32>, 3>,
    eye: vec4<f32>,
    facial_hair: array<vec4<f32>, 2>,
    age_normal: array<vec4<f32>, 3>,
    family: vec4<f32>,
    alpha_test: vec4<f32>,
    light_slice: vec4<u32>,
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

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage> material_indices: array<DaoCharacterBindings>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<storage> material_array: array<DaoCharacter>;
}
@else {
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material_uniform: DaoCharacter;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
}

fn character_prepass_discard(in: prepass_io::VertexOutput) {
    @if(BINDLESS) {
        let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
        let bindings = material_indices[slot];
        let mat_idx = bindings.material;
        let variant = material_array[mat_idx].variant;
        let misc_x = material_array[mat_idx].misc.x;
        let alpha_test = material_array[mat_idx].alpha_test;
        // Variant 8 (Hair2 LOD2/3) and variant 6 (Eye0) are solid and never discard.
        if ((variant.x > 7.5 && variant.x < 8.5) || (variant.x > 5.5 && variant.x < 6.5)) {
            return;
        }
        var uv = vec2<f32>(0.0);
        @if(VERTEX_UVS_A) {
            uv = in.uv;
        }
        let tex = bindless_textures_2d[bindings.decal_texture];
        let samp = bindless_samplers_filtering[bindings.decal_sampler];
        // Variant 7 (Eyelash0.psh): diffuse sampled at -2.5 mip bias, alpha scaled by opacity.
        if (variant.x > 6.5 && variant.x < 7.5) {
            let alpha = textureSampleBias(tex, samp, uv, -2.5).a * misc_x;
            @if(A2C_PREPASS_CORE) {
                let fw = fwidth(alpha);
                if (alpha_test_is_greater(alpha_test)) {
                    if (sharpen_cutout_alpha_fw(alpha, alpha_test.y, fw) < 0.99) {
                        discard;
                    }
                } else if (alpha_test_discard(alpha, alpha_test)) {
                    discard;
                }
            }
            @else {
                if (alpha_test_discard(alpha, alpha_test)) {
                    discard;
                }
            }
            return;
        }
        // Variant 3 (Hair0.psh): packed texture's blue channel holds the strand cover.
        if (variant.x > 2.5 && variant.x < 3.5) {
            let cover = textureSample(tex, samp, uv).b * misc_x;
            if (alpha_test_discard(cover, alpha_test)) {
                discard;
            }
            return;
        }
        let decal = textureSample(tex, samp, uv);
        @if(A2C_PREPASS_CORE) {
            let decal_fw = fwidth(decal.a);
            if (variant.y > 0.5 && sharpen_cutout_alpha_fw(decal.a, 0.5, decal_fw) < 0.99) {
                discard;
            }
            let alpha = decal.a * misc_x;
            let alpha_fw = fwidth(alpha);
            if (variant.z > 0.5) {
                if (alpha_test_is_greater(alpha_test)) {
                    if (sharpen_cutout_alpha_fw(alpha, alpha_test.y, alpha_fw) < 0.99) {
                        discard;
                    }
                } else if (alpha_test_discard(alpha, alpha_test)) {
                    discard;
                }
            }
        }
        @else {
            if (variant.y > 0.5 && decal.a < 0.5) {
                discard;
            }
            if (variant.z > 0.5) {
                let alpha = decal.a * misc_x;
                if (alpha_test_discard(alpha, alpha_test)) {
                    discard;
                }
            }
        }
    }
    @else {
        // Variant 8 (Hair2 LOD2/3) and variant 6 (Eye0) are solid and never discard.
        if ((material_uniform.variant.x > 7.5 && material_uniform.variant.x < 8.5)
            || (material_uniform.variant.x > 5.5 && material_uniform.variant.x < 6.5)) {
            return;
        }
        var uv = vec2<f32>(0.0);
        @if(VERTEX_UVS_A) {
            uv = in.uv;
        }
        // Variant 7 (Eyelash0.psh): diffuse sampled at -2.5 mip bias, alpha scaled by opacity.
        if (material_uniform.variant.x > 6.5 && material_uniform.variant.x < 7.5) {
            let alpha = textureSampleBias(decal_texture, decal_sampler, uv, -2.5).a * material_uniform.misc.x;
            @if(A2C_PREPASS_CORE) {
                let fw = fwidth(alpha);
                if (alpha_test_is_greater(material_uniform.alpha_test)) {
                    if (sharpen_cutout_alpha_fw(alpha, material_uniform.alpha_test.y, fw) < 0.99) {
                        discard;
                    }
                } else if (alpha_test_discard(alpha, material_uniform.alpha_test)) {
                    discard;
                }
            }
            @else {
                if (alpha_test_discard(alpha, material_uniform.alpha_test)) {
                    discard;
                }
            }
            return;
        }
        // Variant 3 (Hair0.psh): packed texture's blue channel holds the strand cover.
        if (material_uniform.variant.x > 2.5 && material_uniform.variant.x < 3.5) {
            let cover = textureSample(decal_texture, decal_sampler, uv).b * material_uniform.misc.x;
            if (alpha_test_discard(cover, material_uniform.alpha_test)) {
                discard;
            }
            return;
        }
        let decal = textureSample(decal_texture, decal_sampler, uv);
        @if(A2C_PREPASS_CORE) {
            let decal_fw = fwidth(decal.a);
            if (material_uniform.variant.y > 0.5 && sharpen_cutout_alpha_fw(decal.a, 0.5, decal_fw) < 0.99) {
                discard;
            }
            let alpha = decal.a * material_uniform.misc.x;
            let alpha_fw = fwidth(alpha);
            if (material_uniform.variant.z > 0.5) {
                if (alpha_test_is_greater(material_uniform.alpha_test)) {
                    if (sharpen_cutout_alpha_fw(alpha, material_uniform.alpha_test.y, alpha_fw) < 0.99) {
                        discard;
                    }
                } else if (alpha_test_discard(alpha, material_uniform.alpha_test)) {
                    discard;
                }
            }
        }
        @else {
            if (material_uniform.variant.y > 0.5 && decal.a < 0.5) {
                discard;
            }
            if (material_uniform.variant.z > 0.5) {
                let alpha = decal.a * material_uniform.misc.x;
                if (alpha_test_discard(alpha, material_uniform.alpha_test)) {
                    discard;
                }
            }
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
