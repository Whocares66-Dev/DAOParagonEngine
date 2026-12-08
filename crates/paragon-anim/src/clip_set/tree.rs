//! Tree-level weight setters (`AnimBase::SetWeight`, `ModelAnimationTree::SetWeightCurve` / `SetWeightEased`).

use std::time::Duration;

use super::tween::WeightTween;

/// `AnimBase::SetWeight` (0x00A605E0) on a clip's tween: sets it to `weight` over `blend` (the tree's slot 0x48, called
/// at 0x00A60649: `ModelAnimationTree::SetWeight` 0x00813740, here [`WeightTween::set_linear`], whose zero blend is the
/// callers' -1.0, `SetImmediate`). Whether the sounds the clip's events kept are let go (`ReleaseClipAttachments`
/// 0x00A603C0, called at 0x00A60675): only where the weight read back after the set (slot 0x54, 0x00A60658) is not 0
/// (the jump at 0x00A60665) and the weight asked is 0 (the compare at 0x00A60667, the jump at 0x00A60670). So a clip
/// already out of weight keeps its sounds, and so does one set to 0 at once, whose weight reads back 0.
pub fn set_weight(tween: &mut WeightTween, weight: f32, blend: Duration) -> bool {
    tween.set_linear(weight, blend);
    tween.weight() != 0.0 && weight == 0.0
}

/// `Animation::ModelAnimationTree::SetWeightCurve` (0x00813860): `entry` is the tween of the node's entry that
/// `FindNode` (slot 0x70, 0x00813720) found, or none where the tree has no such node (-1, the JZ at 0x00813877), and
/// then nothing is set and the answer is false. Otherwise the tween takes the curve from now (`SetCurve` 0x00815110,
/// the CALL at 0x008138C3, [`WeightTween::set_curve`]), one minus its weight where `fade_in`, and the answer is true.
///
/// Not ported, for shipped play reaches none of them: an index past the tree's entries, which sets the array's default
/// entry instead (0x008138B2, 0x00C31A1C; the tree builds one entry per node), and a null entry (0x008138A2).
pub fn set_weight_curve(entry: Option<&mut WeightTween>, points: [(f32, f32); 4], fade_in: bool) -> bool {
    let Some(tween) = entry else { return false };
    tween.set_curve(points, fade_in);
    true
}

/// `Animation::ModelAnimationTree::SetWeightEased` (0x008137E0): `entry` is the tween of the node's entry that
/// `FindNode` (slot 0x70, 0x00813720, called at 0x008137F0) found, or none where the tree has no such node (-1, the JZ
/// at 0x008137F7), and then nothing is set and the answer is false. Otherwise the tween eases to `target` at `blend`
/// units a second (`SetEased` 0x00815190, the CALL at 0x0081384B, [`WeightTween::set_eased`]) and the answer is true,
/// even where the weight is already the target and the set changes nothing.
///
/// Not ported, for shipped play reaches none of them: an index past the tree's entries, which sets the array's default
/// entry instead (0x00813832, 0x00C31A1C; the tree builds one entry per node), and a null entry (0x00813822).
pub fn set_weight_eased(entry: Option<&mut WeightTween>, target: f32, blend: f32) -> bool {
    let Some(tween) = entry else { return false };
    tween.set_eased(target, blend);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a quarter of a one-second fade's time.
    const QUARTER: f32 = 0.25;
    /// Fixture: the tolerance of a float compare.
    const EPSILON: f32 = 1e-6;
    /// A fade-out curve: full weight to a quarter of a second, nothing from half a second.
    const FADE: [(f32, f32); 4] = [(0.0, 1.0), (0.25, 1.0), (0.5, 0.0), (1.0, 0.0)];

    /// A tree's nodes, each with its entry's tween, as `FindNode` (0x00813720) searches them.
    fn nodes() -> Vec<(&'static str, WeightTween)> {
        vec![("idle", WeightTween::at(0.4)), ("walk", WeightTween::at(0.6))]
    }

    fn find<'a>(nodes: &'a mut [(&'static str, WeightTween)], name: &str) -> Option<&'a mut WeightTween> {
        nodes.iter_mut().find(|n| n.0 == name).map(|n| &mut n.1)
    }

    /// `AnimBase::SetWeight` (0x00A605E0) sets the clip's weight on its tree over the blend (slot 0x48, 0x00A60649):
    /// from the weight it has, a straight line; a zero blend sets it at once.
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

    /// A clip set to 0 over a blend while it has weight lets its sounds go (`ReleaseClipAttachments` 0x00A603C0, called
    /// at 0x00A60675), a fade under way too.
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

    /// A clip whose weight reads back 0 after the set keeps its sounds (the jump at 0x00A60665): one already out of
    /// weight, and one set to 0 at once; so does a clip set to a weight other than 0, though its weight reads back not
    /// 0 (the compare at 0x00A60667, the jump at 0x00A60670).
    #[test]
    fn set_weight_0x00a605e0_keeps_the_sounds_of_a_weight_read_back_zero_or_set_above_it() {
        for (from, to, blend) in [(0.0, 0.0, 1), (1.0, 0.0, 0), (1.0, 0.5, 1), (0.5, 1.0, 1)] {
            let mut tween = WeightTween::at(from);
            assert!(
                !set_weight(&mut tween, to, Duration::from_secs(blend)),
                "{from} -> {to}"
            );
        }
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

    /// 0x008138C1 and 0x00815129: the fade-in byte makes the weight one minus the curve's, so the two tweens of a
    /// crossfade on one curve always total 1, and end at the last point's weight and one minus it.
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

    /// 0x0081511A, 0x0081511D, 0x00815120: the curve starts now, at no time gone, whatever the tween did before; its
    /// weight stays until time passes, and a fade under way does not carry on.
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

    /// 0x00813839..0x00813848: the target is SetEased's first argument and the blend its second: 0.4 units at 2 a
    /// second take 0.2 s, half way in half that, along the smoothstep from the weight it had.
    #[test]
    fn set_weight_eased_0x008137e0_passes_the_target_then_the_blend() {
        let mut t = WeightTween::at(0.6);
        assert!(set_weight_eased(Some(&mut t), 1.0, 2.0));
        assert_eq!(t.weight(), 0.6, "the call does not move the weight");
        assert!((t.update(0.1) - 0.8).abs() < EPSILON, "half the way at half the time");
        assert_eq!(t.update(0.1), 1.0, "the target, reached in |diff| / blend");
        assert_eq!(t.update(1.0), 1.0, "and held");
    }

    /// 0x00813850..0x00813854 with 0x008151A0: a weight already at the target is left as it is, and the answer is still
    /// true.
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
}
