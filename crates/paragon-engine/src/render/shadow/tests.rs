use super::fitting::cascade_of;
use super::*;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::camera::primitives::Aabb;
use bevy::light::Cascades;
use paragon_core::rendering::shadow_partition::{CasterBounds, fit_projection, set_light_direction};

/// `UpdateSplits` (0x00453740) reads the camera's float +0x138 (its slot 0x98, at 0x00453751) that `FrameUpdate`
/// (0x005D7560) set this frame: at the camera's 0 the sun's maps reach 10 and 30 m, at 1 (the tactical view) 20 and
/// 40, and back at 0 (a cutscene, a conversation) 10 and 30 again.
#[test]
fn the_suns_maps_reach_further_by_the_cameras_float() {
    let mut app = App::new();
    app.insert_resource(Quality(ShadowMaps::default()))
        .init_resource::<Reach>()
        .init_resource::<SplitBlend>()
        .add_systems(Update, far_reach);
    let sun = app
        .world_mut()
        .spawn((
            DirectionalLight {
                shadow_maps_enabled: true,
                ..default()
            },
            CascadeShadowConfig::default(),
            VanillaSun { going: Vec3::NEG_Z },
        ))
        .id();
    let bounds = |app: &mut App, blend: f32| {
        app.world_mut().resource_mut::<SplitBlend>().0 = blend;
        app.update();
        app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.clone()
    };
    assert_eq!(bounds(&mut app, 0.0), [NEAR_REACH, FAR_REACH]);
    assert_eq!(bounds(&mut app, 1.0), [20.0, 40.0]);
    assert_eq!(bounds(&mut app, 0.5), [15.0, 35.0]);
    assert_eq!(bounds(&mut app, 0.0), [NEAR_REACH, FAR_REACH]);
}

#[test]
fn enhanced_shadow_modes_scale_map_size_reaches_and_shader_defs() {
    let mut app = App::new();
    let mut shaders = Assets::<Shader>::default();
    let lib = shaders.add(Shader::from_wesl("", "dao_shadow.wesl"));
    app.insert_resource(Quality(ShadowMaps::default()))
        .insert_resource(GraphicsEnhancements {
            shadows: ShadowMode::Enhanced2048,
            ..default()
        })
        .insert_resource(ShadowLibrary(lib.clone()))
        .insert_resource(shaders)
        .insert_resource(DirectionalLightShadowMap { size: SIDE })
        .init_resource::<Reach>()
        .init_resource::<SplitBlend>()
        .add_systems(Update, (apply, far_reach).chain());

    let sun = app
        .world_mut()
        .spawn((
            DirectionalLight {
                shadow_maps_enabled: true,
                ..default()
            },
            CascadeShadowConfig::default(),
            VanillaSun { going: Vec3::NEG_Z },
        ))
        .id();

    app.update();
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 2048);
    assert_eq!(
        app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds,
        [18.0, 60.0]
    );
    assert_eq!(
        app.world().resource::<Assets<Shader>>().get(&lib).unwrap().shader_defs,
        shadow_defs(false, true)
    );

    app.world_mut().resource_mut::<GraphicsEnhancements>().shadows = ShadowMode::Ultra4096;
    app.update();
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 4096);
    assert_eq!(
        app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds,
        [20.0, 75.0]
    );

    app.world_mut().resource_mut::<GraphicsEnhancements>().shadows = ShadowMode::Vanilla;
    app.update();
    assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 1024);
    assert_eq!(
        app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds,
        [NEAR_REACH, FAR_REACH]
    );
    assert_eq!(
        app.world().resource::<Assets<Shader>>().get(&lib).unwrap().shader_defs,
        shadow_defs(true, false)
    );
}

#[test]
fn the_cascade_spans_whole_metres_with_the_sun_side_at_one() {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let casters = caster_bounds(Vec3::new(0.2, -1.4, 2.0), Vec3::new(1.5, 0.1, 4.0), true);
    let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 1024.0);
    let at = |p: Vec3| c.clip_from_world.project_point3(p);
    assert!((at(Vec3::new(0.0, -2.0, 4.0)) - Vec3::new(-1.0, -1.0, 1.0)).length() < 1e-5);
    assert!((at(Vec3::new(2.0, 1.0, 2.0)) - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-5);
}

/// The sun's frame for a sun going down and to the side, the game's way (`SetLightDirection` 0x00452A90): no axis
/// along the level's own.
fn tilted_sun() -> [Vec3; 3] {
    set_light_direction(Vec3::new(0.3, -0.4, -1.0).core()).map(ToGlam::glam)
}

/// A point's place in the sun's frame: its dot with each of the frame's rows (the view at 0x00C1E830).
fn in_sun_frame(axes: &[Vec3; 3], p: Vec3) -> Vec3 {
    Vec3::new(axes[0].dot(p), axes[1].dot(p), axes[2].dot(p))
}

/// `BuildShadowMatrices` (0x004523B0, Multiply 0x00451B60 at 0x004523CA with the partition as A): the map's matrix
/// (+0x40) is the projection times the sun's view, so a point goes into the sun's frame first and through the
/// projection after.
#[test]
fn the_maps_matrix_is_the_projection_after_the_suns_view() {
    let axes = tilted_sun();
    let casters = caster_bounds(Vec3::new(-2.0, -3.0, -4.0), Vec3::new(3.0, 2.0, 5.0), true);
    let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 512.0);
    for p in [Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), Vec3::new(-2.5, 0.5, 1.5)] {
        let got = c.clip_from_world.project_point3(p);
        let expected = c.clip_from_cascade.project_point3(in_sun_frame(&axes, p));
        assert!((got - expected).length() < 1e-5, "{p}: {got} against {expected}");
    }
    // The other order (the sun's view after the projection) is not it.
    let p = Vec3::new(1.0, 2.0, 3.0);
    let swapped = Mat4::from_cols(axes[0].extend(0.0), axes[1].extend(0.0), axes[2].extend(0.0), Vec4::W).transpose()
        * c.clip_from_cascade;
    assert!((swapped.project_point3(p) - c.clip_from_world.project_point3(p)).length() > 1e-3);
}

/// 0x004523B0 over FitProjection's box (0x00453240, OrthographicOffCenter 0x004524D0): with the sun tilted, a world
/// point at the box's least x and y in the sun's frame lands at clip (-1, -1) and one at its greatest at (1, 1).
#[test]
fn the_maps_matrix_takes_the_boxs_corners_in_the_suns_frame_to_the_maps_edges() {
    let axes = tilted_sun();
    let casters = caster_bounds(Vec3::new(-2.0, -3.0, -4.0), Vec3::new(3.0, 2.0, 5.0), true);
    let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 512.0);
    let world = |x: f32, y: f32, z: f32| axes[0] * x + axes[1] * y + axes[2] * z;
    let low = c.clip_from_world.project_point3(world(-2.0, -3.0, 1.0));
    let high = c.clip_from_world.project_point3(world(3.0, 2.0, 1.0));
    assert!((low.truncate() - Vec2::new(-1.0, -1.0)).length() < 1e-5, "{low}");
    assert!((high.truncate() - Vec2::new(1.0, 1.0)).length() < 1e-5, "{high}");
}

#[test]
fn mesh_classification_uses_the_completed_hierarchy_once() {
    let mut app = App::new();
    app.add_systems(PostUpdate, classify);
    let dome = app.world_mut().spawn(crate::render::sky::SkyDome).id();
    let parent = app.world_mut().spawn(ChildOf(dome)).id();
    let sky = app.world_mut().spawn((Mesh3d::default(), CastsShadow)).id();
    // The hierarchy can be supplied after the mesh is inserted, before PostUpdate.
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
    // Classification is not repeated on reparenting or a later change of the caster flag.
    app.world_mut().entity_mut(sky).remove::<ChildOf>();
    app.world_mut().entity_mut(receiver).insert(CastsShadow);
    app.update();
    assert!(app.world().get::<NotShadowCaster>(sky).is_some());
    assert!(app.world().get::<NotShadowCaster>(receiver).is_some());
    // Meshes created on a later frame are classified too.
    let later = app.world_mut().spawn((Mesh3d::default(), CastsShadow)).id();
    app.update();
    assert!(app.world().get::<Sorted>(later).is_some());
    assert!(app.world().get::<NotShadowCaster>(later).is_none());
}

/// The body of `map_place` in dao_shadow.wesl, where the receivers' matrix (+0x80) is applied.
fn map_place_body() -> &'static str {
    crate::render::shader_fn_body(include_str!("../shaders/dao_shadow.wesl"), "map_place")
}

/// The body of `sun_shadow_taps` in dao_shadow.wesl, which reads the constants `StopPartition` (0x00452D40) loads.
fn sun_shadow_taps_body() -> &'static str {
    crate::render::shader_fn_body(include_str!("../shaders/dao_shadow.wesl"), "sun_shadow_taps")
}

/// `StopPartition` 0x00452D40 to 0x00452D56: with the maps off nothing is loaded for the receivers, which then read
/// every place as lit (1).
#[test]
fn stop_partition_with_the_maps_off_leaves_every_place_lit() {
    let body = sun_shadow_taps_body();
    let guard = body
        .find("(lights.directional_lights[0].flags & 1u) == 0u")
        .expect("the maps' switch is read");
    let lit = body[guard..].find("return 1.0;").expect("lit when off");
    let near = body.find("near_shadow(").expect("the near map's read");
    assert!(guard + lit < near, "the switch is read before any map: {body}");
}

/// Each map is read at its own partition's receivers' matrix (+0x80).
#[test]
fn stop_partition_gives_each_map_its_partitions_matrix() {
    let body = sun_shadow_taps_body();
    for (case, read) in [
        // 0x00452D93 to 0x00452DA3: c12 to c15 are the near partition's receivers' matrix (+0x80), so the near map
        // is read at the near cascade's place, in the sun's first layer.
        (
            "the near map at cascade 0",
            "near_shadow(base, map_place(0u, world), single)",
        ),
        // 0x00452DE7 to 0x00452DF1: c16 to c19 are the far partition's receivers' matrix (+0x80), so the far map is
        // read at the far cascade's place, in the sun's second layer.
        (
            "the far map at cascade 1",
            "far_shadow(base + 1, map_place(1u, world), single)",
        ),
    ] {
        assert!(body.contains(read), "{case}: {body}");
    }
}

/// 0x00452DA5 to 0x00452DE2: c20 is the near partition's plane (+0x160, normal minus forward, BuildFrustum
/// 0x00451DB0): the near reach less the view depth (view z is minus the depth), the near map read where it is
/// positive and the far map where it is not.
#[test]
fn stop_partition_splits_the_maps_at_the_near_partitions_plane() {
    let body = sun_shadow_taps_body();
    assert!(body.contains("view.view_from_world[0].z"), "the view's z: {body}");
    let plane = body.find("let d = near_reach + view_z;").expect("the plane's value");
    let split = body.find("if (d > 0.0) {").expect("the near side where positive");
    let near = body.find("near_shadow(").expect("the near map's read");
    let far = body.find("far_shadow(").expect("the far map's read");
    assert!(plane < split && split < near && near < far, "{body}");
}

/// 0x00452DF3 to 0x00452DFF: c19.w is partition 0's far (+0xC4) less partition 1's (+0x794), and the far map fades
/// by saturate((c19.w - d) / (0.25 c19.w)): with 10 and 30 m, whole to 25 m and gone at 30.
#[test]
fn stop_partition_fades_the_far_map_by_the_near_reach_less_the_far() {
    let body = sun_shadow_taps_body();
    assert!(body.contains("let reach = near_reach - far_reach;"), "c19.w: {body}");
    assert!(
        body.contains("let fade = saturate((reach - d) / (0.25 * reach));"),
        "the fade: {body}"
    );
    assert!(
        body.contains("return fade * (far_shadow(") && body.contains(") - 1.0) + 1.0;"),
        "the far map's shade scaled by the fade: {body}"
    );
    // The fade over the created reaches, at view depths 25 and 30 m.
    let fade = |depth: f32| {
        let reach = NEAR_REACH - FAR_REACH;
        let d = NEAR_REACH - depth;
        ((reach - d) / (0.25 * reach)).clamp(0.0, 1.0)
    };
    assert_eq!(fade(25.0), 1.0);
    assert_eq!(fade(30.0), 0.0);
}

/// 0x00452DF3: the reaches are the partitions' own far planes as `UpdateSplits` (0x00453740) left them: the
/// cascades' far bounds, which `far_reach` widens with the camera's float.
#[test]
fn stop_partition_takes_the_reaches_from_the_partitions_far_planes() {
    let body = sun_shadow_taps_body();
    assert!(
        body.contains("let near_reach = (*sun).cascades[0].far_bound;"),
        "{body}"
    );
    assert!(body.contains("let far_reach = (*sun).cascades[1].far_bound;"), "{body}");
}

/// 0x00452423 to 0x0045244B: the receivers' matrix (+0x80) is the texture matrix times the map's matrix, x to
/// 0.5x + 0.5 and y to -0.5y + 0.5 (0x00AE7104, 0x00AE7100, 0x00AE70F8): clip (-1, 1) reads the map's top left. The
/// receivers project by the map's matrix (`clip_from_world`) and then take the texture matrix's rows.
#[test]
fn the_receivers_read_the_map_at_half_clip_flipped_in_y() {
    let body = map_place_body();
    assert!(
        body.contains("cascades[cascade].clip_from_world * world"),
        "the receivers project by the map's matrix: {body}"
    );
    assert!(
        body.contains("out.uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;"),
        "x by 0.5 and y by -0.5, both offset by 0.5: {body}"
    );
}

/// 0x00452461 to 0x00452467: the texture matrix's third row is (0, 0, 1, 0) and its fourth (0, 0, 0, 1), so the
/// depth a receiver compares is the map's own clip depth, not scaled or offset (1 less it only turns Bevy's reverse
/// Z into the game's).
#[test]
fn the_receivers_depth_is_the_maps_own() {
    let body = map_place_body();
    assert!(
        body.contains("out.depth = saturate(1.0 - clip.z);"),
        "the depth is the clip depth as it is: {body}"
    );
}

/// 0x004523D5 to 0x004524B5: only the two products are written; the projection (+0x00) is the box's alone, whatever
/// the sun's way, and the map's matrix is built from it.
#[test]
fn the_projection_is_left_as_the_fit_made_it() {
    let casters = caster_bounds(Vec3::new(-2.0, -3.0, -4.0), Vec3::new(3.0, 2.0, 5.0), true);
    let level = cascade_of(&[Vec3::X, Vec3::Y, Vec3::Z], Mat4::IDENTITY, &casters, 512.0);
    let tilted = cascade_of(&tilted_sun(), Mat4::IDENTITY, &casters, 512.0);
    assert_eq!(level.clip_from_cascade, tilted.clip_from_cascade);
    assert_ne!(level.clip_from_world, tilted.clip_from_world);
}

/// FitProjection (0x00453240) eases the bounds before it calls 0x004523B0: the map's matrix is over the eased
/// bounds, so the eased least corner lands at clip (-1, -1), not this frame's.
#[test]
fn the_maps_matrix_is_over_the_eased_bounds() {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let was = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
    let now = caster_bounds(Vec3::new(-20.0, -20.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
    let kept = fit_projection(Some(&was), now);
    let c = cascade_of(&axes, Mat4::IDENTITY, &kept, 512.0);
    let eased = -20.0 * paragon_core::rendering::shadow_partition::EASE;
    let at = c
        .clip_from_world
        .project_point3(Vec3::new(eased.floor(), eased.floor(), 5.0));
    assert!((at.truncate() - Vec2::new(-1.0, -1.0)).length() < 1e-5, "{at}");
    let fresh = c.clip_from_world.project_point3(Vec3::new(-20.0, -20.0, 5.0));
    assert!(
        fresh.x < -1.0 && fresh.y < -1.0,
        "this frame's corner is off the map: {fresh}"
    );
}

/// A box of whole metres, so that the caller's floor and ceil (0x00453240) leave it as it is.
fn ortho_of(min: Vec3, max: Vec3) -> Mat4 {
    let casters = caster_bounds(min, max, true);
    cascade_of(&[Vec3::X, Vec3::Y, Vec3::Z], Mat4::IDENTITY, &casters, 512.0).clip_from_cascade
}

const BOX_MIN: Vec3 = Vec3::new(-3.0, 1.0, 2.0);
const BOX_MAX: Vec3 = Vec3::new(5.0, 4.0, 7.0);

/// `Matrix4x4f::OrthographicOffCenter` (0x004524D0): x scaled by 2/(right-left) and offset by
/// -(left+right)/(right-left), so left goes to -1 and right to +1.
#[test]
fn the_orthographic_takes_left_to_minus_one_and_right_to_one() {
    let m = ortho_of(BOX_MIN, BOX_MAX);
    assert_eq!(m.x_axis.x, 2.0 / 8.0);
    assert_eq!(m.w_axis.x, -(-3.0 + 5.0) / 8.0);
    assert!((m.project_point3(Vec3::new(-3.0, 2.0, 3.0)).x + 1.0).abs() < 1e-6);
    assert!((m.project_point3(Vec3::new(5.0, 2.0, 3.0)).x - 1.0).abs() < 1e-6);
}

/// 0x004524D0: y by 2/(bottom-top) and -(top+bottom)/(bottom-top); FitProjection (0x00453240) gives top floor(min
/// y) and bottom ceil(max y), so min y goes to -1 and max y to +1.
#[test]
fn the_orthographic_takes_the_boxs_min_y_to_minus_one_and_max_y_to_one() {
    let m = ortho_of(BOX_MIN, BOX_MAX);
    assert_eq!(m.y_axis.y, 2.0 / 3.0);
    assert_eq!(m.w_axis.y, -(1.0 + 4.0) / 3.0);
    assert!((m.project_point3(Vec3::new(0.0, 1.0, 3.0)).y + 1.0).abs() < 1e-6);
    assert!((m.project_point3(Vec3::new(0.0, 4.0, 3.0)).y - 1.0).abs() < 1e-6);
    // Floor and ceil of a box off the metres (0x00453240): y from 1 to 4 again.
    let off = ortho_of(Vec3::new(-2.5, 1.2, 2.0), Vec3::new(4.1, 3.4, 7.0));
    assert_eq!(off.y_axis.y, m.y_axis.y);
    assert_eq!(off.w_axis.y, m.w_axis.y);
    assert_eq!(off.x_axis.x, m.x_axis.x);
}

/// 0x004524D0: depth by 1/(zFar-zNear) and -zNear/(zFar-zNear), so near goes to 0 and far to 1, unrounded.
#[test]
fn the_orthographic_takes_near_to_zero_and_far_to_one() {
    let m = ortho_of(Vec3::new(-3.0, 1.0, 2.5), Vec3::new(5.0, 4.0, 7.5));
    assert_eq!(m.z_axis.z, 1.0 / 5.0);
    assert_eq!(m.w_axis.z, -2.5 / 5.0);
    assert!(m.project_point3(Vec3::new(0.0, 2.0, 2.5)).z.abs() < 1e-6);
    assert!((m.project_point3(Vec3::new(0.0, 2.0, 7.5)).z - 1.0).abs() < 1e-6);
}

/// 0x004524D0: the rest is the identity's (copied first, 0x004524D6), w kept at 1 (0x0045255A): no perspective.
#[test]
fn the_orthographic_is_the_identity_elsewhere() {
    let m = ortho_of(BOX_MIN, BOX_MAX);
    let d = [m.x_axis.x, m.y_axis.y, m.z_axis.z];
    let t = [m.w_axis.x, m.w_axis.y, m.w_axis.z];
    let expected = Mat4::from_cols(
        Vec4::new(d[0], 0.0, 0.0, 0.0),
        Vec4::new(0.0, d[1], 0.0, 0.0),
        Vec4::new(0.0, 0.0, d[2], 0.0),
        Vec4::new(t[0], t[1], t[2], 1.0),
    );
    assert_eq!(m, expected);
}

fn caster_bounds(min: Vec3, max: Vec3, cast: bool) -> CasterBounds {
    CasterBounds {
        min: min.core(),
        max: max.core(),
        cast,
    }
}

/// 0x00453367 and 0x0045335D: the depth is the bounds' own min z to max z, unrounded and with no least thickness,
/// so an inverted z gives a negative depth scale.
#[test]
fn the_depth_is_the_bounds_own_even_inverted() {
    let thin = ortho_of(Vec3::new(0.0, 0.0, 2.0), Vec3::new(1.0, 1.0, 2.0001));
    assert!((thin.z_axis.z - 1.0 / (2.0001f32 - 2.0)).abs() < 1.0);
    let inverted = ortho_of(Vec3::new(0.0, 0.0, 3.0), Vec3::new(1.0, 1.0, 1.0));
    assert_eq!(inverted.z_axis.z, -0.5);
    assert_eq!(inverted.w_axis.z, 1.5);
}

/// 0x004533C3: with no caster the map's matrix maps nothing of the bounds into the map: it is empty.
#[test]
fn a_map_without_casters_holds_nothing_of_the_bounds() {
    let none = caster_bounds(Vec3::splat(-5.0), Vec3::splat(5.0), false);
    let c = cascade_of(&[Vec3::X, Vec3::Y, Vec3::Z], Mat4::IDENTITY, &none, 512.0);
    for p in [Vec3::ZERO, Vec3::splat(-5.0), Vec3::splat(5.0)] {
        let q = c.clip_from_world.project_point3(p);
        let inside = q.x.abs() <= 1.0 && q.y.abs() <= 1.0 && (0.0..=1.0).contains(&q.z);
        assert!(!inside, "{p} lands in the map at {q}");
    }
}

/// Fixture: the level at the world's origin, a view at the origin looking along +x (z up), a sun going straight
/// down with the maps reaching 10 and 30 m, and one caster, a 1 m cube; `fit` alone runs. The view's key starts
/// empty.
fn sun_app(enabled: bool, caster: Vec3) -> (App, Entity, Entity, Entity) {
    let mut app = App::new();
    app.add_systems(Update, fit);
    app.insert_resource(DirectionalLightShadowMap { size: 512 });
    app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
    let view = app
        .world_mut()
        .spawn((
            GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::X, Vec3::Z)),
            Projection::Perspective(PerspectiveProjection {
                aspect_ratio: 1.0,
                ..default()
            }),
        ))
        .id();
    let mut cascades = Cascades::default();
    cascades.cascades.insert(view, Vec::new());
    let sun = app
        .world_mut()
        .spawn((
            VanillaSun { going: Vec3::NEG_Z },
            DirectionalLight {
                shadow_maps_enabled: enabled,
                ..default()
            },
            CascadeShadowConfig {
                bounds: vec![10.0, 30.0],
                ..default()
            },
            cascades,
        ))
        .id();
    let mesh = app
        .world_mut()
        .spawn((
            CastsShadow,
            GlobalTransform::from_translation(caster),
            Aabb {
                center: Vec3::ZERO.into(),
                half_extents: Vec3::splat(0.5).into(),
            },
            InheritedVisibility::VISIBLE,
        ))
        .id();
    (app, view, sun, mesh)
}

fn maps_of(app: &App, sun: Entity, view: Entity) -> Vec<Mat4> {
    app.world().get::<Cascades>(sun).unwrap().cascades[&view]
        .iter()
        .map(|c| c.clip_from_world)
        .collect()
}

/// A caster across the 10 m cut: the near map clamps it to the near slice and the far map to the far, so the two
/// maps' bounds differ.
const ACROSS_THE_CUT: Vec3 = Vec3::new(9.5, 0.0, 0.0);
/// The same caster 3 m to the side.
const TO_THE_SIDE: Vec3 = Vec3::new(9.5, 3.0, 0.0);

/// `StartPartition` (0x00453440 to 0x00453447): with the maps off no partition is started, so nothing is eased or
/// kept; once on again, a map eases from the bounds it had before (FitProjection 0x00453240), not from where a
/// caster went while the maps were off.
#[test]
fn with_the_maps_off_no_partition_is_started() {
    let (mut off, view, sun, _) = sun_app(false, ACROSS_THE_CUT);
    off.update();
    assert!(maps_of(&off, sun, view).is_empty(), "no map made while off");

    let (mut app, view, sun, mesh) = sun_app(true, ACROSS_THE_CUT);
    app.update();
    let first = maps_of(&app, sun, view);
    assert_eq!(first.len(), 2);
    app.world_mut()
        .get_mut::<DirectionalLight>(sun)
        .unwrap()
        .shadow_maps_enabled = false;
    *app.world_mut().get_mut::<GlobalTransform>(mesh).unwrap() = GlobalTransform::from_translation(TO_THE_SIDE);
    app.update();
    assert_eq!(
        maps_of(&app, sun, view),
        first,
        "the maps are left as they were while off"
    );
    app.world_mut()
        .get_mut::<DirectionalLight>(sun)
        .unwrap()
        .shadow_maps_enabled = true;
    app.update();
    let eased = maps_of(&app, sun, view);

    let (mut fresh, view, sun, _) = sun_app(true, TO_THE_SIDE);
    fresh.update();
    assert_ne!(
        eased[0],
        maps_of(&fresh, sun, view)[0],
        "the near map eases from its bounds before the maps went off"
    );
}

/// 0x00453473 to 0x00453484: each start fits its own partition, which eases from its own last bounds. A still
/// caster leaves each map as its first frame made it, though the two maps' bounds differ.
#[test]
fn each_map_eases_from_its_own_last_bounds() {
    let (mut app, view, sun, _) = sun_app(true, ACROSS_THE_CUT);
    app.update();
    let first = maps_of(&app, sun, view);
    assert_eq!(first.len(), 2);
    assert_ne!(first[0], first[1], "the two maps' bounds differ");
    app.update();
    assert_eq!(maps_of(&app, sun, view), first);
}

#[test]
fn hidden_mesh_does_not_extend_its_figures_shadow_bounds() {
    use crate::world::level::hero::Player;

    let (mut app, view, sun, mesh) = sun_app(true, ACROSS_THE_CUT);
    let figure = app.world_mut().spawn(Player).id();
    app.world_mut().entity_mut(mesh).insert(ChildOf(figure));
    app.update();
    let first = maps_of(&app, sun, view);

    app.world_mut().spawn((
        ChildOf(figure),
        CastsShadow,
        GlobalTransform::from_translation(TO_THE_SIDE),
        Aabb {
            center: Vec3::ZERO.into(),
            half_extents: Vec3::splat(0.5).into(),
        },
        InheritedVisibility::HIDDEN,
    ));
    app.update();

    assert_eq!(maps_of(&app, sun, view), first);
}

#[test]
fn fadeout_object_excludes_caster_from_shadow_maps_and_restores_on_end() {
    let (mut app, view, sun, mesh) = sun_app(true, ACROSS_THE_CUT);
    app.add_systems(Update, (classify, sync_fadeout_casters).chain().before(fit));
    app.world_mut().entity_mut(mesh).insert(Mesh3d::default());
    app.update();
    assert!(app.world().get::<NotShadowCaster>(mesh).is_none());
    let active_maps = maps_of(&app, sun, view);

    // Adding FadeoutObject (attribute fadeoutobject, 0x10) suppresses shadow casting and cascade bounds.
    let faded_caster = app
        .world_mut()
        .spawn((
            Mesh3d::default(),
            CastsShadow,
            FadeoutObject,
            GlobalTransform::from_translation(TO_THE_SIDE),
            Aabb {
                center: Vec3::ZERO.into(),
                half_extents: Vec3::splat(0.5).into(),
            },
            InheritedVisibility::VISIBLE,
        ))
        .id();
    app.update();
    assert!(app.world().get::<NotShadowCaster>(faded_caster).is_some());
    assert_eq!(maps_of(&app, sun, view), active_maps);

    // Transitioning an already-sorted caster into FadeoutObject and back out toggles NotShadowCaster.
    app.world_mut().entity_mut(faded_caster).remove::<FadeoutObject>();
    app.update();
    assert!(app.world().get::<NotShadowCaster>(faded_caster).is_none());
    assert_ne!(maps_of(&app, sun, view), active_maps);

    app.world_mut().entity_mut(faded_caster).insert(FadeoutObject);
    app.update();
    assert!(app.world().get::<NotShadowCaster>(faded_caster).is_some());
}

/// `Partition::SetUmbraCameraParameters` (0x00451790): the light's camera sees a square image, the map's size (the
/// descriptor's +4) a side both ways (pushed twice, 0x004517AB and 0x004517AC). So one texel is the same either
/// way: the box's longer side over the map's size, whether the box is wide or tall, 512 at levels 1 and 2 and 1024
/// at 3.
#[test]
fn the_light_cameras_image_is_square_at_the_maps_size() {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let wide = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0), true);
    let tall = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 4.0, 1.0), true);
    for (level, side) in [(1, 512), (2, 512), (3, 1024)] {
        let mut maps = ShadowMaps::default();
        maps.set_graphics_detail_level(level);
        let size = maps.maps().expect("maps at a level above 0").size;
        assert_eq!(size, side, "level {level}");
        for casters in [&wide, &tall] {
            let c = cascade_of(&axes, Mat4::IDENTITY, casters, size as f32);
            assert_eq!(c.texel_size, 4.0 / side as f32, "level {level}");
        }
    }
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

    // An angled room shadow vector in game axes (Z-up) maps to Bevy axes via bevy_space.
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
fn static_receiver_uses_active_shadow_light_direction_when_room_sun_is_black() {
    let to_light = crate::render::shader_fn_body(include_str!("../shaders/dao_shadow.wesl"), "sun_shadow_to_light");
    assert!(
        to_light.contains("(lights.directional_lights[0].flags & 1u) == 0u"),
        "sun_shadow_to_light must return zero when directional shadows are disabled"
    );
    assert!(
        to_light.contains("lights.directional_lights[0].direction_to_light"),
        "sun_shadow_to_light must read the active directional shadow light's direction"
    );

    let static_frag = crate::render::shader_fn_body(include_str!("../shaders/dao_static.wesl"), "fragment");
    assert!(
        static_frag.contains("dot(n, sun_shadow_to_light())"),
        "dao_static.wesl must test shadow back-facing against sun_shadow_to_light() so room levels with black sunlight still receive dynamic shadows"
    );
    assert!(
        !static_frag.contains("dot(n, -material.sun_direction.xyz) * 10.0"),
        "dao_static.wesl must not gate dynamic shadows on material.sun_direction (which is zero on room levels)"
    );

    let terrain_frag = crate::render::shader_fn_body(include_str!("../shaders/dao_terrain.wesl"), "fragment");
    assert!(
        terrain_frag.contains("dot(n, sun_shadow_to_light())"),
        "dao_terrain.wesl should also read sun_shadow_to_light() for shadow back-facing"
    );
}
