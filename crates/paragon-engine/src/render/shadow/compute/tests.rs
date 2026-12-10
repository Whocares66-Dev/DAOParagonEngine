use super::shadow_compute_enabled;
use std::ffi::OsStr;

const RECEIVER: &str = include_str!("../../shaders/dao_shadow.wesl");
const COMPUTE: &str = include_str!("../../shaders/dao_shadow_blur.wgsl");

#[test]
fn compute_shadows_default_on_and_allow_opt_out() {
    assert!(shadow_compute_enabled(None));
    for setting in ["", "1", "true"] {
        assert!(shadow_compute_enabled(Some(OsStr::new(setting))));
    }
    for setting in ["0", "false"] {
        assert!(!shadow_compute_enabled(Some(OsStr::new(setting))));
    }
}

fn blur_once(s: f32) -> f32 {
    // Exact f32 encoding of the shader/exe literal 0.142857149.
    (s * s * f32::from_bits(0x3e12_4925)).clamp(0.0, 1.0)
}

// Scalar transcription of across()/blurred(), keeping every addition's order.
fn reference_pass(center: f32, minus1: f32, plus1: f32, minus2: f32, plus2: f32) -> f32 {
    blur_once(1.6 * center + 2.25 * (minus1 + plus1) + 0.45 * (minus2 + plus2))
}

fn load(image: &[f32], width: usize, height: usize, x: i32, y: i32) -> f32 {
    image[y.clamp(0, height as i32 - 1) as usize * width + x.clamp(0, width as i32 - 1) as usize]
}

fn across(image: &[f32], width: usize, height: usize, x: i32, y: i32) -> f32 {
    let at = |dx| load(image, width, height, x + dx, y);
    reference_pass(at(0), at(-1), at(1), at(-2), at(2))
}

fn blurred(image: &[f32], width: usize, height: usize, x: i32, y: i32) -> f32 {
    let at = |dy| across(image, width, height, x, y + dy);
    reference_pass(at(0), at(-1), at(1), at(-2), at(2))
}

// Emulate the actual 64 lanes' strided loads, barrier, and guarded stores, including
// redundant clamped loads in partial workgroups. No GPU or fused operations required.
fn tiled_pass(input: &[f32], width: usize, height: usize, vertical: bool) -> Vec<f32> {
    let mut output = vec![f32::NAN; input.len()];
    let (length, lines) = if vertical { (height, width) } else { (width, height) };
    for line in 0..lines {
        for group in 0..length.div_ceil(64) {
            let mut tile = [f32::NAN; 68];
            for lane in 0..64 {
                for i in (lane..68).step_by(64) {
                    let along = (group * 64 + i) as i32 - 2;
                    let (x, y) = if vertical {
                        (line as i32, along)
                    } else {
                        (along, line as i32)
                    };
                    tile[i] = load(input, width, height, x, y);
                }
            }
            // All 68 slots have been written before any lane reads the tile.
            assert!(tile.iter().all(|v| v.is_finite()));
            for lane in 0..64 {
                let s = 1.6 * tile[lane + 2]
                    + 2.25 * (tile[lane + 1] + tile[lane + 3])
                    + 0.45 * (tile[lane] + tile[lane + 4]);
                let value = blur_once(s);
                let along = group * 64 + lane;
                if along < length {
                    let (x, y) = if vertical { (line, along) } else { (along, line) };
                    output[y * width + x] = value;
                }
            }
        }
    }
    output
}

fn fixture(width: usize, height: usize, pattern: u32) -> Vec<f32> {
    let mut state = 0x12345678u32;
    (0..width * height)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let empty = match pattern {
                0 => false,
                1 => true,
                2 => i % 2 == 0,
                3 => i % width >= width / 2,
                _ => state & 7 == 0,
            };
            f32::from(empty)
        })
        .collect()
}

#[test]
fn tiled_two_pass_matches_receiver_blurred_bit_for_bit() {
    for (width, height) in [(1, 1), (2, 3), (63, 65), (64, 64), (65, 129), (129, 67)] {
        for pattern in 0..5 {
            let input = fixture(width, height, pattern);
            let horizontal = tiled_pass(&input, width, height, false);
            let output = tiled_pass(&horizontal, width, height, true);
            for y in 0..height {
                for x in 0..width {
                    assert_eq!(
                        output[y * width + x].to_bits(),
                        blurred(&input, width, height, x as i32, y as i32).to_bits(),
                        "{width}x{height}, pattern {pattern}, ({x}, {y})"
                    );
                }
            }
        }
    }
}

#[test]
fn shared_six_by_six_matches_all_four_receiver_corners() {
    let (width, height) = (9, 7);
    for pattern in 0..5 {
        let image = fixture(width, height, pattern);
        for y in -3..height as i32 + 3 {
            for x in -3..width as i32 + 3 {
                let mut rows = [[0.0; 2]; 6];
                for (row, pair) in rows.iter_mut().enumerate() {
                    let texels: [f32; 6] = std::array::from_fn(|column| {
                        load(&image, width, height, x + column as i32 - 2, y + row as i32 - 2)
                    });
                    for column in 0..2 {
                        pair[column] = reference_pass(
                            texels[column + 2],
                            texels[column + 1],
                            texels[column + 3],
                            texels[column],
                            texels[column + 4],
                        );
                    }
                }
                for dy in 0..2 {
                    for dx in 0..2 {
                        let value = reference_pass(
                            rows[dy + 2][dx],
                            rows[dy + 1][dx],
                            rows[dy + 3][dx],
                            rows[dy][dx],
                            rows[dy + 4][dx],
                        );
                        assert_eq!(
                            value.to_bits(),
                            blurred(&image, width, height, x + dx as i32, y + dy as i32).to_bits()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn compute_wgsl_parses_and_keeps_receiver_arithmetic() {
    wgsl_parse::parse_str(COMPUTE).expect("portable shared-memory WGSL");
    wgsl_parse::parse_str(RECEIVER).expect("optimized receiver WESL");
    let body = crate::render::shader_fn_body;
    assert_eq!(body(COMPUTE, "blur_once").trim(), body(RECEIVER, "blur_once").trim());
    assert!(body(RECEIVER, "across").contains("1.6 * cover(layer, t) + 2.25 *"));
    assert!(body(RECEIVER, "blurred").contains("1.6 * across(layer, t) + 2.25 *"));
    assert!(body(COMPUTE, "filtered").contains("1.6 * tile[i + 2u] + 2.25 *"));
    for entry in ["shadow_blur_h", "shadow_blur_v"] {
        let kernel = body(COMPUTE, entry);
        assert!(!kernel.contains("return"));
        assert_eq!(kernel.matches("workgroupBarrier();").count(), 1);
        assert!(kernel.find("workgroupBarrier();") < kernel.find("textureStore("));
    }
    assert!(!COMPUTE.contains("textureSample"));
}

#[test]
fn linked_shadow_receivers_lower_to_vulkan_and_metal() {
    use bevy::asset::Assets;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};
    use naga::back::{msl, spv};
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    let mut cache = ShaderCache::new((), |_, source, _| match source {
        ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
        _ => panic!("expected WGSL"),
    });
    let mut shaders = Assets::<Shader>::default();
    let mut register = |source: &'static str, path: &'static str| {
        let shader = Shader::from_wesl(source, path);
        let id = shaders.add(shader.clone()).id();
        cache.set_shader(id, shader);
        id
    };
    register(
        r#"
struct View { view_from_world: mat4x4<f32>, world_position: vec3<f32> }
struct Cascade { clip_from_world: mat4x4<f32>, far_bound: f32 }
struct Sun { direction_to_light: vec3<f32>, flags: u32, depth_texture_base_index: u32, cascades: array<Cascade, 2> }
struct Lights { directional_lights: array<Sun, 1>, n_directional_lights: u32 }
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> lights: Lights;
@group(0) @binding(5) var directional_shadow_textures: texture_depth_2d_array;
"#,
        "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
    );
    register(RECEIVER, "embedded://paragon_engine/render/shaders/dao_shadow.wesl");
    register(
        include_str!("../../shaders/dao_common.wesl"),
        "embedded://paragon_engine/render/shaders/dao_common.wesl",
    );
    register(
        r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) world_tangent: vec4<f32>,
    @location(6) @interpolate(flat) instance_index: u32,
};"#,
        "embedded://bevy_pbr/render/forward_io.wesl",
    );
    register(
        "fn get_tag(instance: u32) -> u32 { return instance; }",
        "embedded://bevy_pbr/render/mesh_functions.wesl",
    );
    let static_mesh = register(
        include_str!("../../shaders/dao_static.wesl"),
        "embedded://paragon_engine/render/shaders/dao_static.wesl",
    );
    let caller = register(
        r#"
import paragon_engine::render::shaders::dao_shadow::{sun_shadow, sun_shadow_taps, sun_shadow_prefiltered, sun_shadow_to_light};
@group(3) @binding(15) var cover_tex: texture_2d<f32>;
@group(3) @binding(16) var cover_sampler: sampler;
@fragment
fn fragment(@location(0) p: vec3<f32>) -> @location(0) vec4<f32> {
    let to_light = sun_shadow_to_light();
    return vec4<f32>(sun_shadow(p), sun_shadow_taps(p, true),
        sun_shadow_prefiltered(p, cover_tex, cover_sampler), to_light.y);
}
"#,
        "shaders/shadow_caller.wesl",
    );
    for shader in [caller, static_mesh] {
        for enhanced in [false, true] {
            for blur in [false, true] {
                let wgsl = cache
                    .get(
                        0,
                        shader,
                        &[
                            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                            ShaderDefVal::Bool("SHADOW_NEAR_BLUR".into(), blur),
                            ShaderDefVal::Bool("ENHANCED_SHADOWS".into(), enhanced),
                        ],
                    )
                    .unwrap();
                let module =
                    naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
                if shader == static_mesh {
                    assert_eq!(wgsl.contains("sun_shadow_prefiltered"), blur);
                    assert_eq!(wgsl.contains("pcf_vogel_16"), enhanced);
                    let binding_type = |binding| {
                        module.global_variables.iter().find_map(|(_, var)| {
                            (var.binding == Some(naga::ResourceBinding { group: 3, binding }))
                                .then_some(&module.types[var.ty].inner)
                        })
                    };
                    for binding in 15..=17 {
                        assert!(matches!(
                            binding_type(binding),
                            Some(naga::TypeInner::Array {
                                size: naga::ArraySize::Dynamic,
                                ..
                            })
                        ));
                    }
                    if blur {
                        assert!(matches!(
                            binding_type(18),
                            Some(naga::TypeInner::Image {
                                dim: naga::ImageDimension::D2,
                                arrayed: false,
                                class: naga::ImageClass::Sampled {
                                    kind: naga::ScalarKind::Float,
                                    multi: false
                                },
                            })
                        ));
                        assert_eq!(binding_type(19), Some(&naga::TypeInner::Sampler { comparison: false }));
                    }
                }
                let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
                    .validate(&module)
                    .unwrap();
                spv::write_vec(&module, &info, &spv::Options::default(), None).unwrap();
                let (_, translation) = msl::write_string(
                    &module,
                    &info,
                    &msl::Options::default(),
                    &msl::PipelineOptions::default(),
                )
                .unwrap();
                assert!(translation.entry_point_names[0].is_ok());
            }
        }
    }
}
