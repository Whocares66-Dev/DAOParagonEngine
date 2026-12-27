use super::fitting::{
    MAX_UP_SUN_PULLBACK, MIN_SUN_ELEVATION_RAD, MIN_UP_SUN_PULLBACK, frustum_bounding_sphere, light_frame,
    stable_cascade, up_sun_pullback,
};
use super::*;
use crate::render::material::static_mesh::DaoStaticParams;
use crate::render::state::Draw;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::light::Cascades;
use bevy::render::render_resource::BlendState;
use paragon_core::rendering::shadow_partition::{ViewCamera, build_frustum};

fn static_material(variant: f32, opacity: f32, state: Draw) -> DaoStatic {
    DaoStatic {
        origin: None,
        params: DaoStaticParams {
            variant: Vec4::new(variant, 0.0, 0.0, 0.0),
            misc: Vec4::new(opacity, 1.0, 0.0, 0.0),
            ..default()
        },
        instances: Handle::default(),
        decal: Handle::default(),
        lightmap: Handle::default(),
        normal_map: Handle::default(),
        specular_mask: Handle::default(),
        emissive_mask: Handle::default(),
        reflection: Handle::default(),
        relief_map: Handle::default(),
        pbr_mask: Handle::default(),
        state,
        order: 0.0,
        orders: default(),
    }
}

fn outdoor_app() -> App {
    let mut app = App::new();
    app.insert_resource(AreaLook {
        sky: Some(default()),
        sun: Some((Vec3::NEG_Z, Vec3::ONE)),
        ..default()
    });
    app
}

#[test]
fn unified_shadow_maps_use_three_2048_cascades_and_respect_detail_zero() {
    let mut app = App::new();
    app.insert_resource(Quality(ShadowMaps::default()))
        .insert_resource(DirectionalLightShadowMap { size: SIDE })
        .init_resource::<Reach>()
        .init_resource::<crate::camera::projection::SceneClip>()
        .init_resource::<SplitBlend>()
        .add_systems(Update, (apply, far_reach).chain());

    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();

    app.update();
    assert_eq!(
        app.world().resource::<DirectionalLightShadowMap>().size,
        SHADOW_MAP_SIZE
    );
    let config = app.world().get::<CascadeShadowConfig>(sun).unwrap();
    assert_eq!(config.bounds, CASCADE_BOUNDS);
    assert_eq!(config.overlap_proportion, CASCADE_OVERLAP);
    assert!(app.world().get::<DirectionalLight>(sun).unwrap().shadow_maps_enabled);

    // Graphics detail 0 disables shadows cleanly.
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(0);
    app.update();
    assert!(!app.world().get::<DirectionalLight>(sun).unwrap().shadow_maps_enabled);
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, SIDE);

    // Re-enabling at any non-zero detail restores the full 3-cascade 2048 configuration.
    for detail in [1, 2, 3] {
        app.world_mut()
            .resource_mut::<Quality>()
            .0
            .set_graphics_detail_level(detail);
        app.update();
        assert!(app.world().get::<DirectionalLight>(sun).unwrap().shadow_maps_enabled);
        assert_eq!(
            app.world().resource::<DirectionalLightShadowMap>().size,
            SHADOW_MAP_SIZE
        );
        let config = app.world().get::<CascadeShadowConfig>(sun).unwrap();
        assert_eq!(config.bounds, CASCADE_BOUNDS, "detail {detail}");
        assert_eq!(config.overlap_proportion, CASCADE_OVERLAP, "detail {detail}");
    }
}

/// ShadowMaps::Update (0x00453900) computes both slices (0x00453740) before taking a cut's new radius.
#[test]
fn vanilla_tactical_shadow_reach() {
    let mut app = App::new();
    app.insert_resource(Quality(ShadowMaps::default()))
        .insert_resource(crate::render::enhancements::GraphicsEnhancements {
            realtime_shadows: false,
            ..default()
        })
        .insert_resource(DirectionalLightShadowMap { size: SIDE })
        .init_resource::<Reach>()
        .init_resource::<crate::camera::projection::SceneClip>()
        .init_resource::<SplitBlend>()
        .add_systems(Update, (apply, far_reach).chain());
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();
    let bounds = |app: &mut App, blend| {
        app.world_mut().resource_mut::<SplitBlend>().0 = blend;
        app.update();
        app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.clone()
    };
    assert_eq!(bounds(&mut app, 0.0), [10., 30.]);
    assert_eq!(bounds(&mut app, 0.5), [15., 35.]);
    app.world_mut().resource_mut::<Reach>().0.begin_cut(16.);
    assert_eq!(bounds(&mut app, 1.), [20., 40.]);
    assert_eq!(bounds(&mut app, 1.), [20., 26.]);
    assert_eq!(bounds(&mut app, 0.), [10., 16.]);
}

#[test]
fn tactical_zoom_expands_all_three_cascades_and_returns_on_close_view() {
    let mut app = App::new();
    app.insert_resource(Quality(ShadowMaps::default()))
        .init_resource::<Reach>()
        .init_resource::<crate::camera::projection::SceneClip>()
        .init_resource::<SplitBlend>()
        .add_systems(Update, far_reach);
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();

    let bounds = |app: &mut App, blend: f32| {
        app.world_mut().resource_mut::<SplitBlend>().0 = blend;
        app.update();
        app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.clone()
    };

    assert_eq!(bounds(&mut app, 0.0), CASCADE_BOUNDS);
    assert_eq!(bounds(&mut app, 0.4), CASCADE_BOUNDS);
    assert_eq!(bounds(&mut app, 1.0), CASCADE_BOUNDS.map(|b| b + TACTICAL_SHIFT_MAX));
    assert_eq!(bounds(&mut app, 0.0), CASCADE_BOUNDS);
}

#[test]
fn light_frame_lifts_vanilla_clamp_and_clamps_gently_near_horizon() {
    // Low 25-degree outdoor sun: vanilla clamped to ~55.6 degrees (-cos 0.6 = -0.825);
    // the unified path preserves the exact true 25-degree sun direction.
    let elev_25 = 25.0_f32.to_radians();
    let going_25 = Vec3::new(elev_25.cos(), 0.0, -elev_25.sin()).normalize();
    let axes_25 = light_frame(going_25);
    assert!(
        (axes_25[2] - (-going_25)).length() < 1e-5,
        "25-degree sun must stay unclamped, got toward_sun={:?}",
        axes_25[2]
    );
    assert!((axes_25[0].cross(axes_25[1]) - axes_25[2]).length() < 1e-5);

    // Near-horizon 3-degree sun clamps gently to 12 degrees while preserving azimuth.
    let elev_3 = 3.0_f32.to_radians();
    let azimuth = 0.7_f32;
    let going_3 = Vec3::new(
        elev_3.cos() * azimuth.cos(),
        elev_3.cos() * azimuth.sin(),
        -elev_3.sin(),
    );
    let axes_3 = light_frame(going_3);
    let expected_z = MIN_SUN_ELEVATION_RAD.sin();
    assert!(
        (axes_3[2].z - expected_z).abs() < 1e-5,
        "3-degree sun should clamp to 12 degrees (sin={expected_z}), got {:?}",
        axes_3[2]
    );
    let actual_azimuth = (-axes_3[2].y).atan2(-axes_3[2].x);
    assert!((actual_azimuth - azimuth).abs() < 1e-5);
    assert!((axes_3[0].cross(axes_3[1]) - axes_3[2]).length() < 1e-5);

    // Straight-down and degenerate directions produce clean right-handed orthonormal frames.
    for going in [Vec3::NEG_Z, Vec3::Z, Vec3::ZERO] {
        let [r, u, t] = light_frame(going);
        assert!((r.length() - 1.0).abs() < 1e-5);
        assert!((u.length() - 1.0).abs() < 1e-5);
        assert!((t.length() - 1.0).abs() < 1e-5);
        assert!(r.dot(u).abs() < 1e-5);
        assert!((r.cross(u) - t).length() < 1e-5);
    }
}

#[test]
fn stable_cascade_encloses_frustum_and_snaps_texels_invariantly() {
    let axes = light_frame(Vec3::new(0.6, -0.4, -0.5).normalize());
    let texels = SHADOW_MAP_SIZE as f32;
    let base_camera = ViewCamera {
        position: Vec3::new(12.3, -7.8, 3.2).core(),
        forward: Vec3::new(0.8, 0.6, -0.1).normalize().core(),
        right: Vec3::new(0.6, -0.8, 0.0).normalize().core(),
        fov: 60.0_f32.to_radians(),
        aspect: 16.0 / 9.0,
    };

    // Every corner of every frustum slice projects cleanly inside clip space [-1, 1] x [-1, 1] x [0, 1].
    let (near, far) = (0.1, CASCADE_BOUNDS[0]);
    let cascade = stable_cascade(&axes, Mat4::IDENTITY, &base_camera, near, far, texels);
    let slice = build_frustum(&base_camera, near, far);
    for corner in slice.corners {
        let clip = cascade.clip_from_world.project_point3(corner.glam());
        assert!(
            clip.x.abs() <= 1.0 + 1e-4 && clip.y.abs() <= 1.0 + 1e-4 && (-1e-4..=1.0 + 1e-4).contains(&clip.z),
            "frustum corner {corner:?} fell outside cascade clip volume: {clip:?}"
        );
    }
    let (_, radius) = frustum_bounding_sphere(near, far, base_camera.fov, base_camera.aspect);
    assert!(radius > 0.0 && cascade.texel_size > 0.0);

    // Rotating the camera keeps texel_size identical (zero rotation-induced shimmer).
    let rotated_camera = ViewCamera {
        forward: Vec3::new(-0.3, 0.9, -0.25).normalize().core(),
        right: Vec3::new(0.95, 0.31, 0.0).normalize().core(),
        ..base_camera
    };
    let rotated = stable_cascade(&axes, Mat4::IDENTITY, &rotated_camera, near, far, texels);
    assert_eq!(cascade.texel_size, rotated.texel_size);

    // Translating the camera by arbitrary fractional offsets keeps the sub-texel phase of a static
    // world point mathematically invariant (zero shadow swimming).
    let world_point = Vec3::new(15.25, -4.1, 1.75);
    let uv_texel = |c: &bevy::light::cascade::Cascade| {
        let clip = c.clip_from_world.project_point3(world_point);
        let uv = Vec2::new(clip.x * 0.5 + 0.5, clip.y * -0.5 + 0.5);
        uv * texels
    };
    let base_texel = uv_texel(&cascade);
    for delta in [
        Vec3::new(0.037, -0.019, 0.011),
        Vec3::new(0.413, 0.871, -0.223),
        Vec3::new(-2.17, 1.39, 0.64),
    ] {
        let moved_camera = ViewCamera {
            position: (Vec3::new(12.3, -7.8, 3.2) + delta).core(),
            ..base_camera
        };
        let moved = stable_cascade(&axes, Mat4::IDENTITY, &moved_camera, near, far, texels);
        let moved_texel = uv_texel(&moved);
        let diff = moved_texel - base_texel;
        assert!(
            (diff.x - diff.x.round()).abs() < 1e-3 && (diff.y - diff.y.round()).abs() < 1e-3,
            "sub-texel phase shifted by {diff:?} for camera delta {delta:?}"
        );
    }
}

#[test]
fn fit_builds_three_cascades_and_skips_when_shadows_disabled() {
    let mut app = App::new();
    app.add_systems(Update, fit);
    app.insert_resource(DirectionalLightShadowMap { size: SHADOW_MAP_SIZE });
    app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
    let view = app
        .world_mut()
        .spawn((
            GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::X, Vec3::Z)),
            Projection::Perspective(PerspectiveProjection {
                aspect_ratio: 16.0 / 9.0,
                ..default()
            }),
        ))
        .id();
    let mut cascades = Cascades::default();
    cascades.cascades.insert(view, Vec::new());
    let sun = app
        .world_mut()
        .spawn((
            VanillaSun {
                going: Vec3::new(0.5, -0.3, -0.4).normalize(),
            },
            DirectionalLight {
                shadow_maps_enabled: false,
                ..default()
            },
            CascadeShadowConfig {
                bounds: CASCADE_BOUNDS.to_vec(),
                overlap_proportion: CASCADE_OVERLAP,
                minimum_distance: 0.1,
            },
            cascades,
        ))
        .id();

    app.update();
    assert!(app.world().get::<Cascades>(sun).unwrap().cascades[&view].is_empty());

    app.world_mut()
        .get_mut::<DirectionalLight>(sun)
        .unwrap()
        .shadow_maps_enabled = true;
    app.update();

    let fitted = &app.world().get::<Cascades>(sun).unwrap().cascades[&view];
    assert_eq!(fitted.len(), CASCADE_BOUNDS.len());
    for pair in fitted.windows(2) {
        assert!(pair[0].texel_size < pair[1].texel_size);
    }
    // Near cascade texel size is crisp (~1.6 cm/texel at 2048x2048).
    assert!(fitted[0].texel_size < 0.025, "near texel_size={}", fitted[0].texel_size);
}

#[test]
fn mesh_classification_uses_the_completed_hierarchy_once() {
    let mut app = App::new();
    app.add_systems(PostUpdate, classify);
    app.world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)));
    let dome = app.world_mut().spawn(crate::render::sky::SkyDome).id();
    let parent = app.world_mut().spawn(ChildOf(dome)).id();
    let sky = app.world_mut().spawn((Mesh3d::default(), CastsShadow)).id();
    app.world_mut().entity_mut(sky).insert(ChildOf(parent));
    let caster = app
        .world_mut()
        .spawn((Mesh3d::default(), CastsShadow, NotShadowCaster))
        .id();
    let receiver = app.world_mut().spawn(Mesh3d::default()).id();
    app.update();
    assert!(app.world().get::<NotShadowCaster>(sky).is_some());
    assert!(app.world().get::<NotShadowCaster>(caster).is_none());
    assert!(app.world().get::<NotShadowCaster>(receiver).is_some());
    app.world_mut().entity_mut(sky).remove::<ChildOf>();
    app.world_mut().entity_mut(receiver).insert(CastsShadow);
    app.update();
    assert!(app.world().get::<NotShadowCaster>(sky).is_some());
    assert!(app.world().get::<NotShadowCaster>(receiver).is_some());
    let later = app.world_mut().spawn((Mesh3d::default(), CastsShadow)).id();
    app.update();
    assert!(app.world().get::<Sorted>(later).is_some());
    assert!(app.world().get::<NotShadowCaster>(later).is_none());
}

#[test]
fn enhanced_architecture_terrain_and_foliage_casters_toggle_cleanly() {
    let mut app = outdoor_app();
    let mut statics = Assets::<DaoStatic>::default();
    let mut terrains = Assets::<DaoTerrain>::default();
    let opaque_wall = statics.add(static_material(0.0, 1.0, Draw::opaque()));
    let punch_fence = statics.add(static_material(2.0, 1.0, Draw::opaque()));
    let black_void = statics.add(static_material(3.0, 1.0, Draw::opaque()));
    let mut blended_state = Draw::opaque();
    blended_state.blend = Some(BlendState::ALPHA_BLENDING);
    let alpha_glass = statics.add(static_material(1.0, 1.0, blended_state));
    let fading_roof = statics.add(static_material(0.0, 0.5, Draw::opaque()));
    let terrain_chunk = terrains.add(DaoTerrain {
        params: Default::default(),
        palette: Handle::default(),
        lightmap: Handle::default(),
        mask_v: Handle::default(),
        mask_a: Handle::default(),
        mask_a2: Handle::default(),
        normal_palette: Handle::default(),
        orm: Handle::default(),
        height: Handle::default(),
        reflection: Handle::default(),
        state: Draw::opaque(),
    });

    app.insert_resource(statics)
        .insert_resource(terrains)
        .insert_resource(Quality(ShadowMaps::default()))
        .add_systems(
            Update,
            (classify, classify_enhanced_world, sync_enhanced_casters).chain(),
        );

    app.world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)));
    let dome = app.world_mut().spawn(crate::render::sky::SkyDome).id();
    let wall = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(opaque_wall.clone())))
        .id();
    let fence = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(punch_fence)))
        .id();
    let hill = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(terrain_chunk.clone())))
        .id();
    let void = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(black_void)))
        .id();
    let glass = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(alpha_glass)))
        .id();
    let roof = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(fading_roof)))
        .id();
    let sky_wall = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(opaque_wall), ChildOf(dome)))
        .id();
    let sky_hill = app
        .world_mut()
        .spawn((Mesh3d::default(), MeshMaterial3d(terrain_chunk), ChildOf(dome)))
        .id();
    let tree = app
        .world_mut()
        .spawn((Mesh3d::default(), Sorted, NotShadowCaster, EnhancedShadowCaster))
        .id();

    app.update();
    assert!(app.world().get::<EnhancedShadowCaster>(wall).is_some());
    assert!(app.world().get::<NotShadowCaster>(wall).is_none());
    assert!(app.world().get::<EnhancedShadowCaster>(fence).is_some());
    assert!(app.world().get::<NotShadowCaster>(fence).is_none());
    assert!(app.world().get::<EnhancedShadowCaster>(hill).is_some());
    assert!(app.world().get::<NotShadowCaster>(hill).is_none());
    assert!(app.world().get::<NotShadowCaster>(tree).is_none());

    // Excluded meshes keep NotShadowCaster and never receive EnhancedShadowCaster.
    for excluded in [void, glass, roof, sky_wall, sky_hill] {
        assert!(app.world().get::<EnhancedShadowCaster>(excluded).is_none());
        assert!(app.world().get::<NotShadowCaster>(excluded).is_some());
    }

    // Disabling shadows via graphics detail 0 re-inserts NotShadowCaster on enhanced casters.
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(0);
    app.update();
    assert!(app.world().get::<NotShadowCaster>(wall).is_some());
    assert!(app.world().get::<NotShadowCaster>(hill).is_some());
    assert!(app.world().get::<NotShadowCaster>(tree).is_some());

    // Re-enabling shadows restores casting immediately.
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(3);
    app.update();
    assert!(app.world().get::<NotShadowCaster>(wall).is_none());
    assert!(app.world().get::<NotShadowCaster>(hill).is_none());
    assert!(app.world().get::<NotShadowCaster>(tree).is_none());
}

#[test]
fn near_grass_casters_toggle_by_camera_distance_with_hysteresis() {
    let mut app = outdoor_app();
    app.insert_resource(Quality(ShadowMaps::default()))
        .add_systems(Update, sync_near_grass_casters);

    let cam = app
        .world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)))
        .id();
    let near_tuft = app
        .world_mut()
        .spawn((
            NearGrassShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(30.0, 0.0, 0.0)),
        ))
        .id();
    let far_tuft = app
        .world_mut()
        .spawn((
            NearGrassShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(75.0, 0.0, 0.0)),
        ))
        .id();

    app.update();
    assert!(app.world().get::<NotShadowCaster>(near_tuft).is_none());
    assert!(app.world().get::<NotShadowCaster>(far_tuft).is_some());

    // Move camera so near_tuft is at 62 m (inside 58..70 m hysteresis band): stays enabled.
    *app.world_mut().get_mut::<GlobalTransform>(cam).unwrap() =
        GlobalTransform::from_translation(Vec3::new(-32.0, 0.0, 0.0));
    app.update();
    assert!(app.world().get::<NotShadowCaster>(near_tuft).is_none());

    // Move camera so near_tuft is at 74 m (> 70 m disable threshold): disabled.
    *app.world_mut().get_mut::<GlobalTransform>(cam).unwrap() =
        GlobalTransform::from_translation(Vec3::new(-44.0, 0.0, 0.0));
    app.update();
    assert!(app.world().get::<NotShadowCaster>(near_tuft).is_some());
}

#[test]
fn near_grass_casters_expand_when_tactical_camera_shifts_cascades() {
    let mut app = outdoor_app();
    app.insert_resource(Quality(ShadowMaps::default()))
        .add_systems(Update, sync_near_grass_casters);

    // Tactical camera elevated 24 m above a wheat tuft 58 m downrange (62.8 m 3D distance).
    app.world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::new(0.0, 24.0, 0.0))));
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();
    let tuft = app
        .world_mut()
        .spawn((
            NearGrassShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(58.0, 0.0, 0.0)),
        ))
        .id();

    // Default over-the-shoulder mid-cascade (42 m -> enable 58 m): 62.8 m tuft is outside.
    app.update();
    assert!(app.world().get::<NotShadowCaster>(tuft).is_some());

    // Tactical cascade shift (+10 m -> mid-cascade 52 m -> enable 68 m): 62.8 m tuft enables immediately.
    app.world_mut().get_mut::<CascadeShadowConfig>(sun).unwrap().bounds =
        cascade_bounds_for(CASCADE_BOUNDS, 1.0, 0.0).to_vec();
    app.update();
    assert!(app.world().get::<NotShadowCaster>(tuft).is_none());
}

#[test]
fn fadeout_object_excludes_all_caster_kinds_and_restores_on_end() {
    let mut app = outdoor_app();
    app.insert_resource(Quality(ShadowMaps::default())).add_systems(
        Update,
        (
            classify,
            sync_enhanced_casters,
            sync_near_grass_casters,
            sync_fadeout_casters,
        )
            .chain(),
    );

    app.world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)));
    let figure = app
        .world_mut()
        .spawn((Mesh3d::default(), CastsShadow, FadeoutObject))
        .id();
    let tree = app
        .world_mut()
        .spawn((
            Mesh3d::default(),
            Sorted,
            NotShadowCaster,
            EnhancedShadowCaster,
            FadeoutObject,
        ))
        .id();
    let grass = app
        .world_mut()
        .spawn((
            Mesh3d::default(),
            Sorted,
            NotShadowCaster,
            NearGrassShadowCaster,
            FadeoutObject,
            GlobalTransform::from_translation(Vec3::new(5.0, 0.0, 0.0)),
        ))
        .id();

    app.update();
    assert!(app.world().get::<NotShadowCaster>(figure).is_some());
    assert!(app.world().get::<NotShadowCaster>(tree).is_some());
    assert!(app.world().get::<NotShadowCaster>(grass).is_some());

    for entity in [figure, tree, grass] {
        app.world_mut().entity_mut(entity).remove::<FadeoutObject>();
    }
    app.update();
    assert!(app.world().get::<NotShadowCaster>(figure).is_none());
    assert!(app.world().get::<NotShadowCaster>(tree).is_none());
    assert!(app.world().get::<NotShadowCaster>(grass).is_none());

    for entity in [figure, tree, grass] {
        app.world_mut().entity_mut(entity).insert(FadeoutObject);
    }
    app.update();
    assert!(app.world().get::<NotShadowCaster>(figure).is_some());
    assert!(app.world().get::<NotShadowCaster>(tree).is_some());
    assert!(app.world().get::<NotShadowCaster>(grass).is_some());

    app.insert_resource(AreaLook {
        sun_char: Some((Vec3::NEG_Z, Vec3::ONE)),
        ..default()
    });
    for entity in [figure, tree, grass] {
        app.world_mut().entity_mut(entity).remove::<FadeoutObject>();
    }
    app.update();
    assert!(app.world().get::<NotShadowCaster>(figure).is_none());
    for entity in [tree, grass] {
        assert!(app.world().get::<NotShadowCaster>(entity).is_some());
    }
    assert!(!outdoor_shadows(None, None, None));
}

#[test]
fn room_shadow_sun_points_upward_under_level_root() {
    let root = GlobalTransform::from(Transform::from_rotation(Quat::from_rotation_x(
        -std::f32::consts::FRAC_PI_2,
    )));
    let mut app = App::new();
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();
    let local = *app.world().get::<Transform>(sun).unwrap();
    let global = root.mul_transform(local);
    let to_light = global.back().as_vec3();
    assert!(
        to_light.distance(Vec3::Y) < 1e-5,
        "straight-down room shadow (0, 0, -1) in game space should point straight up (+Y) in Bevy world space, got {to_light:?}"
    );
}

#[test]
fn steer_sun_updates_global_transform_same_frame() {
    let root = GlobalTransform::from(Transform::from_rotation(Quat::from_rotation_x(
        -std::f32::consts::FRAC_PI_2,
    )));
    let mut sun = VanillaSun { going: Vec3::NEG_Z };
    let mut transform = Transform::default().looking_to(Vec3::NEG_Z, Vec3::Z);
    let mut global = root.mul_transform(transform);

    let angled = Vec3::new(0.3, 0.4, -0.866).normalize();
    apply_sun_direction(&mut sun, &mut transform, &mut global, Some(&root), angled);

    assert_eq!(sun.going, angled);
    let expected_to_light = -Vec3::new(angled.x, angled.z, -angled.y).normalize();
    let actual_to_light = global.back().as_vec3();
    assert!(
        actual_to_light.distance(expected_to_light) < 1e-5,
        "expected GlobalTransform::back() = {expected_to_light:?}, got {actual_to_light:?}"
    );
    assert_eq!(global, root.mul_transform(transform));
}

#[test]
fn receivers_use_unified_shadow_path_without_double_darkening() {
    use crate::render::shader_validation::{LinkedModule, LinkedShaderCache};
    use bevy::shader::ShaderDefVal;
    use naga::valid::Capabilities;

    let mut harness = LinkedShaderCache::new();
    let mat_group = ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3);
    let point_defs = [
        mat_group.clone(),
        ShaderDefVal::Bool("AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3".into(), true),
    ];

    // Core `dao_shadow.wesl` call graph & hardware 2x2 PCF comparison sampling.
    let caller_id = harness.register(
        r#"import paragon_engine::render::shaders::dao_shadow::{sun_shadow, sun_shadow_biased, sun_shadow_biased_fallback, sun_shadow_foliage, sun_shadow_replaces_baked, sun_shadow_taps, sun_shadow_to_light, point_light_shadow};
@fragment fn fragment(@location(0) p: vec3<f32>) -> @location(0) vec4<f32> {
    let l = sun_shadow_to_light();
    let b = sun_shadow_biased(p, vec3<f32>(0.0, 1.0, 0.0), l) * sun_shadow_biased_fallback(p, vec3<f32>(0.0, 1.0, 0.0), l, 0.5);
    return vec4<f32>(sun_shadow(p) * b, sun_shadow_taps(p, true) * sun_shadow_foliage(p), select(0.0, 1.0, sun_shadow_replaces_baked()), point_light_shadow(p, vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0)));
}"#,
        "shaders/shadow_callgraph_caller.wesl",
    );
    let sh = LinkedModule::from_wgsl(
        "dao_shadow_callgraph",
        &harness.link(caller_id, &point_defs, "dao_shadow_callgraph"),
        Capabilities::CUBE_ARRAY_TEXTURES,
    );
    for f in [
        "sun_shadow_to_light",
        "sun_shadow_replaces_baked",
        "sun_shadow_csm_visibility_at",
    ] {
        assert!(sh.uses_global(f, "lights"), "dao_shadow::{f}");
    }
    for (caller, callee) in [
        ("sun_shadow_csm_visibility_at", "interleaved_gradient_noise"),
        ("sun_shadow_csm_visibility_at", "cascade_taps"),
        ("sun_shadow_csm_visibility_at", "pcf_vogel"),
        ("sun_shadow_csm_visibility", "sun_shadow_csm_visibility_at"),
        ("sun_shadow_csm_visibility", "screen_pixel_of"),
        ("sun_shadow", "sun_shadow_csm_taps_fallback"),
        ("sun_shadow_taps", "sun_shadow_csm_taps_fallback"),
        ("sun_shadow_foliage", "sun_shadow_csm_taps_fallback"),
        ("sun_shadow_csm_taps_fallback", "sun_shadow_csm_visibility"),
        ("sun_shadow_biased", "sun_shadow_biased_fallback"),
        ("sun_shadow_biased_fallback", "sun_shadow_biased_visibility"),
        ("sun_shadow_biased_visibility", "sun_shadow_biased_visibility_at"),
        ("sun_shadow_biased_visibility_at", "sun_shadow_csm_visibility_at"),
        ("point_light_shadow", "point_light_shadow_at"),
    ] {
        assert!(sh.calls(caller, callee), "dao_shadow::{caller} -> {callee}");
    }
    assert!(
        sh.sample_count("pcf_vogel", Some("directional_shadow_textures"), |l, cmp| cmp
            && matches!(l, naga::SampleLevel::Zero))
            >= 1
    );
    assert!(
        sh.sample_count("point_light_shadow_at", Some("point_shadow_textures"), |l, cmp| cmp
            && matches!(l, naga::SampleLevel::Zero))
            >= 1
    );

    let st = harness.link_module(
        "dao_static.wesl",
        include_str!("../shaders/dao_static.wesl"),
        &point_defs,
    );
    for (c, t) in [
        ("fragment", "sun_shadow_to_light"),
        ("fragment", "static_sun_shadow"),
        ("fragment", "accumulate_static_light"),
        ("accumulate_static_light", "point_light_shadow_at"),
        ("static_sun_shadow", "sun_shadow_biased_fallback_at"),
    ] {
        assert!(st.calls(c, t), "dao_static::{c} -> {t}");
    }

    let tr = harness.link_module(
        "dao_terrain.wesl",
        include_str!("../shaders/dao_terrain.wesl"),
        &point_defs,
    );
    assert!(tr.calls("vertex", "terrain_lamp") && !tr.calls("terrain_lamp", "point_light_shadow_at"));
    for (c, t) in [
        ("fragment", "sun_shadow_to_light"),
        ("fragment", "sun_shadow_biased_visibility_at"),
        ("fragment", "point_light_shadow_at"),
        ("terrain3", "terrain_sun_shadow"),
        ("terrain3", "point_light_shadow_at"),
        ("terrain_sun_shadow", "sun_shadow_biased_fallback_at"),
    ] {
        assert!(tr.calls(c, t), "dao_terrain::{c} -> {t}");
    }

    let ch = harness.link_module(
        "dao_character.wesl",
        include_str!("../shaders/dao_character.wesl"),
        &point_defs,
    );
    assert!(ch.calls("character_sun_shadow", "sun_shadow_replaces_baked"));
    assert!(ch.calls_conditionally("character_sun_shadow", "sun_shadow_biased"));
    for f in ["face_lit", "hair", "eye", "hair2", "fragment"] {
        assert!(
            ch.calls(f, "character_sun_shadow") && ch.calls(f, "point_light_shadow_at"),
            "dao_character::{f}"
        );
    }

    let tree_src = include_str!("../shaders/dao_tree.wesl");
    let tp = harness.link_module(
        "dao_tree.wesl",
        tree_src,
        &[mat_group, ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true)],
    );
    assert!(
        tp.calls("vertex", "tree_world_pos_at")
            && tp.calls("tree_world_pos_at", "wind_move_at")
            && tp.calls("fragment", "tree_prepass_discard")
            && tp.calls("tree_prepass_discard", "alpha_passes")
    );
    let tm = harness.link_module("dao_tree.wesl", tree_src, &point_defs);
    assert!(
        tm.calls("vertex", "tree_world_pos_at")
            && tm.calls("tree_world_pos_at", "wind_move_at")
            && tm.calls("fragment", "sun_shadow_biased_at")
            && tm.calls("fragment", "sun_shadow_foliage_at")
            && tm.calls("fragment", "point_light_shadow_at")
    );
}

/// Under an outdoor sun Paragon's real-time maps hold the world (terrain, architecture, the trees and grass
/// themselves), and every tree part reads them: they dim the part's sun alone, never under the listings' own shade
/// floor, and the listings' shadow-map term (down to a quarter of all the light, made for a figure's shadow) takes
/// none of them. With the game's own maps, and in a room, the listings' parts read the maps into that term as before.
#[test]
fn real_time_sun_maps_dim_a_trees_sun_to_the_listings_shade_floor_and_no_further() {
    use crate::render::shader_validation::{check_constants, link_material_shader};

    let tree_src = include_str!("../shaders/dao_tree.wesl");
    let foliage_floor = tree_src
        .lines()
        .find(|l| l.starts_with("const FOLIAGE_SHADE_FLOOR:"))
        .unwrap();
    let branch_floor = tree_src
        .lines()
        .find(|l| l.starts_with("const BRANCH_SHADE_FLOOR:"))
        .unwrap();
    check_constants(&format!(
        "{foliage_floor} {branch_floor} const_assert FOLIAGE_SHADE_FLOOR == 0.4 && BRANCH_SHADE_FLOOR == 0.45;"
    ));

    let shade = crate::render::shader_fn_body(tree_src, "sun_shade")
        .split_once('{')
        .unwrap()
        .1
        .replace("return ", "let result = ");
    for floor in [0.4_f32, 0.45] {
        for baked in [0.0_f32, 0.2, 0.5, 0.8, 1.0] {
            for maps in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
                let baked_light = 1.0 - (1.0 - floor) * (1.0 - baked);
                let expected = 1.0 - (1.0 - floor) * (1.0 - maps.min(baked));
                check_constants(&format!(
                    "const shade_floor = {floor:?}f; const maps = {maps:?}f; const baked = {baked:?}f;
                     {shade}
                     const_assert abs(result * {baked_light:?} - {expected:?}) < 1e-6 && result <= 1.000001;"
                ));
            }
        }
    }

    let tm = link_material_shader("dao_tree.wesl", tree_src);
    assert!(tm.uses_global("sun_shadow_replaces_baked", "lights"));
    assert!(tm.calls("fragment", "sun_shadow_replaces_baked"));
    assert_eq!(tm.call_count("fragment", "sun_shade"), 2);
    assert!(tm.calls("fragment", "branch_kept") && tm.calls("fragment", "foliage_kept"));
}

/// What a SpeedTree part keeps of its light, by the listings (spt_branch.psh c16, c20 to c22; spt_fronds.psh c14, c15,
/// c18; spt_leafcards.psh c7, c8): `w` is g_vColorMultiplier.w, `sh` what the shadow maps cast.
#[test]
fn a_tree_keeps_the_light_the_listings_leave_it() {
    let src = include_str!("../shaders/dao_tree.wesl");
    let body = |name| crate::render::shader_fn_body(src, name).split_once('{').unwrap().1;
    let darkening = body("darkening").replace("return ", "let dark = ");
    let foliage = body("foliage_kept")
        .replace("darkening(height, sh, w)", "dark")
        .replace("return ", "let result = ");
    let branch = body("branch_kept")
        .replace(
            "let d = darkening(height, sh, w);",
            &format!("{darkening} let d = dark;"),
        )
        .replace("return ", "let result = ");
    for (height, sh, w, expected) in [
        (0.0, 1.0, 1.0, 1.0),
        (1.5, 1.0, 1.0, 1.0),
        (6.0, 1.0, 1.0, 1.0),
        (30.0, 1.0, 1.0, 1.0),
        (0.0, 1.0, 0.0, 0.4),
        (6.0, 1.0, 0.0, 0.9),
        (0.0, 0.0, 1.0, 0.25),
        (12.0, 0.0, 1.0, 0.5),
        (0.0, 0.0, 0.0, 0.25),
    ] {
        crate::render::shader_validation::check_constants(&format!(
            "const height = {height:?}f; const sh = {sh:?}f; const w = {w:?}f;
             {darkening} {foliage}
             const_assert abs(result - {expected:?}) < 1e-6;"
        ));
    }
    let check_branch = |height: f32, n: f32, shadow: f32, w: f32, expected: f32| {
        crate::render::shader_validation::check_constants(&format!(
            "const height = {height:?}f; const n_dot_l = {n:?}f; const shadow = {shadow:?}f; const w = {w:?}f;
             {branch}
             const_assert abs(result - {expected:?}) < 1e-6;"
        ));
    };
    check_branch(0.5, 0.7, 1.0, 1.0, 0.45);
    check_branch(4.0, 0.7, 1.0, 1.0, 1.0);
    for n in [-1.0, 0.0, 1.0] {
        check_branch(0.5, n, 1.0, 0.0, 0.4);
        check_branch(6.0, n, 1.0, 0.0, 0.9);
        check_branch(10.0, n, 1.0, 0.0, 1.0);
    }
    check_branch(0.5, 1.0, 0.0, 1.0, 0.25);
    check_branch(0.5, 0.0, 0.0, 1.0, 0.25);
    check_branch(2.5, 0.0, 0.0, 0.0, 0.25);
    for shadow in [0.0, 1.0] {
        check_branch(4.0, -1.0, shadow, 1.0, 1.0);
    }
}

#[test]
fn practical_shadow_selection_respects_limit_separation_and_hysteresis() {
    use crate::render::practical_lights::PracticalLight;

    let focus = Vec3::ZERO;
    let a = PracticalLight {
        position: Vec3::new(2.0, 1.5, 0.0),
        reach: 10.0,
        color: Vec3::new(1.2, 0.7, 0.3),
    };
    // Paired flame in the same brazier (0.4 m away) must not consume the second slot.
    let a_twin = PracticalLight {
        position: Vec3::new(2.4, 1.5, 0.0),
        reach: 10.0,
        color: Vec3::new(1.1, 0.65, 0.25),
    };
    let b = PracticalLight {
        position: Vec3::new(-4.0, 1.5, 0.0),
        reach: 10.0,
        color: Vec3::new(1.0, 0.6, 0.2),
    };
    let c = PracticalLight {
        position: Vec3::new(0.0, 1.5, 6.0),
        reach: 10.0,
        color: Vec3::new(0.9, 0.5, 0.2),
    };
    let d = PracticalLight {
        position: Vec3::new(0.0, 1.5, -7.0),
        reach: 10.0,
        color: Vec3::new(0.85, 0.45, 0.2),
    };
    let e = PracticalLight {
        position: Vec3::new(8.0, 1.5, 0.0),
        reach: 10.0,
        color: Vec3::new(0.8, 0.4, 0.18),
    };

    let chosen = super::select_practical_shadow_lights(&[a, a_twin, b, c, d, e], focus, &[]);
    assert_eq!(chosen.len(), 4);
    assert_eq!(chosen[0].position, a.position);
    assert_eq!(chosen[1].position, b.position);
    assert_eq!(chosen[2].position, c.position);
    assert_eq!(chosen[3].position, d.position);

    // Hysteresis keeps `e` over slightly stronger `d` when `e` already holds a slot.
    let d_close = PracticalLight {
        position: Vec3::new(0.0, 1.5, -7.8),
        reach: 10.0,
        color: Vec3::new(0.82, 0.42, 0.19),
    };
    let sticky = super::select_practical_shadow_lights(
        &[a, b, c, d_close, e],
        focus,
        &[a.position, b.position, c.position, e.position],
    );
    assert_eq!(sticky.len(), 4);
    assert!(sticky.iter().any(|l| l.position == e.position));
}

#[test]
fn up_sun_pullback_scales_with_elevation_and_stays_bounded() {
    // Overhead sun hits the minimum pullback floor instead of pulling hundreds of metres.
    let overhead = up_sun_pullback(Vec3::Z);
    assert_eq!(overhead, MIN_UP_SUN_PULLBACK);

    // Mid-low 25-degree sun expands pullback smoothly above floor to capture tall up-sun towers.
    let elev_25 = 25.0_f32.to_radians();
    let mid_low = up_sun_pullback(Vec3::new(elev_25.cos(), 0.0, elev_25.sin()));
    assert!(mid_low > MIN_UP_SUN_PULLBACK && mid_low < MAX_UP_SUN_PULLBACK);

    // Horizon-clamped 12-degree sun caps cleanly at MAX_UP_SUN_PULLBACK.
    let elev_12 = MIN_SUN_ELEVATION_RAD;
    let low = up_sun_pullback(Vec3::new(elev_12.cos(), 0.0, elev_12.sin()));
    assert_eq!(low, MAX_UP_SUN_PULLBACK);
}

#[test]
fn enhanced_casters_distance_cull_by_tier_and_aabb_with_hysteresis() {
    let mut app = outdoor_app();
    app.insert_resource(Quality(ShadowMaps::default()))
        .add_systems(Update, sync_enhanced_casters);

    let cam = app
        .world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)))
        .id();
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();

    let near_tree = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(80.0, 0.0, 0.0)),
        ))
        .id();
    let far_tree = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(200.0, 0.0, 0.0)),
        ))
        .id();
    // Large architectural bridge centered at 140 m with half-extents (40, 10, 10) -> nearest bound ~98 m (in range!).
    let big_bridge = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(140.0, 0.0, 0.0)),
            Aabb::from_min_max(Vec3::new(-40.0, -10.0, -10.0), Vec3::new(40.0, 10.0, 10.0)),
        ))
        .id();
    let near_bush = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(95.0, 0.0, 0.0)),
        ))
        .id();
    let far_bush = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(190.0, 0.0, 0.0)),
        ))
        .id();

    app.update();
    assert!(app.world().get::<NotShadowCaster>(near_tree).is_none());
    assert!(app.world().get::<NotShadowCaster>(far_tree).is_some());
    assert!(app.world().get::<NotShadowCaster>(big_bridge).is_none());
    assert!(app.world().get::<NotShadowCaster>(near_bush).is_none());
    assert!(app.world().get::<NotShadowCaster>(far_bush).is_some());

    // Move camera so near_bush is at 123 m (inside 117..129 m hysteresis band): stays enabled.
    *app.world_mut().get_mut::<GlobalTransform>(cam).unwrap() =
        GlobalTransform::from_translation(Vec3::new(-28.0, 0.0, 0.0));
    app.update();
    assert!(app.world().get::<NotShadowCaster>(near_bush).is_none());

    // Move camera so near_bush is at 135 m (> 129 m disable threshold): disabled.
    *app.world_mut().get_mut::<GlobalTransform>(cam).unwrap() =
        GlobalTransform::from_translation(Vec3::new(-40.0, 0.0, 0.0));
    app.update();
    assert!(app.world().get::<NotShadowCaster>(near_bush).is_some());

    // Cutscene expands outer cascade reach to 250 m: far_tree (at 240 m) immediately re-enables.
    app.world_mut().get_mut::<CascadeShadowConfig>(sun).unwrap().bounds[2] = 250.0;
    app.update();
    assert!(app.world().get::<NotShadowCaster>(far_tree).is_none());
}

#[test]
fn ultrawide_shadow_casters_follow_the_viewport_even_without_camera_motion() {
    use crate::render::enhancements::LodDistanceMode;
    use bevy::camera::CameraProjection;
    use paragon_core::rendering::tree_lod::{lod_distances, lod_factor};

    let mut app = outdoor_app();
    app.add_systems(
        Update,
        (sync_enhanced_casters, sync_near_grass_casters, sync_fadeout_casters).chain(),
    );
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();
    let lod = LodDistanceMode::X2;
    let bounds = lod.shadow_cascade_bounds();
    app.world_mut().get_mut::<CascadeShadowConfig>(sun).unwrap().bounds = bounds.to_vec();
    let projection = |aspect_ratio| PerspectiveProjection {
        aspect_ratio,
        fov: paragon_core::camera::FOV_CLOSE.to_radians(),
        ..default()
    };
    let narrow = projection(16.0 / 9.0);
    let wide = projection(32.0 / 9.0);
    // brc000d's tre_f_droopa and gra_f_gtall, measured scaled PTRE half-diagonals and
    // EnvTreeDrawDistance. Both still draw geometry here at detail 2, before billboard handoff.
    let tree = Vec3::new(206.0, 0.0, -108.0);
    let grass = Vec3::new(93.0, 0.0, -48.0);
    for (point, depth, size, draw_distance) in [(tree, bounds[2], 29.6284, 2), (grass, bounds[1], 1.5703, 1)] {
        let (_, far) = lod_distances(size, draw_distance);
        assert!(point.length() < far * lod_factor(2) * lod.multiplier().unwrap());
        assert!(-point.z < depth);
        assert!(point.length() > depth);
        assert!(narrow.get_clip_from_view().project_point3(point).x > 1.0);
        assert!(wide.get_clip_from_view().project_point3(point).x < 1.0);
    }
    let camera = app
        .world_mut()
        .spawn((
            PathCamera,
            GlobalTransform::IDENTITY,
            Projection::Perspective(narrow.clone()),
        ))
        .id();
    let tree = app
        .world_mut()
        .spawn((
            Sorted,
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(tree),
            Aabb::from_min_max(Vec3::new(-1.92, 0.0, -1.91), Vec3::new(1.94, 55.78, 1.87)),
        ))
        .id();
    let grass = app
        .world_mut()
        .spawn((
            Sorted,
            NearGrassShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(grass),
            Aabb::from_min_max(Vec3::new(-1.03, -0.02, -1.04), Vec3::new(0.94, 1.08, 1.15)),
        ))
        .id();
    let check = |app: &mut App, casts: bool| {
        app.update();
        for mesh in [tree, grass] {
            assert_eq!(app.world().get::<NotShadowCaster>(mesh).is_none(), casts, "{mesh:?}");
        }
    };
    check(&mut app, false);
    app.world_mut().entity_mut(camera).insert(Projection::Perspective(wide));
    check(&mut app, true);
    // Same radius, but no contribution from the opposite side of the camera.
    app.world_mut()
        .entity_mut(camera)
        .insert(GlobalTransform::from_rotation(Quat::from_rotation_y(
            std::f32::consts::PI,
        )));
    check(&mut app, false);
    app.world_mut().entity_mut(camera).insert(GlobalTransform::IDENTITY);
    check(&mut app, true);
    for mesh in [tree, grass] {
        app.world_mut().entity_mut(mesh).insert(FadeoutObject);
    }
    check(&mut app, false);
    for mesh in [tree, grass] {
        app.world_mut().entity_mut(mesh).remove::<FadeoutObject>();
    }
    check(&mut app, true);
    app.world_mut()
        .entity_mut(camera)
        .insert(Projection::Perspective(narrow));
    check(&mut app, false);
}

#[test]
fn late_grass_aabb_enables_shadow_without_camera_motion() {
    let mut app = outdoor_app();
    app.insert_resource(Quality(ShadowMaps::default()))
        .add_systems(Update, sync_near_grass_casters);
    app.world_mut().spawn((PathCamera, GlobalTransform::IDENTITY));
    let grass = app
        .world_mut()
        .spawn((
            NearGrassShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::X * 62.0),
        ))
        .id();
    app.update();
    assert!(app.world().get::<NotShadowCaster>(grass).is_some());
    let half = Vec3::new(6.0, 0.0, 8.0);
    app.world_mut()
        .entity_mut(grass)
        .insert(Aabb::from_min_max(-half, half));
    app.update();
    assert!(app.world().get::<NotShadowCaster>(grass).is_none());
}

#[test]
fn enhanced_shadows_active_respects_outdoor_sun_moonless_night_and_indoor_rooms() {
    let quality = Quality(ShadowMaps::default());
    let sunlit = AreaLook {
        sky: Some(crate::render::material::sky::DaoSkyParams::default()),
        sun: Some((Vec3::NEG_Z, Vec3::ONE)),
        ..default()
    };
    let moonless_outdoor = AreaLook {
        sky: Some(crate::render::material::sky::DaoSkyParams::default()),
        sun: None,
        ..default()
    };
    let indoor = AreaLook::default();
    let shadows_off = crate::render::enhancements::GraphicsEnhancements {
        realtime_shadows: false,
        ..default()
    };

    assert!(enhanced_shadows_active(
        Some(&quality),
        None,
        Some(&sunlit),
        false,
        true
    ));
    assert!(!enhanced_shadows_active(
        Some(&quality),
        Some(&shadows_off),
        Some(&sunlit),
        false,
        true
    ));
    assert!(!enhanced_shadows_active(
        Some(&quality),
        None,
        Some(&indoor),
        true,
        true
    ));
    assert!(!enhanced_shadows_active(
        Some(&quality),
        None,
        Some(&indoor),
        true,
        false
    ));
    // Moonless outdoor night with no VanillaSun activates world casters for practical campfire/torch shadows.
    assert!(enhanced_shadows_active(
        Some(&quality),
        None,
        Some(&moonless_outdoor),
        true,
        false
    ));
    // Without eligible practical point lights, moonless outdoor night stays off.
    assert!(!enhanced_shadows_active(
        Some(&quality),
        None,
        Some(&moonless_outdoor),
        false,
        false
    ));
    // Room-style courtyard with downward VanillaSun keeps architecture casters off so ceilings never black out rooms.
    assert!(!enhanced_shadows_active(
        Some(&quality),
        None,
        Some(&moonless_outdoor),
        true,
        true
    ));
}

#[test]
fn realtime_shadows_option_toggles_between_paragon_and_vanilla_shadows_live() {
    let mut app = outdoor_app();
    app.insert_resource(Quality(ShadowMaps::default()))
        .insert_resource(crate::render::enhancements::GraphicsEnhancements::default())
        .insert_resource(DirectionalLightShadowMap::default())
        .init_resource::<Reach>()
        .init_resource::<crate::camera::projection::SceneClip>()
        .init_resource::<SplitBlend>()
        .add_systems(
            Update,
            (apply, far_reach, sync_enhanced_casters, sync_near_grass_casters).chain(),
        );

    app.world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)));
    let sun = app.world_mut().spawn(vanilla_sun(Vec3::NEG_Z)).id();
    let hill = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(20.0, 0.0, 0.0)),
        ))
        .id();
    let grass = app
        .world_mut()
        .spawn((
            NearGrassShadowCaster,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        ))
        .id();

    app.update();
    let dir_light = app.world().get::<DirectionalLight>(sun).unwrap();
    assert!(dir_light.shadow_maps_enabled);
    assert!(dir_light.affects_lightmapped_mesh_diffuse);
    assert_eq!(app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.len(), 3);
    assert_eq!(
        app.world().resource::<DirectionalLightShadowMap>().size,
        SHADOW_MAP_SIZE
    );
    assert!(app.world().get::<NotShadowCaster>(hill).is_none());
    assert!(app.world().get::<NotShadowCaster>(grass).is_none());

    // Unchecking Real-time shadows reverts live to vanilla character-only shadows: 2x1024 cascades,
    // baked lightmap.a preserved (`affects_lightmapped_mesh_diffuse == false`), and world/foliage
    // casters disabled.
    app.world_mut()
        .resource_mut::<crate::render::enhancements::GraphicsEnhancements>()
        .realtime_shadows = false;
    app.update();
    let dir_light = app.world().get::<DirectionalLight>(sun).unwrap();
    assert!(dir_light.shadow_maps_enabled);
    assert!(!dir_light.affects_lightmapped_mesh_diffuse);
    assert_eq!(app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.len(), 2);
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 1024);
    assert!(app.world().get::<NotShadowCaster>(hill).is_some());
    assert!(app.world().get::<NotShadowCaster>(grass).is_some());

    // Lower vanilla shadow detail levels (1 and 2) use 512x512 (`ShadowMaps::ComputeQualityMaps` 0x00455580).
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(2);
    app.update();
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, SIDE);
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(3);
    app.update();
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 1024);

    // Re-enabling restores full Paragon 3x2048 real-time shadows live.
    app.world_mut()
        .resource_mut::<crate::render::enhancements::GraphicsEnhancements>()
        .realtime_shadows = true;
    app.update();
    let dir_light = app.world().get::<DirectionalLight>(sun).unwrap();
    assert!(dir_light.shadow_maps_enabled);
    assert!(dir_light.affects_lightmapped_mesh_diffuse);
    assert_eq!(app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.len(), 3);
    assert_eq!(
        app.world().resource::<DirectionalLightShadowMap>().size,
        SHADOW_MAP_SIZE
    );
    assert!(app.world().get::<NotShadowCaster>(hill).is_none());
    assert!(app.world().get::<NotShadowCaster>(grass).is_none());
}

/// Vanilla shadow mode (`!affects_lightmapped_mesh_diffuse`) clamps shallow suns via
/// `Renderer::ShadowMaps::SetLightDirection` (0x00452A90, `STEEPEST = 0.6 rad`), while real-time mode
/// keeps the lifted 12-degree clamp.
#[test]
fn vanilla_shadow_fit_applies_steepest_sun_clamp() {
    use paragon_core::rendering::shadow_partition::STEEPEST;

    let mut app = App::new();
    app.add_plugins(TransformPlugin)
        .insert_resource(DirectionalLightShadowMap { size: 1024 })
        .add_systems(PostUpdate, super::fitting::fit.after(TransformSystems::Propagate));

    let shallow_going = Vec3::new(0.95, 0.0, -0.3122499).normalize();
    app.world_mut().spawn((LevelRoot, Transform::IDENTITY));
    let camera = app
        .world_mut()
        .spawn((
            Transform::from_xyz(0.0, 2.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
            Projection::Perspective(PerspectiveProjection::default()),
        ))
        .id();
    let mut cascades = Cascades::default();
    cascades.cascades.insert(camera, Vec::new());
    let sun = app
        .world_mut()
        .spawn((
            VanillaSun { going: shallow_going },
            DirectionalLight {
                shadow_maps_enabled: true,
                affects_lightmapped_mesh_diffuse: false,
                ..default()
            },
            CascadeShadowConfig {
                bounds: vec![10.0, 30.0],
                overlap_proportion: 0.0,
                minimum_distance: 0.1,
            },
            cascades,
        ))
        .id();

    app.update();
    let vanilla_dir = app.world().get::<Cascades>(sun).unwrap().cascades[&camera][0]
        .world_from_cascade
        .z_axis
        .truncate();
    let expected_z = paragon_core::rendering::shadow_partition::set_light_direction(shallow_going.core())[2].z;
    assert!(
        (vanilla_dir.z - expected_z).abs() < 1e-4 && vanilla_dir.z > STEEPEST.sin(),
        "vanilla shadow fit must steepen shallow sun with STEEPEST=0.6 rad: {vanilla_dir:?} (expected z={expected_z})"
    );

    // Switching to real-time mode lifts the clamp back to the true ~18-degree shallow sun.
    app.world_mut()
        .get_mut::<DirectionalLight>(sun)
        .unwrap()
        .affects_lightmapped_mesh_diffuse = true;
    app.update();
    let realtime_dir = app.world().get::<Cascades>(sun).unwrap().cascades[&camera][0]
        .world_from_cascade
        .z_axis
        .truncate();
    assert!(
        (realtime_dir.z - (-shallow_going.z)).abs() < 1e-4,
        "real-time shadow fit preserves shallow sun elevation: {realtime_dir:?}"
    );
}

/// A room's `.rml` holding its model list (3050) and whichever of `EnvRoomDynShadowDirection` (3054),
/// `EnvRoomDynShadowEnabled` (3055) and `DynamicShadowVectorGame` (3107) are given.
fn room_rml(direction: Option<[f32; 3]>, enabled: Option<u8>, vector_game: Option<[f32; 4]>) -> Vec<u8> {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    let mut rml = Writer::new("RML ", "V4.0");
    let model = rml.add_template("MODL", &[FieldSpec::scalar(3059, Type::F32)]);
    let mut fields = vec![FieldSpec::of_struct(3050, model, LIST)];
    fields.extend(direction.map(|_| FieldSpec::scalar(3054, Type::Vector3)));
    fields.extend(enabled.map(|_| FieldSpec::scalar(3055, Type::S8)));
    fields.extend(vector_game.map(|_| FieldSpec::scalar(3107, Type::Vector4)));
    let root = rml.root("ROOM", &fields);
    if let Some(direction) = direction {
        rml.vector3(root, 3054, direction);
    }
    if let Some(enabled) = enabled {
        rml.u8(root, 3055, enabled);
    }
    if let Some(vector_game) = vector_game {
        rml.vector4(root, 3107, vector_game);
    }
    rml.save()
}

/// `CRoom::LoadRml` (0x005D3750, 0x005D3931): a room whose file has no `EnvRoomDynShadowEnabled` takes the dynamic
/// shadow (the read's default is 1), and with no direction field its shadow falls straight down with a w of 0.
#[test]
fn a_room_without_shadow_fields_takes_the_dynamic_shadow_straight_down() {
    let shadow = dyn_shadow_of(&room_rml(None, None, None)).expect("a room's definition");
    assert!(shadow.enabled);
    assert_eq!(shadow.vector, [0.0, 0.0, -1.0, 0.0]);
}

/// 0x005D3931: the enabled byte is read signed and is on only above 0, so 0 and 0x80 turn the room's shadow off.
#[test]
fn a_rooms_dynamic_shadow_is_on_only_for_a_signed_byte_above_zero() {
    for (byte, on) in [(1, true), (0x7F, true), (0, false), (0x80, false), (0xFF, false)] {
        let shadow = dyn_shadow_of(&room_rml(None, Some(byte), None)).expect("a room's definition");
        assert_eq!(shadow.enabled, on, "byte {byte:#04X}");
    }
}

/// 0x005D3961 and 0x005D39E9: `DynamicShadowVectorGame` is taken whole (its w tells a place from a way) where the
/// file has it, over `EnvRoomDynShadowDirection`; a file with only the latter gives its three floats and a w of 0.
#[test]
fn a_rooms_shadow_way_falls_back_from_the_game_vector_to_the_direction() {
    let only_direction = dyn_shadow_of(&room_rml(Some([0.25, 0.5, -0.75]), Some(1), None)).expect("a room");
    assert_eq!(only_direction.vector, [0.25, 0.5, -0.75, 0.0]);
    let both = dyn_shadow_of(&room_rml(Some([0.25, 0.5, -0.75]), Some(1), Some([1.0, 2.0, 3.0, 1.0]))).expect("a room");
    assert_eq!(both.vector, [1.0, 2.0, 3.0, 1.0]);
}

/// Bytes that are no room's definition give no dynamic shadow.
#[test]
fn bytes_that_are_no_room_give_no_dynamic_shadow() {
    assert_eq!(dyn_shadow_of(b"not a gff4"), None);
}

#[test]
fn point_shadow_map_resolution_scales_with_graphics_detail_and_realtime_shadows() {
    use crate::world::level::lights::LevelLights;
    use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

    let mut app = App::new();
    app.insert_resource(Quality(ShadowMaps::default()))
        .insert_resource(crate::render::enhancements::GraphicsEnhancements {
            realtime_shadows: true,
            ..default()
        })
        .insert_resource(DirectionalLightShadowMap { size: SIDE })
        .insert_resource(PointLightShadowMap {
            size: POINT_SHADOW_MAP_SIZE,
        })
        .add_systems(Update, apply);

    // Without a loaded level (title screen / menu), placeholder stays at 1x1.
    app.update();
    assert_eq!(
        app.world().resource::<PointLightShadowMap>().size,
        POINT_SHADOW_MAP_SIZE_OFF
    );

    // Indoor / night level (sun colour == 0) enables practical point shadows scaled by detail.
    app.insert_resource(LevelLights::of_fills(Vec::new(), 3));

    // Very High (3) and High (2) use full 1024x1024 cube faces.
    for detail in [3, 2] {
        app.world_mut()
            .resource_mut::<Quality>()
            .0
            .set_graphics_detail_level(detail);
        app.update();
        assert_eq!(
            app.world().resource::<PointLightShadowMap>().size,
            POINT_SHADOW_MAP_SIZE,
            "detail {detail}"
        );
    }

    // Medium (1) drops to 512x512 (72 MiB saved across 4 practical lights).
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(1);
    app.update();
    assert_eq!(
        app.world().resource::<PointLightShadowMap>().size,
        POINT_SHADOW_MAP_SIZE_MEDIUM
    );

    // Low (0) disables shadows and shrinks the placeholder cube to 1x1.
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(0);
    app.update();
    assert_eq!(
        app.world().resource::<PointLightShadowMap>().size,
        POINT_SHADOW_MAP_SIZE_OFF
    );

    // Turning off Paragon real-time shadows also shrinks the placeholder cube even on Very High.
    app.world_mut().resource_mut::<Quality>().0.set_graphics_detail_level(3);
    app.world_mut()
        .resource_mut::<crate::render::enhancements::GraphicsEnhancements>()
        .realtime_shadows = false;
    app.update();
    assert_eq!(
        app.world().resource::<PointLightShadowMap>().size,
        POINT_SHADOW_MAP_SIZE_OFF
    );

    // Bright daytime outdoor level shrinks the unused placeholder cube to 1x1 even on Very High + real-time shadows.
    app.world_mut()
        .resource_mut::<crate::render::enhancements::GraphicsEnhancements>()
        .realtime_shadows = true;
    let daytime = SceneLayout::Terrain(LayoutSun {
        direction: paragon_core::math::Vec3::new(0.0, 0.0, -1.0),
        level_colour: [1.0, 1.0, 1.0, 1.0],
        figure_colour: [1.0, 1.0, 1.0, 1.0],
        occludable: true,
    });
    app.insert_resource(LevelLights::of_sun_subsets(daytime, vec![vec![-1]], &[], 3));
    app.update();
    assert_eq!(
        app.world().resource::<PointLightShadowMap>().size,
        POINT_SHADOW_MAP_SIZE_OFF
    );
}
