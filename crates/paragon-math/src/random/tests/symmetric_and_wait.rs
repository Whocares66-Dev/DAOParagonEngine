//! `RandomSymmetric`, `FanSearch`, `MovementPath::RandomWaitMs`, and `ChooseAwayGoal` stream tests.

use super::super::Randoms;
use super::super::lcg::{LCG_INCREMENT, LCG_MASK, LCG_MULTIPLIER, LCG_SHIFT, WAIT_MAX_MS, WAIT_MIN_MS};

/// 0x0073E0AD to 0x0073E0EA: FanSearch's inline draw is the same stream's next 15 bits, so modulo 2n less n it is
/// `RandomSymmetric(n)`'s draw (0x0073D540), and the two advance the stream alike.
#[test]
fn the_inline_draw_is_the_symmetric_streams() {
    let (mut a, mut b) = (Randoms::default(), Randoms::default());
    for _ in 0..50 {
        assert_eq!(a.symmetric_stream_below(60) as i32 - 30, b.symmetric(30));
    }
    assert_eq!(a.symmetric_stream_below(0), 0);
    assert_eq!(a.symmetric(7), b.symmetric(7), "a modulus of 0 draws nothing");
}

/// `RandomSymmetric` (0x0073D540) draws from -n to n - 1 on the generator the CRT's `rand` is: from launch state 0
/// its first draw is the known 38 of `srand(0)`.
#[test]
fn the_symmetric_draw_stays_within_its_bound_and_follows_the_crt_stream() {
    let mut r = Randoms::default();
    assert_eq!(r.symmetric(360), 38 - 360);
    assert!((0..1000).all(|_| (-360..360).contains(&r.symmetric(360))));
}

/// `RandomSymmetric` (0x0073D540, 0x0073D549 to 0x0073D554) steps the stream at 0x00C36C10 once per call, whatever
/// n is, and the step persists: the stream it leaves is the one the next draw of the same stream (FanSearch's)
/// takes up.
#[test]
fn each_symmetric_draw_steps_the_shared_stream_once_for_any_n() {
    for n in [360, 1, -5, 0x4000_0000, i32::MAX] {
        let (mut a, mut b) = (Randoms::default(), Randoms::default());
        a.symmetric(n);
        b.symmetric_stream_below(1);
        assert_eq!(
            a.symmetric_stream_below(30_000),
            b.symmetric_stream_below(30_000),
            "n = {n}"
        );
    }
}

/// The draw is bits 16 to 30 of `seed * 0x343FD + 0x269EC3` (0x0073D549 to 0x0073D55C): with 2n of 32768 the
/// modulus leaves the draw whole, so the answer is the draw less n, step after step from launch state 0.
#[test]
fn the_symmetric_draw_is_the_generators_fifteen_bits() {
    let mut r = Randoms::default();
    let mut seed = 0u32;
    for _ in 0..100 {
        seed = seed.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        let draw = ((seed >> LCG_SHIFT) & LCG_MASK) as i32;
        assert_eq!(r.symmetric(16384), draw - 16384);
    }
}

/// For a positive n the answer is the draw modulo 2n, less n (IDIV at 0x0073D566, remainder at 0x0073D569, SUB at
/// 0x0073D56B): from launch state 0, the draws 38, 7719, 21238 give these for n of 360 and 10.
#[test]
fn a_positive_n_answers_the_draw_modulo_two_n_less_n() {
    let mut r = Randoms::default();
    assert_eq!(r.symmetric(360), 38 - 360);
    assert_eq!(r.symmetric(10), 7719 % 20 - 10);
    assert_eq!(r.symmetric(360), 21238 % 720 - 360);
    let mut r = Randoms::default();
    let all: Vec<i32> = (0..2000).map(|_| r.symmetric(3)).collect();
    assert!(all.iter().all(|v| (-3..3).contains(v)));
    assert!(
        (-3..3).all(|v| all.contains(&v)),
        "every value from -n to n - 1 is reached"
    );
}

/// A negative n divides signed by a negative 2n (IDIV at 0x0073D566): the draw is never negative, so the remainder
/// is the draw modulo |2n|, and less n the answer is from |n| to 3|n| - 1.
#[test]
fn a_negative_n_answers_the_draw_modulo_minus_two_n_less_n() {
    let mut r = Randoms::default();
    assert_eq!(r.symmetric(-360), 38 + 360);
    assert_eq!(r.symmetric(-10), 7719 % 20 + 10);
    let mut r = Randoms::default();
    assert!((0..1000).all(|_| (5..15).contains(&r.symmetric(-5))));
}

/// The doubling wraps (LEA at 0x0073D563) and so does the subtraction (SUB at 0x0073D56B): n of 0x40000000 divides
/// by i32::MIN, which leaves the draw whole; n of i32::MAX divides by -2, and the remainder less i32::MAX stays in
/// range.
#[test]
fn the_doubling_and_the_subtraction_wrap() {
    let mut r = Randoms::default();
    assert_eq!(r.symmetric(0x4000_0000), 38 - 0x4000_0000);
    let mut r = Randoms::default();
    assert_eq!(r.symmetric(i32::MAX), 38 % 2 - i32::MAX);
    assert_eq!(r.symmetric(-0x4000_0001), 7719 + 0x4000_0001);
}

/// A divisor of 0 (n of 0, or i32::MIN, whose doubling wraps to 0) is the exe's divide fault at 0x0073D566; here it
/// answers 0 and leaves the stream where it stood.
#[test]
fn a_divisor_of_zero_answers_zero_with_no_draw() {
    let mut r = Randoms::default();
    assert_eq!(r.symmetric(0), 0);
    assert_eq!(r.symmetric(i32::MIN), 0);
    assert_eq!(r, Randoms::default());
    assert_eq!(r.symmetric(360), 38 - 360);
}

/// `MovementPath::RandomWaitMs` (0x00A62AE0, 0x00A62AEB to 0x00A62AF6): each wait steps its own seed (0x00C4C364)
/// once by the MSVC generator from 0, and the step persists into the next call: from launch the draws are the CRT's
/// 38, 7719, 21238, 2437.
#[test]
fn random_wait_ms_steps_its_own_seed_once_per_call() {
    let mut r = Randoms::default();
    let span = WAIT_MAX_MS - WAIT_MIN_MS;
    for draw in [38u32, 7719, 21238, 2437] {
        assert_eq!(r.random_wait_ms(), (draw % span + WAIT_MIN_MS) as i32);
    }
}

/// 0x00A62B02 and 0x00A62B05: the draw is bits 16 to 30 of the generator's new seed, followed step by step from 0.
#[test]
fn random_wait_ms_draws_the_generators_fifteen_bits() {
    let mut r = Randoms::default();
    let mut seed = 0u32;
    for _ in 0..200 {
        seed = seed.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        let draw = (seed >> LCG_SHIFT) & LCG_MASK;
        assert_eq!(
            r.random_wait_ms(),
            (draw % (WAIT_MAX_MS - WAIT_MIN_MS) + WAIT_MIN_MS) as i32
        );
    }
}

/// 0x00A62B0A to 0x00A62B13: the draw modulo the bounds' span (`s_randomWaitMaxMs` - `s_randomWaitMinMs`, 400 -
/// 200), plus the lower: the first wait is 238 ms, and the waits cover 200 to 399 ms and nothing else.
#[test]
fn random_wait_ms_answers_the_draw_modulo_the_span_plus_the_lower_bound() {
    let mut r = Randoms::default();
    assert_eq!(r.random_wait_ms(), 238);
    let waits: Vec<i32> = (0..20_000).map(|_| r.random_wait_ms()).collect();
    let (min, max) = (WAIT_MIN_MS as i32, WAIT_MAX_MS as i32);
    assert!(waits.iter().all(|w| (min..max).contains(w)));
    assert!(
        waits.contains(&min) && waits.contains(&(max - 1)),
        "both ends of the span are reached"
    );
}

/// The wait's stream (0x00C4C364) is not the shared one (0x00C31994) `RandomBelow` (0x0053DF70) draws:
/// `ReactToCreatureInTheWay` (0x007A3A20) rolls on the shared stream and then waits on its own, and neither draw
/// moves the other's stream.
#[test]
fn random_wait_ms_and_random_below_keep_their_own_streams() {
    let mut r = Randoms::default();
    assert_eq!(r.random_below(100), 38);
    assert_eq!(r.random_wait_ms(), 238, "the roll left the wait's stream at launch");
    assert_eq!(
        r.random_below(100),
        7719 % 100,
        "the wait left the shared stream where the roll put it"
    );
    assert_eq!(r.random_wait_ms(), 7719 % 200 + 200);
    let mut fresh = Randoms::default();
    fresh.random_wait_ms();
    fresh.random_wait_ms();
    assert_eq!(
        fresh.symmetric(360),
        38 - 360,
        "nor does it move RandomSymmetric's stream"
    );
}

/// `ChooseAwayGoal::s_randomSeed` (0x00C389D8): the MSVC generator on a seed of its own, from 0 its first draw the
/// known 38, modulo the bound; it moves neither the shared stream nor `Random`.
#[test]
fn choose_away_goal_0x007a5450_draws_its_own_stream() {
    let mut r = Randoms::default();
    assert_eq!(r.away_goal_below(720), 38);
    assert_eq!(r.away_goal_below(20), 7719 % 20);
    assert_eq!(r.away_goal_below(0), 0);
    let mut fresh = Randoms::default();
    assert_eq!(r.random_below(100_000), fresh.random_below(100_000));
    assert_eq!(r.next_word(), fresh.next_word());
}
