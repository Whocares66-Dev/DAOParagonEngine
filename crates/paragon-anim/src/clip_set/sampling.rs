//! Clip sampling lists (normal, override, additive), ratio weights, mark gates, and additive rotation composition.

use paragon_math::math::Quat;

/// The least weight a clip is given in Bevy's blend, which weighs by a ratio: a first clip fading in from the 0 of its
/// entry is the whole of the blend, as the exe's is (a lone node's weight divides out of its own total).
pub const MIN_WEIGHT: f32 = 1e-5;

/// The weight the body plays a normal clip at while its entry's own weight is not above 0: far under [`MIN_WEIGHT`] and
/// under any weight a tween holds (the least is the 1e-6 a BlendStart leaves, `clip_end::BLEND_START_WEIGHT`), so the
/// body can tell an entry of no weight from one of little, and still more than 0, which Bevy's blend needs of a clip
/// that is the whole of it.
pub const SILENT_WEIGHT: f32 = 1e-12;

/// The weight the normal layer's blend comes into the override layer at: the exe's normal tree is a ratio of its
/// weights (divided by their sum, `GraphicsStructures::Object` slot 49 at 0x0054D6C1..0x0054D70E), so it is the whole,
/// 1, whatever its clips' weights.
pub const NORMAL_LAYER_WEIGHT: f32 = 1.0;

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

/// The weight of a clip played with the main one: its `share` against the main clip's (`main_share`, where the main
/// clip is among the shares) to total what the main clip's tween (`main_weight`) has. With the main clip not among
/// them, the share is the weight.
pub fn share_weight(share: f32, main_share: Option<f32>, main_weight: f32) -> f32 {
    match main_share {
        Some(ms) => ((share / ms.max(1e-4)).min(1e4) * main_weight).max(MIN_WEIGHT),
        None => share,
    }
}

/// The weight of an override clip asked at `weight` of the whole, against what the base clips `total`: the ratio that
/// makes it that share of the blend.
pub fn override_weight(weight: f32, total: f32) -> f32 {
    let w = weight.clamp(0.0, 0.9999);
    w / (1.0 - w) * total.max(MIN_WEIGHT)
}

/// Which of the sampler's three lists a clip's entry goes to, by the clip's own flags
/// (`ModelAnimationTree::CollectActiveClips` 0x008149D0, the lists `GraphicsStructures::Object` slot 49 0x0054D4B0
/// clears: normal +0x208, override +0x218, additive +0x228). The flags are the clip's, not its row's
/// (`AnimationManager::IsAdditive` 0x0080FEC0 and `IsOverride` 0x0080FFA0 read the same bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sampling {
    /// Neither flag: the normal tree, its weights a ratio (divided by their sum, 0x0054D6C1..0x0054D70E).
    #[default]
    Normal,
    /// AnimationIsOverride (4012, ModelAnimation +0x2C, tested at 0x00814B84): the override list.
    Override,
    /// AnimationIsAdditive (4011, ModelAnimation +0x2D, tested first, at 0x00814B00): the additive list, whatever +0x2C
    /// says.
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
    /// weight unscaled, 0x008149D0), where the override clips are blended as a running mean after the normal layer,
    /// which comes in at [`NORMAL_LAYER_WEIGHT`] (the app's `creature::anim::Layers`): the running mean gives an
    /// override clip played at `w'` the share `w' / (1 + w')`, so the exe's `slerp(normal, override, w)` (the sampler
    /// 0x00545020, its step 0x00811130) wants `w' = w / (1 - w)`, and a weight of 1 or more the override alone
    /// ([`override_weight`]). The other lists take the weight as it is. A clip of no weight is in no list:
    /// `CollectActiveClips` adds an additive or override entry only for a weight above 0 (the compares at 0x00814B15
    /// and 0x00814B99), and a normal one only while its weight is above 0 (0x00814C43), so a weight of 0 or less is
    /// played at 0, and adds nothing to Bevy's blend.
    pub fn layer_weight(self, weight: f32) -> f32 {
        match self {
            Self::Override => override_weight(weight, NORMAL_LAYER_WEIGHT),
            Self::Normal | Self::Additive => weight.max(0.0),
        }
    }
}

/// `Animation::ComposeAdditiveRotation` (0x008111E0): an additive entry's key `quat` put on the pose `dest` at
/// `weight`, its turn from no turn to the key at the weight (`Quaternion::Slerp` 0x004CBC10 from (0, 0, 0, 1), CALL
/// 0x0081120E) on the left of the pose (`Quaternion::Multiply` 0x004CB640 with the slerp's result first and the pose
/// second, CALL 0x0081123D). The sampler's additive pass (`Animation::ApplyAdditiveRotation` 0x00544620) puts each
/// entry on so, in list order.
pub fn compose_additive_rotation(dest: Quat, quat: Quat, weight: f32) -> Quat {
    Quat::IDENTITY.slerp(quat, weight) * dest
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The override clip's weight against the normal layer's: a running-mean blend gives a clip played at `w'` after a
    /// layer at [`NORMAL_LAYER_WEIGHT`] the share `w' / (NORMAL_LAYER_WEIGHT + w')`, which is the exe's override weight
    /// `w` itself (`slerp(Qn, Qo, Wo)`, the sampler 0x00545020), and all but the whole at a weight of 1 (`Qo` alone).
    /// The other lists play the weight as it is.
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

    /// `CollectActiveClips` (0x008149D0) tests the additive flag (+0x2D, at 0x00814B00) before the override flag
    /// (+0x2C, at 0x00814B84): a clip with both is the additive list's; one with neither the normal tree's.
    /// `AnimationManager::IsAdditive` (0x0080FEC0) answers the +0x2D byte alone (read at 0x0080FF4A) and `IsOverride`
    /// (0x0080FFA0) the +0x2C byte alone (read at 0x0081002A).
    #[test]
    fn collect_active_clips_0x008149d0_tests_additive_before_override() {
        assert_eq!(Sampling::of(false, false), Sampling::Normal);
        assert_eq!(Sampling::of(false, true), Sampling::Override);
        assert_eq!(Sampling::of(true, false), Sampling::Additive);
        assert_eq!(Sampling::of(true, true), Sampling::Additive);
    }

    /// An additive clip of weight 0 or less is in no list, so it plays at nothing (0x00814B15), and above 0 is recorded
    /// at its entry weight as it is (0x00814B4B); a normal clip counts only while its weight is above 0, and is added
    /// at its own weight (0x00814C43; +0x24 from the entry's +0xC, 0x00814EE1).
    #[test]
    fn collect_active_clips_0x008149d0_an_additive_or_normal_clip_is_its_weight_above_zero() {
        for list in [Sampling::Additive, Sampling::Normal] {
            for (weight, played) in [
                (0.0, 0.0),
                (-0.5, 0.0),
                (-1.0, 0.0),
                (0.25, 0.25),
                (0.4, 0.4),
                (1.0, 1.0),
                (1.5, 1.5),
            ] {
                assert_eq!(list.layer_weight(weight), played, "{list:?} {weight}");
            }
        }
    }

    /// 0x00814B99: an override clip of weight 0 or less is in no list, so it plays at nothing; above 0 it is added, at
    /// the entry weight (0x00814BCF), which is its share of the pose over the normal layer.
    #[test]
    fn collect_active_clips_0x008149d0_an_override_clip_of_no_weight_adds_nothing() {
        assert_eq!(Sampling::Override.layer_weight(0.0), 0.0);
        assert_eq!(Sampling::Override.layer_weight(-0.5), 0.0);
        let played = Sampling::Override.layer_weight(0.25);
        assert!(played > 0.0);
        let share = played / (NORMAL_LAYER_WEIGHT + played);
        assert!((share - 0.25).abs() < 1e-5, "{share}");
    }

    /// The same rotation within rounding, by component (`q` and `-q` alike).
    fn same_turn(a: Quat, b: Quat) -> bool {
        let (a, b) = (a.to_array(), b.to_array());
        let close = |s: f32| a.iter().zip(b).all(|(p, q)| (p - s * q).abs() < 1e-5);
        close(1.0) || close(-1.0)
    }

    /// 0x008111E0 at weight 1: the key goes on the left of the pose (`Multiply` 0x004CB640 with the slerp first), key *
    /// pose.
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

    /// The result is the new pose (written over dest, 0x00811242-0x00811258): a second key goes on the left of the
    /// first's result, as `ApplyAdditiveRotation` (0x00544620) puts its entries on in list order.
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
