//! The movement controller's transition rules (#353, #351): which start, stop and turn clip a move takes and how its root
//! motion is scaled, as `MovementController` and `MovementAnimController` choose them (DAOLib dev/ANIMATION.md, "Transition
//! clips"). The app's movement/transition.rs keeps the clips read from the install and the walker they are played on.

/// The stop clip's row as the chooser gives it to `EnterStop` (`GetTransitionClipId` 0x00A69BA0 with argument 1): the last one
/// event 25 named, none for none or the pause. s_startStopEnabled (0x00C1CFAC) is on and the strafing byte (+0x6F) off.
pub fn stop_row(named: i32) -> Option<i32> {
    let id = crate::movement::get_transition_clip_id(true, false, true, 0, 0, named);
    (id != 0).then_some(id)
}

/// The least a stop's travel is scaled to, and the part of it the stop band counts from (double 0x00AE7FE8).
pub const STOP_TRAVEL_FLOOR: f32 = 0.25;

/// The tolerance of the controller's comparisons (double 0x00AE09B0).
pub const EPSILON: f32 = 1e-6;

/// The stop clip's translation scale (`EnterStop` 0x00A6AD50): with nothing less than 0 left (`0 > remaining` or NaN
/// jumps past it, 0x00A6AD90: exactly 0 left is scaled), its travel made the distance left (the division is unguarded,
/// 0x00A6ADD3), a quarter of it at least (the double 0x00AE7FE8: a ratio under it is raised to it, 0x00A6ADE4; a NaN
/// ratio is kept), with no upper bound; 1 with less than 0 left. A clip that moves nothing is never given (`transition_clip`
/// in walk.rs: no stop clip), so the division by a travel of 0 is not met.
pub fn stop_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining >= 0.0 {
        let ratio = remaining / travel;
        if ratio < STOP_TRAVEL_FLOOR {
            STOP_TRAVEL_FLOOR
        } else {
            ratio
        }
    } else {
        1.0
    }
}

/// The start's clip row and yaw scale (`EnterStart` 0x00A6AE30) for `angle`, the degrees between the move's direction
/// and the facing (`Vector::AngleBetween`), `left` its side (the turn bit 4) and `running` the target speed at the run's
/// (`IsRunSpeed` 0x00A69C70): under 45 degrees (0x00B59A6C) the straight start, 84 `pauserunf` or 85 `pausewalkf`; to
/// 157.5 (0x00B59A70) the 90-degree ones, 91/92 run right/left, 93/94 walk, the clip's turn scaled by angle / 90; beyond,
/// the 180-degree ones, 87/88 and 89/90, by angle / 180. Not ported: 86 `pausewalkb`, a start backwards (Paragon's
/// movers do not back).
pub fn start_row(angle: f32, left: bool, running: bool) -> (i32, f32) {
    let side = i32::from(left);
    let walk = 2 * i32::from(!running);
    if angle < 45.0 {
        (if running { 84 } else { 85 }, 1.0)
    } else if angle < 157.5 {
        (91 + side + walk, angle / 90.0)
    } else {
        (87 + side + walk, angle / 180.0)
    }
}

/// The start clip's translation scale (`EnterStart`): its travel shortened to the distance left when that is less, never
/// lengthened.
pub fn start_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining > 0.0 && remaining < travel {
        remaining / travel
    } else {
        1.0
    }
}

/// The standing turn's least angle for a clip, degrees (`EnterTurnInPlace` 0x00A6AFF0, the literal 30.0).
pub const TURN_CLIP_ANGLE: f32 = 30.0;

/// The standing turn's clip row (`EnterTurnInPlace`): none at 30 degrees or under; over, 61 `turnl90` to the left (turn
/// bit 4), 59 `turnr90` to the right, whatever the angle (the 180s, 58 and 60, are never used).
pub fn turn_row(angle: f32, left: bool) -> Option<i32> {
    (angle > TURN_CLIP_ANGLE).then_some(if left { 61 } else { 59 })
}

/// The turn clip's play rate (`EnterTurnInPlace`): the clip's `length` made `angle` / 120 seconds (0x00B59A78), at most
/// 1.3 (0x00B59AD0); with the combat flag 240 (0x00B59A7C) and 3.0 (0x00AE7130), which a turn out of combat never meets.
pub fn turn_rate(length: f32, angle: f32, combat: bool) -> f32 {
    let (base, most) = if combat { (240.0, 3.0) } else { (120.0, 1.3) };
    if angle <= EPSILON {
        return most;
    }
    (length * base / angle).min(most)
}

/// The turn clip's yaw scale (`EnterTurnInPlace`): its end turn made the angle, |angle / end yaw|; 0 for a clip with no
/// turn (0x00A6B10A).
pub fn turn_yaw_scale(angle: f32, end_yaw: f32) -> f32 {
    if end_yaw.abs() > EPSILON {
        (angle / end_yaw).abs()
    } else {
        0.0
    }
}

/// The controller's fast turn (`TurnTowardMovement` 0x00A63B20), run in every state but idle: toward `target` by at
/// most dt x 180 degrees / (0.4 - 0.28 |angle| / 180) seconds (doubles 0x00AE7128, 0x00B596E8), never past it. Radians.
pub fn fast_turn(facing: f32, target: f32, dt: f32) -> f32 {
    let angle = turn_between(facing, target);
    if angle.abs() <= EPSILON {
        return facing;
    }
    facing + crate::staging::turn_step(angle.to_degrees(), dt).to_radians()
}

/// The angle from one facing to another, radians, -pi to pi (positive to the left).
pub fn turn_between(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_clip_goes_by_the_angle() {
        assert_eq!(start_row(0.0, false, true), (84, 1.0));
        assert_eq!(start_row(44.9, true, true).0, 84);
        assert_eq!(start_row(10.0, false, false).0, 85);
        assert_eq!(start_row(45.0, false, true), (91, 0.5));
        assert_eq!(start_row(90.0, true, true), (92, 1.0));
        assert_eq!(start_row(90.0, false, false).0, 93);
        assert_eq!(start_row(90.0, true, false).0, 94);
        assert_eq!(start_row(157.4, false, true).0, 91);
        assert_eq!(start_row(157.5, false, true).0, 87);
        assert_eq!(start_row(180.0, true, true), (88, 1.0));
        assert_eq!(start_row(170.0, true, false).0, 90);
        assert!((start_row(135.0, false, true).1 - 1.5).abs() < 1e-6);
    }

    /// `EnterStop` 0x00A6AD50 at 0x00A6AD90: exactly nothing left is scaled too, to the floor; only less than nothing keeps 1.
    #[test]
    fn enter_stop_scales_with_nothing_left() {
        assert_eq!(stop_translation_scale(0.0, FIXTURE_TRAVEL), STOP_TRAVEL_FLOOR);
        assert_eq!(stop_translation_scale(FIXTURE_BEHIND, FIXTURE_TRAVEL), 1.0);
    }

    #[test]
    fn the_scales() {
        // The start's travel shortened, never lengthened.
        assert_eq!(start_translation_scale(0.186, 0.372), 0.5);
        assert_eq!(start_translation_scale(5.0, 0.372), 1.0);
        assert_eq!(start_translation_scale(0.0, 0.372), 1.0);
        // The stop's made the distance left, at least a quarter, no upper bound.
        assert!((stop_translation_scale(0.0479, 0.0958) - 0.5).abs() < 1e-6);
        assert_eq!(stop_translation_scale(0.01, 0.0958), 0.25);
        assert!((stop_translation_scale(0.1916, 0.0958) - 2.0).abs() < 1e-5);
        // The turn's yaw made the angle.
        assert!((turn_yaw_scale(45.0, -90.0) - 0.5).abs() < 1e-6);
        assert!((turn_yaw_scale(170.0, 90.0) - 170.0 / 90.0).abs() < 1e-6);
        assert_eq!(turn_yaw_scale(45.0, 0.0), 0.0);
        // The chooser: the pause is none.
        assert_eq!(stop_row(1), None);
        assert_eq!(stop_row(0), None);
        assert_eq!(stop_row(74), Some(74));
    }

    /// A 0.8 s turn clip: 90 degrees at 1.067 (0.75 s), 45 at the cap 1.3, 180 at 0.533 (1.5 s); the clip only over 30.
    #[test]
    fn the_turn_takes_angle_over_120_seconds() {
        assert!((turn_rate(0.8, 90.0, false) - 1.0667).abs() < 1e-3);
        assert_eq!(turn_rate(0.8, 45.0, false), 1.3);
        assert!((turn_rate(0.8, 180.0, false) - 0.5333).abs() < 1e-3);
        assert!((0.8 / turn_rate(0.8, 170.0, false) - 170.0 / 120.0).abs() < 1e-3);
        assert_eq!(turn_rate(0.8, 45.0, true), 3.0);
        assert_eq!(turn_row(30.0, true), None);
        assert_eq!(turn_row(31.0, true), Some(61));
        assert_eq!(turn_row(170.0, false), Some(59));
    }

    #[test]
    fn the_fast_turn_never_overshoots() {
        let dt = 1.0 / 60.0;
        // 90 degrees: 692 degrees a second at first.
        let after = fast_turn(0.0, std::f32::consts::FRAC_PI_2, dt);
        assert!((after.to_degrees() - 692.3 * dt).abs() < 0.1, "{}", after.to_degrees());
        let mut f = 0.0;
        for _ in 0..60 {
            f = fast_turn(f, 1.0, dt);
        }
        assert!((f - 1.0).abs() < 1e-6);
    }

    /// Fixture: a run stop's travel, metres.
    const FIXTURE_TRAVEL: f32 = 0.0958;

    /// Fixture: a distance left before the stop that is behind the creature, metres.
    const FIXTURE_BEHIND: f32 = -0.1;
}
