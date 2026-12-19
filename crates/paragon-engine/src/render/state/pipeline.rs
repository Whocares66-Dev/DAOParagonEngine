//! Specialization of Bevy pipelines from draw state.

use super::Draw;
use bevy::render::render_resource::{
    ColorWrites, CompareFunction, DepthBiasState, RenderPipelineDescriptor, StencilState,
};

/// Sets a specialised pipeline to a pass's state: the faces culled, the depth write, compare and bias, the stencil
/// state (on depth-stencil formats; ignored on depth-only formats such as `Depth32Float`, where wgpu rejects an
/// enabled stencil state), the blend and the colour write mask. Bevy's depth is reverse-Z, so the bias pushes the
/// other way: the slope scale is negated, and the constant (INFERRED, #169: DEPTHBIAS is a fraction of the 24-bit
/// range of Direct3D 9's buffer) likewise.
pub fn apply(descriptor: &mut RenderPipelineDescriptor, draw: &Draw) {
    descriptor.primitive.cull_mode = draw.cull;
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.depth_write_enabled = Some(draw.depth_write && draw.depth_test);
        depth.depth_compare = Some(if draw.depth_test {
            draw.depth_compare
        } else {
            CompareFunction::Always
        });
        // A state with no bias leaves the pipeline's own (a shadow pass's, Bevy's).
        if draw.depth_bias != 0 || draw.slope_bias != 0 {
            depth.bias = DepthBiasState {
                constant: (-f32::from_bits(draw.depth_bias) * 16_777_216.0) as i32,
                slope_scale: -f32::from_bits(draw.slope_bias),
                clamp: 0.0,
            };
        }
        depth.stencil = match draw.stencil {
            Some(stencil) if depth.format.has_stencil_aspect() => stencil.state(),
            _ => StencilState::default(),
        };
    }
    if let Some(fragment) = descriptor.fragment.as_mut() {
        let write_mask = ColorWrites::from_bits_truncate(draw.color_write_mask);
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = draw.blend;
            target.write_mask = write_mask;
        }
    }
}

#[cfg(test)]
mod frame_tests {
    use bevy::asset::Assets;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource};

    #[test]
    fn fog_and_headroom_validate_in_linear_hdr() {
        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let library = Shader::from_wesl(
            include_str!("../shaders/dao_common.wesl"),
            "embedded://paragon_engine/render/shaders/dao_common.wesl",
        );
        cache.set_shader(shaders.add(library.clone()).id(), library);
        let caller = Shader::from_wesl(
            r#"
import paragon_engine::render::shaders::dao_common::{apply_fog, tint_divide};
@fragment
fn fragment(@location(0) colour: vec3<f32>, @location(1) to_eye: vec3<f32>) -> @location(0) vec4<f32> {
    let lit = tint_divide(colour, vec4<f32>(1.0));
    return vec4<f32>(apply_fog(lit, to_eye, vec4<f32>(0.6, 0.6, 0.6, 1.0), vec4<f32>(0.0, 1.0, 0.0, 0.0)), 1.0);
}
"#,
            "shaders/frame_space_test.wesl",
        );
        let id = shaders.add(caller.clone()).id();
        cache.set_shader(id, caller);
        let wgsl = cache.get(0, id, &[]).unwrap();
        assert!(wgsl.contains("mix_hdr_fog(colour, fog_colour.rgb, kept)"));
        assert!(wgsl.contains("srgb_to_linear_extended("));
        assert!(wgsl.contains("linear_to_srgb_extended(colour_lin)"));
        assert!(wgsl.contains("return max(colour, vec3<f32>(0.0))"));
        let module = naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .unwrap();
    }

    #[test]
    fn apply_specializes_stencil_on_stencil_formats_and_ignores_depth_only_formats() {
        use super::*;
        use crate::render::state::Stencil;
        use bevy::render::render_resource::{
            DepthStencilState, MultisampleState, PrimitiveState, StencilFaceState, StencilOperation, TextureFormat,
            VertexState,
        };
        use bevy::shader::Shader;

        let face = StencilFaceState {
            compare: CompareFunction::Equal,
            fail_op: StencilOperation::Keep,
            depth_fail_op: StencilOperation::Keep,
            pass_op: StencilOperation::IncrementClamp,
        };
        let draw = Draw {
            stencil: Some(Stencil {
                front: face,
                back: face,
                read_mask: 0x7F,
                write_mask: 0x3F,
                reference: 0,
            }),
            ..Draw::opaque()
        };
        let mut shaders = Assets::<Shader>::default();
        let dummy = shaders.add(Shader::from_wgsl(
            "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }",
            "dummy.wgsl",
        ));
        let descriptor_for = |format: TextureFormat| RenderPipelineDescriptor {
            label: None,
            layout: Vec::new(),
            immediate_size: 0,
            vertex: VertexState {
                shader: dummy.clone(),
                shader_defs: Vec::new(),
                entry_point: None,
                constants: Vec::new(),
                buffers: Vec::new(),
            },
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: None,
            zero_initialize_workgroup_memory: true,
        };

        for format in [TextureFormat::Depth24PlusStencil8, TextureFormat::Depth32FloatStencil8] {
            let mut desc = descriptor_for(format);
            apply(&mut desc, &draw);
            let stencil = &desc.depth_stencil.unwrap().stencil;
            assert!(stencil.is_enabled(), "{format:?} should enable stencil");
            assert_eq!(stencil.front, face);
            assert_eq!(stencil.back, face);
            assert_eq!((stencil.read_mask, stencil.write_mask), (0x7F, 0x3F));
        }

        let mut depth_only = descriptor_for(TextureFormat::Depth32Float);
        apply(&mut depth_only, &draw);
        assert!(
            !depth_only.depth_stencil.unwrap().stencil.is_enabled(),
            "Depth32Float has no stencil aspect so wgpu requires StencilState::default()"
        );
    }
}
