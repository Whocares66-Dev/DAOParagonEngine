use super::plan::{linearize_bloom_brightness, strip_replaced_effects};
use super::*;
use crate::render::enhancements::BloomMode;
use paragon_core::rendering::frame_effects::{PlannedStep, PlannedValue};

#[test]
fn compute_shader_matches_the_dispatch_and_hdr_storage_format() {
    let shader = include_str!("../shaders/dao_frame_compute.wgsl");
    let module = naga::front::wgsl::parse_str(shader).expect("Naga parses frame compute WGSL");
    let (_, output) = module
        .global_variables
        .iter()
        .find(|(_, var)| var.binding == Some(naga::ResourceBinding { group: 0, binding: 5 }))
        .expect("frame compute output binding");
    assert_eq!(
        module.types[output.ty].inner,
        naga::TypeInner::Image {
            dim: naga::ImageDimension::D2,
            arrayed: false,
            class: naga::ImageClass::Storage {
                format: naga::StorageFormat::Rgba16Float,
                access: naga::StorageAccess::STORE
            },
        }
    );
    for (semantic, (width, height)) in SEMANTICS
        .iter()
        .filter_map(|semantic| semantic.workgroup_size().map(|group| (semantic, group)))
    {
        assert!(
            module.entry_points.iter().any(|entry| {
                entry.name == semantic.entry
                    && entry.stage == naga::ShaderStage::Compute
                    && entry.workgroup_size == [width, height, 1]
            }),
            "missing or mismatched compute entry {}",
            semantic.entry
        );
    }
    assert!(
        module
            .entry_points
            .iter()
            .any(|entry| entry.name == "dof_downsample_single"
                && entry.stage == naga::ShaderStage::Compute
                && entry.workgroup_size == [8, 8, 1])
    );
}

#[test]
fn only_unblended_offscreen_stages_have_compute_equivalents() {
    let expected = [
        ("bloom_mask", (8, 8)),
        ("bloom_hblur", (64, 1)),
        ("bloom_vblur", (1, 64)),
        ("book_hblur", (64, 1)),
        ("book_vblur", (1, 64)),
        ("dof_downsample", (8, 8)),
        ("dof_hblur", (64, 1)),
        ("dof_vblur", (1, 64)),
        ("dof_small", (8, 8)),
    ];
    for semantic in SEMANTICS {
        let workgroup = expected
            .iter()
            .find(|(entry, _)| *entry == semantic.entry)
            .map(|(_, group)| *group);
        assert_eq!(semantic.workgroup_size(), workgroup, "{}", semantic.entry);
    }
    for (entry, _) in expected {
        let original = SEMANTICS.iter().find(|s| s.entry == entry).expect("semantic");
        for blend in [Blend::Add, Blend::Mix, Blend::Fade] {
            let blended = Semantic { blend, ..*original };
            assert_eq!(blended.workgroup_size(), None);
        }
    }
}

/// HSLMatrix.vsh's rows go where the shaders read them, after the values they came from.
#[test]
fn the_matrix_slots() {
    let mut values = [0.0; SLOTS];
    values[..4].copy_from_slice(&[0.0, 1.0, 1.0, 1.0]);
    values[4] = 0.5;
    semantics::hsl_matrix(&mut values);
    assert_eq!(values[4], 0.5);
    assert!((values[8] - 1.0).abs() < 1e-5);
    assert!((values[13] - 1.0).abs() < 1e-5);
    assert!((values[18] - 1.0).abs() < 1e-5);
}

#[test]
fn hdr_bloom_mask_math_matches_in_raster_and_compute() {
    let body = crate::render::shader_fn_body;
    let raster = include_str!("../shaders/dao_frame.wesl");
    let compute = include_str!("../shaders/dao_frame_compute.wgsl");
    assert_eq!(body(raster, "hdr_bloom_mask"), body(compute, "hdr_bloom_mask"));
    for shader in [raster, compute] {
        assert!(body(shader, "bloom_mask").contains("hdr_bloom_mask(c, value(0u), value(1u))"));
    }
    let comp = body(raster, "bloom_comp");
    assert!(comp.contains("mask.a * mask.a * value(0u)"));
}

#[test]
fn hdr_bloom_decodes_only_the_authored_brightness_offset() {
    use paragon_core::rendering::frame_effects::PlannedDraw;
    use paragon_core::rendering::frame_effects::effect_file::{Surface, Texture};

    let semantic = SEMANTICS.iter().position(|s| s.entry == "bloom_mask").unwrap();
    let mut plan = FramePlan {
        steps: vec![PlannedStep::Draw(PlannedDraw {
            semantic,
            into: Surface::BackBuffer,
            inputs: [Texture::None, Texture::None],
            values: vec![PlannedValue::Literal(-0.5), PlannedValue::Literal(1.0)],
        })],
        ..default()
    };
    linearize_bloom_brightness(&mut plan);
    let PlannedStep::Draw(draw) = &plan.steps[0] else {
        panic!("expected bloom mask");
    };
    let PlannedValue::Literal(offset) = draw.values[0] else {
        panic!("expected a brightness offset");
    };
    let expected = crate::render::frame_space::srgb_to_linear_rgb(Vec3::splat(0.5)).x;
    assert!((offset + expected).abs() < 1e-6);
    assert_eq!(draw.values[1], PlannedValue::Literal(1.0));

    // The neutral-colour case of the shader: dark stone stays out of the mask and fire keeps headroom.
    let mask = |rgb: f32, alpha: f32| {
        let weight = (rgb + offset).max(0.0) * 2.0;
        let rgb = rgb * weight;
        (rgb / (1.0 + 0.25 * rgb), (alpha * weight).clamp(0.0, 1.0))
    };
    assert_eq!(mask(0.015, 1.0), (0.0, 0.0));
    let (highlight, alpha) = mask(2.0, 1.0);
    assert!(highlight > 1.0 && highlight < 4.0);
    assert_eq!(alpha, 1.0);
    let (_, edge_alpha) = mask(0.5, 0.5);
    assert!(edge_alpha * edge_alpha < edge_alpha * 0.3);
}

#[test]
fn frame_effects_run_before_bevy_dithering_and_ui() {
    use bevy::ecs::schedule::IntoSystemSet;

    let mut schedule = Schedule::new(Core3d);
    schedule.add_systems((
        frame_effect_systems(),
        tonemapping.in_set(Core3dSystems::PostProcess),
        bevy::ui_render::ui_pass.after(Core3dSystems::PostProcess),
    ));
    schedule.initialize(&mut World::new()).expect("valid Core3d schedule");
    let index = |set| {
        let systems = schedule.graph().systems_in_set(set).unwrap();
        schedule
            .systems()
            .unwrap()
            .position(|(key, _)| systems.contains(&key))
            .unwrap()
    };
    let scene = index(frame_effects.into_system_set().intern());
    let tone = index(tonemapping.into_system_set().intern());
    let ui = index(bevy::ui_render::ui_pass.into_system_set().intern());
    let postprocess = schedule
        .graph()
        .systems_in_set(Core3dSystems::PostProcess.intern())
        .unwrap();
    assert_eq!(postprocess.len(), 2);
    assert!(scene < tone && tone < ui);
}

#[test]
fn frame_effects_run_after_bevy_bloom_and_before_tonemapping() {
    use bevy::ecs::schedule::IntoSystemSet;

    let mut schedule = Core3d::base_schedule();
    schedule.add_systems((
        crate::render::gtao::gtao_pass
            .before(bevy::post_process::bloom::bloom)
            .in_set(Core3dSystems::PostProcess),
        frame_effect_systems(),
        bevy::post_process::bloom::bloom
            .before(tonemapping)
            .in_set(Core3dSystems::PostProcess),
        tonemapping.in_set(Core3dSystems::PostProcess),
        bevy::anti_alias::smaa::smaa
            .after(tonemapping)
            .in_set(Core3dSystems::PostProcess),
        bevy::anti_alias::contrast_adaptive_sharpening::cas
            .after(bevy::anti_alias::smaa::smaa)
            .in_set(Core3dSystems::PostProcess),
        bevy::ui_render::ui_pass.after(Core3dSystems::PostProcess),
    ));
    let mut world = World::new();
    schedule.initialize(&mut world).expect("valid Core3d schedule");
    let key_of = |set| *schedule.graph().systems_in_set(set).unwrap().iter().next().unwrap();
    let index = |key| schedule.systems().unwrap().position(|(k, _)| k == key).unwrap();
    let gtao = index(key_of(crate::render::gtao::gtao_pass.into_system_set().intern()));
    let bloom = index(key_of(bevy::post_process::bloom::bloom.into_system_set().intern()));
    let scene = index(key_of(frame_effects.into_system_set().intern()));
    let tone = index(key_of(tonemapping.into_system_set().intern()));
    let smaa = index(key_of(bevy::anti_alias::smaa::smaa.into_system_set().intern()));
    let cas = index(key_of(
        bevy::anti_alias::contrast_adaptive_sharpening::cas
            .into_system_set()
            .intern(),
    ));
    let ui = index(key_of(bevy::ui_render::ui_pass.into_system_set().intern()));
    assert!(gtao < bloom && bloom < scene && scene < tone && tone < smaa && smaa < cas && cas < ui);
}

#[test]
fn strip_replaced_effects_removes_replaced_draws_and_prunes_unused_copies_and_targets() {
    use paragon_core::rendering::frame_effects::PlannedDraw;
    use paragon_core::rendering::frame_effects::effect_file::{Surface, TargetSize, Texture};

    let target_def = |name: &str, half: bool| TargetSize {
        name: name.into(),
        shared: true,
        own_texture: true,
        width: if half { "BACKBUFFER_WIDTH/2" } else { "BACKBUFFER_WIDTH" }.to_owned(),
        height: if half {
            "BACKBUFFER_HEIGHT/2"
        } else {
            "BACKBUFFER_HEIGHT"
        }
        .to_owned(),
    };
    let copy_bb = |dest: &str| PlannedStep::Copy {
        source: Surface::BackBuffer,
        destination: Surface::Target(dest.into()),
    };
    let draw = |entry: &str, into: Surface, inputs: [Texture; 2]| {
        let semantic = SEMANTICS.iter().position(|s| s.entry == entry).unwrap();
        PlannedStep::Draw(PlannedDraw {
            semantic,
            into,
            inputs,
            values: Vec::new(),
        })
    };
    let make_plan = |with_grade: bool| {
        let mut steps = vec![
            copy_bb("BackBufferCopy"),
            draw(
                "bloom_mask",
                Surface::Target("LightMask".into()),
                [Texture::Target("BackBufferCopy".into()), Texture::None],
            ),
            draw(
                "bloom_hblur",
                Surface::Target("Downsampled16".into()),
                [Texture::Target("LightMask".into()), Texture::None],
            ),
            draw(
                "bloom_vblur",
                Surface::Target("LightMask".into()),
                [Texture::Target("Downsampled16".into()), Texture::None],
            ),
            draw(
                "bloom_comp",
                Surface::BackBuffer,
                [Texture::Target("LightMask".into()), Texture::None],
            ),
            copy_bb("BackBufferCopy"),
            draw(
                "dof_downsample",
                Surface::Target("DownsampledCoC".into()),
                [Texture::Target("BackBufferCopy".into()), Texture::None],
            ),
            draw(
                "dof_compose",
                Surface::BackBuffer,
                [Texture::Target("DownsampledCoC".into()), Texture::None],
            ),
            copy_bb("BackBufferCopy"),
        ];
        if with_grade {
            steps.push(draw(
                "grade",
                Surface::BackBuffer,
                [Texture::Target("BackBufferCopy".into()), Texture::Curve],
            ));
        }
        steps.push(draw("color_fade", Surface::BackBuffer, [Texture::None, Texture::None]));
        FramePlan {
            targets: vec![
                target_def("BackBufferCopy", false),
                target_def("LightMask", true),
                target_def("Downsampled16", true),
                target_def("DownsampledCoC", true),
            ],
            steps,
            ..default()
        }
    };

    // Vanilla mode preserves everything untouched.
    let mut vanilla = make_plan(true);
    strip_replaced_effects(&mut vanilla, BloomMode::Vanilla);
    assert_eq!(vanilla.steps.len(), 11);
    assert_eq!(vanilla.targets.len(), 4);

    // Replacement bloom prunes LightMask and Downsampled16 while preserving BackBufferCopy and
    // DownsampledCoC for vanilla DoF and grade.
    let mut bloom_only = make_plan(true);
    strip_replaced_effects(&mut bloom_only, BloomMode::Natural);
    let bloom_only_targets: Vec<&str> = bloom_only.targets.iter().map(|t| t.name.as_ref()).collect();
    assert_eq!(bloom_only_targets, vec!["BackBufferCopy", "DownsampledCoC"]);
    assert!(!bloom_only_targets.contains(&"LightMask"));
    assert!(!bloom_only_targets.contains(&"Downsampled16"));

    // Replacement bloom with no DoF and no grade (only color_fade): prunes all copies and targets.
    let mut fade_only = make_plan(false);
    fade_only
        .steps
        .retain(|step| !matches!(step, PlannedStep::Draw(d) if SEMANTICS[d.semantic].family == Family::Dof));
    strip_replaced_effects(&mut fade_only, BloomMode::Natural);
    assert_eq!(fade_only.steps.len(), 1);
    assert!(matches!(
        &fade_only.steps[0],
        PlannedStep::Draw(d) if SEMANTICS[d.semantic].entry == "color_fade"
    ));
    assert!(fade_only.targets.is_empty());
}

#[test]
fn grade_uses_the_area_white_in_linear_hdr() {
    let source = include_str!("../shaders/dao_frame.wesl");
    let grade = crate::render::shader_fn_body(source, "grade");
    assert!(grade.contains("hsl(linear_to_srgb_extended(tonemap_linear(input.rgb, values.v[5].xyz)))"));
    assert!(grade.contains("return vec4<f32>(hdr_highlight(curve, input.rgb, values.v[5].w), input.a);"));
    assert_eq!(grade.matches("textureSampleLevel(extra").count(), 3);
}

#[test]
fn tonemap_linear_preserves_below_knee_and_shifts_hdr_highlights_to_white() {
    use crate::render::frame_space::srgb_to_linear_rgb;

    const START: f32 = 0.50;
    let source = include_str!("../shaders/dao_frame.wesl");
    let tonemap = crate::render::shader_fn_body(source, "tonemap_linear");
    assert!(tonemap.contains("const START: f32 = 0.50"));
    assert!(tonemap.contains("compress_highlight(AGX_INSET * c, START)"));

    let inset = Mat3::from_cols(
        Vec3::new(0.84, 0.075, 0.022),
        Vec3::new(0.135, 0.84, 0.138),
        Vec3::new(0.025, 0.085, 0.84),
    );
    let outset = Mat3::from_cols(
        Vec3::new(1.208_001_5, -0.106_425_02, -0.014_154_02),
        Vec3::new(-0.191_418_8, 1.227_465_4, -0.196_641_68),
        Vec3::new(-0.016_582_67, -0.121_040_4, 1.210_795_8),
    );
    let d = 1.0 - START;
    let compress = |v: f32| {
        if v <= START { v } else { 1.0 - (d * d) / (v + d - START) }
    };
    let roll = |linear: Vec3, white_lin: Vec3| {
        let scale = white_lin.max(Vec3::splat(0.001));
        let c = linear.max(Vec3::ZERO) / scale;
        let rolled = (inset * c).map(compress);
        (outset * rolled).clamp(Vec3::ZERO, Vec3::ONE) * scale
    };
    for white_val in [0.15_f32, 0.25, 1.0] {
        let white = Vec3::splat(white_val);
        for ratio in [0.0_f32, 0.05, 0.2, 0.45] {
            let input = Vec3::splat(ratio * white_val);
            assert!(roll(input, white).abs_diff_eq(input, 1e-5));
        }
        let mid = roll(white, white);
        let brighter = roll(white * 2.0, white);
        assert!(mid.x < brighter.x && brighter.x < white_val);
    }
    // Bright red-orange HDR fire shifts through golden-yellow toward incandescent white instead of clipping pink.
    let fire = srgb_to_linear_rgb(Vec3::new(0.80, 0.30, 0.10));
    let fire_mid = roll(fire * 8.0, Vec3::ONE);
    assert!(
        fire_mid.y > 0.50 && fire_mid.y > fire_mid.z + 0.30,
        "fire should be golden-yellow: {fire_mid}"
    );
    let fire_core = roll(fire * 64.0, Vec3::ONE);
    assert!(
        fire_core.min_element() > 0.80,
        "extreme core reaches white: {fire_core}"
    );
    // Bright blue HDR magic shifts through cyan toward white instead of ACES purple.
    let blue = srgb_to_linear_rgb(Vec3::new(0.20, 0.40, 0.80));
    let blue_mid = roll(blue * 8.0, Vec3::ONE);
    assert!(
        blue_mid.y > blue_mid.x + 0.15 && blue_mid.z > 0.85,
        "blue magic should shift cyan-white: {blue_mid}"
    );
}

#[test]
fn linked_frame_shader_validates_for_vulkan_and_metal() {
    use bevy::shader::{ShaderCache, ShaderCacheSource};
    use naga::back::{msl, spv};
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    let mut cache = ShaderCache::new((), |_, source, _| match source {
        ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
        _ => panic!("expected WGSL"),
    });
    let mut shaders = Assets::<Shader>::default();
    let mut register = |source, path| {
        let shader = Shader::from_wesl(source, path);
        let handle = shaders.add(shader.clone());
        cache.set_shader(handle.id(), shader);
        handle
    };
    let _fullscreen = register(
        "struct FullscreenVertexOutput {
                @builtin(position) position: vec4<f32>,
                @location(0) uv: vec2<f32>,
            }",
        "embedded://bevy_core_pipeline/fullscreen_vertex_shader.wesl",
    );
    let _common = register(
        include_str!("../shaders/dao_common.wesl"),
        "embedded://paragon_engine/render/shaders/dao_common.wesl",
    );
    let frame = register(
        include_str!("../shaders/dao_frame.wesl"),
        "embedded://paragon_engine/render/shaders/dao_frame.wesl",
    );
    let wgsl = cache.get(0, frame.id(), &[]).unwrap();
    let module = naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    let shoulder = module
        .entry_points
        .iter()
        .position(|entry| entry.name == "highlight_shoulder")
        .expect("highlight_shoulder entry point");
    for (handle, global) in module.global_variables.iter() {
        assert_eq!(
            !info.get_entry_point(shoulder)[handle].is_empty(),
            matches!(
                global.binding,
                Some(naga::ResourceBinding {
                    group: 0,
                    binding: 0 | 4
                })
            )
        );
    }
    spv::write_vec(&module, &info, &spv::Options::default(), None).expect("Vulkan SPIR-V");
    let (_, translation) = msl::write_string(
        &module,
        &info,
        &msl::Options::default(),
        &msl::PipelineOptions::default(),
    )
    .expect("Metal MSL");
    assert!(translation.entry_point_names.into_iter().all(|entry| entry.is_ok()));
}

/// Every row's values fit its uniform, and none but the matrix's reach its slots.
#[test]
fn the_rows_fit() {
    for semantic in SEMANTICS {
        let count: usize = semantic
            .values
            .iter()
            .map(|p| if matches!(p, Param::V(_)) { 4 } else { 1 })
            .sum();
        assert!(
            count <= if semantic.vertex.is_some() { 8 } else { SLOTS },
            "{}",
            semantic.name
        );
    }
}

#[test]
fn hdr_shoulder_is_c1_monotone_and_preserves_graded_hue() {
    let shader = include_str!("../shaders/dao_frame.wesl");
    let shoulder = crate::render::shader_fn_body(shader, "hdr_highlight");
    assert!(shoulder.contains("if d == 0.0"));
    assert!(shoulder.contains("1.0 + d * x * x / (x * x + d * (x + 0.25))"));
    assert!(shoulder.contains("return sdr * gain;"));
    assert!(crate::render::shader_fn_body(shader, "highlight_shoulder").contains("hdr_highlight("));

    // 'sdr' includes the existing AgX, HSL and curve lookup. The new shoulder must
    // preserve that result (including its colour ratios), even for a non-neutral grade.
    let map = |sdr: Vec3, scene: Vec3, peak: f32| {
        let x = scene.max_element() - 1.0;
        if peak <= 1.0 || x <= 0.0 {
            return sdr;
        }
        let d = peak - 1.0;
        sdr * (1.0 + d * x * x / (x * x + d * (x + 0.25)))
    };
    let fire = Vec3::new(1.0, 0.55, 0.08);
    let blue = Vec3::new(0.1, 0.5, 1.0);
    for peak in [1.0, 1.01, 1.5, 2.0, 4.0] {
        for sdr in [fire, blue, Vec3::ONE, Vec3::ZERO] {
            for value in [0.0, 0.18, 0.5, 0.99, 1.0] {
                assert_eq!(map(sdr, fire * value, peak), sdr);
            }
            let h = 0.001;
            let slope = (map(sdr, blue * (1.0 + h), peak) - sdr) / h;
            assert!(slope.abs().max_element() < 0.005);
            let mut last = sdr;
            for i in 1..=4096 {
                let rgb = map(sdr, blue * (1.0 + i as f32 / 64.0), peak);
                assert!(rgb.cmpge(last - 1e-6).all() && rgb.max_element() <= peak);
                assert!(rgb.cross(sdr).abs().max_element() < 1e-6);
                if peak == 1.0 {
                    assert_eq!(rgb, sdr);
                }
                last = rgb;
            }
            let limit = map(sdr, Vec3::splat(65504.0), peak);
            assert!(limit.abs_diff_eq(sdr * peak, 0.0002));
        }
    }
}
