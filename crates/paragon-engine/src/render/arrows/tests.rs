use super::creature::Drawn;
use super::fired::{Fired, FiredFrame};
use super::lifecycle::{Gone, gone, stop_attached_effect, unstick_arrows};
use crate::scripting::rules;
use crate::world::level::{LevelRoot, drawing::DrawModel};
use bevy::prelude::*;
use paragon_core::game::combat::projectile_manager::StuckRemoval;

fn arrow(stuck_in: Option<u32>) -> Drawn {
    Drawn {
        landed: true,
        stuck_in,
        ..Drawn::new(1, 0, 1, 0, true)
    }
}

/// `ReleaseLookAtAndProjectiles` (0x00745D70): a command's end destroys the shooter's arrow held in the hand
/// (`RemoveProjectile` 0x00679B90 at 0x00745DB0), and its drawing goes with it; an arrow whose object stands is
/// kept, and one in flight whose object went with no arrival lands where it is.
#[test]
fn an_arrow_whose_object_went_is_let_go_from_the_hand_and_lands_in_flight() {
    /// Fixture: an object id the world does not hold.
    const GONE: u32 = 4_000;

    let held = |key: u32| Drawn::new(1, key, 1, 0, false);
    let mut world = paragon_core::world::World::default();
    let standing = world.add(
        paragon_core::world::state::object::ObjectType::Projectile,
        "",
        "",
        paragon_core::scripting::value::OBJECT_INVALID,
        paragon_core::math::Vec3::ZERO,
    );
    world.insert_part(
        standing,
        paragon_core::game::effects::projectiles::Projectile::default(),
    );
    assert_eq!(gone(world.projectile(GONE), &held(GONE)), Some(Gone::Released));
    assert_eq!(gone(world.projectile(standing), &held(standing)), None);
    let flying = Drawn {
        flying: true,
        ..held(GONE)
    };
    assert_eq!(gone(world.projectile(GONE), &flying), Some(Gone::CutOff));
    let arrived = Drawn {
        landed: true,
        ..held(GONE)
    };
    assert_eq!(gone(world.projectile(GONE), &arrived), None);
}

/// Monster Ogre Hurl holds a visible rock between the load and fire marks at 1.10 s and 4.10 s.
/// GetCasterHoldNode (0x007E6DA0) selects RightSpawn's hook 2, distinct from the wrist's Prop01.
#[test]
fn ogre_hurl_holds_the_visible_rock_at_the_cast_hook() {
    use crate::creature::model_parts::{CrustHook, WeaponHolder};
    use crate::scripting::{install_data::InstallData, objects::spawn_drawing};
    use paragon_core::game::effects::projectiles::Projectile;
    use paragon_core::tables::abi_base;
    use paragon_core::world::state::object::ObjectType;

    const HURL: i32 = 90061;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let data = InstallData::new(&install, None);
    let kind = abi_base::projectile(&data, HURL);
    let caster_hook = abi_base::crust_id(&data, HURL);
    assert_eq!((kind, caster_hook), (5, 2));
    let ogre = paragon_formats::model::read(&install.read("cn_bdy_ogra_0.mmh").unwrap()).unwrap();
    let hand = ogre.nodes.iter().find(|n| n.name == "Prop01").unwrap();
    let hook = ogre.nodes.iter().find(|n| n.crust_hook == Some(2)).unwrap();
    assert_ne!(hook.parent, hand.parent);

    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install))
        .add_message::<super::ArrowSeen>()
        .add_systems(Update, super::draw_arrows);
    let ecs = app.world_mut();
    let world = paragon_core::world::World::install(ecs);
    let area = world.add(ObjectType::Area, "", "", world.module(), default());
    let owner = world.add(ObjectType::Creature, "ogre", "", area, default());
    let rock = world.add(ObjectType::Projectile, "", "", area, default());
    world.insert_part(
        rock,
        Projectile {
            owner,
            kind,
            caster_hook,
            ..default()
        },
    );
    let arrow = world.add(ObjectType::Projectile, "", "", area, default());
    world.insert_part(
        arrow,
        Projectile {
            owner,
            kind: 1,
            caster_hook: 0,
            ..default()
        },
    );
    let root = ecs.spawn((LevelRoot, Transform::IDENTITY)).id();
    let drawing = spawn_drawing(ecs, owner, (Transform::IDENTITY, ChildOf(root)));
    let prop = ecs.spawn((Name::new(hand.name.clone()), ChildOf(drawing))).id();
    // A held item can have a hook with the same number as its wielder.
    let weapon = ecs.spawn((WeaponHolder, ChildOf(prop))).id();
    ecs.spawn((CrustHook(2), ChildOf(weapon)));
    let cast = ecs
        .spawn((Name::new(hook.name.clone()), CrustHook(2), ChildOf(drawing)))
        .id();

    app.update();
    let ecs = app.world_mut();
    let mut held = ecs.query::<(&Drawn, &ChildOf, &Visibility)>();
    for (id, node) in [(rock, cast), (arrow, prop)] {
        let (_, parent, visibility) = held.iter(ecs).find(|(shot, ..)| shot.key == id).unwrap();
        assert_ne!(*visibility, Visibility::Hidden);
        assert_eq!(
            parent.parent(),
            node,
            "projectile {id} must be held where it will launch"
        );
    }
}

/// Fixture: a prj_base row and the model it names.
const ROW: i32 = 3;
const MODEL: &str = "prj_fixture";
/// Fixture: the crust effect the script asks for.
const CRUST: i32 = 1043;

/// `FireProjectile` (193, 0x00661C70) run as a script runs it: from `source` to `point`, with the crust `CRUST`, no
/// wide angle and no event target; the projectile's id.
fn fire(world: &mut paragon_core::world::World, source: Vec3, point: Vec3) -> u32 {
    use paragon_core::scripting::{
        machine::{Machine, Op, Script},
        value::Value,
    };
    // The compiler pushes the last argument first, a vector as its three floats, x first.
    let mut ops = vec![
        Op::Const(Value::Object(paragon_core::scripting::value::OBJECT_INVALID)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(CRUST)),
    ];
    for v in [point, source] {
        ops.extend(v.to_array().map(|f| Op::Const(Value::Float(f))));
    }
    ops.push(Op::Const(Value::Int(ROW)));
    ops.extend([
        Op::Action {
            command: paragon_core::scripting::commands::names::FIRE_PROJECTILE,
            args: 6,
        },
        Op::Retn,
    ]);
    let script = std::sync::Arc::new(Script::assemble("fire", ops));
    let mut machine = Machine::default();
    machine
        .run(&script, &mut paragon_core::scripting::delivery::functions(world))
        .expect("FireProjectile runs");
    match machine.stack().last() {
        Some(Value::Object(id)) => *id,
        other => panic!("FireProjectile answered {other:?}"),
    }
}

fn fired_test_frame(mut commands: Commands, mut frame: FiredFrame) {
    frame.draw(
        &mut commands,
        None,
        |row| (row == ROW).then(|| MODEL.to_owned()),
        |_| crate::render::vfx::Landed {
            timeout: 0.0,
            alpha_fade: false,
            t: 0.0,
            ceasing: None,
        },
    );
}

/// A script's projectile is drawn (issue #50: FireProjectile and FireHomingProjectile made it and landed it, and
/// nothing drew it): its prj_base model under the level's root at its source (`AttachToHoldNode` 0x007E6F70 with no
/// owner), its crust effect placed on it once its model is drawn (0x007E7062), and at its landing it is left to
/// `Landed` where it stopped, drawn once.
#[test]
fn a_projectile_a_script_fires_is_drawn_from_its_source_to_its_landing() {
    let mut world = paragon_core::world::World::default();
    let source = Vec3::new(1.0, 2.0, 0.5);
    let point = Vec3::new(6.0, 2.0, 0.5);
    let id = fire(&mut world, source, point);
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.add_systems(Update, fired_test_frame);
    let root = app.world_mut().spawn((LevelRoot, Transform::IDENTITY)).id();
    let drawn = |app: &mut App| -> Vec<Entity> {
        let mut q = app.world_mut().query_filtered::<Entity, With<Fired>>();
        q.iter(app.world()).collect()
    };
    app.update();
    let fired = drawn(&mut app);
    assert_eq!(fired.len(), 1, "one model drawn for the projectile");
    let e = app.world().entity(fired[0]);
    assert_eq!(e.get::<Fired>().map(|f| (f.id, f.row)), Some((id, ROW)));
    assert_eq!(e.get::<Transform>().map(|t| t.translation), Some(source));
    assert_eq!(e.get::<DrawModel>().map(|m| m.model.as_str()), Some(MODEL));
    assert_eq!(
        e.get::<crate::render::vfx::ModelEffect>().map(|m| m.0.as_str()),
        Some(MODEL)
    );
    assert_eq!(e.get::<ChildOf>().map(ChildOf::parent), Some(root));
    assert!(
        e.get::<crate::render::vfx::PlacedEffect>().is_none(),
        "the crust waits for the model"
    );
    app.update();
    let e = app.world().entity(fired[0]);
    assert_eq!(
        e.get::<crate::render::vfx::PlacedEffect>().map(|p| p.0),
        Some(i64::from(CRUST))
    );
    assert!(e.get::<crate::render::vfx::Landed>().is_none());
    let transform_change = e.get_change_ticks::<Transform>().unwrap().changed;
    let projectile_change = e.get_change_ticks::<Fired>().unwrap().changed;
    app.update();
    let e = app.world().entity(fired[0]);
    assert_eq!(e.get_change_ticks::<Transform>().unwrap().changed, transform_change);
    assert_eq!(e.get_change_ticks::<Fired>().unwrap().changed, projectile_change);
    // Core flies it: with no tables at hand it arrives on its first update, at its point, entering Removed phase so
    // impact handlers can query its location before the next update destroys it.
    {
        let w = paragon_core::world::World::from_ecs_mut(app.world_mut());
        paragon_core::game::effects::projectiles::update_projectile(
            &mut paragon_core::scripting::delivery::functions(w).game,
            &mut paragon_core::game::effects::projectiles::NoLevel,
            id,
        );
        assert!(
            w.projectile(id)
                .is_some_and(|p| p.phase == paragon_core::game::effects::projectiles::Phase::Removed),
            "enters Removed phase at its arrival"
        );
    }
    app.update();
    // The drawing stays where it was last seen, left to Landed, and no other is made.
    let e = app.world().entity(fired[0]);
    assert!(e.get::<crate::render::vfx::Landed>().is_some(), "left to Landed");
    {
        let w = paragon_core::world::World::from_ecs_mut(app.world_mut());
        paragon_core::game::effects::projectiles::update_projectile(
            &mut paragon_core::scripting::delivery::functions(w).game,
            &mut paragon_core::game::effects::projectiles::NoLevel,
            id,
        );
        assert!(w.get(id).is_none(), "destroyed on the next update");
    }
    app.update();
    assert_eq!(drawn(&mut app), fired);
}

/// `Arrive` (0x007E90B0) stops the effect placed on the projectile, not at once (`StopAttachedEffect` 0x007E6860 at
/// 0x007E90C7: `VfxManager::Remove` with 0), so it goes into its cessation as the projectile arrives; the model's
/// own effect plays on, as does the crust of an arrow still in flight and an effect on anything else.
#[test]
fn arrive_0x007e90b0_stops_the_effect_placed_on_the_projectile_and_not_its_models() {
    use crate::render::vfx::playing::VisualEffect;
    use paragon_core::rendering::visual_effect::clip::PhaseClip;
    use paragon_core::rendering::visual_effect::phases::Phase;
    let clip = || {
        Some(PhaseClip {
            length: 1.0,
            seconds: 1.0,
            channels: Vec::new(),
            events: Vec::new(),
            sampling: Default::default(),
        })
    };
    let phases = || [None, None, clip(), clip()];
    let landed = crate::render::vfx::Landed {
        timeout: 3.0,
        alpha_fade: false,
        t: 0.0,
        ceasing: None,
    };
    let mut app = App::new();
    app.add_systems(Update, stop_attached_effect);
    let arrived = app.world_mut().spawn((arrow(None), landed)).id();
    let flying = app
        .world_mut()
        .spawn(Drawn {
            landed: false,
            ..arrow(None)
        })
        .id();
    let crust = app.world_mut().spawn(VisualEffect::bare(phases(), arrived)).id();
    let model = app
        .world_mut()
        .spawn({
            let mut model = VisualEffect::bare(phases(), arrived);
            model.life = crate::render::vfx::playing::kept_life_of(&model.asset);
            model
        })
        .id();
    let in_flight = app.world_mut().spawn(VisualEffect::bare(phases(), flying)).id();
    app.update();
    let state = |app: &App, e: Entity| {
        let effect = app.world().get::<VisualEffect>(e).expect("the effect");
        (effect.life.phase(), effect.life.is_stopping())
    };
    assert_eq!(state(&app, crust), (Phase::Cessation, true));
    assert_eq!(state(&app, model), (Phase::Duration, false));
    assert_eq!(state(&app, in_flight), (Phase::Duration, false));
}

#[test]
fn an_appearance_change_removes_the_arrows_stuck_in_that_creature_only() {
    let mut app = App::new();
    let mut world = paragon_core::world::World::default();
    world.tell(StuckRemoval { target: 7 });
    rules::rules_into(app.world_mut(), world);
    app.add_message::<StuckRemoval>().add_systems(Update, unstick_arrows);
    let in_seven = app.world_mut().spawn(arrow(Some(7))).id();
    let in_eight = app.world_mut().spawn(arrow(Some(8))).id();
    let in_wall = app.world_mut().spawn(arrow(None)).id();
    app.update();
    assert!(app.world().get_entity(in_seven).is_err());
    assert!(app.world().get_entity(in_eight).is_ok() && app.world().get_entity(in_wall).is_ok());
    // The removal is taken once: an arrow stuck in the same creature later stays.
    let later_in_seven = app.world_mut().spawn(arrow(Some(7))).id();
    app.update();
    assert!(app.world().get_entity(later_in_seven).is_ok());
}

/// `CProjectile::UpdateFlying` (0x007E9170): `FromYawPitchRoll(ToAngle(dir), Elevation(dir), 0)` keeps zero roll
/// even when flying toward `-Y` and returns identity for a zero heading.
#[test]
fn along_uses_zero_roll_yaw_pitch_roll_and_handles_zero_heading() {
    assert_eq!(super::creature::along(Vec3::ZERO), Quat::IDENTITY);
    for heading in [
        Vec3::new(0.0, -0.8, 0.6),
        Vec3::new(-0.5, -0.7, -0.5),
        Vec3::new(1.0, 0.0, 0.2),
    ] {
        let rot = super::creature::along(heading);
        let dir = heading.normalize();
        assert!(
            (rot * Vec3::Y).distance(dir) < 1e-4,
            "local +Y must align with {heading:?}"
        );
        assert!(
            (rot * Vec3::Z).z > 0.0,
            "local +Z must remain upright without roll flip for {heading:?}"
        );
    }
}

/// A creature projectile that enters flight without a prior `Held` frame still places its crust effect once its
/// model entity exists (matching `FiredFrame::draw` and `AttachToHoldNode` 0x007E7062).
#[test]
fn flying_arrow_places_crust_without_a_prior_held_frame() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install))
        .add_message::<super::ArrowSeen>()
        .add_systems(Update, super::draw_arrows);
    paragon_core::world::World::install(app.world_mut());
    app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));

    let flying = super::ArrowSeen {
        shooter: 10,
        key: 20,
        row: 1,
        crust: CRUST,
        phase: super::ArrowPhase::Flying {
            at: Vec3::new(1.0, 2.0, 3.0),
            heading: Vec3::X,
        },
    };
    app.world_mut().write_message(flying);
    app.update();
    let entity = app
        .world_mut()
        .query_filtered::<Entity, With<Drawn>>()
        .single(app.world())
        .unwrap();
    assert!(app.world().get::<crate::render::vfx::PlacedEffect>(entity).is_none());

    app.world_mut().write_message(flying);
    app.update();
    assert_eq!(
        app.world().get::<crate::render::vfx::PlacedEffect>(entity).map(|p| p.0),
        Some(i64::from(CRUST))
    );
}

/// `arrow_trails` switches weapon trails on `Fired` projectiles (arrow traps / scripts) as well as creature arrows.
#[test]
fn arrow_trails_switches_trails_on_fired_projectiles() {
    use crate::render::trails::WeaponTrail;

    let mut app = App::new();
    app.add_systems(Update, super::lifecycle::arrow_trails);
    let make_trail = |world: &mut World, parent: Entity| {
        let node = paragon_assets::WeaponTrail {
            material: String::new(),
            duration: 0.3,
            segment_length: 0.5,
            use_variation_tint: false,
        };
        world.spawn((WeaponTrail::new(&node, parent), ChildOf(parent))).id()
    };
    let flying_fired = app
        .world_mut()
        .spawn(Fired {
            id: 1,
            row: 1,
            crust: 0,
            crust_placed: false,
            landed: false,
        })
        .id();
    let flying_trail = make_trail(app.world_mut(), flying_fired);

    let crusted_fired = app
        .world_mut()
        .spawn(Fired {
            id: 2,
            row: 1,
            crust: CRUST,
            crust_placed: true,
            landed: false,
        })
        .id();
    let crusted_trail = make_trail(app.world_mut(), crusted_fired);

    app.update();
    assert!(app.world().get::<WeaponTrail>(flying_trail).unwrap().drawn_now());
    assert!(!app.world().get::<WeaponTrail>(crusted_trail).unwrap().drawn_now());

    app.world_mut().get_mut::<Fired>(flying_fired).unwrap().landed = true;
    app.update();
    // Landing switches the trail off into its 1.0 s fade-out; advancing by 1.0 s completes the fade.
    app.world_mut().get_mut::<WeaponTrail>(flying_trail).unwrap().update(
        paragon_core::math::Vec3::ZERO,
        paragon_core::math::Vec3::Z,
        paragon_core::math::Quat::IDENTITY,
        1.0,
    );
    assert!(!app.world().get::<WeaponTrail>(flying_trail).unwrap().drawn_now());
}

/// `fade_arrows` fades `Vanilla::Static` (`Prop.mat` ballista bolts) as well as `Vanilla::Character`.
#[test]
fn fade_arrows_fades_static_ballista_bolts() {
    use crate::render::material::character::DaoCharacter;
    use crate::render::material::static_mesh::{DaoStatic, DaoStaticParams};
    use crate::render::render_path::{PathMaterials, Vanilla};
    use crate::render::state::{Draw, GroupOrders};

    let mut app = App::new();
    app.init_resource::<Assets<DaoStatic>>()
        .init_resource::<Assets<DaoCharacter>>()
        .add_systems(Update, super::lifecycle::fade_arrows);
    let original = app.world_mut().resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
        origin: None,
        params: DaoStaticParams {
            misc: Vec4::new(1.0, 0.0, 0.0, 0.0),
            ..default()
        },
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
        order: -26_000.0,
        orders: GroupOrders {
            base: -26_000.0,
            cutoff: -19_000.0,
            fadeout: -12_000.0,
            pre_emitter: -13_000.0,
            lod_fade: -8_000.0,
        },
    });
    let bolt = app
        .world_mut()
        .spawn((
            Fired {
                id: 7,
                row: 7,
                crust: 0,
                crust_placed: false,
                landed: true,
            },
            crate::render::vfx::Landed {
                timeout: 0.0,
                alpha_fade: true,
                t: 0.5,
                ceasing: Some(1.0),
            },
        ))
        .id();
    let mesh = app
        .world_mut()
        .spawn((
            PathMaterials::new(Vanilla::Static(original.clone()), None),
            ChildOf(bolt),
        ))
        .id();

    app.update();
    let Vanilla::Static(faded) = &app.world().get::<PathMaterials>(mesh).unwrap().vanilla else {
        panic!("expected static material");
    };
    assert_ne!(faded, &original);
    let mat = app.world().resource::<Assets<DaoStatic>>().get(faded).unwrap();
    assert!((mat.params.misc.x - 0.5).abs() < 1e-5);
    assert!(mat.state.blend.is_some());
    assert_eq!(
        app.world()
            .resource::<Assets<DaoStatic>>()
            .get(&original)
            .unwrap()
            .params
            .misc
            .x,
        1.0
    );
}

/// `CProjectile::GetTargetHookNode` (0x007E6F00) searches the target creature's own hooks, skipping `WeaponHolder`.
#[test]
fn stuck_arrow_ignores_target_weapon_holder_hooks() {
    use crate::creature::model_parts::{CrustHook, WeaponHolder};
    use crate::scripting::objects::spawn_drawing;
    use paragon_core::world::state::object::ObjectType;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install))
        .add_message::<super::ArrowSeen>()
        .add_systems(Update, super::draw_arrows);

    // The target is an object of the rules' world: `GetTargetHookNode` finds it by its id (`GetObjectById`), and a
    // drawing of an id with no object draws nothing.
    let ecs = app.world_mut();
    let world = paragon_core::world::World::install(ecs);
    let area = world.add(ObjectType::Area, "", "", world.module(), default());
    let target_id = world.add(ObjectType::Creature, "target", "", area, default());
    let root = ecs
        .spawn((LevelRoot, Transform::IDENTITY, GlobalTransform::IDENTITY))
        .id();
    let target = spawn_drawing(
        ecs,
        target_id,
        (Transform::IDENTITY, GlobalTransform::IDENTITY, ChildOf(root)),
    );
    let weapon = ecs
        .spawn((
            WeaponHolder,
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
            ChildOf(target),
        ))
        .id();
    ecs.spawn((
        CrustHook(5),
        Transform::IDENTITY,
        GlobalTransform::IDENTITY,
        ChildOf(weapon),
    ));
    let body_hook = ecs
        .spawn((
            CrustHook(5),
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
            ChildOf(target),
        ))
        .id();

    ecs.write_message(super::ArrowSeen {
        shooter: 1,
        key: 99,
        row: 1,
        crust: 0,
        phase: super::ArrowPhase::Arrived {
            at: Vec3::ZERO,
            heading: Vec3::Y,
            target: Some(target_id),
            kept: true,
            hook: 5,
        },
    });
    app.update();
    let (_, parent) = app
        .world_mut()
        .query::<(&Drawn, &ChildOf)>()
        .single(app.world())
        .unwrap();
    assert_eq!(parent.parent(), body_hook);
}
