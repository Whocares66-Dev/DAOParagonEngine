//! `EC::Cutscene::Curve`: a curve's value and slope.

use paragon_formats::cutscene;

/// A vertex of a curve (`EC::Cutscene::Curve`, `GetVertexTime`/`GetVertexValue` 0x007D02C0/0x007D0310): its time and
/// value, the transition to the next (0 bezier, 1 linear, 2 step) and the bezier's two controls as (time, value).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub time: f32,
    pub value: f32,
    pub transition: u8,
    pub control1: [f32; 2],
    pub control2: [f32; 2],
}

/// A segment no longer than this has no slope (`Curve::SlopeAt`, the float at 0x00B23128 compared at 0x007D2851).
pub const SLOPE_MIN_SPAN: f32 = 1e-6;
/// `Bezier::SolveParameter` (0x007CCDF0) stops once its time curve is this near the time (the float at 0x00B23124,
/// 0x007CCEA8).
pub const SOLVE_PARAMETER_TOLERANCE: f32 = 1e-5;
/// `Bezier::SolveParameter` (0x007CCDF0) halves its interval at most this many times (`CMP DL, 0x14` at 0x007CCED0).
pub const SOLVE_PARAMETER_STEPS: u32 = 20;

/// The strict snap interval used by Curve::ValueAt (0x00B10B98).
const AT_VERTEX: f32 = 1e-4;

fn cubic([p0, p1, p2, p3]: [f32; 4], s: f32) -> f32 {
    let r = 1.0 - s;
    (r * r * r * p0) + (3.0 * r * r * s * p1) + (3.0 * r * s * s * p2) + (s * s * s * p3)
}

/// `Bezier::SolveParameter` (0x007CCDF0) bisects the time curve for both the value and its derivative.
/// Only a time past the target moves the upper bound (0x007CCEB5).
fn solve_parameter(times: [f32; 4], time: f32) -> f32 {
    let (mut lo, mut hi, mut s) = (0.0f32, 1.0f32, 0.5f32);
    for _ in 0..SOLVE_PARAMETER_STEPS {
        s = lo + (hi - lo) * 0.5;
        let error = cubic(times, s) - time;
        if error.abs() <= SOLVE_PARAMETER_TOLERANCE {
            break;
        }
        if error > 0.0 {
            hi = s;
        } else {
            lo = s;
        }
    }
    s
}

/// `Bezier::ValueAt` (0x007CCEF0) evaluates the value curve at the parameter found from the time curve.
fn bezier_value(times: [f32; 4], values: [f32; 4], time: f32) -> f32 {
    cubic(values, solve_parameter(times, time))
}

/// `EC::Cutscene::Curve::ValueAt` (0x007D2440) samples the file's vertices directly.
/// The transition belongs to the start of the segment. Missing controls default to zero.
pub fn value_at(curve: &cutscene::Curve, time: f32) -> f32 {
    let vertices = &curve.vertices;
    let (Some(first), Some(last)) = (vertices.first(), vertices.last()) else {
        return curve.base;
    };
    if time <= first.time {
        return first.value;
    }
    if last.time <= time {
        return last.value;
    }
    let mut k = 0;
    for (next, vertex) in vertices.iter().enumerate().skip(1) {
        if time - AT_VERTEX < vertex.time && vertex.time < time + AT_VERTEX {
            return vertex.value;
        }
        if time < vertex.time {
            k = next - 1;
            break;
        }
    }
    if k + 1 >= vertices.len() {
        return curve.base;
    }
    let (from, to) = (&vertices[k], &vertices[k + 1]);
    let transition = curve.transitions.get(k).copied().unwrap_or_default();
    match transition.kind {
        cutscene::BEZIER => bezier_value(
            [from.time, transition.control1.time, transition.control2.time, to.time],
            [
                from.value,
                transition.control1.value,
                transition.control2.value,
                to.value,
            ],
            time,
        ),
        cutscene::LINEAR => from.value + ((to.value - from.value) * ((time - from.time) / (to.time - from.time))),
        cutscene::STEP => from.value,
        _ => curve.base,
    }
}

/// A curve's slope at a time (`Curve::SlopeAt` 0x007D2760): 0 under two vertices; the time put at the first vertex's
/// where it is not past it, else at the last's where it is not before it (0x007D2783 to 0x007D27EA); the segment that
/// of the first vertex after the first whose time is not before it, the first segment where none is (0x007D27F3 to
/// 0x007D282B); 0 where the segment is no longer than `SLOPE_MIN_SPAN` or its transition (field 0x1504) is a step (2)
/// or unknown. Linear (1): the rise over the span. Bezier (0): dV/ds of the segment's value curve at the s where its
/// time curve reaches the time (`Bezier::DerivativeAt` 0x007CCF90, bisection 0x007CCDF0), divided by the span, not by
/// dT/ds (so true only for evenly spaced controls).
pub fn slope_at(v: &[Vertex], time: f32) -> f32 {
    if v.len() < 2 {
        return 0.0;
    }
    let (first, last) = (v[0].time, v[v.len() - 1].time);
    let t = if first >= time {
        first
    } else if last <= time {
        last
    } else {
        time
    };
    let k = (1..v.len()).find(|&k| t <= v[k].time).map_or(0, |k| k - 1);
    let (a, b) = (&v[k], &v[k + 1]);
    let span = b.time - a.time;
    if span <= SLOPE_MIN_SPAN {
        return 0.0;
    }
    match a.transition {
        1 => (b.value - a.value) / span,
        0 => {
            let s = solve_parameter([a.time, a.control1[0], a.control2[0], b.time], t);
            let dv = a.value * (-3.0 + 6.0 * s - 3.0 * s * s)
                + a.control1[1] * (3.0 - 12.0 * s + 9.0 * s * s)
                + a.control2[1] * (6.0 * s - 9.0 * s * s)
                + b.value * 3.0 * s * s;
            dv / span
        }
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step holds the old pose exactly at the upper bound (0x007D2551).
    #[test]
    fn a_step_curve_changes_only_inside_the_snap_window() {
        let curve = cutscene::Curve {
            vertices: vec![
                cutscene::Vertex { time: 0.0, value: 1.0 },
                cutscene::Vertex {
                    time: 2.0001,
                    value: 9.0,
                },
            ],
            transitions: vec![cutscene::Transition {
                kind: cutscene::STEP,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(value_at(&curve, 2.0), 1.0);
        assert_eq!(value_at(&curve, 2.0_f32.next_up()), 9.0);
    }

    fn slope_vertex(time: f32, value: f32, transition: u8) -> Vertex {
        Vertex {
            time,
            value,
            transition,
            ..Vertex::default()
        }
    }

    /// A Bezier segment from (times[0], values[0]) to (times[3], values[3]), its controls the middle two of each.
    fn slope_bezier(times: [f32; 4], values: [f32; 4]) -> [Vertex; 2] {
        [
            Vertex {
                control1: [times[1], values[1]],
                control2: [times[2], values[2]],
                ..slope_vertex(times[0], values[0], 0)
            },
            slope_vertex(times[3], values[3], 1),
        ]
    }

    /// Curve::SlopeAt (0x007D2760) needs two vertices to form a segment.
    #[test]
    fn slope_is_zero_below_two_vertices() {
        for time in [-1.0, 0.0, 1.0, 5.0] {
            assert_eq!(slope_at(&[], time), 0.0);
            assert_eq!(slope_at(&[slope_vertex(0.0, 5.0, 1)], time), 0.0);
        }
    }

    /// `Curve::GetVertexTime` (0x007D02C0): the vertex at an index answers its own time (field 0x14FA of that element,
    /// 0x007D02D7 to 0x007D02FE), so `SlopeAt` finds its segment and its span from the times in list order: with uneven
    /// spans each segment's slope is its own rise over its own span.
    #[test]
    fn get_vertex_time_0x007d02c0_answers_each_vertex_its_own_time() {
        let v = [
            slope_vertex(0.0, 0.0, 1),
            slope_vertex(1.0, 10.0, 1),
            slope_vertex(5.0, 30.0, 1),
            slope_vertex(7.0, 31.0, 1),
        ];
        assert_eq!(slope_at(&v, 0.5), 10.0);
        assert_eq!(slope_at(&v, 3.0), 5.0);
        assert_eq!(slope_at(&v, 6.0), 0.5);
        // The ends are the first and the last vertex's times: a time outside them is put at them.
        assert_eq!(slope_at(&v, -3.0), 10.0);
        assert_eq!(slope_at(&v, 9.0), 0.5);
    }

    /// `Curve::GetVertexTime` (0x007D02C0): a vertex with no time field answers 0.0 (`FLDZ` at 0x007D02C7, returned by
    /// `ReadFloat` 0x004EBF70 at 0x004EBFAA), so `SlopeAt` takes it as a vertex at time 0.
    #[test]
    fn get_vertex_time_0x007d02c0_of_a_vertex_with_no_time_is_zero() {
        let unset = Vertex {
            value: 2.0,
            transition: 1,
            ..Default::default()
        };
        let v = [unset, slope_vertex(4.0, 10.0, 1)];
        // The span runs from 0 to 4: a rise of 8 over it, and a time before 0 is put at the first vertex.
        assert_eq!(slope_at(&v, 2.0), 2.0);
        assert_eq!(slope_at(&v, -1.0), 2.0);
        // As the later vertex it ends a span running backwards from 4 to 0, which has no slope.
        let v = [slope_vertex(4.0, 10.0, 1), unset];
        assert_eq!(slope_at(&v, 2.0), 0.0);
    }

    /// `Curve::GetVertexValue` (0x007D0310): the vertex at an index answers its own value (field 0x14FB of that
    /// element, 0x007D031E to 0x007D034E), not its time and not a neighbour's, so `SlopeAt` takes each segment's rise
    /// from the values of the two vertices that bound it.
    #[test]
    fn get_vertex_value_0x007d0310_answers_each_vertex_its_own_value() {
        let v = [
            slope_vertex(0.0, 3.0, 1),
            slope_vertex(1.0, 13.0, 1),
            slope_vertex(2.0, 7.0, 1),
            slope_vertex(3.0, 8.0, 1),
        ];
        assert_eq!(slope_at(&v, 0.5), 10.0);
        assert_eq!(slope_at(&v, 1.5), -6.0);
        assert_eq!(slope_at(&v, 2.5), 1.0);
        // The same times with other values give other slopes: the rise is the values', not the times'.
        let flat: Vec<Vertex> = v.iter().map(|x| slope_vertex(x.time, 4.0, 1)).collect();
        for time in [0.5, 1.5, 2.5] {
            assert_eq!(slope_at(&flat, time), 0.0);
        }
    }

    /// `Curve::GetVertexValue` (0x007D0310): a Bezier segment's value curve ends on its two vertices' values, with the
    /// controls between them (`SlopeAt` 0x007D2760): moving the later vertex's value alone changes the slope.
    #[test]
    fn get_vertex_value_0x007d0310_ends_a_bezier_segments_value_curve() {
        // Half way (s = 0.5) dV/ds is 0.75 * (v3 + v2 - v1 - v0), over a span of 3.
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 2.0, 4.0, 6.0]);
        assert_eq!(slope_at(&v, 1.5), 2.0);
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 2.0, 4.0, 12.0]);
        assert_eq!(slope_at(&v, 1.5), 3.5);
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [-8.0, 2.0, 4.0, 6.0]);
        assert_eq!(slope_at(&v, 1.5), 4.0);
    }

    /// `Curve::GetVertexValue` (0x007D0310): a vertex with no value field answers 0.0 (`FLDZ` at 0x007D0317, returned
    /// by `ReadFloat` 0x004EBF70 at 0x004EBFAE), so `SlopeAt` takes it as a vertex of value 0.
    #[test]
    fn get_vertex_value_0x007d0310_of_a_vertex_with_no_value_is_zero() {
        let unset = |time: f32| Vertex {
            time,
            transition: 1,
            ..Default::default()
        };
        // The rise runs from 0 up to 10 over a span of 4.
        let v = [unset(0.0), slope_vertex(4.0, 10.0, 1)];
        assert_eq!(slope_at(&v, 2.0), 2.5);
        // As the later vertex it ends a fall from 8 to 0.
        let v = [slope_vertex(0.0, 8.0, 1), unset(4.0)];
        assert_eq!(slope_at(&v, 2.0), -2.0);
    }

    #[test]
    fn slope_at_takes_a_time_outside_the_span_at_its_end_vertex() {
        let v = [
            slope_vertex(1.0, 0.0, 1),
            slope_vertex(2.0, 2.0, 1),
            slope_vertex(3.0, 8.0, 1),
        ];
        // Before the first vertex: the first segment's slope, not 0; after the last: the last segment's.
        assert_eq!(slope_at(&v, -10.0), 2.0);
        assert_eq!(slope_at(&v, 1.0), 2.0);
        assert_eq!(slope_at(&v, 10.0), 6.0);
        assert_eq!(slope_at(&v, 3.0), 6.0);
    }

    #[test]
    fn slope_at_takes_the_segment_ending_at_a_vertex_time() {
        let v = [
            slope_vertex(0.0, 0.0, 1),
            slope_vertex(1.0, 1.0, 1),
            slope_vertex(2.0, 4.0, 1),
        ];
        assert_eq!(slope_at(&v, 0.5), 1.0);
        // At the middle vertex's own time the segment ending there, not the one starting there.
        assert_eq!(slope_at(&v, 1.0), 1.0);
        assert_eq!(slope_at(&v, 1.5), 3.0);
    }

    #[test]
    fn slope_at_uses_the_first_segment_where_no_vertex_is_found() {
        // A NaN time passes both end tests and is not before any vertex: the index stays 0.
        let v = [
            slope_vertex(0.0, 0.0, 1),
            slope_vertex(1.0, 3.0, 1),
            slope_vertex(2.0, 13.0, 1),
        ];
        assert_eq!(slope_at(&v, f32::NAN), 3.0);
    }

    #[test]
    fn slope_at_is_zero_for_a_segment_no_longer_than_the_minimum_span() {
        let short = [slope_vertex(0.0, 0.0, 1), slope_vertex(1e-6, 1.0, 1)];
        assert_eq!(slope_at(&short, 0.0), 0.0);
        let long = [slope_vertex(0.0, 0.0, 1), slope_vertex(2.0 * 1e-6, 1.0, 1)];
        assert!(slope_at(&long, 0.0) > 0.0);
        // Times running backwards: the time is put at the first vertex's, the first segment's span is negative.
        let backwards = [
            slope_vertex(5.0, 0.0, 1),
            slope_vertex(1.0, 1.0, 1),
            slope_vertex(2.0, 2.0, 1),
        ];
        assert_eq!(slope_at(&backwards, 0.0), 0.0);
    }

    #[test]
    fn slope_at_of_a_linear_segment_is_its_rise_over_its_span() {
        let v = [slope_vertex(1.0, 2.0, 1), slope_vertex(5.0, 10.0, 1)];
        for t in [1.0, 2.0, 4.5, 5.0] {
            assert_eq!(slope_at(&v, t), 2.0, "at {t}");
        }
    }

    #[test]
    fn slope_at_of_a_step_or_unknown_transition_is_zero() {
        for transition in [2, 3, 255] {
            let v = [slope_vertex(0.0, 0.0, transition), slope_vertex(1.0, 5.0, 1)];
            assert_eq!(slope_at(&v, 0.5), 0.0, "transition {transition}");
        }
    }

    #[test]
    fn slope_at_of_a_bezier_is_dv_ds_at_the_solved_parameter_over_the_span() {
        // Time curve s³ (span 1): the time 0.125 is s = 0.5; values at thirds give dV/ds = 1. The slope is that over
        // the span, 1, not over dT/ds (0.75), which would be 4/3.
        let eased = slope_bezier([0.0, 0.0, 0.0, 1.0], [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!((slope_at(&eased, 0.125) - 1.0).abs() < 1e-5);
    }

    /// The parameter Bezier::SolveParameter (0x007CCDF0) found for a segment with these times at `time`, read back
    /// through `slope_at`: with the values 0, 0, 0, 1 the slope is 3s² over the span.
    fn solved_parameter(times: [f32; 4], time: f32) -> f32 {
        let span = times[3] - times[0];
        let slope = slope_at(&slope_bezier(times, [0.0, 0.0, 0.0, 1.0]), time);
        (slope * span / 3.0).sqrt()
    }

    /// Bezier::SolveParameter 0x007CCDF0: the parameter is where the time curve u³T0 + 3u²s·C1 + 3us²·C2 + s³T1 reaches
    /// the time, within the tolerance; only the times move it, the values do not.
    #[test]
    fn solve_parameter_finds_where_the_time_curve_reaches_the_time() {
        // Time curve s³: the time 0.3 is reached at s = 0.3^(1/3).
        let times = [0.0, 0.0, 0.0, 1.0];
        let s = solved_parameter(times, 0.3);
        assert!((s * s * s - 0.3).abs() <= 2.0 * SOLVE_PARAMETER_TOLERANCE, "s = {s}");
        // Doubling the end value doubles the slope exactly: the same s: the search (0x007CCDF0) loads only the time
        // fields +0, +8, +0x10 and +0x18.
        let one = slope_at(&slope_bezier(times, [0.0, 0.0, 0.0, 1.0]), 0.3);
        let two = slope_at(&slope_bezier(times, [0.0, 0.0, 0.0, 2.0]), 0.3);
        assert_eq!(two, 2.0 * one);
        // The control times do move it: time controls at thirds (x = s) put the time 0.3 at s = 0.3.
        let even = solved_parameter([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], 0.3);
        assert!((even - 0.3).abs() < 1e-4, "s = {even}");
    }

    /// 0x007CCE12..0x007CCECE tries the midpoint first and then the lower or upper half.
    #[test]
    fn cubic_slopes_at_the_midpoint_and_both_bisection_halves() {
        // Time is 3s, value is s³ and slope is s².
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
        for (time, slope) in [(0.75, 0.0625), (1.5, 0.25), (2.25, 0.5625)] {
            assert_eq!(slope_at(&v, time), slope, "{time}");
        }
    }

    /// 0x007CCEA8 `FCOMP` with the float at 0x00B23124, `TEST AH,0x41` / `JNP`: the search stops at an offset at or
    /// below 1e-5, the tolerance itself included, and goes on past it.
    #[test]
    fn solve_parameter_stops_at_an_offset_no_more_than_the_tolerance() {
        // Times -1, -1, 1, 1: x(0.5) = 0 exactly. The time -tolerance is off by the tolerance exactly at 0.5.
        let times = [-1.0, -1.0, 1.0, 1.0];
        let v = slope_bezier(times, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(slope_at(&v, -1e-5), 3.0 * 0.25 / 2.0);
        // Twice the tolerance off at 0.5: the search moves on, to a parameter below 0.5.
        let s = solved_parameter(times, -2.0 * 1e-5);
        assert!(s < 0.5, "s = {s}");
    }

    /// Bezier::DerivativeAt 0x007CCF90 calls SolveParameter (0x007CCF9E) and differentiates at its s, not at the time:
    /// on the time curve s³ the time 0.125 is s = 0.5, where values s³ have dV/ds = 0.75 (at s = 0.125 it would be
    /// 0.046875).
    #[test]
    fn derivative_at_differentiates_at_the_solved_parameter_not_the_time() {
        let v = slope_bezier([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(slope_at(&v, 0.125), 0.75);
    }

    /// 0x007CCFAE-0x007CCFFD: dV/ds = V0(-3 + 6s - 3s²) + C1v(3 - 12s + 9s²) + C2v(6s - 9s²) + V1·3s², each value with
    /// its own weight. At s = 0.25 (x = 3s, the time 0.75) the weights are -1.6875, 0.5625, 0.9375, 0.1875, over the
    /// span 3.
    #[test]
    fn derivative_at_weighs_each_value_by_its_own_basis_derivative() {
        let times = [0.0, 1.0, 2.0, 3.0];
        let weights = [-1.6875, 0.5625, 0.9375, 0.1875];
        for (k, weight) in weights.into_iter().enumerate() {
            let mut values = [0.0; 4];
            values[k] = 1.0;
            let slope = slope_at(&slope_bezier(times, values), 0.75);
            assert!((slope - weight / 3.0).abs() < 1e-6, "value {k}: {slope}");
        }
    }

    /// Only the four values (+4, +0xC, +0x14, +0x1C) enter the sum, and the weights add to 0: equal values have no
    /// slope, whatever the times or the time asked for.
    #[test]
    fn derivative_at_of_equal_values_is_zero() {
        for times in [[0.0, 1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.9, 1.0, 2.0]] {
            let v = slope_bezier(times, [2.0; 4]);
            for t in [0.1, 0.5, 0.75, 0.9] {
                assert!(slope_at(&v, t).abs() < 1e-5, "times {times:?} at {t}");
            }
        }
    }

    /// At s = 0 dV/ds is 3(C1v - V0), at s = 1 3(V1 - C2v). The ends are reached to within the search's last halvings:
    /// x = 3s over a span of 3, at its start and end times.
    #[test]
    fn derivative_at_is_the_end_tangents_at_the_segments_ends() {
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [1.0, 2.0, 5.0, 9.0]);
        assert!((slope_at(&v, 0.0) - 3.0 * (2.0 - 1.0) / 3.0).abs() < 1e-3);
        assert!((slope_at(&v, 3.0) - 3.0 * (9.0 - 5.0) / 3.0).abs() < 1e-3);
    }

    /// `CMP DL, 0x14` / `JC` at 0x007CCED0: at most SOLVE_PARAMETER_STEPS midpoints. A time never within the tolerance
    /// of one answers the 20th: 1 - 2^-20 toward the end, 2^-20 toward the start, not the end itself.
    #[test]
    fn solve_parameter_answers_the_last_of_twenty_midpoints() {
        // A span of 2^20 with time controls at a quarter and three quarters: no midpoint is within the tolerance of
        // either end.
        let span = 1_048_576.0;
        let v = slope_bezier([0.0, span / 4.0, 3.0 * span / 4.0, span], [0.0, 0.0, 0.0, 1.0]);
        let last = 1.0 - 1.0 / span;
        assert_eq!(slope_at(&v, span), 3.0 * last * last / span);
        let first = 1.0 / span;
        assert_eq!(slope_at(&v, 0.0), 3.0 * first * first / span);
        // A NaN time is not past the curve: it raises the lower end each step, to the same parameter as the end.
        assert_eq!(slope_at(&v, f32::NAN), 3.0 * last * last / span);
    }
}
