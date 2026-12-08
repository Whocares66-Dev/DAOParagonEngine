use super::plan::linearize_bloom_brightness;
use super::*;
use bevy::shader::ShaderDefVal;
use paragon_core::rendering::frame_effects::{PlannedStep, PlannedValue};

#[test]
fn compute_shader_variants_match_the_dispatch_and_storage_formats() {
    let shaders = [
        (
            include_str!("../shaders/dao_frame_compute.wgsl"),
            naga::StorageFormat::Rgba8Unorm,
        ),
        (
            include_str!("../shaders/dao_frame_compute_hdr.wgsl"),
            naga::StorageFormat::Rgba16Float,
        ),
    ];
    for (shader, format) in shaders {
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
                    format,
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

/// IlluminationMaskMult.psh scales the whole texel it samples, alpha with it (`texld r0` then `mul r0, r0, r1.x`
/// into oC0): the bloom mask keeps the back buffer's alpha, which the blurs' centre test and FinalComp's SRCALPHA
/// blend read, and puts no alpha of its own in place of it.
#[test]
fn the_bloom_mask_scales_the_frame_alpha_with_its_colour() {
    let body = crate::render::shader_fn_body(include_str!("../shaders/dao_frame.wesl"), "bloom_mask");
    assert!(
        body.contains("let c = textureSample(source, point_sampler, in.uv);"),
        "the mask samples the whole texel, alpha included: {body}"
    );
    assert!(
        body.contains("let mask = c * (dot(mask_rgb, LUMA) + value(0u)) * (1.0 + value(1u));"),
        "the whole texel is scaled by the mask: {body}"
    );
    assert!(
        body.contains("return saturate(mask);"),
        "vanilla mode clamps the whole texel: {body}"
    );
}

#[test]
fn hdr_bloom_mask_math_matches_in_raster_and_compute() {
    let body = crate::render::shader_fn_body;
    let raster = include_str!("../shaders/dao_frame.wesl");
    let compute = include_str!("../shaders/dao_frame_compute_hdr.wgsl");
    assert_eq!(body(raster, "hdr_bloom_mask"), body(compute, "hdr_bloom_mask"));
    for shader in [raster, compute] {
        assert!(body(shader, "bloom_mask").contains("hdr_bloom_mask(c, value(0u), value(1u))"));
    }
    let comp = body(raster, "bloom_comp");
    assert!(comp.contains("mask.a * mask.a * value(0u)"));
    assert!(comp.contains("mask.a * value(0u)"));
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
    assert!((offset + 0.214_041_14).abs() < 1e-6);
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
fn grade_uses_the_area_white_and_keeps_the_vanilla_matrix_path() {
    let source = include_str!("../shaders/dao_frame.wesl");
    let grade = crate::render::shader_fn_body(source, "grade");
    assert!(grade.contains("shoulder(hsl(linear_to_srgb_extended(lift_shadows(input.rgb))), values.v[5].xyz)"));
    assert!(grade.contains("srgb_to_linear_extended(curve_srgb)"));
    assert!(grade.contains("let m = hsl(input.rgb);"));
    assert!(grade.contains("return vec4<f32>(saturate(curve_srgb), input.a);"));
    assert_eq!(grade.matches("textureSampleLevel(extra").count(), 3);
}

#[test]
fn shoulder_preserves_below_knee_and_reaches_white_smoothly() {
    const KNEE: f32 = 0.76;
    const RANGE: f32 = 1.5;
    let source = include_str!("../shaders/dao_frame.wesl");
    let shoulder = crate::render::shader_fn_body(source, "shoulder");
    assert!(shoulder.contains("const KNEE: f32 = 0.76"));
    assert!(shoulder.contains("const RANGE: f32 = 1.5"));
    assert!(shoulder.contains("select(rolled * white, colour, normalized <= vec3<f32>(KNEE))"));
    assert!(shoulder.contains("remaining * remaining / (1.0 + shape * t)"));

    let roll = |input: f32, white: f32| {
        if input <= white * KNEE {
            return input.max(0.0);
        }
        let t = ((input / white - KNEE) / (RANGE - KNEE)).clamp(0.0, 1.0);
        let shape = (RANGE - KNEE) / (1.0 - KNEE) - 2.0;
        white * (1.0 - (1.0 - KNEE) * (1.0 - t).powi(2) / (1.0 + shape * t))
    };
    for white in [0.40, 0.52, 0.54, 1.0] {
        for ratio in [0.0, 0.08, 0.2, 0.5, KNEE] {
            let input = ratio * white;
            assert_eq!(roll(input, white), input);
        }
        let knee = white * KNEE;
        let limit = white * RANGE;
        let delta = white * 0.001;
        assert!(((roll(knee + delta, white) - knee) / delta - 1.0).abs() < 0.01);
        assert!(roll(white, white) < roll(1.25 * white, white));
        assert!(roll(1.25 * white, white) < white);
        assert!((white - roll(limit - delta, white)) / delta < 0.01);
        assert_eq!(roll(limit, white), white);
        assert_eq!(roll(4.0 * white, white), white);
    }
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
        "embedded://paragon/render/shaders/dao_common.wesl",
    );
    let frame = register(
        include_str!("../shaders/dao_frame.wesl"),
        "embedded://paragon/render/shaders/dao_frame.wesl",
    );
    for hdr in [false, true] {
        let wgsl = cache
            .get(0, frame.id(), &[ShaderDefVal::Bool("DAO_HDR_FRAME".into(), hdr)])
            .unwrap();
        let module = naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        let shoulder = module
            .entry_points
            .iter()
            .position(|entry| entry.name == "highlight_shoulder");
        assert_eq!(shoulder.is_some(), hdr);
        if let Some(shoulder) = shoulder {
            for (handle, global) in module.global_variables.iter() {
                assert_eq!(
                    !info.get_entry_point(shoulder)[handle].is_empty(),
                    global.binding == Some(naga::ResourceBinding { group: 0, binding: 0 })
                );
            }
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
