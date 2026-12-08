use super::path::{REPATH_EPSILON, REPATH_FAR_TOLERANCE, REPATH_NEAR};
use super::use_spot::{MELEE_REACH, ON_SPOT};
use crate::game::commands::CommandData;
use crate::math::{Vec2, Vec3};
use crate::world::state::object::ObjectType;

use super::*;
use crate::ai::movement::Motion;

/// `SetMoving` is asked again (0x007A935F) for a path given afresh whatever the controller does, and for a path
/// that grows only when the controller is not moving: its state is 0 (Idle), not walking, running, stopping or
/// turning.
#[test]
fn a_fresh_path_decides_run_or_walk_and_a_grown_one_only_when_idle() {
    for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
        assert!(
            decides_run_or_walk(true, motion != Motion::Idle),
            "a fresh path, {motion:?}"
        );
    }
    assert!(decides_run_or_walk(false, false));
    for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
        assert!(
            !decides_run_or_walk(false, motion != Motion::Idle),
            "a grown path, {motion:?}"
        );
    }
}

/// 0x007A935F asks `IsMoving` (0x00A630E0), not the state: a drawn creature just gone idle, its anim controller not
/// yet faded (+0x70 set by `SetState` 0x00A69C90), is moving, so a growing path keeps its run or walk; not drawn,
/// it decides.
#[test]
fn a_grown_path_keeps_run_or_walk_while_the_anim_controller_has_not_faded() {
    let mut walker = crate::ai::movement::movement_controller::MovementController::<()>::default();
    walker.set_state(Motion::Moving);
    walker.set_state(Motion::Idle);
    assert!(!decides_run_or_walk(false, walker.is_moving(true, true)));
    assert!(decides_run_or_walk(false, walker.is_moving(true, false)));
    // A controller that is off (+0x75 clear, a bound creature's) is not moving: it decides again.
    assert!(decides_run_or_walk(false, walker.is_moving(false, true)));
    assert!(decides_run_or_walk(true, walker.is_moving(true, true)));
}

/// An approach whose command carries `seconds` in its float 5 ([`approach_timeout`]).
fn timed(seconds: f32) -> Approach {
    let command = CommandData {
        floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, seconds],
        ..CommandData::default()
    };
    Approach::new(0.0, approach_timeout(&command))
}

/// The approach's timeout is a countdown in whole milliseconds, ticked by the creature's update (0x006A2D10), out
/// at 1 ms or less (0x0069F150); a command with no float 5 never times out, and a creature not ticked does not
/// either.
#[test]
fn the_approach_times_out_on_a_millisecond_countdown() {
    let mut a = Approach::new(0.0, Some(1.0));
    assert_eq!((a.countdown_ms, a.ticking), (1000, true));
    assert!(!a.timed_out());
    for _ in 0..62 {
        a.tick_approach_timer(16);
    }
    // 1000 - 62 x 16 = 8: not yet.
    assert!(!a.timed_out());
    a.tick_approach_timer(8);
    assert_eq!(a.countdown_ms, 0);
    assert!(a.timed_out(), "0 is under 1");
    assert!(!a.ticking, "and the flag drops with it");
    a.tick_approach_timer(16);
    assert_eq!(a.countdown_ms, 0, "a countdown that is out stops counting");
    let mut none = Approach::new(0.0, None);
    none.tick_approach_timer(5000);
    assert!(!none.timed_out());
    let mut idle = Approach::new(0.0, Some(0.5));
    assert!(!idle.timed_out());
    assert_eq!(idle.countdown_ms, 500);
}

/// `ApproachRanged` (0x007AA200) arms the countdown at its first run as `ftol(float 5 x 1000.0)`, the float times
/// the double on the x87 (0x007AA312) and truncated, the flag its being above 0 (0x007AA31F): 0.7 (a float of
/// 0.69999999) is 699. A float 5 of 0 or less, or a NaN, arms nothing (0x007AA310): no countdown runs and the
/// approach never times out.
#[test]
fn approach_ranged_arms_the_countdown_by_the_doubles_product_truncated() {
    // (float 5, the countdown, its flag)
    #[rustfmt::skip]
    let rows = [
        (1.0, 1000, true),
        (0.25, 250, true),
        (0.7, 699, true),
        (2.5, 2500, true),
        (0.0004, 0, false),
        (0.0, 0, false),
        (-0.0, 0, false),
        (-2.0, 0, false),
        (f32::NAN, 0, false),
    ];
    for (seconds, ms, ticking) in rows {
        let a = timed(seconds);
        assert_eq!((a.countdown_ms, a.ticking), (ms, ticking), "{seconds}");
    }
    for seconds in [0.0, -0.0, -2.0, f32::NAN] {
        let mut a = timed(seconds);
        a.tick_approach_timer(10_000);
        assert!(!a.timed_out(), "{seconds}: never times out");
    }
}

/// A later run answers -10 (0x007AA528) once the armed countdown is under 1 ms (`ApproachTimedOut` 0x007A2210).
#[test]
fn approach_ranged_times_out_once_the_countdown_runs_out() {
    let mut a = timed(0.05);
    a.tick_approach_timer(49);
    assert!(!a.timed_out());
    a.tick_approach_timer(1);
    assert!(a.timed_out());
    assert_eq!(TIMEOUT, -10);
}

/// `ApproachTimedOut` (0x007A2210) asks `UpdateApproachTimeout` (0x0069F150) only for a float 5 above 0 (FCOMP at
/// 0x007A221B, JNZ at 0x007A2226, a NaN unordered): its answer is the countdown under 1, signed (SETG), and the
/// flag (+0xCF0) becomes the countdown (+0xCEC) above 0, set again as well as dropped. With no timeout the answer
/// is false and the flag is left, even on a countdown run out. Either only reads the countdown: asked again, the
/// same.
#[test]
fn approach_timed_out_answers_the_countdown_under_one_only_with_a_timeout() {
    // (case, float 5, the countdown, the flag before, the answer, the flag after)
    #[rustfmt::skip]
    let rows = [
        ("2 ms left", 1.0, 2, true, false, true),
        ("1 ms left, the flag set again", 1.0, 1, false, false, true),
        ("0 left", 1.0, 0, true, true, false),
        ("run past 0", 1.0, -1, true, true, false),
        ("a countdown at the least int is out", 1.0, i32::MIN, true, true, false),
        ("no float 5", 0.0, -5, true, false, true),
        ("a negative zero float 5", -0.0, -5, true, false, true),
        ("a negative float 5", -1000.0, -5, true, false, true),
        ("a NaN float 5", f32::NAN, 0, true, false, true),
    ];
    for (case, seconds, ms, ticking, out, after) in rows {
        let mut a = timed(seconds);
        a.countdown_ms = ms;
        a.ticking = ticking;
        assert_eq!(a.timed_out(), out, "{case}");
        assert_eq!(a.ticking, after, "{case}: the flag");
        assert_eq!(
            (a.timed_out(), a.ticking, a.countdown_ms),
            (out, after, ms),
            "{case}: asked again"
        );
    }
    let mut none = Approach::new(0.0, None);
    none.ticking = true;
    assert!(
        !none.timed_out() && none.ticking,
        "no timeout at all, on a countdown of 0"
    );
}

/// `TickApproachTimer` (0x006A2D10): with the flag set the countdown loses the update's milliseconds, a plain
/// 32-bit `SUB` (0x006A2D22) with no clamp at 0, wrapping past the least int; with the flag clear (JZ 0x006A2D28)
/// nothing changes, and the flag is never stored. In the creature's update the milliseconds are the `ObjectTimer`'s
/// int (+8): truncated, not rounded.
#[test]
fn tick_approach_timer_takes_the_milliseconds_off_while_ticking() {
    // (case, the countdown, the flag, the update's milliseconds, the countdown after)
    #[rustfmt::skip]
    let rows = [
        ("a frame", 1000, true, 16.0, 984),
        ("a tenth of a second", 984, true, 100.0, 884),
        ("the flag clear", 1000, false, 5000.0, 1000),
        ("below 0", 5, true, 16.0, -11),
        ("past the least int", i32::MIN, true, 1.0, i32::MAX),
        ("the milliseconds truncated", 1000, true, 16.9, 984),
    ];
    for (case, ms, ticking, update_ms, after) in rows {
        let mut a = Approach::new(0.0, Some(1.0));
        a.countdown_ms = ms;
        a.ticking = ticking;
        a.tick_in_update(update_ms);
        assert_eq!((a.countdown_ms, a.ticking), (after, ticking), "{case}");
    }
}

/// `TickApproachTimer` (0x006A2D10) never stores the flag: it keeps counting past 0 until `UpdateApproachTimeout`
/// (0x0069F150) drops it, which then stops the count.
#[test]
fn tick_approach_timer_leaves_the_flag_to_update_approach_timeout() {
    let mut a = Approach::new(0.0, Some(1.0));
    a.countdown_ms = 10;
    a.tick_approach_timer(10);
    assert!(a.ticking, "0 left, but the tick does not drop the flag");
    a.tick_approach_timer(10);
    assert_eq!(a.countdown_ms, -10, "still counting");
    assert!(a.ticking);
    assert!(a.timed_out());
    assert!(!a.ticking);
    a.tick_approach_timer(10);
    assert_eq!(a.countdown_ms, -10, "the flag dropped, the count stops");
}

/// `ClampRangeFloats` (0x007A2270): a negative float 0 (0x007A2290..0x007A22AE) or float 1 (0x007A22B0..0x007A22D0)
/// becomes 0, then float 0 is raised to float 1 when below it (0x007A22D8..0x007A22ED); float 1 is never lowered.
/// The compares are unordered (TEST AH,0x41 at 0x007A2298, JP at 0x007A22BB and 0x007A22E3): a NaN is not clamped
/// and skips the raise. A float equal to 0 is not clamped (C3 skips at 0x007A229B), so -0.0 keeps its sign.
#[test]
fn clamp_range_floors_negatives_at_zero_then_raises_most_to_least() {
    let nan = f32::NAN;
    // (case, most, least, the most and the least after)
    #[rustfmt::skip]
    let rows = [
        ("a negative most", -1.0, 0.0, (0.0, 0.0)),
        ("a most kept", 2.0, 0.0, (2.0, 0.0)),
        ("a negative least", 2.0, -1.0, (2.0, 0.0)),
        ("both negative", -1.0, -2.0, (0.0, 0.0)),
        ("a least kept", 2.0, 1.0, (2.0, 1.0)),
        ("a most below the least is raised", 1.0, 3.0, (3.0, 3.0)),
        ("a negative most is raised to the least", -5.0, 1.5, (1.5, 1.5)),
        ("a most above the least", 4.0, 3.0, (4.0, 3.0)),
        ("equal floats", 2.5, 2.5, (2.5, 2.5)),
        ("a NaN most", nan, 2.0, (nan, 2.0)),
        ("a NaN least", 1.0, nan, (1.0, nan)),
        ("a negative most beside a NaN least", -1.0, nan, (0.0, nan)),
        ("negative zeros", -0.0, -0.0, (-0.0, -0.0)),
    ];
    for (case, most, least, want) in rows {
        let (most, least) = clamp_range(most, least);
        assert_eq!(
            (most.to_bits(), least.to_bits()),
            (want.0.to_bits(), want.1.to_bits()),
            "{case}"
        );
    }
}

/// While an approach has no away distance, its target shall be refused where it stands in another area than the
/// walker or is the walker itself, and taken where it is another object of the walker's area; a target that is not
/// there is the life test's to refuse. [ApproachTargetValid 0x007A59C0: 0x007A59F2 and the ids' compare]
#[test]
fn a_target_elsewhere_or_the_walker_itself_is_refused() {
    let (mut w, area) = crate::test_support::world();
    let walker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let near = crate::test_support::creature(&mut w, area, 0, Vec3::X);
    let far = crate::test_support::creature(&mut w, area, 0, Vec3::X);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.place_mut(far).unwrap().area = elsewhere;
    assert!(!elsewhere_or_itself(&w, walker, near));
    assert!(elsewhere_or_itself(&w, walker, far));
    assert!(elsewhere_or_itself(&w, walker, walker));
    assert!(!elsewhere_or_itself(
        &w,
        walker,
        crate::scripting::value::OBJECT_INVALID
    ));
}

#[test]
fn an_approach_target_is_valid_unless_dead_or_oneself() {
    assert!(target_gone(true, false, false, false, 0.0));
    assert!(!target_gone(true, true, false, false, 0.0));
    assert!(target_gone(false, false, false, true, 0.0));
    assert!(!target_gone(false, false, false, true, 1.0));
    assert!(target_gone(false, false, true, false, 1.0));
}

/// `ApproachMelee` 0x007AA560 toward a creature and its move update 0x007A9130 (#582): vector 1, which the move
/// update's band is about, is the ring place only where the goal is chosen (the first run, or vector 0 moved from
/// vector 3 by more than the band's 0.05 m slack, `ApproachGoalMoved` 0x007A50F0); else it is the goal the walk was
/// sent to. A walker stopped 0.045 m short of its goal, its target's ring place drifted 0.04 m the other way, has
/// arrived by its goal's band though it is 0.085 m from the place asked now; a drift of 0.06 m makes the place the
/// goal. A search under way keeps its own goal as vector 1.
#[test]
fn approach_melee_0x007aa560_arrives_by_the_band_of_the_goal_it_was_sent_to() {
    use crate::game::combat::melee_ring::on_place;
    let goal = Vec2::new(0.0, 0.0);
    let mut approach = Approach::new(0.0, None);
    let drifted = Vec2::new(0.04, 0.0);
    assert_eq!(
        approach.melee_goal(Vec2::new(3.0, 0.0), drifted, 0.0),
        drifted,
        "the first run's goal is the place asked"
    );
    approach.goal = Some(goal);
    let stopped = Vec2::new(-0.045, 0.0);
    assert_eq!(
        approach.melee_goal(stopped, drifted, 0.0),
        goal,
        "a drift within the slack moves no goal"
    );
    assert!(on_place(stopped, goal), "arrived by the goal's band");
    assert!(
        !on_place(stopped, drifted),
        "though out of the band of the place asked now"
    );
    let moved = Vec2::new(0.06, 0.0);
    assert_eq!(
        approach.melee_goal(stopped, moved, 0.0),
        moved,
        "a drift past the slack is the goal"
    );
    let searched = Vec2::new(0.0, 1.0);
    approach.search = Some((searched, 2));
    let near = Vec2::new(0.03, 1.0);
    assert_eq!(
        approach.melee_goal(Vec2::new(0.0, 3.0), near, 0.0),
        searched,
        "a search under way keeps its goal"
    );
}

#[test]
fn the_band_is_float_two_and_five_centimetres_about_the_goal() {
    let band = Band::ranged(Vec2::new(10.0, 0.0), 0.1, 0.0);
    assert!((band.float2 - 0.1).abs() < 1e-6);
    assert!(band.holds(Vec2::new(10.14, 0.0)));
    assert!(!band.holds(Vec2::new(10.16, 0.0)));
    // Float 2 is the difference of the floats, and 0 where float 1 is the greater (raised, so 0).
    assert!((Band::ranged(Vec2::ZERO, 5.0, 2.0).float2 - 3.0).abs() < 1e-6);
    assert_eq!(Band::ranged(Vec2::ZERO, 1.0, 3.0).float2, 0.0);
    // A band of most 0 holds within the double slack (0x00AF70B0); 0.05 as a float is a hair above it, so out
    // (WithinBand 0x007A3090, [`crate::game::combat::melee_ring::within_band`]).
    assert!(Band::ranged(Vec2::ZERO, 0.0, 0.0).holds(Vec2::new(0.04, 0.0)));
    assert!(!Band::ranged(Vec2::ZERO, 0.0, 0.0).holds(Vec2::new(0.05, 0.0)));
}

const ORIGIN: Option<Vec2> = Some(Vec2::new(0.0, 0.0));

/// `ApproachGoalMoved` (0x007A50F0) of a walk sent to the origin: the walker's flat distance to where it was sent
/// (vector 3, not the goal now), x and y both counting (+0x120 and +0x124), less the stop clip's travel still to
/// come (`StopClipTravelLeft` 0x00A636B0). At most `REPATH_EPSILON` (0x00B21168, equal included), or a NaN (`TEST
/// AH, 0x41` at 0x007A5184), nothing has moved; up to `REPATH_NEAR` (4 included) a move past the band's 0.05 slack
/// is one; beyond, a move past `REPATH_FAR_TOLERANCE`. With no goal sent yet (Paragon's own first run) the first is
/// chosen.
#[test]
fn goal_moved_measures_the_walker_against_where_it_was_sent() {
    let v = Vec2::new;
    // (case, the walker, the goal now, the stop clip's travel to come, moved)
    #[rustfmt::skip]
    let rows = [
        ("5 m off along y alone is far", v(0.0, 5.0), v(1.0, 0.0), 0.0, false),
        ("3 m off along y is near", v(0.0, 3.0), v(1.0, 0.0), 0.0, true),
        ("3-4-5 over both axes is far", v(3.0, 4.0), v(1.0, 0.0), 0.0, false),
        ("3.5 m from where it was sent, 4.5 m from the goal now", v(3.5, 0.0), v(-1.0, 0.0), 0.0, true),
        ("5 m from where it was sent, 4 m from the goal now", v(5.0, 0.0), v(1.0, 0.0), 0.0, false),
        ("4.5 m with 0.6 m of stop to play is near", v(4.5, 0.0), v(0.5, 0.0), 0.6, true),
        ("4.5 m with no stop to play is far", v(4.5, 0.0), v(0.5, 0.0), 0.0, false),
        ("more stop than distance", v(2.0, 0.0), v(3.0, 0.0), 2.5, false),
        ("as much stop as distance", v(2.0, 0.0), v(3.0, 0.0), 2.0, false),
        ("on the spot", v(0.0, 0.0), v(3.0, 0.0), 0.0, false),
        ("at the epsilon", v(REPATH_EPSILON, 0.0), v(3.0, 0.0), 0.0, false),
        ("past the epsilon", v(REPATH_EPSILON * 2.0, 0.0), v(3.0, 0.0), 0.0, true),
        ("a NaN place", v(f32::NAN, 0.0), v(3.0, 0.0), 0.0, false),
        ("a NaN stop", v(2.0, 0.0), v(3.0, 0.0), f32::NAN, false),
        ("near, past the slack", v(3.0, 0.0), v(0.1, 0.0), 0.0, true),
        ("near, within the slack", v(3.0, 0.0), v(0.0, 0.04), 0.0, false),
        ("at the near range, past the slack", v(REPATH_NEAR, 0.0), v(0.1, 0.0), 0.0, true),
        ("0.05 as a float, a hair past the double slack", v(3.0, 0.0), v(0.05, 0.0), 0.0, true),
        ("far, within the tolerance", v(4.5, 0.0), v(0.1, 0.0), 0.0, false),
        ("far, short of 1.55", v(10.0, 0.0), v(1.54, 0.0), 0.0, false),
        ("far, past 1.55", v(10.0, 0.0), v(1.56, 0.0), 0.0, true),
        ("far, the tolerance itself", v(10.0, 0.0), v(0.0, REPATH_FAR_TOLERANCE), 0.0, false),
    ];
    for (case, here, now, stop_left, moved) in rows {
        assert_eq!(goal_moved(ORIGIN, here, now, stop_left), moved, "{case}");
    }
    assert!(goal_moved(None, v(4.5, 0.0), v(0.5, 0.0), 0.0), "no goal sent yet");
}

/// The answer is `!WithinBand(vector 3, vector 0, tolerance, 0)`: least is 0, so a goal back on the spot is no
/// move.
#[test]
fn goal_moved_is_the_negation_of_the_band_with_least_zero() {
    let sent = Vec2::new(2.0, -1.0);
    #[rustfmt::skip]
    let rows = [
        (Vec2::new(4.0, -1.0), Vec2::new(2.0, -1.0)),
        (Vec2::new(4.0, -1.0), Vec2::new(2.3, -1.0)),
        (Vec2::new(9.0, -1.0), Vec2::new(3.0, -1.0)),
        (Vec2::new(9.0, -1.0), Vec2::new(4.0, -1.0)),
    ];
    for (here, now) in rows {
        let d = here.distance(sent);
        let most = if d > REPATH_NEAR { REPATH_FAR_TOLERANCE } else { 0.0 };
        assert_eq!(
            goal_moved(Some(sent), here, now, 0.0),
            !crate::game::combat::melee_ring::within_band(sent, now, most, 0.0)
        );
    }
}

#[test]
fn a_ranged_approach_ends_in_the_band_about_its_goal_not_the_target() {
    let mut approach = Approach::default();
    // The goal is 1 m (the least) from the target toward the walker; float 2 is 9: it stops 10 m from the target.
    assert!(!approach.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::new(1.0, 0.0)));
    assert_eq!(approach.band_goal(), Some(Vec2::new(1.0, 0.0)));
    assert!(!approach.ranged_over(ranged(10.2, 0.0, 10.0, 1.0, true), || unreachable!()));
    assert!(approach.ranged_over(ranged(10.0, 0.0, 10.0, 1.0, true), || unreachable!()));
}

/// `ApproachMelee` (0x007AA560) at 0x007AA8DD..0x007AA905: int 3 less the update's ms, kept while not below 0 and
/// the target unmoved; below 0 (`JNS` not taken) the spot is due and int 3 is 1500 again; exactly 0 left is not
/// due.
#[test]
fn approach_melee_0x007aa560_asks_the_spot_again_when_int_3_runs_below_0() {
    let mut left = USE_SPOT_RENEW_MS;
    assert!(!use_spot_due(&mut left, 50, || false));
    assert_eq!(left, USE_SPOT_RENEW_MS - 50);
    let mut left = 50;
    assert!(!use_spot_due(&mut left, 50, || false), "0 left is not below 0");
    assert_eq!(left, 0);
    let mut left = 50;
    assert!(use_spot_due(&mut left, 51, || false));
    assert_eq!(left, USE_SPOT_RENEW_MS);
}

/// 0x007AA90C..0x007AA92D: with int 3 not run out, a target moved from vector 3 (ApproachGoalMoved) makes the spot
/// due and sets int 3 back to 1500; run out, the move is not asked (0x007AA905 `JNZ 0x007aa92d`).
#[test]
fn approach_melee_0x007aa560_asks_the_spot_again_when_the_target_moved() {
    let mut left = 700;
    assert!(use_spot_due(&mut left, 50, || true));
    assert_eq!(left, USE_SPOT_RENEW_MS);
    let mut left = 10;
    assert!(use_spot_due(&mut left, 50, || panic!("not asked once int 3 is out")));
    // With the walker far from vector 3, a target moved 2 m from it is a move; one moved 1 m is not.
    let (sent, here) = (Vec2::new(10.0, 0.0), Vec2::ZERO);
    for (now, due) in [(Vec2::new(10.0, 2.0), true), (Vec2::new(10.0, 1.0), false)] {
        let mut left = 700;
        assert_eq!(
            use_spot_due(&mut left, 50, || goal_moved(Some(sent), here, now, 0.0)),
            due
        );
    }
}

/// 0x007AA976..0x007AA9A2: the spot asked again is the new goal only where its flat squared distance from vector 1
/// is above 0.01 (0.1 m); z plays no part, and a NaN is no move.
#[test]
fn approach_melee_0x007aa560_a_new_spot_is_the_goal_only_past_a_tenth_of_a_metre() {
    let spot = Vec2::new(2.0, 0.0);
    assert!(!use_spot_moved(spot, spot));
    assert!(!use_spot_moved(spot, Vec2::new(2.05, 0.05)));
    assert!(!use_spot_moved(spot, Vec2::new(2.1, 0.0)), "exactly 0.1 m is not above");
    assert!(use_spot_moved(spot, Vec2::new(2.0, 0.11)));
    assert!(!use_spot_moved(spot, Vec2::new(f32::NAN, 0.0)));
}

/// A run of a ranged approach along x with the floats as given and no stop clip.
fn ranged(here: f32, target: f32, most: f32, least: f32, sight: bool) -> Ranged {
    Ranged {
        here: Vec2::new(here, 0.0),
        target: Vec2::new(target, 0.0),
        most,
        least,
        sight,
        spaces: 1.0,
        stop_left: 0.0,
    }
}

/// The first run's float 2 is most - least after ClampRangeFloats (0x007A2270), 0 where that is below 0
/// (0x007AA3A7).
#[test]
fn approach_ranged_sets_float_2_to_the_clamped_most_less_least() {
    let far_goal = || Vec2::new(-100.0, 0.0);
    #[rustfmt::skip]
    let rows = [
        ((10.0, 1.0), 9.0),
        ((1.0, 3.0), 0.0),
        ((-1.0, -2.0), 0.0),
        ((4.0, -2.0), 4.0),
        ((f32::NAN, 1.0), 0.0),
        ((1.0, f32::NAN), 0.0),
        ((f32::INFINITY, f32::INFINITY), 0.0),
        ((-0.0, 0.0), -0.0_f32),
    ];
    for ((most, least), float2) in rows {
        let mut a = Approach::default();
        a.ranged_over(ranged(50.0, 0.0, most, least, true), far_goal);
        assert_eq!(
            a.band.map(|b| b.float2.to_bits()),
            Some(float2.to_bits()),
            "{most} {least}"
        );
        assert_eq!(
            Band::ranged(far_goal(), most, least).float2.to_bits(),
            float2.to_bits(),
            "{most} {least}"
        );
    }
}

/// The first run answers 1 at once, with no goal chosen, for a walker within the clamped band [least, most] (and
/// its 0.05 slack, WithinBand 0x007A3090) about the target, who sees it (0x007AA47B).
#[test]
fn approach_ranged_answers_at_once_in_the_targets_band_with_a_sight() {
    for here in [1.0, 6.0, 10.0, 10.04] {
        let mut a = Approach::default();
        assert!(
            a.ranged_over(ranged(here, 0.0, 10.0, 1.0, true), || unreachable!()),
            "{here}"
        );
        assert!(a.band.is_none() && !a.regoaled, "{here}");
    }
    // The band is the clamped one: a most below the least is raised to it.
    let mut a = Approach::default();
    assert!(a.ranged_over(ranged(3.0, 0.0, 1.0, 3.0, true), || unreachable!()));
    // In the band without a sight it does not answer: it walks to the goal instead.
    let mut a = Approach::default();
    assert!(!a.ranged_over(ranged(6.0, 0.0, 10.0, 1.0, false), || Vec2::new(1.0, 0.0)));
}

/// Outside the band (nearer than the least, or farther than the most) or with no sight, the first run records the
/// target's place (vector 3) and chooses the goal (SetApproachGoal 0x007A6CA0, flag 3), the plain goal taken
/// whatever it is (MOV BL, 1 at 0x007A6CF7).
#[test]
fn approach_ranged_chooses_the_goal_outside_the_band_or_without_a_sight() {
    for (here, sight) in [(0.5, true), (11.0, true), (6.0, false)] {
        let mut a = Approach::default();
        let target = 2.0;
        a.ranged_over(ranged(here + target, target, 10.0, 1.0, sight), || {
            Vec2::new(-100.0, 0.0)
        });
        assert_eq!(a.band_goal(), Some(Vec2::new(-100.0, 0.0)), "{here} {sight}");
        assert_eq!(a.seen, Vec2::new(target, 0.0), "{here} {sight}");
        assert!(a.regoaled, "{here} {sight}");
    }
    // The plain branch always answers 1: float 4 of 0 never fails for want of a goal, and the plain goal is taken
    // whatever it is, the origin too.
    assert!(!asks_away_goal(0.0));
    let mut a = Approach::default();
    a.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::ZERO);
    assert_eq!(a.band_goal(), Some(Vec2::ZERO));
    assert!(a.regoaled);
}

/// A later run whose target moved from vector 3 (ApproachGoalMoved 0x007A50F0) records its new place and chooses
/// the goal again, written to vector 1 (SetVector(1) at 0x007A6D77); float 2 is not written again.
#[test]
fn approach_ranged_regoals_a_moved_target_and_keeps_float_2() {
    let mut a = Approach::default();
    a.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::new(1.0, 0.0));
    a.regoaled = false;
    a.ranged_over(ranged(30.0, 5.0, 4.0, 0.0, true), || Vec2::new(6.0, 0.0));
    assert_eq!(a.band_goal(), Some(Vec2::new(6.0, 0.0)));
    assert_eq!(a.seen, Vec2::new(5.0, 0.0));
    assert_eq!(a.band.map(|b| b.float2), Some(9.0));
    assert!(a.regoaled);
}

/// A later run whose target has not moved (far off, within the 1.55 m tolerance) keeps its goal and chooses none.
#[test]
fn approach_ranged_keeps_the_goal_of_a_target_that_has_not_moved() {
    let mut a = Approach::default();
    a.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::new(1.0, 0.0));
    a.regoaled = false;
    a.ranged_over(ranged(30.0, 0.2, 10.0, 1.0, true), || unreachable!());
    assert_eq!(a.band_goal(), Some(Vec2::new(1.0, 0.0)));
    assert_eq!(a.seen, Vec2::ZERO);
    assert!(!a.regoaled);
}

/// `SetApproachGoal` 0x007A6CA0: any float 4 but 0, negative too, asks `ChooseAwayGoal` (0x007A5450); 0 (either
/// sign) asks `PlainApproachGoal` (0x007A31C0). A NaN float 4 is unordered against 0 (`TEST AH, 0x44; JP` taken at
/// 0x007A6D12): the away goal is asked.
#[test]
fn set_approach_goal_asks_the_away_goal_for_any_float_4_but_0() {
    #[rustfmt::skip]
    let rows = [
        (0.0, false),
        (-0.0, false),
        (5.0, true),
        (-1.0, true),
        (f32::MIN_POSITIVE, true),
        (f32::NAN, true),
    ];
    for (away, asks) in rows {
        assert_eq!(asks_away_goal(away), asks, "{away}");
    }
}

/// A goal found sets flag 3 (SetFlag(3, 1) at 0x007A6D82): the move update's search block takes it once, searching
/// again, and clears it.
#[test]
fn set_approach_goal_sets_flag_3_which_the_update_takes_once() {
    let mut approach = Approach::default();
    approach.ranged_over(ranged(30.0, 0.0, 10.0, 1.0, true), || Vec2::new(1.0, 0.0));
    assert!(approach.regoaled);
    let (here, goal) = (Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0));
    approach.goal = Some(goal);
    // On the goal it was sent to, nothing has moved: only the flag says search.
    assert!(approach.goal_chosen(here, goal, 0.0));
    assert!(!approach.regoaled);
    assert!(!approach.goal_chosen(here, goal, 0.0));
}

/// A wall at x = 3 below y = 2: a line that crosses it there is blocked.
fn walled(a: Vec3, b: Vec3) -> bool {
    let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
    if lo > 3.0 || hi < 3.0 || (a.x - b.x).abs() < 1e-6 {
        return true;
    }
    let y = a.y + (b.y - a.y) * (3.0 - a.x) / (b.x - a.x);
    y >= 2.0
}

fn detour() -> Vec<Vec3> {
    vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 4.0, 0.0),
        Vec3::new(6.0, 4.0, 0.0),
        Vec3::new(6.0, 0.0, 0.0),
    ]
}

fn five() -> Vec<Vec3> {
    vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        Vec3::new(7.0, 8.0, 9.0),
        Vec3::new(10.0, 11.0, 12.0),
    ]
}

/// `MovementPath::LookAheadApproach` (0x00A62C90) of a creature walking to waypoint `next`: the path is cut to join
/// the target from the earliest waypoint of the unbroken run that sees it from the end, the scan stopping at the
/// first blocked one (0x00A62D38 JZ) or once its timer is at the budget, equal included (0x00A62D4C FCOMPP; `TEST
/// AH,0x41; JNP`); `Path::SetWaypointAndTruncate` (0x00A483A0) sets the waypoint after it, all three components
/// (0x00A483D9-0x00A483E6), and drops what follows (RemoveRange(index+1, size) at 0x00A4841D), or appends the
/// target at the path's end (0x00A483CB JGE to push_back at 0x00A4842F).
#[test]
fn a_melee_path_joins_the_target_from_the_earliest_waypoint_that_sees_it() {
    type Row<'a> = (
        &'a str,
        Vec<Vec3>,
        usize,
        Vec3,
        Vec3,
        &'a dyn Fn(Vec3, Vec3) -> bool,
        f32,
        bool,
        Vec<Vec3>,
    );
    let (t, x, near) = (
        Vec3::new(7.0, 0.0, 0.0),
        Vec3::new(-1.0, -2.0, -3.0),
        Vec3::new(0.5, 0.0, 0.0),
    );
    let (o, up1, up5, bend) = (
        Vec3::ZERO,
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(0.0, 0.5, 0.0),
    );
    let with = |path: Vec<Vec3>, end: Vec3| [path, vec![end]].concat();
    let (d, f) = (detour(), five());
    let bent = vec![d[0], bend, d[1], d[2], d[3]];
    let clear = |_: Vec3, _: Vec3| true;
    let past_one = |a: Vec3, _: Vec3| a != five()[1];
    let last_only = |a: Vec3, _: Vec3| a == d[3];
    // (case, the path, the next waypoint, the creature, the target, the clear lines, the time, cut, the path after)
    #[rustfmt::skip]
    let rows: [Row; 12] = [
        ("from the waypoint over the wall", detour(), 1, up1, t, &walled, 0.0, true, vec![d[0], d[1], t]),
        ("the creature sees it too: straight to it", detour(), 1, up5, t, &walled, 0.0, true, vec![d[0], t]),
        ("the last waypoint blind: left alone", detour(), 1, o, near, &walled, 0.0, false, detour()),
        ("no waypoint left: left alone", detour(), 4, o, t, &walled, 0.0, false, detour()),
        ("the budget out after the first tried", detour(), 1, up1, t, &walled, 1.0, true, with(detour(), t)),
        ("waypoint 1 blocked: set at 3", five(), 1, o, x, &past_one, 0.0, true, vec![f[0], f[1], f[2], x]),
        ("all clear: the next one set, the rest dropped", five(), 1, o, x, &clear, 0.0, true, vec![f[0], x]),
        ("the first blocked from the end stops it", bent, 1, up5, t, &walled, 0.0, true, vec![d[0], bend, d[1], t]),
        ("only the last clear: appended", detour(), 1, o, t, &last_only, 0.0, true, with(detour(), t)),
        ("the budget reached: stopped", detour(), 1, up5, t, &walled, LOOK_AHEAD_BUDGET, true, with(detour(), t)),
        ("under the budget: on", detour(), 1, up5, t, &walled, LOOK_AHEAD_BUDGET * 0.5, true, vec![d[0], t]),
        ("the budget spent at the end: appended", five(), 1, o, x, &clear, 1.0, true, with(five(), x)),
    ];
    for (case, mut path, next, start, target, can_walk, elapsed, cut, after) in rows {
        let answer = look_ahead_approach(&mut path, next, start, target, LOOK_AHEAD_BUDGET, can_walk, || elapsed);
        assert_eq!((answer, path), (cut, after), "{case}");
    }
}

/// `IsGoalFarFromCameraFocus` (0x007C4B80): false for a parameter word of 2 or less, the -1 left by
/// `MovementParameters`' constructor included (signed compare and JLE at 0x007C4B8F), however far the goal is;
/// above 2, far only strictly past 29 m (the double at 0x00B22B10, FCOMP and TEST AH,0x41 at
/// 0x007C4BB2-0x007C4BC0), taken in the plane (`GameModes::DistanceToFocus2D` 0x007C4A10), which with no camera rig
/// gives 0.
#[test]
fn is_goal_far_from_camera_focus_is_strictly_past_29_m_in_the_plane_above_level_2() {
    let (origin, v) = (Some(Vec3::ZERO), Vec3::new);
    // (case, the level, the goal, the focus, far)
    #[rustfmt::skip]
    let rows = [
        ("level 2", 2, v(100.0, 0.0, 0.0), origin, false),
        ("level 1", 1, v(100.0, 0.0, 0.0), origin, false),
        ("level 0", 0, v(100.0, 0.0, 0.0), origin, false),
        ("the constructor's -1", -1, v(100.0, 0.0, 0.0), origin, false),
        ("level 3, 100 m", 3, v(100.0, 0.0, 0.0), origin, true),
        ("exactly 29 m", 3, v(FAR_FROM_FOCUS, 0.0, 0.0), origin, false),
        ("28 m", 3, v(28.0, 0.0, 0.0), origin, false),
        ("29.5 m", 3, v(29.5, 0.0, 0.0), origin, true),
        ("29.7 m on the diagonal, each axis short", 3, v(21.0, 21.0, 0.0), origin, true),
        ("a goal high up", 3, v(10.0, 0.0, 100.0), origin, false),
        ("a focus low down", 3, v(10.0, 0.0, 0.0), Some(v(0.0, 0.0, -100.0)), false),
        ("both high up", 3, v(30.0, 0.0, 100.0), Some(v(0.0, 0.0, 100.0)), true),
        ("apart in height", 3, v(30.0, 0.0, -50.0), Some(v(0.0, 0.0, 50.0)), true),
        ("no camera rig", 3, v(1000.0, 1000.0, 0.0), None, false),
    ];
    for (case, level, goal, focus, far) in rows {
        assert_eq!(goal_far_from_camera_focus(level, goal, focus), far, "{case}");
    }
}

/// `CCPlaceable::InMeleeReach` (0x0074D0A0): a walker within 1.0 of the centre in 3D (0x0074D109), whatever the
/// spot; else a spot no nearer to the centre than the walker (d2 >= d1, 0x0074D163), however far, a tie too; else
/// the walker strictly under 1e-6 from the spot in 3D (`Vector4f::Distance` 0x004519D0, 0x0074D191).
#[test]
fn in_melee_reach_within_the_reach_or_no_nearer_than_the_spot_or_on_it() {
    let v = Vec3::new;
    let (side, walker) = (v(1.0, 1.0, 0.0), v(4.0, 1.0, 0.0));
    let behind = v(-2.0, 0.0, 0.0);
    // (case, the centre, the walker, the spot, in reach)
    #[rustfmt::skip]
    let rows = [
        ("at the reach", Vec3::ZERO, v(MELEE_REACH, 0.0, 0.0), v(0.1, 0.0, 0.0), true),
        ("at the reach, above", Vec3::ZERO, v(0.0, 0.0, MELEE_REACH), v(0.1, 0.0, 0.0), true),
        ("within it in 3D", Vec3::ZERO, v(0.0, 0.5, 0.5), v(0.1, 0.0, 0.0), true),
        ("flat 0.9 but 0.5 up: 1.03 in 3D", Vec3::ZERO, v(0.9, 0.0, 0.5), v(0.1, 0.0, 0.0), false),
        ("just past it", Vec3::ZERO, v(1.01, 0.0, 0.0), v(0.1, 0.0, 0.0), false),
        ("a spot farther off", side, walker, v(5.0, 1.0, 0.0), true),
        ("a spot as far, a tie", side, walker, v(1.0, 4.0, 0.0), true),
        ("a spot as far, above", side, walker, v(1.0, 1.0, 3.0), true),
        ("a spot farther, however far", side, v(50.0, 1.0, 0.0), v(1.0, 1.0, 60.0), true),
        ("a spot nearer", side, walker, v(1.0, 1.0, 2.9), false),
        ("on the spot", behind, Vec3::ZERO, Vec3::ZERO, true),
        ("under a micron from it", behind, v(ON_SPOT / 2.0, 0.0, 0.0), Vec3::ZERO, true),
        ("a micron from it", behind, v(ON_SPOT, 0.0, 0.0), Vec3::ZERO, false),
        ("two microns from it", behind, v(2.0 * ON_SPOT, 0.0, 0.0), Vec3::ZERO, false),
        ("beyond, the spot nearer", Vec3::ZERO, v(3.0, 0.0, 0.0), v(2.0, 0.0, 0.0), false),
        ("beyond, the spot a hair nearer", Vec3::ZERO, v(3.0, 0.0, 0.0), v(2.96, 0.0, 0.0), false),
        ("beyond, the spot the centre", Vec3::ZERO, v(3.0, 0.0, 0.0), Vec3::ZERO, false),
    ];
    for (case, centre, at, spot, reach) in rows {
        assert_eq!(in_melee_reach(centre, at, spot), reach, "{case}");
    }
}

/// RequestPath's time limit (0x0073EDEA-0x0073EE44): 3 ms an A* call, twice that over AI level 3 and no more: the
/// factor `level - 3 + 1` is capped at 2 (the double at 0x00AE7108), so a high level gives no more than level 4.
#[test]
fn the_search_limit_is_3_ms_and_6_over_ai_level_3() {
    assert_eq!(super::search_limit(3), 0.003);
    assert_eq!(super::search_limit(4), 0.006);
    assert_eq!(super::search_limit(1), 0.003);
    assert_eq!(super::search_limit(5), 0.006);
    assert_eq!(super::search_limit(10), 0.006);
}
