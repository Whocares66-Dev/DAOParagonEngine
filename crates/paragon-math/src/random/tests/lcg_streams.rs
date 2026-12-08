//! `RandomFloat`, CRT `rand`/`srand`, shared `RandomBelow`/`RandomUnitFloat`, look-at, and scale constant tests.

use super::super::lcg::{LCG_INCREMENT, LCG_MASK, LCG_MULTIPLIER, LCG_SHIFT};
use super::super::{FLOAT_LAUNCH, Randoms, SIGNED_UNIT_SCALE, UNIT_SCALE};

/// When the game is launched, RandomFloat's state shall be 0, so a launch's first RandomFloat is the draw 38 (bits
/// 16 to 30 of 0 * 0x343FD + 0x269EC3) times the scale, and every launch's sequence is the same. [0x00C349AC is
/// zero-filled at load; `MOV EAX, [0x00C349AC]; IMUL EAX, EAX, 0x343FD; ADD EAX, 0x269EC3` at 0x0064EB21]
#[test]
fn random_float_begins_as_the_exes_launch_does_and_stays_in_range() {
    let mut r = Randoms::default();
    assert_eq!(r.unit(), (38.0 * UNIT_SCALE) as f32);
    for _ in 0..10_000 {
        assert!((0.0..=1.0).contains(&r.unit()));
    }
}

/// `RandomFloat` (0x0064EB20) steps its state at 0x00C349AC by `state * 0x343FD + 0x269EC3`, wrapping (0x0064EB21
/// to 0x0064EB31), from [`FLOAT_LAUNCH`], and each number is the new state's bits 16 to 30 times the double at
/// 0x00AF7EB0, rounded to a float (0x0064EB36 to 0x0064EB52): call after call, the exe's sequence exactly.
#[test]
fn random_float_0x0064eb20_steps_its_state_and_scales_bits_16_to_30() {
    let mut r = Randoms::default();
    let mut state = FLOAT_LAUNCH;
    for _ in 0..1000 {
        state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        let draw = (state >> LCG_SHIFT) & LCG_MASK;
        assert_eq!(r.unit(), (f64::from(draw) * UNIT_SCALE) as f32);
    }
}

/// The number runs from 0 (a draw of 0) to 32767 times the double at 0x00AF7EB0 as a float (a draw of 0x7FFF), both
/// reached, and never past them.
#[test]
fn random_float_0x0064eb20_reaches_both_ends_of_its_range() {
    let top = (32767.0 * UNIT_SCALE) as f32;
    let mut r = Randoms::default();
    let (mut low, mut high) = (false, false);
    for _ in 0..2_000_000 {
        let v = r.unit();
        assert!((0.0..=top).contains(&v), "{v}");
        low |= v == 0.0;
        high |= v == top;
        if low && high {
            break;
        }
    }
    assert!(low && high, "both ends reached");
}

/// `RandomFloat`'s state is its own (0x00C349AC, read and written only by 0x0064EB20): drawing every other stream
/// leaves its sequence where it was, and drawing it leaves theirs.
#[test]
fn random_float_0x0064eb20_shares_no_stream() {
    let mut busy = Randoms::default();
    busy.next_word();
    busy.crt_rand();
    busy.random_below(100);
    busy.look_at_unit();
    busy.symmetric(10);
    busy.random_wait_ms();
    busy.away_goal_below(10);
    let mut quiet = Randoms::default();
    for _ in 0..10 {
        assert_eq!(busy.unit(), quiet.unit());
    }
    let mut drawn = Randoms::default();
    for _ in 0..10 {
        drawn.unit();
    }
    let mut fresh = Randoms::default();
    assert_eq!(drawn.next_word(), fresh.next_word());
    assert_eq!(drawn.crt_rand(), fresh.crt_rand());
    assert_eq!(drawn.random_below(30_000), fresh.random_below(30_000));
    assert_eq!(drawn.symmetric(16384), fresh.symmetric(16384));
}

/// A load goes on from where the stream stood, not from a fixed seed: a state handed on carries the sequence (the
/// exe reseeds neither stream), where a fresh default repeats it from the start.
#[test]
fn a_carried_stream_goes_on_and_a_fresh_one_repeats() {
    let mut run = Randoms::default();
    let first = (run.unit(), run.next_word());
    let carried_next = run.unit();
    let mut fresh = Randoms::default();
    assert_eq!((fresh.unit(), fresh.next_word()), first);
    assert_ne!(Randoms::default().unit(), carried_next);
}

/// The C runtime's `rand` is its own stream, the classic LCG from seed 1: its first draws are the textbook ones,
/// and moving it leaves `RandomFloat` and `Random` where they were.
#[test]
fn the_crt_rand_is_a_stream_of_its_own() {
    let mut r = Randoms::default();
    assert_eq!(r.crt_rand(), 41);
    assert_eq!(r.crt_rand(), 18467);
    let mut untouched = Randoms::default();
    assert_eq!((r.unit(), r.next_word()), (untouched.unit(), untouched.next_word()));
}

/// `srand` (0x008E6A81) writes the seed over the C runtime's state and nothing else: the next draw is the seed's
/// first (`srand(0)` gives 38, `srand(1)` 41), whatever was drawn before, and the other streams are where they
/// were.
#[test]
fn srand_0x008e6a81_restarts_the_crt_stream_from_its_seed_alone() {
    let mut r = Randoms::default();
    r.crt_rand();
    r.crt_rand();
    r.random_below(10);
    let before = r;
    r.crt_srand(0);
    assert_eq!(r.crt_rand(), 38);
    r.crt_srand(1);
    assert_eq!(r.crt_rand(), 41);
    assert_eq!(r.crt_rand(), 18467);
    let mut other = before;
    other.crt_srand(1);
    other.crt_rand();
    other.crt_rand();
    assert_eq!(r, other, "the state after the seed's draws, whatever came before");
    let mut shared = before;
    assert_eq!(
        r.random_below(30_000),
        shared.random_below(30_000),
        "the shared stream untouched"
    );
}

/// The shared stream and the look-at's own are two generators from 0: the first draws are the textbook ones
/// (41, 18467) of the MSVC LCG, each stream moves alone, and a unit is that draw times the double at 0x00AF7EB0.
#[test]
fn the_shared_and_look_at_streams_are_their_own() {
    let mut r = Randoms::default();
    assert_eq!(r.random_below(100_000), 38);
    assert_eq!(r.random_below(100_000), 7719);
    let mut fresh = Randoms::default();
    assert_eq!(fresh.look_at_unit(), (38.0 * UNIT_SCALE) as f32);
    assert_eq!(fresh.random_unit_float(), (38.0 * UNIT_SCALE) as f32);
    assert_eq!(fresh.random_unit_float(), (7719.0 * UNIT_SCALE) as f32);
    assert_eq!(fresh.random_below(0), 0);
}

/// `RandomUnitFloat` (0x0053DEF0) steps the shared state at 0x00C31994 once a call, `state * 0x343FD + 0x269EC3`
/// wrapping (0x0053DEF6 to 0x0053DF01), from 0 at launch, and each number is the new state's bits 16 to 30
/// (0x0053DF06, 0x0053DF09) times the double at 0x00AF7EB0, rounded to a float (0x0053DF1A): call after call, the
/// exe's sequence.
#[test]
fn random_unit_float_0x0053def0_steps_the_shared_state_and_scales_bits_16_to_30() {
    let mut r = Randoms::default();
    let mut state = 0u32;
    for _ in 0..1000 {
        state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        let draw = (state >> LCG_SHIFT) & LCG_MASK;
        assert_eq!(r.random_unit_float(), (f64::from(draw) * UNIT_SCALE) as f32);
    }
}

/// `RandomUnitFloat` and `RandomBelow` (0x0053DF70) draw one stream (0x00C31994): from launch the first two draws
/// are 38 and 7719 whichever function takes each, and the interleaved sequence is the single stream's.
#[test]
fn random_unit_float_0x0053def0_shares_its_stream_with_random_below() {
    let mut r = Randoms::default();
    assert_eq!(r.random_unit_float(), (38.0 * UNIT_SCALE) as f32);
    assert_eq!(r.random_below(100_000), 7719);
    let mut s = Randoms::default();
    assert_eq!(s.random_below(100_000), 38);
    assert_eq!(s.random_unit_float(), (7719.0 * UNIT_SCALE) as f32);

    let mut mixed = Randoms::default();
    let mut alone = Randoms::default();
    for i in 0..200 {
        let expected = alone.random_below(32_768);
        if i % 2 == 0 {
            assert_eq!(mixed.random_unit_float(), (f64::from(expected) * UNIT_SCALE) as f32);
        } else {
            assert_eq!(mixed.random_below(32_768), expected);
        }
    }
}

/// `RandomBelow(n)` (0x0053DF70) steps the shared state at 0x00C31994 once a call, `state * 0x343FD + 0x269EC3`
/// wrapping (0x0053DF75 to 0x0053DF80), from 0 at launch, and answers the new state's bits 16 to 30 modulo n,
/// unsigned (`DIV` at 0x0053DF8F): call after call, the exe's sequence, whatever n each call is given.
#[test]
fn random_below_0x0053df70_steps_the_shared_state_and_takes_bits_16_to_30_modulo_n() {
    let mut r = Randoms::default();
    let mut state = 0u32;
    for i in 0..1000u32 {
        let n = [1, 2, 7, 100, 1000, 32767, 32768, u32::MAX][(i % 8) as usize];
        state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        let draw = (state >> LCG_SHIFT) & LCG_MASK;
        assert_eq!(r.random_below(n), draw % n);
    }
}

/// The answer is always below n; for n above 32767 it is the 15-bit draw itself (38, then 7719, from launch); n of
/// 1 answers 0 but still steps the stream.
#[test]
fn random_below_0x0053df70_is_below_n_and_the_draw_itself_past_15_bits() {
    let mut r = Randoms::default();
    assert_eq!(r.random_below(32_768), 38);
    assert_eq!(r.random_below(u32::MAX), 7719);
    let mut one = Randoms::default();
    assert_eq!(one.random_below(1), 0);
    assert_eq!(one.random_below(100_000), 7719);
    let mut s = Randoms::default();
    for n in 1..2000u32 {
        assert!(s.random_below(n) < n);
    }
}

/// A roll of 100, as `ReactToCreatureInTheWay` (0x007A3A20) and `LookAt::Update` (0x006CAD80) draw it, gives every
/// number from 0 to 99 and nothing else.
#[test]
fn random_below_0x0053df70_a_roll_of_100_covers_0_to_99() {
    let mut r = Randoms::default();
    let mut seen = [false; 100];
    for _ in 0..100_000 {
        let v = r.random_below(100);
        assert!(v < 100, "{v}");
        seen[v as usize] = true;
    }
    assert!(seen.iter().all(|&s| s));
}

/// The shared stream is not `RandomFloat`'s (0x00C349AC) nor the look-at's (0x00C35780): drawing those leaves
/// `RandomUnitFloat`'s sequence where it was.
#[test]
fn random_unit_float_0x0053def0_is_not_moved_by_the_other_unit_streams() {
    let mut busy = Randoms::default();
    busy.unit();
    busy.look_at_unit();
    busy.next_word();
    busy.crt_rand();
    let mut quiet = Randoms::default();
    for _ in 0..10 {
        assert_eq!(busy.random_unit_float(), quiet.random_unit_float());
    }
}

/// The number runs from 0 (a draw of 0) to 32767 times the double at 0x00AF7EB0 (a draw of 0x7FFF): that product is
/// a little under 1, but the float store (0x0053DF1A) rounds it to 1, so both 0 and 1 are reached and nothing past
/// them.
#[test]
fn random_unit_float_0x0053def0_runs_from_zero_to_one_inclusive() {
    let top = (32767.0 * UNIT_SCALE) as f32;
    assert_eq!(top, 1.0);
    let mut r = Randoms::default();
    let (mut low, mut high) = (false, false);
    for _ in 0..2_000_000 {
        let v = r.random_unit_float();
        assert!((0.0..=top).contains(&v), "{v}");
        low |= v == 0.0;
        high |= v == top;
        if low && high {
            break;
        }
    }
    assert!(low && high, "both ends reached");
}

/// 0x00AF7EB0 and 0x00AF7EB8 hold 1/32767 and 2/32767 rounded to floats and widened back to doubles: each a little
/// under the true double, so the top draw, 32767, gives a little under 1 (and under 2).
#[test]
fn the_draw_scales_are_floats_widened() {
    assert_eq!(UNIT_SCALE, f64::from((1.0f64 / 32767.0) as f32));
    assert_eq!(SIGNED_UNIT_SCALE, f64::from((2.0f64 / 32767.0) as f32));
    const { assert!(UNIT_SCALE < 1.0 / 32767.0 && SIGNED_UNIT_SCALE < 2.0 / 32767.0) };
    const { assert!(32767.0 * UNIT_SCALE < 1.0) };
}
