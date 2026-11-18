//! Which way a mover faces: the desired facing (`SetDesiredFacing` 0x00A638B0), the standing turn it begins, the turn
//! each update makes (`TurnTowardMovement` 0x00A63B20, `TurnToward` 0x007A51F0) and the turn's and the stop's ends
//! (`MovementController::Update` 0x00A644E0's tail).

use super::*;
use crate::ai::movement::transition::fast_turn;
use crate::ai::movement::{DesiredFacing, TURN_ANGLE, desired_facing_along, set_desired_facing};

const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const EAST: Vec3 = Vec3::new(1.0, 0.0, 0.0);

/// A facing `degrees` from north, turning left.
fn from_north(degrees: f32) -> Vec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    Vec3::new(-s, c, 0.0)
}

/// When a facing is asked, the movement controller shall immediately store it over the ground made unit, or clear it
/// for a direction too short, and begin a standing turn only where the row says. [SetDesiredFacing 0x00A638B0:
/// 0x00A638EA, 0x00A63952, 0x00A6395B, 0x00A63969, 0x00A63972, 0x00A63978, 0x00A63980, 0x00A63987, 0x00A63999]
#[test]
fn a_facing_asked_is_stored_and_turns_only_an_idle_free_controller() {
    struct Case {
        name: &'static str,
        direction: Vec3,
        facing: Vec3,
        idle: bool,
        drawn: bool,
        clip_held: bool,
        answer: DesiredFacing,
    }
    let nan = Vec3::new(f32::NAN, f32::NAN, f32::NAN);
    let up = Vec3::new(0.0, 0.0, 0.002);
    #[rustfmt::skip]
    let cases = [
        Case { name: "a short direction clears", direction: Vec3::new(0.0005, 0.0005, 0.0005), facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Cleared },
        Case { name: "no direction clears", direction: Vec3::ZERO, facing: EAST, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Cleared },
        Case { name: "a NaN x clears", direction: Vec3::new(f32::NAN, 0.0, 0.0), facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Cleared },
        Case { name: "a NaN z clears", direction: Vec3::new(0.0, 1.0, f32::NAN), facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Cleared },
        Case { name: "an all-NaN direction clears", direction: nan, facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Cleared },
        Case { name: "z dropped from a slant", direction: Vec3::new(3.0, 4.0, 12.0), facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Turn(Vec3::new(0.6, 0.8, 0.0)) },
        Case { name: "straight up is east", direction: up, facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Turn(EAST) },
        Case { name: "straight up asked of one facing east", direction: up, facing: EAST, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Faced(EAST) },
        Case { name: "the same facing", direction: NORTH, facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Faced(NORTH) },
        Case { name: "under the turn angle is faced", direction: from_north(TURN_ANGLE - 0.01), facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Faced(from_north(TURN_ANGLE - 0.01)) },
        Case { name: "over the turn angle turns", direction: from_north(TURN_ANGLE + 0.01), facing: NORTH, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Turn(from_north(TURN_ANGLE + 0.01)) },
        Case { name: "no facing goes to the state test, idle", direction: EAST, facing: Vec3::ZERO, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Turn(EAST) },
        Case { name: "no facing goes to the state test, busy", direction: EAST, facing: Vec3::ZERO, idle: false, drawn: false, clip_held: false, answer: DesiredFacing::Held(EAST) },
        Case { name: "a NaN facing turns nothing", direction: EAST, facing: nan, idle: true, drawn: false, clip_held: false, answer: DesiredFacing::Faced(EAST) },
        Case { name: "idle, not drawn, a clip held", direction: EAST, facing: NORTH, idle: true, drawn: false, clip_held: true, answer: DesiredFacing::Turn(EAST) },
        Case { name: "idle, drawn, no clip", direction: EAST, facing: NORTH, idle: true, drawn: true, clip_held: false, answer: DesiredFacing::Turn(EAST) },
        Case { name: "idle, drawn, a clip held", direction: EAST, facing: NORTH, idle: true, drawn: true, clip_held: true, answer: DesiredFacing::Held(EAST) },
        Case { name: "moving, not drawn", direction: EAST, facing: NORTH, idle: false, drawn: false, clip_held: false, answer: DesiredFacing::Held(EAST) },
        Case { name: "moving, drawn", direction: EAST, facing: NORTH, idle: false, drawn: true, clip_held: false, answer: DesiredFacing::Held(EAST) },
        Case { name: "moving, drawn, a clip held", direction: EAST, facing: NORTH, idle: false, drawn: true, clip_held: true, answer: DesiredFacing::Held(EAST) },
        Case { name: "moving and faced is faced", direction: NORTH, facing: NORTH, idle: false, drawn: true, clip_held: true, answer: DesiredFacing::Faced(NORTH) },
    ];
    for case in cases {
        let answer = set_desired_facing(case.direction, case.facing, case.idle, case.drawn, case.clip_held);
        let same = match (answer, case.answer) {
            (DesiredFacing::Cleared, DesiredFacing::Cleared) => true,
            (DesiredFacing::Faced(a), DesiredFacing::Faced(b))
            | (DesiredFacing::Turn(a), DesiredFacing::Turn(b))
            | (DesiredFacing::Held(a), DesiredFacing::Held(b)) => a.distance(b) < 1e-6 && a.z == 0.0,
            _ => false,
        };
        assert!(same, "{}: {answer:?}", case.name);
        assert_eq!(
            answer.desired() == Vec3::ZERO,
            matches!(case.answer, DesiredFacing::Cleared),
            "{}",
            case.name
        );
        assert_eq!(
            desired_facing_along(case.direction).unwrap_or(Vec3::ZERO),
            answer.desired(),
            "{}: the facing alone",
            case.name
        );
    }
}

/// When an idle controller is asked a facing more than the turn angle off, the movement controller shall immediately be
/// in state 4 toward it; one faced is dropped, one held by a clip kept. [SetDesiredFacing 0x00A638B0; EnterTurnInPlace
/// 0x00A6AFF0]
#[test]
fn a_standing_ask_begins_a_turn_or_is_dropped_or_kept() {
    let mut c = MovementController::<()> {
        turning: Some(Vec3::new(-2.0, 0.0, 2.0)),
        ..Default::default()
    };
    let turn = c.ask_turn(false, false).expect("a turn");
    assert_eq!(
        (look(&c).state, look(&c).desired_facing),
        (4, Vec3::new(-1.0, 0.0, 0.0))
    );
    assert!((turn.degrees - 90.0).abs() < 1e-4 && turn.left, "{turn:?}");
    let mut faced = MovementController::<()> {
        turning: Some(Vec3::from_angle(0.5)),
        ..Default::default()
    };
    assert_eq!(faced.ask_turn(false, false), None);
    assert_eq!(
        (look(&faced).state, look(&faced).turn_asked),
        (0, None),
        "faced: dropped"
    );
    let mut busy = MovementController::<()> {
        turning: Some(Vec3::X),
        ..Default::default()
    };
    assert_eq!(busy.ask_turn(true, true), None);
    let l = look(&busy);
    assert_eq!(
        (l.state, l.turn_asked, l.desired_facing),
        (0, Some(Vec3::X), Vec3::X),
        "a clip held: kept"
    );
}

/// Whenever the movement controller is not idle, it shall turn each update toward its move target's direction if it has
/// one, else toward its desired facing. [TurnTowardMovement 0x00A63B20: 0x00A63B55, 0x00A63B95..0x00A63B9C]
#[test]
fn the_turn_aims_at_the_move_target_else_the_desired_facing() {
    for state in [1, 3, 4] {
        let mut c = walker_in(state);
        c.desired_facing = Vec3::Y;
        assert_eq!(c.turn_target(Some(Vec3::X)), Some(Vec3::X), "state {state}: the target");
        assert_eq!(c.turn_target(None), Some(Vec3::Y), "state {state}: the desired facing");
        c.desired_facing = Vec3::ZERO;
        assert_eq!(c.turn_target(None), None, "state {state}: nothing desired");
    }
    let idle = walker_in(0);
    assert_eq!((idle.turn_target(None), idle.turn_target(Some(Vec3::X))), (None, None));
    // A stop keeps turning toward where the walk went; a dropped walk turns nothing.
    let mut c = walker_in(1);
    c.stop_movement(true);
    assert_eq!(c.turn_target(None), Some(Vec3::X));
    c.drop_walk();
    assert_eq!((look(&c).desired_facing, c.turn_target(None)), (Vec3::X, None));
    // The direction to a target is the 3-D difference made unit, +x on the target's own point.
    use crate::ai::strafe::direction_to_target;
    assert!(direction_to_target(Vec3::ZERO, Vec3::new(3.0, 0.0, 4.0)).distance(Vec3::new(0.6, 0.0, 0.8)) < 1e-6);
    let at = Vec3::new(2.0, 3.0, 1.0);
    assert_eq!(direction_to_target(at, at), Vec3::X);
}

/// Whenever the movement controller turns, it shall turn its facing toward the turn's aim by at most
/// `180° × dt / (0.4 − 0.28 × |Δ| / 180)` an update, never past it, and a standing turn moves nobody. [TurnTowardMovement
/// 0x00A63B20: 0x00A63C1D..0x00A63CD1; turn_step]
#[test]
fn each_update_turns_by_the_fast_turns_share() {
    let mut c = MovementController::<()>::default();
    let asked = -look(&c).orientation;
    c.desired_facing = asked;
    c.set_state(Motion::Turning);
    let first = fast_turn(look(&c).orientation, asked, FRAME_MS);
    assert_eq!(
        step_undrawn(&mut c, Vec3::ZERO, FRAME_MS),
        Some(Vec3::ZERO),
        "a turn moves nobody"
    );
    assert_eq!(look(&c).orientation, first, "one update's share");
    assert_eq!(look(&c).state, 4, "not round in one update");
    walk_out(&mut c, Vec3::ZERO);
    assert!(
        look(&c).orientation.angle_between(asked) < TURN_ANGLE,
        "{:?}",
        look(&c).orientation
    );
    // A walk turns the same way toward its heading and ends facing it.
    let end = Vec3::new(3.0, 0.0, 0.0);
    let mut walk = on_path(&[Vec3::ZERO, end]);
    let at = walk_out(&mut walk, Vec3::ZERO);
    assert!(at.xy().distance(end.xy()) < 1e-4, "{at:?}");
    assert!(look(&walk).orientation.angle_between(Vec3::X) < TURN_ANGLE);
}

/// When the movement controller's stop ends, it shall immediately be in state 0 and ask the turn to its desired facing
/// it left undone, unless faced, or drawn holding a root-motion clip. [Update 0x00A644E0: SetState(0) 0x00A64593,
/// SetDesiredFacing 0x00A645A1 (0x00A63974..0x00A63987)]
#[test]
fn a_stops_end_asks_the_turn_it_left_undone() {
    struct Case {
        name: &'static str,
        desired: Vec3,
        drawn: bool,
        clip_held: bool,
        asked: Option<Vec3>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a quarter turn left, not drawn", desired: Vec3::X, drawn: false, clip_held: false, asked: Some(Vec3::X) },
        Case { name: "drawn and free", desired: Vec3::X, drawn: true, clip_held: false, asked: Some(Vec3::X) },
        Case { name: "not drawn with a clip held", desired: Vec3::X, drawn: false, clip_held: true, asked: Some(Vec3::X) },
        Case { name: "drawn with a clip held", desired: Vec3::X, drawn: true, clip_held: true, asked: None },
        Case { name: "faced, not drawn", desired: Vec3::Y, drawn: false, clip_held: false, asked: None },
        Case { name: "faced, drawn", desired: Vec3::Y, drawn: true, clip_held: false, asked: None },
    ];
    for case in cases {
        let mut c = MovementController::<()> {
            motion: Motion::Stopping,
            desired_facing: case.desired,
            speed: 2.0,
            driven: true,
            move_target: Some(MOVE_TARGET),
            ..Default::default()
        };
        c.end_stop(case.drawn, case.clip_held);
        let l = look(&c);
        assert_eq!(
            (l.state, l.turn_asked, l.desired_facing),
            (0, case.asked, case.desired),
            "{}",
            case.name
        );
        assert_eq!(
            (l.speed, l.driven, l.move_target),
            (0.0, false, None),
            "{}: SetState(0)'s clears",
            case.name
        );
    }
    let mut c = MovementController::<()> {
        motion: Motion::Stopping,
        desired_facing: Vec3::X,
        ..Default::default()
    };
    c.end_stop(false, false);
    assert!(c.ask_turn(false, false).is_some());
    assert_eq!(look(&c).state, 4, "the asked turn begins");
}

/// When a standing turn's facing is within the turn angle of its desired facing, the movement controller shall
/// immediately end it in state 0 unless drawn holding a root-motion clip. [Update 0x00A644E0: 0x00A645B3..0x00A645FD]
#[test]
fn a_faced_standing_turn_ends_unless_drawn_with_a_clip() {
    struct Case {
        name: &'static str,
        desired: Vec3,
        drawn: bool,
        clip_held: bool,
        state: u8,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "faced, drawn, free", desired: Vec3::from_angle(0.5), drawn: true, clip_held: false, state: 0 },
        Case { name: "faced, drawn, a clip held", desired: Vec3::from_angle(0.5), drawn: true, clip_held: true, state: 4 },
        Case { name: "faced, not drawn, a clip held", desired: Vec3::from_angle(0.5), drawn: false, clip_held: true, state: 0 },
        Case { name: "off by a quarter turn", desired: Vec3::X, drawn: false, clip_held: false, state: 4 },
        Case { name: "off by a quarter turn, drawn", desired: Vec3::X, drawn: true, clip_held: false, state: 4 },
        Case { name: "nothing desired", desired: Vec3::ZERO, drawn: true, clip_held: false, state: 0 },
    ];
    for case in cases {
        let mut c = MovementController::<()> {
            motion: Motion::Turning,
            desired_facing: case.desired,
            turning: Some(case.desired),
            speed: 2.0,
            target_speed: 2.0,
            driven: true,
            move_target: Some(MOVE_TARGET),
            ..Default::default()
        };
        let facing = look(&c).orientation;
        c.end_turn_when_faced(case.drawn, case.clip_held, facing);
        let l = look(&c);
        assert_eq!(l.state, case.state, "{}", case.name);
        if case.state == 0 {
            assert_eq!(
                (l.turn_asked, l.speed, l.target_speed, l.driven, l.move_target),
                (None, 0.0, 0.0, false, None),
                "{}",
                case.name
            );
        }
    }
    // The facing judged is the frame's turned one, not the one the update began with.
    let asked = Vec3::from_angle(30.0);
    let mut c = MovementController::<()> {
        orientation: Vec3::from_angle(28.0),
        desired_facing: asked,
        motion: Motion::Turning,
        ..Default::default()
    };
    let turned = c.frame_turn(None, 33).expect("state 4 turns");
    assert!(turned.angle_between(asked) < TURN_ANGLE);
    c.end_turn_when_faced(true, false, turned);
    assert_eq!(look(&c).state, 0);
}

/// Whenever the movement controller is in state 1 or 2 with a path or a drive, or in 3 or 4, its update shall turn the
/// frame's facing, and in 1 or 2 with neither, or in 0, turn nothing. [Update 0x00A644E0: 0x00A6453B..0x00A64553,
/// 0x00A64560; StepPosition 0x00A63D50; FollowPath 0x00A64350]
#[test]
fn an_update_turns_only_where_it_steps_or_in_a_stop_or_turn() {
    struct Case {
        name: &'static str,
        state: u8,
        driven: bool,
        path: bool,
        turns: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "moving with no path and no drive", state: 1, driven: false, path: false, turns: false },
        Case { name: "driven", state: 1, driven: true, path: false, turns: true },
        Case { name: "on a path", state: 1, driven: false, path: true, turns: true },
        Case { name: "stopping", state: 3, driven: false, path: false, turns: true },
        Case { name: "turning", state: 4, driven: false, path: false, turns: true },
        Case { name: "idle", state: 0, driven: false, path: false, turns: false },
    ];
    for case in cases {
        let mut c = walker_in(case.state);
        c.driven = case.driven;
        if !case.path {
            c.path.clear();
            c.next = 0;
        }
        assert_eq!(c.frame_turn(None, 33).is_some(), case.turns, "{}", case.name);
    }
}

/// When a sub-action's turn steps a creature not drawn that is idle or turning, the movement controller shall turn it
/// by one update's fast-turn share. [TurnToward 0x007A51F0: 0x007A534A, 0x007A536E, 0x007A53D6]
#[test]
fn a_sub_actions_turn_turns_only_an_undrawn_standing_creature() {
    let mut c = MovementController::<()>::default();
    c.turn_toward_update(true, Vec3::X, 33);
    assert_eq!(look(&c).orientation, Vec3::Y, "drawn");
    c.turn_toward_update(false, Vec3::X, 33);
    assert_eq!(look(&c).orientation, fast_turn(Vec3::Y, Vec3::X, 33), "not drawn, idle");
    let mut moving = walker_in(1);
    moving.orientation = Vec3::Y;
    moving.turn_toward_update(false, Vec3::X, 33);
    assert_eq!(look(&moving).orientation, Vec3::Y, "moving");
}
