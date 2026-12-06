//! A creature's clip set's rules (issue #392; creature/clipset.rs is the Bevy side): the exe's `WeightTween` of a node and how
//! the weights of the clips played together under the main one, and of the override clips over them, come to Bevy's blend,
//! which weighs by a ratio as the exe's does.

use std::time::Duration;

use crate::math::Quat;

/// A node's weight and where it is going: the exe's `WeightTween` (0x008150F0 starts a node's entry at weight 0, kept in the
/// entry; `SetLinear` 0x00815130 starts from the weight it has and goes to the target at `blend` a second, a straight line
/// whose time is the distance over the rate; `SetImmediate` 0x00815100; `Update` 0x008151F0). The node's play does not
/// reset it (`ModelAnimationTree::PlayNode` 0x00813D70 touches the clip's time only), so a node played again starts at the
/// weight it was left at.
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
    /// Modes 1 (`SetLinear` 0x00815130) and 2 (`SetEased` 0x00815190): from `start` to the target, the share of the way u the
    /// `elapsed` time times `per_second` (`blend / |target - start|`, which both setters store), a straight line, or in mode
    /// 2 (`eased`) the smoothstep `(3 - 2u) u u` of the way (`Update` 0x00815451, the 3.0 at 0x00AF0C38).
    Ramp {
        start: f32,
        elapsed: f32,
        per_second: f32,
        eased: bool,
    },
    /// Mode 3, `SetCurve` 0x00815110: the weight follows a .tbi blend curve, a cubic Bezier of (time, weight) points, and the
    /// incoming clip's is one minus it.
    Curve {
        points: [(f32, f32); 4],
        incoming: bool,
        elapsed: f32,
    },
}

/// The blend code that sets a weight at once (`ModelAnimationTree::SetWeight` 0x00813740): the float -1.0 at 0x00AE2E00,
/// loaded at 0x00813799.
pub const BLEND_IMMEDIATE: f32 = -1.0;

/// The 3.0 of mode 2's smoothstep, the double at 0x00AF0C38 (`Update` 0x00815451).
const SMOOTHSTEP_THREE: f64 = 3.0;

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
    /// `SetImmediate` (the compare at 0x008137A3, the call at 0x008137B8); any other is `SetLinear` with the blend as it is,
    /// a rate in units a second ([`set_linear_rate`](Self::set_linear_rate)).
    pub fn set_weight(&mut self, target: f32, blend: f32) {
        if blend == BLEND_IMMEDIATE {
            self.set_immediate(target);
        } else {
            self.set_linear_rate(target, blend);
        }
    }

    /// `SetLinear` (0x00815130) as the exe has it: a target already reached is `SetImmediate` (the compare at 0x00815139);
    /// else mode 1 from the weight it has, the rate of the way stored as `blend / |target - weight|` (the `FDIV` at
    /// 0x00815184) and `Update` (0x008151F0) taking the share of the way as the elapsed time times it. So `blend` is a rate in
    /// units a second (the fade lasts `|target - weight| / blend`), and a blend of 0 or below never moves the weight
    /// (`Update` lerps only for a share above 0).
    pub fn set_linear_rate(&mut self, target: f32, blend: f32) {
        if self.weight == target {
            self.set_immediate(target);
            return;
        }
        self.ramp(target, blend, false);
    }

    /// Modes 1 and 2 begun from the weight it has (`SetLinear` 0x00815150..0x00815184, `SetEased` 0x008151A4..0x008151DC): the
    /// elapsed time zeroed, the start the weight now, the target kept, and `blend / |target - weight|` the share a second.
    fn ramp(&mut self, target: f32, blend: f32, eased: bool) {
        self.shape = Shape::Ramp {
            start: self.weight,
            elapsed: 0.0,
            per_second: blend / (target - self.weight).abs(),
            eased,
        };
        self.target = target;
    }

    /// `SetLinear` given the time a whole unit of weight takes, as the clip set's callers hold their blends: the rate is one
    /// over it ([`set_linear_rate`](Self::set_linear_rate)); a zero length (blend code -1.0 in the callers, which choose
    /// `SetImmediate` over it: `ModelAnimationTree::SetWeight` 0x00813740) is immediate.
    pub fn set_linear(&mut self, target: f32, blend: Duration) {
        if blend.is_zero() {
            self.set_immediate(target);
            return;
        }
        self.set_linear_rate(target, 1.0 / blend.as_secs_f32());
    }

    /// `SetEased` (0x00815190, through `ModelAnimationTree::SetWeightEased` 0x008137E0, its CALL at 0x0081384B): a target the weight
    /// already has changes nothing (0x008151A0); else mode 2 (0x008151A4) from the weight it has, along the smoothstep `(3 - 2u) u u` (`Update` 0x00815451). The
    /// exe stores `blend / |target - weight|` (0x008151DC) and `Update` takes u as the elapsed time times that, so `blend` is a
    /// rate in units a second (the fade lasts `|diff| / blend`), not a length of time as `set_linear`'s is; a `blend` of 0
    /// stores 0 and the weight never moves: there is no zero-blend shortcut here.
    pub fn set_eased(&mut self, target: f32, blend: f32) {
        if self.weight == target {
            return;
        }
        self.ramp(target, blend, true);
    }

    /// `SetCurve` (0x00815110): the weight follows the blend curve's four (time, weight) points from now; the incoming clip's
    /// is one minus the curve's (`SetWeightCurve` 0x00813860's fade-in byte).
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
                // 0x00815435: a share of 1 or more is the target, at rest; 0x0081542A: one not above 0 leaves the weight (a
                // NaN share goes on, its compares unordered).
                if u >= 1.0 {
                    self.set_immediate(self.target);
                } else if u > 0.0 || u.is_nan() {
                    // 0x00815451: mode 2 replaces u by (3 - 2u) u u, worked in double and stored as a float.
                    let u = if eased {
                        let wide = f64::from(u);
                        (wide * wide * (SMOOTHSTEP_THREE - 2.0 * wide)) as f32
                    } else {
                        u
                    };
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
                let (points, incoming, time) = (*points, *incoming, *elapsed);
                if time > 0.0 {
                    if points[LAST_POINT].0 <= time {
                        // 0x00815254..0x00815284: the curve's end reached, `SetImmediate` of its last weight (one minus it for the
                        // incoming clip), which leaves the mode.
                        self.set_immediate(if incoming {
                            1.0 - points[LAST_POINT].1
                        } else {
                            points[LAST_POINT].1
                        });
                    } else {
                        let y = curve_weight(&points, time, dt); // the search from 0x0081528D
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

    /// Whether it is gone to nothing: at 0 and staying there.
    pub fn is_out(&self) -> bool {
        self.weight <= 0.0 && self.target <= 0.0
    }
}

/// `AnimBase::SetWeight` (0x00A605E0) on a clip's tween: sets it to `weight` over `blend` (the tree's slot 0x48, called at
/// 0x00A60649: `ModelAnimationTree::SetWeight` 0x00813740, here [`WeightTween::set_linear`], whose zero blend is the
/// callers' -1.0, `SetImmediate`). Whether the sounds the clip's events kept are let go (`ReleaseClipAttachments` 0x00A603C0,
/// called at 0x00A60675): only where the weight read back after the set (slot 0x54, 0x00A60658) is not 0 (the jump at
/// 0x00A60665) and the weight asked is 0 (the compare at 0x00A60667, the jump at 0x00A60670). So a clip already out of
/// weight keeps its sounds, and so does one set to 0 at once, whose weight reads back 0.
pub fn set_weight(tween: &mut WeightTween, weight: f32, blend: Duration) -> bool {
    tween.set_linear(weight, blend);
    tween.weight() != 0.0 && weight == 0.0
}

/// `Animation::ModelAnimationTree::SetWeightCurve` (0x00813860): `entry` is the tween of the node's entry that `FindNode`
/// (slot 0x70, 0x00813720) found, or none where the tree has no such node (-1, the JZ at 0x00813877), and then nothing is
/// set and the answer is false. Otherwise the tween takes the curve from now (`SetCurve` 0x00815110, the CALL at
/// 0x008138C3, [`WeightTween::set_curve`]), one minus its weight where `fade_in`, and the answer is true.
///
/// Not ported, for shipped play reaches none of them: an index past the tree's entries, which sets the array's default
/// entry instead (0x008138B2, 0x00C31A1C; the tree builds one entry per node), and a null entry (0x008138A2).
pub fn set_weight_curve(entry: Option<&mut WeightTween>, points: [(f32, f32); 4], fade_in: bool) -> bool {
    let Some(tween) = entry else { return false };
    tween.set_curve(points, fade_in);
    true
}

/// `Animation::ModelAnimationTree::SetWeightEased` (0x008137E0): `entry` is the tween of the node's entry that `FindNode`
/// (slot 0x70, 0x00813720, called at 0x008137F0) found, or none where the tree has no such node (-1, the JZ at 0x008137F7),
/// and then nothing is set and the answer is false. Otherwise the tween eases to `target` at `blend` units a second
/// (`SetEased` 0x00815190, the CALL at 0x0081384B, [`WeightTween::set_eased`]) and the answer is true, even where the
/// weight is already the target and the set changes nothing.
///
/// Not ported, for shipped play reaches none of them: an index past the tree's entries, which sets the array's default
/// entry instead (0x00813832, 0x00C31A1C; the tree builds one entry per node), and a null entry (0x00813822).
pub fn set_weight_eased(entry: Option<&mut WeightTween>, target: f32, blend: f32) -> bool {
    let Some(tween) = entry else { return false };
    tween.set_eased(target, blend);
    true
}

/// The seconds a frame's step must exceed for `Update`'s curve search to run at all: the float at 0x00C12420
/// (`Animation::WeightTween::Update::s_curveSearchThreshold`, bytes 89 88 08 3D, 1/30).
pub const CURVE_SEARCH_THRESHOLD: f32 = f32::from_bits(0x3D08_8889);
/// The index of a blend curve's last point (the +0x18 and +0x1C of its record, 0x00815242 and 0x00815259: four (time, weight) pairs).
const LAST_POINT: usize = 3;

/// A blend curve's weight at `time` seconds, before its last point (`Update` 0x008151F0, mode 3, the search from 0x0081528D):
/// the Bezier's y at the parameter `s` its false-position search finds for the Bezier's x being the time. The bracket starts at
/// s = 0 (the node's +0xC, which `SetCurve` zeroes and nothing writes again) with the x `time - dt` and at s = 1 with
/// the last point's x. The loop's first test (0x008152C8) is on the frame's own step `dt`, then on the miss `time - x(s)`: a frame
/// of no more than [`CURVE_SEARCH_THRESHOLD`] does not search and gives the weight at s = 0, as the exe does.
fn curve_weight(p: &[(f32, f32); 4], time: f32, dt: f32) -> f32 {
    let bezier = |s: f32, k: fn((f32, f32)) -> f32| {
        let m = 1.0 - s;
        m * m * m * k(p[0]) + 3.0 * m * m * s * k(p[1]) + 3.0 * m * s * s * k(p[2]) + s * s * s * k(p[3])
    };
    let (mut lo_s, mut hi_s) = (0.0f32, 1.0f32);
    let (mut lo_x, mut hi_x) = (time - dt, p[LAST_POINT].0);
    let mut miss = dt;
    let mut s = lo_s;
    while miss.abs() > CURVE_SEARCH_THRESHOLD {
        let share = (time - lo_x) / (hi_x - lo_x);
        s = (1.0 - share) * lo_s + hi_s * share;
        let x = bezier(s, |q| q.0);
        miss = time - x;
        if miss > 0.0 {
            lo_s = s;
            lo_x = x;
        } else {
            hi_s = s;
            hi_x = x;
        }
    }
    bezier(s, |q| q.1)
}

/// The least weight a clip is given in Bevy's blend, which weighs by a ratio: a first clip fading in from the 0 of its entry
/// is the whole of the blend, as the exe's is (a lone node's weight divides out of its own total).
pub const MIN_WEIGHT: f32 = 1e-5;

/// The weight the body plays a normal clip at while its entry's own weight is not above 0: far under [`MIN_WEIGHT`] and
/// under any weight a tween holds (the least is the 1e-6 a BlendStart leaves, `clip_end::BLEND_START_WEIGHT`), so the
/// body can tell an entry of no weight from one of little, and still more than 0, which Bevy's blend needs of a clip
/// that is the whole of it.
pub const SILENT_WEIGHT: f32 = 1e-12;

/// The weight the body plays a normal clip at for its entry's weight: the weight, not under [`MIN_WEIGHT`], or
/// [`SILENT_WEIGHT`] for an entry whose weight is not above 0 (a weight that is not a number among them, as the exe's
/// compare takes it).
pub fn normal_weight(weight: f32) -> f32 {
    if weight > 0.0 {
        weight.max(MIN_WEIGHT)
    } else {
        SILENT_WEIGHT
    }
}

/// Whether a clip's marks are raised as its playhead crosses them, by the weight the body plays it at
/// ([`normal_weight`], [`Sampling::layer_weight`]): only while its entry's weight is above 0
/// (`ModelAnimationTree::Entry::FireEvents` 0x00811D10 hands `SweepEvents` 0x00815990 `tween.currentWeight > 0.0f`, and
/// the sweep walks the marks of an entry of no weight without raising them). The clip's end is not a mark: its Done is
/// raised whatever the weight (the sweep's tail).
pub fn marks_raised(played: f32) -> bool {
    played > SILENT_WEIGHT
}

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

/// Which of the sampler's three lists a clip's entry goes to, by the clip's own flags (`ModelAnimationTree::CollectActiveClips`
/// 0x008149D0, the lists `GraphicsStructures::Object` slot 49 0x0054D4B0 clears: normal +0x208, override +0x218, additive
/// +0x228). The flags are the clip's, not its row's (`AnimationManager::IsAdditive` 0x0080FEC0 and `IsOverride` 0x0080FFA0
/// read the same bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sampling {
    /// Neither flag: the normal tree, its weights a ratio (divided by their sum, 0x0054D6C1..0x0054D70E).
    #[default]
    Normal,
    /// AnimationIsOverride (4012, ModelAnimation +0x2C, tested at 0x00814B84): the override list.
    Override,
    /// AnimationIsAdditive (4011, ModelAnimation +0x2D, tested first, at 0x00814B00): the additive list, whatever +0x2C says.
    Additive,
}

impl Sampling {
    /// The list a clip's entry goes to by its flags, AnimationIsAdditive (`additive`) and AnimationIsOverride
    /// (`is_override`) (0x008149D0: +0x2D tested before +0x2C).
    pub fn of(additive: bool, is_override: bool) -> Self {
        if additive {
            Self::Additive
        } else if is_override {
            Self::Override
        } else {
            Self::Normal
        }
    }

    /// The weight a clip of this list is played at for the exe's entry weight `weight` (the entry's +0xC, its tween's
    /// weight unscaled, 0x008149D0), where the override clips are blended as a running mean after the normal layer, which
    /// comes in at [`NORMAL_LAYER_WEIGHT`] (the app's `creature::anim::Layers`): the running mean gives an override clip
    /// played at `w'` the share `w' / (1 + w')`, so the exe's `slerp(normal, override, w)` (the sampler 0x00545020, its step
    /// 0x00811130) wants `w' = w / (1 - w)`, and a weight of 1 or more the override alone ([`override_weight`]). The other
    /// lists take the weight as it is. A clip of no weight is in no list: `CollectActiveClips` adds an additive or override
    /// entry only for a weight above 0 (the compares at 0x00814B15 and 0x00814B99), and a normal one only while its
    /// weight is above 0 (0x00814C43), so a weight of 0 or less is played at 0, and adds nothing to Bevy's blend.
    pub fn layer_weight(self, weight: f32) -> f32 {
        match self {
            Self::Override => override_weight(weight, NORMAL_LAYER_WEIGHT),
            Self::Normal | Self::Additive => weight.max(0.0),
        }
    }
}

/// `Animation::ComposeAdditiveRotation` (0x008111E0): an additive entry's key `quat` put on the pose `dest` at `weight`, its
/// turn from no turn to the key at the weight (`Quaternion::Slerp` 0x004CBC10 from (0, 0, 0, 1), CALL 0x0081120E) on the
/// left of the pose (`Quaternion::Multiply` 0x004CB640 with the slerp's result first and the pose second, CALL 0x0081123D).
/// The sampler's additive pass (`Animation::ApplyAdditiveRotation` 0x00544620) puts each entry on so, in list order.
pub fn compose_additive_rotation(dest: Quat, quat: Quat, weight: f32) -> Quat {
    Quat::IDENTITY.slerp(quat, weight) * dest
}

/// The weight the normal layer's blend comes into the override layer at: the exe's normal tree is a ratio of its weights
/// (divided by their sum, `GraphicsStructures::Object` slot 49 at 0x0054D6C1..0x0054D70E), so it is the whole, 1, whatever
/// its clips' weights.
pub const NORMAL_LAYER_WEIGHT: f32 = 1.0;

#[cfg(test)]
mod tests {
    /// Fixture: a quarter of a one-second fade's time.
    const QUARTER: f32 = 0.25;
    /// Fixture: the smoothstep (3 - 2u) u u at a quarter, (3 - 0.5) / 16.
    const QUARTER_SHAPED: f32 = 0.15625;
    /// Fixture: the tolerance of a float compare.
    const EPSILON: f32 = 1e-6;

    use super::*;

    /// While a playing clip's entry has no weight, the animation shall raise none of the marks its playhead crosses; with
    /// any weight above 0, the 1e-6 a BlendStart leaves a clip at included, it shall raise them, whichever of the three
    /// lists the clip is played in. [ModelAnimationTree::Entry::FireEvents 0x00811D10; ModelAnimation::SweepEvents
    /// 0x00815990]
    #[test]
    fn a_clips_marks_are_raised_only_while_its_entry_has_weight() {
        let trace = crate::animation::clip_end::BLEND_START_WEIGHT;
        assert!(!marks_raised(normal_weight(0.0)));
        assert!(!marks_raised(normal_weight(f32::NAN)));
        assert!(marks_raised(normal_weight(trace)));
        assert!(marks_raised(normal_weight(1.0)));
        for list in [Sampling::Override, Sampling::Additive] {
            assert!(!marks_raised(list.layer_weight(0.0)), "{list:?}");
            assert!(marks_raised(list.layer_weight(trace)), "{list:?}");
        }
    }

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

    /// An eased fade covers the same time as a straight one and leaves the same weight, but along the smoothstep, which
    /// starts slowly (`Update` 0x00815451: (3 - 2u) u u); a curve ends where its last point says, the incoming clip's at
    /// one minus it (`SetEased` 0x00815190, `SetCurve` 0x00815110).
    #[test]
    fn eased_and_curved_fades_end_where_the_straight_one_does() {
        let mut e = WeightTween::at(0.0);
        e.set_eased(1.0, 1.0);
        // A quarter of the way in time, the smoothstep has covered (3 - 0.5) / 16 of the distance.
        assert!((e.update(QUARTER) - QUARTER_SHAPED).abs() < EPSILON);
        assert!((e.update(QUARTER) - 0.5).abs() < EPSILON);
        assert_eq!(e.update(0.6), 1.0);
        e.set_eased(1.0, 1.0);
        assert_eq!(e.weight(), 1.0);
        let pts = [(0.0, 1.0), (0.2, 1.0), (0.4, 0.0), (0.6, 0.0)];
        let (mut out, mut inc) = (WeightTween::at(1.0), WeightTween::at(0.0));
        out.set_curve(pts, false);
        inc.set_curve(pts, true);
        for _ in 0..3 {
            assert!((out.update(0.1) + inc.update(0.1) - 1.0).abs() < 1e-5);
        }
        assert_eq!((out.update(1.0), inc.update(1.0)), (0.0, 1.0));
    }

    /// `SetEased` 0x00815190 stores `blend / |diff|` (0x008151DC): the blend is a rate, so a blend of 2 over a distance of 1 takes
    /// half a second, and a blend of 0 never moves the weight.
    #[test]
    fn set_eased_takes_its_blend_as_a_rate() {
        /// Fixture: a blend of two units a second over a distance of one, which lasts half a second.
        const BLEND: f32 = 2.0;
        /// Fixture: the half second that blend takes.
        const HALF_SECOND: f32 = 0.5;
        /// Fixture: a long wait.
        const LONG_WAIT: f32 = 10.0;
        let mut e = WeightTween::at(0.0);
        e.set_eased(1.0, BLEND);
        assert_eq!(e.update(HALF_SECOND), 1.0);
        let mut still = WeightTween::at(0.0);
        still.set_eased(1.0, 0.0);
        assert_eq!(still.update(LONG_WAIT), 0.0);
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

    /// `ModelAnimationTree::SetWeight` 0x00813740: a blend of -1.0 is `SetImmediate` (0x008137B8): the weight is the target at
    /// once and stays there.
    #[test]
    fn set_weight_at_the_immediate_blend_is_at_once() {
        let mut t = WeightTween::at(0.0);
        t.set_weight(0.7, BLEND_IMMEDIATE);
        assert_eq!(t.weight(), 0.7);
        assert_eq!(t.update(1.0), 0.7);
    }

    /// Any other blend is `SetLinear` (the JP at 0x008137AC): from the weight it has, toward the target over the blend.
    #[test]
    fn set_weight_at_another_blend_is_linear() {
        let mut t = WeightTween::at(0.0);
        t.set_weight(1.0, 1.0);
        assert_eq!(t.weight(), 0.0);
        assert!((t.update(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(t.update(0.5), 1.0);
    }

    /// `SetLinear` 0x00815130 stores `blend / |target - weight|` (the `FDIV` at 0x00815184): `SetWeight`'s blend is a rate in
    /// units a second, not a length of time. A blend of 4 moves the weight 4 a second, so a whole unit in a quarter second and
    /// a tenth of one in a fortieth; a blend of 0.05 takes two seconds over a tenth of a unit.
    #[test]
    fn set_weight_takes_its_blend_as_a_rate() {
        /// Fixture: the movement tree's blend, four units a second.
        const FOUR_A_SECOND: f32 = 4.0;
        /// Fixture: a slow blend, a twentieth of a unit a second.
        const SLOW: f32 = 0.05;
        let mut t = WeightTween::at(0.0);
        t.set_weight(1.0, FOUR_A_SECOND);
        assert!(
            (t.update(0.125) - 0.5).abs() < EPSILON,
            "half way in an eighth of a second"
        );
        assert_eq!(t.update(0.125), 1.0, "the whole way in a quarter");
        let mut slow = WeightTween::at(0.2);
        slow.set_weight(0.1, SLOW);
        assert!((slow.update(1.0) - 0.15).abs() < EPSILON, "half the tenth in a second");
        assert_eq!(slow.update(1.5), 0.1, "the tenth in two, and held");
        let mut still = WeightTween::at(0.0);
        still.set_weight(1.0, 0.0);
        assert_eq!(still.update(10.0), 0.0, "a blend of 0 never moves");
    }

    /// The immediate blend replaces a fade under way: the weight is the target and the old fade does not carry on.
    #[test]
    fn set_weight_at_the_immediate_blend_ends_a_fade_under_way() {
        let mut t = WeightTween::at(0.0);
        t.set_weight(1.0, 1.0);
        t.update(0.25);
        t.set_weight(0.0, BLEND_IMMEDIATE);
        assert_eq!(t.weight(), 0.0);
        assert_eq!(t.update(1.0), 0.0);
        assert!(t.is_out());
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

    /// The override clip's weight against the normal layer's: a running-mean blend gives a clip played at `w'` after a layer
    /// at [`NORMAL_LAYER_WEIGHT`] the share `w' / (NORMAL_LAYER_WEIGHT + w')`, which is the exe's override weight `w` itself
    /// (`slerp(Qn, Qo, Wo)`, the sampler 0x00545020), and all but the whole at a weight of 1 (`Qo` alone). The other lists
    /// play the weight as it is.
    #[test]
    fn an_override_clips_share_of_the_pose_is_its_weight() {
        let share = |w: f32| {
            let played = Sampling::Override.layer_weight(w);
            played / (NORMAL_LAYER_WEIGHT + played)
        };
        for w in [0.0, 0.25, 0.5, 0.9] {
            assert!((share(w) - w).abs() < 1e-5, "{w}: {}", share(w));
        }
        assert!(
            share(1.0) > 0.999 && share(2.0) > 0.999,
            "at 1 or more the override alone"
        );
        assert_eq!(Sampling::Normal.layer_weight(0.25), 0.25);
        assert_eq!(Sampling::Additive.layer_weight(0.25), 0.25);
    }

    /// `CollectActiveClips` (0x008149D0) tests the additive flag (+0x2D, at 0x00814B00) before the override flag (+0x2C, at
    /// 0x00814B84): a clip with both is the additive list's; one with neither the normal tree's.
    #[test]
    fn collect_active_clips_0x008149d0_tests_additive_before_override() {
        assert_eq!(Sampling::of(false, false), Sampling::Normal);
        assert_eq!(Sampling::of(false, true), Sampling::Override);
        assert_eq!(Sampling::of(true, false), Sampling::Additive);
        assert_eq!(Sampling::of(true, true), Sampling::Additive);
    }

    /// `AnimationManager::IsAdditive` (0x0080FEC0) answers the clip's AnimationIsAdditive byte (+0x2D, read at 0x0080FF4A):
    /// a clip with it set is additive, whatever its AnimationIsOverride byte (+0x2C) says.
    #[test]
    fn is_additive_0x0080fec0_a_clip_flagged_additive_is_additive() {
        assert_eq!(Sampling::of(true, false), Sampling::Additive);
        assert_eq!(Sampling::of(true, true), Sampling::Additive);
    }

    /// 0x0080FF4A: the answer is the +0x2D byte alone, so a clip without it is not additive, even when it is flagged
    /// override.
    #[test]
    fn is_additive_0x0080fec0_a_clip_not_flagged_additive_is_not_additive() {
        assert_ne!(Sampling::of(false, false), Sampling::Additive);
        assert_ne!(Sampling::of(false, true), Sampling::Additive);
    }

    /// `AnimationManager::IsOverride` (0x0080FFA0) answers the clip's AnimationIsOverride byte (+0x2C, read at 0x0081002A):
    /// a clip with it set overrides what plays.
    #[test]
    fn is_override_0x0080ffa0_a_clip_flagged_override_overrides() {
        assert_eq!(Sampling::of(false, true), Sampling::Override);
    }

    /// 0x0081002A: the answer is the +0x2C byte alone, so a clip without it does not override, even when it is flagged
    /// additive.
    #[test]
    fn is_override_0x0080ffa0_a_clip_not_flagged_override_does_not_override() {
        assert_ne!(Sampling::of(false, false), Sampling::Override);
        assert_ne!(Sampling::of(true, false), Sampling::Override);
    }

    /// 0x00814B15: an additive clip of weight 0 or less is in no list, so it plays at nothing.
    #[test]
    fn collect_active_clips_0x008149d0_an_additive_clip_of_no_weight_adds_nothing() {
        assert_eq!(Sampling::Additive.layer_weight(0.0), 0.0);
        assert_eq!(Sampling::Additive.layer_weight(-0.5), 0.0);
    }

    /// 0x00814B4B: an additive clip above 0 is recorded at its entry weight as it is.
    #[test]
    fn collect_active_clips_0x008149d0_an_additive_clip_above_zero_is_at_its_weight() {
        assert_eq!(Sampling::Additive.layer_weight(0.25), 0.25);
        assert_eq!(Sampling::Additive.layer_weight(1.0), 1.0);
        assert_eq!(Sampling::Additive.layer_weight(1.5), 1.5);
    }

    /// 0x00814B99: an override clip of weight 0 or less is in no list, so it plays at nothing; above 0 it is added, at the
    /// entry weight (0x00814BCF), which is its share of the pose over the normal layer.
    #[test]
    fn collect_active_clips_0x008149d0_an_override_clip_of_no_weight_adds_nothing() {
        assert_eq!(Sampling::Override.layer_weight(0.0), 0.0);
        assert_eq!(Sampling::Override.layer_weight(-0.5), 0.0);
        let played = Sampling::Override.layer_weight(0.25);
        assert!(played > 0.0);
        let share = played / (NORMAL_LAYER_WEIGHT + played);
        assert!((share - 0.25).abs() < 1e-5, "{share}");
    }

    /// 0x00814C43: a normal clip counts only while its weight is above 0, and is added at its own weight (+0x24 from the
    /// entry's +0xC, 0x00814EE1).
    #[test]
    fn collect_active_clips_0x008149d0_a_normal_clip_is_its_own_weight_above_zero() {
        assert_eq!(Sampling::Normal.layer_weight(0.0), 0.0);
        assert_eq!(Sampling::Normal.layer_weight(-1.0), 0.0);
        assert_eq!(Sampling::Normal.layer_weight(0.4), 0.4);
        assert_eq!(Sampling::Normal.layer_weight(1.0), 1.0);
    }

    /// `WeightTween::WeightTween` (0x008150F0, FLDZ / FSTP to +4 at 0x008150F4): a node's entry starts at weight 0.
    #[test]
    fn weight_tween_0x008150f0_starts_at_weight_zero() {
        assert_eq!(WeightTween::START, 0.0);
        assert_eq!(WeightTween::at(WeightTween::START).weight(), 0.0);
        assert_eq!(WeightTween::default().weight(), 0.0);
    }

    /// 0x008150F7: mode 0, at rest; `Update` moves the weight nowhere however much time is stepped.
    #[test]
    fn weight_tween_0x008150f0_is_at_rest() {
        let mut tween = WeightTween::at(WeightTween::START);
        for dt in [0.0, 0.1, 1.0, 10.0] {
            assert_eq!(tween.update(dt), 0.0, "dt {dt}");
        }
        assert!(tween.is_out());
    }

    /// The new tween is the state `SetImmediate(0)` leaves, and a `SetLinear` (0x00815130) on it runs from 0 to its target at
    /// the blend's rate.
    #[test]
    fn weight_tween_0x008150f0_is_set_immediate_zero_and_set_linear_runs_from_zero() {
        let mut immediate = WeightTween::at(1.0);
        immediate.set_immediate(0.0);
        assert_eq!(WeightTween::at(WeightTween::START), immediate);
        assert_eq!(WeightTween::default(), immediate);
        let mut tween = WeightTween::at(WeightTween::START);
        tween.set_linear_rate(1.0, 2.0);
        assert!((tween.update(0.25) - 0.5).abs() < 1e-6);
        assert!((tween.update(0.25) - 1.0).abs() < 1e-6);
    }

    /// `AnimBase::SetWeight` (0x00A605E0) sets the clip's weight on its tree over the blend (slot 0x48, 0x00A60649): from the
    /// weight it has, a straight line; a zero blend sets it at once.
    #[test]
    fn set_weight_0x00a605e0_sets_the_weight_over_the_blend() {
        let mut tween = WeightTween::at(1.0);
        set_weight(&mut tween, 0.5, Duration::from_secs(1));
        assert_eq!(tween.weight(), 1.0, "the fade starts from the weight it has");
        assert!((tween.update(QUARTER) - 0.75).abs() < EPSILON);
        let mut at_once = WeightTween::at(1.0);
        set_weight(&mut at_once, 0.5, Duration::ZERO);
        assert_eq!(at_once.weight(), 0.5);
    }

    /// A clip set to 0 over a blend while it has weight lets its sounds go (`ReleaseClipAttachments` 0x00A603C0, called at
    /// 0x00A60675), a fade under way too.
    #[test]
    fn set_weight_0x00a605e0_releases_a_clip_set_to_zero_with_weight() {
        let mut tween = WeightTween::at(1.0);
        assert!(set_weight(&mut tween, 0.0, Duration::from_secs(1)));
        tween.update(0.5);
        assert!(
            set_weight(&mut tween, 0.0, Duration::from_secs(1)),
            "half out still has weight"
        );
    }

    /// A clip whose weight reads back 0 after the set keeps its sounds (the jump at 0x00A60665): one already out of weight,
    /// and one set to 0 at once.
    #[test]
    fn set_weight_0x00a605e0_keeps_the_sounds_of_a_weight_read_back_zero() {
        let mut out = WeightTween::at(0.0);
        assert!(!set_weight(&mut out, 0.0, Duration::from_secs(1)));
        let mut at_once = WeightTween::at(1.0);
        assert!(!set_weight(&mut at_once, 0.0, Duration::ZERO));
    }

    /// A clip set to a weight other than 0 keeps its sounds, though its weight reads back not 0 (the compare at 0x00A60667,
    /// the jump at 0x00A60670).
    #[test]
    fn set_weight_0x00a605e0_keeps_the_sounds_of_a_weight_not_zero() {
        let mut down = WeightTween::at(1.0);
        assert!(!set_weight(&mut down, 0.5, Duration::from_secs(1)));
        let mut up = WeightTween::at(0.5);
        assert!(!set_weight(&mut up, 1.0, Duration::from_secs(1)));
    }

    /// 0x0081510A: the weight is the value at once, any value, from any weight.
    #[test]
    fn set_immediate_0x00815100_the_weight_is_the_value_at_once() {
        for (from, to) in [(0.0, 1.0), (1.0, 0.0), (0.3, 0.7), (0.5, 0.5)] {
            let mut t = WeightTween::at(from);
            t.set_immediate(to);
            assert_eq!(t.weight(), to, "{from} -> {to}");
        }
    }

    /// 0x00815104: mode 0, at rest; no time stepped moves the weight.
    #[test]
    fn set_immediate_0x00815100_leaves_the_tween_at_rest() {
        let mut t = WeightTween::at(0.0);
        t.set_immediate(0.6);
        for dt in [0.0, 0.1, 1.0, 10.0] {
            assert_eq!(t.update(dt), 0.6, "dt {dt}");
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

    /// A curve from 0.8 down to 0.2 over a second, its weights evenly spaced.
    const SLOPE: [(f32, f32); 4] = [(0.0, 0.8), (0.3, 0.6), (0.6, 0.4), (1.0, 0.2)];
    /// A first step no longer than the curve search's threshold, which gives the curve's weight at its start.
    const SMALL_STEP: f32 = 0.01;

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

    /// 0x0081511A, 0x0081511D: the curve starts at time 0, and +4 is not written: the weight stays until time is stepped.
    /// A curve set again part way through starts again from its beginning.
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

    /// A fade-out curve: full weight to a quarter of a second, nothing from half a second.
    const FADE: [(f32, f32); 4] = [(0.0, 1.0), (0.25, 1.0), (0.5, 0.0), (1.0, 0.0)];

    /// A tree's nodes, each with its entry's tween, as `FindNode` (0x00813720) searches them.
    fn nodes() -> Vec<(&'static str, WeightTween)> {
        vec![("idle", WeightTween::at(0.4)), ("walk", WeightTween::at(0.6))]
    }

    fn find<'a>(nodes: &'a mut [(&'static str, WeightTween)], name: &str) -> Option<&'a mut WeightTween> {
        nodes.iter_mut().find(|n| n.0 == name).map(|n| &mut n.1)
    }

    /// 0x00813877, 0x008138AC: a node the tree lacks answers false and no tween is touched.
    #[test]
    fn set_weight_curve_0x00813860_a_node_the_tree_lacks_is_false() {
        let mut tree = nodes();
        assert!(!set_weight_curve(find(&mut tree, "run"), FADE, false));
        assert!(!set_weight_curve(find(&mut tree, "run"), FADE, true));
        assert_eq!(tree, nodes());
    }

    /// 0x008138C3, 0x008138C9: a node the tree has is put on the curve, the others left, and the answer is true.
    #[test]
    fn set_weight_curve_0x00813860_a_node_the_tree_has_takes_the_curve() {
        let mut tree = nodes();
        assert!(set_weight_curve(find(&mut tree, "walk"), FADE, false));
        assert_eq!(tree[0], nodes()[0], "the other node is untouched");
        let walk = &mut tree[1].1;
        assert_eq!(walk.update(2.0), 0.0, "the curve's last weight");
        let mut curved = WeightTween::at(0.6);
        curved.set_curve(FADE, false);
        assert_eq!(tree[1].1, {
            curved.update(2.0);
            curved
        });
    }

    /// 0x008138C1 and 0x00815129: the fade-in byte makes the weight one minus the curve's, so the two tweens of a crossfade on
    /// one curve always total 1, and end at the last point's weight and one minus it.
    #[test]
    fn set_weight_curve_0x00813860_fade_in_is_one_minus_the_curve() {
        let (mut out, mut inc) = (WeightTween::at(1.0), WeightTween::at(0.0));
        assert!(set_weight_curve(Some(&mut out), FADE, false));
        assert!(set_weight_curve(Some(&mut inc), FADE, true));
        for _ in 0..8 {
            let total = out.update(0.1) + inc.update(0.1);
            assert!((total - 1.0).abs() < 1e-5, "{total}");
        }
        assert_eq!((out.update(1.0), inc.update(1.0)), (0.0, 1.0));
        assert_eq!((out.update(1.0), inc.update(1.0)), (0.0, 1.0), "held after the end");
    }

    /// 0x0081511A, 0x0081511D, 0x00815120: the curve starts now, at no time gone, whatever the tween did before; its weight
    /// stays until time passes, and a fade under way does not carry on.
    #[test]
    fn set_weight_curve_0x00813860_the_curve_starts_from_now() {
        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(1.0, 1.0);
        assert!((t.update(0.25) - 0.25).abs() < EPSILON);
        assert!(set_weight_curve(Some(&mut t), FADE, false));
        assert_eq!(t.weight(), 0.25, "the weight it had");
        // A first step of no more than the search threshold gives the curve's weight at its start.
        assert_eq!(t.update(0.01), 1.0);
        assert_eq!(t.update(0.01), 1.0, "the line toward 1 at rate 1 is gone");
        let mut eased = WeightTween::at(0.5);
        eased.set_eased(0.0, 1.0);
        eased.update(0.1);
        assert!(set_weight_curve(Some(&mut eased), FADE, true));
        assert_eq!(eased.update(0.01), 0.0, "one minus the start's 1");
        assert_eq!(eased.update(1.0), 1.0, "one minus the end's 0");
    }

    /// 0x008137F7, 0x0081382B: a node the tree lacks answers false and no tween is touched.
    #[test]
    fn set_weight_eased_0x008137e0_a_node_the_tree_lacks_is_false() {
        let mut tree = nodes();
        assert!(!set_weight_eased(find(&mut tree, "run"), 1.0, 1.0));
        assert_eq!(tree, nodes());
    }

    /// 0x0081384B, 0x00813851: a node the tree has takes `SetEased`, the others are left, and the answer is true.
    #[test]
    fn set_weight_eased_0x008137e0_a_node_the_tree_has_is_eased() {
        let mut tree = nodes();
        assert!(set_weight_eased(find(&mut tree, "walk"), 1.0, 2.0));
        assert_eq!(tree[0], nodes()[0], "the other node is untouched");
        let mut eased = WeightTween::at(0.6);
        eased.set_eased(1.0, 2.0);
        assert_eq!(tree[1].1, eased);
    }

    /// 0x00813839..0x00813848: the target is SetEased's first argument and the blend its second: 0.4 units at 2 a second take
    /// 0.2 s, half way in half that, along the smoothstep from the weight it had.
    #[test]
    fn set_weight_eased_0x008137e0_passes_the_target_then_the_blend() {
        let mut t = WeightTween::at(0.6);
        assert!(set_weight_eased(Some(&mut t), 1.0, 2.0));
        assert_eq!(t.weight(), 0.6, "the call does not move the weight");
        assert!((t.update(0.1) - 0.8).abs() < EPSILON, "half the way at half the time");
        assert_eq!(t.update(0.1), 1.0, "the target, reached in |diff| / blend");
        assert_eq!(t.update(1.0), 1.0, "and held");
    }

    /// 0x00813850..0x00813854 with 0x008151A0: a weight already at the target is left as it is, and the answer is still true.
    #[test]
    fn set_weight_eased_0x008137e0_a_target_reached_is_still_true() {
        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(1.0, 1.0);
        assert_eq!(t.update(0.5), 0.5);
        let before = t;
        assert!(set_weight_eased(Some(&mut t), 0.5, 4.0));
        assert_eq!(t, before, "the fade under way goes on");
        assert_eq!(t.update(0.25), 0.75);
    }

    /// 0x00815139, 0x00815146: a target the weight already has is `SetImmediate` of it: at rest there, a fade under way ended.
    #[test]
    fn set_linear_0x00815130_a_target_reached_is_set_immediate() {
        let mut rest = WeightTween::at(0.5);
        rest.set_linear_rate(0.5, 1.0);
        assert_eq!(rest, WeightTween::at(0.5));
        assert_eq!(rest.update(1.0), 0.5);

        let mut t = WeightTween::at(0.0);
        t.set_eased(1.0, 1.0);
        let w = t.update(QUARTER);
        t.set_linear_rate(w, 1.0);
        assert_eq!(t, WeightTween::at(w), "the eased fade is ended");
        assert_eq!(t.update(1.0), w, "and the weight stays");
    }

    /// 0x00815150..0x00815169: any other target is a straight line from the weight it has now, whatever fade was under way.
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

    /// 0x00815184: the rate is `blend / |target - weight|` of the way a second, so the weight moves `blend` units a second and
    /// the fade lasts `|target - weight| / blend`.
    #[test]
    fn set_linear_0x00815130_the_blend_is_units_a_second() {
        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(0.5, 2.0);
        assert!((t.update(0.125) - 0.25).abs() < EPSILON);
        assert_eq!(t.update(0.125), 0.5, "half a unit at 2 a second takes a quarter second");
        let mut down = WeightTween::at(1.0);
        down.set_linear_rate(0.25, 3.0);
        assert!((down.update(0.125) - 0.625).abs() < EPSILON);
        assert_eq!(down.update(0.125), 0.25);
    }

    /// 0x00815156: the elapsed time is zeroed and the start is the weight now, so a call mid-fade runs on at the new blend
    /// from where the old fade got to.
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

    /// `Update` 0x008151F0's `SetImmediate` at a share of 1: the target reached is held exactly, the tween at rest there.
    #[test]
    fn set_linear_0x00815130_the_target_reached_is_held() {
        let mut t = WeightTween::at(0.2);
        t.set_linear_rate(0.7, 1.0);
        assert_eq!(t.update(2.0), 0.7, "no overshoot");
        assert_eq!(t, WeightTween::at(0.7));
        assert_eq!(t.update(5.0), 0.7);
    }

    /// A blend of 0 or below stores a rate of 0 or below; `Update` moves the weight only for a share above 0.
    #[test]
    fn set_linear_0x00815130_a_blend_of_zero_or_below_never_moves() {
        for blend in [0.0, -0.5] {
            let mut t = WeightTween::at(0.3);
            t.set_linear_rate(1.0, blend);
            assert_eq!(t.update(10.0), 0.3, "blend {blend}");
            assert_eq!(t.update(10.0), 0.3, "blend {blend}");
        }
    }

    /// 0x008151A0 to 0x008151E2: a target the weight already has changes nothing, and a fade under way goes on.
    #[test]
    fn set_eased_0x00815190_a_target_reached_changes_nothing() {
        let mut rest = WeightTween::at(0.5);
        rest.set_eased(0.5, 1.0);
        assert_eq!(rest, WeightTween::at(0.5));

        let mut t = WeightTween::at(0.0);
        t.set_linear_rate(1.0, 1.0);
        assert_eq!(t.update(0.5), 0.5);
        let before = t;
        t.set_eased(0.5, 1.0);
        assert_eq!(t, before, "the tween is untouched");
        assert_eq!(t.update(0.25), 0.75, "the line toward 1 goes on");
        assert_eq!(t.update(1.0), 1.0);
    }

    /// 0x008151A4..0x008151BD: another target is mode 2 from the weight now, along the smoothstep, in place of a linear or a
    /// curve fade under way.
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

    /// 0x008151DC: the share a second is `blend / |target - weight|`: the ease lasts `|target - weight| / blend`, half way at
    /// half the time.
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

    /// 0x008151AA: the elapsed time is zeroed and the start is the weight now, so a call mid-ease starts a new ease, slowly,
    /// from where the old one got to.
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

    /// `Update` 0x008151F0's `SetImmediate` at a share of 1: the target is reached exactly and held, the tween at rest there.
    #[test]
    fn set_eased_0x00815190_the_target_reached_is_held() {
        let mut t = WeightTween::at(0.25);
        t.set_eased(0.75, 1.0);
        assert_eq!(t.update(2.0), 0.75, "no overshoot");
        assert_eq!(t, WeightTween::at(0.75));
        assert_eq!(t.update(5.0), 0.75);
    }

    /// A blend of 0 or below stores a share of 0 or below a second: the weight never moves, and there is no immediate set.
    #[test]
    fn set_eased_0x00815190_a_blend_of_zero_or_below_never_moves() {
        for blend in [0.0, BLEND_IMMEDIATE] {
            let mut t = WeightTween::at(0.3);
            t.set_eased(1.0, blend);
            assert_eq!(t.weight(), 0.3, "blend {blend}");
            assert_eq!(t.update(10.0), 0.3, "blend {blend}");
            assert_eq!(t.update(10.0), 0.3, "blend {blend}");
            assert!(t != WeightTween::at(1.0), "blend {blend}: not set at once");
        }
    }

    /// A blend curve that is the line y = x over 0.3 s: its x and y both 0.3 s.
    const LINE: [(f32, f32); 4] = [(0.0, 0.0), (0.1, 0.1), (0.2, 0.2), (0.3, 0.3)];
    /// A blend curve whose time is the smoothstep of s over 0.3 s (x = 0.3 (3 s s - 2 s s s)) and whose weight is 0.3 s, so the
    /// search's answer depends on its bracket.
    const EASED_TIME: [(f32, f32); 4] = [(0.0, 0.0), (0.0, 0.1), (0.3, 0.2), (0.3, 0.3)];
    /// Fixture: the tolerance of a curve's weight.
    const CURVE_EPSILON: f32 = 1e-5;

    /// 0x008151F7: a tween at rest returns its weight, however long the step.
    #[test]
    fn update_0x008151f0_at_rest_the_weight_stays() {
        let mut t = WeightTween::at(0.4);
        assert_eq!(t.update(1.0), 0.4);
        assert_eq!(t.update(100.0), 0.4);
        assert_eq!(t, WeightTween::at(0.4));
    }

    /// 0x0081546D: mode 1 is (1 - u) start + u target, u the elapsed time times the rate.
    #[test]
    fn update_0x008151f0_a_linear_fade_is_the_line_at_the_share_of_time() {
        let mut up = WeightTween::at(0.0);
        up.set_linear_rate(1.0, 1.0);
        assert!((up.update(0.25) - 0.25).abs() < EPSILON);
        let mut down = WeightTween::at(1.0);
        down.set_linear_rate(0.5, 1.0);
        assert!((down.update(0.25) - 0.75).abs() < EPSILON);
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

    /// 0x00815435, 0x00815440: a share of 1 or more is `SetImmediate` of the target, exactly, and held at rest.
    #[test]
    fn update_0x008151f0_a_share_of_one_sets_the_target_at_rest() {
        let mut linear = WeightTween::at(0.0);
        linear.set_linear_rate(1.0, 2.0);
        assert_eq!(linear.update(1.0), 1.0, "no overshoot past the share of 1");
        assert_eq!(linear, WeightTween::at(1.0));
        assert_eq!(linear.update(1.0), 1.0);

        let mut eased = WeightTween::at(0.0);
        eased.set_eased(1.0, 1.0);
        assert_eq!(eased.update(1.0), 1.0, "a share of exactly 1");
        assert_eq!(eased, WeightTween::at(1.0));
    }

    /// 0x0081542A: a share of 0 or below leaves the weight: no time stepped, or a rate of 0 or below.
    #[test]
    fn update_0x008151f0_a_share_of_zero_or_below_leaves_the_weight() {
        let mut t = WeightTween::at(0.25);
        t.set_linear_rate(1.0, 1.0);
        assert_eq!(t.update(0.0), 0.25);
        let mut e = WeightTween::at(0.25);
        e.set_eased(1.0, 1.0);
        assert_eq!(e.update(0.0), 0.25);
        for blend in [0.0, -1.0] {
            let mut l = WeightTween::at(0.25);
            l.set_linear_rate(1.0, blend);
            assert_eq!(l.update(1.0), 0.25, "linear, blend {blend}");
            let mut e = WeightTween::at(0.25);
            e.set_eased(1.0, blend);
            assert_eq!(e.update(1.0), 0.25, "eased, blend {blend}");
        }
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

    /// 0x0081524C, 0x00815259, 0x00815279: from the last point's time on, the weight is that point's, one minus it for the
    /// incoming clip, at rest and held.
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

    /// 0x0081528D on: before its end a curve's weight is y(s) for the s the false-position search finds for x(s) = the time,
    /// its bracket from s = 0 at `time - dt` to s = 1 at the last x, a miss above 0 moving the low end; one minus it incoming.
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

        // 0.05 then 0.1: the bracket's low x is 0.15 - 0.1 = 0.05 (not the curve's 0), so the first parameter tried is s = 0.4 at
        // x = 0.1056, a miss of 0.0444 that moves the low end; the second, s = 0.537037 at x = 0.166636, misses by less than
        // the threshold, and the weight is 0.3 s.
        let mut t = WeightTween::at(0.0);
        t.set_curve(EASED_TIME, false);
        assert!((t.update(0.05) - 0.05).abs() < CURVE_EPSILON);
        let w = t.update(0.1);
        assert!((w - 0.161_111).abs() < CURVE_EPSILON, "{w}");
    }

    /// 0x008152C8 and 0x00C12420: the search runs only for a step above [`CURVE_SEARCH_THRESHOLD`]; one no longer gives the
    /// weight at s = 0, the first point's.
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

    /// The same rotation within rounding, by component (`q` and `-q` alike).
    fn same_turn(a: Quat, b: Quat) -> bool {
        let (a, b) = (a.to_array(), b.to_array());
        let close = |s: f32| a.iter().zip(b).all(|(p, q)| (p - s * q).abs() < 1e-5);
        close(1.0) || close(-1.0)
    }

    /// 0x008111E0 at weight 1: the key goes on the left of the pose (`Multiply` 0x004CB640 with the slerp first), key * pose.
    #[test]
    fn an_additive_key_at_full_weight_turns_the_pose_on_its_left() {
        let pose = Quat::from_rotation_y(0.6);
        let key = Quat::from_rotation_x(0.8);
        let out = compose_additive_rotation(pose, key, 1.0);
        assert!(same_turn(out, key * pose), "{out:?}");
        assert!(!same_turn(out, pose * key), "the order matters for these two");
    }

    /// The weight is how much of the key's turn is added (`Slerp` 0x004CBC10 from the identity): half the angle at 0.5.
    #[test]
    fn an_additive_keys_weight_scales_its_turn() {
        let pose = Quat::from_rotation_y(0.6);
        let out = compose_additive_rotation(pose, Quat::from_rotation_x(0.8), 0.5);
        assert!(same_turn(out, Quat::from_rotation_x(0.4) * pose), "{out:?}");
    }

    /// At no weight the slerp is the identity, and the pose comes back as it was.
    #[test]
    fn an_additive_key_at_no_weight_leaves_the_pose() {
        let pose = Quat::from_rotation_y(0.6);
        let out = compose_additive_rotation(pose, Quat::from_rotation_x(0.8), 0.0);
        assert!(same_turn(out, pose), "{out:?}");
    }

    /// The result is the new pose (written over dest, 0x00811242-0x00811258): a second key goes on the left of the first's
    /// result, as `ApplyAdditiveRotation` (0x00544620) puts its entries on in list order.
    #[test]
    fn additive_keys_composed_in_turn_stack_on_the_left() {
        let pose = Quat::from_rotation_y(0.6);
        let first = Quat::from_rotation_x(0.8);
        let second = Quat::from_rotation_z(0.5);
        let once = compose_additive_rotation(pose, first, 1.0);
        let twice = compose_additive_rotation(once, second, 0.5);
        let expected = Quat::from_rotation_z(0.25) * first * pose;
        assert!(same_turn(twice, expected), "{twice:?} {expected:?}");
        assert!(!same_turn(twice, first * Quat::from_rotation_z(0.25) * pose));
    }
}
