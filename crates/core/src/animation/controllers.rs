//! The animation controllers' blend of a channel (`Animation::UpdateFloatController` 0x00544F30,
//! `UpdateRotationController` 0x00545020, the tree's weighted mean 0x00544410): what an object's channel is this frame
//! from the clips playing on it, the normal tree's clips meant by weight, the override list over them and the additive
//! list added after. A visual effect's phase clips are blended so (render/vfx's `advance_effects`).

use crate::animation::clip_set::Sampling;
use crate::math::Quat;
use crate::rendering::emitter::tag;

/// One channel of a clip: the item and the export it drives, and its keys in time's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub item: usize,
    pub parameter: u32,
    pub keys: Vec<(f32, [f32; 4])>,
}

/// The least span between two keys a time is shared over.
const LEAST_KEY_SPAN: f32 = 1e-6;

impl Channel {
    /// The value at a time: linear between the keys, flat past the ends; a rotation's by `Quaternion::Slerp`
    /// (0x004CBC10), which blends them as rotations.
    pub fn sample(&self, t: f32) -> [f32; 4] {
        let keys = &self.keys;
        let Some(first) = keys.first() else { return [0.0; 4] };
        if t <= first.0 || keys.len() == 1 {
            return first.1;
        }
        let at = keys.partition_point(|k| k.0 <= t);
        if at >= keys.len() {
            return keys[keys.len() - 1].1;
        }
        let (a, b) = (keys[at - 1], keys[at]);
        let s = ((t - a.0) / (b.0 - a.0).max(LEAST_KEY_SPAN)).clamp(0.0, 1.0);
        if matches!(self.parameter, tag::ROTATION | tag::GOB_ROTATION) {
            return Quat::from_array(a.1).slerp(Quat::from_array(b.1), s).to_array();
        }
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * s)
    }
}

/// `Animation::AccumulateWeightedFloat` (0x00810E30): the accumulated value at its total weight and a new one at its
/// weight make their weighted mean, (acc W + v w) / (W + w).
fn accumulate_weighted_float(acc: f32, total: f32, v: f32, w: f32) -> f32 {
    (acc * total + v * w) / (total + w)
}

/// `Animation::UpdateFloatController` (0x00544F30), one float: `normal` is the normal tree's blend (0x00544410), and the
/// override and additive lists' entries are (value, weight) of each clip that keys the channel. The override entries of a
/// weight above 0 make their weighted mean `Vo` of total `Wo` (`AccumulateOverrideFloat` 0x005442B0); at `Wo` of 1 or more
/// `Vo` is the value, else the normal blend and `Vo` are meant at 1 - `Wo` and `Wo` (0x00810E30), the normal value alone
/// with no override. Each additive entry of a weight above 0 then adds its value times its weight (`ApplyAdditiveFloat`
/// 0x00544370, `AddScaledFloat` 0x00810E70).
pub fn update_float_controller(
    normal: f32,
    overrides: impl IntoIterator<Item = (f32, f32)>,
    additive: impl IntoIterator<Item = (f32, f32)>,
) -> f32 {
    let (mut over, mut total) = (0.0, 0.0);
    for (v, w) in overrides.into_iter().filter(|&(_, w)| w > 0.0) {
        over = accumulate_weighted_float(over, total, v, w);
        total += w;
    }
    let mut value = if total >= 1.0 {
        over
    } else if total > 0.0 {
        accumulate_weighted_float(normal, 1.0 - total, over, total)
    } else {
        normal
    };
    for (v, w) in additive.into_iter().filter(|&(_, w)| w > 0.0) {
        value += v * w;
    }
    value
}

/// `Animation::AccumulateWeightedRotation` (0x00811130): the accumulated rotation at its total weight and a new one at
/// its weight make their running mean, `slerp(acc, q, w / (W + w))` (`Quaternion::Slerp` 0x004CBC10), and the total
/// becomes `W + w`. The exe takes 1 / (W + w) by `RCPSS` refined by two Newton steps (0x00811167 to 0x0081119F), the
/// processor's estimate; the exact value is used here.
fn accumulate_weighted_rotation(acc: Quat, total: &mut f32, q: Quat, w: f32) -> Quat {
    *total += w;
    acc.slerp(q, w / *total)
}

/// `Animation::UpdateRotationController` (0x00545020), one rotation channel: `normal` is the normal tree's blend
/// (`BlendTreeRotation` 0x00544700), and the override and additive lists' entries are (rotation, weight) of each clip
/// that keys the channel. The override entries of a weight above 0 make their running mean `Qo` of total `Wo` from no
/// turn (`BlendRotations` 0x00544510, `GetNeutralRotation` 0x008112E0); at `Wo` of 1 or more `Qo` is the rotation, else
/// the normal blend and `Qo` are meant at 1 - `Wo` and `Wo` (0x00811130 at 0x00545100, so `slerp(Qn, Qo, Wo)`), the
/// normal blend alone with no override. Each additive entry of a weight above 0 then turns it on its left by its key from
/// no turn by its weight, `slerp(I, q, w) * Q` (`ApplyAdditiveRotation` 0x00544620, `ComposeAdditiveRotation`
/// 0x008111E0).
pub fn update_rotation_controller(
    normal: Quat,
    overrides: impl IntoIterator<Item = (Quat, f32)>,
    additive: impl IntoIterator<Item = (Quat, f32)>,
) -> Quat {
    let (mut over, mut total) = (Quat::IDENTITY, 0.0);
    for (q, w) in overrides.into_iter().filter(|&(_, w)| w > 0.0) {
        over = accumulate_weighted_rotation(over, &mut total, q, w);
    }
    let mut value = if total >= 1.0 {
        over
    } else if total > 0.0 {
        accumulate_weighted_rotation(normal, &mut (1.0 - total), over, total)
    } else {
        normal
    };
    for (q, w) in additive.into_iter().filter(|&(_, w)| w > 0.0) {
        value = Quat::IDENTITY.slerp(q, w) * value;
    }
    value
}

/// A bound channel's value this frame from the active clips (heaviest last), each as its value where it keys the
/// channel, its weight and its list. The normal tree is the normal clips' weighted mean (0x00544410, a rotation's
/// 0x00544700), a clip that does not key the channel counting as its `rest`, as nothing active does. A float channel's
/// lanes are each the float controller's ([`update_float_controller`], 0x00544F30), its override and additive clips over
/// the normal tree's: the vec3 and vec4 controllers (0x00544E20, 0x00545170) are the same steps with each lane meant
/// alone (0x00811030, 0x00810F40). A rotation's is the rotation controller's ([`update_rotation_controller`],
/// 0x00545020) over the normal tree's.
pub fn channel_value(parameter: u32, rest: [f32; 4], active: &[(Option<[f32; 4]>, f32, Sampling)]) -> [f32; 4] {
    let (mut normal, mut total) = (rest, 0.0);
    for &(v, w, _) in active.iter().filter(|a| a.2 == Sampling::Normal) {
        let v = v.unwrap_or(rest);
        normal = if total > 0.0 {
            blend_value(parameter, normal, v, total, w)
        } else {
            v
        };
        total += w;
    }
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        let list = |sampling: Sampling| {
            active
                .iter()
                .filter(move |a| a.2 == sampling)
                .filter_map(|&(v, w, _)| v.map(|v| (Quat::from_array(v), w)))
        };
        return update_rotation_controller(
            Quat::from_array(normal),
            list(Sampling::Override),
            list(Sampling::Additive),
        )
        .to_array();
    }
    let list = |sampling: Sampling, lane: usize| {
        active
            .iter()
            .filter(move |a| a.2 == sampling)
            .filter_map(move |&(v, w, _)| v.map(|v| (v[lane], w)))
    };
    std::array::from_fn(|lane| {
        update_float_controller(
            normal[lane],
            list(Sampling::Override, lane),
            list(Sampling::Additive, lane),
        )
    })
}

/// One step of the tree's weighted mean of a channel (0x00810E30: (acc W + v w) / (W + w); a rotation's by the running
/// slerp, 0x00811130, `Quaternion::Slerp` 0x004CBC10).
pub fn blend_value(parameter: u32, acc: [f32; 4], v: [f32; 4], total: f32, w: f32) -> [f32; 4] {
    let s = w / (total + w);
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        return Quat::from_array(acc).slerp(Quat::from_array(v), s).to_array();
    }
    std::array::from_fn(|i| acc[i] + (v[i] - acc[i]) * s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree's weighted mean: a lone clip is itself whatever its weight; the fade moves between two.
    #[test]
    fn channels_blend_by_weight() {
        let v = blend_value(tag::BIRTH_RATE, [10.0, 0.0, 0.0, 0.0], [0.0; 4], 0.75, 0.25);
        assert!((v[0] - 7.5).abs() < 1e-5);
    }

    /// A rotation's channel is blended as a rotation (`Quaternion::Slerp` 0x004CBC10): halfway from no turn to a quarter
    /// turn about z is an eighth turn about z, a unit quaternion, where the plain mean of the four numbers is not one.
    #[test]
    fn a_rotations_channel_is_slerped() {
        /// How near the exe's slerp, made of its own sine and arc tangent (0x004CB3E0, 0x004CB930), is held to the turn.
        const NEAR: f32 = 1e-2;
        let none = [0.0, 0.0, 0.0, 1.0];
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
        let channel = Channel {
            item: 0,
            parameter: tag::ROTATION,
            keys: vec![(0.0, none), (1.0, quarter)],
        };
        let half = channel.sample(0.5);
        let eighth = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4).to_array();
        for i in 0..4 {
            assert!((half[i] - eighth[i]).abs() < NEAR, "{half:?} against {eighth:?}");
        }
        let blended = blend_value(tag::GOB_ROTATION, none, quarter, 1.0, 1.0);
        for i in 0..4 {
            assert!((blended[i] - eighth[i]).abs() < NEAR, "{blended:?}");
        }
    }

    /// A channel is flat before its first key and after its last, and linear between two.
    #[test]
    fn a_channel_is_linear_between_its_keys_and_flat_past_them() {
        let channel = Channel {
            item: 0,
            parameter: tag::BIRTH_RATE,
            keys: vec![(1.0, [2.0, 0.0, 0.0, 0.0]), (3.0, [6.0, 0.0, 0.0, 0.0])],
        };
        assert_eq!(channel.sample(0.0)[0], 2.0);
        assert_eq!(channel.sample(2.0)[0], 4.0);
        assert_eq!(channel.sample(9.0)[0], 6.0);
    }

    /// How near two blended floats must be: the exe's mean is x87 arithmetic, the port's f32.
    const MEAN_NEAR: f32 = 1e-5;

    /// AccumulateWeightedFloat (0x00810E30): the accumulated value at its total weight and the new one at its weight give
    /// (accum W + v w) / (W + w).
    #[test]
    fn accumulate_weighted_float_0x00810e30_gives_the_weighted_mean() {
        let v = blend_value(tag::BIRTH_RATE, [2.0, 0.0, 0.0, 0.0], [8.0, 0.0, 0.0, 0.0], 1.0, 2.0);
        assert!((v[0] - (2.0 * 1.0 + 8.0 * 2.0) / 3.0).abs() < MEAN_NEAR, "{v:?}");
        let v = blend_value(tag::BIRTH_RATE, [-4.0, 0.0, 0.0, 0.0], [6.0, 0.0, 0.0, 0.0], 3.0, 2.0);
        assert!((v[0] - 0.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// AccumulateWeightedFloat (0x00810E30): equal weights blend to the midpoint; a weight three times the total so far
    /// lands three quarters of the way.
    #[test]
    fn accumulate_weighted_float_0x00810e30_moves_by_the_weights_share() {
        let half = blend_value(tag::BIRTH_RATE, [2.0, 0.0, 0.0, 0.0], [6.0, 0.0, 0.0, 0.0], 0.5, 0.5);
        assert!((half[0] - 4.0).abs() < MEAN_NEAR, "{half:?}");
        let most = blend_value(tag::BIRTH_RATE, [0.0, 0.0, 0.0, 0.0], [8.0, 0.0, 0.0, 0.0], 1.0, 3.0);
        assert!((most[0] - 6.0).abs() < MEAN_NEAR, "{most:?}");
    }

    /// AccumulateWeightedFloat (0x00810E30) grows the total by the weight (0x00810E52): blended in turn, the running total
    /// added each time, values give the weighted mean of them all, in any order.
    #[test]
    fn accumulate_weighted_float_0x00810e30_in_turn_gives_the_mean_of_them_all() {
        let blend_all = |values: &[(f32, f32)]| {
            let (mut acc, mut total) = ([0.0; 4], 0.0);
            for &(v, w) in values {
                acc = blend_value(tag::BIRTH_RATE, acc, [v, 0.0, 0.0, 0.0], total, w);
                total += w;
            }
            acc[0]
        };
        let values = [(1.0, 1.0), (4.0, 2.0), (10.0, 0.5)];
        let mean = (1.0 * 1.0 + 4.0 * 2.0 + 10.0 * 0.5) / 3.5;
        assert!((blend_all(&values) - mean).abs() < MEAN_NEAR);
        let reversed = [values[2], values[1], values[0]];
        assert!((blend_all(&reversed) - mean).abs() < MEAN_NEAR);
    }

    /// AccumulateWeightedFloat (0x00810E30) blends one float: each lane of a channel is its own call, so the lanes do not
    /// mix.
    #[test]
    fn accumulate_weighted_float_0x00810e30_blends_each_lane_alone() {
        let v = blend_value(tag::BIRTH_RATE, [0.0, 10.0, -2.0, 1.0], [4.0, 10.0, 2.0, 0.0], 1.0, 1.0);
        let want = [2.0, 10.0, 0.0, 0.5];
        for i in 0..4 {
            assert!((v[i] - want[i]).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// AccumulateWeightedFloat (0x00810E30) with no weight yet (W = 0): accum 0 + v w over w, the new value whatever the
    /// accumulated one held.
    #[test]
    fn accumulate_weighted_float_0x00810e30_with_no_weight_yet_gives_the_value() {
        let v = blend_value(
            tag::BIRTH_RATE,
            [100.0, -7.0, 3.0, 0.0],
            [5.0, 1.0, 2.0, 3.0],
            0.0,
            0.25,
        );
        let want = [5.0, 1.0, 2.0, 3.0];
        for i in 0..4 {
            assert!((v[i] - want[i]).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// No entries for either list: `update_float_controller` lane by lane over nothing.
    fn none() -> std::iter::Empty<(f32, f32)> {
        std::iter::empty()
    }

    /// A float channel's value in its first lane, the other lanes 0.
    fn lane(v: f32) -> Option<[f32; 4]> {
        Some([v, 0.0, 0.0, 0.0])
    }

    /// `UpdateFloatController` (0x00544F30) with no override and no additive entry is the normal tree's blend (0x00544410).
    #[test]
    fn update_float_controller_0x00544f30_without_overrides_is_the_normal_blend() {
        assert_eq!(update_float_controller(3.5, none(), none()), 3.5);
        let active = [(lane(2.0), 1.0, Sampling::Normal), (lane(6.0), 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [9.0; 4], &active);
        assert!((v[0] - 4.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// The override entries above 0 make their weighted mean (0x005442B0 through 0x00810E30); one at 0 or below, or NaN,
    /// is skipped (0x00544303-0x0054430E).
    #[test]
    fn update_float_controller_0x00544f30_means_the_override_entries_above_0() {
        let v = update_float_controller(0.0, [(2.0, 1.0), (8.0, 2.0)], none());
        assert!((v - 6.0).abs() < MEAN_NEAR, "{v}");
        let skipped = [(2.0, 1.0), (100.0, 0.0), (-50.0, -1.0), (7.0, f32::NAN), (8.0, 2.0)];
        let v = update_float_controller(0.0, skipped, none());
        assert!((v - 6.0).abs() < MEAN_NEAR, "{v}");
    }

    /// At an override total of 1 or more the override mean is the value, the normal blend left out (0x00544F99).
    #[test]
    fn update_float_controller_0x00544f30_at_override_weight_1_or_more_is_the_override_alone() {
        assert_eq!(update_float_controller(10.0, [(4.0, 1.0)], none()), 4.0);
        let v = update_float_controller(10.0, [(2.0, 0.75), (6.0, 0.75)], none());
        assert!((v - 4.0).abs() < MEAN_NEAR, "{v}");
    }

    /// Below 1 the normal blend and the override mean are meant at 1 - Wo and Wo (0x00544FC4-0x00544FE3).
    #[test]
    fn update_float_controller_0x00544f30_below_1_blends_the_override_by_its_weight() {
        let v = update_float_controller(10.0, [(2.0, 0.25)], none());
        assert!((v - 8.0).abs() < MEAN_NEAR, "{v}");
        let v = update_float_controller(10.0, [(0.0, 0.25), (4.0, 0.25)], none());
        assert!((v - 6.0).abs() < MEAN_NEAR, "{v}");
    }

    /// Each additive entry above 0 adds its value times its weight (0x00544370, 0x00810E70), after the override, on
    /// whichever value that gave; one at 0 or below adds nothing.
    #[test]
    fn update_float_controller_0x00544f30_adds_the_additive_entries_after() {
        let v = update_float_controller(10.0, none(), [(4.0, 0.5), (1.0, 2.0), (100.0, 0.0), (100.0, -1.0)]);
        assert!((v - 14.0).abs() < MEAN_NEAR, "{v}");
        let v = update_float_controller(10.0, [(4.0, 1.0)], [(2.0, 0.5)]);
        assert!((v - 5.0).abs() < MEAN_NEAR, "on the override's value: {v}");
        let v = update_float_controller(10.0, [(2.0, 0.25)], [(2.0, 0.5)]);
        assert!((v - 9.0).abs() < MEAN_NEAR, "on the blend's value: {v}");
    }

    /// An override or additive clip that does not key the channel adds nothing (0x0054431A, 0x005443C3), where a normal
    /// clip that does not key it counts as the channel's rest (0x00544410).
    #[test]
    fn a_channel_unkeyed_by_an_override_or_additive_clip_is_the_normal_blend() {
        let rest = [10.0, 0.0, 0.0, 0.0];
        let active = [
            (lane(2.0), 1.0, Sampling::Normal),
            (None, 1.0, Sampling::Override),
            (None, 1.0, Sampling::Additive),
        ];
        assert_eq!(channel_value(tag::BIRTH_RATE, rest, &active)[0], 2.0);
        let unkeyed_normal = [(lane(2.0), 1.0, Sampling::Normal), (None, 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, rest, &unkeyed_normal);
        assert!((v[0] - 6.0).abs() < MEAN_NEAR, "the rest counted: {v:?}");
    }

    /// Through `channel_value`: the override clip is not in the normal tree's mean but over it, and the additive clip is
    /// added after; each lane alone (0x00810E30 is one float), the lanes not mixing.
    #[test]
    fn a_channels_lanes_each_take_the_float_controllers_rule() {
        let active = [
            (Some([10.0, 20.0, 0.0, 0.0]), 1.0, Sampling::Normal),
            (Some([2.0, 4.0, 0.0, 0.0]), 0.25, Sampling::Override),
            (Some([2.0, -4.0, 1.0, 0.0]), 0.5, Sampling::Additive),
        ];
        let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
        let want = [9.0, 14.0, 0.5, 0.0];
        for i in 0..4 {
            assert!((v[i] - want[i]).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// BlendTreeFloat (0x00544410) with no node: the output is the channel's rest, stored before the loop
    /// (0x0054441A-0x00544422, the loop skipped at 0x0054442C).
    #[test]
    fn blend_tree_float_0x00544410_with_no_clip_is_the_rest() {
        let rest = [7.0, 1.0, 2.0, 3.0];
        assert_eq!(channel_value(tag::BIRTH_RATE, rest, &[]), rest);
    }

    /// 0x0054445B-0x00544470: a leaf whose track has no keys takes the rest (*this), so a lone normal clip that does not
    /// key the channel leaves it at its rest.
    #[test]
    fn blend_tree_float_0x00544410_an_unkeyed_leaf_is_the_rest() {
        let rest = [7.0, 0.0, 0.0, 0.0];
        let active = [(None, 1.0, Sampling::Normal)];
        assert_eq!(channel_value(tag::BIRTH_RATE, rest, &active)[0], 7.0);
    }

    /// 0x00544469: a keyed leaf is its track sampled at the clip's time (SampleFloatTrack 0x00811330, linear between the
    /// two keys about the time), and a lone clip's leaf is the channel's value.
    #[test]
    fn blend_tree_float_0x00544410_a_keyed_leaf_is_its_sample() {
        let channel = Channel {
            item: 0,
            parameter: tag::BIRTH_RATE,
            keys: vec![(0.0, [0.0; 4]), (1.0, [4.0, 0.0, 0.0, 0.0])],
        };
        let sampled = channel.sample(0.5);
        assert!((sampled[0] - 2.0).abs() < MEAN_NEAR, "{sampled:?}");
        let active = [(Some(sampled), 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [9.0; 4], &active);
        assert!((v[0] - 2.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// 0x0054447D-0x005444C2: the root starts from its first child's value and weight and folds in each further child by
    /// AccumulateWeightedFloat (0x00810E30), (acc W + v w) / (W + w): the weighted mean, whichever order the clips come.
    #[test]
    fn blend_tree_float_0x00544410_the_root_is_the_weighted_mean_of_its_clips() {
        let a = (lane(2.0), 1.0, Sampling::Normal);
        let b = (lane(10.0), 3.0, Sampling::Normal);
        for active in [[a, b], [b, a]] {
            let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
            assert!((v[0] - 8.0).abs() < MEAN_NEAR, "{v:?}");
        }
    }

    /// 0x00544491 with 0x00810E30: a first child of weight 0 starts the total at 0, so the next child's value replaces it
    /// outright.
    #[test]
    fn blend_tree_float_0x00544410_a_first_clip_of_no_weight_drops_out() {
        let active = [(lane(2.0), 0.0, Sampling::Normal), (lane(10.0), 0.5, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
        assert!((v[0] - 10.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// 0x005444EC-0x005444FA: the output is the last node, the root over every clip, so the channel is the mean of three
    /// clips (a keyed, an unkeyed one at the rest), not the first leaf alone.
    #[test]
    fn blend_tree_float_0x00544410_the_output_is_the_root_over_every_clip() {
        let active = [
            (lane(3.0), 1.0, Sampling::Normal),
            (None, 1.0, Sampling::Normal),
            (lane(9.0), 1.0, Sampling::Normal),
        ];
        let v = channel_value(tag::BIRTH_RATE, [6.0, 0.0, 0.0, 0.0], &active);
        assert!((v[0] - 6.0).abs() < MEAN_NEAR, "{v:?}");
        let active = [(lane(3.0), 1.0, Sampling::Normal), (lane(9.0), 1.0, Sampling::Normal)];
        let v = channel_value(tag::BIRTH_RATE, [0.0; 4], &active);
        assert!((v[0] - 6.0).abs() < MEAN_NEAR, "{v:?}");
    }

    /// How near the exe's slerp, made of its own sine and arc tangent (0x004CB3E0, 0x004CB930), is held to the turn.
    const TURN_NEAR: f32 = 1e-2;

    /// A turn of `angle` radians about z: turns about one axis slerp as their angles mix.
    fn turn(angle: f32) -> Quat {
        Quat::from_rotation_z(angle)
    }

    /// No entries for either list of the rotation controller.
    fn no_turns() -> std::iter::Empty<(Quat, f32)> {
        std::iter::empty()
    }

    /// Whether two rotations are the same turn, a quaternion and its negation being one.
    fn same_turn(a: Quat, b: Quat) -> bool {
        let (a, b) = (a.to_array(), b.to_array());
        let near = |sign: f32| (0..4).all(|i| (a[i] - sign * b[i]).abs() < TURN_NEAR);
        near(1.0) || near(-1.0)
    }

    /// `UpdateRotationController` (0x00545020) with no override and no additive entry is the normal tree's blend
    /// (0x00544700 at 0x005450CB, the override total not above 0 at 0x005450DF), as it is.
    #[test]
    fn update_rotation_controller_0x00545020_without_overrides_is_the_normal_blend() {
        assert_eq!(update_rotation_controller(turn(0.6), no_turns(), no_turns()), turn(0.6));
        let active = [(Some(turn(0.6).to_array()), 0.5, Sampling::Normal)];
        let v = channel_value(tag::ROTATION, turn(2.0).to_array(), &active);
        assert_eq!(v, turn(0.6).to_array());
    }

    /// The normal tree's blend (`BlendTreeRotation` 0x00544700) is the normal clips' running weighted mean; with no normal
    /// clip, or one that does not key the channel, it is the channel's rest (0x00544700 copies `this` into its output
    /// first, and a leaf with no track takes it, 0x005447AF).
    #[test]
    fn the_normal_trees_rotation_is_the_normal_clips_mean_or_the_rest() {
        let rest = turn(0.3).to_array();
        assert_eq!(channel_value(tag::ROTATION, rest, &[]), rest);
        assert_eq!(
            channel_value(tag::ROTATION, rest, &[(None, 1.0, Sampling::Normal)]),
            rest
        );
        let active = [
            (Some(turn(0.2).to_array()), 1.0, Sampling::Normal),
            (Some(turn(1.0).to_array()), 3.0, Sampling::Normal),
        ];
        let v = Quat::from_array(channel_value(tag::GOB_ROTATION, rest, &active));
        assert!(same_turn(v, turn(0.8)), "{v:?}");
    }

    /// The override entries above 0 make a running weighted mean from no turn (`BlendRotations` 0x00544510 through
    /// 0x00811130: slerp(acc, q, w / (W + w))), the first entry replacing the no turn outright; one at 0 or below is skipped.
    #[test]
    fn update_rotation_controller_0x00545020_means_the_override_entries_above_0() {
        let v = update_rotation_controller(turn(2.0), [(turn(0.4), 1.0), (turn(1.0), 2.0)], no_turns());
        assert!(same_turn(v, turn(0.8)), "{v:?}");
        let skipped = [(turn(0.4), 1.0), (turn(2.5), 0.0), (turn(-2.0), -1.0), (turn(1.0), 2.0)];
        let v = update_rotation_controller(turn(2.0), skipped, no_turns());
        assert!(same_turn(v, turn(0.8)), "{v:?}");
    }

    /// At an override total of 1 or more the override mean is the rotation, the normal blend left out (0x005450AB to
    /// 0x005450B6, the jump to 0x00545107).
    #[test]
    fn update_rotation_controller_0x00545020_at_override_weight_1_or_more_is_the_override_alone() {
        let v = update_rotation_controller(turn(2.0), [(turn(0.4), 1.0)], no_turns());
        assert!(same_turn(v, turn(0.4)), "{v:?}");
        let v = update_rotation_controller(turn(2.0), [(turn(0.2), 0.75), (turn(0.6), 0.75)], no_turns());
        assert!(same_turn(v, turn(0.4)), "{v:?}");
    }

    /// Below 1 the normal blend and the override mean are meant at 1 - Wo and Wo (0x005450E1 to 0x00545100, 0x00811130
    /// with a total of 1 - Wo): slerp(Qn, Qo, Wo).
    #[test]
    fn update_rotation_controller_0x00545020_below_1_slerps_the_override_by_its_weight() {
        let v = update_rotation_controller(turn(1.0), [(turn(0.2), 0.25)], no_turns());
        assert!(same_turn(v, turn(0.8)), "{v:?}");
        let v = update_rotation_controller(turn(1.0), [(turn(0.0), 0.25), (turn(0.4), 0.25)], no_turns());
        assert!(same_turn(v, turn(0.6)), "{v:?}");
    }

    /// `AccumulateWeightedRotation` (0x00811130) grows the total by the new weight (0x00811139 to 0x00811157): two override
    /// entries of one turn at 0.5 and 0.25 make a total of 0.75, by which the override replaces the normal blend; two at
    /// 0.5 reach 1, the override alone.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_grows_the_total_by_the_weight() {
        let v = update_rotation_controller(turn(1.0), [(turn(0.4), 0.5), (turn(0.4), 0.25)], no_turns());
        assert!(same_turn(v, turn(0.55)), "{v:?}");
        let v = update_rotation_controller(turn(1.0), [(turn(0.4), 0.5), (turn(0.4), 0.5)], no_turns());
        assert!(same_turn(v, turn(0.4)), "{v:?}");
    }

    /// `AccumulateWeightedRotation` (0x00811130) slerps the accumulated rotation to the new one by the new weight's share of
    /// the grown total, w / (W + w) (0x0081116B to 0x008111B7, `Quaternion::Slerp` 0x004CBC10): a weight of 3 after 1 goes
    /// three quarters of the way; 0.5 after 0.25 two thirds, then that mean at 0.75 against the normal blend.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_moves_by_the_weights_share_of_the_total() {
        let v = update_rotation_controller(turn(2.0), [(turn(0.0), 1.0), (turn(1.2), 3.0)], no_turns());
        assert!(same_turn(v, turn(0.9)), "{v:?}");
        let v = update_rotation_controller(turn(2.0), [(turn(0.0), 0.25), (turn(0.8), 0.5)], no_turns());
        let mean = 0.8 * 2.0 / 3.0;
        assert!(same_turn(v, turn(2.0 + (mean - 2.0) * 0.75)), "{v:?}");
    }

    /// `AccumulateWeightedRotation` (0x00811130) at a total of 0 takes the first rotation whole (w / w = 1), not a share of
    /// it from the no turn it starts at.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_from_no_weight_takes_the_rotation_whole() {
        let v = update_rotation_controller(turn(1.0), [(turn(0.7), 0.3)], no_turns());
        assert!(same_turn(v, turn(1.0 + (0.7 - 1.0) * 0.3)), "{v:?}");
        assert!(!same_turn(v, turn(1.0 + (0.21 - 1.0) * 0.3)), "{v:?}");
    }

    /// A weight of 0 on a total above 0 is a share of 0 (0x008111A5): the accumulated rotation stays as it was. The
    /// rotation controller drops such an entry before the step, so this is the tree's step of a rotation channel.
    #[test]
    fn accumulate_weighted_rotation_0x00811130_at_weight_0_changes_nothing() {
        let v = blend_value(tag::ROTATION, turn(0.4).to_array(), turn(2.5).to_array(), 1.0, 0.0);
        assert!(same_turn(Quat::from_array(v), turn(0.4)), "{v:?}");
        let v = blend_value(tag::ROTATION, turn(0.2).to_array(), turn(1.5).to_array(), 0.25, 0.0);
        assert!(same_turn(Quat::from_array(v), turn(0.2)), "{v:?}");
    }

    /// Each additive entry above 0 turns the rotation on its left by its key from no turn by its weight, after the
    /// override step, on whichever rotation that gave (`ApplyAdditiveRotation` 0x00544620, `ComposeAdditiveRotation`
    /// 0x008111E0: slerp(I, q, w) * Q); one at 0 or below adds nothing.
    #[test]
    fn update_rotation_controller_0x00545020_turns_the_additive_entries_on_the_left_after() {
        let pose = Quat::from_rotation_y(0.6);
        let key = Quat::from_rotation_x(0.8);
        let v = update_rotation_controller(pose, no_turns(), [(key, 1.0)]);
        assert!(same_turn(v, key * pose), "{v:?}");
        assert!(!same_turn(v, pose * key), "the order matters for these two");
        let v = update_rotation_controller(pose, no_turns(), [(key, 0.5), (key, 0.0), (key, -1.0)]);
        assert!(same_turn(v, Quat::from_rotation_x(0.4) * pose), "{v:?}");
        let second = Quat::from_rotation_z(0.5);
        let v = update_rotation_controller(pose, no_turns(), [(key, 1.0), (second, 1.0)]);
        assert!(same_turn(v, second * key * pose), "in their order: {v:?}");
        let v = update_rotation_controller(pose, [(turn(0.4), 1.0)], [(key, 1.0)]);
        assert!(same_turn(v, key * turn(0.4)), "on the override's rotation: {v:?}");
        let v = update_rotation_controller(turn(1.0), [(turn(0.2), 0.25)], [(key, 1.0)]);
        assert!(same_turn(v, key * turn(0.8)), "on the blend's rotation: {v:?}");
    }

    /// An override or additive clip that does not key the rotation adds nothing (the track checks in 0x00544510 and
    /// 0x00544620), where a normal clip that does not key it counts as the channel's rest (0x00544700).
    #[test]
    fn a_rotation_unkeyed_by_an_override_or_additive_clip_is_the_normal_blend() {
        let active = [
            (Some(turn(0.6).to_array()), 1.0, Sampling::Normal),
            (None, 1.0, Sampling::Override),
            (None, 1.0, Sampling::Additive),
        ];
        let v = Quat::from_array(channel_value(tag::ROTATION, turn(2.0).to_array(), &active));
        assert!(same_turn(v, turn(0.6)), "{v:?}");
    }

    /// Through `channel_value`: a rotation's override clip is not in the normal tree's mean but slerped over it by its
    /// weight, and the additive clip turns the result on its left (0x00545020), not a mean of every clip.
    #[test]
    fn a_rotation_channel_takes_the_rotation_controllers_rule() {
        let key = Quat::from_rotation_x(0.8);
        let active = [
            (Some(turn(1.0).to_array()), 1.0, Sampling::Normal),
            (Some(turn(0.0).to_array()), 0.5, Sampling::Override),
            (Some(key.to_array()), 1.0, Sampling::Additive),
        ];
        let v = Quat::from_array(channel_value(tag::ROTATION, turn(2.0).to_array(), &active));
        assert!(same_turn(v, key * turn(0.5)), "{v:?}");
    }
}
