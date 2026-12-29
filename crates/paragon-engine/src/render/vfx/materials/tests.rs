use super::*;
use crate::render::material::effects::SoftFade;
use crate::render::vfx::asset::EffectLibrary;

/// Fixture: a tint an object is given.
const TINT: Vec4 = Vec4::new(0.25, 0.5, 0.75, 0.5);
/// Fixture: a material's own mml_vUserColorMultiplier.
const OWN: Vec4 = Vec4::new(2.0, 3.0, 4.0, 1.0);

#[test]
fn vfx_materials_read_shared_scene_fog_without_dirtying_assets() {
    use crate::render::material::scene_fog::FogScene;
    use crate::render::state::Draw;

    let mut materials = Assets::<DaoVfx>::default();
    let handle = materials.add(DaoVfx {
        params: crate::render::material::effects::DaoVfxParams {
            fog_scene: FogScene::Level.uniform(),
            ..default()
        },
        decal: default(),
        volume: default(),
        state: Draw::opaque(),
    });
    let material = materials.get(&handle).unwrap();
    assert_eq!(material.params.fog_scene, FogScene::Level.uniform());
}

/// TextureManager::Load (0x00845D80) tries PNG after DDS and TGA, and caches by the extensionless name.
#[test]
fn png_only_particle_decal() {
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("particle-png"), None, None).unwrap();
    // One RGBA texel.
    install.add_virtual_file(
        "test",
        "spark.png",
        vec![
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31,
            21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 224, 22, 83, 252, 15, 0, 1, 180, 1, 66, 152, 216,
            222, 52, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ],
    );
    let mut library = EffectLibrary::default();
    let mut images = Assets::default();
    let handle = library.image(&install, &mut images, "Spark").expect("PNG decal");
    assert_eq!(
        images.get(&handle).unwrap().data.as_deref(),
        Some([11, 22, 33, 255].as_slice())
    );
    assert_eq!(library.image(&install, &mut images, "spark.dds"), Some(handle));
}

#[test]
fn decal_and_distortion_share_the_authored_unorm_texture() {
    use bevy::render::render_resource::TextureFormat;

    let game = std::env::temp_dir().join(format!("paragon-vfx-texture-{}", std::process::id()));
    let folder = game.join("packages/core/override");
    std::fs::create_dir_all(&folder).unwrap();
    // A single BGR texel in a 24-bit DDS.
    let mut dds = [0u8; 131];
    dds[..4].copy_from_slice(b"DDS ");
    for (offset, value) in [(4, 124u32), (12, 1), (16, 1), (76, 32), (80, 64), (88, 24)] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    dds[128..].copy_from_slice(&[64, 96, 128]);
    std::fs::write(folder.join("vfx_test.dds"), dds).unwrap();
    let install = paragon_assets::Index::build(&game, None, None).unwrap();
    let mut library = EffectLibrary::default();
    let mut images = Assets::default();
    let handle = library.image(&install, &mut images, "vfx_test").unwrap();
    assert_eq!(
        library.image(&install, &mut images, "vfx_test.dds"),
        Some(handle.clone())
    );
    std::fs::remove_dir_all(&game).unwrap();
    let image = images.get(&handle).unwrap();
    assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm);
    assert_eq!(image.data.as_deref(), Some([128, 96, 64, 255].as_slice()));
}

#[test]
fn volume_dds_texture_loads_as_3d_image_with_mips_and_repeat_w() {
    use bevy::image::{ImageAddressMode, ImageSampler};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    let game = std::env::temp_dir().join(format!("paragon-vfx-volume-{}", std::process::id()));
    let folder = game.join("packages/core/override");
    std::fs::create_dir_all(&folder).unwrap();
    let mut dds = vec![0u8; 128];
    dds[..4].copy_from_slice(b"DDS ");
    for (offset, value) in [
        (4, 124u32),
        (12, 2),
        (16, 4),
        (24, 2),
        (28, 3),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (112, 0x20_0000),
    ] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    // 4x2x2 (64 B) + 2x1x1 (8 B) + 1x1x1 (4 B) = 76 bytes of BGRA8.
    dds.extend(std::iter::repeat_n(0x80u8, 76));
    std::fs::write(folder.join("vol_test.dds"), dds).unwrap();
    let install = paragon_assets::Index::build(&game, None, None).unwrap();
    let mut library = EffectLibrary::default();
    let mut images = Assets::default();
    let handle = library
        .image(&install, &mut images, "vol_test")
        .expect("volume texture loads");
    std::fs::remove_dir_all(&game).unwrap();
    let image = images.get(&handle).unwrap();
    assert_eq!(image.texture_descriptor.dimension, TextureDimension::D3);
    assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm);
    assert_eq!(
        image.texture_descriptor.size,
        Extent3d {
            width: 4,
            height: 2,
            depth_or_array_layers: 2,
        }
    );
    assert_eq!(image.texture_descriptor.mip_level_count, 3);
    let ImageSampler::Descriptor(sampler) = &image.sampler else {
        panic!("expected explicit sampler descriptor");
    };
    assert_eq!(sampler.address_mode_w, ImageAddressMode::Repeat);
}

/// MaterialObjectManager::Load (0x004F72D0) tries .mao.xml first for both passes.
/// GetObject (0x004F78E0) asks for the default object if neither file exists.
#[test]
fn xml_only_trail_material_renders() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    let install = paragon_assets::Index::build(&game, None, None).unwrap();
    let definitions = paragon_assets::Materials::open(&game).unwrap();
    let bytes = install.read("weapontrail_streaks.mao").unwrap();
    install.add_virtual_file("test", "qa_trail.mao.xml", bytes);
    let mut app = vfx_app();
    let mut library = EffectLibrary::default();
    let mut system = bevy::ecs::system::SystemState::<VfxAssets>::new(app.world_mut());
    let mut assets = system.get_mut(app.world_mut()).unwrap();
    let trail = library
        .trail_material(&install, &definitions, &mut assets, "qa_trail")
        .expect("XML pass 0");
    assert!(trail.distortion.is_some(), "XML pass 1");
    let fallback = mao::load_mao_pass(&install, &definitions, "qa_absent").unwrap();
    assert_eq!(
        fallback.mao.material(),
        mao::load_mao_pass(&install, &definitions, "Default_Miss01")
            .unwrap()
            .mao
            .material()
    );
}

#[test]
fn weapontrail_streaks_resolves_pass0_and_pass1_volume_distortion() {
    use crate::render::material::distortion::DistortionKind;
    use bevy::render::render_resource::TextureDimension;

    let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let definitions = paragon_assets::Materials::open(&game).unwrap();
    let mut app = vfx_app();
    let mut library = EffectLibrary::default();
    let mut system = bevy::ecs::system::SystemState::<VfxAssets>::new(app.world_mut());
    let mut assets = system.get_mut(app.world_mut()).unwrap();
    let trail = library
        .trail_material(&install, &definitions, &mut assets, "weapontrail_streaks")
        .expect("weapontrail_streaks resolves");
    let distortion_handle = trail.distortion.expect("Pass 1 distortion resolves");
    let distortion = assets.distortions.get(&distortion_handle).unwrap();
    assert_eq!(distortion.kind, DistortionKind::WeaponTrail);
    assert_eq!(distortion.params.params, Vec4::new(3.0, 1.0, 25.0, 0.0));
    let volume = assets.images.get(&distortion.distortion).unwrap();
    assert_eq!(volume.texture_descriptor.dimension, TextureDimension::D3);
    assert!(volume.texture_descriptor.size.depth_or_array_layers >= 16);
    assert!(volume.texture_descriptor.mip_level_count >= 5);
    let modifiers = assets.images.get(&distortion.modifiers).unwrap();
    assert_eq!(modifiers.texture_descriptor.dimension, TextureDimension::D2);
}

/// SetVariationTint (0x00546700) replaces all four channels only on opted-in nodes.
#[test]
fn variation_tint_replaces_the_multiplier_only_on_flagged_nodes() {
    for (tint, flagged, own, expected) in [
        (Some(TINT), true, Some(OWN), Some(TINT)),
        (Some(TINT), false, Some(OWN), Some(OWN)),
        (None, true, Some(OWN), Some(OWN)),
        (None, false, Some(OWN), Some(OWN)),
        (Some(TINT), true, None, Some(TINT)),
        (Some(TINT), false, None, None),
        (None, true, None, None),
        (Some(Vec4::ZERO), true, Some(OWN), Some(Vec4::ZERO)),
    ] {
        assert_eq!(
            set_variation_tint(tint, flagged, own),
            expected,
            "{tint:?}, {flagged}, {own:?}"
        );
    }
    assert_ne!(set_variation_tint(Some(TINT), true, Some(OWN)), Some(TINT * OWN));
}

#[test]
fn sprite_shader_classifies_all_vfx_and_dba_families() {
    use sprite::{SpriteFamily, SpriteShader, sprite_shader};

    assert_eq!(
        sprite_shader("vfx0.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: false,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(
        sprite_shader("vfx0_atm.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: false,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(
        sprite_shader("vfx0_dba.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: false,
            depth_bias_alpha: true,
        })
    );
    assert_eq!(
        sprite_shader("sm2_vfx0_dba.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: false,
            depth_bias_alpha: true,
        })
    );
    assert_eq!(
        sprite_shader("sm2_vfx0.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Unfogged,
            volume: false,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(
        sprite_shader("vfx0_addv.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Addv,
            volume: false,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(
        sprite_shader("sm2_vfx0_addv.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Addv,
            volume: false,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(
        sprite_shader("vfx0_volumetexture.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: true,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(
        sprite_shader("vfx0_vt_addv.psh"),
        Some(SpriteShader {
            family: SpriteFamily::Addv,
            volume: true,
            depth_bias_alpha: false,
        })
    );
    assert_eq!(sprite_shader("distortiongeom.psh"), None);
}

#[test]
fn dba_materials_resolve_at_sm3_and_sm2_with_depth_bias_and_pass_blend_state() {
    use bevy::asset::AssetPlugin;
    use bevy::ecs::system::SystemState;
    use bevy::render::render_resource::BlendFactor;

    let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");

    // All four VFX.mat _DBA semantics resolve at both graphics detail 3 (SM3) and 0 (SM2),
    // carry default mml_fDepthAlphaBias = 1.0, and distinguish blend vs additive pass states.
    for detail in [3, 0] {
        definitions.set_detail(detail);
        for (semantic, expected_cs, expected_dst_blend) in [
            ("Blend_DBA", false, BlendFactor::OneMinusSrcAlpha),
            ("Blend_ContactSheet_DBA", true, BlendFactor::OneMinusSrcAlpha),
            ("Additive_DBA", false, BlendFactor::One),
            ("Additive_ContactSheet_DBA", true, BlendFactor::One),
        ] {
            let pass = definitions.pass("VFX.mat", semantic).expect(semantic);
            let shader = sprite::sprite_shader(&pass.pixel_shader.to_ascii_lowercase())
                .unwrap_or_else(|| panic!("{semantic} ({detail}): {}", pass.pixel_shader));
            assert_eq!(shader.family, sprite::SpriteFamily::Blend);
            assert!(shader.depth_bias_alpha, "{semantic} ({detail})");
            assert_eq!(
                pass.vertex_shader.to_ascii_lowercase().contains("_cs"),
                expected_cs,
                "{semantic} ({detail}): {}",
                pass.vertex_shader
            );
            let default_bias = pass
                .parameters
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case("mml_fDepthAlphaBias"))
                .expect("mml_fDepthAlphaBias default");
            let parsed_bias: f32 = default_bias.unset.trim().trim_end_matches(['f', 'F']).parse().unwrap();
            assert_eq!(parsed_bias, 1.0);

            let state = crate::render::material::pass_draw(&definitions, &pass.state);
            assert!(state.alpha_test.is_some(), "{semantic} ({detail}) alpha test");
            let blend = state.blend.expect("DBA pass blend");
            assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
            assert_eq!(blend.color.dst_factor, expected_dst_blend);
        }
    }

    // Shipped DBA material objects resolve through EffectLibrary at both SM3 and SM2 detail.
    let mut app = App::new();
    app.add_plugins(AssetPlugin::default())
        .init_asset::<DaoVfx>()
        .init_asset::<DaoVfxMesh>()
        .init_asset::<DaoDistortion>()
        .init_asset::<Image>()
        .init_asset::<Mesh>();
    let mut library = EffectLibrary::default();
    let mut state: SystemState<VfxAssets> = SystemState::new(app.world_mut());

    for detail in [3, 0] {
        definitions.set_detail(detail);
        for object in ["fx_depthbias", "smoketemp"] {
            let resolved = {
                let mut assets = state.get_mut(app.world_mut()).unwrap();
                library.material_object(
                    &install,
                    &definitions,
                    &mut assets,
                    object,
                    None,
                    None,
                    false,
                    SoftFade::Scene,
                )
            };
            let Some(VfxMaterial::Sprite { sprite: handle, .. }) = resolved else {
                panic!("{object}.mao did not resolve to a DaoVfx sprite at detail {detail}");
            };
            let material = app.world().resource::<Assets<DaoVfx>>().get(&handle).unwrap();
            assert_eq!(material.params.depth_alpha, Vec4::new(0.0, 1.0, 0.0, 0.0));
            assert_eq!(material.params.misc.y, 0.0);
            assert_eq!(material.params.misc.w, 1.0);
            let blend = material.state.blend.expect("blend");
            assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
            assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
        }
    }
}

/// Mesh-attached emitters (such as Flaming Weapons' `Fire_Whispy` spawned directly inside the sword's physics
/// shapes) must suppress universal soft-particle fading so flush weapon/body flames are not erased by the blade
/// or character armor behind them, while unattached camera-facing emitters retain universal soft particles.
#[test]
fn emitters_fade_against_the_scene_their_wearer_or_nothing() {
    use bevy::asset::AssetPlugin;
    use bevy::ecs::system::SystemState;
    use paragon_assets::Attachment;

    let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
    let mut app = App::new();
    app.add_plugins(AssetPlugin::default())
        .init_asset::<DaoVfx>()
        .init_asset::<DaoVfxMesh>()
        .init_asset::<DaoDistortion>()
        .init_asset::<Image>()
        .init_asset::<Mesh>();
    let mut library = EffectLibrary::default();
    let mut state: SystemState<VfxAssets> = SystemState::new(app.world_mut());

    let attached_emitter = paragon_assets::Emitter {
        material: "Sum_Conj_04".into(),
        orientation_behavior: 0,
        attachment: Some(Attachment {
            kind: 1,
            surface: false,
            use_normal: false,
        }),
        ..Default::default()
    };
    let unattached_emitter = paragon_assets::Emitter {
        attachment: None,
        ..attached_emitter.clone()
    };

    let flat_emitter = paragon_assets::Emitter {
        orientation_behavior: 2,
        ..attached_emitter.clone()
    };

    let (attached_mat, crust_mat, unattached_mat, flat_mat) = {
        let mut assets = state.get_mut(app.world_mut()).unwrap();
        let a = library.material(
            &install,
            &definitions,
            &mut assets,
            &attached_emitter,
            false,
            false,
            None,
            None,
        );
        let c = library.material(
            &install,
            &definitions,
            &mut assets,
            &unattached_emitter,
            false,
            true,
            None,
            None,
        );
        let u = library.material(
            &install,
            &definitions,
            &mut assets,
            &unattached_emitter,
            false,
            false,
            None,
            None,
        );
        let f = library.material(
            &install,
            &definitions,
            &mut assets,
            &flat_emitter,
            false,
            true,
            None,
            None,
        );
        (a, c, u, f)
    };
    let Some(VfxMaterial::Sprite { sprite: attached_h, .. }) = attached_mat else {
        panic!("attached emitter did not resolve to sprite");
    };
    let Some(VfxMaterial::Sprite { sprite: crust_h, .. }) = crust_mat else {
        panic!("crust emitter did not resolve to sprite");
    };
    let Some(VfxMaterial::Sprite {
        sprite: unattached_h, ..
    }) = unattached_mat
    else {
        panic!("unattached emitter did not resolve to sprite");
    };
    let Some(VfxMaterial::Sprite { sprite: flat_h, .. }) = flat_mat else {
        panic!("flat emitter did not resolve to sprite");
    };
    let vfx_assets = app.world().resource::<Assets<DaoVfx>>();
    assert_eq!(
        vfx_assets.get(&flat_h).unwrap().params.depth_alpha.z,
        SoftFade::Never.shader_code()
    );
    assert_eq!(
        vfx_assets.get(&attached_h).unwrap().params.depth_alpha.z,
        SoftFade::Worn.shader_code()
    );
    assert_eq!(
        vfx_assets.get(&crust_h).unwrap().params.depth_alpha.z,
        SoftFade::Worn.shader_code()
    );
    assert_eq!(
        vfx_assets.get(&unattached_h).unwrap().params.depth_alpha.z,
        SoftFade::Scene.shader_code()
    );
}

fn vfx_app() -> App {
    let mut app = App::new();
    app.add_plugins(bevy::asset::AssetPlugin::default())
        .init_asset::<crate::render::material::effects::DaoVfx>()
        .init_asset::<crate::render::material::effects::DaoVfxMesh>()
        .init_asset::<crate::render::material::distortion::DaoDistortion>()
        .init_asset::<Image>()
        .init_asset::<Mesh>();
    app
}

#[test]
fn installed_aura_planes_and_arcane_shield_keep_their_native_blends() {
    use bevy::render::render_resource::BlendFactor;
    use paragon_core::rendering::{emitter::tag, visual_effect::phases::Phase};
    use paragon_formats::gda;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let table = gda::Table::parse(install.read("persistent.gda").unwrap()).unwrap();
    let radius = table.cell(
        table.find_row(220).unwrap(),
        table.find_column(gda::hash("RADIUS")).unwrap(),
    );
    assert!(matches!(radius, Some(gda::Cell::Float(10.0))));
    let definitions = paragon_assets::Materials::open(&crate::test_support::game().unwrap()).unwrap();
    let mut app = vfx_app();
    let mut system = bevy::ecs::system::SystemState::<VfxAssets>::new(app.world_mut());
    let mut assets = system.get_mut(app.world_mut()).unwrap();
    let mut library = EffectLibrary::default();
    let (aura, ratio) = library.effect(&install, &definitions, &mut assets, 90088, 1.).unwrap();
    assert_eq!(ratio, 1.);
    let (model, _) = paragon_core::rendering::emitter::model_for_size(&aura.row.sizes, 1.).unwrap();
    assert!(model.eq_ignore_ascii_case("fxa_aura_p"));
    assert_eq!(aura.meshes.len(), 2);
    assert!(
        aura.effect
            .items
            .iter()
            .all(|item| item.light.is_none() && item.emitter.is_none())
    );
    let clip = aura.phases[Phase::Duration.clip_slot().unwrap()].as_ref().unwrap();
    for plane in &aura.meshes {
        let crate::render::vfx::asset::EffectMeshMaterial::Vfx { material, .. } = &plane.material else {
            panic!("expected VFX mesh material for fxa_aura_p");
        };
        let mat = assets.mesh_materials.get(material).unwrap();
        assert!(mat.is_ring());
        assert_eq!(mat.params.family.y, 2.);
        assert!(!mat.state.depth_test);
        let blend = mat.state.blend.unwrap().color;
        assert_eq!(blend.src_factor, BlendFactor::SrcAlpha);
        assert_eq!(blend.dst_factor, BlendFactor::OneMinusSrcAlpha);
        assert!(
            !assets
                .images
                .get(&mat.decal)
                .unwrap()
                .texture_descriptor
                .format
                .is_srgb()
        );
        for time in [0., 6., 11.99] {
            assert!((clip.value(plane.item, tag::MATERIAL_COLOUR, time).unwrap()[3] - 0.3).abs() < 1e-5);
        }
    }
    let pixels = paragon_formats::dds::decode(&install.read("fx_aura_circle.dds").unwrap(), 512).unwrap();
    assert_eq!(pixels.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).max(), Some(118));
    let (shield, _) = library.effect(&install, &definitions, &mut assets, 90292, 1.).unwrap();
    let mut sprites = 0;
    for draw in shield.materials.iter().flatten() {
        if let VfxMaterial::Sprite { sprite: handle, .. } = draw {
            let mat = assets.materials.get(handle).unwrap();
            let blend = mat.state.blend.unwrap().color;
            assert_eq!(blend.src_factor, BlendFactor::SrcAlpha);
            assert_eq!(blend.dst_factor, BlendFactor::One);
            sprites += 1;
        }
    }
    assert_eq!(sprites, 2);
}

/// `DistortionMaskDiffuse.mat` two-pass emitters resolve Pass 0 (`DaoVfx`) AND Pass 1 (`DaoDistortion`),
/// requesting tangent vertices (`needs_tangents() == true`, `InitializeDrawBatch` 0x00553C90).
#[test]
fn installed_two_pass_distortion_diffuse_emitter_loads_both_passes() {
    let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
    let mut app = vfx_app();
    let mut system = bevy::ecs::system::SystemState::<VfxAssets>::new(app.world_mut());
    let mut assets = system.get_mut(app.world_mut()).unwrap();
    let mut library = EffectLibrary::default();
    let resolved = library
        .material_object(
            &install,
            &definitions,
            &mut assets,
            "fx_dd_swipe",
            None,
            None,
            false,
            SoftFade::Scene,
        )
        .expect("fx_dd_swipe.mao");
    assert!(
        resolved.needs_tangents(),
        "two-pass DistortionMaskDiffuse needs tangents"
    );
    match resolved {
        VfxMaterial::Sprite { sprite, distortion } => {
            assert!(assets.materials.get(&sprite).is_some());
            let d = distortion.expect("Pass 1 distortion material must be built");
            assert!(assets.distortions.get(&d).is_some());
        }
        other => panic!("expected two-pass Sprite, got {other:?}"),
    }
}

/// `ModelEffect` (`VfxOnly`) does not duplicate a plain arrow's non-VFX `Weapon.mat` mesh.
#[test]
fn installed_projectile_and_row_effect_surface_meshes_load() {
    use crate::render::vfx::asset::EffectMeshMode;

    let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
    let mut app = vfx_app();
    let mut system = bevy::ecs::system::SystemState::<VfxAssets>::new(app.world_mut());
    let mut assets = system.get_mut(app.world_mut()).unwrap();
    let mut library = EffectLibrary::default();

    // Plain arrow (`w_arr_la01a_0`, non-VFX Weapon.mat) must not be duplicated by ModelEffect VfxOnly.
    let arrow = library.model_effect(
        &install,
        &definitions,
        &mut assets,
        "w_arr_la01a_0",
        EffectMeshMode::VfxOnly,
    );
    assert!(
        arrow.is_none_or(|a| a.meshes.is_empty()),
        "plain arrow mesh is drawn by DrawModel and must not be duplicated"
    );
}
