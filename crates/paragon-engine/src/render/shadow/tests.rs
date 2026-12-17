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
        .spawn((Mesh3d::default(), Sorted, NotShadowCaster, EnhancedShadowCaster::FULL))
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
            EnhancedShadowCaster::FULL,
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
    let shadow_src = include_str!("../shaders/dao_shadow.wesl");
    let to_light = crate::render::shader_fn_body(shadow_src, "sun_shadow_to_light");
    assert!(to_light.contains("(lights.directional_lights[0].flags & 1u) == 0u"));
    assert!(to_light.contains("lights.directional_lights[0].direction_to_light"));

    let csm = crate::render::shader_fn_body(shadow_src, "sun_shadow_csm_taps_fallback");
    assert!(csm.contains("(*sun).num_cascades"));
    assert!(csm.contains("interleaved_gradient_noise"));
    assert!(csm.contains("pcf_vogel"));
    assert!(csm.contains("((*sun).flags & 4u) != 0u"));
    assert!(csm.contains("select(min(fallback, shadow), shadow, replace_baked)"));
    let pcf = crate::render::shader_fn_body(shadow_src, "pcf_vogel");
    assert!(pcf.contains("textureSampleCompareLevel"));
    let main_shadow = crate::render::shader_fn_body(shadow_src, "sun_shadow");
    assert!(main_shadow.contains("VOGEL_TAPS"));
    let biased_shadow = crate::render::shader_fn_body(shadow_src, "sun_shadow_biased_fallback");
    assert!(biased_shadow.contains("sun_shadow_csm_taps_fallback(p, normal_offset, VOGEL_TAPS, fallback)"));
    assert!(pcf.contains("normal_offset * texel"));
    let foliage_shadow = crate::render::shader_fn_body(shadow_src, "sun_shadow_foliage");
    assert!(foliage_shadow.contains("VOGEL_TAPS_FOLIAGE"));

    let static_src = include_str!("../shaders/dao_static.wesl");
    let static_frag = crate::render::shader_fn_body(static_src, "fragment");
    assert!(static_frag.contains("sun_shadow_to_light()"));
    assert!(!static_frag.contains("min(lm_raw.a, shadow)"));
    assert!(!static_frag.contains("dot(n, -material.sun_direction.xyz) * 10.0"));
    assert!(crate::render::shader_fn_body(static_src, "static_sun_shadow").contains("sun_shadow_biased_fallback("));

    let terrain_src = include_str!("../shaders/dao_terrain.wesl");
    let terrain_frag = crate::render::shader_fn_body(terrain_src, "fragment");
    assert!(terrain_frag.contains("sun_shadow_to_light()"));
    assert!(!terrain_frag.contains("min(lightmap_raw.a, shadow)"));
    assert!(crate::render::shader_fn_body(terrain_src, "terrain_sun_shadow").contains("sun_shadow_biased_fallback("));
    assert!(crate::render::shader_fn_body(terrain_src, "terrain3").contains("point_light_shadow("));

    let char_src = include_str!("../shaders/dao_character.wesl");
    assert!(crate::render::shader_fn_body(char_src, "character_sun_shadow").contains("sun_shadow_biased("));
    for fn_name in ["face_lit", "hair", "eye", "hair2", "fragment"] {
        let body = crate::render::shader_fn_body(char_src, fn_name);
        assert!(
            body.contains("character_sun_shadow("),
            "dao_character.wesl::{fn_name} must sample real-time sun shadows"
        );
    }

    let tree_src = include_str!("../shaders/dao_tree.wesl");
    let prepass = crate::render::shader_fn_body(tree_src, "tree_prepass_discard");
    assert!(prepass.contains("alpha_passes(decal.a, in.alpha.x)"));
    let tree_vert = crate::render::shader_fn_body(tree_src, "vertex");
    assert!(tree_vert.contains("wind_move("));
    let (_, tree_main_src) = tree_src
        .rsplit_once("@if(!PREPASS_PIPELINE)")
        .expect("main pass fragment in dao_tree.wesl");
    let tree_frag = crate::render::shader_fn_body(tree_main_src, "fragment");
    assert!(tree_frag.contains("sun_shadow_biased("));
    assert!(tree_frag.contains("point_light_shadow("));
    assert!(!tree_frag.contains("sky_bounce"));
    assert!(!tree_frag.contains("canopy_scatter"));
}

/// Under an outdoor sun Paragon's real-time maps hold the world (terrain, architecture, the trees and grass
/// themselves), and every tree part reads them: they dim the part's sun alone, never under the listings' own shade
/// floor, and the listings' shadow-map term (down to a quarter of all the light, made for a figure's shadow) takes
/// none of them. With the game's own maps, and in a room, the listings' parts read the maps into that term as before.
#[test]
fn real_time_sun_maps_dim_a_trees_sun_to_the_listings_shade_floor_and_no_further() {
    let shadow_src = include_str!("../shaders/dao_shadow.wesl");
    assert!(
        crate::render::shader_fn_body(shadow_src, "sun_shadow_replaces_baked")
            .contains("(lights.directional_lights[0].flags & 4u) != 0u")
    );
    let tree_src = include_str!("../shaders/dao_tree.wesl");
    // The floors are the listings' constants: 1 - 0.6 (spt_fronds.psh c15.y, spt_leafcards.psh c7.z) and the trunk
    // scale's 0.45 (spt_branch.psh c22.y).
    assert!(tree_src.contains("const FOLIAGE_SHADE_FLOOR: f32 = 0.4;"));
    assert!(tree_src.contains("const BRANCH_SHADE_FLOOR: f32 = 0.45;"));
    let shade_src = crate::render::shader_fn_body(tree_src, "sun_shade");
    assert!(shade_src.contains("let w = saturate(baked);"));
    assert!(shade_src.contains("let at_both = shade_floor + (1.0 - shade_floor) * min(saturate(maps), w);"));
    assert!(shade_src.contains("let at_baked = shade_floor + (1.0 - shade_floor) * w;"));
    assert!(shade_src.contains("return at_both / at_baked;"));
    // The floored visibility, and the sun a part keeps in all: the listing's baked shade times `sun_shade`.
    let floored = |floor: f32, v: f32| floor + (1.0 - floor) * v.clamp(0.0, 1.0);
    let sun_shade = |floor: f32, maps: f32, baked: f32| floored(floor, maps.min(baked)) / floored(floor, baked);
    let sun_in_all = |floor: f32, maps: f32, baked: f32| floored(floor, baked) * sun_shade(floor, maps, baked);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
    for floor in [0.4, 0.45] {
        // The bake's shade and a real-time shadow together: the floor once, not the floor squared.
        assert!(near(sun_in_all(floor, 0.0, 0.0), floor));
        assert!(near(sun_shade(floor, 0.0, 0.0), 1.0));
        // Lit by the bake, in a real-time shadow: the floor.
        assert!(near(sun_in_all(floor, 0.0, 1.0), floor));
        // Lit by both: unchanged.
        assert!(near(sun_in_all(floor, 1.0, 1.0), 1.0));
        // Shaded by the bake and seen by the maps: the listing's shade alone.
        assert!(near(sun_in_all(floor, 1.0, 0.0), floor));
        for baked in [0.0, 0.2, 0.5, 0.8, 1.0] {
            for maps in [0.0, 0.25, 0.5, 0.75, 1.0] {
                // The lesser visibility through the floor, once; never under the floor.
                let kept = sun_in_all(floor, maps, baked);
                assert!(
                    near(kept, floored(floor, maps.min(baked))),
                    "{floor} {maps} {baked}: {kept}"
                );
                assert!(kept > floor - 1e-6 && sun_shade(floor, maps, baked) < 1.0 + 1e-6);
            }
        }
    }
    // The fronds' and leaves' floor is the listings' darkening at w 0: 1 + 0.6 (v - 1).
    for v in [0.0, 0.25, 0.5, 1.0] {
        assert!(near(floored(0.4, v), 1.0 + 0.6 * (v - 1.0)));
    }

    let (_, tree_main) = tree_src.rsplit_once("@if(!PREPASS_PIPELINE)").unwrap();
    let tree = crate::render::shader_fn_body(tree_main, "fragment");
    assert!(tree.contains("let world_in_maps = material.sun_direction.w > 0.0 && sun_shadow_replaces_baked();"));
    assert!(tree.contains("let reads_sun_maps = material.receives_sun_shadow != 0u || world_in_maps;"));
    assert_eq!(tree.matches("if (reads_sun_maps) {").count(), 2);
    assert_eq!(tree.matches("if (world_in_maps) {").count(), 2);
    assert!(
        tree.contains(
            "sun_kept = sun_shade(BRANCH_SHADE_FLOOR, shadow, color_multiplier.w);\n            shadow = 1.0;"
        )
    );
    assert!(tree.contains("sun_kept = sun_shade(FOLIAGE_SHADE_FLOOR, sh, color_multiplier.w);\n            sh = 1.0;"));
    assert!(tree.contains("lit = ambient + max(dot(n, l), 0.05) * sun * sun_kept;"));
    assert!(tree.contains("lit = ambient + max(dot(geometric, l), 0.0) * sun * sun_kept\n"));
    assert!(tree.contains("kept = branch_kept(in.height, dot(geometric, l), shadow, color_multiplier.w);"));
    assert!(tree.contains("kept = foliage_kept(in.height, sh, color_multiplier.w);"));
    for lift in ["tree_sky_floor", "base_ambient", "sun_vis", "lit_side"] {
        assert!(!tree_src.contains(lift), "{lift}");
    }
}

/// What a SpeedTree part keeps of its light, by the listings (spt_branch.psh c16, c20 to c22; spt_fronds.psh c14, c15,
/// c18; spt_leafcards.psh c7, c8): `w` is g_vColorMultiplier.w, `sh` what the shadow maps cast.
#[test]
fn a_tree_keeps_the_light_the_listings_leave_it() {
    let src = include_str!("../shaders/dao_tree.wesl");
    let darkening_src = crate::render::shader_fn_body(src, "darkening");
    assert!(darkening_src.contains("let s = saturate((height - 2.0) * 0.125);"));
    assert!(darkening_src.contains("return saturate(s * s * (3.0 - 2.0 * s) + (w * sh - 1.0) * 0.6 + 1.0);"));
    assert!(
        crate::render::shader_fn_body(src, "foliage_kept")
            .contains("return max(darkening(height, sh, w) - 0.5 * (1.0 - sh), 0.25);")
    );
    let branch_src = crate::render::shader_fn_body(src, "branch_kept");
    assert!(branch_src.contains("let sh = -n_dot_l + (1.0 + n_dot_l) * shadow;"));
    assert!(branch_src.contains("let d = darkening(height, sh, w);"));
    assert!(branch_src.contains("let up_trunk = (height - 0.5) * 0.157142863 + 0.45;"));
    assert!(branch_src.contains("return max(saturate(w * (d * up_trunk - d) + d) - 0.5 * (1.0 - sh), 0.25);"));

    let darkening = |height: f32, sh: f32, w: f32| {
        let s = ((height - 2.0) * 0.125).clamp(0.0, 1.0);
        (s * s * (3.0 - 2.0 * s) + (w * sh - 1.0) * 0.6 + 1.0).clamp(0.0, 1.0)
    };
    let foliage_kept = |height: f32, sh: f32, w: f32| (darkening(height, sh, w) - 0.5 * (1.0 - sh)).max(0.25);
    let branch_kept = |height: f32, n_dot_l: f32, shadow: f32, w: f32| {
        let sh = -n_dot_l + (1.0 + n_dot_l) * shadow;
        let d = darkening(height, sh, w);
        let up_trunk = (height - 0.5) * 0.157_142_86 + 0.45;
        ((w * (d * up_trunk - d) + d).clamp(0.0, 1.0) - 0.5 * (1.0 - sh)).max(0.25)
    };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-6;

    // w 1, nothing cast: all of the light on a frond or leaf at any height, and on a branch the trunk's own scale,
    // 0.45 at half a metre, whole from 4 m.
    for height in [0.0, 1.5, 6.0, 30.0] {
        assert!(near(foliage_kept(height, 1.0, 1.0), 1.0));
    }
    assert!(near(branch_kept(0.5, 0.7, 1.0, 1.0), 0.45));
    assert!(near(branch_kept(4.0, 0.7, 1.0, 1.0), 1.0));
    // w 0, nothing cast (a tree's baked shade): 0.4 at the ground, rising over 2 to 10 m to the whole, on every part
    // and whichever way a branch faces.
    for n_dot_l in [-1.0, 0.0, 1.0] {
        assert!(near(branch_kept(0.5, n_dot_l, 1.0, 0.0), 0.4));
        assert!(near(branch_kept(6.0, n_dot_l, 1.0, 0.0), 0.9));
        assert!(near(branch_kept(10.0, n_dot_l, 1.0, 0.0), 1.0));
    }
    assert!(near(foliage_kept(0.0, 1.0, 0.0), 0.4));
    assert!(near(foliage_kept(6.0, 1.0, 0.0), 0.9));
    // What the maps cast is the harder term: half of its lack again, down to the quarter at the ground whatever w
    // is, and to half above 10 m; none of it on a branch's face turned from the sun. The whole of a forest read into
    // this term is the black the trees went under real-time maps.
    assert!(near(foliage_kept(0.0, 0.0, 1.0), 0.25));
    assert!(near(foliage_kept(12.0, 0.0, 1.0), 0.5));
    assert!(near(foliage_kept(0.0, 0.0, 0.0), 0.25));
    assert!(near(branch_kept(0.5, 1.0, 0.0, 1.0), 0.25));
    assert!(near(branch_kept(0.5, 0.0, 0.0, 1.0), 0.25));
    assert!(near(branch_kept(2.5, 0.0, 0.0, 0.0), 0.25));
    assert!(near(branch_kept(4.0, -1.0, 0.0, 1.0), branch_kept(4.0, -1.0, 1.0, 1.0)));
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
            EnhancedShadowCaster::FULL,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(80.0, 0.0, 0.0)),
        ))
        .id();
    let far_tree = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster::FULL,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(200.0, 0.0, 0.0)),
        ))
        .id();
    // Large architectural bridge centered at 140 m with half-extents (40, 10, 10) -> nearest bound ~98 m (in range!).
    let big_bridge = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster::FULL,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(140.0, 0.0, 0.0)),
            Aabb::from_min_max(Vec3::new(-40.0, -10.0, -10.0), Vec3::new(40.0, 10.0, 10.0)),
        ))
        .id();
    let near_bush = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster::BUSH,
            NotShadowCaster,
            GlobalTransform::from_translation(Vec3::new(95.0, 0.0, 0.0)),
        ))
        .id();
    let far_bush = app
        .world_mut()
        .spawn((
            EnhancedShadowCaster::BUSH,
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
            EnhancedShadowCaster::FULL,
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
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, SIDE);
    assert!(app.world().get::<NotShadowCaster>(hill).is_some());
    assert!(app.world().get::<NotShadowCaster>(grass).is_some());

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
