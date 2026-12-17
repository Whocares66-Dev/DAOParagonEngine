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
    run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01));
    lean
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
        assert_eq!(got, sign * LEAN_DT, "turn {turn}");
        assert_eq!(lean.rate, LEAN_DT, "turn {turn}");
    }
}

/// ComputeRunLean (0x00A6A9A0) decays from the last turn's step when the
/// heading is held. After steps 0.02, 0.03 and one or two capped steps of 0.04,
/// the next step towards zero is 0.06.
#[test]
fn compute_run_lean_decays_from_the_last_turns_step() {
    let f = flags(true, false, true, false);
    for (turns, before, after) in [(3, -0.09, -0.03), (4, -0.13, -0.07)] {
        let mut lean = Lean::default();
        let mut heading = 0.0;
        run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
        let mut last = 0.0;
        for _ in 0..turns {
            heading += 0.01;
            last = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
        }
        assert!((last - before).abs() < 1e-6, "{turns} turns: {last}");
        let decayed = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
        assert!((decayed - after).abs() < 1e-6, "{turns} turns: {decayed}");
        assert_eq!(lean.rate, 0.06_f32.next_up());
    }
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

/// ComputeRunLean (0x00A6A9A0) skips frames below run speed. On resuming the
/// run, the turn is measured from the last accepted heading, with the new frame time.
#[test]
fn compute_run_lean_skips_frames_below_the_run_speed() {
    let f = flags(true, false, true, false);
    for (ms, running, skipped, expected) in [(50, (6.0, 6.0), (6.0, 8.0), -0.05), (20, (4.0, 4.0), (2.0, 4.0), -0.02)] {
        let mut lean = Lean::default();
        let mut step = |speed, angle| compute_run_lean(&mut lean, true, false, &f, speed, ms, heading_at(angle));
        assert_eq!(step(running, 0.0), 0.0);
        assert_eq!(step(skipped, 0.01), 0.0);
        assert_eq!(step(running, 0.01), expected, "{ms} ms");
    }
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

/// Decay (0x00A6DDC0) starts with the frame's seconds, then grows by half up to
/// the cap. The cap is computed with 0.05f widened to double (0x00AF70B0), so at
/// 9 ms it is one float above 0.45.
#[test]
fn decay_step_by_previous_rate_and_frame_time() {
    for (value, rate, ms, step, after) in [
        (0.5, 0.0, 20, 0.02, 0.48),
        (0.5, 0.04, 20, 0.06, 0.44),
        (0.9, 1.0, 30, 1.5, 0.0),
        (0.9, 0.5, 0, 0.0, 0.9),
        (-0.9, 0.8, 20, 1.0, 0.0),
        (0.9, 1.0, 9, 0.45_f32.next_up(), 0.449_999_96),
    ] {
        let mut lean = lean_of(value, rate);
        assert_eq!(lean.decay(ms), after, "{value} at {rate} over {ms} ms");
        assert_eq!(lean.rate, step, "{value} at {rate} over {ms} ms");
    }
}

/// 0x00A6DE32..0x00A6DE6B: a lean moves toward 0 by the step (grown by half) and stops at 0, a positive zero where
/// the step is the lean's own size.
#[test]
fn decay_moves_a_lean_toward_zero_and_stops_there() {
    #[rustfmt::skip]
    let cases = [
        ("a positive lean drops", (0.5, 0.04), 0.44_f32),
        ("a small positive lean stops at 0", (0.03, 0.04), 0.0),
        ("a positive lean the step's size", (0.75, 0.5), 0.0),
        ("a negative lean rises", (-0.5, 0.04), -0.44),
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
    assert_eq!(lean.update(20, heading_at(0.0009)), 0.44);
    assert_eq!((lean.value, lean.rate), (0.44, 0.06));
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
    assert_eq!(lean.update(20, heading_at(0.0011)), -0.02);
    assert_eq!(lean.rate, 0.02);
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
    assert_eq!(grown.update(0, heading_at(0.5)), -0.100_000_024);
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
    assert_eq!(lean.update(20, Vec2::new(1.0 + 2.0 * e, -(1.0 + e))), -0.02);
}

/// Update (0x00A6DEE0) uses the quarter turn at 0x00B59BF0, 1.5707951784133911 rad/s.
#[test]
fn update_target_is_the_angle_over_full_turn_seconds_clamped() {
    // A half-radian turn in 1 s reaches the target. Using pi/2 instead would give 0.31830987.
    let mut lean = lean_from(0.0, 0.0);
    let got = lean.update(1000, heading_at(-0.5));
    assert_eq!(got, 0.318_310_1);
    // 1 rad in half a second: past a full lean, clamped to 1 (the step 1, the cap 500 x 0.002).
    let mut fast = lean_from(0.0, 1.0);
    assert_eq!(fast.update(500, heading_at(1.0)), -1.0);
}

/// 0x00A6E0E8: after a turn the new heading is stored, the next turn measured from it.
#[test]
fn update_stores_the_new_heading_after_a_turn() {
    let mut lean = lean_from(0.0, 0.0);
    lean.update(20, heading_at(0.01));
    assert_eq!(lean.heading, Some(heading_at(0.01)));
    lean.update(20, heading_at(0.0105));
    // 0.0005 rad from the stored heading: no turn, so a decay of the lean toward 0.
    assert!(lean.value > -0.02, "{}", lean.value);
}

/// 0x00A6E0EF..0x00A6E0FB, 0x00A6E1D9: a target equal to the lean zeroes the step and answers the lean.
#[test]
fn update_target_equal_to_the_lean_zeroes_the_step() {
    let mut lean = lean_from(-1.0, 0.3);
    assert_eq!(lean.update(20, heading_at(1.0)), -1.0);
    assert_eq!(lean.rate, 0.0);
}

/// Update (0x00A6DEE0) limits the step to 0.002f per ms on the same side
/// and imposes a minimum of 0.05f per ms on reversal.
#[test]
fn update_step_by_lean_and_turn_direction() {
    for (value, rate, ms, turn, expected) in [
        (0.5, 0.4, 20, 0.01, 1.0),
        (-0.5, 0.8, 10, -0.01, 1.2),
        (-0.1, 0.02, 20, 0.01, 0.03),
        (-0.1, 0.04, 20, 0.01, 0.04_f32.next_up()),
        (0.0, 0.4, 20, 0.01, 0.04_f32.next_up()),
    ] {
        let mut lean = lean_from(value, rate);
        lean.update(ms, heading_at(turn));
        assert_eq!(lean.rate, expected, "{value} at {rate} turning {turn}");
    }
}

/// 0x00A6E183..0x00A6E1CB: the lean moves toward the target by the step, set to the target itself where the step
/// reaches or passes it, either way; the answer is the lean stored.
#[test]
fn update_moves_toward_the_target_and_stops_on_it() {
    // Up by the step 0.15 toward a target of 1.
    let mut up = lean_from(0.3, 0.1);
    assert_eq!(up.update(1000, heading_at(-2.0)), 0.450_000_02);
    // Passing the target 1: set to it.
    let mut past = lean_from(0.9, 0.1);
    assert_eq!(past.update(1000, heading_at(-2.0)), 1.0);
    let mut left = lean_from(-0.9, 0.1);
    assert_eq!(left.update(1000, heading_at(2.0)), -1.0);
    // Down by the step toward a small target.
    let mut down = lean_from(0.9, 0.1);
    assert_eq!(down.update(1000, heading_at(-0.002)), 0.75);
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
    assert_eq!(lean.update(20, heading_at(1.01)), -0.02);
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
