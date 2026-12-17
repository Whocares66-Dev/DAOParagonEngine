//! `RandomFloat`, CRT `rand`/`srand`, shared `RandomBelow`/`RandomUnitFloat`, look-at, and scale constant tests.

use super::super::{Randoms, SIGNED_UNIT_SCALE, UNIT_SCALE};

/// RandomFloat (0x0064EB20), RandomUnitFloat (0x0053DEF0) and the look-at
/// multiplier (0x006CB21B) each start at zero. Interleaving the draws
/// must yield the same seven scaled 15-bit draws on all three streams.
#[test]
fn unit_streams_start_with_the_games_sequence() {
    let mut r = Randoms::default();
    for bits in [
        0x3A98_0130,
        0x3E71_39E2,
        0x3F25_ED4C,
        0x3D98_5131,
        0x3E8A_5D15,
        0x3EB8_5571,
        0x3E82_B505,
    ] {
        assert_eq!(r.unit().to_bits(), bits);
        assert_eq!(r.random_unit_float().to_bits(), bits);
        assert_eq!(r.look_at_unit().to_bits(), bits);
    }
}

/// The stores at 0x0064EB52 and 0x0053DF1A round the top draw to 1.
#[test]
fn both_unit_streams_reach_zero_and_one() {
    for draw in [Randoms::unit, Randoms::random_unit_float] {
        let mut r = Randoms::default();
        let (mut low, mut high) = (false, false);
        for _ in 0..2_000_000 {
            let v = draw(&mut r);
            assert!((0.0..=1.0).contains(&v), "{v}");
            low |= v == 0.0;
            high |= v == 1.0;
            if low && high {
                break;
            }
        }
        assert!(low && high, "both ends reached");
    }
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

/// Paragon's look-at timers clamp an empty delay span to zero and add
/// the minimum. The game only defines RandomBelow (0x0053DF70) for nonzero spans.
#[test]
fn an_empty_look_at_delay_span_costs_no_draw() {
    let mut r = Randoms::default();
    assert_eq!(r.random_below(0), 0);
    assert_eq!(r.random_below(100), 38);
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
    for (n, expected) in [
        (1, 0),
        (2, 1),
        (7, 0),
        (100, 37),
        (1000, 855),
        (32767, 11797),
        (32768, 8365),
        (u32::MAX, 32285),
    ] {
        assert_eq!(r.random_below(n), expected, "{n}");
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

/// 0x00AF7EB0 and 0x00AF7EB8 hold 1/32767 and 2/32767 rounded to floats and widened back to doubles: each a little
/// under the true double, so the top draw, 32767, gives a little under 1 (and under 2).
#[test]
fn the_draw_scales_are_floats_widened() {
    assert_eq!(UNIT_SCALE, f64::from((1.0f64 / 32767.0) as f32));
    assert_eq!(SIGNED_UNIT_SCALE, f64::from((2.0f64 / 32767.0) as f32));
    const { assert!(UNIT_SCALE < 1.0 / 32767.0 && SIGNED_UNIT_SCALE < 2.0 / 32767.0) };
    const { assert!(32767.0 * UNIT_SCALE < 1.0) };
}
