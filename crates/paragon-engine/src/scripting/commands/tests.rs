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
