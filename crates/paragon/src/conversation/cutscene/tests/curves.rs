use crate::conversation::cutscene::tests_support::{IDENTITY_TURN, curve, vertex};
use paragon_formats::cutscene::Curve;

use super::super::*;

/// `Curve::ValueAt` (0x007D2440): each row a rule of it, the curve's values at its times exact.
#[test]
fn value_at_0x007d2440_by_its_rules() {
    let two = |transition| curve(7.0, vec![vertex(1.0, 10.0, transition), vertex(3.0, 30.0, 1)]);
    let rows: [(&str, Curve, &[(f32, f32)]); 6] = [
        // 0x007D2463..0x007D246F: a curve with no vertices is its base at every time.
        (
            "no vertices: the base",
            curve(7.0, Vec::new()),
            &[(-5.0, 7.0), (0.0, 7.0), (100.0, 7.0)],
        ),
        // 0x007D2488..0x007D2497: at or before the first vertex's time, the first vertex's value (not the base).
        (
            "at or before the first vertex",
            two(1),
            &[(1.0, 10.0), (0.0, 10.0), (-100.0, 10.0)],
        ),
        // 0x007D24C4..0x007D24DE: at or after the last vertex's time, the last vertex's value.
        ("at or after the last vertex", two(1), &[(3.0, 30.0), (9.0, 30.0)]),
        // 0x007D2551..0x007D25BE: the segment runs from the vertex before the first one later than the time, and
        // its transition is the one stored on that start vertex; the end vertex's own type does not enter.
        (
            "the segment's start vertex's transition",
            curve(
                0.0,
                vec![vertex(0.0, 0.0, 1), vertex(2.0, 10.0, 2), vertex(4.0, 50.0, 1)],
            ),
            &[(1.0, 5.0), (3.0, 10.0)],
        ),
        // 0x007D25EE..0x007D2646: transition 1 is v0 + ((t - t0) / (t1 - t0)) (v1 - v0); 0x007D25DD..0x007D25E0:
        // transition 2 holds the segment's start value until the next vertex.
        ("transition 1 is linear", two(1), &[(2.0, 20.0), (1.5, 15.0)]),
        ("transition 2 is a step", two(2), &[(1.5, 10.0), (2.9, 10.0)]),
    ];
    for (case, c, values) in rows {
        for &(t, value) in values {
            assert_eq!(value_at(&c, t), value, "{case} at {t}");
        }
    }
    let stepped = curve(0.0, vec![vertex(0.0, 0.0, 2), vertex(2.0, 10.0, 1)]);
    assert_eq!(
        value_at(&stepped, 1.0),
        0.0,
        "the end vertex's linear type does not enter"
    );
    let down = curve(0.0, vec![vertex(0.0, 8.0, 1), vertex(4.0, 0.0, 1)]);
    assert_eq!(value_at(&down, 1.0), 6.0, "linear downward");
    // 0x007D25D7: any other transition type falls to the base (0x007D246F); the clamps at the ends still give the
    // vertices.
    let odd = curve(-1.0, vec![vertex(0.0, 0.0, 9), vertex(1.0, 1.0, 1)]);
    assert_eq!(
        [0.5, 0.0, 1.0].map(|t| value_at(&odd, t)),
        [-1.0, 0.0, 1.0],
        "another transition"
    );
}

/// 0x007D2653..0x007D2745: transition 0 is `Bezier::ValueAt` (0x007CCEF0) through the start vertex, its two
/// absolute controls and the end vertex; a Bezier whose controls lie on the straight line is the straight line.
#[test]
fn value_at_0x007d2440_transition_0_is_the_bezier_through_its_controls() {
    let mut start = vertex(0.0, 0.0, 0);
    start.control1 = [1.0, 10.0];
    start.control2 = [2.0, 20.0];
    let line = curve(0.0, vec![start, vertex(3.0, 30.0, 1)]);
    assert!((value_at(&line, 1.5) - 15.0).abs() < 1e-2);
    // On a later segment the controls are read from that segment's start vertex: even control times give s = 0.5 at
    // the segment's middle, values 0, 0, 0, 1 give s³.
    let mut second = vertex(1.0, 0.0, 0);
    second.control1 = [4.0 / 3.0, 0.0];
    second.control2 = [5.0 / 3.0, 0.0];
    let later = curve(0.0, vec![vertex(0.0, 0.0, 1), second, vertex(2.0, 1.0, 1)]);
    assert!((value_at(&later, 1.5) - 0.125).abs() < 1e-3);
}

/// 0x007D2514..0x007D256F: strictly within 1e-4 of an inner vertex (the double at 0x00B10B98), that vertex's own
/// value, on either side and whatever the transition into it; further off, the segment's transition.
#[test]
fn value_at_0x007d2440_within_a_ten_thousandth_of_a_vertex_is_its_value() {
    let around = |into| {
        curve(
            0.0,
            vec![vertex(0.0, 0.0, into), vertex(2.0, 100.0, 1), vertex(4.0, 0.0, 1)],
        )
    };
    let linear = around(1);
    assert_eq!(value_at(&linear, 1.99995), 100.0);
    assert_eq!(value_at(&linear, 2.00005), 100.0);
    let off = value_at(&linear, 1.9998);
    assert_ne!(off, 100.0);
    assert!((off - 99.99).abs() < 1e-2);
    // A step into the vertex holds its start value up to the band, then the vertex's own.
    let step = around(2);
    assert_eq!(value_at(&step, 1.99995), 100.0);
    assert_eq!(value_at(&step, 1.9998), 0.0);
}

/// A Bezier segment (transition 0) from `(t0, values[0])` to `(t3, values[3])` with absolute controls at the given
/// times and the middle values.
fn bezier_segment(times: [f32; 4], values: [f32; 4]) -> Curve {
    let mut start = vertex(times[0], values[0], 0);
    start.control1 = [times[1], values[1]];
    start.control2 = [times[2], values[2]];
    curve(0.0, vec![start, vertex(times[3], values[3], 1)])
}

/// Bezier::ValueAt (0x007CCEF0): s is what SolveParameter (0x007CCDF0) finds for the time, not the time itself.
#[test]
fn a_bezier_is_valued_at_the_parameter_its_time_curve_reaches() {
    // Time curve s³ (controls at 0, 0): the time 0.125 is reached at s = 0.5; values 0, 1/3, 2/3, 1 give s itself.
    let curve = bezier_segment(IDENTITY_TURN, [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
    assert!((value_at(&curve, 0.125) - 0.5).abs() < 1e-3);
    assert!((value_at(&curve, 0.125) - 0.125).abs() > 0.1);
}

/// Bezier::ValueAt (0x007CCEF0): u³V0 + 3u²sV1 + 3us²V2 + s³V3, the values taken in vertex, control 1, control 2,
/// end order.
#[test]
fn a_bezier_value_is_the_bernstein_sum_of_its_four_values() {
    let even = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
    let curve = bezier_segment(even, [1.0, 2.0, 4.0, 8.0]);
    // s = 0.5: 0.125 + 0.375·2 + 0.375·4 + 0.125·8.
    assert!((value_at(&curve, 0.5) - 3.375).abs() < 1e-3);
    // s = 0.25: 0.421875 + 0.84375 + 0.5625 + 0.125.
    assert!((value_at(&curve, 0.25) - 1.953125).abs() < 1e-3);
    // Reversed values weigh the other way.
    let reversed = bezier_segment(even, [8.0, 4.0, 2.0, 1.0]);
    assert!((value_at(&reversed, 0.25) - 5.359375).abs() < 1e-3);
    // Controls are absolute: the same segment moved to [2, 3] gives the same values at the same local times.
    let moved = bezier_segment(even.map(|t| t + 2.0), [1.0, 2.0, 4.0, 8.0]);
    assert!((value_at(&moved, 2.25) - 1.953125).abs() < 1e-3);
}

/// Bezier::ValueAt (0x007CCEF0): s = 0 is the start vertex's value, s = 1 the end's.
#[test]
fn a_bezier_runs_from_its_start_value_to_its_end_value() {
    let curve = bezier_segment([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], [1.0, 2.0, 4.0, 8.0]);
    assert!((value_at(&curve, 0.0002) - 1.0).abs() < 1e-2);
    assert!((value_at(&curve, 0.9998) - 8.0).abs() < 1e-2);
}

/// Bezier::ValueAt (0x007CCEF0): only the values enter the sum; the control times move only s.
#[test]
fn a_bezier_control_time_moves_only_the_parameter() {
    // With the time curve s³ fixed, s = 0.5 at time 0.125 whatever the values: values 0, 0, 0, 1 give s³.
    let cubic = bezier_segment(IDENTITY_TURN, IDENTITY_TURN);
    assert!((value_at(&cubic, 0.125) - 0.125).abs() < 1e-3);
    // The same values with even control times are valued at s = t: 0.5³.
    let even = bezier_segment([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], IDENTITY_TURN);
    assert!((value_at(&even, 0.5) - 0.125).abs() < 1e-3);
}
