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

/// Fixture: a wield the creature's figure was built with, which no default body has.
const WIELD: i32 = 3;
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
    let mut performer = Performer::new(AnimationNodeIndex::new(0), Default::default());
    performer.wield = WIELD;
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
    assert_eq!(body.get::<Performer>().map(|p| p.wield), Some(WIELD));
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

#[test]
fn carry_out_moves_controller_without_spurious_walker_change_detection() {
    #[derive(Resource, Default)]
    struct WalkerChangedCount(Vec<usize>);

    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), CoreVec3::ZERO);
    let id = made.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
    let north = CoreVec3::new(0.0, 1.0, 0.0);
    made.move_place(id, None, Some(north));
    let mut wait = paragon_core::game::commands::CommandData {
        kind: paragon_core::game::commands::WAIT,
        ..Default::default()
    };
    wait.ints.push(5000);
    made.add_command(id, wait);

    let mut app = command_app(made);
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
