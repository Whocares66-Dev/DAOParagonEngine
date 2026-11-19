//! The keys' drive: the command the steering queues or refreshes (`CCCreature::SteerDrive` 0x006ADCF0,
//! `QueueDriveCommand` 0x006A21C0), its start (`Commands::DriveStart` 0x00745870), the sub-action that gives the
//! controller its direction each frame (`CSSubActionHandler::Drive` 0x007A8C20), the keys' and the stick's input
//! (`GameModeExplore::Update`'s steering block, 0x00763C10-0x00763CD0), and the turn toward the camera of a standing
//! leader (`TurnToAngle` 0x006ADE40, `QueueTurnCommand` 0x006A22D0, the camera latch 0x00763E5B-0x00764008).

use super::*;
use crate::ai::drive::steering::STEERING_WRAP_MIN;
use crate::ai::drive::{
    DRIVE, FLAG_REFRESHED, FLAG_STARTED, FLIP_SIDE_ANGLE, IDLE_TURN, MOVEMENT_MODE, Mover as Driven, Steer, Step,
    analog_axes, camera_latch, drive, drive_start, movement_mode, queue_turn_command, steer_drive, steering_input,
    turn_to_angle, turning_camera, turns_to_camera,
};
use crate::game::commands::{CommandData, FLAG_RUN, MOVE_TO_LOCATION, SUCCESSFUL, TURN, command_turn};

/// A steering whose facing is its heading, no camera yaw.
fn steer(heading: f32, run: bool) -> Steer {
    Steer {
        heading,
        facing: heading,
        yaw: 0.0,
        run,
    }
}

/// A creature at (1, 2, 0) in an area of its own.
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

/// One run of `c`'s drive with the controller in `mover`'s state.
fn run(w: &mut World, c: u32, mover: Driven) -> Option<Step> {
    on_game(w, None, |f| drive(&mut f.game, c, mover))
}

/// A drive steered, begun and run once (its first run) with the controller idle.
fn first_run(w: &mut World, c: u32, s: Steer) {
    steered(w, c, s);
    assert!(run(w, c, Driven::Idle).unwrap().apply.is_some());
}

/// The command under way on `c`.
fn current(w: &World, c: u32) -> CommandData {
    w.get(c).unwrap().current.clone().expect("a command under way")
}

/// The follow timer `ForceReplan` (0x0062EB90) leaves.
fn replanned_timer() -> f32 {
    let mut w = World::default();
    crate::game::party::follow::replan(&mut w);
    w.party_state.follow.timer
}

/// When the steering asks a drive, the drive shall immediately flip the formation's side if the creature's facing,
/// wrapped into 0..360, is more than 90 degrees from the heading. [CCCreature::SteerDrive 0x006ADCF0: 0x006ADD0F-0x006ADD4F]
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
        Case { name: "the wrap's least", facing: STEERING_WRAP_MIN, heading: 0.0, flips: false },
        Case { name: "60 degrees", facing: 0.0, heading: 60.0, flips: false },
        Case { name: "90 itself does not", facing: 0.0, heading: FLIP_SIDE_ANGLE, flips: false },
        Case { name: "90.5 does", facing: 0.0, heading: FLIP_SIDE_ANGLE + 0.5, flips: true },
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
        w.party_state.follow.since_flip = 10.0;
        steer_drive(&mut w, a, case.facing, steer(case.heading, false));
        assert_eq!(w.party_state.follow.swapped, case.flips, "{}", case.name);
    }
    // A drive under way being refreshed flips too, before the commands are looked at.
    let mut w = World::default();
    let a = driver(&mut w);
    steered(&mut w, a, steer(0.0, false));
    w.party_state.follow.since_flip = 10.0;
    steer_drive(&mut w, a, 0.0, steer(180.0, false));
    assert!(w.party_state.follow.swapped);
    assert_eq!(current(&w, a).floats[0], 180.0);
}

/// When the steering asks a drive while one is under way, the drive shall immediately write the heading, facing and
/// yaw into floats 0 to 2, the run into flag 1, set flag 2 and queue nothing. [CCCreature::SteerDrive 0x006ADCF0:
/// 0x006ADDBD-0x006ADE05]
#[test]
fn a_drive_under_way_is_refreshed_in_place() {
    let mut w = World::default();
    let a = driver(&mut w);
    steered(&mut w, a, steer(0.0, true));
    let id = current(&w, a).id;
    // As `Drive`'s first run leaves it (0x007A8DC2's block): flag 0 set, flag 2 clear.
    let c = w.get_mut(a).unwrap().current.as_mut().unwrap();
    c.set_flag(FLAG_STARTED, true);
    c.set_flag(FLAG_REFRESHED, false);
    steer_drive(
        &mut w,
        a,
        30.0,
        Steer {
            heading: 30.0,
            facing: 40.0,
            yaw: 50.0,
            run: false,
        },
    );
    assert!(w.get(a).unwrap().commands.is_empty(), "nothing queued");
    let c = current(&w, a);
    assert_eq!((c.id, c.kind, c.floats.clone()), (id, DRIVE, vec![30.0, 40.0, 50.0]));
    assert!(!c.flag(FLAG_RUN), "the run as given, clear too");
    assert!(
        c.flag(FLAG_REFRESHED) && c.flag(FLAG_STARTED),
        "flag 2 set, flag 0 untouched"
    );
    // Refreshed twice: the last steering wins, nothing stacks.
    steer_drive(&mut w, a, 0.0, steer(40.0, true));
    let c = current(&w, a);
    assert_eq!(c.floats[0], 40.0);
    assert!(c.flag(FLAG_RUN) && w.get(a).unwrap().commands.is_empty());
}

/// When the steering asks a drive and no drive is under way, the drive shall immediately hard-clear the queue and queue
/// a new player's drive: floats (heading, facing, yaw), flag 0 clear, flag 1 the run. [CCCreature::SteerDrive 0x006ADCF0:
/// 0x006ADD5E-0x006ADE33; QueueDriveCommand 0x006A21C0]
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
    let cases = [
        Case {
            name: "no command",
            before: Before::Nothing,
        },
        Case {
            name: "a drive queued and not begun: replaced, not refreshed",
            before: Before::DriveQueued,
        },
        Case {
            name: "a Wait begun and one queued: the queue cleared",
            before: Before::WaitBegun,
        },
    ];
    let wait = CommandData {
        kind: crate::game::commands::WAIT,
        ..CommandData::default()
    };
    for case in cases {
        let mut w = World::default();
        let a = driver(&mut w);
        let earlier = match case.before {
            Before::Nothing => None,
            Before::DriveQueued => {
                steer_drive(&mut w, a, 0.0, steer(10.0, false));
                Some(w.get(a).unwrap().commands[0].id)
            }
            Before::WaitBegun => {
                let o = w.get_mut(a).unwrap();
                o.commands.push_back(wait.clone());
                o.commands.push_back(wait.clone());
                let _ = w.start_next(a, &crate::game::NoTables);
                None
            }
        };
        steer_drive(
            &mut w,
            a,
            30.0,
            Steer {
                heading: 30.0,
                facing: 40.0,
                yaw: 50.0,
                run: true,
            },
        );
        let o = w.get(a).unwrap();
        assert_eq!(o.commands.len(), 1, "{}", case.name);
        let c = &o.commands[0];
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
        let begun_untouched = o
            .current
            .as_ref()
            .is_none_or(|q| q.kind == crate::game::commands::WAIT && q.floats.is_empty());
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
    w.complete(a, SUCCESSFUL);
    assert!(w.finished(a));
    let before = w.get(a).unwrap().current.clone();
    steer_drive(&mut w, a, 0.0, steer(20.0, true));
    assert_eq!(w.get(a).unwrap().current, before);
    assert!(w.get(a).unwrap().commands.is_empty());
}

/// When a creature's drive starts, the drive shall immediately begin it on the command's own data, its integer 2 the
/// movement mode: 1 in combat or with weapons drawn, else 2. [Commands::DriveStart 0x00745870: 0x007458C9-0x007458FA;
/// GetMovementMode 0x00745250; the template's WeaponsDrawn]
#[test]
fn a_creatures_drive_begins_on_its_data_with_the_movement_mode() {
    struct Case {
        name: &'static str,
        combat: bool,
        drawn: bool,
        mode: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "out of combat, sheathed", combat: false, drawn: false, mode: 2 },
        Case { name: "out of combat, the template draws", combat: false, drawn: true, mode: 1 },
        Case { name: "in combat", combat: true, drawn: false, mode: 1 },
        Case { name: "in combat, drawn", combat: true, drawn: true, mode: 1 },
    ];
    for case in cases {
        let mut w = World::default();
        let a = driver(&mut w);
        let combat = &mut crate::test_support::creature_data_mut(w.get_mut(a).unwrap()).combat;
        if case.combat {
            combat.set_state(crate::game::combat::combat_data::CombatState::InCombat);
        }
        combat.set_keeps_weapons_drawn(case.drawn);
        assert_eq!(movement_mode(case.combat, case.drawn), case.mode, "{}", case.name);
        steer_drive(
            &mut w,
            a,
            30.0,
            Steer {
                heading: 30.0,
                facing: 40.0,
                yaw: 50.0,
                run: true,
            },
        );
        let queued = w.get(a).unwrap().commands[0].clone();
        let begun = w
            .start_next(a, &crate::game::NoTables)
            .cloned()
            .expect("a creature's drive is under way");
        assert!(!w.finished(a), "{}", case.name);
        assert_eq!(
            (begun.id, begun.kind, begun.floats.clone()),
            (queued.id, DRIVE, vec![30.0, 40.0, 50.0])
        );
        assert_eq!(begun.flags, queued.flags, "{}", case.name);
        assert_eq!(begun.ints.len(), MOVEMENT_MODE + 1, "{}", case.name);
        assert_eq!(begun.ints, [0, 0, case.mode], "{}", case.name);
        let mut c = CommandData {
            kind: DRIVE,
            ..CommandData::default()
        };
        drive_start(&w, a, &mut c);
        assert_eq!(c.ints, [0, 0, case.mode], "{}: drive_start itself", case.name);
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
    assert!(run(&mut w, p, Driven::Idle).is_none());
}

/// Whenever no drive is under way (no command, one queued and not begun, another under way), the drive shall never
/// step. [CSSubActionHandler::Drive 0x007A8C20, sub-action 16]
#[test]
fn the_drive_steps_only_while_a_drive_is_under_way() {
    let mut w = World::default();
    let c = driver(&mut w);
    assert!(run(&mut w, c, Driven::Idle).is_none(), "no command");
    steer_drive(&mut w, c, 0.0, steer(0.0, false));
    assert!(run(&mut w, c, Driven::Idle).is_none(), "queued, not under way");
    let mut w = World::default();
    let c = driver(&mut w);
    w.add_command(
        c,
        CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        },
    );
    let _ = w.start_next(c, &crate::game::NoTables);
    assert!(run(&mut w, c, Driven::Moving).is_none(), "a Wait under way");
    assert_eq!(current(&w, c).kind, crate::game::commands::WAIT);
}

/// If the creature's effects disable its movement, then the drive shall immediately fail with -8: nothing given, and no
/// first run's replan. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8C89-0x007A8C92]
#[test]
fn a_creature_held_from_moving_fails_its_drive_at_once() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    steered(&mut w, c, steer(0.0, true));
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
        ..Default::default()
    });
    w.party_state.follow.timer = -1.0;
    assert!(run(&mut w, c, Driven::Idle).is_none());
    assert!(
        w.get(c).unwrap().current.is_none(),
        "the failure ends the drive at once"
    );
    assert!(!w.finished(c));
    assert_eq!(w.party_state.follow.timer, -1.0, "no replan");
}

/// When a drive first runs, the drive shall immediately give the direction though idle, set flag 0, name the weapon
/// state its start stored and ask a replan, no later run naming or replanning. [CSSubActionHandler::Drive 0x007A8C20:
/// 0x007A8D5B, 0x007A8DC2-0x007A8E1F]
#[test]
fn a_drives_first_run_gives_the_direction_the_weapon_state_and_a_replan() {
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
    use crate::game::combat::combat_data::CombatState;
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
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_state(state(case.start_in_combat));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_keeps_weapons_drawn(case.drawn);
        steered(&mut w, c, steer(45.0, false));
        assert!(!current(&w, c).flag(FLAG_STARTED));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_state(state(case.run_in_combat));
        w.party_state.follow.timer = -1.0;
        let first = run(&mut w, c, Driven::Idle).unwrap();
        assert!(
            first.apply.is_some() && !first.ended,
            "{}: given, so set moving",
            case.name
        );
        assert_eq!(first.weapon_mode, Some(case.weapon_mode), "{}", case.name);
        assert!(current(&w, c).flag(FLAG_STARTED), "{}", case.name);
        assert_eq!(w.party_state.follow.timer, replanned_timer(), "{}", case.name);
        w.party_state.follow.timer = -1.0;
        let later = run(&mut w, c, Driven::Moving).unwrap();
        assert_eq!(
            (later.weapon_mode, w.party_state.follow.timer),
            (None, -1.0),
            "{}",
            case.name
        );
        let stopping = run(&mut w, c, Driven::Stopping).unwrap();
        assert!(stopping.apply.is_none(), "{}: no refresh, not moving", case.name);
    }
}

/// When a drive under way was refreshed, the drive shall at its next run give the controller the new direction once,
/// whatever the controller's state, and clear flag 2. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8D59, 0x007A8D81]
#[test]
fn a_refresh_is_given_once_at_the_next_run() {
    for mover in [Driven::Stopping, Driven::Turning, Driven::Idle] {
        let mut w = World::default();
        let c = controlled_driver(&mut w);
        first_run(&mut w, c, steer(0.0, false));
        steer_drive(&mut w, c, 0.0, steer(90.0, true));
        assert!(current(&w, c).flag(FLAG_REFRESHED));
        let step = run(&mut w, c, mover).unwrap();
        let apply = step.apply.expect("the refresh is given");
        assert_eq!(
            (apply.direction, apply.run, step.ended),
            (Vec3::from_angle(90.0).xy(), true, false),
            "{mover:?}"
        );
        assert!(!current(&w, c).flag(FLAG_REFRESHED), "{mover:?}");
        assert!(
            run(&mut w, c, Driven::Stopping).unwrap().apply.is_none(),
            "{mover:?}: once"
        );
    }
}

/// Whenever the controller moves (state 1 or 2), the drive shall at each run give it the direction, and while it stops or
/// turns (3, 4) give none and go on. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8D67-0x007A8D6F]
#[test]
fn a_moving_controller_is_given_the_direction_each_run() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    first_run(&mut w, c, steer(0.0, false));
    for _ in 0..3 {
        assert!(run(&mut w, c, Driven::Moving).unwrap().apply.is_some());
    }
    for mover in [Driven::Stopping, Driven::Turning] {
        let step = run(&mut w, c, mover).unwrap();
        assert!(step.apply.is_none() && !step.ended, "{mover:?}");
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
    let apply = run(&mut w, c, Driven::Idle).unwrap().apply.unwrap();
    assert_eq!(
        (apply.direction, apply.facing, apply.run),
        (Vec3::from_angle(30.0).xy(), Vec3::from_angle(-60.0).xy(), true)
    );
    steer_drive(&mut w, c, 30.0, Steer { run: false, ..s });
    assert!(!run(&mut w, c, Driven::Moving).unwrap().apply.unwrap().run);
    // The first steering's heading 90 is the way (-1, 0).
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    steered(&mut w, c, steer(90.0, true));
    let d = run(&mut w, c, Driven::Idle).unwrap().apply.unwrap().direction;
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
        run(&mut w, c, Driven::Moving).unwrap().apply.is_none(),
        "first run, not controlled"
    );
    steer_drive(&mut w, c, 0.0, steer(10.0, false));
    assert!(
        run(&mut w, c, Driven::Moving).unwrap().apply.is_none(),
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
    let step = run(&mut w, c, Driven::Stopping).unwrap();
    assert!(step.apply.is_none());
    assert_eq!(step.direction, Vec3::from_angle(120.0).xy());
}

/// When the drive's call meets an idle party member in the driver's way, the in-the-way handler shall immediately push it
/// aside as for a walk, and leave a creature it cannot push to the capsule. [CSSubActionHandler::Drive 0x007A8C20 at
/// 0x007A8F3A; HandleCreaturesInTheWay 0x007A3810]
#[test]
fn the_drive_pushes_an_idle_member_in_its_way_aside() {
    let mut w = World::default();
    let walker = member(&mut w, Vec3::ZERO);
    w.party_state.selection.put(&[walker]);
    let at = Vec3::ZERO;
    let one = member(&mut w, Vec3::new(0.0, 0.3, 0.0));
    let stranger = creature(&mut w, Vec3::new(0.05, 0.3, 0.0));
    rebuild_trees(&mut w);
    let tables = PushTables::even();
    on_game(&mut w, Some(&tables), |f| {
        crate::ai::in_way::drive(f, walker, at, Vec3::Y, &|_, _| false, &|_, _, _| true)
    });
    assert_eq!(queued_kinds(&w, one), [MOVE_TO_LOCATION]);
    assert!(
        queued_kinds(&w, stranger).is_empty(),
        "a stranger is left to the capsule"
    );
}

/// When the controller is idle and nothing was given at this run, the drive shall immediately end with success and ask
/// the party to replan; a finished drive runs no more. [CSSubActionHandler::Drive 0x007A8C20: 0x007A8F50-0x007A8F89]
#[test]
fn an_idle_controller_given_nothing_ends_the_drive() {
    let mut w = World::default();
    let c = controlled_driver(&mut w);
    first_run(&mut w, c, steer(0.0, false));
    steer_drive(&mut w, c, 0.0, steer(10.0, false));
    let given = run(&mut w, c, Driven::Idle).unwrap();
    assert!(
        given.apply.is_some() && !given.ended,
        "idle but given: set moving, goes on"
    );
    assert!(!w.finished(c));
    w.party_state.follow.timer = -1.0;
    let last = run(&mut w, c, Driven::Idle).unwrap();
    assert!(last.apply.is_none() && last.ended);
    assert!(w.finished(c), "a success: finished, ended at the next step");
    assert_eq!(w.party_state.follow.timer, replanned_timer());
    assert!(run(&mut w, c, Driven::Idle).is_none(), "a finished drive runs no more");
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

/// When the camera's turn ends, the steering shall turn a standing leader only if the camera and its facing are more than
/// 90 degrees apart, wrapped, a NaN never. [GameModeExplore::Update 0x00763FCA-0x00763FD5]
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
        Case { name: "90 itself is within", camera: 0.0, facing: IDLE_TURN, turns: false },
        Case { name: "91", camera: 0.0, facing: IDLE_TURN + 1.0, turns: true },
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

/// A creature in an area of its own at the origin, for the turns.
fn turner(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// A Wait command.
fn wait() -> CommandData {
    CommandData {
        kind: crate::game::commands::WAIT,
        ..CommandData::default()
    }
}

/// When a turn command is queued for an angle, the drive shall immediately aim it at FromAngle of the angle to the bit,
/// with no other datum. [QueueTurnCommand 0x006A22D0: 0x006A230D-0x006A238C, the negated radians, their sine and cosine
/// each rounded to a float, z 0]
#[test]
fn a_queued_turn_is_aimed_at_the_angles_way() {
    for angle in [0.0f32, 30.0, 90.0, -135.0, 180.0] {
        let mut w = World::default();
        let c = turner(&mut w);
        assert!(on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, angle)));
        let radians = (-f64::from(angle) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        let (s, co) = f64::from(radians).sin_cos();
        let turn = &w.get(c).unwrap().commands[0];
        assert_eq!(turn.vectors, [Vec3::new(s as f32, co as f32, 0.0)], "angle {angle}");
        assert_eq!(turn.vectors, [Vec3::from_angle(angle)], "angle {angle}");
        assert!(turn.ints.is_empty() && turn.floats.is_empty() && turn.objects.is_empty() && turn.location.is_none());
    }
    let west = Vec3::from_angle(90.0);
    assert!(
        (west.x + 1.0).abs() < 1e-5 && west.y.abs() < 1e-5 && west.z == 0.0,
        "90 degrees is (-1, 0, 0)"
    );
    let mut w = World::default();
    let c = turner(&mut w);
    on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, 0.0));
    assert_eq!(w.get(c).unwrap().commands[0].vectors, [Vec3::Y]);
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
    let cases = [
        Case {
            name: "idle: one turn",
            current: None,
            queued: None,
            answer: true,
            kinds: &[TURN],
        },
        Case {
            name: "a command queued, none begun: behind it",
            current: None,
            queued: Some(wait()),
            answer: true,
            kinds: &[crate::game::commands::WAIT, TURN],
        },
        Case {
            name: "a command under way: nothing",
            current: Some(wait()),
            queued: None,
            answer: false,
            kinds: &[],
        },
    ];
    for case in cases {
        let mut w = World::default();
        let c = turner(&mut w);
        let o = w.get_mut(c).unwrap();
        o.current = case.current.clone();
        o.commands.extend(case.queued.clone());
        assert_eq!(
            on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, 30.0)),
            case.answer,
            "{}",
            case.name
        );
        assert_eq!(queued_kinds(&w, c), case.kinds, "{}", case.name);
        assert_eq!(w.get(c).unwrap().current, case.current, "{}", case.name);
    }
    let mut w = World::default();
    let c = turner(&mut w);
    on_game(&mut w, None, |f| queue_turn_command(&mut f.game, c, -45.0));
    let turn = &w.get(c).unwrap().commands[0];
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
    let cases = [
        Case {
            name: "no command: a turn queued",
            current: None,
            queued: vec![],
            after: vec![aimed(way)],
        },
        Case {
            name: "a turn queued first, none begun: re-aimed",
            current: None,
            queued: vec![command_turn(0.0)],
            after: vec![aimed(way)],
        },
        Case {
            name: "behind a queued Wait: re-aimed, nothing queued",
            current: None,
            queued: vec![wait(), command_turn(0.0)],
            after: vec![wait(), aimed(way)],
        },
        Case {
            name: "only the first queued turn",
            current: None,
            queued: vec![wait(), command_turn(10.0), command_turn(20.0)],
            after: vec![wait(), aimed(way), command_turn(20.0)],
        },
        Case {
            name: "behind a command under way: re-aimed",
            current: Some(wait()),
            queued: vec![command_turn(10.0)],
            after: vec![aimed(way)],
        },
        Case {
            name: "a turn under way: left, and none queued",
            current: Some(to.clone()),
            queued: vec![],
            after: vec![],
        },
        Case {
            name: "a turn under way: the turn behind it kept",
            current: Some(to.clone()),
            queued: vec![command_turn(10.0)],
            after: vec![command_turn(10.0)],
        },
        Case {
            name: "a command under way, no turn: nothing",
            current: Some(wait()),
            queued: vec![wait()],
            after: vec![wait()],
        },
    ];
    for case in cases {
        let mut w = World::default();
        let c = turner(&mut w);
        let o = w.get_mut(c).unwrap();
        o.current = case.current.clone();
        o.commands.extend(case.queued.iter().cloned());
        on_game(&mut w, None, |f| turn_to_angle(&mut f.game, c, 60.0));
        let o = w.get(c).unwrap();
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
        let c = turner(&mut w);
        w.get_mut(c).unwrap().commands.extend([wait(), command_turn(10.0)]);
        on_game(&mut w, None, |f| turn_to_angle(&mut f.game, c, angle));
        assert_eq!(
            w.get(c).unwrap().commands[1].vectors,
            [Vec3::from_angle(angle)],
            "angle {angle}"
        );
    }
}
