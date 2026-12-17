//! The rings' requirements that are the melee approach's, lodged beside the ring the approach walks to until the
//! commands' rollout takes them: its band (`WithinBand` 0x007A3090), its arrival on its place and its reach
//! (`InMeleeReach`, slot 33, 0x006A3D00), and its standing rule (`CSSubActionHandler::MoveUpdate` 0x007A9130).

use super::*;
use crate::game::combat::melee_ring::{Stall, in_melee_reach, on_place, within_band};

/// The float just above `x`, and just below it (a positive `x`).
fn above(x: f32) -> f32 {
    f32::from_bits(x.to_bits() + 1)
}
fn below(x: f32) -> f32 {
    f32::from_bits(x.to_bits() - 1)
}

/// When the approach asks whether two places lie within a band, the melee approach shall immediately hold a flat
/// distance d exactly when max(least - 0.05, 0) <= d <= most + 0.05, either way round. [WithinBand 0x007A3090:
/// 0x007A30BD, 0x007A30E7, 0x007A30F0, 0x007A3113, 0x007A3121; the double at 0x00AF70B0]
#[test]
fn the_approachs_band_holds_a_flat_distance_from_least_less_5_cm_to_most_and_5_cm() {
    let o = Vec3::ZERO;
    let x = |d: f32| xyz(d, 0.0, 0.0);
    let (low, high) = (xyz(1.0, 2.0, 0.0), xyz(4.0, 6.0, 0.0));
    // (case, two places, the band's most and least, whether the band holds their flat distance)
    #[rustfmt::skip]
    let cases = [
        ("places differing in height alone are 0 apart", low, xyz(1.0, 2.0, 40.0), 0.0, 0.0, true),
        ("3 and 4 apart are 5 apart, whatever the height", low, xyz(4.0, 6.0, -7.0), 5.0, 5.0, true),
        ("5 is past a most of 4.9", low, high, 4.9, 0.0, false),
        ("5 is under a least of 5.1", low, high, 6.0, 5.1, false),
        ("most and the slack holds", o, x(1.25), 1.2, 0.0, true),
        ("the float past it is out", o, x(above(1.25)), 1.2, 0.0, false),
        ("1.26 is out", o, x(1.26), 1.2, 0.0, false),
        ("the upper bound is included", o, x(0.05), 0.0, 0.0, true),
        ("one float above the slack", o, x(above(0.05)), 0.0, 0.0, false),
        ("the float under it is in", o, x(below(0.05)), 0.0, 0.0, true),
        ("the lower bound is included", o, x(0.95), 2.0, 1.0, true),
        ("one float below the lower bound", o, x(below(0.95)), 2.0, 1.0, false),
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
    for (case, a, b, most, least, holds) in cases {
        assert_eq!(within_band(a.xy(), b.xy(), most, least), holds, "{case}");
        assert_eq!(
            within_band(b.xy(), a.xy(), most, least),
            holds,
            "{case}, the other way round"
        );
    }
}

/// When the melee approach's walk asks whether it has arrived, the melee approach shall immediately answer yes exactly
/// within 0.05 m of its place, flat. [MoveUpdate 0x007A9130: WithinBand 0x007A3090 of the goal, most and least 0]
#[test]
fn the_approach_is_on_its_place_within_5_cm() {
    let here = xy(1.0, 1.0);
    // (case, its place, on it)
    let cases = [
        ("5 cm off", xy(1.0, 1.05), true),
        ("on it", here, true),
        ("6 cm off", xy(1.0, 1.06), false),
    ];
    for (case, place, on) in cases {
        assert_eq!(on_place(here, place), on, "{case}");
    }
}

/// When the approach asks whether an attacker is in melee reach, the creature shall immediately answer yes exactly
/// within both spaces and 1.2 m of its target in 3-D and 1.25 m of its place, flat. [InMeleeReach 0x006A3D00:
/// 0x006A3D16, 0x006A3D5C, 0x006A3D80, 0x006A3D96]
#[test]
fn an_attacker_is_in_melee_reach_within_both_spaces_and_1_2_m_and_on_its_place() {
    // (case, the target's appearance row, the attacker's row and place, its ring place, whether it reaches)
    #[rustfmt::skip]
    let cases = [
        ("1.85 m: within 0.35 + 0.35 + 1.2", HUMAN, HUMAN, xyz(1.85, 0.0, 0.0), xy(1.85, 0.0), true),
        ("1.95 m: past it", HUMAN, HUMAN, xyz(1.95, 0.0, 0.0), xy(1.95, 0.0), false),
        ("1.85 m straight up", HUMAN, HUMAN, xyz(0.0, 0.0, 1.85), Vec2::ZERO, true),
        ("1.95 m straight up: the height counts", HUMAN, HUMAN, xyz(0.0, 0.0, 1.95), Vec2::ZERO, false),
        ("2.2 m between humans", HUMAN, HUMAN, xyz(2.2, 0.0, 0.0), xy(2.2, 0.0), false),
        ("2.2 m to a wider target", WIDE, HUMAN, xyz(2.2, 0.0, 0.0), xy(2.2, 0.0), true),
        ("2.2 m from a wider attacker", HUMAN, WIDE, xyz(2.2, 0.0, 0.0), xy(2.2, 0.0), true),
        ("1.2 m from its place", HUMAN, HUMAN, xyz(1.5, 0.0, 0.0), xy(1.5, 1.2), true),
        ("1.3 m from its place", HUMAN, HUMAN, xyz(1.5, 0.0, 0.0), xy(1.5, 1.3), false),
        ("its place across the target", HUMAN, HUMAN, xyz(1.5, 0.0, 0.0), xy(-1.55, 0.0), false),
        ("above its place: flat", HUMAN, HUMAN, xyz(1.0, 0.0, 1.0), xy(1.0, 1.2), true),
        ("a position not a number", HUMAN, HUMAN, xyz(f32::NAN, 0.0, 0.0), Vec2::ZERO, false),
    ];
    for (case, target_row, row, at, place, reaches) in cases {
        let mut world = World::default();
        let target = creature(&mut world, target_row, Vec3::ZERO);
        let attacker = creature(&mut world, row, at);
        assert_eq!(
            in_melee_reach(&world, &Book, attacker, target, place),
            reaches,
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

/// `n` walk parts of `ms` each standing at `x` on +x.
const fn stay(x: f32, ms: f32, n: usize) -> Act {
    Act::Walk { x, by: 0.0, ms, n }
}

/// The walk part, counted from 0, at which the count fails the approach, if it does, for a fighter quick (its standing
/// limit 1,000 ms) or not (2,000 ms).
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
                    if s.stood(xy(at, 0.0), ms, quick, level) {
                        return Some(part);
                    }
                    part += 1;
                }
            }
            Act::Restart => s.restart(),
            Act::Placed(x) => s.placed(xy(x, 0.0)),
        }
    }
    None
}

/// Whenever the approach's walk parts each step under 2 cm, the melee approach shall fail at the part that brings the
/// time counted past 1,000 ms, or 2,000 ms for a fighter not quick. [MoveUpdate 0x007A9130: 0x007A9250, 0x007A9460,
/// 0x007A9530, 0x007A97DA, 0x007A9812..0x007A9830; the 1,000 ms at 0x00C0F6C8]
#[test]
fn an_approach_standing_still_fails_past_a_second_or_two() {
    const STILL: f32 = 0.0;
    const STEP_2_CM: f32 = 0.03;
    const CREEP_1_CM: f32 = 0.01;
    const LEVEL: i32 = 3;
    const SEARCHED: i32 = 4;
    let creep = [stay(STILL, 16.0, 1), stay(0.005, 100.0, 30)];
    let back_to_zero = [
        stay(STILL, 100.0, 10),
        stay(STEP_2_CM, 100.0, 11),
        Act::Restart,
        stay(STEP_2_CM, 100.0, 10),
        stay(STEP_2_CM, 400.0, 1),
        stay(STEP_2_CM, 100.0, 1),
    ];
    let unarmed = [
        Act::Placed(STILL),
        stay(STILL, 100.0, 50),
        Act::Restart,
        stay(STILL, 100.0, 11),
    ];
    let jitter = [Act::Jitter {
        x: STILL,
        by: STEP_2_CM,
        ms: 100.0,
        n: 100,
    }];
    let crawl = [Act::Walk {
        x: STILL,
        by: CREEP_1_CM,
        ms: 100.0,
        n: 101,
    }];
    let placed = [Act::Restart, Act::Placed(1.0), stay(1.0, 299.0, 4)];
    let off_place = [Act::Restart, Act::Placed(1.0), stay(1.0 + STEP_2_CM, 299.0, 5)];
    let still = [stay(STILL, 100.0, 100)];
    // (case, the walk, a quick fighter, its AI level, the part it fails at)
    #[rustfmt::skip]
    let cases: [(&str, &[Act], bool, i32, Option<usize>); 11] = [
        ("a quick fighter: past 1,000 ms", &creep, true, LEVEL, Some(11)),
        ("anyone else: past 2,000 ms", &creep, false, LEVEL, Some(21)),
        ("a jitter of 3 cm a part never stands", &jitter, true, LEVEL, None),
        ("a creep of 1 cm a part stands, however far it goes", &crawl, true, LEVEL, Some(11)),
        ("a step of 2 cm and a restart zero the count; 300 ms adds nothing", &back_to_zero, true, LEVEL, Some(32)),
        ("unarmed it counts nothing until a search arms it", &unarmed, true, LEVEL, Some(60)),
        ("a search answering 4 makes the place the next part's start", &placed, true, SEARCHED, Some(3)),
        ("and a part 3 cm from it starts the count again", &off_place, true, SEARCHED, Some(4)),
        ("AI level 0 never stands", &still, false, 0, None),
        ("AI level 1 never stands", &still, false, 1, None),
        ("AI level 2 stands", &still, false, 2, Some(21)),
    ];
    for (case, acts, quick, level, want) in cases {
        assert_eq!(stands(acts, quick, level), want, "{case}");
    }
}

/// If a melee approach finds no place on any of its target's rings, then the melee approach shall end its attack
/// command with -5 at that update. [ApproachMelee 0x007AA560; MeleeRing::StandPoint 0x007CBA90, every point refused
/// with no walk grid]
#[test]
fn an_approach_with_no_place_on_the_targets_rings_ends_with_minus_five() {
    let (mut s, a, t) = fight_with_no_ground(FAR);
    attack(&mut s, a, t, HIT);
    until_ended(&mut s, a);
    assert_eq!(s.completes(a), [(ATTACK, NO_SPACE)]);
}
