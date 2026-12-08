//! Cubic Bezier `.tbi` blend curve evaluation (`WeightTween::Update` 0x008151F0, mode 3).

/// The seconds a frame's step must exceed for `Update`'s curve search to run at all: the float at 0x00C12420
/// (`Animation::WeightTween::Update::s_curveSearchThreshold`, bytes 89 88 08 3D, 1/30).
pub const CURVE_SEARCH_THRESHOLD: f32 = f32::from_bits(0x3D08_8889);

/// The index of a blend curve's last point (the +0x18 and +0x1C of its record, 0x00815242 and 0x00815259: four (time,
/// weight) pairs).
pub(super) const LAST_POINT: usize = 3;

/// Evaluates one coordinate of a cubic Bezier at parameter `s` from its four control values.
#[inline]
fn bezier_coord(s: f32, c0: f32, c1: f32, c2: f32, c3: f32) -> f32 {
    let m = 1.0 - s;
    m * m * m * c0 + 3.0 * m * m * s * c1 + 3.0 * m * s * s * c2 + s * s * s * c3
}

/// A blend curve's weight at `time` seconds, before its last point (`Update` 0x008151F0, mode 3, the search from
/// 0x0081528D): the Bezier's y at the parameter `s` its false-position search finds for the Bezier's x being the time.
/// The bracket starts at s = 0 (the node's +0xC, which `SetCurve` zeroes and nothing writes again) with the x `time -
/// dt` and at s = 1 with the last point's x. The loop's first test (0x008152C8) is on the frame's own step `dt`, then
/// on the miss `time - x(s)`: a frame of no more than [`CURVE_SEARCH_THRESHOLD`] does not search and gives the weight
/// at s = 0, as the exe does.
pub(super) fn curve_weight(p: &[(f32, f32); 4], time: f32, dt: f32) -> f32 {
    let (mut lo_s, mut hi_s) = (0.0f32, 1.0f32);
    let (mut lo_x, mut hi_x) = (time - dt, p[LAST_POINT].0);
    let mut miss = dt;
    let mut s = lo_s;
    while miss.abs() > CURVE_SEARCH_THRESHOLD {
        let share = (time - lo_x) / (hi_x - lo_x);
        s = (1.0 - share) * lo_s + hi_s * share;
        let x = bezier_coord(s, p[0].0, p[1].0, p[2].0, p[3].0);
        miss = time - x;
        if miss > 0.0 {
            lo_s = s;
            lo_x = x;
        } else {
            hi_s = s;
            hi_x = x;
        }
    }
    bezier_coord(s, p[0].1, p[1].1, p[2].1, p[3].1)
}

#[cfg(test)]
mod tests {
    use super::super::tween::WeightTween;
    use super::*;

    /// Fixture: a quarter of a one-second fade's time.
    const QUARTER: f32 = 0.25;
    /// Fixture: the tolerance of a float compare.
    const EPSILON: f32 = 1e-6;
    /// A curve from 0.8 down to 0.2 over a second, its weights evenly spaced.
    const SLOPE: [(f32, f32); 4] = [(0.0, 0.8), (0.3, 0.6), (0.6, 0.4), (1.0, 0.2)];
    /// A first step no longer than the curve search's threshold, which gives the curve's weight at its start.
    const SMALL_STEP: f32 = 0.01;
    /// A blend curve that is the line y = x over 0.3 s: its x and y both 0.3 s.
    const LINE: [(f32, f32); 4] = [(0.0, 0.0), (0.1, 0.1), (0.2, 0.2), (0.3, 0.3)];
    /// A blend curve whose time is the smoothstep of s over 0.3 s (x = 0.3 (3 s s - 2 s s s)) and whose weight is 0.3
    /// s, so the search's answer depends on its bracket.
    const EASED_TIME: [(f32, f32); 4] = [(0.0, 0.0), (0.0, 0.1), (0.3, 0.2), (0.3, 0.3)];
    /// Fixture: the tolerance of a curve's weight.
    const CURVE_EPSILON: f32 = 1e-5;

    /// 0x00815120, 0x00815126: mode 3 on the curve given; the weight follows its points and holds the last at the end.
    #[test]
    fn set_curve_0x00815110_the_weight_follows_the_curve() {
        let mut t = WeightTween::at(0.0);
        t.set_curve(SLOPE, false);
        assert_eq!(t.update(SMALL_STEP), 0.8, "the first point's weight");
        let mid = t.update(0.4);
        assert!(mid < 0.8 && mid > 0.2, "{mid}");
        assert_eq!(t.update(2.0), 0.2, "the last point's weight");
        assert_eq!(t.update(1.0), 0.2, "held");
    }

    /// 0x00815129: with the fade-in byte the weight is one minus the curve's, from its start to its end.
    #[test]
    fn set_curve_0x00815110_fade_in_is_one_minus_the_curve() {
        let mut t = WeightTween::at(0.0);
        t.set_curve(SLOPE, true);
        assert_eq!(t.update(SMALL_STEP), 1.0 - 0.8);
        let mid = t.update(0.4);
        assert!(mid > 1.0 - 0.8 && mid < 1.0 - 0.2, "{mid}");
        assert_eq!(t.update(2.0), 1.0 - 0.2);
        assert_eq!(t.update(1.0), 1.0 - 0.2, "held");
    }

    /// 0x0081511A, 0x0081511D: the curve starts at time 0, and +4 is not written: the weight stays until time is
    /// stepped. A curve set again part way through starts again from its beginning.
    #[test]
    fn set_curve_0x00815110_starts_now_and_keeps_the_weight_until_stepped() {
        let mut t = WeightTween::at(0.5);
        t.set_curve(SLOPE, false);
        assert_eq!(t.weight(), 0.5);
        assert_eq!(t.update(0.0), 0.5, "no time stepped");
        assert_eq!(t.update(SMALL_STEP), 0.8);
        t.update(0.5);
        assert!(t.weight() < 0.8);
        t.set_curve(SLOPE, false);
        assert_eq!(t.update(SMALL_STEP), 0.8, "the elapsed time was zeroed");
    }

    /// 0x00815120 overwrites the mode: a linear or eased fade under way is replaced by the curve.
    #[test]
    fn set_curve_0x00815110_replaces_a_fade_under_way() {
        let mut linear = WeightTween::at(1.0);
        linear.set_linear_rate(0.0, 1.0);
        linear.update(0.25);
        linear.set_curve(SLOPE, false);
        assert_eq!(linear.update(SMALL_STEP), 0.8);
        assert_eq!(linear.update(2.0), 0.2, "not the linear fade's 0");

        let mut eased = WeightTween::at(1.0);
        eased.set_eased(0.0, 1.0);
        eased.update(0.25);
        eased.set_curve(SLOPE, true);
        assert_eq!(eased.update(SMALL_STEP), 1.0 - 0.8);
        assert_eq!(eased.update(2.0), 1.0 - 0.2, "not the eased fade's 0");
    }

    /// 0x00815239: a curve with no time gone moves nothing.
    #[test]
    fn update_0x008151f0_a_curve_moves_only_after_time() {
        let mut t = WeightTween::at(0.5);
        t.set_curve(SLOPE, false);
        assert_eq!(t.update(0.0), 0.5);
        assert_eq!(t.update(0.0), 0.5);
        assert_eq!(t.update(SMALL_STEP), 0.8, "time gone: the curve's weight");
    }

    /// 0x0081524C, 0x00815259, 0x00815279: from the last point's time on, the weight is that point's, one minus it for
    /// the incoming clip, at rest and held.
    #[test]
    fn update_0x008151f0_a_curve_ended_is_its_last_weight_at_rest() {
        let mut out = WeightTween::at(1.0);
        out.set_curve(SLOPE, false);
        assert_eq!(out.update(1.0), 0.2, "at the last point's time exactly");
        assert_eq!(out, WeightTween::at(0.2));
        assert_eq!(out.update(5.0), 0.2);
        let mut inc = WeightTween::at(0.0);
        inc.set_curve(SLOPE, true);
        assert_eq!(inc.update(2.0), 1.0 - 0.2);
        assert_eq!(inc, WeightTween::at(1.0 - 0.2));
    }

    /// 0x0081528D on: before its end a curve's weight is y(s) for the s the false-position search finds for x(s) = the
    /// time, its bracket from s = 0 at `time - dt` to s = 1 at the last x, a miss above 0 moving the low end; one minus
    /// it incoming.
    #[test]
    fn update_0x008151f0_a_curve_is_searched_by_false_position() {
        let mut line = WeightTween::at(0.0);
        line.set_curve(LINE, false);
        assert!(
            (line.update(0.15) - 0.15).abs() < CURVE_EPSILON,
            "x = 0.15 is s = 0.5, y = 0.15"
        );
        let mut inc = WeightTween::at(0.0);
        inc.set_curve(LINE, true);
        assert!((inc.update(0.15) - 0.85).abs() < CURVE_EPSILON);

        // 0.05 then 0.1: the bracket's low x is 0.15 - 0.1 = 0.05 (not the curve's 0), so the first parameter tried is
        // s = 0.4 at x = 0.1056, a miss of 0.0444 that moves the low end; the second, s = 0.537037 at x = 0.166636,
        // misses by less than the threshold, and the weight is 0.3 s.
        let mut t = WeightTween::at(0.0);
        t.set_curve(EASED_TIME, false);
        assert!((t.update(0.05) - 0.05).abs() < CURVE_EPSILON);
        let w = t.update(0.1);
        assert!((w - 0.161_111).abs() < CURVE_EPSILON, "{w}");
    }

    /// 0x008152C8 and 0x00C12420: the search runs only for a step above [`CURVE_SEARCH_THRESHOLD`]; one no longer gives
    /// the weight at s = 0, the first point's.
    #[test]
    fn update_0x008151f0_a_short_step_does_not_search_the_curve() {
        let mut short = WeightTween::at(0.0);
        short.set_curve(SLOPE, false);
        assert_eq!(short.update(CURVE_SEARCH_THRESHOLD), 0.8, "the first point's weight");
        let mut line = WeightTween::at(0.5);
        line.set_curve(LINE, false);
        assert_eq!(line.update(CURVE_SEARCH_THRESHOLD), 0.0, "y at s = 0, not at x = 1/30");
        let mut long = WeightTween::at(0.5);
        long.set_curve(LINE, false);
        assert!(
            (long.update(0.05) - 0.05).abs() < CURVE_EPSILON,
            "a longer step searches"
        );
    }

    /// 0x00815215: the elapsed time adds up over the steps; the share and the curve's time are from the fade's start.
    #[test]
    fn update_0x008151f0_the_elapsed_time_adds_up() {
        let mut e = WeightTween::at(0.0);
        e.set_eased(1.0, 1.0);
        e.update(QUARTER);
        assert!(
            (e.update(QUARTER) - 0.5).abs() < EPSILON,
            "the smoothstep at a half, not two quarters' shares"
        );
        let mut c = WeightTween::at(0.0);
        c.set_curve(LINE, false);
        assert!((c.update(0.15) - 0.15).abs() < CURVE_EPSILON);
        assert_eq!(c.update(0.15), 0.3, "0.3 s in all: the curve's end");
        assert_eq!(c, WeightTween::at(0.3));
    }

    /// `WeightTween::Update` 0x008151F0, mode 3: a frame of no more than 1/30 s (the float at 0x00C12420, tested at
    /// 0x008152C8 on the frame's own step) does not search the curve and gives its weight at s = 0; a longer one
    /// searches it by false position; past the last point the weight is that point's (one minus it for the incoming
    /// clip) and the tween is done.
    #[test]
    fn weight_tween_update_0x008151f0_curve_search_runs_only_for_a_long_step() {
        // A blend curve that is the straight line y = x over 0.3 s, four (time, weight) points.
        /// Fixture: line.
        const LINE: [(f32, f32); 4] = [(0.0, 0.0), (0.1, 0.1), (0.2, 0.2), (0.3, 0.3)];
        /// Fixture: short step.
        const SHORT_STEP: f32 = 1.0 / 60.0;
        /// Fixture: long step.
        const LONG_STEP: f32 = 0.15;
        /// Fixture: past the end.
        const PAST_THE_END: f32 = 0.4;
        /// Fixture: last weight.
        const LAST_WEIGHT: f32 = 0.3;
        /// Fixture: tolerance.
        const TOLERANCE: f32 = 1e-5;
        let mut short = WeightTween::at(0.0);
        short.set_curve(LINE, false);
        assert_eq!(short.update(SHORT_STEP), 0.0, "a short step: the Bezier's y at s = 0");
        let mut long = WeightTween::at(0.0);
        long.set_curve(LINE, false);
        assert!(
            (long.update(LONG_STEP) - LONG_STEP).abs() < TOLERANCE,
            "a long step: x = 0.15 is s = 0.5, y = 0.15"
        );
        let mut incoming = WeightTween::at(0.0);
        incoming.set_curve(LINE, true);
        assert!(
            (incoming.update(PAST_THE_END) - (1.0 - LAST_WEIGHT)).abs() < TOLERANCE,
            "past the end: one minus the last weight"
        );
        assert!(!incoming.is_out());
    }
}
