use super::*;
use crate::ai::movement::MoveFlags;
use crate::ai::movement::motion::tests::flags;

/// The frame's whole milliseconds for the run lean tests, the same in seconds, and the run speed.
const LEAN_MS: i32 = 20;
const LEAN_DT: f32 = 0.02;
const LEAN_RUN: f32 = 4.0;

/// The heading turned by `angle` radians counter-clockwise (a left turn) from +y.
fn heading_at(angle: f32) -> Vec2 {
    Vec2::new(-angle.sin(), angle.cos())
}

/// `ComputeRunLean` (0x00A6A9A0) for a forward run with `turn` flags, out of combat with both clips at the run
/// speed unless said.
fn run_lean(lean: &mut Lean, flags: &MoveFlags, combat: bool, clips: bool, speed: f32, heading: Vec2) -> f32 {
    compute_run_lean(lean, clips, combat, flags, (speed, LEAN_RUN), LEAN_MS, heading)
}

/// A lean controller that has seen +y and then a left turn of 0.01 radian: a lean under way.
fn leaning() -> Lean {
    let mut lean = Lean::default();
    let f = flags(true, false, true, false);
    run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0));
    assert!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01)) < 0.0);
    lean
}

/// `EnterStop` 0x00A6AD50 calls `LeanController::Reset` (0x00A6AD65 -> 0x00A6E200): the lean, its rate and its
/// heading are forgotten, so the first heading after it only records and leans nothing.
#[test]
fn enter_stop_0x00a6ad50_resets_the_lean_controller() {
    let mut lean = leaning();
    lean.reset();
    assert_eq!(lean, Lean::default());
    let f = flags(true, false, true, false);
    assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.5)), 0.0);
}

/// `ComputeRunLean`'s gates: in combat (0x00A6A9B4), without both lean clips (0x00A6A9CA, 0x00A6A9E3), below the
/// run speed or at a NaN one (0x00A6A9F6), or with either strafe bit (0x00A6AA04, 0x00A6AA0C), the lean is 0 and
/// the controller untouched.
#[test]
fn compute_run_lean_0x00a6a9a0_gates_answer_zero_and_leave_the_controller() {
    let turning = flags(true, false, true, false);
    let strafing = |left: bool, right: bool| MoveFlags {
        strafe_left: left,
        strafe_right: right,
        ..turning
    };
    #[rustfmt::skip]
    let cases = [
        ("in combat", turning, true, true, LEAN_RUN),
        ("without the lean clips", turning, false, false, LEAN_RUN),
        ("below the run speed", turning, false, true, 2.0),
        ("a NaN speed", turning, false, true, f32::NAN),
        ("strafing left", strafing(true, false), false, true, LEAN_RUN),
        ("strafing right", strafing(false, true), false, true, LEAN_RUN),
    ];
    for (case, f, combat, clips, speed) in cases {
        let mut lean = leaning();
        let before = lean;
        assert_eq!(
            run_lean(&mut lean, &f, combat, clips, speed, heading_at(0.03)),
            0.0,
            "{case}"
        );
        assert_eq!(lean, before, "{case}");
    }
}

/// 0x00A6AA21: past the gates, the controller's Update: a left turn leans negative, a right one positive, the first
/// step the frame's seconds.
#[test]
fn compute_run_lean_answers_the_update_signed_by_the_turn() {
    let f = flags(true, false, true, false);
    for (turn, sign) in [(0.01f32, -1.0f32), (-0.01, 1.0)] {
        let mut lean = Lean::default();
        run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0));
        let got = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(turn));
        assert!((got - sign * LEAN_DT).abs() < 1e-6, "{got}");
    }
}

/// 0x00A6AA2A..0x00A6AA4E: Update's 0 with a lean left is the decay's answer, toward 0.
#[test]
fn compute_run_lean_decays_a_lean_on_a_frame_with_no_turn() {
    let f = flags(true, false, true, false);
    let mut lean = Lean::default();
    let mut heading = 0.0;
    run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
    // Four left turns of 0.01 radian: steps 0.02, 0.03, 0.04 (the cap, 0.002 a ms), 0.04: lean -0.13, step 0.04.
    let mut last = 0.0;
    for _ in 0..4 {
        heading += 0.01;
        last = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
    }
    assert!((last + 0.13).abs() < 1e-5, "{last}");
    // Held: the decay's step 0.04 x 1.5 toward 0.
    let decayed = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
    assert!((decayed + 0.07).abs() < 1e-5, "{decayed}");
}

/// 0x00A6AA3F: Update's 0 with no lean is 0, no decay: a first heading only records it.
#[test]
fn compute_run_lean_first_heading_is_zero_and_recorded() {
    let f = flags(true, false, true, false);
    let mut lean = Lean::default();
    assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0)), 0.0);
    assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0)), 0.0);
    // Recorded, and no decay's step begun: a turn from it leans by the first step, the frame's seconds.
    let got = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01));
    assert!((got + LEAN_DT).abs() < 1e-6, "{got}");
}

/// 0x00A6A9EC, 0x00A6AA13..0x00A6AA20: the gate is of the speed given against the run speed, and the milliseconds
/// and the heading go to the controller as given: a 50 ms frame's first step is 0.05.
#[test]
fn compute_run_lean_passes_its_speed_milliseconds_and_heading() {
    let f = flags(true, false, true, false);
    let mut lean = Lean::default();
    compute_run_lean(&mut lean, true, false, &f, (6.0, 6.0), 50, heading_at(0.0));
    // The same speed under a faster run: not asked.
    assert_eq!(
        compute_run_lean(&mut lean, true, false, &f, (6.0, 8.0), 50, heading_at(0.01)),
        0.0
    );
    let got = compute_run_lean(&mut lean, true, false, &f, (6.0, 6.0), 50, heading_at(0.01));
    assert!((got + 0.05).abs() < 1e-6, "{got}");
}

/// A frame the gates fail keeps the old heading: the next asked frame's turn is from it.
#[test]
fn compute_run_lean_unasked_frames_keep_the_old_heading() {
    let f = flags(true, false, true, false);
    let mut lean = Lean::default();
    run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0));
    // Turned while walking: not asked.
    assert_eq!(run_lean(&mut lean, &f, false, true, 2.0, heading_at(0.01)), 0.0);
    // Back at the run, the heading held since: a turn from +y.
    assert!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01)) < 0.0);
}

/// A lean controller holding `value` with the step `rate`, no heading yet.
fn lean_of(value: f32, rate: f32) -> Lean {
    Lean {
        heading: None,
        value,
        rate,
    }
}

/// 0x00A6DDCA: a lean of 0 (either sign) is answered as it is, the step untouched.
#[test]
fn decay_of_no_lean_answers_it_and_keeps_the_step() {
    for zero in [0.0f32, -0.0] {
        let mut lean = lean_of(zero, 0.3);
        assert_eq!(lean.decay(20).to_bits(), zero.to_bits());
        assert_eq!(lean, lean_of(zero, 0.3));
    }
}

/// 0x00A6DDD3..0x00A6DDF2: a step of 0 becomes the whole milliseconds over 1000 as a double, stored as a float.
#[test]
fn decay_first_step_is_the_milliseconds_over_1000() {
    let mut lean = lean_of(0.5, 0.0);
    assert_eq!(lean.decay(20), 0.5 - 0.02);
    assert_eq!(lean.rate.to_bits(), 0.02f32.to_bits());
    // Not the step length's 20 x 0.001f, an ulp above.
    assert_ne!(lean.rate, crate::ai::movement::ms_seconds(20));
}

/// 0x00A6DE0B..0x00A6DE23: a step grows by half where that is not over the cap, the cap itself included.
#[test]
fn decay_step_grows_by_half_up_to_the_cap() {
    let mut lean = lean_of(0.5, 0.04);
    lean.decay(20);
    assert_eq!(lean.rate, 0.04 * GROWTH);
    // At the cap exactly (30 ms: 1.5): kept.
    let mut at = lean_of(0.9, 1.0);
    at.decay(30);
    assert_eq!(at.rate, 1.5);
    // A frame of no time: the cap is 0, and so is the step.
    let mut still = lean_of(0.9, 0.5);
    assert_eq!(still.decay(0), 0.9);
    assert_eq!(still.rate, 0.0);
}

/// While a lean decays, a grown step over the cap shall become the cap: the milliseconds times the double at
/// 0x00AF70B0, which holds the float 0.05 widened, rounded to a float at the store. At 9 ms that is 0.45000002, an
/// ulp above the float 0.45 the decimal 0.05 would give. [Decay 0x00A6DDC0: 0x00A6DE05..0x00A6DE23]
#[test]
fn decay_step_over_the_cap_is_the_double_cap() {
    let mut capped = lean_of(-0.9, 0.8);
    capped.decay(20);
    assert_eq!(capped.rate, (20.0 * RATE_CAP_REVERSE) as f32);
    assert_eq!(capped.rate, 1.0);
    let mut nine = lean_of(0.9, 1.0);
    nine.decay(9);
    assert_eq!(nine.rate, (9.0 * f64::from(0.05_f32)) as f32);
    assert_eq!(nine.rate.to_bits(), 0.45f32.to_bits() + 1, "an ulp above 0.45");
}

/// 0x00A6DE32..0x00A6DE6B: a lean moves toward 0 by the step (grown by half) and stops at 0, a positive zero where
/// the step is the lean's own size.
#[test]
fn decay_moves_a_lean_toward_zero_and_stops_there() {
    #[rustfmt::skip]
    let cases = [
        ("a positive lean drops", (0.5, 0.04), 0.5 - 0.04 * GROWTH),
        ("a small positive lean stops at 0", (0.03, 0.04), 0.0),
        ("a positive lean the step's size", (0.75, 0.5), 0.0),
        ("a negative lean rises", (-0.5, 0.04), -0.5 + 0.04 * GROWTH),
        ("a small negative lean stops at 0", (-0.03, 0.04), 0.0),
        ("a negative lean the step's size", (-0.75, 0.5), 0.0),
    ];
    for (case, (value, rate), decayed) in cases {
        assert_eq!(lean_of(value, rate).decay(20).to_bits(), decayed.to_bits(), "{case}");
    }
}

/// 0x00A6DE48, 0x00A6DE6E: the answer is the lean stored; frame on frame it reaches 0, the step held under the cap.
#[test]
fn decay_answers_the_lean_and_reaches_zero() {
    let mut lean = lean_of(1.0, 0.0);
    let mut frames = 0;
    while lean.value != 0.0 {
        let answered = lean.decay(20);
        assert_eq!(answered, lean.value);
        assert!(lean.rate <= 1.0);
        frames += 1;
        assert!(frames < 20, "{}", lean.value);
    }
}

/// 0x00A6AA44: a frame with no turn after a turn decays from the step the turn left, not from the frame's seconds.
#[test]
fn decay_through_the_update_goes_on_from_the_turns_step() {
    let mut lean = Lean::default();
    let mut a = 0.0f32;
    lean.update(20, heading_at(a));
    for _ in 0..3 {
        a += 0.01;
        lean.update(20, heading_at(a));
    }
    let rate = lean.rate;
    assert!(rate > 0.02);
    let mut expected = lean;
    let decayed = expected.decay(20);
    assert_eq!(lean.update(20, heading_at(a)), decayed);
    assert_eq!(lean.rate, rate * GROWTH);
}

/// A lean controller holding `value` with the step `rate`, its last heading +y.
fn lean_from(value: f32, rate: f32) -> Lean {
    Lean {
        heading: Some(heading_at(0.0)),
        value,
        rate,
    }
}

/// 0x00A6DEEE..0x00A6DF23: with no heading yet, the heading is stored and 0 answered; the lean and step untouched.
#[test]
fn update_with_no_heading_records_it_and_answers_zero() {
    let mut lean = Lean::default();
    assert_eq!(lean.update(20, heading_at(0.3)), 0.0);
    assert_eq!(lean.heading, Some(heading_at(0.3)));
    assert_eq!((lean.value, lean.rate), (0.0, 0.0));
    let mut stepped = lean_of(0.0, 0.3);
    assert_eq!(stepped.update(20, heading_at(0.3)), 0.0);
    assert_eq!(stepped.rate, 0.3);
}

/// 0x00A6DFCC..0x00A6DFF5 with the caller's decay (0x00A6AA2A..0x00A6AA45): a turn under a thousandth of a radian
/// stores the heading and decays the lean; with no lean it answers 0, the step kept.
#[test]
fn update_below_a_thousandth_of_a_radian_decays() {
    let mut lean = lean_from(0.5, 0.04);
    let mut expected = lean_from(0.5, 0.04);
    let decayed = expected.decay(20);
    assert_eq!(lean.update(20, heading_at(0.0009)), decayed);
    assert_eq!((lean.value, lean.rate), (expected.value, expected.rate));
    assert_eq!(lean.heading, Some(heading_at(0.0009)));
    let mut still = lean_from(0.0, 0.3);
    assert_eq!(still.update(20, heading_at(0.0009)), 0.0);
    assert_eq!(still.rate, 0.3);
}

/// 0x00A6DFE7: a turn just over a thousandth of a radian is a turn, not a decay: a lean of 0 leaves it by the first
/// step.
#[test]
fn update_from_a_thousandth_of_a_radian_is_a_turn() {
    let mut lean = lean_from(0.0, 0.0);
    assert_eq!(lean.update(20, heading_at(0.0011)), -frame_seconds(20));
    assert_eq!(lean.rate, frame_seconds(20));
}

/// 0x00A6E016..0x00A6E02C: a frame of 0 ms has no floor under its seconds: the target is a full lean, the first
/// step 0 (the lean stays), a grown step kept over the reversal's cap of 0.
#[test]
fn update_of_a_zero_ms_frame_targets_a_full_lean() {
    let mut first = lean_from(0.5, 0.0);
    assert_eq!(first.update(0, heading_at(0.5)), 0.5);
    assert_eq!(first.rate, 0.0);
    // The target -1, a reversal from 0.5: the step 0.4 x 1.5.
    let mut grown = lean_from(0.5, 0.4);
    assert_eq!(grown.update(0, heading_at(0.5)), 0.5 - (f64::from(0.4f32) * 1.5) as f32);
    // The target -1 is the lean: the step zeroed.
    let mut full = lean_from(-1.0, 0.4);
    assert_eq!(full.update(0, heading_at(0.5)), -1.0);
    assert_eq!(full.rate, 0.0);
}

/// 0x00A6E0B2..0x00A6E0BF: the cross's z is taken from products not rounded to floats. Here they differ by 2^-46
/// (a float's products are equal): above 0, so a left turn.
#[test]
fn update_cross_is_taken_from_unrounded_products() {
    let e = f32::EPSILON;
    let mut lean = Lean {
        heading: Some(Vec2::new(-(1.0 + e), 1.0)),
        value: 0.0,
        rate: 0.0,
    };
    assert_eq!(
        lean.update(20, Vec2::new(1.0 + 2.0 * e, -(1.0 + e))),
        -frame_seconds(20)
    );
}

/// 0x00A6E01C..0x00A6E08F: the target is the angle over FULL_TURN times the frame's seconds, clamped to 1.
#[test]
fn update_target_is_the_angle_over_full_turn_seconds_clamped() {
    // A 1 s frame's first step is 1: the lean reaches the target, 0.5 / FULL_TURN.
    let mut lean = lean_from(0.0, 0.0);
    let got = lean.update(1000, heading_at(-0.5));
    assert!((got - 0.5 / FULL_TURN).abs() < 1e-5, "{got}");
    // 1 rad in half a second: past a full lean, clamped to 1 (the step 1, the cap 500 x 0.002).
    let mut fast = lean_from(0.0, 1.0);
    assert_eq!(fast.update(500, heading_at(1.0)), -1.0);
}

/// 0x00A6E0B2..0x00A6E0E6: a left turn (old x new above 0) leans negative, a right one positive;
/// 0x00A6E101..0x00A6E114: a step of 0 becomes the frame's seconds.
#[test]
fn update_left_turn_leans_negative_and_right_turn_positive() {
    let mut left = lean_from(0.0, 0.0);
    assert_eq!(left.update(20, heading_at(0.01)), -frame_seconds(20));
    assert_eq!(left.rate.to_bits(), 0.02f32.to_bits());
    let mut right = lean_from(0.0, 0.0);
    assert_eq!(right.update(20, heading_at(-0.01)), frame_seconds(20));
}

/// 0x00A6E0E8: after a turn the new heading is stored, the next turn measured from it.
#[test]
fn update_stores_the_new_heading_after_a_turn() {
    let mut lean = lean_from(0.0, 0.0);
    lean.update(20, heading_at(0.01));
    assert_eq!(lean.heading, Some(heading_at(0.01)));
    lean.update(20, heading_at(0.0105));
    // 0.0005 rad from the stored heading: no turn, so a decay of the lean toward 0.
    assert!(lean.value > -frame_seconds(20), "{}", lean.value);
}

/// 0x00A6E0EF..0x00A6E0FB, 0x00A6E1D9: a target equal to the lean zeroes the step and answers the lean.
#[test]
fn update_target_equal_to_the_lean_zeroes_the_step() {
    let mut lean = lean_from(-1.0, 0.3);
    assert_eq!(lean.update(20, heading_at(1.0)), -1.0);
    assert_eq!(lean.rate, 0.0);
}

/// 0x00A6E11A..0x00A6E13E, 0x00A6E144..0x00A6E180: on a reversal the step is the larger of 1.5 x step and 0.05 x
/// ms.
#[test]
fn update_reversal_step_is_at_least_the_reverse_cap() {
    // Grown 0.6 under the cap 1.0: the cap.
    let mut under = lean_from(0.5, 0.4);
    under.update(20, heading_at(0.01));
    assert_eq!(under.rate, (20.0 * RATE_CAP_REVERSE) as f32);
    // Grown 1.2 over the cap 0.5: the grown step; a negative lean turning right too.
    let mut over = lean_from(-0.5, 0.8);
    over.update(10, heading_at(-0.01));
    assert_eq!(over.rate, (f64::from(0.8f32) * 1.5) as f32);
}

/// 0x00A6E162..0x00A6E180: no reversal (or a lean of 0) takes the smaller of 1.5 x step and 0.002 x ms.
#[test]
fn update_same_side_step_is_at_most_the_cap() {
    let mut grown = lean_from(-0.1, 0.02);
    grown.update(20, heading_at(0.01));
    assert_eq!(grown.rate, (f64::from(0.02f32) * 1.5) as f32);
    let mut capped = lean_from(-0.1, 0.04);
    capped.update(20, heading_at(0.01));
    assert_eq!(capped.rate, (20.0 * RATE_CAP) as f32);
    // A lean of 0 is no reversal: the cap 0.04, not 0.05 x 20.
    let mut zero = lean_from(0.0, 0.4);
    zero.update(20, heading_at(0.01));
    assert_eq!(zero.rate, (20.0 * RATE_CAP) as f32);
}

/// 0x00A6E183..0x00A6E1CB: the lean moves toward the target by the step, set to the target itself where the step
/// reaches or passes it, either way; the answer is the lean stored.
#[test]
fn update_moves_toward_the_target_and_stops_on_it() {
    // Up by the step 0.15 toward a target of 1.
    let mut up = lean_from(0.3, 0.1);
    assert_eq!(
        up.update(1000, heading_at(-2.0)),
        0.3 + (f64::from(0.1f32) * 1.5) as f32
    );
    // Passing the target 1: set to it.
    let mut past = lean_from(0.9, 0.1);
    assert_eq!(past.update(1000, heading_at(-2.0)), 1.0);
    let mut left = lean_from(-0.9, 0.1);
    assert_eq!(left.update(1000, heading_at(2.0)), -1.0);
    // Down by the step toward a small target.
    let mut down = lean_from(0.9, 0.1);
    assert_eq!(
        down.update(1000, heading_at(-0.002)),
        0.9 - (f64::from(0.1f32) * 1.5) as f32
    );
    // Down past it: the target, small and positive.
    let mut onto = lean_from(0.1, 0.1);
    let got = onto.update(1000, heading_at(-0.002));
    assert!(got > 0.0 && got < 0.0013, "{got}");
    assert_eq!(got, onto.value);
}

/// 0x00A6E209..0x00A6E224 with Update 0x00A6DEEE..0x00A6DF23: reset clears the heading, so the next update takes
/// its heading as the first: stored, 0 answered, no turn measured from the old one.
#[test]
fn reset_clears_the_heading_so_the_next_update_starts_over() {
    let mut lean = lean_from(-0.4, 0.03);
    lean.reset();
    assert_eq!(lean.heading, None);
    assert_eq!(lean.update(20, heading_at(1.0)), 0.0);
    assert_eq!(
        lean,
        Lean {
            heading: Some(heading_at(1.0)),
            value: 0.0,
            rate: 0.0
        }
    );
    // The next turn is from the heading stored after the reset: the first step, the frame's seconds.
    assert_eq!(lean.update(20, heading_at(1.01)), -frame_seconds(20));
}

/// A heading turned by `degrees` from +y, anticlockwise (to the left) positive.
fn heading(degrees: f32) -> Vec2 {
    let a = degrees.to_radians();
    Vec2::new(-a.sin(), a.cos())
}

#[test]
fn a_left_turn_leans_left_and_a_straight_run_decays() {
    let mut lean = Lean::default();
    let (ms, dt) = (17, 0.017);
    lean.update(ms, heading(0.0));
    // 90 degrees a second to the left: the target is a full lean, negative.
    let mut a = 0.0;
    for _ in 0..120 {
        a += 90.0 * dt;
        lean.update(ms, heading(a));
    }
    assert!(lean.value < -0.9, "{}", lean.value);
    let (runf, left, right) = Lean::weights(lean.value);
    assert!(left > 0.9 && right == 0.0 && runf < 0.1);
    // Straight again: back to 0.
    for _ in 0..120 {
        lean.update(ms, heading(a));
    }
    assert_eq!(lean.value, 0.0);
}

#[test]
fn the_full_turn_is_the_exes_double_not_pi_over_two() {
    assert_eq!(f64::from_bits(0x3FF9_21FA_2000_0000) as f32, FULL_TURN);
    assert_ne!(FULL_TURN, std::f32::consts::FRAC_PI_2);
    // A turn of FULL_TURN rad/s is the lean's target 1 (the rate limit then moves the lean toward it).
    let (ms, dt) = (100, 0.1);
    let mut lean = Lean::default();
    lean.update(ms, Vec2::new(0.0, 1.0));
    let (s, c) = (FULL_TURN * dt).sin_cos();
    lean.update(ms, Vec2::new(-s, c));
    assert!(lean.value < 0.0 && lean.value >= -1.0);
}

#[test]
fn a_right_turn_leans_right_by_half_at_45_degrees_a_second() {
    let mut lean = Lean::default();
    let (ms, dt) = (17, 0.017);
    lean.update(ms, heading(0.0));
    let mut a = 0.0;
    for _ in 0..240 {
        a -= 45.0 * dt;
        lean.update(ms, heading(a));
    }
    assert!((lean.value - 0.5).abs() < 0.02, "{}", lean.value);
}
