use super::figures::{AMBIENT_W, fill_figures, light_figures};
use super::*;
use crate::render::frame_space::WORKING_GAMMA;
use crate::render::material::character::{DaoCharacter, DaoCharacterParams};
use crate::render::material::static_mesh::{
    DaoStatic, DaoStaticParams, DynamicLights, SceneLight, StaticInstance, StaticInstances,
};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::LevelLamp;
use crate::world::level::{LevelRoot, hero::Player};
use paragon_core::rendering::lights::manager::Flicker;
use paragon_core::rendering::material_instance::OBJECT_CHARACTER;
use paragon_core::rendering::scene_object::ObjectBounds;

fn lamp(x: f32) -> LevelLamp {
    LevelLamp {
        at: Vec3::new(x, 0.0, 0.0),
        colour: Vec3::splat(3.0),
        radius: 10.0,
        version: 0,
        is_static: true,
        room: None,
        flicker: Flicker::default(),
    }
}

/// A level of one figure lamp beside the origin, its root, and the frame's choice as `Renderer::DrawVisible`
/// (0x0045BDB0) runs it: no device, no window.
fn level() -> App {
    let mut app = App::new();
    app.add_plugins(TransformPlugin)
        .init_resource::<Time<crate::frame::Animation>>()
        .init_resource::<Time<Real>>()
        .init_resource::<Assets<DaoCharacter>>()
        .init_resource::<Assets<DaoStatic>>()
        .init_resource::<StaticInstances>()
        .init_resource::<DynamicLights>()
        .insert_resource(LevelLights::of_fills(vec![lamp(1.0)], 3))
        .add_systems(
            PostUpdate,
            (
                prepare_lights,
                light_figures.pipe(fill_figures).pipe(light_level_meshes),
            )
                .chain()
                .after(TransformSystems::Propagate),
        );
    app.world_mut().spawn((LevelRoot, Transform::default()));
    app
}

/// Fixture: a figure's material, its registers empty.
fn character() -> DaoCharacter {
    use crate::render::state::Draw;
    DaoCharacter {
        origin: None,
        params: DaoCharacterParams::default(),
        decal: default(),
        tint_mask: default(),
        normal_map: default(),
        specular_mask: default(),
        noise: default(),
        reflection: default(),
        emissive: default(),
        emotions_mask0: default(),
        emotions_mask1: default(),
        emotions_normal: default(),
        age_normal: default(),
        brow_stubble: default(),
        brow_stubble_normal: default(),
        gore: default(),
        remote_decal: default(),
        state: Draw::opaque(),
        order: 0.0,
        orders: default(),
        after_opaque: false,
    }
}

/// A figure with one mesh at the origin, in the camera's visible list or out of it.
fn figure(app: &mut App, seen: ViewVisibility) -> Entity {
    let material = app.world_mut().resource_mut::<Assets<DaoCharacter>>().add(character());
    app.world_mut()
        .spawn((
            Player,
            Transform::default(),
            PathMaterials::new(Vanilla::Character(material), None),
            seen,
        ))
        .id()
}

/// A mesh a camera draws, of a figure's material, under `parent`.
fn mesh_under(app: &mut App, parent: Entity) -> Entity {
    let material = app.world_mut().resource_mut::<Assets<DaoCharacter>>().add(character());
    app.world_mut()
        .spawn((
            Transform::default(),
            PathMaterials::new(Vanilla::Character(material), None),
            ViewVisibility::VISIBLE,
            ChildOf(parent),
        ))
        .id()
}

/// An Object of a figure under `parent`: a box two high about its feet, tracking no node.
fn object_under(app: &mut App, parent: Entity) -> Entity {
    let bounds = ObjectBounds {
        flags: OBJECT_CHARACTER,
        ..ObjectBounds::instantiate([[-0.5, -0.5, 0.0, 1.0], [0.5, 0.5, 2.0, 1.0]], [])
    };
    app.world_mut()
        .spawn((
            FigureObject { bounds, root: None },
            Transform::default(),
            ChildOf(parent),
        ))
        .id()
}

fn frame(app: &mut App, seconds: f32) {
    let step = std::time::Duration::from_secs_f32(seconds);
    app.world_mut()
        .resource_mut::<Time<crate::frame::Animation>>()
        .advance_by(step);
    app.world_mut().resource_mut::<Time<Real>>().advance_by(step);
    app.update();
}

#[test]
fn point_light_scales_in_authored_space_and_preserves_alpha() {
    let base = Vec4::new(0.5, 0.25, 2.0, 0.75);
    let half = light_colour(base, 0.5);
    let expected_half = Vec4::new(0.25, 0.125, 1.0, 0.75);
    assert!(half.abs_diff_eq(expected_half, 1e-6), "{half:?} != {expected_half:?}");

    let doubled = light_colour(Vec4::new(0.5, 0.5, 0.5, 1.0), 2.0);
    assert!(
        (doubled.x - 1.0).abs() < 1e-6,
        "authored 0.5 at intensity 2.0 equals authored 1.0: {doubled:?}"
    );
}

/// LightState::Fill (0x0046B504) scales the authored sun by the shaded share.
#[test]
fn a_shaded_subset_scales_the_sun_on_the_drawn_figure() {
    use paragon_core::rendering::lights::node::RoomLights;
    use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

    let mut app = level();
    let mut lights = LevelLights::of_fills(Vec::new(), 3);
    lights.scene.manager.set_layout(
        SceneLayout::Terrain(LayoutSun {
            direction: Vec3::NEG_Z.core(),
            level_colour: [1.0; 4],
            figure_colour: [0.5, 0.25, 2.0, 0.75],
            occludable: true,
        }),
        RoomLights::default(),
        vec![Vec::new()],
    );
    app.insert_resource(lights);
    let actor = figure(&mut app, ViewVisibility::VISIBLE);
    app.world_mut().entity_mut(actor).insert(HeldSubset(0));
    frame(&mut app, 0.0);

    assert_eq!(app.world().get::<FigureLit>(actor).unwrap().sun_share, 0.1);
    let colour = character_params(&app, actor).sun_color;
    // Authored (0.05, 0.025, 0.2), with alpha untouched.
    let expected = Vec4::new(0.05, 0.025, 0.2, 0.75);
    assert!(colour.abs_diff_eq(expected, 1e-6), "{colour:?}");
}

/// `DrawVisible` (0x0045BDB0, 0x0045BE65): only a figure a camera draws is chosen for, in the very frame it comes
/// into view (its first choice at once, in full); one out of view keeps what it held, its fades not run.
#[test]
fn a_figure_is_chosen_only_while_a_camera_draws_it() {
    let mut app = level();
    let seen = figure(&mut app, ViewVisibility::VISIBLE);
    let never = figure(&mut app, ViewVisibility::HIDDEN);
    frame(&mut app, 0.0);
    assert!(app.world().get::<FigureLit>(seen).is_some());
    assert!(app.world().get::<FigureLit>(never).is_none());
    *app.world_mut().get_mut::<ViewVisibility>(seen).unwrap() = ViewVisibility::HIDDEN;
    frame(&mut app, 0.1);
    assert_eq!(character_params(&app, seen).misc.z, 1.0, "out of view: as it was");
    *app.world_mut().get_mut::<ViewVisibility>(never).unwrap() = ViewVisibility::VISIBLE;
    frame(&mut app, 0.1);
    assert_eq!(character_params(&app, never).misc.z, 1.0, "lit the frame it is seen");
}

#[test]
fn figure_lighting_reuses_slots_across_serial_and_parallel_frames() {
    bevy::tasks::ComputeTaskPool::get_or_init(Default::default);
    let mut app = level();
    let actors: [Entity; 9] = std::array::from_fn(|_| figure(&mut app, ViewVisibility::VISIBLE));
    // Start with one body, run two uneven batches with the actors moving in and out of reach,
    // then leave only the last actor visible so it inherits the first actor's scratch slot.
    for (step, visible) in [0..1, 0..9, 0..9, 8..9].into_iter().enumerate() {
        for (i, actor) in actors.iter().copied().enumerate() {
            let seen = if visible.contains(&i) {
                ViewVisibility::VISIBLE
            } else {
                ViewVisibility::HIDDEN
            };
            *app.world_mut().get_mut::<ViewVisibility>(actor).unwrap() = seen;
            let x = if (i + step).is_multiple_of(2) { 0.0 } else { 20.0 };
            app.world_mut().get_mut::<Transform>(actor).unwrap().translation.x = x;
        }
        frame(&mut app, 0.0);
        for i in visible {
            let actor = actors[i];
            let count = if (i + step).is_multiple_of(2) { 1.0 } else { 0.0 };
            assert_eq!(character_params(&app, actor).misc.z, count, "frame {step}, actor {i}");
            assert!(app.world().get::<FigureLit>(actor).is_some());
        }
    }
}

/// `ObjectBlueprint::Instantiate` (0x00568590), `BoundsOf` (0x00462520): each Object of a figure (its body, a
/// weapon it holds) shall have one light state, chosen once for all its meshes, and the figure none of its own.
#[test]
fn each_object_of_a_figure_has_one_light_state() {
    let mut app = level();
    let figure = app
        .world_mut()
        .spawn((Player, Transform::default(), GlobalTransform::default()))
        .id();
    let body = object_under(&mut app, figure);
    let head = mesh_under(&mut app, body);
    mesh_under(&mut app, head);
    let weapon = object_under(&mut app, head);
    mesh_under(&mut app, weapon);
    frame(&mut app, 0.0);
    for object in [body, weapon] {
        assert!(app.world().get::<FigureLit>(object).is_some(), "{object:?}");
    }
    assert!(app.world().get::<FigureLit>(figure).is_none());
    assert!(
        app.world().get::<FigureLit>(head).is_none(),
        "a mesh is lit by its Object's state"
    );
}

#[test]
fn scaled_body_uses_its_rebuilt_sphere_while_its_weapon_keeps_its_own_scale() {
    use crate::creature::figure::FigureOf;

    let mut app = level();
    let edge = LevelLamp {
        at: Vec3::Z * 5.0,
        radius: 0.5,
        ..lamp(0.0)
    };
    let expected = edge.at.extend(edge.radius);
    app.insert_resource(LevelLights::of_lamps_and_probes(
        Vec::new(),
        vec![edge],
        [(Vec3::Z, [0.25; 48]), (Vec3::Z * 4.0, [0.5; 48])],
        3,
    ));
    let figure = app.world_mut().spawn((Player, Transform::default())).id();
    let body = object_under(&mut app, figure);
    app.world_mut().entity_mut(body).insert(FigureOf(figure));
    let weapon = object_under(&mut app, body);
    let body_mesh = mesh_under(&mut app, body);
    let weapon_mesh = mesh_under(&mut app, weapon);

    frame(&mut app, 0.0);
    assert_eq!(character_params(&app, body_mesh).misc.z, 0.0);
    assert_eq!(character_params(&app, body_mesh).irradiance[0], Vec4::splat(0.25));
    app.world_mut().get_mut::<Transform>(figure).unwrap().scale = Vec3::splat(2.0);
    frame(&mut app, 0.0);

    assert_eq!(character_params(&app, body_mesh).light_position_reach[0], expected);
    assert_eq!(character_params(&app, weapon_mesh).misc.z, 0.0);
    frame(&mut app, 1.0);
    assert_eq!(character_params(&app, body_mesh).irradiance[0], Vec4::splat(0.5));
    assert_eq!(character_params(&app, weapon_mesh).irradiance[0], Vec4::splat(0.25));

    app.world_mut().get_mut::<Transform>(figure).unwrap().scale = Vec3::splat(-2.0);
    frame(&mut app, 0.0);
    assert_eq!(character_params(&app, body_mesh).light_position_reach[0], expected);

    app.world_mut().get_mut::<Transform>(figure).unwrap().scale = Vec3::ZERO;
    frame(&mut app, 0.0);
    assert_eq!(character_params(&app, body_mesh).misc.z, 0.0);
}

#[test]
fn a_visible_static_mesh_uses_its_character_owners_lamps_and_probe() {
    let mut app = level();
    let cube = bevy::asset::uuid_handle!("3fd133a2-ced1-4035-b6db-c73b184c96f5");
    let level_dynamic = LevelLamp {
        is_static: false,
        ..lamp(3.0)
    };
    let figure_dynamic = LevelLamp {
        is_static: false,
        ..lamp(2.0)
    };
    let mut lights = LevelLights::of_lamps_and_probes(
        vec![level_dynamic],
        vec![lamp(1.0), figure_dynamic],
        [(Vec3::Z, [0.25; 48])],
        3,
    );
    lights.probe_cubes = vec![cube.clone()];
    app.insert_resource(lights);
    let figure = app.world_mut().spawn((Player, Transform::default())).id();
    let body = object_under(&mut app, figure);
    let character = mesh_under(&mut app, body);
    *app.world_mut().get_mut::<ViewVisibility>(character).unwrap() = ViewVisibility::HIDDEN;
    let static_only = object_under(&mut app, body);
    app.world_mut()
        .get_mut::<FigureObject>(static_only)
        .unwrap()
        .bounds
        .flags = 0;

    let mut draws = Vec::new();
    for owner in [body, body, static_only] {
        let material = app
            .world_mut()
            .resource_mut::<Assets<DaoStatic>>()
            .add(static_material());
        let tag = app.world_mut().resource_mut::<StaticInstances>().add_indexed(
            StaticInstance {
                lightmap_offset_scale: Vec4::new(0.25, 0.5, 0.125, 0.125),
                ..default()
            },
            [],
        );
        app.world_mut().spawn((
            PathMaterials::new(Vanilla::Static(material.clone()), Some(tag)),
            ViewVisibility::VISIBLE,
            ChildOf(owner),
        ));
        draws.push((material, tag));
    }
    frame(&mut app, 0.0);

    let params = character_params(&app, character);
    assert_eq!(params.misc.z, 2.0);
    assert_eq!(params.irradiance, [Vec4::splat(0.25); 12]);
    let points = app.world().resource::<DynamicLights>().lights();
    assert_eq!(
        points.len(),
        3,
        "one global dynamic lamp followed by one shared Object slice"
    );
    assert_eq!(
        points[1..].iter().map(|point| point.pos_reach).collect::<Vec<_>>(),
        params.light_position_reach[..2]
    );

    let materials = app.world().resource::<Assets<DaoStatic>>();
    let instances = app.world().resource::<StaticInstances>();
    for (handle, tag) in &draws[..2] {
        assert_eq!(materials.get(handle).unwrap().reflection, cube);
        let row = instances.row_bytes(*tag);
        let read = |bytes: &[u8]| u32::from_ne_bytes(bytes.try_into().unwrap());
        assert_eq!(read(&row[..4]), 0.25f32.to_bits(), "keep the lightmap transform");
        assert_eq!(read(&row[16..20]), 0.25f32.to_bits(), "bind the shared irradiance");
        let slice: [u32; 4] = std::array::from_fn(|i| read(&row[208 + i * 4..212 + i * 4]));
        assert_eq!(slice, [0, 2, 1, 1]);
    }
    let (handle, tag) = &draws[2];
    assert_eq!(materials.get(handle).unwrap().reflection, Handle::default());
    assert_eq!(instances.row_bytes(*tag)[208..224], [0; 16]);
    let one_bytes: [u8; 16] = [1.0f32; 4]
        .iter()
        .flat_map(|v| v.to_ne_bytes())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(instances.row_bytes(*tag)[224..240], one_bytes);
    assert!(app.world().get::<FigureLit>(static_only).is_none());
}

fn character_params(app: &App, entity: Entity) -> &DaoCharacterParams {
    let path = app.world().get::<PathMaterials>(entity).unwrap();
    let Vanilla::Character(handle) = &path.vanilla else {
        panic!("expected a character material");
    };
    &app.world()
        .resource::<Assets<DaoCharacter>>()
        .get(handle)
        .unwrap()
        .params
}

#[test]
fn visible_character_receives_all_reaching_figure_lights_and_clears_departed_lights() {
    use paragon_core::rendering::lights::manager::ListKind;

    let mut app = level();
    // Level-domain lamps (including exact twins of the figure lamps) must not be applied to figures.
    let level_lamps = vec![
        lamp(1.0),
        lamp(2.0),
        LevelLamp {
            is_static: false,
            ..lamp(6.0)
        },
    ];
    let mut fills: Vec<_> = (1..=8)
        .map(|x| LevelLamp {
            is_static: x <= 5,
            ..lamp(x as f32)
        })
        .collect();
    fills.push(lamp(20.0));
    app.insert_resource(LevelLights::of_lamps(level_lamps, fills, 3));
    let entity = figure(&mut app, ViewVisibility::VISIBLE);

    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    assert_eq!(params.misc.z, 8.0);
    assert_eq!(params.extra_lights.len(), 4);
    let capacity = params.extra_lights.capacity();
    let figure_dynamic = {
        let lights = app.world().resource::<LevelLights>();
        lights.scene.manager.list(ListKind::FigureDynamic).to_vec()
    };
    {
        let mut lights = app.world_mut().resource_mut::<LevelLights>();
        let manager = &mut lights.scene.manager;
        manager.light_mut(figure_dynamic[0]).unwrap().shown = false;
        manager
            .light_mut(figure_dynamic[1])
            .unwrap()
            .point_mut()
            .unwrap()
            .intensity = 0.5;
        manager.remove_model(&figure_dynamic[2..]);
    }
    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    assert_eq!(params.misc.z, 6.0);
    assert_eq!(params.extra_lights.capacity(), capacity);
    let positions: Vec<_> = params
        .light_position_reach
        .iter()
        .map(|p| p.x)
        .chain(params.extra_lights.iter().map(|light| light.pos_reach.x))
        .collect();
    assert_eq!(positions, [1.0, 2.0, 3.0, 4.0, 5.0, 7.0]);
    assert_eq!(
        params.extra_lights.last().unwrap().color,
        figure_light_colour(Vec3::splat(3.0), 0.5, FigureLightRole::LinearExtra),
    );
}

/// `LightState::Fill` (0x0046B260): the held static light's place and reach (the radius) and its colour times its
/// weight go into the figure's material; the registers past it are zero; with no probe, zero irradiance and the
/// black cube; the ambient's w is 1.
#[test]
fn a_figures_registers_go_into_its_material() {
    let mut app = level();
    let seen = figure(&mut app, ViewVisibility::VISIBLE);
    frame(&mut app, 0.0);
    let Some(PathMaterials {
        vanilla: Vanilla::Character(handle),
        ..
    }) = app.world().get::<PathMaterials>(seen)
    else {
        panic!("a figure's material")
    };
    let material = app.world().resource::<Assets<DaoCharacter>>().get(handle).unwrap();
    let params = &material.params;
    assert_eq!(params.light_position_reach[0], Vec4::new(1.0, 0.0, 0.0, 10.0));
    assert_eq!(
        params.light_color[0],
        figure_light_colour(Vec3::splat(3.0), 1.0, FigureLightRole::BaseAuthored),
    );
    assert_eq!(params.light_position_reach[1], Vec4::ZERO);
    assert!(params.irradiance.iter().all(|row| *row == Vec4::ZERO));
    assert_eq!(params.ambient.w, AMBIENT_W);
    assert_eq!(material.reflection, app.world().resource::<LevelLights>().black_cube);
}

#[test]
fn canopy_shades_irradiance_and_far_field_fill_while_preserving_local_fire() {
    use crate::render::render_path::{AreaLook, PathCamera};
    use crate::render::trees::{TreeCanopies, TreeCanopy};
    use paragon_core::rendering::lights::manager::Flicker;

    let mut app = level();
    let seen = figure(&mut app, ViewVisibility::VISIBLE);
    // Denerim's char_6 is a static 1100 m _lc fill; nearby campfire is a flickering LevelStatic flame.
    let colour = Vec3::new(0.2325, 0.300, 0.2325);
    let fill = LevelLamp {
        colour,
        radius: 1100.0,
        ..lamp(100.0)
    };
    let campfire = LevelLamp {
        at: Vec3::new(1.5, 0.0, 1.0),
        colour: Vec3::new(2.0, 0.8, 0.25),
        radius: 10.0,
        flicker: Flicker {
            variation: 0.15,
            period: 0.4,
            period_delta: 0.1,
        },
        ..lamp(10.0)
    };
    let mut raw = [0.0; 48];
    for channel in raw.as_chunks_mut::<16>().0 {
        channel[15] = 0.2;
    }
    app.init_resource::<DynamicProbeGrid>()
        .insert_resource(AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::NEG_Z, Vec3::ONE)),
            ..default()
        })
        .insert_resource(LevelLights::of_lamps_and_probes(
            vec![campfire],
            vec![fill],
            [(Vec3::ZERO, raw)],
            3,
        ))
        .insert_resource(TreeCanopies::default())
        .add_systems(Update, probe_grid::update_probe_grid);
    app.world_mut().spawn((PathCamera, GlobalTransform::IDENTITY));
    frame(&mut app, 0.0);
    let open = character_params(&app, seen);
    let expected = figure_light_colour(colour, 1.0, FigureLightRole::BaseAuthored);
    assert_eq!(open.light_color[0], expected);
    assert_eq!(probe_grid::eval_sh_matrix(&open.irradiance, Vec3::Z), Vec3::splat(0.2));
    // Practical flickering LevelStatic fire reaches the character as LinearExtra (`w == 1.0`).
    assert_eq!(open.light_position_reach[1].w, 10.0);
    assert_eq!(open.light_color[1].w, 1.0);
    assert!(open.light_color[1].x > 1.0);

    app.insert_resource(TreeCanopies::new(vec![TreeCanopy {
        center: Vec3::Z * 5.0,
        inv_radii: Vec3::splat(0.25),
        radius_xy: 4.0,
    }]));
    // Advance enough time for FigureLit::canopy_sun fade to settle under the canopy.
    frame(&mut app, 1.0);
    let shaded = character_params(&app, seen);
    assert!(probe_grid::eval_sh_matrix(&shaded.irradiance, Vec3::Z).max_element() < 0.2);
    assert_eq!(shaded.light_position_reach[0].w, 1100.0);
    // Far-field _lc fill is attenuated in directional tree shadow, while keeping directional readability.
    assert!(shaded.light_color[0].x < expected.x * 0.7);
    assert!(shaded.light_color[0].x > expected.x * 0.2);
    // Local practical fire light is NOT dimmed by tree shadow (stays bright despite flicker).
    assert_eq!(shaded.light_position_reach[1].w, 10.0);
    assert!(shaded.light_color[1].x > 1.0);
}

#[test]
fn unchanged_figure_lighting_leaves_the_material_store_clean() {
    let mut app = level();
    figure(&mut app, ViewVisibility::VISIBLE);
    frame(&mut app, 0.0);
    let changed = app.world().resource_ref::<Assets<DaoCharacter>>().last_changed();

    frame(&mut app, 0.0);

    assert_eq!(
        app.world().resource_ref::<Assets<DaoCharacter>>().last_changed(),
        changed
    );
}

fn static_material() -> DaoStatic {
    use crate::render::state::Draw;
    DaoStatic {
        origin: None,
        params: DaoStaticParams::default(),
        instances: default(),
        decal: default(),
        lightmap: default(),
        normal_map: default(),
        specular_mask: default(),
        emissive_mask: default(),
        reflection: default(),
        relief_map: default(),
        pbr_mask: default(),
        state: Draw::opaque(),
        order: 0.0,
        orders: default(),
    }
}

#[test]
fn level_dynamic_lights_collect_only_level_domain_without_mutating_materials() {
    use paragon_core::rendering::lights::manager::{ListKind, NewLight};
    use paragon_core::rendering::lights::node::{Domain, LightKind, PointLight, SceneLight as CoreLight};

    let mut app = App::new();
    let level_dynamic = LevelLamp {
        is_static: false,
        ..lamp(1.0)
    };
    let mut level_lights = LevelLights::of_lamps(vec![level_dynamic], Vec::new(), 3);
    // A `FigureDynamic` light must NOT be collected into global level `DynamicLights` so
    // dual-domain VFX lights (which author both `*_l` and `*_c`) do not double-light terrain/meshes.
    level_lights.scene.manager.add_model([NewLight {
        light: CoreLight {
            id: 0,
            domain: Domain::Figures,
            kind: LightKind::Point(PointLight {
                colour: [0.5, 1.0, 2.0, 1.0],
                radius: 6.0,
                intensity: 1.0,
                flicker: 1.0,
                version: 0,
                is_static: false,
            }),
            place: Vec3::new(-2.0, 1.5, 3.0).core(),
            room: None,
            priority: false,
            occludable: false,
            tint: paragon_core::rendering::lights::node::NO_TINT,
            shown: true,
        },
        flicker: Flicker::default(),
    }]);
    app.init_resource::<Time<crate::frame::Animation>>()
        .init_resource::<Time<Real>>()
        .init_resource::<Assets<DaoStatic>>()
        .init_resource::<DynamicLights>()
        .insert_resource(level_lights)
        .add_systems(Update, (prepare_lights, Vec::new.pipe(light_level_meshes)).chain());
    app.world_mut().spawn((LevelRoot, GlobalTransform::default()));

    let shared = app
        .world_mut()
        .resource_mut::<Assets<DaoStatic>>()
        .add(static_material());
    let mesh = app.world_mut().spawn(MeshMaterial3d(shared.clone())).id();
    let materials_tick = app.world().resource_ref::<Assets<DaoStatic>>().last_changed();

    frame(&mut app, 0.0);
    assert_eq!(app.world().resource::<Assets<DaoStatic>>().len(), 1);
    assert_eq!(
        app.world().resource_ref::<Assets<DaoStatic>>().last_changed(),
        materials_tick,
        "dynamic lighting must not add or mutate DaoStatic assets",
    );
    assert_eq!(
        app.world().get::<MeshMaterial3d<DaoStatic>>(mesh).unwrap().0,
        shared,
        "dynamic lighting must keep the shared DaoStatic handle intact",
    );
    assert_eq!(
        app.world().resource::<DynamicLights>().lights(),
        &[SceneLight {
            pos_reach: Vec4::new(1.0, 0.0, 0.0, 10.0),
            color: Vec3::splat(3.0).extend(0.0),
        }],
    );

    let level_id = app
        .world()
        .resource::<LevelLights>()
        .scene
        .manager
        .list(ListKind::LevelDynamic)[0];
    {
        let manager = &mut app.world_mut().resource_mut::<LevelLights>().scene.manager;
        manager.light_mut(level_id).unwrap().shown = false;
    }
    frame(&mut app, 0.0);
    assert!(
        app.world().resource::<DynamicLights>().lights().is_empty(),
        "hiding level dynamic lights clears the shared DynamicLights buffer",
    );
    assert_eq!(app.world().resource::<Assets<DaoStatic>>().len(), 1);
}

#[test]
fn post_update_asset_mutating_sets_schedule_without_cycles() {
    use bevy::camera::visibility::VisibilityPlugin;

    let mut app = App::new();
    app.add_plugins((
        AssetPlugin::default(),
        VisibilityPlugin,
        crate::camera::GameCameraPlugin,
        crate::render::trees::TreesPlugin,
        crate::render::vfx::VfxPlugin,
        SceneLightsPlugin,
    ));
    app.world_mut().schedule_scope(PostUpdate, |world, schedule| {
        schedule
            .initialize(world)
            .expect("PostUpdate schedule must initialize cleanly without cycles");
    });
}

#[test]
fn soft_compress_authored_is_identity_c1_monotonic_hue_preserving_and_bounded() {
    for &(knee, ceiling) in &[
        (FIGURE_BASE_KNEE, FIGURE_BASE_CEILING),
        (FIGURE_EXTRA_KNEE, FIGURE_EXTRA_CEILING),
    ] {
        // Exact bit-for-bit identity at and below knee, including signed darkening lights.
        for rgb in [
            Vec3::ZERO,
            Vec3::new(0.25, 0.5, 0.75),
            Vec3::new(knee, knee * 0.5, -knee * 0.25),
            Vec3::new(-knee, -0.2, 0.4),
        ] {
            let out = soft_compress_authored(rgb, knee, ceiling);
            assert_eq!(out.to_array().map(f32::to_bits), rgb.to_array().map(f32::to_bits));
        }

        // C¹ continuity across knee: left and right slopes both equal 1.0.
        let eps = 1e-4_f32;
        let at_knee = soft_compress_authored(Vec3::new(knee, 0.0, 0.0), knee, ceiling).x;
        let above = soft_compress_authored(Vec3::new(knee + eps, 0.0, 0.0), knee, ceiling).x;
        let right_slope = (above - at_knee) / eps;
        assert!(
            (right_slope - 1.0).abs() < 1e-3,
            "slope at knee {knee}->{ceiling}: {right_slope}"
        );

        // Strictly monotonic, hue-preserving, sign-preserving, and bounded strictly < ceiling.
        let direction = Vec3::new(1.0, 0.375, 0.125);
        let mut prev_peak = 0.0_f32;
        for scale in [0.5, knee, knee + 0.2, 2.4, 10.8, 19.8, 1_000.0] {
            let input = direction * scale;
            let out = soft_compress_authored(input, knee, ceiling);
            let peak = out.abs().max_element();
            assert!(
                peak > prev_peak,
                "non-monotonic at scale {scale}: {peak} <= {prev_peak}"
            );
            assert!(peak < ceiling, "exceeded ceiling {ceiling} at scale {scale}: {peak}");
            assert!((out.y / out.x - 0.375).abs() < 1e-6);
            assert!((out.z / out.x - 0.125).abs() < 1e-6);
            assert_eq!(soft_compress_authored(-input, knee, ceiling), -out);
            prev_peak = peak;
        }
    }

    let sanitized = soft_compress_authored(Vec3::new(f32::NAN, f32::INFINITY, 0.5), 0.8, 1.2);
    assert_eq!(sanitized, Vec3::new(0.0, 0.0, 0.5));
}

#[test]
fn chroma_preserving_linear_keeps_exact_authored_firelight_hue() {
    assert_eq!(chroma_preserving_linear(Vec3::ZERO), Vec3::ZERO);
    let unit_fire = Vec3::new(1.0, 0.375, 0.125);
    assert_eq!(chroma_preserving_linear(unit_fire), unit_fire);

    for scale in [0.25_f32, 0.5, 1.12, -0.6] {
        let input = unit_fire * scale;
        let out = chroma_preserving_linear(input);
        let expected_peak = scale.abs().powf(WORKING_GAMMA).copysign(scale);
        assert!((out.x - expected_peak).abs() < 1e-6, "scale {scale}: {out:?}");
        assert!((out.y / out.x - 0.375).abs() < 1e-6);
        assert!((out.z / out.x - 0.125).abs() < 1e-6);
    }
}

#[test]
fn indoor_and_portrait_rigs_below_knee_remain_bit_for_bit_identical() {
    let mut app = level();
    let fills = vec![
        LevelLamp {
            colour: Vec3::new(1.25, 1.05, 0.85),
            ..lamp(2.0)
        },
        LevelLamp {
            colour: Vec3::new(0.35, 0.42, 0.55),
            ..lamp(-2.5)
        },
        LevelLamp {
            colour: Vec3::new(-0.30, -0.25, -0.20),
            ..lamp(3.0)
        },
    ];
    let expected: Vec<_> = fills.iter().map(|l| l.colour.extend(0.0)).collect();
    app.insert_resource(LevelLights::of_fills(fills, 3));
    let entity = figure(&mut app, ViewVisibility::VISIBLE);

    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    assert_eq!(params.misc.z, 3.0);
    for (slot, want) in expected.iter().enumerate() {
        assert_eq!(
            params.light_color[slot].to_array().map(f32::to_bits),
            want.to_array().map(f32::to_bits),
            "slot {slot} must be bit-for-bit identical"
        );
    }
}

#[test]
fn ostagar_campfire_and_flaming_daggers_split_linear_without_blowout_or_pink_shift() {
    let mut app = level();
    // 3 huge r=10,000 Ostagar moonlight playerlights (version 0 -> vanilla top-3 BaseAuthored)
    // + Duncan's campfire light_12320 (2.4, 0.9, 0.3) and ost000c bonfire light_13261 (19.8, 7.92, 2.2)
    //   at version 1 (rank 4+ FigureStatic -> LinearExtra)
    // + 2 Flaming Daggers (1.6, 0.6, 0.2) (FigureDynamic -> LinearExtra).
    let moon_key = Vec3::new(0.35, 0.42, 0.60);
    let moon_fill = Vec3::new(0.22, 0.28, 0.40);
    let moon_rim = Vec3::new(0.15, 0.18, 0.25);
    let campfire = Vec3::new(2.40, 0.90, 0.30);
    let extreme_bonfire = Vec3::new(19.80, 7.92, 2.20);
    let flaming_dagger = Vec3::new(1.60, 0.60, 0.20);

    let fills = vec![
        LevelLamp {
            at: Vec3::new(50.0, 0.0, 50.0),
            colour: moon_key,
            radius: 10_000.0,
            version: 0,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        },
        LevelLamp {
            at: Vec3::new(-50.0, 0.0, 50.0),
            colour: moon_fill,
            radius: 10_000.0,
            version: 0,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        },
        LevelLamp {
            at: Vec3::new(0.0, 50.0, 50.0),
            colour: moon_rim,
            radius: 10_000.0,
            version: 0,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        },
        LevelLamp {
            at: Vec3::new(2.0, 0.0, 0.0),
            colour: campfire,
            radius: 12.0,
            version: 1,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        },
        LevelLamp {
            at: Vec3::new(-2.0, 0.0, 0.0),
            colour: extreme_bonfire,
            radius: 15.0,
            version: 1,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        },
        LevelLamp {
            at: Vec3::new(0.5, 0.0, 0.0),
            colour: flaming_dagger,
            radius: 6.0,
            version: 0,
            is_static: false,
            room: None,
            flicker: Flicker::default(),
        },
        LevelLamp {
            at: Vec3::new(-0.5, 0.0, 0.0),
            colour: flaming_dagger,
            radius: 6.0,
            version: 0,
            is_static: false,
            room: None,
            flicker: Flicker::default(),
        },
    ];
    app.insert_resource(LevelLights::of_fills(fills, 3));
    let entity = figure(&mut app, ViewVisibility::VISIBLE);

    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    assert_eq!(params.misc.z, 7.0, "all 7 lights must still reach the character");

    // Top-3 playerlights stay base-authored (`w == 0.0`) with exact bit-for-bit authored colours.
    for (slot, authored) in [moon_key, moon_fill, moon_rim].iter().enumerate() {
        assert_eq!(params.light_color[slot], (*authored).extend(0.0));
    }

    // Rank 4+ campfire, extreme bonfire, and both Flaming Daggers are linear-extra (`w == 1.0`).
    let campfire_gpu = params.light_color[3];
    let bonfire_gpu = params.extra_lights[0].color;
    let dagger1_gpu = params.extra_lights[1].color;
    let dagger2_gpu = params.extra_lights[2].color;
    for extra in [campfire_gpu, bonfire_gpu, dagger1_gpu, dagger2_gpu] {
        assert_eq!(extra.w, 1.0);
    }
    assert!((campfire_gpu.y / campfire_gpu.x - 0.375).abs() < 1e-6);
    assert!((campfire_gpu.z / campfire_gpu.x - 0.125).abs() < 1e-6);
    assert!((bonfire_gpu.y / bonfire_gpu.x - 0.4).abs() < 1e-6);
    assert!((bonfire_gpu.z / bonfire_gpu.x - (2.2 / 19.8)).abs() < 1e-6);
    assert!(bonfire_gpu.x < FIGURE_EXTRA_CEILING.powf(WORKING_GAMMA));

    // Simulate dao_character.wesl split-linear shading at Duncan's campfire + 2 Flaming Daggers:
    // base moonlight stays in gamma-sum, extra fire + daggers add linearly in working HDR.
    let ambient_authored = Vec3::new(0.10, 0.12, 0.16);
    let diffuse_authored = 0.50 * params.light_color[0].truncate()
        + 0.35 * params.light_color[1].truncate()
        + 0.25 * params.light_color[2].truncate();
    let base_irradiance =
        crate::render::frame_space::srgb_to_linear_rgb((ambient_authored + diffuse_authored).max(Vec3::ZERO));
    let duncan_irradiance = base_irradiance
        + 0.35 * campfire_gpu.truncate()
        + 0.20 * dagger1_gpu.truncate()
        + 0.20 * dagger2_gpu.truncate();
    assert!(
        duncan_irradiance.x < 1.2,
        "Duncan campfire + 2 flaming daggers must not blow out: {duncan_irradiance:?}"
    );
    assert!(
        duncan_irradiance.x > duncan_irradiance.y && duncan_irradiance.y > duncan_irradiance.z,
        "must preserve warm golden-orange firelight (R > G > B, zero pink shift): {duncan_irradiance:?}"
    );

    // Even standing beside ost000c's 19.8 bonfire, linear irradiance stays bounded and warm.
    let ost000c_irradiance = base_irradiance + 0.50 * bonfire_gpu.truncate();
    assert!(
        ost000c_irradiance.x < 1.2,
        "ost000c 19.8 bonfire as rank 4+ must stay bounded: {ost000c_irradiance:?}"
    );
    assert!(
        ost000c_irradiance.x > ost000c_irradiance.y && ost000c_irradiance.y > ost000c_irradiance.z,
        "ost000c bonfire must preserve warm hue: {ost000c_irradiance:?}"
    );

    // When a 19.8 bonfire IS selected in the top-3 base slots, base shoulder tames it < 2.2 authored.
    let slot3_bonfire = figure_light_colour(extreme_bonfire, 1.0, FigureLightRole::BaseAuthored);
    assert_eq!(slot3_bonfire.w, 0.0);
    let slot3_authored = slot3_bonfire.truncate();
    assert!(
        slot3_authored.x < FIGURE_BASE_CEILING && slot3_authored.x > 2.0,
        "slot-3 extreme bonfire tamed into shoulder: {slot3_authored:?}"
    );
}

#[test]
fn figure_light_role_flip_updates_material_and_marks_character_lights_dirty() {
    use crate::render::material::character::CharacterLights;

    let mut app = level();
    app.init_resource::<CharacterLights>();
    // 4 static lamps: indices 0, 1, 2 are closer (top-3 BaseAuthored, w = 0.0);
    // index 3 is further (rank 4 LinearExtra, w = 1.0).
    let fills = vec![
        LevelLamp {
            colour: Vec3::splat(0.5),
            ..lamp(1.0)
        },
        LevelLamp {
            colour: Vec3::splat(0.5),
            ..lamp(2.0)
        },
        LevelLamp {
            colour: Vec3::splat(0.5),
            ..lamp(3.0)
        },
        LevelLamp {
            colour: Vec3::splat(0.5),
            ..lamp(4.0)
        },
    ];
    app.insert_resource(LevelLights::of_fills(fills, 3));
    let entity = figure(&mut app, ViewVisibility::VISIBLE);

    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    assert_eq!(params.light_color.map(|c| c.w), [0.0, 0.0, 0.0, 1.0]);

    // Move the figure to x = 4.0 so lamp at 4.0 enters top-3 and lamp at 1.0 drops to rank 4.
    app.world_mut().get_mut::<Transform>(entity).unwrap().translation.x = 4.0;
    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    assert_eq!(params.light_color.map(|c| c.w), [1.0, 0.0, 0.0, 0.0]);
}

/// `prepare_lights` advances light flicker on `Time<Animation>` (`Object::GetFrameDelta` 0x005502D0) and
/// `fill_figures` eases sun/probe fades on `Time<Real>` (`g_graphics->frameSeconds`), independent of `Time<Virtual>`.
#[test]
fn flicker_uses_animation_clock_and_figure_fades_use_real_clock() {
    use paragon_core::rendering::lights::choice::FADE_SECONDS;
    use paragon_core::rendering::lights::node::RoomLights;
    use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

    let mut app = level();
    app.init_resource::<Time>();
    // A lamp of the level, which `lamp_id` finds by its index.
    let mut lights = LevelLights::of_lamps(
        vec![LevelLamp {
            flicker: Flicker {
                variation: 0.5,
                period: 0.5,
                period_delta: 0.0,
            },
            ..lamp(1.0)
        }],
        Vec::new(),
        3,
    );
    lights.scene.manager.set_layout(
        SceneLayout::Terrain(LayoutSun {
            direction: Vec3::NEG_Z.core(),
            level_colour: [1.0; 4],
            figure_colour: [1.0; 4],
            occludable: true,
        }),
        RoomLights::default(),
        vec![Vec::new()],
    );
    app.insert_resource(lights);
    let actor = figure(&mut app, ViewVisibility::VISIBLE);
    frame(&mut app, 0.0);
    let initial_flicker = app
        .world()
        .resource::<LevelLights>()
        .scene
        .manager
        .light(app.world().resource::<LevelLights>().scene.lamp_id(0).expect("lamp"))
        .and_then(|l| l.point())
        .expect("point")
        .flicker;
    assert_eq!(app.world().get::<FigureLit>(actor).unwrap().sun_share, 1.0);

    // Move actor into a shaded subset; keep `Time<Virtual>` at 0 while advancing Animation & Real clocks by half a
    // fade's length, which leaves the sun's share part way.
    app.world_mut().entity_mut(actor).insert(HeldSubset(0));
    let step = std::time::Duration::from_secs_f32(FADE_SECONDS / 2.0);
    app.world_mut()
        .resource_mut::<Time<crate::frame::Animation>>()
        .advance_by(step);
    app.world_mut().resource_mut::<Time<Real>>().advance_by(step);
    app.update();

    let next_flicker = app
        .world()
        .resource::<LevelLights>()
        .scene
        .manager
        .light(app.world().resource::<LevelLights>().scene.lamp_id(0).expect("lamp"))
        .and_then(|l| l.point())
        .expect("point")
        .flicker;
    assert_ne!(next_flicker, initial_flicker, "flicker advances on Time<Animation>");
    let share = app.world().get::<FigureLit>(actor).unwrap().sun_share;
    assert!(
        share < 1.0 && share > 0.1,
        "sun fade eases on Time<Real> even with Time<Virtual> stopped: {share}"
    );
}

#[test]
fn low_detail_adds_ambient_floor_and_avoids_double_counting_promoted_sun() {
    let mut app = level();
    let fills = vec![
        LevelLamp {
            colour: Vec3::new(0.8, 0.2, 0.2),
            ..lamp(1.0)
        },
        LevelLamp {
            colour: Vec3::new(0.2, 0.8, 0.2),
            ..lamp(3.0)
        },
    ];
    app.insert_resource(LevelLights::of_fills(fills, 0));
    let entity = figure(&mut app, ViewVisibility::VISIBLE);

    frame(&mut app, 0.0);
    let params = character_params(&app, entity);
    let expected_ambient = Vec3::splat(0.2).extend(AMBIENT_W);
    assert!(
        params.ambient.abs_diff_eq(expected_ambient, 1e-5),
        "Low detail must apply 0.2 authored ambient floor: {:?}",
        params.ambient
    );
    assert_eq!(
        params.misc.z, 1.0,
        "2nd-ranked FigureStatic promoted to directional sun must not also appear in point lights"
    );
    assert!(
        params.sun_color.truncate().abs_diff_eq(Vec3::new(0.2, 0.8, 0.2), 1e-5),
        "2nd-ranked lamp must populate directional sun at detail 0"
    );
}

#[test]
fn fill_figures_lights_crust_static_and_chunky_dd_meshes_under_figure() {
    use crate::render::material::effects::{DaoVfxMesh, DaoVfxMeshParams};
    use crate::render::vfx::start::ChunkyDistortionMesh;

    let mut app = level();
    app.init_resource::<Assets<DaoVfxMesh>>()
        .init_resource::<Assets<Image>>();
    let probe_cube = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
    app.world_mut().resource_mut::<LevelLights>().black_cube = probe_cube.clone();

    let static_mat = app
        .world_mut()
        .resource_mut::<Assets<DaoStatic>>()
        .add(static_material());
    let chunky_mat = app.world_mut().resource_mut::<Assets<DaoVfxMesh>>().add(DaoVfxMesh {
        params: DaoVfxMeshParams {
            family: Vec4::Y * DaoVfxMesh::FAMILY_CHUNKY_DD,
            ambient: Vec4::new(0.2, 0.25, 0.3, 1.0),
            external_colour: Vec4::new(0.3, 0.3, 0.3, 0.5),
            ..DaoVfxMeshParams::default()
        },
        ..DaoVfxMesh::default()
    });
    let tag = app
        .world_mut()
        .resource_mut::<StaticInstances>()
        .add_indexed(StaticInstance::default(), std::iter::empty());

    let player = app.world_mut().spawn((Player, Transform::default())).id();
    let body = object_under(&mut app, player);
    app.world_mut().spawn((
        PathMaterials::new(Vanilla::Static(static_mat.clone()), Some(tag)),
        MeshMaterial3d(static_mat.clone()),
        ViewVisibility::VISIBLE,
        Transform::default(),
        ChildOf(body),
    ));
    app.world_mut().spawn((
        ChunkyDistortionMesh,
        MeshMaterial3d(chunky_mat.clone()),
        ViewVisibility::VISIBLE,
        Transform::default(),
        ChildOf(body),
    ));

    frame(&mut app, 0.0);

    let static_after = app.world().resource::<Assets<DaoStatic>>().get(&static_mat).unwrap();
    assert_eq!(static_after.reflection, probe_cube);
    assert!(
        !app.world().resource::<DynamicLights>().lights().is_empty(),
        "tagged crust Vanilla::Static mesh must receive figure point lights in the moving-light slice"
    );

    let chunky_after = app.world().resource::<Assets<DaoVfxMesh>>().get(&chunky_mat).unwrap();
    assert_eq!(chunky_after.reflection, probe_cube);
    assert_eq!(chunky_after.params.light_pos_reach[0].w, 10.0);
    assert!(
        chunky_after.params.light_color[0].truncate().length() > 0.0,
        "VFXChunkyDD crust mesh must receive figure's top static point light"
    );
    // Area ambient and animated external_colour are preserved intact.
    assert_eq!(chunky_after.params.ambient, Vec4::new(0.2, 0.25, 0.3, 1.0));
    assert_eq!(chunky_after.params.external_colour, Vec4::new(0.3, 0.3, 0.3, 0.5));
}
