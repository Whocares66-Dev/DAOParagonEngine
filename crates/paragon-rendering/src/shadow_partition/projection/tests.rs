use super::*;
use crate::shadow_partition::EMPTY;

fn splat(v: f32) -> Vec3 {
    Vec3::new(v, v, v)
}

fn caster_bounds(min: Vec3, max: Vec3, cast: bool) -> CasterBounds {
    CasterBounds { min, max, cast }
}

/// `FitProjection` (0x00453240, 0x00453266 to 0x004532F5): after a frame with casters, each of min and max x, y, z
/// is the last's plus 0.35 (0x00BF2088) of the way to this frame's.
#[test]
fn the_bounds_ease_from_the_last_frames_with_casters() {
    let was = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
    let now = caster_bounds(Vec3::new(10.0, -10.0, 20.0), Vec3::new(30.0, 0.0, 10.0), true);
    let got = fit_projection(Some(&was), now);
    assert_eq!(got.min, was.min + (now.min - was.min) * EASE);
    assert_eq!(got.max, was.max + (now.max - was.max) * EASE);
    assert!((got.min - Vec3::new(3.5, -3.5, 7.0)).length() < 1e-5);
    assert!((got.max - Vec3::new(17.0, 6.5, 10.0)).length() < 1e-5);
    assert!(got.cast);
}

/// 0x00453260: after a frame without casters, or with no last frame, the bounds are this frame's as they are.
#[test]
fn the_bounds_are_the_frames_own_after_a_frame_without_casters() {
    let was = caster_bounds(Vec3::ZERO, splat(10.0), false);
    let now = caster_bounds(Vec3::new(10.0, -10.0, 20.0), Vec3::new(30.0, 0.0, 21.0), true);
    for last in [Some(&was), None] {
        let got = fit_projection(last, now);
        assert_eq!((got.min, got.max, got.cast), (now.min, now.max, true));
    }
}

/// 0x00453266 and 0x0045342B: what a frame fits is the next's last, and its casters decide whether the next eases:
/// casters, casters (eased), none, casters (not eased).
#[test]
fn the_next_frame_eases_only_after_a_frame_with_casters() {
    let a = caster_bounds(Vec3::ZERO, splat(10.0), true);
    let b = caster_bounds(splat(10.0), splat(20.0), true);
    let first = fit_projection(None, a);
    let second = fit_projection(Some(&first), b);
    assert!((second.min - splat(3.5)).length() < 1e-5);
    let third = fit_projection(Some(&second), caster_bounds(EMPTY.min, EMPTY.max, false));
    assert!(!third.cast);
    let fourth = fit_projection(Some(&third), b);
    assert_eq!((fourth.min, fourth.max), (b.min, b.max));
}
