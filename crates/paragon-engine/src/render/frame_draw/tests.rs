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
fn fade_radial_accumulates_and_desaturates_in_gamma_space() {
    let source = include_str!("../shaders/dao_frame.wesl");
    let body = crate::render::shader_fn_body(source, "fade_radial");
    let tap = body
        .find("linear_to_srgb_extended(frame_at(")
        .expect("fade_radial must encode taps with linear_to_srgb_extended");
    let grey = body
        .find("dot(blur, vec3<f32>(0.30, 0.59, 0.11))")
        .expect("fade_radial must compute grey luma from gamma-space blur");
    let out = body
        .find("return out(srgb_to_linear_extended(mix(grey, blur, keep)));")
        .expect("fade_radial must decode mixed gamma result back to linear HDR");
    assert!(tap < grey && grey < out);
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
    assert!((offset + 0.217_637_64).abs() < 1e-6);
    assert_eq!(draw.values[1], PlannedValue::Literal(1.0));

    let shader = include_str!("../shaders/dao_frame.wesl");
    let luma = shader.lines().find(|line| line.starts_with("const LUMA:")).unwrap();
    let mask = crate::render::shader_fn_body(shader, "hdr_bloom_mask")
        .split_once('{')
        .unwrap()
        .1
        .replace("return ", "let result = ");
    for (rgb, alpha, check) in [
        (0.015, 1.0, "all(result == vec4f(0.0))"),
        (2.0, 1.0, "result.r > 1.0 && result.r < 4.0 && result.a == 1.0"),
        (0.5, 0.5, "result.a > 0.0 && result.a < 0.3"),
    ] {
        crate::render::shader_validation::check_constants(&format!(
            "{luma}
            const c = vec4f(vec3f({rgb:?}), {alpha:?});
            const brightness = {offset:?}f;
            const contrast = 1.0f;
            {mask}
            const_assert {check};"
        ));
    }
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

    let source = include_str!("../shaders/dao_frame.wesl");
    let matrices = source
        .split_once("const AGX_INSET")
        .unwrap()
        .1
        .split_once("fn compress_highlight")
        .unwrap()
        .0;
    let body = |name| crate::render::shader_fn_body(source, name).split_once('{').unwrap().1;
    // Inline the pure compression helper so Naga can evaluate the shader without a GPU.
    let compress = body("compress_highlight")
        .replace("rolled", "curve")
        .replace("return ", "let rolled = ");
    let tonemap = body("tonemap_linear")
        .replace(
            "let rolled = compress_highlight(AGX_INSET * c, START);",
            &format!("let v = AGX_INSET * c; let start = START; {compress}"),
        )
        .replace("return ", "let result = ");
    let check = |input: Vec3, white: f32, condition: &str| {
        let [r, g, b] = input.to_array();
        crate::render::shader_validation::check_constants(&format!(
            "const AGX_INSET{matrices}
            const white_lin = vec3f({white:?});
            const linear = vec3f({r:?}, {g:?}, {b:?});
            {tonemap}
            const_assert {condition};"
        ));
    };
    for white in [0.15, 0.25, 1.0] {
        for ratio in [0.0, 0.05, 0.2, 0.45] {
            check(
                Vec3::splat(ratio * white),
                white,
                "all(abs(result - linear) < vec3f(1e-5))",
            );
        }
        check(
            Vec3::splat(white),
            white,
            "result.x > 0.74 * white_lin.x && result.x < 0.76 * white_lin.x",
        );
        check(
            Vec3::splat(2.0 * white),
            white,
            "result.x > 0.86 * white_lin.x && result.x < white_lin.x",
        );
    }
    let fire = srgb_to_linear_rgb(Vec3::new(0.80, 0.30, 0.10));
    check(fire * 8.0, 1.0, "result.y > 0.50 && result.y > result.z + 0.30");
    check(fire * 64.0, 1.0, "all(result > vec3f(0.80))");
    let blue = srgb_to_linear_rgb(Vec3::new(0.20, 0.40, 0.80));
    check(blue * 8.0, 1.0, "result.y > result.x + 0.15 && result.z > 0.85");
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
fn hdr_shoulder_keeps_the_knee_and_approaches_peak_with_a_common_rgb_gain() {
    let shader = include_str!("../shaders/dao_frame.wesl");
    let shoulder = crate::render::shader_fn_body(shader, "hdr_highlight");
    assert!(shoulder.contains("if d == 0.0"));
    assert!(shoulder.contains("return sdr * gain;"));
    assert!(crate::render::shader_fn_body(shader, "highlight_shoulder").contains("hdr_highlight("));

    assert!(shoulder.contains("if x <= 0.0"));
    let gain = shoulder.split_once("let gain = ").unwrap().1;
    let gain = gain.split_once(';').unwrap().0;
    // Validate the shader's gain at the knee, along the shoulder and at the fp16 ceiling.
    for d in [0.01, 0.5, 1.0, 3.0] {
        let mut series = format!("const d = {d:?}f; const x0 = 0.001f; const g0 = 1.0f;");
        for i in 1..=6 {
            let previous = i - 1;
            let expr = gain.replace('x', &format!("x{i}"));
            series.push_str(&format!(
                "const x{i} = x{previous} * 10.0; const g{i} = {expr}; const_assert g{i} > g{previous};"
            ));
        }
        crate::render::shader_validation::check_constants(&series);
        for (x, condition) in [
            (0.001, "result >= 1.0 && result - 1.0 < 0.000005"),
            (0.5, "result > 1.0 && result < 1.0 + d"),
            (65503.0, "abs(result - 1.0 - d) < 0.0002"),
        ] {
            crate::render::shader_validation::check_constants(&format!(
                "const x = {x:?}f; const d = {d:?}f; const result = {gain}; const_assert {condition};"
            ));
        }
    }
}

#[test]
fn dof_coc_helpers_match_in_raster_and_compute() {
    let body = crate::render::shader_fn_body;
    let raster = include_str!("../shaders/dao_dof.wesl");
    let compute = include_str!("../shaders/dao_frame_compute.wgsl");
    for name in [
        "pack_coc",
        "unpack_coc",
        "near_from_coc",
        "far_from_coc",
        "distance_from_depth",
    ] {
        assert_eq!(body(raster, name), body(compute, name), "mismatch in {name}");
    }
    assert!(body(raster, "compose_far_coc").contains("textureNumSamples(depth)"));
    assert!(body(raster, "downsample_pixel_coc").contains("textureNumSamples(depth)"));
    assert!(body(compute, "dof_downsample").contains("textureNumSamples(depth)"));
}
