use super::clip::rotation_turns;
use super::placement::{ROOT_EASE_EPSILON, lerp_toward, lerp_yaw};
use super::update::{RootUpdate, root_motion_update};
use super::*;

/// A corpse is placed plainly (ApplyRootMotion 0x006A3150, +0x420 set): the clip's x and y, the ground's z, never a
/// z the clip or a table under it gives.
#[test]
fn a_dead_creatures_root_motion_is_a_plain_placement_at_the_ground() {
    assert_eq!(
        plain_placement(Vec3::new(-1.5, -3.3, 0.83), 0.0),
        Vec3::new(-1.5, -3.3, 0.0)
    );
}

/// Fixture: a frame's whole milliseconds.
const FRAME_MS: i32 = 16;
/// Fixture: a play rate of one half.
const HALF_RATE: f32 = 0.5;
/// Fixture: the milliseconds a frame of [`FRAME_MS`] makes at [`HALF_RATE`].
const HALF_RATE_STEP_MS: i32 = 8;
/// Fixture: the plain play rate.
const PLAIN_RATE: f32 = 1.0;
/// Fixture: a frame too short to step at a rate under 1 (a millisecond at nine tenths is under 1).
const SHORT_FRAME_MS: i32 = 1;
/// Fixture: nine tenths.
const SLOW_RATE: f32 = 0.9;

#[test]
fn root_motion_update_0x00a65ed0_eases_by_the_ms_not_the_scaled_step() {
    // At a rate of one half a frame advances the clip half its ms, and the lerps' share is the whole ms over what
    // is left (0x00A65F4C).
    assert_eq!(
        root_motion_update(FRAME_MS, HALF_RATE),
        Some(RootUpdate {
            step_ms: HALF_RATE_STEP_MS,
            lerp_ms: FRAME_MS
        })
    );
    assert_eq!(
        root_motion_update(FRAME_MS, PLAIN_RATE),
        Some(RootUpdate {
            step_ms: FRAME_MS,
            lerp_ms: FRAME_MS
        })
    );
    // A step under 1 returns before anything is eased (0x00A65F16).
    assert_eq!(root_motion_update(SHORT_FRAME_MS, SLOW_RATE), None);
}

#[test]
fn the_lerp_closes_on_its_target_by_the_end_time() {
    let (from, target) = (Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0));
    // A step of 17 ms with 341 ms left covers a twentieth of the way; the last step, all that is left.
    let p = lerp_toward(from, target, 17, 17, 341);
    assert!((p.x - 3.0 * 17.0 / 324.0).abs() < 1e-5, "{p:?}");
    let last = lerp_toward(from, target, 400, 17, 341);
    assert!(last.distance(target) < 1e-5, "a share capped at 1: {last:?}");
    // Past the end it holds.
    assert_eq!(
        lerp_toward(Vec3::new(1.0, 0.0, 0.0), target, 17, 341, 341),
        Vec3::new(1.0, 0.0, 0.0)
    );
    // Frames of 17 ms reach the target at the end.
    let (mut at, mut ms) = (from, 0);
    while ms < 341 {
        ms += 17;
        at = lerp_toward(at, target, 17, ms, 341);
    }
    assert!((at.x - target.x).abs() < 1e-4, "{at:?}");
}

/// `RootMotion::Update` (0x00A65ED0, 0x00A65F92-0x00A65FA4): a place at or within [`ROOT_EASE_EPSILON`] of its
/// target is left where it is, whatever the share.
#[test]
fn root_motion_update_0x00a65ed0_leaves_a_place_on_its_target() {
    let from = Vec3::new(1.0, 2.0, 0.0);
    let target = from + Vec3::new(ROOT_EASE_EPSILON / 2.0, 0.0, 0.0);
    assert_eq!(lerp_toward(from, target, 100, 0, 100), from);
}

/// `RootMotion::Update` (0x00A65ED0, 0x00A65FB0): the place goes along `Vector3::Normalized` (0x00451A30) of what
/// is left, which is (1, 0, 0) for a squared length of 1e-6 or less: half a millimetre short along +y, the whole
/// share steps it half a millimetre along +x.
#[test]
fn root_motion_update_0x00a65ed0_steps_a_place_within_a_millimetre_along_x() {
    let target = Vec3::new(0.0, 0.0005, 0.0);
    let p = lerp_toward(Vec3::ZERO, target, 100, 0, 100);
    assert!((p.x - 0.0005).abs() < 1e-8 && p.y == 0.0 && p.z == 0.0, "{p:?}");
}

#[test]
fn the_yaw_takes_the_shortest_way() {
    // 0x00A65ED0: from 170 to -170 degrees is 20 to the left across the half turn, not 340 to the right; half the
    // share is half of it.
    let from = Quat::from_yaw_pitch_roll(170.0, 0.0, 0.0);
    let half = lerp_yaw(from, -170.0, 25, 50, 100);
    assert!(
        (half.yaw() + 180.0).abs() < 1e-3 || (half.yaw() - 180.0).abs() < 1e-3,
        "{}",
        half.yaw()
    );
    let whole = lerp_yaw(from, -170.0, 50, 50, 100);
    assert!((whole.yaw() + 170.0).abs() < 1e-3, "{}", whole.yaw());
}

/// 0x00A65ED0: at or past the end the orientation stays; a turn left of 1e-6 degrees or less leaves it as it is.
#[test]
fn root_motion_update_0x00a65ed0_eases_nothing_past_the_end_or_when_faced() {
    let from = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
    assert_eq!(lerp_yaw(from, -90.0, 10, 100, 100), from);
    assert_eq!(lerp_yaw(from, 40.0, 10, 0, 100), from);
}

/// `HasGobYaw` (0x00A394F0): a rotation sampled at the clip's length that is not a yaw (identity, or a pitch alone)
/// is no turn; a quarter turn about z is one, whatever the first key was.
#[test]
fn has_gob_yaw_tests_the_absolute_rotation_at_the_length() {
    let half = std::f32::consts::FRAC_PI_4.sin_cos();
    assert!(!rotation_turns(crate::math::Quat::IDENTITY));
    assert!(
        !rotation_turns(crate::math::Quat::from_xyzw(half.0, 0.0, 0.0, half.1)),
        "a pitch about x is not a yaw"
    );
    assert!(rotation_turns(crate::math::Quat::from_xyzw(0.0, 0.0, half.0, half.1)));
}
