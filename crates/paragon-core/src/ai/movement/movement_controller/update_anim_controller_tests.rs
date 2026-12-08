//! `MovementController::UpdateAnimController` (0x00A63CE0): `PushAnimInput` (0x00A63520), then, with an anim
//! controller, `MovementAnimController::Update` (0x00A6BF00).
use super::MovementController;
use crate::ai::movement::Motion;
use crate::ai::movement::{MoveFlags, compute_move_flags};
use crate::math::{Vec2, Vec3};

/// Fixture: a stop clip's row its clips' event 25 named.
const STOP_ROW: i32 = 74;

/// A controller running north-east, facing north, turning toward east, the flags it kept a backward move's.
fn running() -> MovementController<()> {
    let mut w = MovementController {
        motion: Motion::Moving,
        speed: 4.0,
        move_dir: Vec2::new(0.6, 0.8),
        desired_facing: Vec3::X,
        orientation: Vec3::Y,
        slope: Some(0.5),
        ..Default::default()
    };
    w.anim.z = 1.0;
    w.anim.stop_row = STOP_ROW;
    w.anim.kept_flags = MoveFlags {
        backward: true,
        ..MoveFlags::NONE
    };
    w
}

/// `Update` (0x00A63CFB) runs after the push: the flags kept (+0x44) are this frame's input's, not the last
/// frame's.
#[test]
fn update_anim_controller_0x00a63ce0_keeps_this_frames_flags() {
    let mut w = running();
    let first = w.update_anim_controller(true, 0.0, false).unwrap();
    assert_eq!(w.anim.kept_flags, compute_move_flags(&first));
    w.desired_facing = Vec3::new(-1.0, 0.0, 0.0);
    w.move_dir = Vec2::new(-0.6, 0.8);
    let second = w.update_anim_controller(true, 0.0, false).unwrap();
    assert_ne!(compute_move_flags(&first), compute_move_flags(&second));
    assert_eq!(w.anim.kept_flags, compute_move_flags(&second));
}

/// `Update` keeps no flags standing or stopping (states 0 and 3, 0x00A6BF22), whatever the input; moving or turning
/// it keeps `ComputeMoveFlags`' (0x00A6A0B0).
#[test]
fn update_anim_controller_0x00a63ce0_keeps_no_flags_standing_or_stopping() {
    for motion in [Motion::Idle, Motion::Stopping] {
        let mut w = running();
        w.motion = motion;
        w.update_anim_controller(true, 0.0, false).unwrap();
        assert_eq!(w.anim.kept_flags, MoveFlags::NONE, "{motion:?}");
    }
    for motion in [Motion::Moving, Motion::Turning] {
        let mut w = running();
        w.motion = motion;
        let input = w.update_anim_controller(true, 0.0, false).unwrap();
        assert_eq!(w.anim.kept_flags, compute_move_flags(&input), "{motion:?}");
    }
}

/// A forward move after the kept backward one: `UpdateMotion` (0x00A6BD80) forgets the stop clip named (+0x60).
/// Standing, no motion bit: `UpdateNoMotion`, nothing forgotten.
#[test]
fn update_anim_controller_0x00a63ce0_forgets_the_stop_when_the_backward_bit_changes() {
    let mut w = running();
    let input = w.update_anim_controller(true, 0.0, false).unwrap();
    let flags = compute_move_flags(&input);
    assert!(flags.forward && !flags.backward, "{flags:?}");
    assert_eq!(w.anim.stop_row, 0);

    let mut w = running();
    w.motion = Motion::Idle;
    w.update_anim_controller(true, 0.0, false).unwrap();
    assert_eq!(w.anim.stop_row, STOP_ROW);
}
