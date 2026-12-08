use super::*;

/// A channel chasing `target` from 0, having last stepped `last_step` over `last_dt`.
fn channel(target: f32, last_step: f32, last_dt: f32) -> Channel {
    Channel {
        target,
        current: 0.0,
        last_step,
        last_dt,
    }
}

/// 0x00586274-0x0058628D: dt is cut to [`MOST_STEP`] only when greater; at or under it, dt is used as given.
#[test]
fn the_dt_is_cut_only_past_the_cap() {
    let mut c = channel(1.0, 0.0, 0.0);
    c.advance(MOST_STEP, 2.0, 0.0);
    assert_eq!(c.current, ((f64::from(MOST_STEP) * 2.0) * 1.0) as f32);
    let mut c = channel(1.0, 0.0, 0.0);
    c.advance(0.03, 2.0, 0.0);
    assert_eq!(c.current, ((f64::from(0.03f32) * 2.0) * 1.0) as f32);
    let mut c = channel(1.0, 0.0, 0.0);
    c.advance(0.2, 2.0, 0.0);
    assert_eq!(c.current, ((f64::from(MOST_STEP) * 2.0) * 1.0) as f32);
}

/// 0x0058627C: an unordered compare keeps a NaN dt; the step is NaN, not one of 0.05 s.
#[test]
fn a_nan_dt_is_not_cut() {
    let mut c = channel(1.0, 0.0, 0.0);
    c.advance(f32::NAN, 2.0, 0.0);
    assert!(c.current.is_nan());
    let mut c = channel(1.0, 0.0, 0.0);
    c.advance(f32::NAN, 2.0, 7.0);
    assert!(c.last_dt.is_nan());
}

/// 0x00586291-0x0058629E: the step is `(dt * response) * (target - current)` rounded to a float once.
#[test]
fn the_step_is_rounded_once() {
    let mut c = Channel {
        target: 1.1,
        current: 0.3,
        last_step: 0.0,
        last_dt: 0.0,
    };
    c.advance(0.03, 7.3, 0.0);
    let step = ((f64::from(0.03f32) * f64::from(7.3f32)) * (f64::from(1.1f32) - f64::from(0.3f32))) as f32;
    assert_eq!(c.current, 0.3 + step);
}

/// 0x005862B0 -> 0x005863C3: with no limit the step is taken and the last step and dt stay as they were.
#[test]
fn with_no_limit_nothing_is_remembered() {
    let mut c = channel(1.0, 5.0, 0.5);
    c.advance(0.05, 10.0, 0.0);
    assert_eq!(c.current, ((f64::from(0.05f32) * 10.0) * 1.0) as f32);
    assert_eq!((c.last_step, c.last_dt), (5.0, 0.5));
}

/// 0x005862DA -> 0x00586382: a step no larger than the last is taken whole and remembered.
#[test]
fn a_smaller_step_is_taken_whole() {
    let mut c = channel(1.0, 10.0, 0.05);
    c.advance(0.05, 10.0, 2.0);
    assert_eq!(c.current, 0.5);
    assert_eq!((c.last_step, c.last_dt), (0.5, 0.05));
}

/// 0x005862E9 -> 0x00586397: a larger step over a dt that is not positive is taken whole and remembered.
#[test]
fn a_step_over_no_time_is_taken_whole() {
    let mut c = channel(1.0, 0.0, 0.05);
    c.advance(-0.01, 10.0, 2.0);
    let step = ((f64::from(-0.01f32) * 10.0) * 1.0) as f32;
    assert_eq!(c.current, step);
    assert_eq!((c.last_step, c.last_dt), (step, -0.01));
}

/// 0x005862F9 -> 0x005863AE: a larger step with no positive last dt is taken whole and remembered.
#[test]
fn a_first_step_is_taken_whole() {
    let mut c = channel(1.0, 0.0, 0.0);
    c.advance(0.05, 10.0, 2.0);
    assert_eq!(c.current, 0.5);
    assert_eq!((c.last_step, c.last_dt), (0.5, 0.05));
}

/// 0x00586302-0x0058637C: a larger step, dt and the last dt positive, is held to `limit` per second either way, and
/// the held step is what is remembered.
#[test]
fn a_larger_step_is_held_to_the_rate() {
    for (target, held) in [(1.0, 2.0f32 * 0.05), (-1.0, -2.0f32 * 0.05)] {
        let mut c = channel(target, 0.01, 0.05);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, held);
        assert_eq!((c.last_step, c.last_dt), (held, 0.05));
    }
}

/// 0x00586322, 0x00586337: the rate is raised to `-limit`, then cut to `limit`: a negative limit gives `limit`.
#[test]
fn a_negative_limit_gives_the_limit() {
    for target in [1.0, -1.0] {
        let mut c = channel(target, 0.01, 0.05);
        c.advance(0.05, 10.0, -2.0);
        assert_eq!(c.current, -2.0f32 * 0.05);
    }
}

/// 0x005862B0: a NaN limit takes the limited path; 0x00586322 and 0x00586337 leave the rate on unordered compares.
#[test]
fn a_nan_limit_leaves_the_rate() {
    let mut c = channel(1.0, 0.01, 0.05);
    c.advance(0.05, 10.0, f32::NAN);
    let step = ((f64::from(0.05f32) * 10.0) * 1.0) as f32;
    let kept = step / 0.05 * 0.05;
    assert_eq!(c.current, kept);
    assert_eq!((c.last_step, c.last_dt), (kept, 0.05));
}

/// `ClothWindChannel::Advance` (0x00586270) run twice with Redcliffe's response 10 and limit 7: the first step has
/// no earlier dt to compare with, so it is kept whole and remembered (0x005862F9); the next, grown, is held to the
/// limit times dt (0x00586302-0x0058637C).
#[test]
fn a_limit_holds_a_growing_step_to_its_rate() {
    let mut c = channel(100.0, 0.0, 0.0);
    c.advance(0.05, 10.0, 7.0);
    // The first step has no earlier dt to compare with; it is kept whole and recorded.
    assert!((c.current - 50.0).abs() < 1e-4);
    c.target = 1000.0;
    c.advance(0.05, 10.0, 7.0);
    // The step grew: held to limit * dt.
    assert!((c.current - 50.35).abs() < 1e-3);
}

/// 0x005862DA: a step exactly as large as the last is not held.
#[test]
fn an_equal_step_is_not_held() {
    let mut c = channel(1.0, 0.5, 0.05);
    c.advance(0.05, 10.0, 2.0);
    assert_eq!(c.current, 0.5);
    assert_eq!(c.last_step, 0.5);
}
