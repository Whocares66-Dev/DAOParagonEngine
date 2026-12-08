use super::MovementController;
use crate::ai::movement::Motion;
use crate::math::Vec3;

/// Fixture: the creature is drawn (the byte +0x74) and holds no root-motion clip.
const DRAWN: bool = true;
const NO_CLIP: bool = false;

/// A controller standing idle, facing north.
fn standing() -> MovementController {
    MovementController {
        orientation: Vec3::Y,
        ..Default::default()
    }
}

/// When a facing more than a degree off its own is asked of a movement controller that stands idle and is free of a
/// root-motion clip, the controller shall keep the direction on the ground as its desired facing and go to its
/// standing turn, its orientation left for its updates to turn. [`MovementController::SetDesiredFacing` 0x00A638B0:
/// the store at 0x00A6391B, `SetState(4)` at 0x00A6398D]
#[test]
fn a_facing_asked_of_an_idle_controller_begins_its_standing_turn() {
    let mut c = standing();
    // East and up: only its part on the ground is kept.
    let turn = c
        .set_desired_facing_once(Vec3::new(3.0, 0.0, 4.0), DRAWN, NO_CLIP)
        .expect("the turn begins");
    assert_eq!(c.motion, Motion::Turning);
    assert!((c.desired_facing.x - 1.0).abs() < 1e-6 && c.desired_facing.y.abs() < 1e-6);
    assert_eq!(c.desired_facing.z, 0.0);
    assert!((turn.degrees - 90.0).abs() < 1e-3, "{turn:?}");
    assert_eq!(c.orientation, Vec3::Y);
}

/// While a movement controller is not idle, or stands held by a root-motion clip, or already faces the direction, a
/// facing asked of it shall only be kept as its desired facing, its state as it was; and a direction of no length
/// shall clear the desired facing. [`MovementController::SetDesiredFacing` 0x00A638B0: the state test at
/// 0x00A6396B.., the angle's at 0x00A63969, the clear at 0x00A63999]
#[test]
fn a_facing_asked_of_a_controller_not_free_to_turn_is_only_kept() {
    // Walking: the follower's next step writes its own over it.
    let mut walking = standing();
    walking.motion = Motion::Moving;
    assert_eq!(walking.set_desired_facing_once(Vec3::X, DRAWN, NO_CLIP), None);
    assert_eq!(walking.motion, Motion::Moving);
    assert_eq!(walking.desired_facing, Vec3::X);
    // Standing, drawn, a root-motion clip held: kept, never begun.
    let mut held = standing();
    assert_eq!(held.set_desired_facing_once(Vec3::X, DRAWN, true), None);
    assert_eq!(held.motion, Motion::Idle);
    assert_eq!(held.desired_facing, Vec3::X);
    // Already faced: nothing to turn.
    let mut faced = standing();
    assert_eq!(faced.set_desired_facing_once(Vec3::Y, DRAWN, NO_CLIP), None);
    assert_eq!(faced.motion, Motion::Idle);
    // No direction: the desired facing is cleared.
    let mut cleared = standing();
    cleared.desired_facing = Vec3::X;
    assert_eq!(cleared.set_desired_facing_once(Vec3::ZERO, DRAWN, NO_CLIP), None);
    assert_eq!(cleared.desired_facing, Vec3::ZERO);
}
