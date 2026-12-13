// Depth/normal prepass fragment shader for alpha-tested and punch-through DaoStatic surfaces
// (Static1_Punch, Prop1_Punch, and .sta passes with ALPHATESTENABLE). Matches the discard rules
// in dao_static.wesl so transparent pixels on cards like haystacks and tent flaps never write
// depth into the prepass and occlude geometry behind them.

import bevy_pbr::prepass::io as prepass_io;
import paragon_engine::render::shaders::dao_common::{alpha_test_discard, alpha_test_is_greater, sharpen_cutout_alpha_fw};
@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};
@if(BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

struct DaoStatic {
    ambient: vec4<f32>,
    sun_direction: vec4<f32>,
    sun_color: vec4<f32>,
    tint: vec4<f32>,
    falloff: vec4<f32>,
    misc: vec4<f32>,
    variant: vec4<f32>,
    fog_scene: vec4<u32>,
    alpha_test: vec4<f32>,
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
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage> material_indices: array<DaoStaticBindings>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<storage> material_array: array<DaoStatic>;
}
@else {
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material_uniform: DaoStatic;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var decal_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var decal_sampler: sampler;
}

fn static_prepass_discard(in: prepass_io::VertexOutput) {
    @if(BINDLESS) {
        let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
        let bindings = material_indices[slot];
        let material = material_array[bindings.material];
        let variant = u32(material.variant.x);
        if (variant == 3u) {
            return;
        }
        var decal_alpha = 1.0;
        @if(VERTEX_UVS_A) {
            decal_alpha = textureSampleBias(
                bindless_textures_2d[bindings.decal_texture],
                bindless_samplers_filtering[bindings.decal_sampler],
                in.uv,
                -0.5,
            ).a;
        }
        let alpha = decal_alpha * material.misc.x;
        let out_alpha = select(alpha, material.misc.x, variant == 0u || variant == 4u || variant == 7u || variant == 8u);
        @if(A2C_PREPASS_CORE) {
            let alpha_fw = fwidth(alpha);
            let out_fw = fwidth(out_alpha);
            if ((variant == 2u || variant == 6u) && sharpen_cutout_alpha_fw(alpha, 0.3, alpha_fw) < 0.99) {
                discard;
            }
            if (alpha_test_is_greater(material.alpha_test)) {
                if (sharpen_cutout_alpha_fw(out_alpha, material.alpha_test.y, out_fw) < 0.99) {
                    discard;
                }
            } else if (alpha_test_discard(out_alpha, material.alpha_test)) {
                discard;
            }
        }
        @else {
            if ((variant == 2u || variant == 6u) && alpha < 0.3) {
                discard;
            }
            if (alpha_test_discard(out_alpha, material.alpha_test)) {
                discard;
            }
        }
    }
    @else {
        let variant = u32(material_uniform.variant.x);
        if (variant == 3u) {
            return;
        }
        var decal_alpha = 1.0;
        @if(VERTEX_UVS_A) {
            decal_alpha = textureSampleBias(decal_texture, decal_sampler, in.uv, -0.5).a;
        }
        let alpha = decal_alpha * material_uniform.misc.x;
        let out_alpha = select(alpha, material_uniform.misc.x, variant == 0u || variant == 4u || variant == 7u || variant == 8u);
        @if(A2C_PREPASS_CORE) {
            let alpha_fw = fwidth(alpha);
            let out_fw = fwidth(out_alpha);
            if ((variant == 2u || variant == 6u) && sharpen_cutout_alpha_fw(alpha, 0.3, alpha_fw) < 0.99) {
                discard;
            }
            if (alpha_test_is_greater(material_uniform.alpha_test)) {
                if (sharpen_cutout_alpha_fw(out_alpha, material_uniform.alpha_test.y, out_fw) < 0.99) {
                    discard;
                }
            } else if (alpha_test_discard(out_alpha, material_uniform.alpha_test)) {
                discard;
            }
        }
        @else {
            if ((variant == 2u || variant == 6u) && alpha < 0.3) {
                discard;
            }
            if (alpha_test_discard(out_alpha, material_uniform.alpha_test)) {
                discard;
            }
        }
    }
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: prepass_io::VertexOutput) -> prepass_io::FragmentOutput {
    static_prepass_discard(in);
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
    static_prepass_discard(in);
}
