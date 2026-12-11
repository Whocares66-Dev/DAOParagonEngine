use super::figures::{AMBIENT_W, fill_figures, light_figures};
use super::*;
use crate::render::material::character::{DaoCharacter, DaoCharacterParams};
use crate::render::material::static_mesh::{
    DaoStatic, DaoStaticParams, DynamicLights, SceneLight, StaticInstance, StaticInstances,
};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::LevelLamp;
use crate::world::level::{LevelRoot, hero::Player};
use paragon_core::rendering::lights::manager::{Flicker, LightManager};
use paragon_core::rendering::lights::node::Body;
use paragon_core::rendering::lights::state::{LightState, Registers};
use paragon_core::rendering::material_instance::OBJECT_CHARACTER;
use paragon_core::rendering::scene_object::ObjectBounds;

/// Keep light choice and fades in DAO's space. Only the colours sent to the GPU need decoding.
fn draw_registers(state: &LightState, manager: &LightManager, base_sun: [f32; 4]) -> Registers {
    let mut registers = state.registers(|id| manager.light(id));
    let [dynamic, statics, ..] = state.held();
    for (held, draw) in [(dynamic, &mut registers.dynamic), (statics, &mut registers.statics)] {
        // Match the core register builder's filtering and multiplication order.
        let points = held.slots().iter().filter_map(|slot| {
            let node = manager.light(slot.light)?;
            let point = node.point()?;
            Some((node.colour(), point.flicker * point.intensity * slot.weight()))
        });
        for (lit, (base, factor)) in draw.iter_mut().zip(points) {
            lit.colour = light_colour(Vec4::from_array(base), factor).to_array();
        }
    }

    let base = Vec4::from_array(base_sun);
    // With a black layout sun, the low-detail fallback register may hold a lamp's unweighted colour.
    let colour = if base.truncate() == Vec3::ZERO {
        light_colour(Vec4::from_array(registers.sun.colour), 1.0)
    } else {
        light_colour(base, state.sun_share())
    };
    registers.sun.colour = colour.to_array();
    registers
}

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
        .init_resource::<Time>()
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
            PathMaterials {
                vanilla: Vanilla::Character(material),
                instance: None,
            },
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
            PathMaterials {
                vanilla: Vanilla::Character(material),
                instance: None,
            },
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
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(seconds));
    app.update();
}

#[test]
fn light_uniforms_preserve_signed_headroom() {
    let authored = Vec3::new(-2.0, -0.0, 2.0);
    let linear = uniform_rgb(authored);
    let two = 2.0_f32.powf(crate::render::frame_space::WORKING_GAMMA);
    assert!(linear.abs_diff_eq(Vec3::new(-two, 0.0, two), 1e-5));
    assert_eq!(linear.y.to_bits(), (-0.0_f32).to_bits());
}

#[test]
fn point_light_decodes_the_authored_scaled_register_and_preserves_alpha() {
    let base = Vec4::new(0.5, 0.25, 2.0, 0.75);
    let half = light_colour(base, 0.5);
    let expected_half = crate::render::frame_space::srgb_to_linear_rgb(base.truncate() * 0.5).extend(0.75);
    assert!(half.abs_diff_eq(expected_half, 1e-6), "{half:?} != {expected_half:?}");

    let doubled = light_colour(Vec4::new(0.5, 0.5, 0.5, 1.0), 2.0);
    assert!(
        (doubled.x - 1.0).abs() < 1e-6,
        "authored 0.5 at intensity 2.0 equals authored 1.0 (radiance 2^2.2x, not 2x): {doubled:?}"
    );
}

#[test]
fn figure_sun_share_multiplies_the_draw_space_colour() {
    use paragon_core::rendering::lights::node::RoomLights;
    use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

    let colour = [0.5, 0.25, 2.0, 0.75];
    let mut manager = LightManager::new(1);
    manager.set_layout(
        SceneLayout::Terrain(LayoutSun {
            direction: Vec3::NEG_Z.core(),
            level_colour: colour,
            figure_colour: colour,
            occludable: true,
        }),
        RoomLights::default(),
        vec![Vec::new()],
    );
    manager.prepare_frame(None);
    let mut state = LightState::default();
    let body = Body {
        centre: Vec3::ZERO.core(),
        radius: 0.0,
        room: None,
    };
    manager.choose_for_figure(&mut state, &body, Some(0), 0.0);
    assert_eq!(state.sun_share(), 0.1);
    let draw = draw_registers(&state, &manager, colour);
    let expected = light_colour(Vec4::from_array(colour), 0.1);
    assert_eq!(draw.sun.colour, expected.to_array());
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
            PathMaterials {
                vanilla: Vanilla::Static(material.clone()),
                instance: Some(tag),
            },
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
    assert_eq!(instances.row_bytes(*tag)[208..], [0; 16]);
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
    assert_eq!(params.dynamic_light, [Vec4::ZERO; 2]);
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
        light_colour(Vec3::splat(3.0).extend(1.0), 0.5),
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
    assert_eq!(params.light_color[0].truncate(), uniform_rgb(Vec3::splat(3.0)));
    assert_eq!(params.light_position_reach[1], Vec4::ZERO);
    assert!(params.irradiance.iter().all(|row| *row == Vec4::ZERO));
    assert_eq!(params.ambient.w, AMBIENT_W);
    assert_eq!(material.reflection, app.world().resource::<LevelLights>().black_cube);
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
    app.init_resource::<Time>()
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
            color: uniform_rgb(Vec3::splat(3.0)).extend(1.0),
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
