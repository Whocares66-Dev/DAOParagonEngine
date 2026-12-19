use super::{carry_out, clear_paths, hard_stops, setup_movement_paths};
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptTrace, performer::Performer};
use bevy::animation::graph::AnimationNodeIndex;
use bevy::prelude::*;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::state::movement_controller::{HardStopped, MovementPathSetUp, PathCleared};

use crate::scripting::world_pass::PassCreature;
use paragon_core::world::state::object::ObjectType;

/// How many of the creatures' bodies read as added, at each run of the check after the step.
#[derive(Resource, Default)]
struct AddedSeen(Vec<usize>);

/// Fixture: the node of a run cycle its walker holds, which no default walker has.
const RUN: usize = 7;

/// When a creature's command step runs at its turn, its body (its performer, player, clip set, walker and drawing)
/// shall be left on its drawing as the step left it, and no part of it shall read as added to a system after the
/// step.
#[test]
fn a_command_step_leaves_the_creatures_body_in_place_and_not_added() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
    let id = made.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), made);
    app.insert_resource(crate::world::level::Install(install))
        .init_resource::<Time>()
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<ScriptTrace>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .init_resource::<AddedSeen>()
        .add_message::<crate::audio::creature_sound::ProjectileSound>();
    let pause = AnimationNodeIndex::new(3);
    let performer = Performer::new(pause, Default::default());
    let walker = crate::world::level::Walker {
        run: Some(AnimationNodeIndex::new(RUN)),
        ..Default::default()
    };
    let creature = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (
            performer,
            AnimationPlayer::default(),
            ClipSet::default(),
            Transform::default(),
            walker,
        ),
    );
    app.insert_resource(PassCreature {
        id,
        entity: Some(creature),
        ..Default::default()
    });
    let check = |added: Query<
        (),
        Or<(
            Added<Performer>,
            Added<AnimationPlayer>,
            Added<ClipSet>,
            Added<Transform>,
            Added<crate::world::level::Walker>,
        )>,
    >,
                 mut seen: ResMut<AddedSeen>| seen.0.push(added.iter().count());
    app.add_systems(Update, (carry_out, check).chain());
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<AddedSeen>().0,
        [1, 0],
        "added at the spawn, not by the step"
    );
    let body = app.world().entity(creature);
    assert_eq!(body.get::<Performer>().unwrap().pause, pause);
    assert_eq!(
        body.get::<crate::world::level::Walker>().and_then(|w| w.run),
        Some(AnimationNodeIndex::new(RUN))
    );
}

/// When the rules clear a creature's movement path, stop its movement controller hard and set its path up in a
/// frame (`MovementPath::Clear` 0x00A62F30, `MovementController::HardStop` 0x00A63AF0,
/// `CCCreature::SetupMovementPath` 0x006A2A40, each told to the host), its walker shall have each done in that
/// frame's update, with the model level of the last set-up told.
#[test]
fn the_walkers_orders_are_carried_out_in_the_frame_they_are_told() {
    /// Fixture: the model levels of two set-ups told in one frame.
    const FIRST_LEVEL: i32 = 1;
    const LAST_LEVEL: i32 = 2;
    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
    let id = made.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), made);
    app.add_systems(Update, (clear_paths, hard_stops, setup_movement_paths).chain());
    let walker = crate::world::level::Walker {
        controller: MovementController {
            path: vec![CoreVec3::ZERO],
            running: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let creature = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (Performer::new(AnimationNodeIndex::new(0), Default::default()), walker),
    );
    {
        let w = crate::scripting::rules::rules_mut(app.world_mut());
        w.tell(PathCleared { creature: id });
        w.tell(HardStopped { creature: id });
        for level in [FIRST_LEVEL, LAST_LEVEL] {
            w.tell(MovementPathSetUp {
                creature: id,
                model_level: Some(level),
            });
        }
    }
    app.update();
    let walker = app.world().get::<crate::world::level::Walker>(creature).unwrap();
    assert!(walker.path.is_empty(), "its path cleared");
    assert!(!walker.running, "its controller stopped hard");
    assert_eq!(walker.model_lod, Some(LAST_LEVEL), "the last set-up's level");
}

#[test]
fn sync_step_facing_preserves_synchronous_script_facing_and_applies_controller_turn() {
    let mut world = paragon_core::world::World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), CoreVec3::ZERO);
    let north = CoreVec3::new(0.0, 1.0, 0.0);
    let east = CoreVec3::new(1.0, 0.0, 0.0);
    let west = CoreVec3::new(-1.0, 0.0, 0.0);
    let id = world.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
    world.move_place(id, None, Some(north));

    // Case 1: controller turned and no script touched Place -> Place receives controller orientation.
    let mut controller = MovementController {
        orientation: east,
        ..Default::default()
    };
    let mut changed = false;
    super::step::sync_step_facing(&mut world, id, Some(north), north, &mut controller, &mut changed);
    assert_eq!(world.place(id).unwrap().orientation, east);
    assert!(changed);

    // Case 2: controller turned to north, AND a synchronous script called SetFacing(west) during the step ->
    // Place keeps west (not clobbered by controller) and controller syncs to west.
    world.move_place(id, None, Some(west));
    controller.orientation = north;
    changed = false;
    super::step::sync_step_facing(&mut world, id, Some(east), east, &mut controller, &mut changed);
    assert_eq!(
        world.place(id).unwrap().orientation,
        west,
        "synchronous script facing must not be clobbered"
    );
    assert_eq!(controller.orientation, west, "controller syncs to script facing");
    assert!(changed);

    // Case 3: neither Place nor controller orientation changed -> no write and walker_changed stays false.
    changed = false;
    super::step::sync_step_facing(&mut world, id, Some(west), west, &mut controller, &mut changed);
    assert_eq!(world.place(id).unwrap().orientation, west);
    assert!(!changed);
}

fn command_app(made: paragon_core::world::World) -> App {
    let index =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-step-install"), None, None).unwrap();
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), made);
    app.insert_resource(crate::world::level::Install(std::sync::Arc::new(index)))
        .init_resource::<Time>()
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<ScriptTrace>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_message::<crate::audio::creature_sound::ProjectileSound>();
    app
}

/// A script changes shape and queues a move to a waypoint in the same turn. The move must put
/// its path on the new drawing, since the rules keep the current sub-action across the redraw.
#[test]
fn a_move_ordered_during_a_shape_change_starts_on_the_replacement_walker() {
    check_move_after_redraw(paragon_core::game::commands::MOVE_TO_OBJECT, false);
    check_move_after_redraw(paragon_core::game::commands::MOVE_TO_LOCATION, false);
}

#[test]
fn a_move_on_a_late_drawing_requests_redraw_even_when_the_object_has_not_changed() {
    check_move_after_redraw(paragon_core::game::commands::MOVE_TO_OBJECT, true);
}

fn check_move_after_redraw(kind: i32, late_drawing: bool) {
    use crate::scripting::rules::{rules, rules_mut};
    use crate::world::level::creature_spawn::DrawnAs;
    use crate::world::level::redraw::redraw_changed;
    use crate::world::level::{Install, Walker};
    use paragon_core::game::commands::{CommandData, MOVE_TO_OBJECT};
    use paragon_data::placeable_types::InstallPlaceableTypes;
    use std::sync::Arc;

    const BEFORE: i32 = 24;
    const AFTER: i32 = 37;
    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
    let here = CoreVec3::new(3.0, 3.0, 0.0);
    let id = made.add(ObjectType::Creature, "shifter", "", area, here);
    let there = CoreVec3::new(9.0, 3.0, 0.0);
    let target = made.add(ObjectType::Waypoint, "exit", "", area, there);
    made.model_state_mut(id).unwrap().appearance = BEFORE;
    let mut app = command_app(made);
    // RunCurrentCommand spends the update's positive time budget on the first walk.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(50));
    let types = InstallPlaceableTypes::new(app.world().resource::<Install>().0.clone());
    let grid = crate::movement::walkgrid::tests::test_grid(vec![1; 32 * 32], 32);
    rules_mut(app.world_mut()).set_walk_grid(area, grid, Arc::new(types));
    app.add_systems(Update, (carry_out, redraw_changed).chain());
    let draw = |app: &mut App, appearance| {
        let drawing = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            id,
            (
                DrawnAs(appearance),
                Performer::new(AnimationNodeIndex::new(0), Default::default()),
                AnimationPlayer::default(),
                ClipSet::default(),
                Transform::from_xyz(here.x, here.y, here.z),
                Walker::default(),
            ),
        );
        app.insert_resource(PassCreature {
            id,
            entity: Some(drawing),
            ..Default::default()
        });
        drawing
    };
    let old = if late_drawing {
        // The redraw pass already saw the model change when the old drawing was bound.
        rules_mut(app.world_mut()).model_state_mut(id).unwrap().appearance = AFTER;
        app.update();
        draw(&mut app, BEFORE)
    } else {
        let old = draw(&mut app, BEFORE);
        rules_mut(app.world_mut()).model_state_mut(id).unwrap().appearance = AFTER;
        old
    };
    let world = rules_mut(app.world_mut());
    let mut command = CommandData {
        kind,
        ..Default::default()
    };
    if kind == MOVE_TO_OBJECT {
        command.objects.push(target);
    } else {
        command.vectors.push(there);
    }
    assert!(world.add_command(id, command));
    app.update();
    assert!(app.world().get_entity(old).is_err());
    let orders = rules(app.world()).orders(id).unwrap();
    assert!(orders.current.is_none());
    assert_eq!(orders.commands.front().unwrap().kind, kind);

    let new = draw(&mut app, AFTER);
    app.update();
    let walker = app.world().get::<Walker>(new).unwrap();
    assert!(walker.is_walking(), "the replacement walker has the path");
}

fn waiting_creature(seconds: f32) -> (App, u32, CoreVec3) {
    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
    let id = made.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
    let north = CoreVec3::new(0.0, 1.0, 0.0);
    made.move_place(id, None, Some(north));
    made.add_command(id, paragon_core::game::commands::command_wait(seconds));

    (command_app(made), id, north)
}

#[test]
fn ogre_deathblow_times_the_attackers_override_clip() {
    use crate::scripting::performer::mode_trees::apply_mode_trees;
    use crate::scripting::performer::play_rows::{Shown, play_rows, show_played};
    use crate::scripting::rules::{rules, rules_mut};
    use crate::world::level::{ClipRest, ClipTree, Install, Walker};
    use paragon_core::animation::play::{Played, RowPlay};
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::game::combat::combat_data::WeaponSet;
    use paragon_core::game::commands::{CommandData, DEATHBLOW};

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, attacker, _) = waiting_creature(0.0);
    let world = rules_mut(app.world_mut());
    let ogre = world.add(
        ObjectType::Creature,
        "ogre",
        "",
        world.area_of(attacker),
        CoreVec3::ZERO,
    );
    world.model_state_mut(attacker).unwrap().appearance = 1;
    world.model_state_mut(ogre).unwrap().appearance = 47;
    world
        .creature_mut(attacker)
        .unwrap()
        .combat
        .set_weapon_set(WeaponSet::OneWeapon);
    world.orders_mut(attacker).unwrap().commands.clear();
    // Fix syncdeathanimations row 5 to isolate the timing from the random row selection.
    world.add_command(
        attacker,
        CommandData {
            kind: DEATHBLOW,
            ints: vec![5],
            objects: vec![ogre],
            ..default()
        },
    );
    let mut rows = PlayingRows::default();
    rows.trees_mut().add("ws");
    let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
    performer.clips.follow(rows.trees(), |_, _| None);
    let graph = app
        .world_mut()
        .resource_mut::<Assets<AnimationGraph>>()
        .add(AnimationGraph::new());
    let entity = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        attacker,
        (
            performer,
            rows,
            AnimationPlayer::default(),
            ClipSet::new(),
            Transform::IDENTITY,
            Walker::default(),
            AnimationGraphHandle(graph),
            ClipRest(default(), Vec3::ONE, default()),
            ClipTree {
                appearance: 1,
                gender: 0,
            },
        ),
    );
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(16));
    app.insert_resource(Install(install))
        .insert_resource(PassCreature {
            id: attacker,
            entity: Some(entity),
            ..default()
        })
        .init_resource::<Shown>()
        .add_message::<RowPlay>()
        .add_message::<Played>()
        .add_systems(Update, (carry_out, apply_mode_trees, play_rows, show_played).chain());
    app.update();

    // Both trees have row 341. The ogre lends mh_c.cr_dblw_ogre_atk.ani (12.5 s)
    // instead of the sword-and-shield tree's mh_c.sw_dblow_v3_1.ani (4.133 s).
    let (node, length) = app.world().get::<Performer>(entity).unwrap().clip(341).unwrap();
    assert_eq!(app.world().get::<ClipSet>(entity).unwrap().main(), Some(node));
    assert_eq!(length, 12.5);
    let orders = rules(app.world()).orders(attacker).unwrap();
    assert_eq!(orders.sub_actions.entries()[0].length_ms, 12_500);
    // Keep stepping past the ordinary sword clip until the actual cast finishes.
    for frame in 1..=800 {
        app.update();
        if rules(app.world()).orders(attacker).unwrap().sub_actions.is_empty() {
            assert!((12_500..=12_532).contains(&(frame * 16)));
            return;
        }
    }
    panic!("the ogre cast did not finish");
}

#[test]
fn a_creatures_wait_runs_on_its_timer_without_a_drawing() {
    use crate::scripting::rules::{rules, rules_mut};
    use paragon_core::game::commands::{SUBACTION_WAIT, WAIT, command_turn};

    let (mut app, id, _) = waiting_creature(0.016);
    let world = rules_mut(app.world_mut());
    let turn = command_turn(0.5);
    let turn_kind = turn.kind;
    world.add_command(id, turn);
    app.insert_resource(PassCreature {
        id,
        entity: None,
        ..default()
    })
    .add_systems(Update, carry_out);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(16));

    app.update();
    let world = rules(app.world());
    let orders = world.orders(id).unwrap();
    assert_eq!(orders.current.as_ref().map(|c| c.kind), Some(WAIT));
    let entry = &orders.sub_actions.entries()[0];
    assert_eq!((entry.spent_ms, entry.length_ms), (0, 16));
    assert_eq!(world.progress(id).unwrap().kind, SUBACTION_WAIT);

    app.update();
    let world = rules_mut(app.world_mut());
    assert!(world.orders(id).unwrap().sub_actions.is_empty());
    paragon_core::scripting::events::end_finished_command(world, &paragon_core::game::NoTables, id);
    app.update();
    let orders = rules(app.world()).orders(id).unwrap();
    assert_eq!(orders.previous.as_ref().map(|c| c.kind), Some(WAIT));
    assert_eq!(
        orders.current.as_ref().map(|c| c.kind),
        Some(turn_kind),
        "undrawn creature starts the queued turn command (`CCObject::StepCommands` 0x0073D320)"
    );
    assert!(orders.commands.is_empty());
}

/// An undrawn creature (`PassCreature.entity == None`) executes `JumpToLocation` and `Turn` directly against its
/// world `Place` (`CCObject::StepCommands` 0x0073D320, `CSSubActionHandler::JumpToLocation` 0x007A4100,
/// `CSSubActionHandler::TurnToward` 0x007A51F0).
#[test]
fn an_undrawn_creature_executes_jump_and_turn_commands() {
    use crate::scripting::rules::{rules, rules_mut};
    use paragon_core::game::commands::{CommandData, JUMP_TO_LOCATION, command_turn};
    use paragon_core::world::objects::scene::Scene;

    let (mut app, id, _) = waiting_creature(0.0);
    let destination = CoreVec3::new(6.0, 4.0, 0.0);
    let area = rules(app.world()).area_of(id);
    let world = rules_mut(app.world_mut());
    world.orders_mut(id).unwrap().commands.clear();
    world.store_property(
        id,
        paragon_core::game::combat::HEALTH,
        paragon_core::world::properties::PropertyValue::Current,
        100.0,
    );
    world.model_state_mut(id).unwrap().scene = Scene::gone();
    world.add_command(
        id,
        CommandData {
            kind: JUMP_TO_LOCATION,
            objects: vec![area],
            vectors: vec![destination, CoreVec3::new(0.0, 1.0, 0.0)],
            ..default()
        },
    );
    world.add_command(id, command_turn(90.0));
    app.insert_resource(PassCreature {
        id,
        entity: None,
        ..default()
    })
    .add_systems(Update, carry_out);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(50));

    // Tick 1: JumpToLocation moves the undrawn creature immediately.
    app.update();
    let world = rules_mut(app.world_mut());
    assert_eq!(world.place(id).unwrap().position, destination);
    assert!(world.orders(id).unwrap().sub_actions.is_empty());
    paragon_core::scripting::events::end_finished_command(world, &paragon_core::game::NoTables, id);

    // Subsequent ticks: Turn rotates the undrawn creature's Place::orientation until within 1 degree.
    let start_orient = rules(app.world()).place(id).unwrap().orientation;
    for _ in 0..60 {
        app.update();
        if rules(app.world()).orders(id).unwrap().sub_actions.is_empty() {
            break;
        }
    }
    let end_orient = rules(app.world()).place(id).unwrap().orientation;
    assert_ne!(end_orient, start_orient, "undrawn turn must update Place::orientation");
    assert!(
        rules(app.world()).orders(id).unwrap().sub_actions.is_empty(),
        "undrawn turn must complete"
    );
}

/// Movement clears, hard stops, and LOD updates emitted earlier in a frame drain before `carry_out`, so they update
/// the walker ahead of `step_commands` and a trailing post-frame drain cannot clobber a walk started in that frame.
#[test]
fn pre_step_movement_orders_do_not_clobber_a_same_frame_walk() {
    use crate::scripting::rules::rules_mut;
    use crate::world::level::{Install, Walker};
    use paragon_core::game::commands::{CommandData, MOVE_TO_LOCATION};
    use paragon_data::placeable_types::InstallPlaceableTypes;
    use std::sync::Arc;

    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
    let here = CoreVec3::new(3.0, 3.0, 0.0);
    let there = CoreVec3::new(9.0, 3.0, 0.0);
    let id = made.add(ObjectType::Creature, "walker", "", area, here);
    let mut app = command_app(made);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(50));
    let types = InstallPlaceableTypes::new(app.world().resource::<Install>().0.clone());
    let grid = crate::movement::walkgrid::tests::test_grid(vec![1; 32 * 32], 32);
    rules_mut(app.world_mut()).set_walk_grid(area, grid, Arc::new(types));

    let entity = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (
            Performer::new(AnimationNodeIndex::new(0), Default::default()),
            AnimationPlayer::default(),
            ClipSet::default(),
            Transform::from_xyz(here.x, here.y, here.z),
            Walker {
                controller: MovementController {
                    path: vec![CoreVec3::new(1.0, 1.0, 0.0)],
                    running: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        ),
    );
    app.insert_resource(PassCreature {
        id,
        entity: Some(entity),
        ..Default::default()
    });
    // Mirror `ScriptPlugin`: pre-step drain inside `CreatureStep` before `carry_out`, plus post-`world_frame` drain.
    app.add_systems(
        Update,
        (
            clear_paths,
            hard_stops,
            setup_movement_paths,
            carry_out,
            clear_paths,
            hard_stops,
            setup_movement_paths,
        )
            .chain(),
    );

    let world = rules_mut(app.world_mut());
    world.tell(PathCleared { creature: id });
    world.tell(HardStopped { creature: id });
    world.tell(MovementPathSetUp {
        creature: id,
        model_level: Some(2),
    });
    assert!(world.add_command(
        id,
        CommandData {
            kind: MOVE_TO_LOCATION,
            vectors: vec![there],
            ..Default::default()
        },
    ));

    app.update();
    let walker = app.world().get::<Walker>(entity).unwrap();
    assert_eq!(walker.model_lod, Some(2), "pre-step LOD applied before path setup");
    assert!(
        walker.is_walking() && !walker.path.is_empty(),
        "post-frame drain must not clobber the walk started in carry_out"
    );
}

#[test]
fn a_queued_death_runs_its_script_without_a_drawing() {
    use crate::scripting::{ScriptCache, rules};
    use paragon_core::game::commands::{CommandData, EXECUTE_EFFECT};
    use paragon_core::game::effects::{DURATION_DEATH, EffectData};
    use paragon_core::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TYPE, SET_LOCAL_INT};
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;

    let (mut app, id, _) = waiting_creature(1.0);
    let world = rules::rules_mut(app.world_mut());
    world.orders_mut(id).unwrap().commands.clear();
    world.store_property(
        id,
        paragon_core::game::combat::HEALTH,
        paragon_core::world::properties::PropertyValue::Current,
        0.0,
    );
    world.effects_mut(id).unwrap().with_invalid_mut().push(EffectData {
        kind: 7,
        duration_type: DURATION_DEATH,
        creator: id,
        ..default()
    });
    world.set_pending_death(id, id);
    world.add_command(
        id,
        CommandData {
            kind: EXECUTE_EFFECT,
            ..default()
        },
    );
    let state = world.script_state_mut(id).unwrap();
    state.script = "death_probe".into();
    state.locals.ints.declare("event".into(), 0);
    let action = |command, args| Op::Action { command, args };
    app.insert_resource(ScriptCache::holding(Script::assemble(
        "death_probe",
        vec![
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TYPE, 1),
            Op::Const(Value::String("event".into())),
            Op::SelfObject,
            action(SET_LOCAL_INT, 3),
            Op::Retn,
        ],
    )))
    .insert_resource(PassCreature { id, ..default() })
    .add_systems(Update, carry_out);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(16));

    // No model gives the death a zero-length step, so the script runs on this first turn.
    app.update();
    let world = rules::rules(app.world());
    assert!(world.pending_death(id).is_none());
    assert_eq!(world.script_state(id).unwrap().locals.ints.get("event"), Some(&4));
}

#[test]
fn carry_out_moves_controller_without_spurious_walker_change_detection() {
    #[derive(Resource, Default)]
    struct WalkerChangedCount(Vec<usize>);

    let (mut app, id, north) = waiting_creature(5.0);
    let saved_path = vec![CoreVec3::new(1.0, 2.0, 0.0), CoreVec3::new(3.0, 4.0, 0.0)];
    let walker = crate::world::level::Walker {
        controller: MovementController {
            orientation: north,
            path: saved_path.clone(),
            ..Default::default()
        },
        ..Default::default()
    };
    let creature = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (
            Performer::new(AnimationNodeIndex::new(0), Default::default()),
            AnimationPlayer::default(),
            ClipSet::default(),
            Transform::default(),
            walker,
        ),
    );
    app.insert_resource(PassCreature {
        id,
        entity: Some(creature),
        ..Default::default()
    });
    app.init_resource::<WalkerChangedCount>().add_systems(
        Update,
        (
            carry_out,
            |changed: Query<(), Changed<crate::world::level::Walker>>, mut seen: ResMut<WalkerChangedCount>| {
                seen.0.push(changed.iter().count());
            },
        )
            .chain(),
    );
    // First update starts the WAIT command (Walker is Added on frame 1); second update ticks WAIT without touching
    // the controller.
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<WalkerChangedCount>().0.last(),
        Some(&0),
        "untouched MovementController must not trigger Changed<Walker>"
    );
    assert_eq!(
        app.world().get::<crate::world::level::Walker>(creature).unwrap().path,
        saved_path,
        "moved controller must be restored intact"
    );
}
