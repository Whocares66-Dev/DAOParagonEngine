//! WalkLine and WalkSegment physics casts.

use crate::ai::pathfinding::contract_support::*;
use crate::ai::pathfinding::placement::{WALK_SEGMENT_LIFT, walk_segment};

/// A level whose physics walk line is clear, keeping the lift and the clearance each cast is given.
struct Climbs(std::cell::RefCell<Vec<(f32, f32)>>);

impl Scene for Climbs {
    fn ground_height(&self, at: Vec3) -> f32 {
        at.z
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, lift: f32, clearance: f32) -> bool {
        self.0.borrow_mut().push((lift, clearance));
        true
    }
    fn location_ray_clear(&self, _: &SafeProbe, _: Vec3) -> bool {
        true
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// When the path request's last fallback casts the physics walk line, the area shall give it the lift 0.5 and the
/// grid's own clearance, whatever its ends. [RequestPath 0x0073EA80: the float at 0x00B1B7B4 pushed at 0x0073EED4;
/// GetGridClearance 0x0067C950: 0x0067C959; Grid::GetClearance 0x00A46830]
#[test]
fn the_walk_line_lifts_half_a_metre_and_climbs_the_grids_clearance_whatever_its_ends() {
    for clearance in [2.5, 0.0, 0.75] {
        let mut g = open_of(10);
        g.clearance = clearance;
        let scene = Climbs(Default::default());
        for (start, goal) in [
            (Vec2::new(1000.0, 1000.0), g.centre(5, 5).xy()),
            (Vec2::new(-500.0, 2000.0), g.centre(2, 7).xy()),
        ] {
            let answer = request_once(&g, &mut None, start, goal, Some(&scene)).answer;
            assert!(matches!(answer, Answer::Path { done: true, .. }), "{answer:?}");
        }
        let cast = (WALK_SEGMENT_LIFT, clearance);
        assert_eq!(*scene.0.borrow(), [cast, cast]);
    }
}

/// What `walk_segment` asks of its host for one segment: the point GroundHeight is asked at and the cast's two ends;
/// `ground` is GroundHeight's answer (none: its found flag clear), the cast meeting nothing.
fn walk_segment_asks(
    from: [f32; 3],
    to: [f32; 3],
    lift: f32,
    clearance: f32,
    ground: Option<f32>,
) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let (mut asked, mut cast) = (None, None);
    let clear = walk_segment(
        from,
        to,
        lift,
        clearance,
        |at| {
            asked = Some(at);
            ground
        },
        |a, b| {
            cast = Some((a, b));
            true
        },
    );
    assert!(clear);
    let (a, b) = cast.expect("one cast");
    (asked.expect("one ground query"), a, b)
}

/// When a walk segment is cast, the area shall ask the ground at the end, then cast from the raised start to the raised
/// end, a climb over the clearance brought down to it. [WalkSegment 0x00685790: 0x006857F4-0x0068590E: the ground asked
/// twice the lift over the end, the end on it (or its own z) plus the lift; the answer the cast's]
#[test]
fn a_walk_segment_casts_from_the_raised_start_to_the_end_on_the_ground_capped_by_the_clearance() {
    struct Case {
        name: &'static str,
        from: [f32; 3],
        to: [f32; 3],
        lift: f32,
        clearance: f32,
        ground: Option<f32>,
        asked: [f32; 3],
        start: [f32; 3],
        end: [f32; 3],
    }
    let l = WALK_SEGMENT_LIFT;
    #[rustfmt::skip]
    let cases = [
        Case { name: "the start raised by the lift", from: [1.0, 2.0, 3.0], to: [9.0, 8.0, 3.0], lift: l, clearance: 1.0, ground: None, asked: [9.0, 8.0, 3.0 + 2.0 * l], start: [1.0, 2.0, 3.0 + l], end: [9.0, 8.0, 3.0 + l] },
        Case { name: "a lift of 0.25", from: [1.0, 2.0, -4.0], to: [9.0, 8.0, 3.0], lift: 0.25, clearance: 1.0, ground: Some(7.0), asked: [9.0, 8.0, 3.5], start: [1.0, 2.0, -3.75], end: [9.0, 8.0, -2.75] },
        Case { name: "the ground asked twice the lift over the end", from: [1.0, 2.0, 3.0], to: [9.0, 8.0, 5.0], lift: 2.0, clearance: 1.0, ground: Some(0.0), asked: [9.0, 8.0, 9.0], start: [1.0, 2.0, 5.0], end: [9.0, 8.0, 2.0] },
        Case { name: "ground below the end", from: [0.0, 0.0, 0.0], to: [9.0, 8.0, 0.0], lift: l, clearance: 1.0, ground: Some(-2.0), asked: [9.0, 8.0, 2.0 * l], start: [0.0, 0.0, l], end: [9.0, 8.0, -2.0 + l] },
        Case { name: "ground above it within the clearance", from: [0.0, 0.0, 0.0], to: [9.0, 8.0, 0.0], lift: l, clearance: 1.0, ground: Some(0.75), asked: [9.0, 8.0, 2.0 * l], start: [0.0, 0.0, l], end: [9.0, 8.0, 0.75 + l] },
        Case { name: "no ground: its own z", from: [0.0, 0.0, 4.0], to: [9.0, 8.0, 4.0], lift: l, clearance: 1.0, ground: None, asked: [9.0, 8.0, 4.0 + 2.0 * l], start: [0.0, 0.0, 4.0 + l], end: [9.0, 8.0, 4.0 + l] },
        Case { name: "capped: start + clearance", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 1.75, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 3.25] },
        Case { name: "clearance 0: level with the start", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 0.0, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 1.5] },
        Case { name: "exactly the clearance over: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 3.0, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 4.5] },
        Case { name: "within the clearance: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 10.0, ground: Some(4.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 4.5] },
        Case { name: "level: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 0.0, ground: Some(1.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 1.5] },
        Case { name: "below: kept", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: 0.0, ground: Some(-3.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, -2.5] },
        Case { name: "below, whatever the clearance", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 1.0], lift: 0.5, clearance: -8.0, ground: Some(-3.0), asked: [9.0, 8.0, 2.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, -2.5] },
        Case { name: "no ground, capped the same way", from: [0.0, 0.0, 1.0], to: [9.0, 8.0, 5.0], lift: 0.5, clearance: 1.0, ground: None, asked: [9.0, 8.0, 6.0], start: [0.0, 0.0, 1.5], end: [9.0, 8.0, 2.5] },
    ];
    for case in cases {
        let got = walk_segment_asks(case.from, case.to, case.lift, case.clearance, case.ground);
        assert_eq!(got, (case.asked, case.start, case.end), "{}", case.name);
    }
    let calls = std::cell::RefCell::new(Vec::new());
    walk_segment(
        [1.0, 2.0, 3.0],
        [-9.0, 8.0, 3.0],
        0.5,
        1.0,
        |_| {
            calls.borrow_mut().push("ground");
            Some(3.25)
        },
        |a, b| {
            calls.borrow_mut().push("cast");
            assert_eq!((a, b), ([1.0, 2.0, 3.5], [-9.0, 8.0, 3.75]));
            true
        },
    );
    assert_eq!(
        *calls.borrow(),
        ["ground", "cast"],
        "the ground before the cast, once each"
    );
    for clear in [true, false] {
        assert_eq!(
            walk_segment([0.0; 3], [1.0, 0.0, 0.0], l, 1.0, |_| None, |_, _| clear),
            clear
        );
    }
}
