//! A creature's clip set's rules (issue #392; creature/clipset.rs is the Bevy side): the exe's `WeightTween` of a node and how
//! the weights of the clips played together under the main one, and of the override clips over them, come to Bevy's blend,
//! which weighs by a ratio as the exe's does.

use std::time::Duration;

/// A node's weight and where it is going: the exe's `WeightTween` (0x008150F0 starts a node's entry at weight 0, kept in the
/// entry; `SetLinear` 0x00815130 starts from the weight it has and goes to the target at `blend` a second, a straight line
/// whose time is the distance over the rate; `SetImmediate` 0x00815100; `Update` 0x008151F0). The node's play does not
/// reset it (`ModelAnimationTree::PlayNode` 0x00813D70 touches the clip's time only), so a node played again starts at the
/// weight it was left at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeightTween {
    weight: f32,
    target: f32,
    /// Units a second; zero when the weight is where it is going.
    rate: f32,
}

impl WeightTween {
    /// The weight a node has at its entry's making.
    pub const START: f32 = 0.0;

    pub fn at(weight: f32) -> Self {
        Self {
            weight,
            target: weight,
            rate: 0.0,
        }
    }

    /// `SetImmediate`.
    pub fn set_immediate(&mut self, value: f32) {
        *self = Self::at(value);
    }

    /// `SetLinear`: a target already reached is `SetImmediate`; a zero length (blend code -1.0 in the callers, which choose
    /// `SetImmediate` over it: `ModelAnimationTree::SetWeight` 0x00813740) is immediate too.
    pub fn set_linear(&mut self, target: f32, blend: Duration) {
        if self.weight == target || blend.is_zero() {
            self.set_immediate(target);
            return;
        }
        self.target = target;
        self.rate = 1.0 / blend.as_secs_f32();
    }

    /// `Update`: the weight a frame on.
    pub fn update(&mut self, dt: f32) -> f32 {
        if self.rate > 0.0 {
            let step = self.rate * dt;
            if (self.target - self.weight).abs() <= step {
                self.set_immediate(self.target);
            } else {
                self.weight += step.copysign(self.target - self.weight);
            }
        }
        self.weight
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }

    /// Whether it is gone to nothing: at 0 and staying there.
    pub fn is_out(&self) -> bool {
        self.weight <= 0.0 && self.target <= 0.0
    }
}

/// The least weight a clip is given in Bevy's blend, which weighs by a ratio: a first clip fading in from the 0 of its entry
/// is the whole of the blend, as the exe's is (a lone node's weight divides out of its own total).
pub const MIN_WEIGHT: f32 = 1e-5;

/// The weight of a clip played with the main one: its `share` against the main clip's (`main_share`, where the main clip is
/// among the shares) to total what the main clip's tween (`main_weight`) has. With the main clip not among them, the share
/// is the weight.
pub fn share_weight(share: f32, main_share: Option<f32>, main_weight: f32) -> f32 {
    match main_share {
        Some(ms) => ((share / ms.max(1e-4)).min(1e4) * main_weight).max(MIN_WEIGHT),
        None => share,
    }
}

/// The weight of an override clip asked at `weight` of the whole, against what the base clips `total`: the ratio that makes
/// it that share of the blend.
pub fn override_weight(weight: f32, total: f32) -> f32 {
    let w = weight.clamp(0.0, 0.9999);
    w / (1.0 - w) * total.max(MIN_WEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blend is a straight line both ways over its time, and a weight reached is held.
    #[test]
    fn a_blend_is_linear_over_its_time() {
        let mut t = WeightTween::at(0.0);
        t.set_linear(1.0, Duration::from_secs(1));
        assert!((t.update(0.25) - 0.25).abs() < 1e-6);
        assert!((t.update(0.5) - 0.75).abs() < 1e-6);
        assert_eq!(t.update(0.5), 1.0);
        t.set_linear(0.0, Duration::from_millis(500));
        assert!((t.update(0.25) - 0.5).abs() < 1e-6);
        assert_eq!(t.update(1.0), 0.0);
        assert!(t.is_out());
    }

    /// A tween goes at its rate from where it is: set again from half way, it covers the rest at the new rate.
    #[test]
    fn a_tween_goes_at_its_rate_from_where_it_is() {
        let mut t = WeightTween::at(0.0);
        t.set_linear(1.0, Duration::from_secs(1));
        t.update(0.5);
        t.set_linear(0.0, Duration::from_secs(2));
        assert!((t.update(1.0) - 0.0).abs() < 1e-6);
        // A zero length, or a target reached, is immediate.
        t.set_linear(1.0, Duration::ZERO);
        assert_eq!(t.weight(), 1.0);
        t.set_linear(1.0, Duration::from_secs(1));
        assert_eq!(t.update(0.1), 1.0);
    }

    /// The shares weigh against the main clip's, the overrides against what the base clips total.
    #[test]
    fn shares_and_overrides_are_ratios_of_the_whole() {
        assert_eq!(share_weight(0.5, Some(1.0), 0.8), 0.4);
        assert_eq!(share_weight(0.5, None, 0.8), 0.5);
        assert!((share_weight(1.0, Some(0.0), 1.0) - 1e4).abs() < 1e-1);
        // An override of half the whole equals the base's total.
        assert!((override_weight(0.5, 2.0) - 2.0).abs() < 1e-6);
        assert_eq!(override_weight(0.0, 2.0), 0.0);
    }
}
