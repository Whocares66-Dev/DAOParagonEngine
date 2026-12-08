//! A mover's step along its way: along a path (`FollowPath` 0x00A64350, `AdvanceAlongPath` 0x00A63F40,
//! `AdvanceWaypoint` 0x00A63E10, `DistanceToEnd` 0x00A63E80, `HoldAtWaypoint` 0x00A62BC0) or along its drive
//! (`StepPosition` 0x00A63D50).

use super::*;
use crate::ai::movement::{
    FollowPathInput, LOOK_PAST, advance_along_path, advance_waypoint, aim_along_path, follow_path, heading_blend,
    step_length, step_position,
};

/// One step's aim along a path: where the mover is, the path, the next index, the stop radius, the step and the
/// direction kept.
struct Aim {
    name: &'static str,
    here: Vec2,
    path: &'static [Vec2],
    next: usize,
    stop_radius: f32,
    step: f32,
    kept: Vec2,
}

const fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// The unit ground direction of (x, y).
fn unit(x: f32, y: f32) -> Vec2 {
    Vec3::new(x, y, 0.0).normalized().xy()
}

/// When the movement controller steps along its path, it shall go toward the next waypoint by the step and never past
/// it, taking a waypoint the step reaches. [AdvanceAlongPath 0x00A63F40: 0x00A63F84, 0x00A63F99, 0x00A64034,
/// 0x00A640B9..0x00A64157, 0x00A641FB, 0x00A6420A..0x00A6424E, 0x00A642D9..0x00A6433F; Normalized 0x00451A30]
#[test]
fn a_step_goes_toward_the_next_waypoint_and_never_past_it() {
    struct Case {
        aim: Aim,
        position: Vec2,
        direction: Vec2,
        passed: bool,
        done: bool,
    }
    const CORNERED: &[Vec2] = &[v(0.0, 0.0), v(1.1, 1.0), v(5.0, 1.0)];
    const SLANT: &[Vec2] = &[v(0.0, 0.0), v(3.0, 4.0), v(3.0, 5.0)];
    const SHORT: &[Vec2] = &[v(0.0, 0.0), v(1.0, 0.0)];
    const FAR: &[Vec2] = &[v(0.0, 0.0), v(3.0, 4.0)];
    const NEAR_TURN: &[Vec2] = &[v(0.0, 0.0), v(0.4, 0.0), v(0.4, 5.0)];
    const AT_HALF: &[Vec2] = &[v(0.0, 0.0), v(LOOK_PAST, 0.0), v(LOOK_PAST, 5.0)];
    const LINE: &[Vec2] = &[v(0.0, 0.0), v(3.0, 0.0)];
    const LONGER: &[Vec2] = &[v(0.0, 0.0), v(3.0, 0.0), v(6.0, 0.0)];
    const STAIR: &[Vec2] = &[v(0.0, 0.0), v(1.0, 1.0), v(2.0, 1.0)];
    const TWO: &[Vec2] = &[v(0.0, 0.0), v(2.0, 0.0)];
    const DIAGONAL: &[Vec2] = &[v(0.0, 0.0), v(1.0, 1.0)];
    #[rustfmt::skip]
    let cases = [
        Case { aim: Aim { name: "a waypoint within the step is taken, the aim at the next", here: v(1.0, 1.0), path: CORNERED, next: 1, stop_radius: 0.0, step: 0.2, kept: v(0.0, 1.0) }, position: v(1.1, 1.0), direction: v(1.0, 0.0), passed: true, done: false },
        Case { aim: Aim { name: "a step of exactly the distance takes it", here: v(0.0, 0.0), path: SLANT, next: 1, stop_radius: 0.0, step: 5.0, kept: v(1.0, 0.0) }, position: v(3.0, 4.0), direction: unit(3.0, 5.0), passed: true, done: false },
        Case { aim: Aim { name: "the last waypoint taken, aimed at itself", here: v(0.95, 0.05), path: SHORT, next: 1, stop_radius: 0.0, step: 0.1, kept: v(0.0, 1.0) }, position: v(1.0, 0.0), direction: unit(0.05, -0.05), passed: true, done: true },
        Case { aim: Aim { name: "a farther waypoint stepped toward", here: v(0.0, 0.0), path: FAR, next: 1, stop_radius: 0.0, step: 1.0, kept: v(0.0, 1.0) }, position: unit(3.0, 4.0), direction: unit(3.0, 4.0), passed: false, done: false },
        Case { aim: Aim { name: "within half a metre of a turn, the aim past it", here: v(0.0, 0.0), path: NEAR_TURN, next: 1, stop_radius: 0.0, step: 0.05, kept: v(1.0, 0.0) }, position: v(0.05, 0.0), direction: unit(0.4, 5.0), passed: false, done: false },
        Case { aim: Aim { name: "farther than half a metre, the aim at it", here: v(-1.0, 0.0), path: NEAR_TURN, next: 1, stop_radius: 0.0, step: 0.05, kept: v(1.0, 0.0) }, position: v(-0.95, 0.0), direction: v(1.0, 0.0), passed: false, done: false },
        Case { aim: Aim { name: "toward the last, no look past", here: v(0.4, 4.8), path: NEAR_TURN, next: 2, stop_radius: 0.0, step: 0.05, kept: v(1.0, 0.0) }, position: v(0.4, 4.85), direction: v(0.0, 1.0), passed: false, done: false },
        Case { aim: Aim { name: "exactly half a metre, the aim at it", here: v(0.0, 0.0), path: AT_HALF, next: 1, stop_radius: 0.0, step: 0.05, kept: v(0.0, 1.0) }, position: v(0.05, 0.0), direction: v(1.0, 0.0), passed: false, done: false },
        Case { aim: Aim { name: "the stop radius takes the last at once", here: v(2.8, 0.0), path: LINE, next: 1, stop_radius: 0.5, step: 0.01, kept: v(0.0, 1.0) }, position: v(3.0, 0.0), direction: v(0.0, 1.0), passed: true, done: true },
        Case { aim: Aim { name: "no stop radius, a step short", here: v(2.8, 0.0), path: LINE, next: 1, stop_radius: 0.0, step: 0.01, kept: v(1.0, 0.0) }, position: v(2.81, 0.0), direction: v(1.0, 0.0), passed: false, done: false },
        Case { aim: Aim { name: "the stop radius equal to the distance does not take it", here: v(2.5, 0.0), path: LINE, next: 1, stop_radius: 0.5, step: 0.01, kept: v(0.0, 1.0) }, position: v(2.51, 0.0), direction: v(1.0, 0.0), passed: false, done: false },
        Case { aim: Aim { name: "the stop radius not at the last", here: v(2.8, 0.0), path: LONGER, next: 1, stop_radius: 0.5, step: 0.01, kept: v(0.0, 1.0) }, position: v(2.81, 0.0), direction: v(1.0, 0.0), passed: false, done: false },
        Case { aim: Aim { name: "a negative step on the waypoint stays, the aim kept", here: v(1.0, 1.0), path: STAIR, next: 1, stop_radius: 0.0, step: -0.1, kept: v(0.0, 1.0) }, position: v(1.0, 1.0), direction: v(0.0, 1.0), passed: false, done: false },
        Case { aim: Aim { name: "a negative step away steps back", here: v(0.0, 0.0), path: TWO, next: 1, stop_radius: 0.0, step: -0.1, kept: v(0.0, 1.0) }, position: v(-0.1, 0.0), direction: v(1.0, 0.0), passed: false, done: false },
        Case { aim: Aim { name: "standing on the last aims along x", here: v(1.0, 1.0), path: DIAGONAL, next: 1, stop_radius: 0.0, step: 0.1, kept: v(0.0, 1.0) }, position: v(1.0, 1.0), direction: v(1.0, 0.0), passed: true, done: true },
        Case { aim: Aim { name: "no points: done, nothing written", here: v(1.0, 2.0), path: &[], next: 0, stop_radius: 0.0, step: 0.1, kept: v(0.3, 0.2) }, position: v(1.0, 2.0), direction: v(0.3, 0.2), passed: false, done: true },
        Case { aim: Aim { name: "an index at the count: done, the aim kept", here: v(0.5, 0.5), path: SHORT, next: 2, stop_radius: 0.0, step: 0.1, kept: v(0.0, 2.0) }, position: v(0.5, 0.5), direction: v(0.0, 2.0), passed: false, done: true },
        Case { aim: Aim { name: "an index past the count: not done", here: v(0.5, 0.5), path: SHORT, next: 3, stop_radius: 0.0, step: 0.1, kept: v(0.0, 2.0) }, position: v(0.5, 0.5), direction: v(0.0, 2.0), passed: false, done: false },
    ];
    for case in cases {
        let a = &case.aim;
        let got = aim_along_path(a.here, a.path, a.next, a.stop_radius, a.step, a.kept);
        assert!(
            got.position.distance(case.position) < 1e-5,
            "{}: {:?}",
            a.name,
            got.position
        );
        assert!(
            got.direction.distance(case.direction) < 1e-5,
            "{}: {:?}",
            a.name,
            got.direction
        );
        assert_eq!((got.passed, got.done), (case.passed, case.done), "{}", a.name);
    }
    // Past the path, the step blends the kept aim with itself: made unit.
    let short = [v(0.0, 0.0), v(1.0, 0.0)];
    for next in [2, 3] {
        let a = advance_along_path(v(0.5, 0.5), &short, next, 0.0, 0.1, v(0.0, 2.0), false);
        assert!(
            a.direction.distance(v(0.0, 1.0)) < 1e-6,
            "index {next}: {:?}",
            a.direction
        );
    }
    // The distance is the ground's: a step one float under it does not take the waypoint.
    let to = v(0.1, 0.2);
    let d = ((f64::from(to.x) * f64::from(to.x) + f64::from(to.y) * f64::from(to.y)) as f32).sqrt();
    let path = [v(0.0, 0.0), to, v(1.0, 1.0)];
    assert!(aim_along_path(v(0.0, 0.0), &path, 1, 0.0, d, v(1.0, 0.0)).passed);
    assert!(!aim_along_path(v(0.0, 0.0), &path, 1, 0.0, f32::from_bits(d.to_bits() - 1), v(1.0, 0.0)).passed);
}

/// When the movement controller steps along its path, it shall make its move direction the aim blended into the last by
/// `1 − 0.9^ceil(step / 0.075)`, made unit. [AdvanceAlongPath 0x00A63F40: 0x00A63FD7..0x00A6409E,
/// 0x00A64161..0x00A641E0]
#[test]
fn the_heading_is_blended_into_the_last_one() {
    const NORTHWARD: [Vec2; 2] = [v(0.0, 0.0), v(0.0, 10.0)];

    struct Case {
        name: &'static str,
        step: f32,
        blend: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "under one unit is one", step: 0.05, blend: 1.0 - 0.9 },
        Case { name: "exactly one unit", step: 0.075, blend: 1.0 - 0.9 },
        Case { name: "two units", step: 0.1, blend: 1.0 - 0.9 * 0.9 },
        Case { name: "no step, no blend", step: 0.0, blend: 0.0 },
    ];
    for case in cases {
        assert_eq!(heading_blend(case.step), case.blend, "{}", case.name);
    }
    let a = heading_blend(0.05);
    let blended = advance_along_path(v(0.0, 0.0), &NORTHWARD, 1, 0.0, 0.05, v(1.0, 0.0), false);
    assert_eq!(blended.direction, unit(1.0 - a, a), "blended from east");
    let along = advance_along_path(v(0.0, 0.0), &NORTHWARD, 1, 0.0, 0.05, v(0.0, 1.0), false);
    assert!(along.direction.distance(v(0.0, 1.0)) < 1e-6, "already along the aim");
    let fresh = advance_along_path(v(0.0, 0.0), &NORTHWARD, 1, 0.0, 0.05, v(1.0, 0.0), true);
    assert_eq!(fresh.direction, v(0.0, 1.0), "a first step takes the aim whole");
    let line = [v(0.0, 0.0), v(3.0, 0.0)];
    let early = advance_along_path(v(2.8, 0.0), &line, 1, 0.5, 0.01, v(0.0, 1.0), true);
    assert!(early.done);
    assert!(
        early.direction.distance(unit(3.0, -1.0)) < 1e-6,
        "a first step's kept aim"
    );
    let none = advance_along_path(v(0.0, 0.0), &NORTHWARD, 1, 0.0, 0.0, v(0.0, 0.0), false);
    assert_eq!(none.direction, v(1.0, 0.0));
}

/// The inputs of one `FollowPath` along a straight path north, `remaining` metres left.
fn follow(remaining: f32) -> FollowPathInput<'static> {
    const NORTHWARD: &[Vec2] = &[v(0.0, 0.0), v(0.0, 10.0)];
    FollowPathInput {
        remaining,
        guard: None,
        travel_left: 0.0,
        here: v(0.0, 0.0),
        path: NORTHWARD,
        next: 1,
        stop_radius: 0.0,
        step: 0.1,
        slope: 1.0,
        previous: v(0.0, 1.0),
        fresh: false,
        target_direction: None,
    }
}

/// When the distance left to the path's end falls under the stop clip's travel left plus 1e-6, the movement controller
/// shall begin its stop in that update. [FollowPath 0x00A64350: 0x00A6436B, 0x00A6438D, 0x00A643D5; the double at
/// 0x00AE09B0]
#[test]
fn the_stop_begins_where_the_stop_clip_would_carry_the_mover_to_the_end() {
    struct Case {
        name: &'static str,
        remaining: f32,
        guard: Option<f32>,
        travel_left: f32,
        stops: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "under the travel, a guard under the distance", remaining: 0.05, guard: Some(0.02), travel_left: 0.1, stops: true },
        Case { name: "no anim controller", remaining: 0.05, guard: None, travel_left: 0.1, stops: false },
        Case { name: "a guard equal to the distance", remaining: 0.05, guard: Some(0.05), travel_left: 0.1, stops: false },
        Case { name: "a guard over it", remaining: 0.05, guard: Some(0.06), travel_left: 0.1, stops: false },
        Case { name: "a NaN guard", remaining: 0.05, guard: Some(f32::NAN), travel_left: 0.1, stops: false },
        Case { name: "under the travel", remaining: 0.09, guard: Some(0.01), travel_left: 0.1, stops: true },
        Case { name: "at the travel, under it plus a millionth", remaining: 0.1, guard: Some(0.01), travel_left: 0.1, stops: true },
        Case { name: "over the travel plus a millionth", remaining: 0.100_002, guard: Some(0.01), travel_left: 0.1, stops: false },
        Case { name: "far over", remaining: 0.2, guard: Some(0.01), travel_left: 0.1, stops: false },
        Case { name: "a NaN distance", remaining: f32::NAN, guard: Some(0.01), travel_left: 0.1, stops: false },
        Case { name: "nothing counted, under the millionth", remaining: 0.5e-6, guard: None, travel_left: 0.0, stops: true },
        Case { name: "nothing counted, over the millionth", remaining: 2e-6, guard: None, travel_left: 0.0, stops: false },
        // The millionth is the double at 0x00AE09B0, the float 1e-6 widened: that float left is not under it (the
        // double 1e-6 would stop).
        Case { name: "nothing counted, the float millionth", remaining: 1e-6, guard: None, travel_left: 0.0, stops: false },
    ];
    for case in cases {
        let f = follow_path(FollowPathInput {
            guard: case.guard,
            travel_left: case.travel_left,
            ..follow(case.remaining)
        });
        assert_eq!(f.stop, case.stops, "{}", case.name);
    }
}

/// When the movement controller follows its path with distance left, it shall step by the step times the slope factor
/// along the follower's aim. [FollowPath 0x00A64350: 0x00A643F8, 0x00A64441, 0x00A64476..0x00A644AF; SlopeFactor
/// 0x00A6345F]
#[test]
fn a_followed_step_is_the_step_times_the_slope_along_the_followers_aim() {
    struct Left {
        name: &'static str,
        remaining: f32,
        stops: bool,
    }
    // The step is the follower's.
    const SLANTED: &[Vec2] = &[v(0.0, 0.0), v(3.0, 4.0), v(6.0, 4.0)];
    // The desired facing.
    struct Facing {
        name: &'static str,
        target: Option<Vec3>,
        facing: Vec2,
    }

    let f = follow_path(FollowPathInput {
        step: step_length(2.0, 50),
        slope: 0.5,
        ..follow(10.0)
    });
    let step = f.step.expect("a step");
    assert!(step.position.distance(v(0.0, 0.05)) < 1e-5 && step.slope == 0.5 && !f.stop);
    let band = follow_path(FollowPathInput {
        guard: Some(0.0),
        travel_left: 1.0,
        slope: 0.5,
        ..follow(0.5)
    });
    let step = band.step.expect("the band's frame steps");
    assert!(
        band.stop && step.position.distance(v(0.0, 0.1)) < 1e-5 && step.slope == 1.0,
        "uncut"
    );
    #[rustfmt::skip]
    let lefts = [
        Left { name: "none left", remaining: 0.0, stops: true },
        Left { name: "behind", remaining: -1.0, stops: true },
        Left { name: "NaN", remaining: f32::NAN, stops: false },
    ];
    for case in lefts {
        let f = follow_path(follow(case.remaining));
        assert_eq!((f.step.is_none(), f.stop), (true, case.stops), "{}", case.name);
    }
    assert!(follow_path(follow(0.001)).step.is_some());
    let f = follow_path(FollowPathInput {
        path: SLANTED,
        step: 1.0,
        previous: v(1.0, 0.0),
        ..follow(7.0)
    });
    let a = advance_along_path(v(0.0, 0.0), SLANTED, 1, 0.0, 1.0, v(1.0, 0.0), false);
    let step = f.step.unwrap();
    assert_eq!((step.position, step.passed), (a.position, a.passed));
    // The move direction, a target or not.
    let east = FollowPathInput {
        previous: v(1.0, 0.0),
        ..follow(10.0)
    };
    let own = follow_path(FollowPathInput { ..east }).step.unwrap();
    let north = [v(0.0, 0.0), v(0.0, 10.0)];
    let blended = advance_along_path(v(0.0, 0.0), &north, 1, 0.0, 0.1, v(1.0, 0.0), false);
    assert_eq!(own.move_dir, blended.direction.extend(0.0).normalized().xy());
    let aimed = follow_path(FollowPathInput {
        target_direction: Some(Vec3::new(-1.0, 0.0, 0.0)),
        ..east
    })
    .step
    .unwrap();
    assert_eq!(aimed.move_dir, own.move_dir);
    let half = 0.5_f32.sqrt();
    #[rustfmt::skip]
    let facings = [
        Facing { name: "the follower's", target: None, facing: v(0.0, 1.0) },
        Facing { name: "a move target's", target: Some(Vec3::new(-1.0, 0.0, 0.0)), facing: v(-1.0, 0.0) },
        Facing { name: "a target higher up, its ground part", target: Some(Vec3::new(0.6, -0.6, 0.53)), facing: v(half, -half) },
        Facing { name: "straight up is along x", target: Some(Vec3::new(0.0, 0.0, 1.0)), facing: v(1.0, 0.0) },
        Facing { name: "too short clears", target: Some(Vec3::ZERO), facing: v(0.0, 0.0) },
    ];
    for case in facings {
        let step = follow_path(FollowPathInput {
            target_direction: case.target,
            ..follow(10.0)
        })
        .step
        .unwrap();
        assert!(
            step.desired_facing.distance(case.facing) < 1e-5,
            "{}: {:?}",
            case.name,
            step.desired_facing
        );
    }
}

/// When the follower answers its path done, the movement controller shall begin its stop in that update, the last
/// waypoint passed or not. [FollowPath 0x00A64350: 0x00A644B4..0x00A644BC]
#[test]
fn a_path_answered_done_begins_the_stop() {
    const SHORT: &[Vec2] = &[v(0.0, 0.0), v(1.0, 0.0)];
    for (name, next, passed) in [("the last reached", 1, true), ("the index at the count", 2, false)] {
        let f = follow_path(FollowPathInput {
            path: SHORT,
            here: v(0.95, 0.0),
            next,
            previous: v(1.0, 0.0),
            ..follow(0.05)
        });
        assert!(f.stop, "{name}");
        assert_eq!(f.step.unwrap().passed, passed, "{name}");
    }
    let going = follow_path(follow(10.0));
    assert!(!going.stop && going.step.is_some());
}

/// When the movement controller steps a creature not drawn along its path, it shall go toward the waypoint by no more
/// than its pace allows, never past it. [Update 0x00A644E0; AdvanceAlongPath 0x00A63F40: 0x00A640D2; UpdateSpeed
/// 0x00A635D0; StepLength 0x00A63100]
#[test]
fn a_step_goes_toward_the_waypoint_by_the_pace_and_never_past_it() {
    let mut c = on_path(&[Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)]);
    let at = step_undrawn(&mut c, Vec3::ZERO, 50).expect("set off");
    assert_eq!(look(&c).state, 1);
    assert!(
        at.x > 0.0 && at.x <= PACE * 0.05 + 1e-6 && at.y == 0.0 && at.z == 0.0,
        "{at:?}"
    );
    let corner = Vec3::new(0.5, 0.0, 1.0);
    let mut c = on_path(&[Vec3::ZERO, corner, Vec3::new(0.5, 10.0, 1.0)]);
    assert_eq!(
        step_undrawn(&mut c, Vec3::ZERO, 1000),
        Some(corner),
        "onto the waypoint whole"
    );
    assert_eq!(look(&c).next, 2);
    let between = step_undrawn(&mut c, corner, 50).unwrap();
    assert!(
        between.y > 0.0 && between.y < 10.0 && between.z == corner.z,
        "{between:?}"
    );
}

/// When the movement controller steps a driven creature, it shall go along its drive's direction by the step, facing
/// its move target from the place stepped to. [StepPosition 0x00A63D50: 0x00A63D9D..0x00A63DF7; SetDesiredFacing
/// 0x00A638B0; TurnTowardMovement 0x00A63B20]
#[test]
fn a_driven_controller_steps_along_its_drive() {
    let mut at = v(3.0, 4.0);
    for _ in 0..1000 {
        at = step_position(at, v(1.0, 0.0), 3.5 * 0.01, |_| None).position;
    }
    assert!(at.distance(v(38.0, 4.0)) < 1e-2, "no end: {at:?}");
    let s = step_position(v(3.0, 4.0), v(0.6, 0.8), 2.0, |_| None);
    assert_eq!(
        (s.position, s.desired_facing),
        (v(3.0 + 2.0 * 0.6, 4.0 + 2.0 * 0.8), None)
    );
    let mut asked_from = None;
    let target = v(1.0, 5.0);
    let s = step_position(v(0.0, 0.0), v(1.0, 0.0), 1.0, |from| {
        asked_from = Some(from);
        Some(Vec3::new(target.x - from.x, target.y - from.y, 0.0))
    });
    assert_eq!(
        (asked_from, s.desired_facing),
        (Some(v(1.0, 0.0)), Some(v(0.0, 1.0))),
        "from the place stepped to"
    );
    for toward in [
        Vec3::ZERO,
        Vec3::new(crate::math::NO_DIRECTION_SQUARED.sqrt() * 0.5, 0.0, 0.0),
    ] {
        assert_eq!(
            step_position(v(0.0, 0.0), v(1.0, 0.0), 1.0, |_| Some(toward)).desired_facing,
            Some(Vec2::ZERO)
        );
    }
    let still = step_position(v(2.0, 3.0), v(1.0, 0.0), 0.0, |_| Some(Vec3::new(0.0, -2.0, 0.0)));
    assert_eq!(
        (still.position, still.desired_facing),
        (v(2.0, 3.0), Some(v(0.0, -1.0))),
        "a zero step still faces"
    );
    // The turn goes toward the facing the step set.
    let mut c = walker_in(1);
    c.desired_facing = s.desired_facing.unwrap().extend(0.0);
    assert_eq!(c.turn_target(None), Some(Vec3::Y));
    // Undrawn, a driven controller steps by no more than its pace.
    let mut c = MovementController::<()> {
        desired: Some(Vec2::Y),
        driven: true,
        move_dir: Vec2::Y,
        desired_facing: Vec3::Y,
        ..Default::default()
    };
    assert_eq!(c.driving(), Some(Vec2::Y));
    let at = step_undrawn(&mut c, Vec3::ZERO, 50).unwrap();
    assert!(at.y > 0.0 && at.y <= PACE * 0.05 + 1e-6 && at.x == 0.0, "{at:?}");
}

/// When the movement controller passes a waypoint, it shall move its index on by one up to the count, holding the last
/// waypoint at the end; an empty path changes nothing and holds nothing. [AdvanceWaypoint 0x00A63E10: 0x00A63E3E,
/// 0x00A63E4A; SetNextWaypoint 0x00A625F0; HoldAtWaypoint 0x00A62BC0: 0x00A62C1A]
#[test]
fn a_waypoint_passed_moves_the_index_on_and_the_last_is_held() {
    struct Passed {
        name: &'static str,
        next: usize,
        waypoints: usize,
        then: Option<usize>,
    }
    #[rustfmt::skip]
    let passes = [
        Passed { name: "the first of four", next: 0, waypoints: 4, then: Some(1) },
        Passed { name: "the second of four", next: 1, waypoints: 4, then: Some(2) },
        Passed { name: "the third of four", next: 2, waypoints: 4, then: Some(3) },
        Passed { name: "the first of two", next: 0, waypoints: 2, then: Some(1) },
        Passed { name: "the last of four: none after it", next: 3, waypoints: 4, then: None },
        Passed { name: "at the count", next: 4, waypoints: 4, then: None },
        Passed { name: "past the count", next: 7, waypoints: 4, then: None },
        Passed { name: "an empty path", next: 0, waypoints: 0, then: None },
        Passed { name: "an index into an empty path", next: 1, waypoints: 0, then: None },
        Passed { name: "a path of one", next: 0, waypoints: 1, then: None },
    ];
    for case in passes {
        assert_eq!(advance_waypoint(case.next, case.waypoints), case.then, "{}", case.name);
    }
    let last = Vec3::new(4.0, 5.0, 6.0);
    let middle = Vec3::new(1.0, 2.0, 3.0);
    let three = |next: usize| MovementController::<()> {
        path: vec![Vec3::ZERO, middle, last],
        next,
        ..Default::default()
    };
    assert_eq!(three(0).hold_at_waypoint(), Some(Vec3::ZERO), "the first");
    assert_eq!(three(1).hold_at_waypoint(), Some(middle), "the middle");
    assert_eq!(three(2).hold_at_waypoint(), Some(last), "the last");
    let mut c = three(1);
    c.pass_waypoint();
    assert_eq!(look(&c).next, 2);
    c.pass_waypoint();
    assert_eq!((look(&c).next, c.hold_at_waypoint()), (3, Some(last)));
    c.pass_waypoint();
    assert_eq!(
        (look(&c).next, c.hold_at_waypoint()),
        (3, Some(last)),
        "past the end: kept"
    );
    let mut finished = three(1);
    finished.finish_path();
    assert_eq!((look(&finished).next, finished.hold_at_waypoint()), (3, Some(last)));
    let mut empty = MovementController::<()>::default();
    empty.pass_waypoint();
    assert_eq!(
        (look(&empty).next, look(&empty).waypoints, empty.hold_at_waypoint()),
        (0, 0, None)
    );
    let indexed = MovementController::<()> {
        next: 1,
        ..Default::default()
    };
    assert_eq!(indexed.hold_at_waypoint(), None);
}

/// The movement controller shall measure the distance to its path's end across the ground to the last point, from any
/// index, 0 with no points. [DistanceToEnd 0x00A63E80: 0x00A63EA2, 0x00A63EBF, 0x00A63EE7, 0x00A63F15]
#[test]
fn the_distance_to_the_end_is_across_the_ground_to_the_last_point() {
    struct Case {
        name: &'static str,
        path: &'static [Vec3],
        from: Vec3,
        distance: f32,
    }
    const TURNED: &[Vec3] = &[Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0)];
    const RAISED: &[Vec3] = &[Vec3::ZERO, Vec3::new(3.0, 4.0, 2.0)];
    const ONE: &[Vec3] = &[Vec3::new(1.0, 1.0, 0.0)];
    #[rustfmt::skip]
    let cases = [
        Case { name: "straight to the last, not along the legs", path: TURNED, from: Vec3::ZERO, distance: 5.0 },
        Case { name: "from part way", path: TURNED, from: Vec3::new(3.0, 1.0, 0.0), distance: 3.0 },
        Case { name: "the height does not count", path: RAISED, from: Vec3::ZERO, distance: 5.0 },
        Case { name: "far below", path: RAISED, from: Vec3::new(0.0, 0.0, -10.0), distance: 5.0 },
        Case { name: "above the end", path: RAISED, from: Vec3::new(3.0, 4.0, 7.0), distance: 0.0 },
        Case { name: "no points", path: &[], from: Vec3::new(100.0, -50.0, 3.0), distance: 0.0 },
        Case { name: "one point is an end", path: ONE, from: Vec3::new(4.0, 5.0, 0.0), distance: 5.0 },
    ];
    for case in cases {
        let c = MovementController::<()> {
            path: case.path.to_vec(),
            next: 1,
            ..Default::default()
        };
        assert_eq!(c.distance_to_end(case.from), case.distance, "{}", case.name);
    }
    let c = MovementController::<()> {
        path: RAISED.to_vec(),
        ..Default::default()
    };
    let advance = aim_along_path(Vec2::ZERO, &[Vec2::ZERO, v(3.0, 4.0)], 1, 0.0, 1.0, v(0.6, 0.8));
    assert!(
        (c.distance_to_end(advance.position.extend(0.0)) - 4.0).abs() < 1e-6,
        "less the step taken"
    );
}
