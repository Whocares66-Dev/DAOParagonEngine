use super::super::{
    Action, ActorState, Ctx, PlayerState, advance, heading_turn, jump_to_place_pose, track_orientation, track_position,
    track_velocity, update_action,
};
use super::{Curves, FLAT, Flat, action, actor, near, ran, run, same_turn, step_placed};
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actor::get_stage_local_orientation;
use crate::conversation::cutscene::curve::Vertex;
use crate::conversation::cutscene::euler;
use crate::conversation::cutscene::tests_support::{UNTURNED, cut};
use crate::math::{Quat, Vec3};
use std::f32::consts::FRAC_PI_2;

/// Where the turn of `ActionOrientationFollowsCurve::Update` (0x007CFD60) for `velocity` on `stage` points the
/// actor's forward (+y) and up (+z).
fn follows(velocity: Vec3, stage: (Vec3, Quat)) -> (Vec3, Vec3) {
    let turn = heading_turn(velocity, stage);
    (
        turn.rotate(Vec3::new(0.0, 1.0, 0.0)),
        turn.rotate(Vec3::new(0.0, 0.0, 1.0)),
    )
}

/// 0x007CFD60 faces its actor along `ToAngle` (0x004EE570) of the stored velocity: atan2(-x, y) degrees, 0 along +y
/// and counter-clockwise, so a velocity along +x is -90 degrees and the actor faces +x, one along -x +90, a
/// diagonal 45.
#[test]
fn action_orientation_follows_curve_update_0x007cfd60_faces_the_actor_along_its_velocity() {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    for (velocity, facing) in [
        (Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
        (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)),
        (Vec3::new(0.0, -2.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
        (Vec3::new(-1.0, 1.0, 0.0), Vec3::new(-h, h, 0.0)),
    ] {
        assert!(near(follows(velocity, UNTURNED).0, facing), "{velocity:?}");
    }
    let yaw_of_x = heading_turn(Vec3::new(1.0, 0.0, 0.0), UNTURNED);
    assert!(
        yaw_of_x.dot(euler(-90.0, 0.0, 0.0)).abs() > 1.0 - 1e-5,
        "a yaw of -90 degrees"
    );
}

/// 0x007CFD60 makes a yaw alone (`FromYawPitchRoll(yaw, 0, 0)` at 0x007CFD94), from the velocity's x and y: its z
/// and its length change nothing, and the actor stays upright.
#[test]
fn action_orientation_follows_curve_update_0x007cfd60_turns_by_a_yaw_alone() {
    let (flat, up) = follows(Vec3::new(1.0, 0.0, 0.0), UNTURNED);
    let (climbing, climbing_up) = follows(Vec3::new(3.0, 0.0, 5.0), UNTURNED);
    assert!(near(flat, climbing), "z and length ignored");
    assert!(near(up, Vec3::new(0.0, 0.0, 1.0)));
    assert!(near(climbing_up, Vec3::new(0.0, 0.0, 1.0)), "no pitch, no roll");
}

/// A zero velocity (no position track has stored one) is `ToAngle` 0: the actor faces the stage's +y.
#[test]
fn action_orientation_follows_curve_update_0x007cfd60_a_zero_velocity_faces_the_stages_y() {
    assert!(near(follows(Vec3::ZERO, UNTURNED).0, Vec3::new(0.0, 1.0, 0.0)));
    let q = Quat::from_rotation_z(-1.2);
    assert!(near(
        follows(Vec3::ZERO, (Vec3::ZERO, q)).0,
        q.rotate(Vec3::new(0.0, 1.0, 0.0))
    ));
}

/// 0x007D32F0 and 0x007D1280: a track sets the place absolutely each update; AutoAdjustHeight adds its lift to
/// wherever the actor stands at each update, in the file's order.
#[test]
fn a_track_sets_the_place_and_the_height_adjust_adds_to_it() {
    let actors = [actor(
        7,
        vec![
            action(ActionKind::MoveSpline, 10, 0.0, 2.0),
            action(ActionKind::AutoAdjustHeight, 30, 0.0, 2.0),
        ],
    )];
    let host = Flat { value: 2.0, ..FLAT };
    let (mut state, mut player) = ran(&actors, &host, 1.0);
    assert_eq!(state.position, Some(Vec3::new(2.0, 2.0, 2.25)));
    run(&actors, &host, 1.5, &mut state, &mut player);
    assert_eq!(
        state.position,
        Some(Vec3::new(2.0, 2.0, 2.25)),
        "the track sets it afresh"
    );
}

/// 0x007D1280: with no place set yet the lift starts from where the creature was bound, else from the origin on the
/// stage.
#[test]
fn the_height_adjust_starts_from_where_the_actor_stands() {
    let actors = [actor(7, vec![action(ActionKind::AutoAdjustHeight, 30, 0.0, 2.0)])];
    let ctx = Ctx {
        auto_lift: 0.25,
        mapped: &[true],
        bound_at: &[Some((Vec3::new(4.0, 5.0, 6.0), Quat::IDENTITY))],
        ..cut(&actors, &FLAT)
    };
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    advance(&ctx, 0, 1.0, true, &[None], &mut state, &mut player);
    assert_eq!(state.position, Some(Vec3::new(4.0, 5.0, 6.25)));
}

/// MoveSpline (0x007D32F0) places through `SetStagePlace` (0x007D0660, CALL 0x007D3388): the stage's place plus the
/// stage's turn of the origin's place plus the origin's turn of the curves' values.
#[test]
fn a_track_places_its_actor_through_the_stage() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let mut placed = actor(7, Vec::new());
    placed.origin_position = Vec3::new(0.0, 3.0, 0.0);
    placed.origin_orientation = quarter;
    // The curves' (1, 0, 0) turned by the origin is (0, 1, 0); from the origin's place, (0, 4, 0) on the stage;
    // turned by the stage, (-4, 0, 0); from the stage's place, (6, 0, 2).
    let world = track_position(&placed, Vec3::new(1.0, 0.0, 0.0), (Vec3::new(10.0, 0.0, 2.0), quarter));
    assert!(near(world, Vec3::new(6.0, 0.0, 2.0)), "{world:?}");
    // On an unturned stage with an unturned origin: the three places summed.
    placed.origin_orientation = Quat::IDENTITY;
    let flat = track_position(
        &placed,
        Vec3::new(1.0, 0.0, 0.0),
        (Vec3::new(10.0, 0.0, 2.0), Quat::IDENTITY),
    );
    assert_eq!(flat, Vec3::new(11.0, 3.0, 2.0));
}

/// A linear curve through `(time, value)` vertices.
fn linear(points: &[(f32, f32)]) -> Vec<Vertex> {
    points
        .iter()
        .map(|&(time, value)| Vertex {
            time,
            value,
            transition: 1,
            ..Vertex::default()
        })
        .collect()
}

/// A MoveSpline from 1 to 5 whose curve 0 rises 1 a second to 2 and 4 a second after, curve 1 2 a second, curve 2
/// falling 1 a second.
fn sloped_track() -> Action {
    let mut x = action(ActionKind::MoveSpline, 10, 1.0, 5.0);
    x.curves = vec![
        linear(&[(0.0, 0.0), (2.0, 2.0), (4.0, 10.0)]),
        linear(&[(0.0, 0.0), (4.0, 8.0)]),
        linear(&[(0.0, 0.0), (4.0, -4.0)]),
    ];
    x
}

/// 0x007D33F1..0x007D3452: the velocity stored on the actor (+0x70) is the slopes of curves 0, 1 and 2 (`SlopeAt`
/// 0x007D2760), each at tLocal plus the start (`FADD [ESI+4]`), so at the cut's time: an action from 1 updated at
/// the cut's 3 takes curve 0's second segment (4), not the first's at the local 2 (1). The slopes are stored as
/// they are, not turned by the origin or the stage.
#[test]
fn action_move_spline_update_0x007d32f0_stores_the_curves_slopes_at_the_cuts_time() {
    let quarter = Quat::from_rotation_z(FRAC_PI_2);
    let mut a = actor(7, vec![sloped_track()]);
    a.origin_orientation = quarter;
    let actors = [a];
    let ctx = Ctx {
        stage: (Vec3::new(1.0, 2.0, 3.0), quarter),
        ..cut(&actors, &FLAT)
    };
    let (mut state, mut player) = (ActorState::default(), PlayerState::default());
    update_action(&ctx, 0, 0, 3.0, &mut state, &mut player);
    assert_eq!(state.velocity, Vec3::new(4.0, 2.0, -1.0));
    assert_eq!(track_velocity(&actors[0].actions[0], 3.0), Vec3::new(4.0, 2.0, -1.0));
    assert_eq!(
        track_velocity(&actors[0].actions[0], 2.0).x,
        1.0,
        "the local time reads the first segment"
    );
}

/// 0x007D3307..0x007D3388: the place is the curves' values at the cut's time put through the origin and the stage,
/// whatever the actor stood at before: one already placed elsewhere is put on the track's place.
#[test]
fn action_move_spline_update_0x007d32f0_sets_the_place_whatever_it_was() {
    let actors = [actor(7, vec![action(ActionKind::MoveSpline, 10, 0.0, 4.0)])];
    let host = Flat { value: 2.0, ..FLAT };
    let state = step_placed(
        &actors,
        &host,
        (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY),
        0.0,
        Vec3::new(50.0, 50.0, 50.0),
    );
    assert_eq!(state.position, Some(Vec3::new(3.0, 2.0, 2.0)));
}

/// The slopes are stored after the place (the `SlopeAt` CALLs follow 0x007D3388), and an OrientationFollowsCurve
/// after the track in the file's order (0x007CFD60) turns the actor by this update's velocity: curve 0 rising, the
/// actor faces +x, not the +y a zero velocity gives.
#[test]
fn action_move_spline_update_0x007d32f0_a_following_turn_reads_this_updates_velocity() {
    let mut track = action(ActionKind::MoveSpline, 10, 0.0, 4.0);
    track.curves = vec![linear(&[(0.0, 0.0), (4.0, 4.0)]), linear(&[(0.0, 0.0), (4.0, 0.0)])];
    let actors = [actor(
        7,
        vec![track, action(ActionKind::OrientationFollowsCurve, 20, 0.0, 4.0)],
    )];
    let (state, _) = ran(&actors, &FLAT, 1.0);
    assert_eq!(state.velocity, Vec3::new(1.0, 0.0, 0.0));
    let turn = state.orientation.expect("the follow turns the actor");
    assert!(near(turn.rotate(Vec3::Y), Vec3::X), "{:?}", turn.rotate(Vec3::Y));
}

/// `SetStageLocalOrientation` (0x007CF6B0): the world turn is stage x local, the stage the first operand of
/// `Quaternion::Multiply` (0x004CB640, CALL 0x007CF6D2); an orientation track's local turn is origin x curves.
#[test]
fn set_stage_local_orientation_world_is_stage_times_local() {
    let mut a = actor(1, Vec::new());
    a.origin_orientation = Quat::from_yaw_pitch_roll(20.0, 0.0, 0.0);
    let stage = (Vec3::new(4.0, 2.0, 0.0), Quat::from_yaw_pitch_roll(45.0, 10.0, 0.0));
    let turn = track_orientation(&a, Vec3::new(30.0, 15.0, 5.0), stage);
    let local = a.origin_orientation * crate::conversation::cutscene::euler(30.0, 15.0, 5.0);
    assert!(same_turn(turn, stage.1 * local), "{turn:?}");
}

/// `ActionRotate::Update` (0x007D3460): the origin is the left operand of its `Quaternion::Multiply` (0x004CB640,
/// CALL 0x007D34D9, +0xF0 pushed first): origin x curves' turn, not curves' turn x origin.
#[test]
fn action_rotate_update_0x007d3460_turns_the_curves_by_the_origin_on_the_left() {
    let mut a = actor(1, Vec::new());
    a.origin_orientation = Quat::from_rotation_z(FRAC_PI_2);
    let ypr = euler(0.0, 90.0, 0.0);
    let turn = track_orientation(&a, Vec3::new(0.0, 90.0, 0.0), UNTURNED);
    assert!(same_turn(turn, a.origin_orientation * ypr), "{turn:?}");
    assert!(!same_turn(turn, ypr * a.origin_orientation), "{turn:?}");
}

/// One Rotate action's update at the cut's 1 over a [`Curves`] host (curve c reads 100 c + 1), from `before`.
fn rotate_from(before: ActorState) -> ActorState {
    update_from(ActionKind::Rotate, before)
}

/// One action of `kind`'s update at the cut's 1 over a [`Curves`] host (curve c reads 100 c + 1), from `before`.
fn update_from(kind: ActionKind, before: ActorState) -> ActorState {
    let actors = [actor(7, vec![action(kind, 10, 0.0, 4.0)])];
    let ctx = cut(&actors, &Curves);
    let (mut state, mut player) = (before, PlayerState::default());
    update_action(&ctx, 0, 0, 1.0, &mut state, &mut player);
    state
}

/// 0x007D3470..0x007D34C4: curve 0 is the yaw, curve 1 the pitch, curve 2 the roll (`FromYawPitchRoll` 0x004EE200),
/// each read at the cut's time; the turn is set absolutely, whatever the actor's was.
#[test]
fn action_rotate_update_0x007d3460_sets_the_turn_from_yaw_pitch_roll_curves() {
    let state = rotate_from(ActorState {
        orientation: Some(Quat::from_rotation_x(1.0)),
        ..ActorState::default()
    });
    let turn = state.orientation.expect("the rotate sets a turn");
    assert!(same_turn(turn, euler(1.0, 101.0, 201.0)), "{turn:?}");
    assert!(!same_turn(turn, euler(201.0, 101.0, 1.0)), "{turn:?}");
}

/// 0x007D34E5: only `SetStageLocalOrientation` is called, so the actor's place is left as it stood.
#[test]
fn action_rotate_update_0x007d3460_leaves_the_place() {
    let place = Vec3::new(3.0, 4.0, 5.0);
    let state = rotate_from(ActorState {
        position: Some(place),
        ..ActorState::default()
    });
    assert_eq!(state.position, Some(place));
    assert_eq!(rotate_from(ActorState::default()).position, None);
}

/// `ActionCameraFOV::Update` (0x007D3500): `FSTP [EAX+0x64]` (0x007D3515) stores curve 0 as the field of view over
/// whatever it was, with no blend: an actor at 90 is at curve 0's 1 after the update.
#[test]
fn action_camera_fov_update_0x007d3500_replaces_the_field_of_view() {
    let state = update_from(
        ActionKind::CameraFov,
        ActorState {
            fov: Some(90.0),
            ..ActorState::default()
        },
    );
    assert_eq!(state.fov, Some(1.0));
}

/// 0x007D3500: the field of view is the one store; the place and turn are left as they stood.
#[test]
fn action_camera_fov_update_0x007d3500_leaves_the_place_and_turn() {
    let place = Vec3::new(3.0, 4.0, 5.0);
    let turn = Quat::from_rotation_z(0.5);
    let state = update_from(
        ActionKind::CameraFov,
        ActorState {
            position: Some(place),
            orientation: Some(turn),
            ..ActorState::default()
        },
    );
    assert_eq!((state.position, state.orientation), (Some(place), Some(turn)));
    let fresh = update_from(ActionKind::CameraFov, ActorState::default());
    assert_eq!((fresh.position, fresh.orientation), (None, None));
}

/// `SetStageLocalOrientation` (0x007CF6B0): the world turn is stage x local, the stage the first operand of
/// `Quaternion::Multiply` (0x004CB640, CALL 0x007CF6D2), not local x stage.
#[test]
fn set_stage_local_orientation_stage_is_left_operand() {
    let stage_turn = Quat::from_rotation_z(FRAC_PI_2);
    let local = euler(0.0, 90.0, 0.0);
    let stage = (Vec3::ZERO, stage_turn);
    let turn = track_orientation(&actor(1, Vec::new()), Vec3::new(0.0, 90.0, 0.0), stage);
    assert!(same_turn(turn, stage_turn * local), "{turn:?}");
    assert!(!same_turn(turn, local * stage_turn), "{turn:?}");
}

/// An unturned stage leaves the local turn as it is; a local identity stands turned as the stage (a jump with no
/// stage file).
#[test]
fn set_stage_local_orientation_identity_either_side() {
    let local = euler(30.0, 15.0, 5.0);
    let turn = track_orientation(&actor(1, Vec::new()), Vec3::new(30.0, 15.0, 5.0), UNTURNED);
    assert!(same_turn(turn, local), "{turn:?}");
    let q = Quat::from_yaw_pitch_roll(60.0, 0.0, 0.0);
    let (_, jumped) = jump_to_place_pose(false, |_| None, "a", "", Vec3::ZERO, q, |p| p);
    assert_eq!(jumped, q);
}

/// Set then read back by `GetStageLocalOrientation` (0x007CF6F0, conj(stage) x world): the local turn again.
#[test]
fn set_stage_local_orientation_round_trips_through_get() {
    let stage = (Vec3::ZERO, Quat::from_yaw_pitch_roll(70.0, -20.0, 10.0));
    let angles = Vec3::new(30.0, 15.0, 5.0);
    let turn = track_orientation(&actor(1, Vec::new()), angles, stage);
    let back = get_stage_local_orientation(turn, stage.1);
    assert!(same_turn(back, euler(angles.x, angles.y, angles.z)), "{back:?}");
}

/// `ActionOrientationFollowsCurve::Update` (0x007CFD60): the stage's turn times the yaw of the stored velocity's
/// heading (set through `SetStageLocalOrientation` 0x007CF6B0).
#[test]
fn orientation_follows_curve_is_stage_times_heading() {
    let stage = (Vec3::ZERO, Quat::from_yaw_pitch_roll(25.0, 0.0, 0.0));
    let velocity = Vec3::new(-1.0, 1.0, 0.0);
    let heading = crate::conversation::cutscene::heading_degrees(velocity.xy());
    let turn = heading_turn(velocity, stage);
    assert!(same_turn(turn, stage.1 * euler(heading, 0.0, 0.0)), "{turn:?}");
    // Along +y the heading is 0: the turn is the stage's own.
    assert!(same_turn(heading_turn(Vec3::new(0.0, 2.0, 0.0), stage), stage.1));
}
