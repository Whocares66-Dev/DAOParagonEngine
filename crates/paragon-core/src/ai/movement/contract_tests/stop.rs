//! A mover's stops: a command's stop (`CCCreature::StopMovement` 0x006A9430 with `RequestStop` 0x00A63AC0), the keys'
//! (`PlayerSteering::StopMoving` 0x00763810, `Reset` 0x00763830, `StopIfNoInput` 0x00763C90), the dropped walk
//! (`DropWalk` 0x006A2A20), a turn's end (`Commands::TurnEnd` 0x00746E10) and the hard stop (`HardStop` 0x00A63AF0).

use super::*;

/// What a stop leaves: the state, whether the stop clip is asked, whether the path and the drive's direction are gone,
/// the drive flag, and the stamp asked.
struct Left {
    state: u8,
    stop_clip_asked: bool,
    path_gone: bool,
    driven: bool,
    stamp_asked: bool,
}

fn left(c: &MovementController) -> Left {
    let l = look(c);
    Left {
        state: l.state,
        stop_clip_asked: l.stop_clip_asked,
        path_gone: l.waypoints == 0 && l.next == 0 && c.search.is_none() && c.driving().is_none() && !c.is_walking(),
        driven: l.driven,
        stamp_asked: l.stamp_asked,
    }
}

/// When a creature's movement is stopped with its stop asked, the movement controller shall immediately take 1 or 2 to
/// 3, 4 to 0, and clear its path. [StopMovement 0x006A9430: 0x006A9440, 0x006A944E, 0x006A9455; RequestStop 0x00A63AC0:
/// 0x00A63AD3, 0x00A63AD5, 0x00A63ADD]
#[test]
fn a_stop_asked_takes_a_walker_to_its_stop_and_a_turn_to_idle() {
    struct Case {
        name: &'static str,
        from: u8,
        state: u8,
        stop_clip_asked: bool,
        move_target: Option<u32>,
        target_speed: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a walk stops", from: 1, state: 3, stop_clip_asked: true, move_target: Some(MOVE_TARGET), target_speed: 0.0 },
        Case { name: "a run stops", from: 2, state: 3, stop_clip_asked: true, move_target: Some(MOVE_TARGET), target_speed: 0.0 },
        Case { name: "a standing turn ends at idle", from: 4, state: 0, stop_clip_asked: false, move_target: None, target_speed: 0.0 },
        Case { name: "idle is left", from: 0, state: 0, stop_clip_asked: false, move_target: Some(MOVE_TARGET), target_speed: WALKING },
        Case { name: "a stop under way is left", from: 3, state: 3, stop_clip_asked: false, move_target: Some(MOVE_TARGET), target_speed: WALKING },
    ];
    for case in cases {
        let mut c = walker_in(case.from);
        c.stop_movement(true);
        let (l, after) = (left(&c), look(&c));
        assert_eq!(
            (l.state, l.stop_clip_asked),
            (case.state, case.stop_clip_asked),
            "{}",
            case.name
        );
        assert!(
            l.path_gone && l.stamp_asked,
            "{}: the path cleared, a stamp asked",
            case.name
        );
        assert_eq!(
            (after.move_target, after.target_speed),
            (case.move_target, case.target_speed),
            "{}",
            case.name
        );
        assert_eq!(after.desired_facing, Vec3::X, "{}: the desired facing kept", case.name);
        assert!(!c.stamps_soft(), "{}: the stamp asked is a hard one", case.name);
    }
}

/// When a creature's movement is stopped with no stop asked, the movement controller shall immediately clear its path
/// and ask a stamp, keeping its state, so a walker in 1 or 2 asks a soft one. [StopMovement 0x006A9430: the JZ at
/// 0x006A944A, PlaceObstacle 0x006A3BC0 at 0x006A9455 (soft in 1 and 2, 0x006A3BDA)]
#[test]
fn a_stop_with_none_asked_clears_the_path_and_keeps_the_state() {
    struct Kept {
        name: &'static str,
        state: u8,
        soft: bool,
    }
    #[rustfmt::skip]
    let kept = [
        Kept { name: "idle: a hard stamp", state: 0, soft: false },
        Kept { name: "starting: a soft one", state: 1, soft: true },
        Kept { name: "moving: a soft one", state: 2, soft: true },
        Kept { name: "stopping: a hard one", state: 3, soft: false },
        Kept { name: "turning: a hard one", state: 4, soft: false },
    ];
    for case in kept {
        let mut c = walker_in(case.state);
        c.stop_movement(false);
        let l = left(&c);
        assert_eq!(l.state, case.state, "{}: the state kept", case.name);
        assert!(l.path_gone && l.stamp_asked, "{}", case.name);
        assert_eq!(c.stamps_soft(), case.soft, "{}", case.name);
    }
    // The path's own clear (`MovementPath::Clear` 0x00A62F30) alone keeps the state and asks no stamp.
    let mut c = walker_in(1);
    c.clear_path();
    assert_eq!(
        (look(&c).state, look(&c).waypoints, look(&c).stamp_asked),
        (1, 0, false)
    );
}

/// When the keys' steering stops the controller, the movement controller shall immediately take a walk, a run or a
/// standing turn to state 3, its way dropped, zeroing `target_speed` while keeping `speed` until the next update in
/// state 3. [StopMoving 0x00763810: the JZs at 0x00763820, 0x00763825; SetState(3) 0x00A63800; Update 0x00A644E0]
#[test]
fn the_keys_stop_takes_a_walk_or_a_turn_to_its_stop() {
    struct Case {
        name: &'static str,
        from: u8,
        start_held: bool,
        state: u8,
        stop_clip_asked: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a walk", from: 1, start_held: false, state: 3, stop_clip_asked: true },
        Case { name: "a run", from: 2, start_held: false, state: 3, stop_clip_asked: true },
        Case { name: "a walk still in its start clip", from: 1, start_held: true, state: 3, stop_clip_asked: false },
        Case { name: "a standing turn goes to stopping, not idle", from: 4, start_held: false, state: 3, stop_clip_asked: true },
        Case { name: "idle is left", from: 0, start_held: false, state: 0, stop_clip_asked: false },
        Case { name: "a stop under way is left", from: 3, start_held: false, state: 3, stop_clip_asked: false },
    ];
    for case in cases {
        let mut c = walker_in(case.from);
        if case.from == 0 {
            c.path.clear();
            c.next = 0;
            c.desired = None;
        }
        if case.start_held {
            hold_transition(&mut c, crate::ai::movement::transition::Kind::Start);
        }
        c.stop_moving();
        let (l, after) = (left(&c), look(&c));
        assert_eq!(
            (l.state, l.stop_clip_asked, after.speed),
            (case.state, case.stop_clip_asked, WALKING),
            "{}",
            case.name
        );
        assert!(l.driven && !l.stamp_asked, "{}: still driven, no stamp", case.name);
        assert_eq!(after.desired_facing, Vec3::X, "{}", case.name);
        if case.state == 3 && case.from != 3 {
            assert!(
                l.path_gone && after.target_speed == 0.0,
                "{}: the way dropped",
                case.name
            );
            // The next Update tick in state 3 zeroes `speed` (0x00A644E0:794).
            let _ = step_frame(&mut c, frame(Vec3::ZERO, Vec3::Y, FRAME_MS));
            assert_eq!(
                look(&c).speed,
                0.0,
                "{}: next update in state 3 zeroes speed",
                case.name
            );
        }
    }
}

/// When the steering is reset, the movement controller shall immediately take a driven walk, run or turn to state 3 and
/// leave any other as it is. [Reset 0x00763830: the JNZ at 0x0076383D; StopMoving 0x00763810]
#[test]
fn a_reset_stops_only_a_driven_mover() {
    struct Case {
        name: &'static str,
        from: u8,
        driven: bool,
        state: u8,
        stop_clip_asked: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a driven walk", from: 1, driven: true, state: 3, stop_clip_asked: true },
        Case { name: "a driven turn goes to 3", from: 4, driven: true, state: 3, stop_clip_asked: true },
        Case { name: "a walk a click gave", from: 1, driven: false, state: 1, stop_clip_asked: false },
        Case { name: "a driven idle", from: 0, driven: true, state: 0, stop_clip_asked: false },
        Case { name: "a driven stop under way", from: 3, driven: true, state: 3, stop_clip_asked: false },
    ];
    for case in cases {
        let mut c = walker_in(case.from);
        if case.from == 0 {
            c.path.clear();
            c.next = 0;
            c.desired = None;
        }
        c.driven = case.driven;
        let before = look(&c);
        c.reset_steering();
        let l = left(&c);
        assert_eq!(
            (l.state, l.stop_clip_asked, l.driven),
            (case.state, case.stop_clip_asked, case.driven),
            "{}",
            case.name
        );
        if !case.stop_clip_asked {
            assert_eq!(look(&c), before, "{}: left as it was", case.name);
        }
    }
}

/// When the game goes on with the keys' kept direction zero, the movement controller shall immediately stop a driven
/// mover as the keys' stop does. [StopIfNoInput 0x00763C90: the exits at 0x00763CA5, 0x00763CAF, 0x00763CB9; StopMoving
/// 0x00763810]
#[test]
fn no_input_stops_only_a_driven_mover_with_a_zero_direction() {
    struct Case {
        name: &'static str,
        from: u8,
        driven: bool,
        kept: Vec3,
        state: u8,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a driven walk with no direction", from: 1, driven: true, kept: Vec3::ZERO, state: 3 },
        Case { name: "negative zeros are zero", from: 1, driven: true, kept: Vec3::new(-0.0, -0.0, -0.0), state: 3 },
        Case { name: "a driven turn with no direction", from: 4, driven: true, kept: Vec3::ZERO, state: 3 },
        Case { name: "an x keeps it", from: 1, driven: true, kept: Vec3::X, state: 1 },
        Case { name: "a y keeps it", from: 1, driven: true, kept: Vec3::Y, state: 1 },
        Case { name: "a z keeps it", from: 1, driven: true, kept: Vec3::Z, state: 1 },
        Case { name: "a NaN x is not zero", from: 1, driven: true, kept: Vec3::new(f32::NAN, 0.0, 0.0), state: 1 },
        Case { name: "a NaN y is not zero", from: 1, driven: true, kept: Vec3::new(0.0, f32::NAN, 0.0), state: 1 },
        Case { name: "a NaN z is not zero", from: 1, driven: true, kept: Vec3::new(0.0, 0.0, f32::NAN), state: 1 },
        Case { name: "a walk a click gave goes on", from: 1, driven: false, kept: Vec3::ZERO, state: 1 },
    ];
    for case in cases {
        let mut c = walker_in(case.from);
        c.driven = case.driven;
        c.stop_if_no_input(case.kept);
        let l = left(&c);
        assert_eq!(l.state, case.state, "{}", case.name);
        assert!(!l.stamp_asked, "{}: no stamp", case.name);
        assert_eq!(l.path_gone, case.state == 3, "{}", case.name);
    }
}

/// After a driven mover stops, the movement controller shall stay driven until its state is 0, and a later state
/// shall never set the drive again; a drive given and not yet stepped stops the same way. [SetState 0x00A63800:
/// 0x00A63854; StopMoving 0x00763810; SetMoving 0x00A639C0]
#[test]
fn the_drive_flag_outlives_the_stop_until_idle() {
    for stop in ["a command's stop", "the keys' stop"] {
        let mut c = walker_in(1);
        match stop {
            "a command's stop" => c.stop_movement(true),
            _ => c.stop_moving(),
        }
        assert_eq!((look(&c).state, look(&c).driven), (3, true), "{stop}");
        c.end_stop(true, false);
        assert_eq!((look(&c).state, look(&c).driven), (0, false), "{stop}: the stop's end");
        c.set_state(Motion::Moving);
        assert!(!look(&c).driven, "{stop}: a new state never sets it");
    }
    let mut given = MovementController::<()>::default();
    given.give_drive(&drive_ask(false));
    assert_eq!(given.driving(), Some(Vec2::new(0.0, 1.0)));
    given.stop_moving();
    assert_eq!(
        (look(&given).state, look(&given).driven, given.driving()),
        (3, true, None)
    );
    // A direction left with no drive steps nothing.
    given.desired = Some(Vec2::Y);
    given.driven = false;
    assert_eq!(given.driving(), None);
}

/// When a creature's walk is dropped, the movement controller shall immediately clear its path and be in state 0, with
/// no stop clip and no stamp asked. [DropWalk 0x006A2A20: MovementPath::Clear 0x00A62F30 at 0x006A2A2A, SetState(0) at
/// 0x006A2A2F]
#[test]
fn a_dropped_walk_is_idle_at_once_with_no_stop_and_no_stamp() {
    for from in [0, 1, 2, 3, 4] {
        let mut c = walker_in(from);
        if from == 1 {
            c.stop_movement(true);
            c.obstacle_due = false;
        }
        let before = look(&c);
        c.drop_walk();
        let (l, after) = (left(&c), look(&c));
        assert_eq!(
            (l.state, l.stop_clip_asked, l.stamp_asked),
            (0, false, false),
            "from {from}"
        );
        assert!(l.path_gone, "from {from}");
        assert_eq!(after.desired_facing, Vec3::X, "from {from}");
        let cleared = if before.state == 0 {
            (before.speed, before.target_speed, before.driven, before.move_target)
        } else {
            (0.0, 0.0, false, None)
        };
        assert_eq!(
            (after.speed, after.target_speed, after.driven, after.move_target),
            cleared,
            "from {from}"
        );
    }
}

/// When a turn command ends, the movement controller shall be in state 0 with no desired facing before the shared end,
/// which then asks no stop clip. [Commands::TurnEnd 0x00746E10: SetDesiredFacing(0) 0x00746E2E..0x00746E49, SetState(0)
/// 0x00746E4E, EndShared 0x00746E5E]
#[test]
fn a_turns_end_leaves_the_controller_idle_before_the_shared_end() {
    for from in [0, 1, 3, 4] {
        let mut c = walker_in(from);
        c.turning = Some(Vec3::X);
        if from == 1 {
            c.stop_movement(true);
            c.path = vec![Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)];
            c.next = 1;
        }
        c.turn_end();
        let l = look(&c);
        assert_eq!(
            (l.desired_facing, l.turn_asked, l.state, l.stop_clip_asked),
            (Vec3::ZERO, None, 0, false),
            "from {from}"
        );
        assert_eq!((l.waypoints, l.next), (3, 1), "from {from}: the path kept");
        if from != 0 {
            assert_eq!(
                (l.speed, l.target_speed, l.driven, l.move_target),
                (0.0, 0.0, false, None),
                "from {from}"
            );
        }
    }
    let mut c = walker_in(1);
    crate::game::end_shared::end_controller(&mut c, false, true);
    let l = look(&c);
    assert_eq!(
        (l.state, l.stop_clip_asked, l.move_target, l.desired_facing),
        (0, false, None, Vec3::ZERO)
    );
}

/// When a command other than a turn ends, the movement controller shall immediately stop a walk not driven by the keys
/// with its stop clip asked, keeping its desired facing, and leave a driven walk going. [EndShared 0x00746900: the stop
/// unless driven, 0x00746A0C..0x00746A4C; RequestStop 0x00A63AC0]
#[test]
fn another_commands_end_stops_only_a_walk_the_keys_do_not_drive() {
    let mut walk = walker_in(1);
    walk.driven = false;
    crate::game::end_shared::end_controller(&mut walk, false, false);
    let l = look(&walk);
    assert_eq!((l.state, l.stop_clip_asked, l.desired_facing), (3, true, Vec3::X));
    assert_eq!((l.waypoints, l.next, l.stamp_asked), (3, 1, false), "RequestStop alone");
    let mut cancelled = walker_in(1);
    crate::game::end_shared::end_controller(&mut cancelled, true, false);
    let dropped = look(&cancelled);
    assert_eq!(
        (dropped.waypoints, dropped.stamp_asked),
        (0, false),
        "DropWalk then RequestStop"
    );
    walk.stop_movement(true);
    crate::game::end_shared::end_controller(&mut walk, false, false);
    assert!(walk.obstacle_due, "an earlier StopMovement still counts");
    let mut driven = walker_in(1);
    crate::game::end_shared::end_controller(&mut driven, false, false);
    assert_eq!((look(&driven).state, look(&driven).move_target), (1, Some(MOVE_TARGET)));
}

/// When a mover is stopped hard, the movement controller shall immediately be in state 0 with its run, drive, target,
/// speeds and asks gone, its path kept. [HardStop 0x00A63AF0: 0x00A63AF3..0x00A63AFE, SetState(0) 0x00A63800;
/// MovementAnimController::HardStop 0x00A6BE10]
#[test]
fn a_hard_stop_is_idle_at_once_and_keeps_the_path() {
    for from in [1, 2, 3, 4] {
        let mut c = walker_in(from);
        c.turning = Some(Vec3::Y);
        if from == 1 {
            c.stop_movement(true);
            c.path = vec![Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)];
        }
        c.hard_stop();
        let l = look(&c);
        assert_eq!(
            (l.state, l.driven, l.move_target, l.speed, l.target_speed),
            (0, false, None, 0.0, 0.0),
            "from {from}"
        );
        assert_eq!(
            (l.turn_asked, l.stop_clip_asked, c.running),
            (None, false, false),
            "from {from}"
        );
        assert_eq!(
            (l.waypoints, l.desired_facing),
            (3, Vec3::X),
            "from {from}: path and facing kept"
        );
    }
    let mut idle = walker_in(0);
    idle.running = true;
    idle.hard_stop();
    assert_eq!((look(&idle).move_target, idle.running), (Some(MOVE_TARGET), false));
}
