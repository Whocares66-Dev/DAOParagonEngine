//! `CCObject::QueueJumpToLocation` (0x0073D080): a JumpToLocation built from its arguments, queued through
//! `QueueNewCommand` (0x0073D000) with player 0 and override -1.

use crate::game::commands::queue::ADD_HARD_CLEAR;
use crate::game::commands::{CommandData, JUMP_TO_LOCATION, PLAYER_COMMAND_ADDED, WAIT};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// commands.gda as the test's own: the jump's row hard-clears in both columns, every other row has none.
const JUMP_HARD_CLEARS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (
            crate::tables::commands::ID,
            "AddBehavior",
            JUMP_TO_LOCATION,
            ADD_HARD_CLEAR,
        ),
        (
            crate::tables::commands::ID,
            "AddBehaviorSelf",
            JUMP_TO_LOCATION,
            ADD_HARD_CLEAR,
        ),
    ],
    ..crate::test_support::Tables::NONE
};

fn wait(is_static: bool) -> CommandData {
    CommandData {
        kind: WAIT,
        is_static,
        ..CommandData::default()
    }
}

fn kinds(w: &World, c: u32) -> Vec<i32> {
    w.orders(c).unwrap().commands.iter().map(|q| q.kind).collect()
}

/// QueueJumpToLocation (0x0073D080) copies the supplied position and area, but takes the second vector
/// from the creature at queue time. A later turn must leave the queued direction alone.
#[test]
fn a_jump_uses_the_destination_and_snapshots_the_creatures_orientation() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::new(9.0, 9.0, 0.0));
    w.place_mut(c).unwrap().set_facing(40.0);
    let then = w.place(c).unwrap().orientation;
    let destination = Vec3::new(3.0, 4.0, 5.0);
    assert!(w.queue_jump_to_location(&crate::game::NoTables, c, destination, other, false, false, false));
    w.place_mut(c).unwrap().set_facing(130.0);
    assert_eq!(kinds(&w, c), [10]); // PUSH 0xa at 0x0073D11F
    let jump = &w.orders(c).unwrap().commands[0];
    let at = jump.location().unwrap();
    assert_eq!((jump.object(0), at.position), (other, destination));
    assert_eq!(at.vector(), then);
    assert!((at.facing - 40.0).abs() < 1e-3);
}

/// SetFlag(0) at 0x0073D0FB and the static argument at 0x0073D10E are independent. Check the
/// resulting queue after all four jumps so later calls cannot overwrite earlier flags.
#[test]
fn a_jump_keeps_the_callers_reachability_and_static_flags() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let cases = [(true, false), (false, false), (false, true), (true, true)];
    for (reachable, is_static) in cases {
        assert!(w.queue_jump_to_location(&crate::game::NoTables, c, Vec3::ZERO, area, reachable, false, is_static));
    }
    let flags: Vec<_> = w
        .orders(c)
        .unwrap()
        .commands
        .iter()
        .map(|q| (q.flag(0), q.is_static))
        .collect();
    assert_eq!(flags, cases);
}

/// The fourth argument is QueueNewCommand's third (`MOV EDX,[ESP+0x2C]` at 0x0073D112): 1 queues the jump ahead of
/// what waits, 0 behind it.
#[test]
fn queue_jump_to_location_0x0073d080_goes_in_front_or_at_the_back() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.add_command(c, wait(false));
    assert!(w.queue_jump_to_location(&crate::game::NoTables, c, Vec3::ZERO, area, false, true, false));
    assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION, WAIT]);
    assert!(w.queue_jump_to_location(&crate::game::NoTables, c, Vec3::ZERO, area, false, false, false));
    assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION, WAIT, JUMP_TO_LOCATION]);
}

/// A static jump survives the hard clear that the next jump's add behaviour makes; a non-static one does not.
#[test]
fn queue_jump_to_location_0x0073d080_a_static_jump_outlives_the_next_jumps_clear() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let gda = JUMP_HARD_CLEARS;
    assert!(w.queue_jump_to_location(&gda, c, Vec3::new(1.0, 0.0, 0.0), area, false, false, true));
    assert!(w.queue_jump_to_location(&gda, c, Vec3::new(2.0, 0.0, 0.0), area, false, false, false));
    assert!(w.queue_jump_to_location(&gda, c, Vec3::new(3.0, 0.0, 0.0), area, false, false, false));
    let places: Vec<Vec3> = w
        .orders(c)
        .unwrap()
        .commands
        .iter()
        .map(|q| q.location().unwrap().position)
        .collect();
    assert_eq!(places, [Vec3::new(1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)]);
}

/// `PUSH 0x0` at 0x0073D11A: the jump is never the player's, and no PLAYER_COMMAND_ADDED is raised for it.
#[test]
fn queue_jump_to_location_0x0073d080_is_not_the_players() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert!(w.queue_jump_to_location(&crate::game::NoTables, c, Vec3::ZERO, area, true, true, true));
    assert!(!w.orders(c).unwrap().commands[0].player_issued);
    let raised = crate::test_support::events(&mut w);
    assert!(raised.iter().all(|e| e.1 != PLAYER_COMMAND_ADDED));
}

/// `PUSH -0x1` at 0x0073D118: commands.gda's add behaviour of row 10 is read, its hard clear dropping the
/// non-static commands waiting and keeping the static one; with no table nothing is cleared.
#[test]
fn queue_jump_to_location_0x0073d080_clears_by_the_jumps_row_first() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.add_command(c, wait(false));
    w.add_command(c, wait(true));
    assert!(w.queue_jump_to_location(&JUMP_HARD_CLEARS, c, Vec3::ZERO, area, false, true, false));
    assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION, WAIT]);
    assert!(w.orders(c).unwrap().commands[1].is_static);

    let d = creature(&mut w, area, 0, Vec3::ZERO);
    w.add_command(d, wait(false));
    w.add_command(d, wait(true));
    assert!(w.queue_jump_to_location(&crate::game::NoTables, d, Vec3::ZERO, area, false, true, false));
    assert_eq!(kinds(&w, d), [JUMP_TO_LOCATION, WAIT, WAIT]);
}

/// `MOV EAX,0x1` at 0x0073D128: true for an object that is there.
#[test]
fn queue_jump_to_location_0x0073d080_answers_true() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert!(w.queue_jump_to_location(&crate::game::NoTables, c, Vec3::ZERO, area, false, false, false));
    assert!(!w.queue_jump_to_location(
        &crate::game::NoTables,
        OBJECT_INVALID,
        Vec3::ZERO,
        area,
        false,
        false,
        false
    ));
}
