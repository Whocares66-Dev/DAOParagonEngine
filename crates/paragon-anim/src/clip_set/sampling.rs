//! Clip sampling lists and additive rotation composition.

use paragon_math::math::Quat;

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
