//! Where a creature runs to for `CommandMoveAwayFromObject`: the goal of `FUN_007A5450`.
//!
//! The command is a MoveToObject (type 21) whose float 4 is the distance away (DAOLib
//! `dev/script_commands/commands.md`). The exe's approach sub-action (`CSSubActionHandler::ApproachRanged`,
//! 0x007AA200) does not walk toward the target when float 4 is not 0: `0x007A6CA0` asks `0x007A5450` for a
//! goal instead, and the command fails with `COMMAND_FAILED_INVALID_PATH` (-4) when it finds none.
//!
//! The goal is a point at `away` metres from the **target** (not from the mover), on a ray turned about
//! the vertical by an angle from the direction target-to-mover, and **reachable by a straight walk**
//! from where the mover stands (`MovementController::Direct`): there is no path search. The angles tried
//! are those of a fan: a jitter (`Random(20) - 10` degrees) and then the jitter plus and minus each
//! multiple of a step, the step being the mover's personal space as the angle it covers at `away`
//! (`space * 360 / (away * 1.26)` degrees, clamped to 10 to 90), up to 170 degrees either way; the
//! mirrored angle is tried only once the fan is past 5 degrees. A point that is free and straight to walk
//! but not free by the strict count (`IsFree`'s crowd flag) is kept as a fallback, and the first
//! strictly free one wins; with none of either the answer is none.
//!
//! Read in the GOG exe (Ghidra, 2026-10-20) by paragon-agent-2's helper. The doubles are 360.0
//! (0x00AF2658) and 1.26 (0x00B211A0).

use crate::math::angle::RADIANS_PER_DEGREE;
use crate::math::{Vec2, Vec3};
/// The step's bounds, in degrees.
const STEP_MIN: i32 = 10;
const STEP_MAX: i32 = 90;
/// The fan's reach on either side, in degrees (the loop runs while the running offset is at most 170).
const FAN: i32 = 170;
/// The divisor's factor on `away` (0x00B211A0).
const ARC: f64 = 1.26;
/// A mover on the target's own spot has no direction: it takes a random one (0x00B21168).
const SAME_SPOT: f32 = 1e-6;

/// The angle step of the fan for a mover of personal space `space` fleeing to `away` metres (0x007A5575..0x007A561F): the
/// quotient cut toward zero by `_ftol2_sse` (0x008E34F0), whose answer for one past the 32-bit range (a script's `away` near
/// 0) is 0x80000000, so that the step is then the least (0x007A55CB), not the most.
pub fn fan_step(space: f32, away: f32) -> i32 {
    // `away` times 1.26 kept as a double (`FSTP double` at 0x007A558C), the space times 360.0 divided by it.
    let v = crate::interface::panels::messages::int(f64::from(space) * 360.0 / (f64::from(away) * ARC));
    v.clamp(STEP_MIN, STEP_MAX)
}

/// `CSSubActionHandler::ChooseAwayGoal` (0x007A5450): the point to flee to, or None. `random(n)` is the function's own
/// stream (`ChooseAwayGoal::s_randomSeed`, [`crate::random::Randoms::away_goal_below`]); `free(point, strict)` is the walk
/// grid's `IsFree` for the mover (strict: with the crowd flag); `direct(goal)` is the straight-walk test
/// from where the mover stands.
///
/// Left: the compare at 0x007A54B7 takes an unordered squared offset to the spin too (`TEST AH, 0x41`); a place that is
/// not a number is none the game gives a creature, so only the ordered compare is here.
pub fn flee_goal(
    mover: Vec2,
    target: Vec2,
    away: f32,
    space: f32,
    random: &mut dyn FnMut(i32) -> i32,
    free: &dyn Fn(Vec2, bool) -> bool,
    direct: &dyn Fn(Vec2) -> bool,
) -> Option<Vec2> {
    let (dx, dy) = (mover.x - target.x, mover.y - target.y);
    // The squares summed on the x87 stack and stored as a float once (0x007A5483..0x007A54AF), then compared (0x007A54B7).
    let squared = (f64::from(dx) * f64::from(dx) + f64::from(dy) * f64::from(dy)) as f32;
    let spin = if squared <= SAME_SPOT { random(720) - 360 } else { 0 };
    // `Vector3::Normalized` (0x00451A30, called at 0x007A551F) of (dx, dy, 0): (1, 0, 0) for a squared length of 1e-6 or less.
    let dir = Vec3::new(dx, dy, 0.0).normalized().xy();
    let step = fan_step(space, away);
    let mut offset = random(20) - 10;
    let (mut plus, mut minus) = (offset + spin, spin - offset);
    let at = |degrees: i32| {
        // The whole degrees times the double at 0x00AF14C0 (`FILD`, `FMUL` at 0x007A56C8 and 0x007A5818), the direction
        // turned about `Vector3::UnitZ` by `Vector3::RotateAboutAxis` (the calls at 0x007A56E0 and 0x007A5830).
        let radians = (f64::from(degrees) * RADIANS_PER_DEGREE) as f32;
        target + dir.extend(0.0).rotate_about_axis(Vec3::Z, radians).xy() * away
    };
    let mut fallback: Option<Vec2> = None;
    // Tries one point: Some(goal) when it wins at once; a first fallback is noted.
    let try_point = |p: Vec2, fallback: &mut Option<Vec2>| -> Option<Vec2> {
        // The first test's flag is the fallback's existence: once one is kept, the strict count is asked
        // of the first test too.
        if !free(p, fallback.is_some()) || !direct(p) {
            return None;
        }
        if fallback.is_some() || free(p, true) {
            return Some(p);
        }
        fallback.get_or_insert(p);
        None
    };
    while offset <= FAN {
        if let Some(p) = try_point(at(plus), &mut fallback) {
            return Some(p);
        }
        if offset > 5
            && let Some(p) = try_point(at(minus), &mut fallback)
        {
            return Some(p);
        }
        plus += step;
        minus -= step;
        offset += step;
    }
    fallback
}

/// `CSSubActionHandler::ChooseAwayGoal` (0x007A5450) whole: [`flee_goal`]'s point with its z the area's ground height
/// there (`CCArea::GroundHeight` 0x00685430 at 0x007A595D, `ground` here), or None (the answer 0) with no goal written.
#[allow(clippy::too_many_arguments)] // the exe's search's inputs, each a question of the grid or the stream
pub fn choose_away_goal(
    mover: Vec2,
    target: Vec2,
    away: f32,
    space: f32,
    random: &mut dyn FnMut(i32) -> i32,
    free: &dyn Fn(Vec2, bool) -> bool,
    direct: &dyn Fn(Vec2) -> bool,
    ground: &dyn Fn(Vec2) -> f32,
) -> Option<Vec3> {
    flee_goal(mover, target, away, space, random, free, direct).map(|g| g.extend(ground(g)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x007A595D: the goal found takes the ground's height at it as its z; with none found nothing is grounded.
    #[test]
    fn choose_away_goal_0x007a5450_grounds_the_goal_found() {
        let mut rng = |_| 10;
        let goal = choose_away_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|_, _| true,
            &|_| true,
            &|p| p.x + 1.0,
        )
        .unwrap();
        assert!(
            (goal.x - 13.0).abs() < 1e-3 && (goal.z - (goal.x + 1.0)).abs() < 1e-6,
            "{goal:?}"
        );
        let grounded = std::cell::Cell::new(false);
        let none = choose_away_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|_, _| false,
            &|_| true,
            &|_| {
                grounded.set(true);
                0.0
            },
        );
        assert_eq!(none, None);
        assert!(!grounded.get());
    }

    #[test]
    fn the_step_is_the_space_as_an_angle_at_the_distance_clamped() {
        // 0.6 m at 13 m: 0.6 * 360 / 16.38 = 13.2 degrees.
        assert_eq!(fan_step(0.6, 13.0), 13);
        // Small bodies far away: the least, 10. A big body near: the most, 90.
        assert_eq!(fan_step(0.1, 13.0), 10);
        assert_eq!(fan_step(2.0, 5.0), 90);
    }

    #[test]
    fn the_goal_is_away_metres_from_the_target_on_the_far_side() {
        // The mover is 3 m east of the target; the open ground gives a goal 13 m east of the TARGET.
        let mut rng = |_| 10; // jitter 0
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|_, _| true,
            &|_| true,
        )
        .unwrap();
        assert!((goal.x - 13.0).abs() < 1e-4 && goal.y.abs() < 1e-4, "{goal:?}");
        assert!((goal.distance(Vec2::new(0.0, 0.0)) - 13.0).abs() < 1e-4);
    }

    #[test]
    fn no_straight_walk_is_no_goal() {
        let mut rng = |_| 0;
        assert_eq!(
            flee_goal(
                Vec2::new(3.0, 0.0),
                Vec2::new(0.0, 0.0),
                13.0,
                0.6,
                &mut rng,
                &|_, _| true,
                &|_| false
            ),
            None
        );
        // Nothing free is none too.
        assert_eq!(
            flee_goal(
                Vec2::new(3.0, 0.0),
                Vec2::new(0.0, 0.0),
                13.0,
                0.6,
                &mut rng,
                &|_, _| false,
                &|_| true
            ),
            None
        );
    }

    #[test]
    fn a_blocked_ray_turns_to_the_fan() {
        // Straight away (east) is blocked: only points north of the line are walkable.
        let mut rng = |_| 10;
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|_, _| true,
            &|p| p.y > 1.0,
        )
        .unwrap();
        assert!(
            goal.y > 1.0 && (goal.distance(Vec2::new(0.0, 0.0)) - 13.0).abs() < 1e-3,
            "{goal:?}"
        );
        // The fan's first angle off the line, 13 degrees, is the one taken.
        let angle = goal.y.atan2(goal.x).to_degrees();
        assert!(
            (angle.abs() - 13.0).abs() < 0.5 || (angle.abs() - 26.0).abs() < 0.5,
            "{angle}"
        );
    }

    #[test]
    fn a_point_free_only_loosely_is_the_fallback_and_a_strict_one_beats_it() {
        let mut rng = |_| 10;
        // Straight away is free loosely (not strictly); any other angle is free strictly too.
        let strict_free = |p: Vec2, strict: bool| !strict || p.y.abs() > 0.5;
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &strict_free,
            &|_| true,
        )
        .unwrap();
        assert!(goal.y.abs() > 0.5, "the strictly free point wins: {goal:?}");
        // With only the loose one on offer, it is the answer.
        let loose_only = |p: Vec2, strict: bool| !strict && p.y.abs() < 0.01;
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &loose_only,
            &|_| true,
        )
        .unwrap();
        assert!((goal.x - 13.0).abs() < 1e-3);
    }

    #[test]
    fn a_mover_on_the_targets_spot_takes_a_random_direction() {
        // Random(720) - 360 turns a default direction; the goal is still `away` out from the target.
        let mut calls = 0;
        let mut rng = |n: i32| {
            calls += 1;
            if n == 720 { 540 } else { 10 }
        };
        let goal = flee_goal(
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 1.0),
            5.0,
            0.6,
            &mut rng,
            &|_, _| true,
            &|_| true,
        );
        assert!(goal.is_some());
        assert_eq!(calls, 2, "a direction's draw, and the jitter's");
    }

    /// The bearing of a point about the origin, degrees counterclockwise from +x.
    fn bearing(p: Vec2) -> f32 {
        p.y.atan2(p.x).to_degrees()
    }

    /// 0x007A54B7 (squared ground offset at most 1e-6, 0x00B21168): the spin is drawn (720, less 360), and the direction is
    /// `Normalized`'s fallback (1, 0, 0) (0x00451A30 at 0x007A551F), not the tiny offset's own; just over the bound no spin
    /// is drawn and the offset's direction is kept.
    #[test]
    fn choose_away_goal_0x007a5450_a_mover_on_the_spot_spins_from_the_x_axis() {
        let target = Vec2::new(0.0, 0.0);
        let mut draws = Vec::new();
        let mut rng = |n: i32| {
            draws.push(n);
            n / 2 // spin 0, jitter 0
        };
        let goal = flee_goal(
            Vec2::new(0.0, 0.0009),
            target,
            5.0,
            0.6,
            &mut rng,
            &|_, _| true,
            &|_| true,
        )
        .unwrap();
        assert_eq!(draws, [720, 20]);
        assert!((goal.x - 5.0).abs() < 1e-4 && goal.y.abs() < 1e-4, "{goal:?}");

        let mut draws = Vec::new();
        let mut rng = |n: i32| {
            draws.push(n);
            n / 2
        };
        let goal = flee_goal(
            Vec2::new(0.0, 0.0011),
            target,
            5.0,
            0.6,
            &mut rng,
            &|_, _| true,
            &|_| true,
        )
        .unwrap();
        assert_eq!(draws, [20]);
        assert!(goal.x.abs() < 1e-4 && (goal.y - 5.0).abs() < 1e-4, "{goal:?}");
    }

    /// The fan (0x007A565F..0x007A5943): the jitter first, the mirrored angle only once the offset is over 5, each pass a step
    /// further either way, while the offset is at most 170.
    #[test]
    fn choose_away_goal_0x007a5450_tries_the_fan_in_order() {
        let tried = std::cell::RefCell::new(Vec::new());
        let mut rng = |_| 13; // jitter 3
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|p, _| {
                tried.borrow_mut().push(bearing(p));
                false
            },
            &|_| true,
        );
        assert_eq!(goal, None);
        let step = fan_step(0.6, 13.0);
        let mut expected = vec![3.0];
        let mut offset = 3 + step;
        while offset <= 170 {
            expected.extend([offset as f32, -offset as f32]);
            offset += step;
        }
        let tried = tried.into_inner();
        assert_eq!(tried.len(), expected.len(), "{tried:?}");
        assert!(
            tried.iter().zip(&expected).all(|(a, b)| (a - b).abs() < 0.01),
            "{tried:?}"
        );
    }

    /// 0x007A5743..0x007A57B5: a point free, straight and free by the strict count wins at once, with no other point tried.
    #[test]
    fn choose_away_goal_0x007a5450_a_strictly_free_straight_point_wins_at_once() {
        let asked = std::cell::RefCell::new(Vec::new());
        let mut rng = |_| 10;
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|_, strict| {
                asked.borrow_mut().push(strict);
                true
            },
            &|_| true,
        )
        .unwrap();
        assert!((goal.x - 13.0).abs() < 1e-3 && goal.y.abs() < 1e-3);
        assert_eq!(asked.into_inner(), [false, true]);
    }

    /// 0x007A57C1..0x007A57D2: the first point free and straight but not strictly free is kept; from then on every first test
    /// asks the strict count (0x007A5743's flag), so no later loose point replaces it, and it is the answer when the fan ends.
    #[test]
    fn choose_away_goal_0x007a5450_keeps_the_first_loose_point_as_the_fallback() {
        let asked = std::cell::RefCell::new(Vec::new());
        let mut rng = |_| 10;
        let goal = flee_goal(
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 0.0),
            13.0,
            0.6,
            &mut rng,
            &|_, strict| {
                asked.borrow_mut().push(strict);
                !strict
            },
            &|_| true,
        )
        .unwrap();
        assert!((goal.x - 13.0).abs() < 1e-3 && goal.y.abs() < 1e-3, "{goal:?}");
        let asked = asked.into_inner();
        assert_eq!(&asked[..2], [false, true]);
        assert!(asked[2..].iter().all(|&s| s), "{asked:?}");
    }

    /// `_ftol2_sse` (0x008E34F0, `CVTTSD2SI` at 0x008E3505) answers 0x80000000 for a quotient past 32 bits, which is under 10
    /// at 0x007A55CB: the step of an away near 0 is the least, not the most.
    #[test]
    fn choose_away_goal_0x007a5450_an_untruncatable_step_is_the_least() {
        assert_eq!(fan_step(0.6, 1e-12), STEP_MIN);
        assert_eq!(fan_step(0.6, 0.0), STEP_MIN);
        // The greatest quotients that do truncate are the most.
        assert_eq!(fan_step(0.6, 1e-6), STEP_MAX);
    }

    /// 0x007A54CE..0x007A550E, 0x007A5674: the spin drawn on the spot is added to every angle: a draw of 450 turns the fan 90
    /// degrees from +x.
    #[test]
    fn choose_away_goal_0x007a5450_the_spin_turns_the_fan() {
        let mut rng = |n: i32| if n == 720 { 450 } else { 10 };
        let goal = flee_goal(Vec2::ZERO, Vec2::ZERO, 5.0, 0.6, &mut rng, &|_, _| true, &|_| true).unwrap();
        assert!(goal.x.abs() < 1e-3 && (goal.y - 5.0).abs() < 1e-3, "{goal:?}");
    }

    /// 0x007A5743 then 0x007A578E: `IsFree` first, and the straight walk only of a point that is free; a point free but not
    /// straight to walk is no goal and no fallback.
    #[test]
    fn choose_away_goal_0x007a5450_a_goal_must_be_free_and_straight_to_walk() {
        let walks = std::cell::Cell::new(0);
        let direct = |_: Vec2| {
            walks.set(walks.get() + 1);
            true
        };
        let mut rng = |_| 10;
        let (mover, target) = (Vec2::new(3.0, 0.0), Vec2::ZERO);
        assert_eq!(
            flee_goal(mover, target, 13.0, 0.6, &mut rng, &|_, _| false, &direct),
            None
        );
        assert_eq!(walks.get(), 0);
        let strict_asked = std::cell::Cell::new(false);
        let free = |_: Vec2, strict: bool| {
            strict_asked.set(strict_asked.get() || strict);
            true
        };
        assert_eq!(flee_goal(mover, target, 13.0, 0.6, &mut rng, &free, &|_| false), None);
        assert!(!strict_asked.get(), "no fallback was kept, no strict test made");
    }

    /// 0x007A5703 and 0x007A579C: once a fallback is kept the first `IsFree` is the strict one, and a point passing it and
    /// the straight walk wins with no second test.
    #[test]
    fn choose_away_goal_0x007a5450_after_a_fallback_the_first_test_is_strict() {
        let asked = std::cell::RefCell::new(Vec::new());
        // Straight away is free only loosely; every other angle is free strictly.
        let free = |p: Vec2, strict: bool| {
            asked.borrow_mut().push(strict);
            !strict || p.y.abs() > 0.5
        };
        let mut rng = |_| 10;
        let goal = flee_goal(Vec2::new(3.0, 0.0), Vec2::ZERO, 13.0, 0.6, &mut rng, &free, &|_| true).unwrap();
        assert!((bearing(goal) - 13.0).abs() < 0.01, "{goal:?}");
        assert_eq!(asked.into_inner(), [false, true, true]);
    }
}
