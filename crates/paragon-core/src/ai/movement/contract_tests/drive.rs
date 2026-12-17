//! The keys' drive: the command the steering queues or refreshes (`CCCreature::SteerDrive` 0x006ADCF0,
//! `QueueDriveCommand` 0x006A21C0), its start (`Commands::DriveStart` 0x00745870), the sub-action that gives the
//! controller its direction each frame (`CSSubActionHandler::Drive` 0x007A8C20), the keys' and the stick's input
//! (`GameModeExplore::Update`'s steering block, 0x00763C10-0x00763CD0), and the turn toward the camera of a standing
//! leader (`TurnToAngle` 0x006ADE40, `QueueTurnCommand` 0x006A22D0, the camera latch 0x00763E5B-0x00764008).

use super::*;
use crate::ai::drive::{
    DRIVE, FLAG_REFRESHED, FLAG_STARTED, MOVEMENT_MODE, Steer, analog_axes, camera_latch, queue_turn_command,
    steer_drive, steering_input, turn_to_angle, turning_camera, turns_to_camera,
};
use crate::game::carry_out::tests::{Bare, step_with_tables};
use crate::game::commands::{CommandData, FLAG_RUN, MOVE_TO_LOCATION, SUCCESSFUL, TURN, WAIT, command_turn};

/// A steering whose facing is its heading, no camera yaw.
fn steer(heading: f32, run: bool) -> Steer {
    Steer {
        heading,
        facing: heading,
        yaw: 0.0,
        run,
    }
}

/// A steering of three different angles, to tell its floats apart: heading 30, facing 40, yaw 50.
fn apart(run: bool) -> Steer {
    Steer {
        heading: 30.0,
        facing: 40.0,
        yaw: 50.0,
        run,
    }
}

/// A creature at (1, 2, 0) in an area of its own, for the drives and the turns.
fn driver(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 0.0))
}

/// A drive steered for `c` and begun (its command under way).
fn steered(w: &mut World, c: u32, s: Steer) {
    steer_drive(w, c, 0.0, s);
    let _ = w.start_next(c, &crate::game::NoTables);
}

/// A creature in the active party that the player controls (the selection's first).
fn controlled_driver(w: &mut World) -> u32 {
    let c = driver(w);
    control(w, c);
    c
}

/// Step a current drive with a fresh controller so a direction from a previous step
/// cannot disguise a missed write. Read the applied state back from the actual body.
fn run(w: &mut World, c: u32, motion: Motion) -> Option<Bare> {
    let mut body = Bare {
        here: w.place(c)?.position,
        ..Default::default()
    };
    body.controller.motion = motion;
    step_with_tables(w, &mut body, c, 0.0, None);
    w.orders(c)?.current.as_ref()?;
    Some(body)
}

/// The command runner owns Drive, including the stop after control leaves the creature.
#[test]
fn a_queued_drive_only_advances_on_its_creatures_command_step() {
    let mut w = World::default();
    let id = controlled_driver(&mut w);
    let other = driver(&mut w);
    join_party(&mut w, other);
    let mut body = Bare::default();
    steer_drive(&mut w, id, 0.0, steer(90.0, true));
    assert!(w.orders(id).unwrap().current.is_none());
    step_with_tables(&mut w, &mut body, id, 0.0, None);
    assert!(body.controller.driving().is_some());
    assert_eq!(body.weapon_modes, [2]);
    assert!(body.controller.running);
    crate::game::party::selection::set_selection(&mut w, other, false);
    body.controller.reset_steering();
    step_with_tables(&mut w, &mut body, id, 0.05, None);
    assert_eq!(body.controller.motion, Motion::Stopping);
    assert!(!w.finished(id));
    body.controller.set_state(Motion::Idle);
    step_with_tables(&mut w, &mut body, id, 0.1, None);
    assert!(w.finished(id));
    assert_eq!(body.weapon_modes, [2]);
}

/// Drive fails before touching the body if the owner died or left its area before
/// the command step (0x007A8C80 and 0x007A8CB8).
#[test]
fn a_drive_needs_a_living_creature_in_an_area() {
    for dead in [false, true] {
        let mut w = World::default();
        let id = controlled_driver(&mut w);
        steer_drive(&mut w, id, 0.0, steer(0.0, true));
        if dead {
            // SetHealth would queue the death animation (ExecuteEffect) ahead of Drive.
            w.set_dead_for_test(id, true);
        } else {
            w.put_in_area(id, w.module());
            assert!(w.area(id).is_none());
        }
        let mut body = Bare::default();
        step_with_tables(&mut w, &mut body, id, 0.0, None);
        assert_eq!(
            w.command_ends(id).iter().find(|e| e.kind == DRIVE).map(|e| e.status),
            Some(crate::game::commands::INVALID_DATA),
            "dead={dead}"
        );
        assert!(body.weapon_modes.is_empty());
        assert_eq!(body.controller.motion, Motion::Idle);
    }
}

/// A drive steered, begun and run once (its first run) with the controller idle.
fn first_run(w: &mut World, c: u32, s: Steer) {
    steered(w, c, s);
    assert!(run(w, c, Motion::Idle).unwrap().controller.driving().is_some());
}

/// The command under way on `c`.
fn current(w: &World, c: u32) -> CommandData {
    w.orders(c).unwrap().current.clone().expect("a command under way")
}

fn live(w: &World, id: u32) -> &crate::game::data_arrays::DataArrays {
    &w.orders(id).unwrap().sub_actions.entries()[0].record.data
}

/// A Wait command.
fn wait() -> CommandData {
    CommandData {
        kind: WAIT,
        ..CommandData::default()
    }
}

/// CCParty::ForceReplan (0x0062EB90) loads s_replanSeconds.
const REPLAN_SECONDS: f32 = 0.5;

/// When the steering asks a drive, the drive shall immediately flip the formation's side if the creature's facing,
/// wrapped into 0..360, is more than 90 degrees from the heading. [CCCreature::SteerDrive 0x006ADCF0:
/// 0x006ADD0F-0x006ADD4F]
#[test]
fn a_heading_more_than_ninety_degrees_off_the_facing_flips_the_formation_side() {
    struct Case {
        name: &'static str,
        facing: f32,
        heading: f32,
        flips: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "370 is 10", facing: 370.0, heading: 10.0, flips: false },
        Case { name: "-350 is 10", facing: -350.0, heading: 10.0, flips: false },
        Case { name: "-90 is 270", facing: -90.0, heading: 270.0, flips: false },
        Case { name: "360 stays 360, a turn from 0", facing: 360.0, heading: 0.0, flips: true },
        Case { name: "the wrap's least", facing: 0.0, heading: 0.0, flips: false },
        Case { name: "60 degrees", facing: 0.0, heading: 60.0, flips: false },
        Case { name: "90 itself does not", facing: 0.0, heading: 90.0, flips: false },
        Case { name: "90.5 does", facing: 0.0, heading: 90.5, flips: true },
        Case { name: "120 does", facing: 0.0, heading: 120.0, flips: true },
        Case { name: "100.5 below", facing: 200.0, heading: 99.5, flips: true },
        Case { name: "90 below", facing: 200.0, heading: 110.0, flips: false },
        Case { name: "-170 (190) and 170 are 20 apart", facing: -170.0, heading: 170.0, flips: false },
        Case { name: "10 and 350 are 340 apart", facing: 10.0, heading: 350.0, flips: true },
        Case { name: "350 and 10 likewise", facing: 350.0, heading: 10.0, flips: true },
        Case { name: "a NaN facing: an unordered compare", facing: f32::NAN, heading: 0.0, flips: false },
    ];
    for case in cases {
        let mut w = World::default();
        let a = driver(&mut w);
        w.party_state_mut().follow.since_flip = 10.0;
        steer_drive(&mut w, a, case.facing, steer(case.heading, false));
        assert_eq!(w.party_state().follow.swapped, case.flips, "{}", case.name);
    }
    // A drive under way being refreshed flips too, before the commands are looked at.
    let mut w = World::default();
    let a = driver(&mut w);
    steered(&mut w, a, steer(0.0, false));
    w.party_state_mut().follow.since_flip = 10.0;
    steer_drive(&mut w, a, 0.0, steer(180.0, false));
    assert!(w.party_state().follow.swapped);
    assert_eq!(live(&w, a).floats()[0], 180.0);
}

/// When the steering asks a drive while one is under way, the drive shall immediately write the heading, facing and
/// yaw into floats 0 to 2, the run into flag 1, set flag 2 and queue nothing. [CCCreature::SteerDrive 0x006ADCF0:
/// 0x006ADDBD-0x006ADE05]
#[test]
fn a_drive_under_way_is_refreshed_in_place() {
    let mut w = World::default();
    let a = controlled_driver(&mut w);
    first_run(&mut w, a, steer(0.0, true));
    let original = current(&w, a);
    steer_drive(&mut w, a, 30.0, apart(false));
    assert!(w.orders(a).unwrap().commands.is_empty(), "nothing queued");
    assert_eq!(current(&w, a), original);
    let step = live(&w, a);
    assert_eq!(step.floats(), [30.0, 40.0, 50.0]);
    assert!(!step.is_flag_set(FLAG_RUN));
    assert!(step.is_flag_set(FLAG_REFRESHED) && step.is_flag_set(FLAG_STARTED));
    // Refreshed twice: the last steering wins, nothing stacks.
    steer_drive(&mut w, a, 0.0, steer(40.0, true));
    assert_eq!(live(&w, a).floats()[0], 40.0);
    assert!(live(&w, a).is_flag_set(FLAG_RUN) && w.orders(a).unwrap().commands.is_empty());
}

/// When the steering asks a drive and no drive is under way, the drive shall immediately hard-clear the queue and queue
/// a new player's drive: floats (heading, facing, yaw), flag 0 clear, flag 1 the run. [CCCreature::SteerDrive
/// 0x006ADCF0: 0x006ADD5E-0x006ADE33; QueueDriveCommand 0x006A21C0]
#[test]
fn without_a_drive_under_way_a_new_drive_is_queued_alone() {
    enum Before {
        Nothing,
        DriveQueued,
        WaitBegun,
    }
    struct Case {
        name: &'static str,
        before: Before,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "no command", before: Before::Nothing },
        Case { name: "a drive queued and not begun: replaced, not refreshed", before: Before::DriveQueued },
        Case { name: "a Wait begun and one queued: the queue cleared", before: Before::WaitBegun },
    ];
    for case in cases {
        let mut w = World::default();
        let a = driver(&mut w);
        let earlier = match case.before {
            Before::Nothing => None,
            Before::DriveQueued => {
                steer_drive(&mut w, a, 0.0, steer(10.0, false));
                Some(w.orders(a).unwrap().commands[0].id)
            }
            Before::WaitBegun => {
                let o = w.orders_mut(a).unwrap();
                o.commands.push_back(wait());
                o.commands.push_back(wait());
                let _ = w.start_next(a, &crate::game::NoTables);
                None
            }
        };
        steer_drive(&mut w, a, 30.0, apart(true));
        assert_eq!(w.orders(a).unwrap().commands.len(), 1, "{}", case.name);
        let c = &w.orders(a).unwrap().commands[0];
        assert_eq!(
            (c.kind, c.floats.clone()),
            (DRIVE, vec![30.0, 40.0, 50.0]),
            "{}",
            case.name
        );
        assert!(
            c.flag(FLAG_RUN) && !c.flag(FLAG_STARTED) && !c.flag(FLAG_REFRESHED),
            "{}",
            case.name
        );
        assert!(c.player_issued, "{}", case.name);
        assert_ne!(Some(c.id), earlier, "{}: a new command", case.name);
        let begun_untouched = w
            .orders(a)
            .unwrap()
            .current
            .as_ref()
            .is_none_or(|q| q.kind == WAIT && q.floats.is_empty());
        assert!(
            begun_untouched,
            "{}: the command begun takes none of the steering",
            case.name
        );
    }
}

/// If the drive under way holds no sub-action (finished, waiting to end), then the drive shall never take the steering
/// nor queue another. [CCCreature::SteerDrive 0x006ADCF0: 0x006ADD87-0x006ADDB5]
#[test]
fn a_finished_drive_takes_no_steering() {
    let mut w = World::default();
    let a = driver(&mut w);
    steered(&mut w, a, steer(10.0, false));
    w.complete(&crate::game::NoTables, a, SUCCESSFUL);
    assert!(w.finished(a));
    let before = w.orders(a).unwrap().current.clone();
    steer_drive(&mut w, a, 0.0, steer(20.0, true));
    assert_eq!(w.orders(a).unwrap().current, before);
    assert!(w.orders(a).unwrap().commands.is_empty());
}

/// When a creature's drive starts, the drive shall immediately copy the command's data to the step, its integer 2 the
/// movement mode: 1 in combat or with weapons drawn, else 2. [Commands::DriveStart 0x00745870: 0x007458C9-0x007458FA;
/// GetMovementMode 0x00745250; the template's WeaponsDrawn]
#[test]
fn a_creatures_drive_begins_on_its_data_with_the_movement_mode() {
    for (state, drawn, mode) in [(0, false, 2), (0, true, 1), (1, false, 1), (1, true, 1), (2, false, 2)] {
        let mut w = World::default();
        let a = driver(&mut w);
        let combat = &mut w.creature_data_mut(a).combat;
        combat.set_state(crate::game::combat::combat_data::CombatState::from_script(state));
        combat.set_keeps_weapons_drawn(drawn);
        steer_drive(&mut w, a, 30.0, apart(true));
        let queued = w.orders(a).unwrap().commands[0].clone();
        assert_eq!(w.start_next(a, &crate::game::NoTables), Some(&queued));
        assert!(!w.finished(a));
        assert_eq!(live(&w, a).ints(), [0, 0, mode], "state={state}, drawn={drawn}");
    }
}

/// If the drive's object is not a creature, then the drive shall begin no sub-action: the command is under way with
/// nothing to run, finished, with no mode written. [Commands::DriveStart 0x00745870: 0x007458A7]
#[test]
fn a_drive_of_an_object_that_is_no_creature_runs_nothing() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    steer_drive(&mut w, p, 0.0, steer(10.0, true));
    assert!(w.start_next(p, &crate::game::NoTables).is_none());
    assert!(w.finished(p));
    let c = current(&w, p);
    assert_eq!(c.kind, DRIVE);
    assert!(c.ints.is_empty());
}

/// If the creature's effects disable its movement, then the drive shall immediately fail with -8: nothing given, and no
/// first run's replan. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8C89-0x007A8C92]
#[test]
fn a_creature_held_from_moving_fails_its_drive_at_once() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    steered(&mut w, c, steer(0.0, true));
    w.effects_mut(c).unwrap().push(crate::game::effects::EffectData {
        flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
        ..Default::default()
    });
    w.party_state_mut().follow.timer = -1.0;
    assert!(run(&mut w, c, Motion::Idle).is_none());
    assert!(
        w.orders(c).unwrap().current.is_none(),
        "the failure ends the drive at once"
    );
    assert!(!w.finished(c));
    assert_eq!(w.party_state().follow.timer, -1.0, "no replan");
}

/// When a drive first runs, the drive shall immediately give the direction though idle, set flag 0, name the weapon
/// state its start stored and ask a replan, no later run naming or replanning. [CSSubActionHandler::Drive 0x007A8C20:
/// 0x007A8D5B, 0x007A8DC2-0x007A8E1F]
#[test]
fn a_drives_first_run_gives_the_direction_the_weapon_state_and_a_replan() {
    use crate::game::combat::combat_data::CombatState;

    struct Case {
        name: &'static str,
        start_in_combat: bool,
        drawn: bool,
        run_in_combat: bool,
        weapon_mode: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "begun out of combat: sheathe, though in combat at the run", start_in_combat: false, drawn: false, run_in_combat: true, weapon_mode: 2 },
        Case { name: "begun in combat: draw, though out of it at the run", start_in_combat: true, drawn: false, run_in_combat: false, weapon_mode: 1 },
        Case { name: "the template draws", start_in_combat: false, drawn: true, run_in_combat: false, weapon_mode: 1 },
    ];
    for case in cases {
        let mut w = World::default();
        let c = controlled_driver(&mut w);
        let state = |fighting: bool| {
            if fighting {
                CombatState::InCombat
            } else {
                CombatState::Out
            }
        };
        w.creature_data_mut(c).combat.set_state(state(case.start_in_combat));
        w.creature_data_mut(c).combat.set_keeps_weapons_drawn(case.drawn);
        steered(&mut w, c, steer(45.0, false));
        assert!(!live(&w, c).is_flag_set(FLAG_STARTED));
        w.creature_data_mut(c).combat.set_state(state(case.run_in_combat));
        w.party_state_mut().follow.timer = -1.0;
        let first = run(&mut w, c, Motion::Idle).unwrap();
        assert!(
            first.controller.driving().is_some() && !w.finished(c),
            "{}: given, so set moving",
            case.name
        );
        assert_eq!(first.weapon_modes, [case.weapon_mode], "{}", case.name);
        assert!(live(&w, c).is_flag_set(FLAG_STARTED), "{}", case.name);
        assert_eq!(w.party_state().follow.timer, REPLAN_SECONDS, "{}", case.name);
        w.party_state_mut().follow.timer = -1.0;
        let later = run(&mut w, c, Motion::Moving).unwrap();
        assert_eq!(
            (later.weapon_modes.first(), w.party_state().follow.timer),
            (None, -1.0),
            "{}",
            case.name
        );
        let stopping = run(&mut w, c, Motion::Stopping).unwrap();
        assert!(
            stopping.controller.driving().is_none(),
            "{}: no refresh, not moving",
            case.name
        );
    }
}

/// When a drive under way was refreshed, the drive shall at its next run give the controller the new direction once,
/// whatever the controller's state, and clear flag 2. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8D59, 0x007A8D81]
#[test]
fn a_refresh_is_given_once_at_the_next_run() {
    for mover in [Motion::Stopping, Motion::Turning, Motion::Idle] {
        let mut w = World::default();
        let c = controlled_driver(&mut w);
        first_run(&mut w, c, steer(0.0, false));
        steer_drive(&mut w, c, 0.0, steer(90.0, true));
        assert!(live(&w, c).is_flag_set(FLAG_REFRESHED));
        let step = run(&mut w, c, mover).unwrap();
        let apply = step.controller;
        assert_eq!(
            (apply.driving().unwrap(), apply.running, w.finished(c)),
            (Vec3::from_angle(90.0).xy(), true, false),
            "{mover:?}"
        );
        assert!(!live(&w, c).is_flag_set(FLAG_REFRESHED), "{mover:?}");
        assert!(
            run(&mut w, c, Motion::Stopping).unwrap().controller.driving().is_none(),
            "{mover:?}: once"
        );
    }
}

/// Whenever the controller moves (state 1 or 2), the drive shall at each run give it the direction, and while it stops
/// or turns (3, 4) give none and go on. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8D67-0x007A8D6F]
#[test]
fn a_moving_controller_is_given_the_direction_each_run() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    first_run(&mut w, c, steer(0.0, false));
    for _ in 0..3 {
        assert!(run(&mut w, c, Motion::Moving).unwrap().controller.driving().is_some());
    }
    for mover in [Motion::Stopping, Motion::Turning] {
        let step = run(&mut w, c, mover).unwrap();
        assert!(step.controller.driving().is_none() && !w.finished(c), "{mover:?}");
    }
}

/// When the drive gives the controller its way, the drive shall immediately give the direction FromAngle(float 0), the
/// facing FromAngle(float 1) and the run flag 1. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8E3C-0x007A8E7E]
#[test]
fn the_drive_gives_the_heading_the_facing_and_the_run() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    let s = Steer {
        heading: 30.0,
        facing: -60.0,
        yaw: 5.0,
        run: true,
    };
    steer_drive(&mut w, c, 30.0, s);
    let _ = w.start_next(c, &crate::game::NoTables);
    let apply = run(&mut w, c, Motion::Idle).unwrap().controller;
    assert_eq!(
        (apply.driving().unwrap(), apply.desired_facing.xy(), apply.running),
        (Vec3::from_angle(30.0).xy(), Vec3::from_angle(-60.0).xy(), true)
    );
    steer_drive(&mut w, c, 30.0, Steer { run: false, ..s });
    assert!(!run(&mut w, c, Motion::Moving).unwrap().controller.running);
    // The first steering's heading 90 is the way (-1, 0).
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    steered(&mut w, c, steer(90.0, true));
    let d = run(&mut w, c, Motion::Idle).unwrap().controller.driving().unwrap();
    assert!((d.x + 1.0).abs() < 1e-5 && d.y.abs() < 1e-5, "{d:?}");
}

/// If the driver is a party member the player does not control, then the drive shall never give it the direction,
/// refreshed or moving. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8DB2]
#[test]
fn only_the_controlled_creature_is_given_the_direction() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    let other = driver(&mut w);
    join_party(&mut w, other);
    steered(&mut w, c, steer(0.0, false));
    crate::game::party::selection::set_selection(&mut w, other, false);
    assert!(
        run(&mut w, c, Motion::Moving).unwrap().controller.driving().is_none(),
        "first run, not controlled"
    );
    steer_drive(&mut w, c, 0.0, steer(10.0, false));
    assert!(
        run(&mut w, c, Motion::Moving).unwrap().controller.driving().is_none(),
        "refreshed and moving"
    );
}

/// Whenever a drive runs, the drive shall name FromAngle(heading) as the way the creatures in its way are asked about,
/// given or not. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8F3A]
#[test]
fn the_drive_names_the_heading_for_the_creatures_in_its_way_each_run() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    first_run(&mut w, c, steer(120.0, false));
    let at = w.place(c).unwrap().position;
    let ahead = member(&mut w, at + Vec3::from_angle(120.0) * 0.3);
    w.put_in_area(ahead, w.area(c).unwrap());
    rebuild_trees(&mut w);
    let mut body = Bare {
        here: at,
        ..Default::default()
    };
    body.controller.motion = Motion::Stopping;
    step_with_tables(&mut w, &mut body, c, 0.0, Some(&PushTables::even()));
    assert!(body.controller.driving().is_none());
    assert_eq!(queued_kinds(&w, ahead), [MOVE_TO_LOCATION]);
}

/// When the drive's call meets an idle party member in the driver's way, the in-the-way handler shall immediately push
/// it aside as for a walk, and leave a creature it cannot push to the capsule. [CSSubActionHandler::Drive 0x007A8C20 at
/// 0x007A8F3A; HandleCreaturesInTheWay 0x007A3810]
#[test]
fn the_drive_pushes_an_idle_member_in_its_way_aside() {
    let mut w = World::default();
    let walker = member(&mut w, Vec3::ZERO);
    w.party_state_mut().selection.put(&[walker]);
    let at = Vec3::ZERO;
    let one = member(&mut w, Vec3::new(0.0, 0.3, 0.0));
    let stranger = creature(&mut w, Vec3::new(0.05, 0.3, 0.0));
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    for id in [walker, one, stranger] {
        w.put_in_area(id, area);
    }
    rebuild_trees(&mut w);
    let mut body = Bare {
        here: at,
        ..Default::default()
    };
    steer_drive(&mut w, walker, 0.0, steer(0.0, false));
    assert!(queued_kinds(&w, one).is_empty());
    step_with_tables(&mut w, &mut body, walker, 0.0, Some(&PushTables::even()));
    assert_eq!(queued_kinds(&w, one), [MOVE_TO_LOCATION]);
    assert!(
        queued_kinds(&w, stranger).is_empty(),
        "a stranger is left to the capsule"
    );
}

/// A drive lifts the standing obstacle on its first run and blocks the route again as soon as the
/// controller stops, even if it has not changed position since its last moving frame (0x007A8DD8, 0x007A8F74).
#[test]
fn drive_lifts_then_restores_the_obstacle_without_another_position_change() {
    let (mut world, id, area) = super::stamp::alive_in_its_area();
    control(&mut world, id);
    let crosses = |world: &World| {
        world
            .walk_grid(area)
            .unwrap()
            .direct(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), Mover::default())
    };
    world.set_active(id, true);
    assert!(!crosses(&world));
    first_run(&mut world, id, steer(0.0, false));
    let lifted = world.walk_grid(area).unwrap().creature_stamp(id).is_none();

    crate::ai::movement::creature_stamps::place_current_obstacle(
        &mut world,
        &crate::game::NoTables,
        id,
        Some(Motion::Moving),
    );
    assert!(crosses(&world));
    run(&mut world, id, Motion::Idle).unwrap();
    assert!(world.finished(id));
    assert_eq!(
        (lifted, crosses(&world)),
        (true, false),
        "lift at drive start, block on stop"
    );
}

/// When the controller is idle and nothing was given at this run, the drive shall immediately end with success and ask
/// the party to replan. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8F50-0x007A8F89]
#[test]
fn an_idle_controller_given_nothing_ends_the_drive() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    first_run(&mut w, c, steer(0.0, false));
    steer_drive(&mut w, c, 0.0, steer(10.0, false));
    let given = run(&mut w, c, Motion::Idle).unwrap();
    assert!(
        given.controller.driving().is_some() && !w.finished(c),
        "idle but given: set moving, goes on"
    );
    w.party_state_mut().follow.timer = -1.0;
    let last = run(&mut w, c, Motion::Idle).unwrap();
    assert!(last.controller.driving().is_none() && w.finished(c));
    assert_eq!(w.party_state().follow.timer, REPLAN_SECONDS);
}

/// When the stick is read, the steering shall immediately take input 0 as x and input 1 as y as given, z 0, and all
/// zero while DisableMovement (57) is down. [GameModeExplore::Update 0x00763C19-0x00763C78]
#[test]
fn the_sticks_axes_are_taken_as_given_unless_movement_is_disabled() {
    struct Case {
        name: &'static str,
        disabled: bool,
        lateral: f32,
        forward: f32,
        axes: Vec3,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "disabled", disabled: true, lateral: 0.5, forward: -1.0, axes: Vec3::ZERO },
        Case { name: "disabled, large", disabled: true, lateral: 3.0, forward: 7.0, axes: Vec3::ZERO },
        Case { name: "disabled, none", disabled: true, lateral: 0.0, forward: 0.0, axes: Vec3::ZERO },
        Case { name: "as given", disabled: false, lateral: 0.5, forward: -1.0, axes: Vec3::new(0.5, -1.0, 0.0) },
        Case { name: "small", disabled: false, lateral: 0.1, forward: 0.2, axes: Vec3::new(0.1, 0.2, 0.0) },
        Case { name: "not clamped or normalized", disabled: false, lateral: 3.0, forward: 4.0, axes: Vec3::new(3.0, 4.0, 0.0) },
        Case { name: "negative", disabled: false, lateral: -2.0, forward: 0.0, axes: Vec3::new(-2.0, 0.0, 0.0) },
        Case { name: "no height", disabled: false, lateral: 1.0, forward: 1.0, axes: Vec3::new(1.0, 1.0, 0.0) },
    ];
    for case in cases {
        assert_eq!(
            analog_axes(case.disabled, case.lateral, case.forward),
            case.axes,
            "{}",
            case.name
        );
    }
}

/// When the keys and the stick are read together, the steering shall immediately take the keys' direction, and the
/// stick's only where no key gives one. [GameModeExplore::Update 0x00763C10, 0x00763CD0]
#[test]
fn the_keys_come_before_the_stick() {
    let stick = analog_axes(false, 0.5, -1.0);
    assert_eq!(steering_input(Vec3::ZERO, stick), Vec3::new(0.5, -1.0, 0.0));
    assert_eq!(steering_input(Vec3::Y, stick), Vec3::Y);
    assert_eq!(steering_input(Vec3::ZERO, analog_axes(true, 0.5, -1.0)), Vec3::ZERO);
}

/// Whenever the act button is held without free look and the mouse's x is not 0, or input 26 or 27 is held, the
/// steering shall count the camera as turned. [GameModeExplore::Update 0x00763E71-0x00763F0B]
#[test]
fn the_camera_is_turned_by_the_act_button_and_the_mouse_or_its_keys() {
    struct Case {
        name: &'static str,
        act: bool,
        free_look: bool,
        mouse_x: i32,
        left: bool,
        right: bool,
        turning: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "act and the mouse right", act: true, free_look: false, mouse_x: 1, left: false, right: false, turning: true },
        Case { name: "act and the mouse left", act: true, free_look: false, mouse_x: -3, left: false, right: false, turning: true },
        Case { name: "act, no mouse x", act: true, free_look: false, mouse_x: 0, left: false, right: false, turning: false },
        Case { name: "act in free look", act: true, free_look: true, mouse_x: 1, left: false, right: false, turning: false },
        Case { name: "the mouse without act", act: false, free_look: false, mouse_x: 1, left: false, right: false, turning: false },
        Case { name: "input 26", act: false, free_look: true, mouse_x: 0, left: true, right: false, turning: true },
        Case { name: "input 27", act: false, free_look: true, mouse_x: 0, left: false, right: true, turning: true },
        Case { name: "nothing", act: false, free_look: false, mouse_x: 0, left: false, right: false, turning: false },
    ];
    for case in cases {
        let got = turning_camera(case.act, case.free_look, case.mouse_x, case.left, case.right);
        assert_eq!(got, case.turning, "{}", case.name);
    }
}

/// When the camera's turn ends, the steering shall turn a standing leader only if the camera and its facing are more
/// than 90 degrees apart, wrapped, a NaN never. [GameModeExplore::Update 0x00763FCA-0x00763FD5]
#[test]
fn a_leader_is_turned_to_the_camera_only_past_ninety_degrees() {
    struct Case {
        name: &'static str,
        camera: f32,
        facing: f32,
        turns: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "90 itself is within", camera: 0.0, facing: 90.0, turns: false },
        Case { name: "91", camera: 0.0, facing: 91.0, turns: true },
        Case { name: "170 and -170 are 20 apart", camera: 170.0, facing: -170.0, turns: false },
        Case { name: "-100 and 100 are 160 apart", camera: -100.0, facing: 100.0, turns: true },
        Case { name: "179 apart", camera: 0.0, facing: -179.0, turns: true },
        Case { name: "a NaN facing", camera: 0.0, facing: f32::NAN, turns: false },
        Case { name: "a NaN camera", camera: f32::NAN, facing: 0.0, turns: false },
    ];
    for case in cases {
        assert_eq!(turns_to_camera(case.camera, case.facing), case.turns, "{}", case.name);
    }
}

/// When the camera latch is updated, the steering shall answer a turn only when the latch was set, the camera is not
/// turning, the angle is past 90 and the leader stands, in this order of tests. [GameModeExplore::Update
/// 0x00763E5B-0x00764008]
#[test]
fn the_camera_latch_turns_the_leader_once_a_camera_turn_ends_with_it_standing() {
    struct Case {
        name: &'static str,
        latch: bool,
        reset: bool,
        turning: bool,
        past: bool,
        moving: bool,
        turns: bool,
        latch_after: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the reset clears the latch, turns nothing", latch: true, reset: true, turning: false, past: true, moving: false, turns: false, latch_after: false },
        Case { name: "the reset: turning sets nothing", latch: false, reset: true, turning: true, past: true, moving: false, turns: false, latch_after: false },
        Case { name: "turning sets the latch", latch: false, reset: false, turning: true, past: true, moving: false, turns: false, latch_after: true },
        Case { name: "still turning keeps it", latch: true, reset: false, turning: true, past: true, moving: false, turns: false, latch_after: true },
        Case { name: "no latch, no turn", latch: false, reset: false, turning: false, past: true, moving: false, turns: false, latch_after: false },
        Case { name: "past 90 but moving: set again", latch: true, reset: false, turning: false, past: true, moving: true, turns: false, latch_after: true },
        Case { name: "past 90 and standing: turned", latch: true, reset: false, turning: false, past: true, moving: false, turns: true, latch_after: false },
        Case { name: "within 90 standing: cleared", latch: true, reset: false, turning: false, past: false, moving: false, turns: false, latch_after: false },
        Case { name: "within 90 moving: cleared", latch: true, reset: false, turning: false, past: false, moving: true, turns: false, latch_after: false },
    ];
    for case in cases {
        let mut latch = case.latch;
        let turns = camera_latch(&mut latch, case.reset, case.turning, case.past, case.moving);
        assert_eq!((turns, latch), (case.turns, case.latch_after), "{}", case.name);
    }
    // The reset (0x0070AB00 sets it, nothing clears it) keeps every later update from turning; without it the same
    // frames turn the leader twice.
    let frames = [
        (true, true, false),
        (false, true, true),
        (false, true, false),
        (true, true, false),
        (false, true, false),
    ];
    let turns = |reset: bool| {
        let mut latch = false;
        frames
            .iter()
            .filter(|&&(turning, past, moving)| camera_latch(&mut latch, reset, turning, past, moving))
            .count()
    };
    assert_eq!((turns(true), turns(false)), (0, 2));
}

/// When a turn command is queued for an angle, the drive shall immediately aim it at FromAngle of the angle to the bit,
/// with no other datum. [QueueTurnCommand 0x006A22D0: 0x006A230D-0x006A238C, the negated radians, their sine and cosine
/// each rounded to a float, z 0]
#[test]
fn a_queued_turn_is_aimed_at_the_angles_way() {
    // 0x006A2330 uses the game's conversion factor (0x00AF14C0). Its quarter turn has a small y component.
    for (angle, direction) in [
        (0.0, Vec3::Y),
        (30.0, Vec3::new(-0.499_999_64, 0.866_025_6, 0.0)),
        (90.0, Vec3::new(-1.0, 1.148_381_6e-6, 0.0)),
        (-135.0, Vec3::new(0.707_107_96, -0.707_105_6, 0.0)),
        (180.0, Vec3::new(-2.296_763_1e-6, -1.0, 0.0)),
    ] {
        let mut w = World::default();
        let c = driver(&mut w);
        assert!(on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, angle)));
        let turn = &w.orders(c).unwrap().commands[0];
        assert_eq!(turn.vectors, [direction], "angle {angle}");
        assert!(turn.ints.is_empty() && turn.floats.is_empty() && turn.objects.is_empty());
    }
}

/// When a turn command is asked, the drive shall immediately queue one engine turn (not static, not the player's) and
/// answer true, unless a command is under way, when it queues nothing and answers false. [QueueTurnCommand 0x006A22D0:
/// 0x006A2307, 0x006A23AA-0x006A23C5]
#[test]
fn a_turn_is_queued_unless_a_command_is_under_way() {
    struct Case {
        name: &'static str,
        current: Option<CommandData>,
        queued: Option<CommandData>,
        answer: bool,
        kinds: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "idle: one turn", current: None, queued: None, answer: true, kinds: &[TURN] },
        Case { name: "a command queued, none begun: behind it", current: None, queued: Some(wait()), answer: true, kinds: &[WAIT, TURN] },
        Case { name: "a command under way: nothing", current: Some(wait()), queued: None, answer: false, kinds: &[] },
    ];
    for case in cases {
        let mut w = World::default();
        let c = driver(&mut w);
        let o = w.orders_mut(c).unwrap();
        o.current = case.current.clone();
        o.commands.extend(case.queued.clone());
        assert_eq!(
            on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, 30.0)),
            case.answer,
            "{}",
            case.name
        );
        assert_eq!(queued_kinds(&w, c), case.kinds, "{}", case.name);
        assert_eq!(w.orders(c).unwrap().current, case.current, "{}", case.name);
    }
    let mut w = World::default();
    let c = driver(&mut w);
    on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, -45.0));
    let turn = &w.orders(c).unwrap().commands[0];
    assert!(!turn.is_static && !turn.player_issued);
    assert_ne!(turn.id, 0, "QueueCommand numbers it");
    assert_eq!(
        crate::game::commands::current_command_type(&w, c),
        0,
        "it waits for the creature's step"
    );
}

/// When a leader is turned to an angle, the drive shall immediately re-aim the first queued turn at FromAngle of it if
/// no turn is under way, else queue a turn as QueueTurnCommand does. [TurnToAngle 0x006ADE40: 0x006ADEA3-0x006ADF5F]
#[test]
fn turning_to_an_angle_re_aims_the_first_queued_turn_or_queues_one() {
    struct Case {
        name: &'static str,
        current: Option<CommandData>,
        queued: Vec<CommandData>,
        after: Vec<CommandData>,
    }
    let to = command_turn(0.0);
    let aimed = |v: Vec3| CommandData {
        vectors: vec![v],
        ..command_turn(0.0)
    };
    let way = Vec3::from_angle(60.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "no command: a turn queued", current: None, queued: vec![], after: vec![aimed(way)] },
        Case { name: "a turn queued first, none begun: re-aimed", current: None, queued: vec![command_turn(0.0)], after: vec![aimed(way)] },
        Case { name: "behind a queued Wait: re-aimed, nothing queued", current: None, queued: vec![wait(), command_turn(0.0)], after: vec![wait(), aimed(way)] },
        Case { name: "only the first queued turn", current: None, queued: vec![wait(), command_turn(10.0), command_turn(20.0)], after: vec![wait(), aimed(way), command_turn(20.0)] },
        Case { name: "behind a command under way: re-aimed", current: Some(wait()), queued: vec![command_turn(10.0)], after: vec![aimed(way)] },
        Case { name: "a turn under way: left, and none queued", current: Some(to.clone()), queued: vec![], after: vec![] },
        Case { name: "a turn under way: the turn behind it kept", current: Some(to), queued: vec![command_turn(10.0)], after: vec![command_turn(10.0)] },
        Case { name: "a command under way, no turn: nothing", current: Some(wait()), queued: vec![wait()], after: vec![wait()] },
    ];
    for case in cases {
        let mut w = World::default();
        let c = driver(&mut w);
        w.orders_mut(c).unwrap().current = case.current.clone();
        w.orders_mut(c).unwrap().commands.extend(case.queued.iter().cloned());
        on_game(&mut w, None, |f| turn_to_angle(&mut f.game, c, 60.0));
        let o = w.orders(c).unwrap();
        assert_eq!(
            o.current, case.current,
            "{}: the command under way untouched",
            case.name
        );
        let got: Vec<(i32, Vec<Vec3>)> = o.commands.iter().map(|q| (q.kind, q.vectors.clone())).collect();
        let want: Vec<(i32, Vec<Vec3>)> = case.after.iter().map(|q| (q.kind, q.vectors.clone())).collect();
        assert_eq!(got, want, "{}", case.name);
    }
    // Re-aimed to the bit for any angle.
    for angle in [0.0f32, 90.0, -135.0, 180.0] {
        let mut w = World::default();
        let c = driver(&mut w);
        w.orders_mut(c).unwrap().commands.extend([wait(), command_turn(10.0)]);
        on_game(&mut w, None, |f| turn_to_angle(&mut f.game, c, angle));
        assert_eq!(
            w.orders(c).unwrap().commands[1].vectors,
            [Vec3::from_angle(angle)],
            "angle {angle}"
        );
    }
}

/// GOG DriveStart copies the order to sub-action 16. Only the copy changes on a turn.
#[test]
fn saving_a_refreshed_drive_preserves_the_order_and_live_input_separately() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    first_run(&mut w, c, steer(90.0, true));
    let moved = Vec3::new(0.5, 2.0, 0.0);
    w.place_mut(c).unwrap().position = moved;
    run(&mut w, c, Motion::Moving).unwrap();
    steer_drive(&mut w, c, 0.0, steer(30.0, false));
    let (_, order, steps) = w.saved_commands(c, &|_, _| None);
    let order = order.unwrap();
    let steps = steps.unwrap();
    assert_eq!(order.data.floats(), [90.0, 90.0, 0.0]);
    assert_eq!(order.data.flags(), [0, 1]);
    assert_eq!(order.data.vectors(), [Vec3::new(1.0, 2.0, 0.0)]);
    let step = &steps[0];
    assert_eq!(step.kind, 16);
    assert_eq!(step.data.ints(), [0, 0, 2]);
    assert_eq!(step.data.flags(), [1, 0, 1]);
    assert_eq!(step.data.floats(), [30.0, 30.0, 0.0]);
    assert_eq!(step.data.vectors(), [moved]);
    w.load_commands(c, Some(&order), &[], Some(steps));
    let body = run(&mut w, c, Motion::Idle).unwrap();
    assert!(body.weapon_modes.is_empty());
    assert!(!body.controller.running);
    assert_eq!(
        body.controller.driving(),
        Some(Vec3::from_angle(30.0).xy().normalized())
    );
}

/// A native save taken mid-run has flag 0 clear on the command and set on its step.
/// PlaceParty has stopped the controller. With no refresh Drive finishes without another stride.
#[test]
fn loading_a_started_drive_without_input_does_not_restart_movement() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    let order = CommandData {
        kind: DRIVE,
        player_issued: true,
        flags: vec![false, true],
        floats: vec![90.0, 90.0, 0.0],
        ..Default::default()
    }
    .to_saved();
    let mut step = crate::game::commands::Subaction {
        kind: 16,
        data: order.data.clone(),
        ..Default::default()
    };
    step.data.set_int(MOVEMENT_MODE, 2);
    step.data.set_flag(FLAG_STARTED, 1);
    w.load_commands(c, Some(&order), &[], Some(vec![step]));
    let body = run(&mut w, c, Motion::Idle).unwrap();
    assert!(body.controller.driving().is_none());
    assert!(body.weapon_modes.is_empty());
    assert!(w.finished(c));
}

/// Paragon used to put the running step on the command and leave the step empty.
#[test]
fn a_legacy_drive_migrates_the_live_input_before_the_first_step() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    let mut order = CommandData {
        kind: DRIVE,
        floats: vec![180.0, 180.0, 0.0],
        ..Default::default()
    };
    order.set_int(MOVEMENT_MODE, 2);
    order.set_flag(FLAG_STARTED, true);
    let step = crate::game::commands::Subaction {
        kind: 16,
        ..Default::default()
    };
    w.restore_commands(c, Some(order), vec![], Some(vec![step]));
    assert_eq!(live(&w, c).floats()[0], 180.0);
    let body = run(&mut w, c, Motion::Idle).unwrap();
    assert!(body.controller.driving().is_none());
    assert!(body.weapon_modes.is_empty());
    assert!(w.finished(c));
}

/// GetParty reads the player, regardless of the actor's membership (0x006A2CC0).
#[test]
fn an_outsider_with_a_saved_drive_cannot_take_the_players_input() {
    let mut w = World::default();
    controlled_driver(&mut w);
    let c = driver(&mut w);
    steered(&mut w, c, steer(90.0, true));
    let body = run(&mut w, c, Motion::Idle).unwrap();
    assert!(body.controller.driving().is_none());
    assert!(w.finished(c));
}
