//! The exe's `WeightTween` (`0x008150F0`..`0x008151F0`): immediate, linear, eased, and curve weight transitions.

use std::time::Duration;

use super::curve::{LAST_POINT, curve_weight};

/// A node's weight and where it is going: the exe's `WeightTween` (0x008150F0 starts a node's entry at weight 0, kept
/// in the entry; `SetLinear` 0x00815130 starts from the weight it has and goes to the target at `blend` a second, a
/// straight line whose time is the distance over the rate; `SetImmediate` 0x00815100; `Update` 0x008151F0). The node's
/// play does not reset it (`ModelAnimationTree::PlayNode` 0x00813D70 touches the clip's time only), so a node played
/// again starts at the weight it was left at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeightTween {
    weight: f32,
    target: f32,
    shape: Shape,
}

/// How the weight goes (`WeightTween::Update` 0x008151F0's modes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Shape {
    /// Mode 0: at rest.
    #[default]
    Still,
    /// Modes 1 (`SetLinear` 0x00815130) and 2 (`SetEased` 0x00815190): from `start` to the target, the share of the way
    /// u the `elapsed` time times `per_second` (`blend / |target - start|`, which both setters store), a straight line,
    /// or in mode 2 (`eased`) the smoothstep `(3 - 2u) u u` of the way (`Update` 0x00815451, the 3.0 at 0x00AF0C38).
    Ramp {
        start: f32,
        elapsed: f32,
        per_second: f32,
        eased: bool,
    },
    /// Mode 3, `SetCurve` 0x00815110: the weight follows a .tbi blend curve, a cubic Bezier of (time, weight) points,
    /// and the incoming clip's is one minus it.
    Curve {
        points: [(f32, f32); 4],
        incoming: bool,
        elapsed: f32,
    },
}

/// The blend code that sets a weight at once (`ModelAnimationTree::SetWeight` 0x00813740): the float -1.0 at
/// 0x00AE2E00, loaded at 0x00813799.
pub const BLEND_IMMEDIATE: f32 = -1.0;

/// The 3.0 of mode 2's smoothstep, the double at 0x00AF0C38 (`Update` 0x00815451).
const SMOOTHSTEP_THREE: f32 = 3.0;

impl WeightTween {
    /// The weight a node has at its entry's making.
    pub const START: f32 = 0.0;

    pub fn at(weight: f32) -> Self {
        Self {
            weight,
            target: weight,
            shape: Shape::Still,
        }
    }

    /// `SetImmediate`.
    pub fn set_immediate(&mut self, value: f32) {
        *self = Self::at(value);
    }

    /// `ModelAnimationTree::SetWeight` (0x00813740), on the node's entry's tween: a blend of [`BLEND_IMMEDIATE`] is
    /// `SetImmediate` (the compare at 0x008137A3, the call at 0x008137B8); any other is `SetLinear` with the blend as
    /// it is, a rate in units a second ([`set_linear_rate`](Self::set_linear_rate)).
    pub fn set_weight(&mut self, target: f32, blend: f32) {
        if blend == BLEND_IMMEDIATE {
            self.set_immediate(target);
        } else {
            self.set_linear_rate(target, blend);
        }
    }

    /// `SetLinear` (0x00815130) as the exe has it: a target already reached is `SetImmediate` (the compare at
    /// 0x00815139); else mode 1 from the weight it has, the rate of the way stored as `blend / |target - weight|` (the
    /// `FDIV` at 0x00815184) and `Update` (0x008151F0) taking the share of the way as the elapsed time times it. So
    /// `blend` is a rate in units a second (the fade lasts `|target - weight| / blend`), and a blend of 0 or below
    /// never moves the weight (`Update` lerps only for a share above 0).
    pub fn set_linear_rate(&mut self, target: f32, blend: f32) {
        if self.weight == target {
            self.set_immediate(target);
            return;
        }
        self.ramp(target, blend, false);
    }

    /// Modes 1 and 2 begun from the weight it has (`SetLinear` 0x00815150..0x00815184, `SetEased`
    /// 0x008151A4..0x008151DC): the elapsed time zeroed, the start the weight now, the target kept, and `blend /
    /// |target - weight|` the share a second.
    fn ramp(&mut self, target: f32, blend: f32, eased: bool) {
        self.shape = Shape::Ramp {
            start: self.weight,
            elapsed: 0.0,
            per_second: blend / (target - self.weight).abs(),
            eased,
        };
        self.target = target;
    }

    /// `SetLinear` given the time a whole unit of weight takes, as the clip set's callers hold their blends: the rate
    /// is one over it ([`set_linear_rate`](Self::set_linear_rate)); a zero length (blend code -1.0 in the callers,
    /// which choose `SetImmediate` over it: `ModelAnimationTree::SetWeight` 0x00813740) is immediate.
    pub fn set_linear(&mut self, target: f32, blend: Duration) {
        if blend.is_zero() {
            self.set_immediate(target);
            return;
        }
        self.set_linear_rate(target, 1.0 / blend.as_secs_f32());
    }

    /// `SetEased` (0x00815190, through `ModelAnimationTree::SetWeightEased` 0x008137E0, its CALL at 0x0081384B): a
    /// target the weight already has changes nothing (0x008151A0); else mode 2 (0x008151A4) from the weight it has,
    /// along the smoothstep `(3 - 2u) u u` (`Update` 0x00815451). The exe stores `blend / |target - weight|`
    /// (0x008151DC) and `Update` takes u as the elapsed time times that, so `blend` is a rate in units a second (the
    /// fade lasts `|diff| / blend`), not a length of time as `set_linear`'s is; a `blend` of 0 stores 0 and the weight
    /// never moves: there is no zero-blend shortcut here.
    pub fn set_eased(&mut self, target: f32, blend: f32) {
        if self.weight == target {
            return;
        }
        self.ramp(target, blend, true);
    }

    /// `SetCurve` (0x00815110): the weight follows the blend curve's four (time, weight) points from now; the incoming
    /// clip's is one minus the curve's (`SetWeightCurve` 0x00813860's fade-in byte).
    pub fn set_curve(&mut self, points: [(f32, f32); 4], incoming: bool) {
        self.shape = Shape::Curve {
            points,
            incoming,
            elapsed: 0.0,
        };
    }

    /// `Update`: the weight a frame on.
    pub fn update(&mut self, dt: f32) -> f32 {
        match &mut self.shape {
            Shape::Still => {}
            Shape::Ramp {
                start,
                elapsed,
                per_second,
                eased,
            } => {
                *elapsed += dt;
                let (start, u, eased) = (*start, *elapsed * *per_second, *eased);
                // 0x00815435: a share of 1 or more is the target, at rest; 0x0081542A: one not above 0 leaves the
                // weight (a NaN share goes on, its compares unordered).
                if u >= 1.0 {
                    self.set_immediate(self.target);
                } else if u > 0.0 || u.is_nan() {
                    // 0x00815451: mode 2 replaces u by (3 - 2u) u u.
                    let u = if eased { u * u * (SMOOTHSTEP_THREE - 2.0 * u) } else { u };
                    // 0x0081546D: (1 - u) start + u target.
                    self.weight = (1.0 - u) * start + self.target * u;
                }
            }
            Shape::Curve {
                points,
                incoming,
                elapsed,
            } => {
                *elapsed += dt;
                let time = *elapsed;
                if time > 0.0 {
                    let incoming = *incoming;
                    if points[LAST_POINT].0 <= time {
                        // 0x00815254..0x00815284: the curve's end reached, `SetImmediate` of its last weight (one minus
                        // it for the incoming clip), which leaves the mode.
                        let end = points[LAST_POINT].1;
                        self.set_immediate(if incoming { 1.0 - end } else { end });
                    } else {
                        let y = curve_weight(points, time, dt); // the search from 0x0081528D
                        self.weight = if incoming { 1.0 - y } else { y };
                        self.target = self.weight;
                    }
                }
            }
        }
        self.weight
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }

    /// Whether it is gone to nothing: at rest at or below 0.
    pub fn is_out(&self) -> bool {
        matches!(self.shape, Shape::Still) && self.weight <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a quarter of a one-second fade's time.
    const QUARTER: f32 = 0.25;
    /// Fixture: the smoothstep (3 - 2u) u u at a quarter, (3 - 0.5) / 16.
    const QUARTER_SHAPED: f32 = 0.15625;
    /// Fixture: the tolerance of a float compare.
    const EPSILON: f32 = 1e-6;
    /// A curve from 0.8 down to 0.2 over a second, its weights evenly spaced.
    const SLOPE: [(f32, f32); 4] = [(0.0, 0.8), (0.3, 0.6), (0.6, 0.4), (1.0, 0.2)];
    /// A fade-out curve: full weight to a quarter of a second, nothing from half a second.
    const FADE: [(f32, f32); 4] = [(0.0, 1.0), (0.25, 1.0), (0.5, 0.0), (1.0, 0.0)];

    /// SetWeight (0x00813740) treats only -1 as immediate. SetLinear (0x00815130)
    /// takes the other blends as rates in units per second, including a stationary zero.
    #[test]
    fn set_weight_uses_a_rate_except_for_minus_one() {
        for (from, to, blend, initial, dt, midpoint, remaining, end) in [
            (0.0, 0.7, -1.0, 0.7, 0.5, 0.7, 0.5, 0.7),
            (0.0, 1.0, 1.0, 0.0, 0.5, 0.5, 0.5, 1.0),
            (0.0, 1.0, 4.0, 0.0, 0.125, 0.5, 0.125, 1.0),
            (0.2, 0.1, 0.05, 0.2, 1.0, 0.15, 1.5, 0.1),
            (0.0, 1.0, 0.0, 0.0, 5.0, 0.0, 5.0, 0.0),
        ] {
            let mut tween = WeightTween::at(from);
            tween.set_weight(to, blend);
            assert_eq!(tween.weight(), initial, "blend {blend}");
            assert!((tween.update(dt) - midpoint).abs() < EPSILON, "blend {blend}");
            assert_eq!(tween.update(remaining), end, "blend {blend}");
        }
    }

    /// The immediate blend replaces a fade under way: the weight is the target and the old fade does not carry on.
    #[test]
    fn set_weight_at_the_immediate_blend_ends_a_fade_under_way() {
        let mut t = WeightTween::at(0.0);
        t.set_weight(1.0, 1.0);
        t.update(0.25);
        t.set_weight(0.0, -1.0);
        assert_eq!(t.weight(), 0.0);
        assert_eq!(t.update(1.0), 0.0);
        assert!(t.is_out());
    }

    /// A curve tween starting from weight 0 has not run out until the curve finishes and settles at rest.
    #[test]
    fn set_curve_is_not_out_before_its_first_step() {
        let mut t = WeightTween::at(0.0);
        t.set_curve(FADE, false);
        assert!(!t.is_out(), "active curve at initial weight 0 must not report out");
        assert!(t.update(0.1) > 0.0);
        assert!(!t.is_out());
        assert_eq!(t.update(1.0), 0.0);
        assert!(t.is_out());

        let mut incoming = WeightTween::at(0.0);
        incoming.set_curve(FADE, true);
        assert!(!incoming.is_out());
        assert_eq!(incoming.update(1.0), 1.0);
        assert!(!incoming.is_out());
    }

    /// `WeightTween::WeightTween` (0x008150F0, FLDZ / FSTP to +4 at 0x008150F4): a node's entry starts at weight 0, in
    /// mode 0, at rest (0x008150F7): `Update` moves the weight nowhere however much time is stepped. It is the state
    /// `SetImmediate(0)` leaves, and a `SetLinear` (0x00815130) on it runs from 0 to its target at the blend's rate.
    #[test]
    fn weight_tween_0x008150f0_starts_at_rest_at_weight_zero() {
        let mut tween = WeightTween::default();
        for dt in [0.0, 0.1, 1.0, 10.0] {
            assert_eq!(tween.update(dt), 0.0, "dt {dt}");
        }
        assert!(tween.is_out());
        assert_eq!(WeightTween::at(WeightTween::START).weight(), 0.0);
        tween.set_linear_rate(1.0, 2.0);
        assert!((tween.update(0.25) - 0.5).abs() < 1e-6);
        assert!((tween.update(0.25) - 1.0).abs() < 1e-6);
    }

    /// 0x0081510A: the weight is the value at once, any value, from any weight; 0x00815104: mode 0, at rest, so no time
    /// stepped moves it.
    #[test]
    fn set_immediate_0x00815100_the_weight_is_the_value_at_once_and_at_rest() {
        for (from, to) in [(0.0, 1.0), (1.0, 0.0), (0.3, 0.7), (0.5, 0.5), (0.0, 0.6)] {
            let mut t = WeightTween::at(from);
            t.set_immediate(to);
            for dt in [0.0, 0.1, 1.0, 10.0] {
                assert_eq!(t.update(dt), to, "{from} -> {to}, dt {dt}");
            }
        }
    }

    /// 0x00815104 overwrites the mode: a linear, eased or curve fade under way stops where the value puts the weight.
    #[test]
    fn set_immediate_0x00815100_ends_any_fade_under_way() {
        let mut linear = WeightTween::at(0.0);
        linear.set_linear_rate(1.0, 1.0);
        linear.update(0.25);
        linear.set_immediate(0.4);
        assert_eq!(linear.update(1.0), 0.4);

        let mut eased = WeightTween::at(0.0);
        eased.set_eased(1.0, 1.0);
        eased.update(0.25);
        eased.set_immediate(0.4);
        assert_eq!(eased.update(1.0), 0.4);

        let mut curved = WeightTween::at(1.0);
        curved.set_curve(FADE, false);
        curved.update(0.1);
        curved.set_immediate(0.4);
        assert_eq!(curved.update(2.0), 0.4);
    }

    /// A fade begun after `SetImmediate` runs from the value set (`SetLinear` 0x00815130 reads the weight at +4).
    #[test]
    fn set_immediate_0x00815100_a_later_fade_starts_from_the_value() {
        let mut t = WeightTween::at(1.0);
        t.set_immediate(0.0);
        t.set_linear_rate(1.0, 2.0);
        assert!((t.update(0.25) - 0.5).abs() < EPSILON);
        assert_eq!(t.update(0.25), 1.0);
    }

    /// 0x00815139, 0x00815146: a target the weight already has is `SetImmediate` of it: at rest there, a fade under way
    /// ended.
    #[test]
    fn set_linear_0x00815130_a_target_reached_is_set_immediate() {
        let mut rest = WeightTween::at(0.5);
        rest.set_linear_rate(0.5, 1.0);
        assert_eq!(rest.weight(), 0.5);
        assert_eq!(rest.update(1.0), 0.5);

        let mut t = WeightTween::at(0.0);
        t.set_eased(1.0, 1.0);
        let w = t.update(QUARTER);
        t.set_linear_rate(w, 1.0);
        assert_eq!(t.weight(), w, "the eased fade is ended");
        assert_eq!(t.update(1.0), w, "and the weight stays");
    }

    /// 0x00815150..0x00815169: any other target is a straight line from the weight it has now, whatever fade was under
    /// way.
    #[test]
    fn set_linear_0x00815130_another_target_is_a_line_from_the_weight_now() {
        let mut eased = WeightTween::at(0.0);
        eased.set_eased(1.0, 1.0);
        let w = eased.update(QUARTER);
        eased.set_linear_rate(0.0, 1.0);
        assert_eq!(eased.weight(), w, "the weight is not moved by the call");
        assert!(
            (eased.update(0.1) - (w - 0.1)).abs() < EPSILON,
            "a line, not the smoothstep"
        );
        assert_eq!(eased.update(1.0), 0.0);

        let mut curved = WeightTween::at(0.5);
        curved.set_curve(SLOPE, false);
        curved.set_linear_rate(1.0, 1.0);
        assert!((curved.update(0.25) - 0.75).abs() < EPSILON, "the curve is gone");
        assert_eq!(curved.update(1.0), 1.0);
    }

    /// SetLinear (0x00815130) and Update (0x008151F0) move by the requested
    /// number of units each second, in either direction.
    #[test]
    fn linear_fades_advance_by_rate_and_elapsed_time() {
        for (from, to, rate, dt, expected, remaining) in [
            (0.0, 0.5, 2.0, 0.125, 0.25, 0.125),
            (1.0, 0.25, 3.0, 0.125, 0.625, 0.125),
            (0.0, 1.0, 1.0, 0.25, 0.25, 0.75),
            (1.0, 0.5, 1.0, 0.25, 0.75, 0.25),
        ] {
            let mut tween = WeightTween::at(from);
            tween.set_linear_rate(to, rate);
            assert!((tween.update(dt) - expected).abs() < EPSILON, "{from} to {to}");
            assert_eq!(tween.update(remaining), to);
        }
    }

    /// 0x00815156: the elapsed time is zeroed and the start is the weight now, so a call mid-fade runs on at the new
    /// blend from where the old fade got to.
    #[test]
    fn set_linear_0x00815130_starts_now_from_where_a_fade_got_to() {
        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(1.0, 1.0);
        assert!((t.update(0.5) - 0.5).abs() < EPSILON);
        t.set_linear_rate(0.0, 2.0);
        assert!((t.weight() - 0.5).abs() < EPSILON);
        assert!(
            (t.update(0.125) - 0.25).abs() < EPSILON,
            "2 a second from the 0.5 it had"
        );
        assert_eq!(t.update(0.125), 0.0);
    }

    /// 0x008151A0 to 0x008151E2: a target the weight already has changes nothing, and a fade under way goes on.
    #[test]
    fn set_eased_0x00815190_a_target_reached_changes_nothing() {
        let mut rest = WeightTween::at(0.5);
        rest.set_eased(0.5, 1.0);
        assert_eq!(rest.weight(), 0.5);

        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(1.0, 1.0);
        assert_eq!(t.update(0.5), 0.5);
        t.set_eased(0.5, 1.0);
        assert_eq!(t.weight(), 0.5);
        assert_eq!(t.update(0.25), 0.75, "the line toward 1 goes on");
        assert_eq!(t.update(1.0), 1.0);
    }

    /// 0x008151A4..0x008151BD: another target is mode 2 from the weight now, along the smoothstep, in place of a linear
    /// or a curve fade under way.
    #[test]
    fn set_eased_0x00815190_another_target_eases_from_the_weight_now() {
        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(1.0, 1.0);
        assert_eq!(t.update(0.5), 0.5);
        t.set_eased(0.0, 2.0);
        assert_eq!(t.weight(), 0.5, "the weight is not moved by the call");
        // A quarter of the time (the half unit at 2 a second takes a quarter second) covers QUARTER_SHAPED of the way.
        assert!((t.update(0.0625) - (0.5 - 0.5 * QUARTER_SHAPED)).abs() < EPSILON);
        assert_eq!(t.update(1.0), 0.0, "toward 0, not the line's 1");

        let mut curved = WeightTween::at(0.5);
        curved.set_curve(SLOPE, false);
        curved.set_eased(1.0, 1.0);
        assert!(
            (curved.update(0.125) - (0.5 + 0.5 * QUARTER_SHAPED)).abs() < EPSILON,
            "the curve is gone"
        );
        assert_eq!(curved.update(1.0), 1.0);
    }

    /// 0x008151DC: the share a second is `blend / |target - weight|`: the ease lasts `|target - weight| / blend`, half
    /// way at half the time.
    #[test]
    fn set_eased_0x00815190_the_blend_is_units_a_second() {
        let mut t = WeightTween::at(0.0);
        t.set_eased(2.0, 4.0);
        assert!(
            (t.update(0.25) - 1.0).abs() < EPSILON,
            "half the way in half of the half second"
        );
        assert_eq!(t.update(0.25), 2.0, "two units at 4 a second take half a second");
    }

    /// 0x008151AA: the elapsed time is zeroed and the start is the weight now, so a call mid-ease starts a new ease,
    /// slowly, from where the old one got to.
    #[test]
    fn set_eased_0x00815190_starts_now_from_where_a_fade_got_to() {
        let mut t = WeightTween::at(0.0);
        t.set_eased(1.0, 1.0);
        assert!((t.update(0.5) - 0.5).abs() < EPSILON);
        t.set_eased(0.0, 1.0);
        let w = t.update(0.125);
        assert!(
            (w - (0.5 - 0.5 * QUARTER_SHAPED)).abs() < EPSILON,
            "{w}: eased afresh, not the line's 0.375"
        );
        assert_eq!(t.update(0.375), 0.0, "the half unit at 1 a second takes half a second");
    }

    /// 0x00815451: mode 2 shapes u by (3 - 2u) u u: slow at both ends, half way at half the time.
    #[test]
    fn update_0x008151f0_an_eased_fade_is_the_smoothstep() {
        let mut t = WeightTween::at(0.0);
        t.set_eased(1.0, 1.0);
        assert!((t.update(QUARTER) - QUARTER_SHAPED).abs() < EPSILON);
        assert!((t.update(QUARTER) - 0.5).abs() < EPSILON);
        assert!((t.update(QUARTER) - (1.0 - QUARTER_SHAPED)).abs() < EPSILON);
    }

    /// Update (0x008151F0) sets the target exactly at a share of one or more.
    #[test]
    fn finished_fades_hold_the_target_without_overshooting() {
        for (eased, from, to, rate, dt) in [
            (false, 0.2, 0.7, 1.0, 2.0),
            (true, 0.25, 0.75, 1.0, 2.0),
            (false, 0.0, 1.0, 2.0, 1.0),
            (true, 0.0, 1.0, 1.0, 1.0),
        ] {
            let mut tween = WeightTween::at(from);
            if eased {
                tween.set_eased(to, rate);
            } else {
                tween.set_linear_rate(to, rate);
            }
            assert_eq!(tween.update(dt), to);
            assert_eq!(tween.update(1.0), to);
            assert_eq!(tween.update(5.0), to);
        }
    }

    /// Update (0x008151F0, 0x0081542A) leaves both kinds of ramps still at
    /// nonpositive shares. Even -1 is a rate when passed directly to a ramp setter.
    #[test]
    fn nonpositive_shares_leave_the_weight_unchanged() {
        for (start, rate, dt) in [
            (0.25, 1.0, 0.0),
            (0.25, 0.0, 1.0),
            (0.25, -1.0, 1.0),
            (0.3, 0.0, 10.0),
            (0.3, -0.5, 10.0),
            (0.3, -1.0, 10.0),
        ] {
            let mut linear = WeightTween::at(start);
            let mut eased = WeightTween::at(start);
            linear.set_linear_rate(1.0, rate);
            eased.set_eased(1.0, rate);
            for mut tween in [linear, eased] {
                assert_eq!(tween.weight(), start);
                assert_eq!(tween.update(dt), start, "rate {rate}, dt {dt}");
                assert_eq!(tween.update(dt), start, "rate {rate}, dt {dt}");
            }
        }
    }
}
