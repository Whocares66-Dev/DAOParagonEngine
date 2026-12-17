//! `RandomSymmetric`, `FanSearch`, `MovementPath::RandomWaitMs`, and `ChooseAwayGoal` stream tests.

use super::super::Randoms;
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

/// RandomSymmetric (0x0073D540) uses signed division after wrapping the
/// doubled bound. Each row starts with draws 38, 7719 and 21238.
#[test]
fn symmetric_uses_signed_remainders_and_wrapping_bounds() {
    for (bounds, expected) in [
        ([360, 10, 360], [-322, 9, -2]),
        ([-360, -10, -360], [398, 29, 718]),
        ([16384; 3], [-16346, -8665, 4854]),
        (
            [0x4000_0000, i32::MAX, -0x4000_0001],
            [38 - 0x4000_0000, 1 - i32::MAX, 21238 + 0x4000_0001],
        ),
        ([i32::MAX, -0x4000_0001, 1], [-i32::MAX, 7719 + 0x4000_0001, -1]),
    ] {
        let mut r = Randoms::default();
        assert_eq!(bounds.map(|n| r.symmetric(n)), expected, "{bounds:?}");
    }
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

/// 0x0073D540 reaches both ends of the half-open range.
#[test]
fn symmetric_covers_its_range() {
    for (n, mut range) in [(360, -360..360), (-5, 5..15), (3, -3..3)] {
        let mut r = Randoms::default();
        let draws: Vec<_> = (0..20_000).map(|_| r.symmetric(n)).collect();
        assert!(draws.iter().all(|v| range.contains(v)));
        assert!(range.all(|v| draws.contains(&v)));
    }
}

/// 0x00A62AE0 maps its private stream to 200..400 ms (bounds at
/// 0x00C1CEC4 and 0x00C1CEC8). The first four raw draws are 38, 7719, 21238, 2437.
#[test]
fn random_wait_ms_follows_the_games_sequence_and_reaches_both_ends() {
    let mut r = Randoms::default();
    for ms in [238, 319, 238, 237, 255, 397, 365, 285] {
        assert_eq!(r.random_wait_ms(), ms);
    }
    let waits: Vec<_> = (0..20_000).map(|_| r.random_wait_ms()).collect();
    assert!(waits.iter().all(|w| (200..400).contains(w)));
    assert!(waits.contains(&200) && waits.contains(&399));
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
