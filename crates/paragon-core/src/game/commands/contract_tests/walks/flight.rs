//! The requirements of the flight.

use super::*;

// The flight.

/// When a creature's flight starts toward a point off where it stands, the flight shall immediately play its clip, the
/// creature placed by hand; at its point facing its way it is done. [FlyStart 0x00742C30 (sub-action 47 on a copy of
/// the command's data), Fly 0x007A2B60]
#[test]
fn a_creatures_flight_plays_its_clip_toward_its_point() {
    let (mut w, c) = flier(fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true));
    fly_step(&mut w, &mut fly_body(), c, 2.0);
    assert!(!w.finished(c), "the flight plays");
    let place = w.place(c).unwrap();
    assert!(
        w.orders(c).unwrap().sub_actions.plays_animation(),
        "the clip's play is on the list"
    );
    assert!(place.placement.manual);
    // (case, the point, its vector 1, whether finished)
    let cases = [
        ("at its point facing its way: done", Vec3::ZERO, Vec3::Y, true),
        ("at its point turned away: it turns", Vec3::ZERO, Vec3::X, false),
    ];
    for (case, at, toward, finished) in cases {
        let (mut w, c) = flier(fly_to(at, toward, true));
        fly_step(&mut w, &mut fly_body(), c, 0.0);
        assert_eq!(w.finished(c), finished, "{case}");
        if finished {
            assert_eq!(ended(&mut w, c), [(FLY, SUCCESSFUL)], "{case}");
        }
    }
}

/// While a flight's clip plays, a soft clear shall leave the flight under way and a hard clear end it; the play hands
/// the body a placement that turns it and clears the controller’s desired facing. [Fly 0x007A3053 (the play added with
/// byte 1), ClearCurrentCommand 0x0073C730, ApplyAnimationPlacement 0x007A3370]
#[test]
fn a_flights_clip_gives_way_to_a_hard_clear_only() {
    let (mut w, c) = flier(fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true));
    let mut host = fly_body();
    fly_step(&mut w, &mut host, c, 0.0);
    assert!(w.orders(c).unwrap().sub_actions.plays_animation(), "the clip plays");
    let creature = w.creature(c).unwrap();
    assert_eq!(creature.facing_asked, Some(Vec3::ZERO));
    assert_eq!(
        creature.root_motion.end_ms(),
        1400,
        "the default impact at 70% of 2 seconds"
    );
    assert!(
        !w.clear_current_command(&NoTables, c, false, false),
        "a soft clear leaves it"
    );
    assert!(
        w.clear_current_command(&NoTables, c, true, false),
        "a hard clear ends it"
    );
}

/// If a creature's flight is past 30 m, or its flag 0 is clear with no straight way, then the flight shall fail with -4
/// in the step that starts it. [FlyStart 0x00742C86, Fly 0x007A2D19..0x007A2D8B, CanWalkStraight 0x00A46728]
#[test]
fn a_creatures_flight_past_its_range_or_with_no_straight_way_fails_in_its_first_step() {
    let to = Vec3::new(0.0, 3.0, 0.0);
    // (case, the command, over open ground, the failure)
    #[rustfmt::skip]
    let cases = [
        ("past 30 m", fly_to(Vec3::new(0.0, FLY_MAX_DISTANCE + 1.0, 0.0), Vec3::Y, true), false, Some(FLY_REFUSED)),
        ("flag 0 clear, no grid", fly_to(to, Vec3::Y, false), false, Some(FLY_REFUSED)),
        ("flag 0 set, no grid: no walk test", fly_to(to, Vec3::Y, true), false, None),
        ("flag 0 clear over open ground", fly_to(to, Vec3::Y, false), true, None),
    ];
    for (case, command, ground, failure) in cases {
        let (mut w, c) = flier(command);
        if ground {
            step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        } else {
            fly_step(&mut w, &mut fly_body(), c, 0.0);
        }
        match failure {
            Some(result) => {
                assert!(w.orders(c).unwrap().current.is_none(), "{case}: ended in its own step");
                assert_eq!(completes(&mut w, c), [(FLY, result)], "{case}");
            }
            None => assert!(!w.finished(c), "{case}: the flight plays"),
        }
    }
}

/// When the flight weighs its point, it shall answer -4 past 30 m on the ground, or with flag 0 clear and no straight
/// way on its creature's own area's grid, asked from the creature to the point. [Fly 0x007A2B60: 0x007A2C1A,
/// 0x007A2D19, 0x007A2D29..0x007A2D51; s_flyMaxDistance 0x00C0F6AC; CanWalkStraight 0x00A46710]
#[test]
fn the_flight_refuses_a_point_past_30_m_or_with_no_straight_way() {
    use crate::ai::pathfinding::Mover;
    let (w, c) = flyer(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(
        fly_with(&w, c, &place(Vec3::new(0.0, 31.0, 0.0), 0.0), true, 1.0, true),
        Fly::Failed(FLY_REFUSED)
    );
    let none = |_: i32| None;
    assert_eq!(
        fly(FLY_MAX_DISTANCE + 0.5, 0.0, 0.0, 1.0, false, false, &|_| true, &none),
        Fly::Failed(FLY_REFUSED)
    );
    assert_eq!(
        clip_and_facing(fly_with(
            &w,
            c,
            &place(Vec3::new(FLY_MAX_DISTANCE, 0.0, 0.0), 0.0),
            true,
            1.0,
            true
        )),
        (FLY_CLIP, 0.0),
        "exactly 30 m is flown"
    );
    // The straight walk asked from the creature to the point, with flag 0 clear only.
    let (w, c) = flyer(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
    let to = place(Vec3::new(1.0, 12.0, 0.0), 0.0);
    let asked = std::cell::RefCell::new(Vec::new());
    let refuse = |a: Vec3, b: Vec3| {
        asked.borrow_mut().push((a, b));
        false
    };
    assert_eq!(
        fly_at(&w, c, &to, false, 1.0, &refuse, &|_| true, &none),
        Fly::Failed(FLY_REFUSED)
    );
    assert_eq!(
        asked.borrow().as_slice(),
        [(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 12.0, 0.0))]
    );
    asked.borrow_mut().clear();
    assert_eq!(
        clip_and_facing(fly_at(&w, c, &to, true, 1.0, &refuse, &|_| true, &none)),
        (FLY_TURN_CLIP, 0.0)
    );
    assert!(asked.borrow().is_empty(), "flag 0 set: no walk test");
    // The straight walk on the walk grid: none for no grid, the creature's own area's for a location of another.
    let mover = Mover {
        size: 0.5,
        class: 0,
        budget: None,
    };
    let (w, c) = flyer(Vec3::new(1.0, 2.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
    let area = w.place(c).expect("the flyer").area;
    let no_grid = |a: Vec3, b: Vec3| w.can_walk_straight(area, a, b, true, true);
    assert_eq!(
        fly_at(&w, c, &to, false, 1.0, &no_grid, &|_| true, &none),
        Fly::Failed(FLY_REFUSED),
        "no grid"
    );
    let mut grid = WalkGrid::test_grid(vec![0u8; 100], 10);
    let (from, goal) = (grid.centre(4, 1), grid.centre(4, 8));
    let (mut w, c) = flyer(from, Vec3::new(0.0, 1.0, 0.0));
    let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
    let to = Location {
        area: elsewhere,
        ..place(goal, 0.0)
    };
    let fly_on = |grid: &WalkGrid| {
        let walks = |a: Vec3, b: Vec3| grid.straight_walk(a, b, mover.size, mover.class, true, true);
        fly_at(&w, c, &to, false, 1.0, &walks, &|_| true, &none)
    };
    assert_eq!(
        clip_and_facing(fly_on(&grid)).0,
        FLY_TURN_CLIP,
        "a clear line on the creature's area's grid"
    );
    grid.set_kind(4, 4, 7);
    assert_eq!(fly_on(&grid), Fly::Failed(FLY_REFUSED), "a wall on it");
}

/// When the flight weighs a point within 1e-6 of its creature on the ground and facing its bearing, it shall answer
/// done before any test of the way. [Fly 0x007A2C1A (z multiplied out), 0x007A2C96..0x007A2CC7]
#[test]
fn the_flight_is_done_at_its_point_facing_its_bearing() {
    // (case, the creature, its orientation, the place)
    #[rustfmt::skip]
    let cases = [
        ("5 m above the point", Vec3::new(0.0, 0.0, 5.0), Vec3::Y, Vec3::ZERO),
        ("on it, the walk refused", Vec3::new(2.0, 3.0, 0.0), Vec3::Y, Vec3::new(2.0, 3.0, 0.0)),
    ];
    for (case, at, facing, to) in cases {
        let (w, c) = flyer(at, facing);
        assert_eq!(fly_with(&w, c, &place(to, 0.0), false, 1.0, false), Fly::Done, "{case}");
    }
    assert_eq!(fly(0.0, 0.0, 10.0, 1.0, true, true, &|_| true, &|_| None), Fly::Done);
}

/// One case of the flight's clip: the ground distance, the angle off the bearing, the bearing, the personal space,
/// whether the creature has the band's turn clip, and the clip and facing played.
struct ClipCase(&'static str, f32, f32, f32, f32, bool, i32, f32);

/// When the flight plays, it shall choose its clip and facing: the flight's from 15 m, the plain turn beyond the
/// personal space or without the band's clip, else the turn by the angle's band (45, 120 degrees). [Fly
/// 0x007A2DC2..0x007A2F34, s_flyTurnMaxDistance 0x00C0F6A8, HasAnimation 0x00694E70]
#[test]
fn the_flights_clip_and_facing_follow_its_distance_and_angle() {
    let (small, medium) = (FLY_SMALL_TURN_DEGREES, FLY_MEDIUM_TURN_DEGREES);
    #[rustfmt::skip]
    let cases = [
        ClipCase("at 15 m: the flight", FLY_TURN_MAX_DISTANCE, 100.0, 10.0, 50.0, true, FLY_CLIP, 10.0),
        ClipCase("past 15 m: the flight", 20.0, 100.0, 10.0, 50.0, true, FLY_CLIP, 10.0),
        ClipCase("at the personal space: the plain turn", 2.0, 100.0, 10.0, 2.0, true, FLY_TURN_CLIP, 10.0),
        ClipCase("past it: the plain turn", 10.0, 100.0, 10.0, 2.0, true, FLY_TURN_CLIP, 10.0),
        ClipCase("10 degrees", 0.5, 10.0, 10.0, 1.0, true, 0x171, 40.0),
        ClipCase("45 degrees", 0.5, small, 10.0, 1.0, true, 0x120, 100.0),
        ClipCase("120 degrees", 0.5, medium, 10.0, 1.0, true, 0x120, 100.0),
        ClipCase("over 120 degrees", 0.5, medium + 1.0, 10.0, 1.0, true, 0x16F, 190.0),
        ClipCase("0 degrees: the negative small turn", 0.5, 0.0, 10.0, 1.0, true, 0x172, -20.0),
        ClipCase("-10 degrees", 0.5, -10.0, 10.0, 1.0, true, 0x172, -20.0),
        ClipCase("-45 degrees", 0.5, -small, 10.0, 1.0, true, 0x121, -80.0),
        ClipCase("-120 degrees", 0.5, -medium, 10.0, 1.0, true, 0x121, -80.0),
        ClipCase("under -120 degrees", 0.5, -medium - 1.0, 10.0, 1.0, true, 0x170, -170.0),
        ClipCase("100 degrees, the facing turned", 0.5, 100.0, 10.0, 1.0, true, 0x120, 100.0),
        ClipCase("without the band's clip", 0.5, 130.0, 10.0, 1.0, false, FLY_TURN_CLIP, 10.0),
    ];
    for ClipCase(case, distance, angle, bearing, space, has_clip, clip, facing) in cases {
        let asked = std::cell::Cell::new(0);
        let has = |c: i32| {
            asked.set(c);
            has_clip
        };
        let played = fly(distance, angle, bearing, space, false, false, &has, &|_| None);
        assert_eq!(clip_and_facing(played), (clip, facing), "{case}");
    }
    // The clip asked of a creature without it is the band's.
    let asked = std::cell::Cell::new(0);
    let lacks = |c: i32| {
        asked.set(c);
        false
    };
    fly(0.5, 130.0, 10.0, 1.0, false, false, &lacks, &|_| None);
    assert_eq!(asked.get(), 0x16F);
    // The angle and the distance as the creature's place and orientation give them: counter-clockwise from the bearing.
    // (case, the creature, its orientation, the personal space, the clip, the facing where the case names it)
    #[rustfmt::skip]
    let placed = [
        ("90 degrees left of the bearing", Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0), 1.0, 0x120, Some(90.0)),
        ("90 degrees right of it", Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 1.0, 0x121, Some(-90.0)),
        ("5 m off on the ground, beyond a space of 4", Vec3::new(3.0, 4.0, 100.0), Vec3::Y, 4.0, FLY_TURN_CLIP, None),
        ("5 m off on the ground, within a space of 6", Vec3::new(3.0, 4.0, 100.0), Vec3::Y, 6.0, 0x172, None),
    ];
    for (case, at, facing, space, clip, turned) in placed {
        let (w, c) = flyer(at, facing);
        let (played, faces) = clip_and_facing(fly_with(&w, c, &place(Vec3::ZERO, 0.0), true, space, true));
        assert_eq!(played, clip, "{case}");
        if let Some(turned) = turned {
            assert_eq!(faces, turned, "{case}");
        }
    }
    let (w, c) = flyer(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let (clip, _) = clip_and_facing(fly_with(&w, c, &place(Vec3::ZERO, 90.0), true, 1.0, true));
    assert_eq!(clip, 0x121, "a bearing of 90, facing +y: 90 degrees right of it");
}

/// When the flight plays its clip, it shall switch the controller's collision off unless the clip has event 35. [Fly
/// 0x007A2F72..0x007A2F86]
#[test]
fn the_flight_switches_collision_off_unless_its_clip_has_event_35() {
    let clip = |collision_ms| FlyClip {
        collision_ms,
        impact_ms: -1,
        length_ms: 1000,
    };
    // (case, the clip's events, collision off)
    let cases = [
        ("no clip events", None, true),
        ("no event 35", Some(clip(-1)), true),
        ("event 35", Some(clip(100)), false),
    ];
    for (case, events, off) in cases {
        match fly(20.0, 0.0, 0.0, 1.0, false, false, &|_| true, &|_| events) {
            Fly::Play { no_collision, .. } => assert_eq!(no_collision, off, "{case}"),
            other => panic!("{case}: a flight plays, not {other:?}"),
        }
    }
}

/// When the flight plays its clip, its impact fraction shall be event 36's time over the clip's length where both are
/// there and the length above 0, else 0.7. [Fly 0x007A2FB0..0x007A2FC5, s_flyDefaultEventFraction 0x00C0F6B0]
#[test]
fn the_flights_impact_fraction_is_event_36s_time_over_the_clips_length() {
    let clip = |impact_ms, length_ms| FlyClip {
        collision_ms: 0,
        impact_ms,
        length_ms,
    };
    // (case, the clip's events, the fraction)
    let cases = [
        ("event 36 at 300 of 1000", Some(clip(300, 1000)), 0.3),
        ("no event 36", Some(clip(-1, 1000)), FLY_DEFAULT_EVENT_FRACTION),
        ("a length of 0", Some(clip(300, 0)), FLY_DEFAULT_EVENT_FRACTION),
        ("no clip events", None, FLY_DEFAULT_EVENT_FRACTION),
    ];
    for (case, events, fraction) in cases {
        match fly(20.0, 0.0, 0.0, 1.0, false, false, &|_| true, &|_| events) {
            Fly::Play { fraction: f, .. } => assert_eq!(f, fraction, "{case}"),
            other => panic!("{case}: a flight plays, not {other:?}"),
        }
    }
    // The events read are the chosen clip's, and the play carries the clip, the facing and the fraction.
    let asked = std::cell::Cell::new(0);
    let events = |c: i32| {
        asked.set(c);
        Some(FlyClip {
            collision_ms: 10,
            impact_ms: 250,
            length_ms: 1000,
        })
    };
    let played = fly(0.5, 10.0, 20.0, 1.0, false, false, &|_| true, &events);
    assert_eq!(
        played,
        Fly::Play {
            clip: 0x171,
            facing: 50.0,
            fraction: 0.25,
            no_collision: false,
        }
    );
    assert_eq!(asked.get(), 0x171);
}
