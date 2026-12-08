//! Specialization of Bevy pipelines from draw state.

use super::Draw;
use bevy::render::render_resource::{ColorWrites, CompareFunction, DepthBiasState, RenderPipelineDescriptor};
use bevy::shader::ShaderDefVal;

/// Sets a specialised pipeline to a pass's state: the faces culled, the depth write, compare and bias, the blend and
/// the colour write mask. Bevy's depth is reverse-Z, so the bias pushes the other way: the slope scale is negated, and
/// the constant (INFERRED, #169: DEPTHBIAS is a fraction of the 24-bit range of Direct3D 9's buffer) likewise.
pub fn apply(descriptor: &mut RenderPipelineDescriptor, draw: &Draw) {
    let hdr = !crate::render::frame_space::vanilla_gamma_enabled();
    descriptor.vertex.shader_defs.push(hdr_frame_shader_def(hdr));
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
    }
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push(hdr_frame_shader_def(hdr));
        let write_mask = ColorWrites::from_bits_truncate(draw.color_write_mask);
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = draw.blend;
            target.write_mask = write_mask;
        }
    }
}

pub(in crate::render) fn hdr_frame_shader_def(hdr: bool) -> ShaderDefVal {
    ShaderDefVal::Bool("DAO_HDR_FRAME".into(), hdr)
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use bevy::asset::Assets;
    use bevy::render::render_resource::FragmentState;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource};

    #[test]
    fn material_pipeline_supplies_the_frame_definition_to_both_stages() {
        let mut pipeline = RenderPipelineDescriptor {
            fragment: Some(FragmentState::default()),
            ..Default::default()
        };
        apply(&mut pipeline, &Draw::opaque());
        let expected = hdr_frame_shader_def(!crate::render::frame_space::vanilla_gamma_enabled());
        assert_eq!(pipeline.vertex.shader_defs, std::slice::from_ref(&expected));
        assert_eq!(pipeline.fragment.unwrap().shader_defs, [expected]);
    }

    #[test]
    fn fog_and_headroom_specialize_for_both_frame_spaces() {
        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let library = Shader::from_wesl(
            include_str!("../shaders/dao_common.wesl"),
            "embedded://paragon/render/shaders/dao_common.wesl",
        );
        cache.set_shader(shaders.add(library.clone()).id(), library);
        let caller = Shader::from_wesl(
            r#"
import paragon::render::shaders::dao_common::{apply_fog, tint_divide};
@fragment
fn fragment(@location(0) colour: vec3<f32>, @location(1) to_eye: vec3<f32>) -> @location(0) vec4<f32> {
    let lit = tint_divide(colour, vec4<f32>(0.0));
    return vec4<f32>(apply_fog(lit, to_eye, vec4<f32>(0.6, 0.6, 0.6, 1.0), vec4<f32>(0.0, 1.0, 0.0, 0.0)), 1.0);
}
"#,
            "shaders/frame_space_test.wesl",
        );
        let id = shaders.add(caller.clone()).id();
        cache.set_shader(id, caller);
        for hdr in [false, true] {
            let wgsl = cache.get(0, id, &[hdr_frame_shader_def(hdr)]).unwrap();
            assert_eq!(wgsl.contains("mix_hdr_fog(colour, fog_colour.rgb, kept)"), hdr);
            assert_eq!(wgsl.contains("srgb_to_linear_extended("), hdr);
            assert_eq!(wgsl.contains("linear_to_srgb_extended(colour)"), hdr);
            assert_eq!(wgsl.contains("kept * (colour - fog_colour.rgb)"), !hdr);
            assert_eq!(wgsl.contains("return max(colour, vec3<f32>(0.0))"), hdr);
            assert_eq!(wgsl.contains("saturate(colour / divisor)"), !hdr);
            let module =
                naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                .validate(&module)
                .unwrap();
        }

        let to_srgb = |c: f32| {
            if c <= 0.003_130_8 {
                12.92 * c
            } else {
                1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055
            }
        };
        let to_linear = |c: f32| {
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).max(0.0).powf(2.4)
            }
        };
        let wall_srgb = 0.13;
        let fog_srgb = 0.60;
        let blend = |kept: f32| {
            let amount = 1.0 - kept;
            let wall_lin = to_linear(wall_srgb);
            let fog_lin = to_linear(fog_srgb);
            to_srgb(to_linear(
                to_srgb(wall_lin) + amount * (to_srgb(fog_lin) - to_srgb(wall_lin)),
            ))
        };
        assert!((blend(1.0) - wall_srgb).abs() < 1e-6);
        assert!((blend(0.0) - fog_srgb).abs() < 1e-6);
        assert!((blend(0.85) - (wall_srgb + 0.15 * (fog_srgb - wall_srgb))).abs() < 1e-6);
    }
}
