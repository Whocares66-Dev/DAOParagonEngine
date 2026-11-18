//! The rings' requirements that are the melee approach's, kept beside the ring the approach walks to: its band
//! (`WithinBand` 0x007A3090), its arrival on its place and its reach (`InMeleeReach`, slot 33, 0x006A3D00), and its
//! standing rule (`CSSubActionHandler::MoveUpdate` 0x007A9130).

use super::*;
use crate::game::combat::melee_ring::{Stall, in_melee_reach, on_place, within_band};

/// The float just above `x`, and just below it (a positive `x`).
fn above(x: f32) -> f32 {
    f32::from_bits(x.to_bits() + 1)
}
fn below(x: f32) -> f32 {
    f32::from_bits(x.to_bits() - 1)
}

/// When the approach asks whether two places lie within a band, the band shall immediately hold a flat distance d
/// exactly when max(least - 0.05, 0) <= d <= most + 0.05, either way round. [WithinBand 0x007A3090: 0x007A30BD,
/// 0x007A30E7, 0x007A30F0, 0x007A3113, 0x007A3121; the double at 0x00AF70B0]
#[test]
fn the_approachs_band_holds_a_flat_distance_from_least_less_5_cm_to_most_and_5_cm() {
    /// (case, one place, the other, most, least, within)
    type Case = (&'static str, Vec3, Vec3, f32, f32, bool);
    let o = Vec3::ZERO;
    let x = |d: f32| Vec3::new(d, 0.0, 0.0);
    let cases: [Case; 19] = [
        (
            "places differing in height alone are 0 apart",
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(1.0, 2.0, 40.0),
            0.0,
            0.0,
            true,
        ),
        (
            "3 and 4 apart are 5 apart, whatever the height",
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(4.0, 6.0, -7.0),
            5.0,
            5.0,
            true,
        ),
        (
            "5 is past a most of 4.9",
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(4.0, 6.0, 0.0),
            4.9,
            0.0,
            false,
        ),
        (
            "5 is under a least of 5.1",
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(4.0, 6.0, 0.0),
            6.0,
            5.1,
            false,
        ),
        ("most and the slack holds", o, x(1.25), 1.2, 0.0, true),
        ("the float past it is out", o, x(above(1.25)), 1.2, 0.0, false),
        ("1.26 is out", o, x(1.26), 1.2, 0.0, false),
        (
            "the slack is the double: 0.05 as a float is out",
            o,
            x(0.05),
            0.0,
            0.0,
            false,
        ),
        ("the float under it is in", o, x(below(0.05)), 0.0, 0.0, true),
        (
            "least less the slack: 0.95 as a float is out",
            o,
            x(0.95),
            2.0,
            1.0,
            false,
        ),
        ("the float above it is in", o, x(above(0.95)), 2.0, 1.0, true),
        ("0.5 is under it", o, x(0.5), 2.0, 1.0, false),
        ("a bottom under 0 is 0: least 0", x(3.0), x(3.0), 1.0, 0.0, true),
        ("least 0.04", x(3.0), x(3.0), 1.0, 0.04, true),
        ("least -5", x(3.0), x(3.0), 1.0, -5.0, true),
        ("least 0.2 leaves 0 out", x(3.0), x(3.0), 1.0, 0.2, false),
        ("a least not a number holds nothing", o, o, 10.0, f32::NAN, false),
        ("a most not a number holds nothing", o, o, f32::NAN, 0.0, false),
        ("a least over most holds nothing", o, x(2.0), 1.0, 3.0, false),
    ];
    for (case, a, b, most, least, want) in cases {
        assert_eq!(within_band(a.xy(), b.xy(), most, least), want, "{case}");
        assert_eq!(
            within_band(b.xy(), a.xy(), most, least),
            want,
            "{case}, the other way round"
        );
    }
}

/// When the melee approach's walk asks whether it has arrived, the approach shall immediately answer yes exactly within
/// 0.05 m of its place, flat. [MoveUpdate 0x007A9130: WithinBand 0x007A3090 of the goal, most and least 0]
#[test]
fn the_approach_is_on_its_place_within_5_cm() {
    let here = Vec2::new(1.0, 1.0);
    // (case, its place, on it)
    let cases = [
        ("5 cm off", Vec2::new(1.0, 1.05), true),
        ("6 cm off", Vec2::new(1.0, 1.06), false),
        ("on it", here, true),
    ];
    for (case, place, want) in cases {
        assert_eq!(on_place(here, place), want, "{case}");
    }
}

/// When the approach asks whether an attacker is in melee reach, the creature shall immediately answer yes exactly
/// within both spaces and 1.2 m of its target in 3-D and 1.25 m of its place, flat. [InMeleeReach 0x006A3D00:
/// 0x006A3D16, 0x006A3D5C, 0x006A3D80, 0x006A3D96]
#[test]
fn an_attacker_is_in_melee_reach_within_both_spaces_and_1_2_m_and_on_its_place() {
    /// (case, the target's row, the attacker's row and place, its ring place, in reach)
    struct Case(&'static str, i32, i32, Vec3, Vec2, bool);
    let cases = [
        Case(
            "1.85 m: within 0.35 + 0.35 + 1.2",
            HUMAN,
            HUMAN,
            Vec3::new(1.85, 0.0, 0.0),
            Vec2::new(1.85, 0.0),
            true,
        ),
        Case(
            "1.95 m: past it",
            HUMAN,
            HUMAN,
            Vec3::new(1.95, 0.0, 0.0),
            Vec2::new(1.95, 0.0),
            false,
        ),
        Case(
            "1.85 m straight up",
            HUMAN,
            HUMAN,
            Vec3::new(0.0, 0.0, 1.85),
            Vec2::ZERO,
            true,
        ),
        Case(
            "1.95 m straight up: the height counts",
            HUMAN,
            HUMAN,
            Vec3::new(0.0, 0.0, 1.95),
            Vec2::ZERO,
            false,
        ),
        Case(
            "2.2 m between humans",
            HUMAN,
            HUMAN,
            Vec3::new(2.2, 0.0, 0.0),
            Vec2::new(2.2, 0.0),
            false,
        ),
        Case(
            "2.2 m to a wider target",
            WIDE,
            HUMAN,
            Vec3::new(2.2, 0.0, 0.0),
            Vec2::new(2.2, 0.0),
            true,
        ),
        Case(
            "2.2 m from a wider attacker",
            HUMAN,
            WIDE,
            Vec3::new(2.2, 0.0, 0.0),
            Vec2::new(2.2, 0.0),
            true,
        ),
        Case(
            "1.2 m from its place",
            HUMAN,
            HUMAN,
            Vec3::new(1.5, 0.0, 0.0),
            Vec2::new(1.5, 1.2),
            true,
        ),
        Case(
            "1.3 m from its place",
            HUMAN,
            HUMAN,
            Vec3::new(1.5, 0.0, 0.0),
            Vec2::new(1.5, 1.3),
            false,
        ),
        Case(
            "its place across the target",
            HUMAN,
            HUMAN,
            Vec3::new(1.5, 0.0, 0.0),
            Vec2::new(-1.55, 0.0),
            false,
        ),
        Case(
            "above its place: flat",
            HUMAN,
            HUMAN,
            Vec3::new(1.0, 0.0, 1.0),
            Vec2::new(1.0, 1.2),
            true,
        ),
        Case(
            "a position not a number",
            HUMAN,
            HUMAN,
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec2::ZERO,
            false,
        ),
    ];
    for Case(case, target_row, row, at, place, want) in cases {
        let mut world = World::default();
        let target = creature(&mut world, target_row, Vec3::ZERO);
        let attacker = creature(&mut world, row, at);
        assert_eq!(
            in_melee_reach(&with_book(&mut world), attacker, target, place),
            want,
            "{case}"
        );
    }
}

/// One step of the approach's standing count: an update's walk part, a search with its goal chosen, a search answering
/// 4, each many times over.
#[derive(Clone, Copy)]
enum Act {
    /// `n` walk parts of `ms` each, the controller's place on +x at `x` and then `by` further each part.
    Walk {
        x: f32,
        by: f32,
        ms: f32,
        n: usize,
    },
    /// `n` walk parts alternating between `x` and `x + by`.
    Jitter {
        x: f32,
        by: f32,
        ms: f32,
        n: usize,
    },
    Restart,
    Placed(f32),
}

/// The walk part, counted from 0, at which the count fails the approach, if it does.
fn stands(acts: &[Act], quick: bool, level: i32) -> Option<usize> {
    let mut s = Stall::default();
    let mut part = 0;
    for &act in acts {
        match act {
            Act::Walk { x, by, ms, n } | Act::Jitter { x, by, ms, n } => {
                let jitter = matches!(act, Act::Jitter { .. });
                for i in 0..n {
                    let at = if jitter {
                        x + by * (i % 2) as f32
                    } else {
                        x + by * i as f32
                    };
                    if s.stood(Vec2::new(at, 0.0), ms, quick, level) {
                        return Some(part);
                    }
                    part += 1;
                }
            }
            Act::Restart => s.restart(),
            Act::Placed(x) => s.placed(Vec2::new(x, 0.0)),
        }
    }
    None
}

/// Whenever the approach's walk parts each step under 2 cm, the approach shall fail at the part that brings the time
/// counted past 1,000 ms, or 2,000 ms for a fighter not quick. [MoveUpdate 0x007A9130: 0x007A9250, 0x007A9460,
/// 0x007A9530, 0x007A97DA, 0x007A9812..0x007A9830; the 1,000 ms at 0x00C0F6C8]
#[test]
fn an_approach_standing_still_fails_past_a_second_or_two() {
    /// (case, the walk, whether the fighter is quick, its AI level, the part it fails at)
    type Case = (&'static str, &'static [Act], bool, i32, Option<usize>);
    const STILL: f32 = 0.0;
    const STEP_2_CM: f32 = 0.03;
    let cases: [Case; 10] = [
        (
            "a quick fighter: past 1,000 ms",
            &[
                Act::Walk {
                    x: STILL,
                    by: 0.0,
                    ms: 16.0,
                    n: 1,
                },
                Act::Walk {
                    x: 0.005,
                    by: 0.0,
                    ms: 100.0,
                    n: 30,
                },
            ],
            true,
            3,
            Some(11),
        ),
        (
            "anyone else: past 2,000 ms",
            &[
                Act::Walk {
                    x: STILL,
                    by: 0.0,
                    ms: 16.0,
                    n: 1,
                },
                Act::Walk {
                    x: 0.005,
                    by: 0.0,
                    ms: 100.0,
                    n: 30,
                },
            ],
            false,
            3,
            Some(21),
        ),
        (
            "a jitter of 3 cm a part never stands",
            &[Act::Jitter {
                x: STILL,
                by: STEP_2_CM,
                ms: 100.0,
                n: 100,
            }],
            true,
            3,
            None,
        ),
        (
            "a creep of 1 cm a part stands, however far it goes",
            &[Act::Walk {
                x: STILL,
                by: 0.01,
                ms: 100.0,
                n: 101,
            }],
            true,
            3,
            Some(11),
        ),
        (
            "a step of 2 cm and a restart zero the count; a part of 300 ms adds nothing",
            &[
                Act::Walk {
                    x: STILL,
                    by: 0.0,
                    ms: 100.0,
                    n: 10,
                },
                Act::Walk {
                    x: STEP_2_CM,
                    by: 0.0,
                    ms: 100.0,
                    n: 11,
                },
                Act::Restart,
                Act::Walk {
                    x: STEP_2_CM,
                    by: 0.0,
                    ms: 100.0,
                    n: 10,
                },
                Act::Walk {
                    x: STEP_2_CM,
                    by: 0.0,
                    ms: 400.0,
                    n: 1,
                },
                Act::Walk {
                    x: STEP_2_CM,
                    by: 0.0,
                    ms: 100.0,
                    n: 1,
                },
            ],
            true,
            3,
            Some(32),
        ),
        (
            "unarmed it counts nothing until a search arms it",
            &[
                Act::Placed(STILL),
                Act::Walk {
                    x: STILL,
                    by: 0.0,
                    ms: 100.0,
                    n: 50,
                },
                Act::Restart,
                Act::Walk {
                    x: STILL,
                    by: 0.0,
                    ms: 100.0,
                    n: 11,
                },
            ],
            true,
            3,
            Some(60),
        ),
        (
            "a search answering 4 makes the place the next part's start",
            &[
                Act::Restart,
                Act::Placed(1.0),
                Act::Walk {
                    x: 1.0,
                    by: 0.0,
                    ms: 299.0,
                    n: 4,
                },
            ],
            true,
            4,
            Some(3),
        ),
        (
            "and a part 3 cm from it starts the count again",
            &[
                Act::Restart,
                Act::Placed(1.0),
                Act::Walk {
                    x: 1.0 + STEP_2_CM,
                    by: 0.0,
                    ms: 299.0,
                    n: 5,
                },
            ],
            true,
            4,
            Some(4),
        ),
        (
            "AI level 0 never stands",
            &[Act::Walk {
                x: STILL,
                by: 0.0,
                ms: 100.0,
                n: 100,
            }],
            false,
            0,
            None,
        ),
        (
            "AI level 1 never stands",
            &[Act::Walk {
                x: STILL,
                by: 0.0,
                ms: 100.0,
                n: 100,
            }],
            false,
            1,
            None,
        ),
    ];
    for (case, acts, quick, level, want) in cases {
        assert_eq!(stands(acts, quick, level), want, "{case}");
    }
    assert_eq!(
        stands(
            &[Act::Walk {
                x: STILL,
                by: 0.0,
                ms: 100.0,
                n: 100
            }],
            false,
            2
        ),
        Some(21),
        "AI level 2 stands"
    );
}
