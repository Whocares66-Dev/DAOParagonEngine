//! The movement controller's state (`SetState` 0x00A63800, `SetMoving` 0x00A639C0, `IsMoving` 0x00A630E0) and its move
//! target (`SetMoveTarget` 0x007A3400, `ClearMoveTarget` 0x00742D30): what each state change keeps and clears.

use super::*;

/// When the movement controller is set to the state it is in, the movement controller shall immediately change
/// nothing: its move target, drive, speed and target speed stay. [SetState 0x00A63800: the JZ at 0x00A6380D]
#[test]
fn a_state_set_again_changes_nothing() {
    for state in [0, 1, 3, 4] {
        let mut c = walker_in(state);
        let before = look(&c);
        c.set_state(c.motion);
        assert_eq!(look(&c), before, "state {state}");
    }
}

/// When the movement controller's state changes, the movement controller shall immediately hold the new state and clear
/// what that state's case clears. [SetState 0x00A63800: 0x00A63817, 0x00A6383F (ClearMoveTarget 0x00742D30 at
/// 0x00A63841, 0x00A63854), 0x00A63865, 0x00A63878]
#[test]
fn a_new_state_clears_what_its_case_clears() {
    struct Case {
        name: &'static str,
        from: u8,
        to: Motion,
        state: u8,
        move_target: Option<u32>,
        driven: bool,
        speed: f32,
        target_speed: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a walk to idle", from: 1, to: Motion::Idle, state: 0, move_target: None, driven: false, speed: 0.0, target_speed: 0.0 },
        Case { name: "a stop to idle", from: 3, to: Motion::Idle, state: 0, move_target: None, driven: false, speed: 0.0, target_speed: 0.0 },
        Case { name: "a turn to idle", from: 4, to: Motion::Idle, state: 0, move_target: None, driven: false, speed: 0.0, target_speed: 0.0 },
        Case { name: "a walk to stopping", from: 1, to: Motion::Stopping, state: 3, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: 0.0 },
        Case { name: "a turn to stopping", from: 4, to: Motion::Stopping, state: 3, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: 0.0 },
        Case { name: "idle to walking", from: 0, to: Motion::Moving, state: 1, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: WALKING },
        Case { name: "a stop to walking", from: 3, to: Motion::Moving, state: 1, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: WALKING },
        Case { name: "a turn to walking", from: 4, to: Motion::Moving, state: 1, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: WALKING },
        Case { name: "idle to turning", from: 0, to: Motion::Turning, state: 4, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: WALKING },
        Case { name: "a walk to turning", from: 1, to: Motion::Turning, state: 4, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: WALKING },
        Case { name: "a stop to turning", from: 3, to: Motion::Turning, state: 4, move_target: Some(MOVE_TARGET), driven: true, speed: WALKING, target_speed: WALKING },
    ];
    for case in cases {
        let mut c = walker_in(case.from);
        assert!(c.set_state(case.to), "{}", case.name);
        let l = look(&c);
        assert_eq!(
            (l.state, l.move_target, l.driven, l.speed, l.target_speed),
            (case.state, case.move_target, case.driven, case.speed, case.target_speed),
            "{}",
            case.name
        );
    }
    // A stop that runs its course keeps the target and the drive until its idle.
    let mut c = walker_in(1);
    c.set_state(Motion::Stopping);
    assert_eq!((look(&c).move_target, look(&c).driven), (Some(MOVE_TARGET), true));
    c.set_state(Motion::Idle);
    assert_eq!((look(&c).move_target, look(&c).driven), (None, false));
}

/// When the drive gives the movement controller its direction, the movement controller shall be in state 2 if the run
/// flag is set, else 1. [SetMoving 0x00A639C0: 0x00A639C7, 0x00A639D4; SetState 0x00A63878, 0x00A63883]
#[test]
fn a_drive_sets_the_controller_walking_or_running_by_its_flag() {
    struct Case {
        name: &'static str,
        from: u8,
        run: bool,
        state: u8,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a run from standing", from: 0, run: true, state: 2 },
        Case { name: "a walk from standing", from: 0, run: false, state: 1 },
        Case { name: "a run asked of a walk under way", from: 1, run: true, state: 2 },
        Case { name: "a walk asked of a run under way", from: 2, run: false, state: 1 },
    ];
    for case in cases {
        let mut c = walker_in(case.from);
        c.give_drive(&drive_ask(case.run));
        assert_eq!(
            c.sound_state(),
            case.state,
            "{}: given, before the step sets it moving",
            case.name
        );
        c.set_state(Motion::Moving);
        let l = look(&c);
        assert_eq!(l.state, case.state, "{}", case.name);
        assert_eq!((l.move_target, l.speed), (Some(MOVE_TARGET), WALKING), "{}", case.name);
        assert!(l.driven, "{}", case.name);
        assert_eq!(
            c.mover(),
            crate::ai::drive::Mover::Moving,
            "{}: the drive reads it moving",
            case.name
        );
        assert!(c.stamps_soft(), "{}: a walk and a run both stamp soft", case.name);
    }
}

/// When the movement controller is given a move target other than -1, the movement controller shall immediately hold
/// that id, replacing any, and change nothing else; -1 changes nothing; no id clears it. [SetMoveTarget 0x007A3400:
/// 0x007A3404, 0x007A341D; ClearMoveTarget 0x00742D30; Drive 0x007A8EEC, MoveUpdate 0x007A941F]
#[test]
fn a_move_target_given_is_held_and_minus_one_is_turned_away() {
    struct Case {
        name: &'static str,
        from: Option<u32>,
        given: Option<u32>,
        held: Option<u32>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "an id on none", from: None, given: Some(MOVE_TARGET), held: Some(MOVE_TARGET) },
        Case { name: "a new id replaces the old", from: Some(MOVE_TARGET), given: Some(9), held: Some(9) },
        Case { name: "the id 0 is taken", from: None, given: Some(0), held: Some(0) },
        Case { name: "-1 keeps the target held", from: Some(MOVE_TARGET), given: Some(crate::scripting::value::OBJECT_INVALID), held: Some(MOVE_TARGET) },
        Case { name: "-1 on none leaves none", from: None, given: Some(crate::scripting::value::OBJECT_INVALID), held: None },
        Case { name: "no id clears the target", from: Some(MOVE_TARGET), given: None, held: None },
        Case { name: "no id on none leaves none", from: None, given: None, held: None },
    ];
    for state in [0, 1, 3, 4] {
        for case in &cases {
            let mut c = walker_in(state);
            c.move_target = case.from;
            let before = look(&c);
            c.take_move_target(case.given);
            assert_eq!(
                look(&c),
                Look {
                    move_target: case.held,
                    ..before
                },
                "{} in state {state}",
                case.name
            );
        }
    }
}

/// The movement controller shall answer moving to `IsMoving` in every state but 0, and in 0 only while drawn with its
/// anim controller still active. [IsMoving 0x00A630E0: 0x00A630E0..0x00A630E8, 0x00A630EE, 0x00A630F1, 0x00A630F7,
/// 0x00A630F9]
#[test]
fn is_moving_is_any_state_but_idle_or_a_drawn_idle_still_animating() {
    struct Case {
        name: &'static str,
        state: u8,
        anim_active: bool,
        drawn: bool,
        moving: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "idle, drawn, still animating", state: 0, anim_active: true, drawn: true, moving: true },
        Case { name: "idle, drawn, faded", state: 0, anim_active: false, drawn: true, moving: false },
        Case { name: "idle, not drawn, animating", state: 0, anim_active: true, drawn: false, moving: false },
        Case { name: "idle, not drawn, faded", state: 0, anim_active: false, drawn: false, moving: false },
    ];
    for case in cases {
        let mut c = walker_in(case.state);
        c.anim.active = case.anim_active;
        assert_eq!(c.is_moving(true, case.drawn), case.moving, "{}", case.name);
    }
    for state in [1, 3, 4] {
        for anim_active in [false, true] {
            for drawn in [false, true] {
                let mut c = walker_in(state);
                c.anim.active = anim_active;
                assert!(
                    c.is_moving(true, drawn),
                    "state {state}, animating {anim_active}, drawn {drawn}"
                );
                assert!(!c.is_moving(false, drawn), "switched off: state {state}");
            }
        }
    }
    assert!(!walker_in(0).is_moving(false, true), "switched off and idle");
}

/// When the movement controller leaves state 0, the movement controller shall immediately make its anim controller
/// active, kept so through idle until its tree fades. [SetState 0x00A63800: MovementAnimController::SetState 0x00A69C90
/// at 0x00A63820; HardStop 0x00A63AF0]
#[test]
fn leaving_idle_makes_the_anim_controller_active_until_it_fades() {
    let fresh = MovementController::<()>::default();
    assert!(
        !fresh.is_moving(true, true),
        "a new controller's anim controller is not active (0x00A69F5B)"
    );
    for state in [Motion::Moving, Motion::Stopping, Motion::Turning] {
        let mut c = MovementController::<()>::default();
        c.set_state(state);
        c.set_state(Motion::Idle);
        assert!(c.is_moving(true, true), "{state:?} then idle, drawn");
        assert!(!c.is_moving(true, false), "{state:?} then idle, not drawn");
    }
    let mut c = MovementController::<()>::default();
    c.set_state(Motion::Moving);
    c.hard_stop();
    assert!(c.is_moving(true, true), "a hard stop leaves it active");
    // With no anim controller (not drawn), nothing keeps it moving once idle.
    let mut c = MovementController::<()>::default();
    c.set_state(Motion::Moving);
    c.set_state(Motion::Idle);
    c.update_anim_controller(false, 0.0, false);
    assert!(!c.is_moving(true, true));
    // Faded: idle, no transition held, the tree's weights at rest.
    let mut c = walker_in(0);
    c.anim.active = true;
    c.anim.set_move_weights(false, 0.0, None, None);
    assert!(!c.is_moving(true, true));
}

/// The movement controller shall read to the drive as the mover of its state: idle, moving (1 and 2), stopping,
/// turning. [CCCreature +0xB20, MovementController +0xF0; Drive 0x007A8C20]
#[test]
fn the_drive_reads_the_controllers_state() {
    use crate::ai::drive::Mover;
    for (state, mover) in [
        (0, Mover::Idle),
        (1, Mover::Moving),
        (2, Mover::Moving),
        (3, Mover::Stopping),
        (4, Mover::Turning),
    ] {
        let mut c = walker_in(state);
        c.path.clear();
        c.next = 0;
        c.driven = false;
        assert_eq!(c.mover(), mover, "state {state}");
    }
}

/// When a creature is made, the movement controller shall face it along +y, a facing of 0. [CCObject::CCObject
/// 0x006999E8]
#[test]
fn a_new_controller_faces_along_y() {
    let c = MovementController::<()>::default();
    assert_eq!(look(&c).orientation, Vec3::Y);
    assert_eq!(c.facing(), 0.0);
}

/// When the drive gives the movement controller its direction, the movement controller shall immediately hold it made
/// unit, (1, 0) for one too short. [Drive 0x007A8C20; SetDesiredDirection 0x007A23C0: Normalized 0x00451A30 at
/// 0x007A23D5, the store at 0x007A23E0]
#[test]
fn a_drive_given_is_held_made_unit() {
    struct Case {
        name: &'static str,
        given: Vec2,
        held: Vec2,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "along y", given: Vec2::new(0.0, 3.0), held: Vec2::Y },
        Case { name: "a slant", given: Vec2::new(3.0, 4.0), held: Vec2::new(0.6, 0.8) },
        Case { name: "none is along x", given: Vec2::ZERO, held: Vec2::X },
        Case { name: "too short is along x", given: Vec2::new(0.0, 5e-4), held: Vec2::X },
        Case { name: "the old slant replaced whole", given: Vec2::new(-2.0, 0.0), held: Vec2::new(-1.0, 0.0) },
    ];
    for case in cases {
        let mut c = on_path(&[Vec3::ZERO, Vec3::X]);
        c.move_dir = Vec2::new(0.6, 0.8);
        c.give_drive(&crate::ai::drive::Apply {
            direction: case.given,
            facing: Vec2::Y,
            run: true,
        });
        let l = look(&c);
        assert_eq!((c.move_dir, l.direction), (case.held, Some(case.held)), "{}", case.name);
        assert_eq!(
            (l.waypoints, l.next, l.driven, c.sound_state()),
            (0, 0, true, 2),
            "{}",
            case.name
        );
        assert_eq!(l.desired_facing, Vec3::Y, "{}", case.name);
        assert_eq!(
            c.mover(),
            crate::ai::drive::Mover::Moving,
            "{}: given and not yet stepped is moving",
            case.name
        );
    }
}
