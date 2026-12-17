use std::ops::DerefMut;
use std::time::Duration;

use crate::creature::anim::sampling::{layer_weight, marks_raised, normal_weight, share_weight};
use bevy::animation::{AnimationPlayer, graph::AnimationNodeIndex};
use bevy::prelude::*;
use paragon_core::ai::movement::{MoveShare, MoveWeights};
use paragon_core::animation::clip_set::{Sampling, WeightTween};

use super::ClipSet;
use crate::creature::anim::ClipKinds;

#[derive(Clone, Copy, Debug)]
pub(super) struct MovementShare {
    node: AnimationNodeIndex,
    leaf: f32,
    share: f32,
}

impl ClipSet {
    /// Sets a node's weight tween to 0 over `blend` from the weight it has (`SetWeightById(node, 0, blend)`,
    /// 0x00A5F9C0), the sounds released where `AnimBase::SetWeight` (0x00A605E0, core's
    /// [`set_weight`](paragon_core::animation::clip_set::set_weight)) lets them go.
    fn fade_to_zero(&mut self, node: AnimationNodeIndex, weight: f32, blend: Duration) {
        let tween = self.tweens.entry(node).or_insert_with(|| WeightTween::at(weight));
        if paragon_core::animation::clip_set::set_weight(tween, 0.0, blend) {
            // ReleaseClipAttachments, called at 0x00A60675.
            self.release_attachments(node);
        }
    }

    /// If `node` is in the player (even while paused, e.g. under `Statue` or `TYPE_PARALYZE`), marks it releasing and
    /// fades its weight to 0 over `blend` so it is never orphaned when animations resume.
    pub(super) fn release_active(&mut self, player: &AnimationPlayer, node: AnimationNodeIndex, blend: Duration) {
        let Some(active) = player.animation(node) else {
            return;
        };
        if !self.releasing.contains(&node) {
            self.releasing.push(node);
        }
        // A movement main's tween drives the whole tree. Fade the outgoing leaf from its own
        // contribution so a silent walkf cannot reappear on the first frame of an attack.
        let weight = active.weight().min(1.0);
        if self.shares.iter().any(|s| s.node == node) {
            let start = if marks_raised(weight) { weight } else { 0.0 };
            self.tweens.insert(node, WeightTween::at(start));
        }
        self.fade_to_zero(node, weight, blend);
    }

    /// Records the locomotion loop leaves currently driven by the movement controller.
    pub fn set_movement_leaves(&mut self, leaves: &[AnimationNodeIndex]) {
        self.movement_leaves.clear();
        for &node in leaves {
            if !self.movement_leaves.contains(&node) {
                self.movement_leaves.push(node);
            }
        }
    }

    /// Fades out every active companion locomotion leaf when a non-movement row or transition takes over the body.
    pub(super) fn release_movement_leaves(
        &mut self,
        player: &AnimationPlayer,
        keep: AnimationNodeIndex,
        blend: Duration,
    ) {
        if !self.movement_leaves.is_empty() {
            let leaves = std::mem::take(&mut self.movement_leaves);
            for node in leaves {
                if node != keep && Some(node) != self.main {
                    self.release_active(player, node, blend);
                }
            }
        }
        // play_node_leaving clears the shares after it fades the old main.
    }

    /// `MovementAnimController::StopLeafClips` (0x00A69AA0) -> `AnimBase::StopClipGroup` (0x00A60740): stops every
    /// active locomotion leaf immediately, clears their releasing/share state, and zeros their tweens.
    pub fn stop_movement_leaves(&mut self, player: &mut AnimationPlayer, extra: &[AnimationNodeIndex]) {
        let mut nodes = std::mem::take(&mut self.movement_leaves);
        for &node in extra {
            if !nodes.contains(&node) {
                nodes.push(node);
            }
        }
        let playing: Vec<AnimationNodeIndex> = nodes
            .iter()
            .copied()
            .filter(|&node| player.animation(node).is_some())
            .collect();
        if !playing.is_empty() {
            self.stop_clip_group(player, &playing);
        }
        self.releasing.retain(|n| !nodes.contains(n));
        for &node in &nodes {
            if let Some(tween) = self.tweens.get_mut(&node) {
                *tween = WeightTween::at(0.0);
            }
            if self.main == Some(node) {
                self.main = None;
            }
        }
        self.shares.clear();
    }

    /// Lets a clip played beside the main one go over `blend`, as a play lets the clip before it go: its weight fades
    /// from what it has to 0 and it is stopped when out (`expire`). Not the main clip (a play replaces that).
    pub fn let_go(&mut self, player: &AnimationPlayer, node: AnimationNodeIndex, blend: Duration) {
        if self.main != Some(node) && !self.is_releasing(node) {
            self.release_active(player, node, blend); // a clip to 0 over a blend, as the play switch does, 0x00A5F9C0
        }
    }

    /// Whether a clip is being let go: faded out by a play after it, its weight on its way to 0 (it is stopped when
    /// out).
    pub fn is_releasing(&self, node: AnimationNodeIndex) -> bool {
        self.releasing.contains(&node)
    }

    /// An override row's clip's weight for this frame (set every frame; a row of State 1 or 2, played over the main
    /// clip), played as its clip's own list takes it ([`layer_weight`]): a clip flagged override
    /// (`mh_o.arms`, `mh_o.rct_odmg_v1`, the equip overlays) replaces the normal pose by its weight, the override alone
    /// at 1 or more (the sampler 0x00549E30); a clip with neither flag is a ratio of the normal tree's (0x008149D0).
    pub fn set_override(&mut self, node: AnimationNodeIndex, weight: f32) {
        self.overrides.push((node, weight));
    }

    /// UpdateStrafeWeights (0x00A6B9B0) updates only the chosen direction's leaves. When
    /// backing up, the forward anchor keeps its own weight under the zeroed forward group.
    pub(crate) fn set_strafe_shares(&mut self, shares: &[(AnimationNodeIndex, f32)], backward: bool) {
        let previous = self.shares.first().copied();
        self.shares.clear();
        self.shares.extend(shares.iter().enumerate().map(|(i, &(node, share))| {
            let leaf = if backward && i == 0 {
                previous.filter(|s| s.node == node).map_or(0.0, |s| s.leaf)
            } else {
                share
            };
            MovementShare { node, leaf, share }
        }));
    }

    /// The movement cycles once their tweens have stepped.
    pub(crate) fn set_cycle_shares(&mut self, shares: &[(AnimationNodeIndex, MoveShare)], weights: MoveWeights) {
        self.shares.clear();
        self.shares.extend(shares.iter().map(|&(node, source)| MovementShare {
            node,
            leaf: source.leaf_weight(weights),
            share: source.of(weights),
        }));
    }

    #[cfg(test)]
    pub(crate) fn shares(&self) -> Vec<(AnimationNodeIndex, f32)> {
        self.shares.iter().map(|s| (s.node, s.share)).collect()
    }
}

fn tween_target_weight(kinds: &ClipKinds, node: AnimationNodeIndex, weight: f32) -> f32 {
    match kinds.of(node) {
        // An additive clip of no weight is in no list (0x008149D0): no `MIN_WEIGHT` floor adds a trace of it.
        sampling @ (Sampling::Override | Sampling::Additive) => layer_weight(sampling, weight),
        // A normal clip of no weight is played at a weight its marks are not raised at (0x00811D10).
        Sampling::Normal => normal_weight(weight),
    }
}

fn set_weight_if_changed<P: DerefMut<Target = AnimationPlayer>>(player: &mut P, node: AnimationNodeIndex, target: f32) {
    if player.animation(node).is_some_and(|active| active.weight() != target)
        && let Some(active) = player.animation_mut(node)
    {
        active.set_weight(target);
    }
}

/// The weights of a set's clips from their tweens, advanced a frame (`WeightTween::Update`). Bevy's blend weighs by a
/// ratio, as the exe's normal tree does, so the weights need not total anything; a clip flagged override (`kinds`, the
/// graph's) is played at its share of the pose instead ([`layer_weight`]), whether it is the main clip or an
/// overlay.
pub(super) fn advance_weights_mut(
    set: &mut Mut<'_, ClipSet>,
    player: &mut Mut<'_, AnimationPlayer>,
    kinds: &ClipKinds,
    dt: f32,
) {
    advance_weights_inner(set.reborrow(), player.reborrow(), kinds, dt);
}

#[cfg(test)]
pub(super) fn advance_weights(set: &mut ClipSet, player: &mut AnimationPlayer, kinds: &ClipKinds, dt: f32) {
    advance_weights_inner(set, player, kinds, dt);
}

fn advance_weights_inner<S, P>(mut set: S, mut player: P, kinds: &ClipKinds, dt: f32)
where
    S: DerefMut<Target = ClipSet>,
    P: DerefMut<Target = AnimationPlayer>,
{
    let shared_main = set.main.filter(|&main| set.shares.iter().any(|s| s.node == main));
    let mut tree_weight = 1.0;
    let any_moving = set.tweens.values().any(|t| *t != WeightTween::at(t.weight()));
    if any_moving {
        for (&node, tween) in &mut set.tweens {
            let weight = tween.update(dt);
            if Some(node) == shared_main {
                tree_weight = weight;
            } else {
                set_weight_if_changed(&mut player, node, tween_target_weight(kinds, node, weight));
            }
        }
    } else {
        for (&node, tween) in &set.tweens {
            let weight = tween.weight();
            if Some(node) == shared_main {
                tree_weight = weight;
            } else {
                set_weight_if_changed(&mut player, node, tween_target_weight(kinds, node, weight));
            }
        }
    }
    if set.main.is_some() {
        for s in &set.shares {
            set_weight_if_changed(&mut player, s.node, share_weight(s.leaf, s.share, tree_weight));
        }
    }
    apply_overrides(&set, &mut player, kinds);
}

/// The override rows' clips' weights, each as its clip's list plays it: an override clip's against the normal layer
/// ([`crate::creature::anim::Layers`], which the normal clips come to as a whole whatever they total).
fn apply_overrides<P: DerefMut<Target = AnimationPlayer>>(set: &ClipSet, player: &mut P, kinds: &ClipKinds) {
    for &(node, weight) in &set.overrides {
        set_weight_if_changed(player, node, kinds.layer_weight(node, weight));
    }
}

/// The clips whose weight has gone to nothing are stopped (they leave the player); their tweens stay, at 0. A clip
/// played once and not yet run out plays on at no weight to its end and is stopped then: the exe's entry is swept to
/// its end whatever its weight, its marks unraised and its Done raised (`Entry::FireEvents` 0x00811D10,
/// `SweepEvents` 0x00815990), which the movement's animation waits for to end the transition clip it holds; a paused
/// one is stopped at once.
pub(crate) fn expire(
    mut sets: Query<(&mut ClipSet, &mut AnimationPlayer), Without<crate::creature::pose_gate::DormantAnimation>>,
) {
    for (mut set, mut player) in &mut sets {
        if set.releasing.is_empty()
            || !set
                .releasing
                .iter()
                .any(|&node| set.tweens.get(&node).is_none_or(WeightTween::is_out))
        {
            continue;
        }
        let set = &mut *set;
        let tweens = &set.tweens;
        set.releasing.retain(|&node| {
            let runs_on = player.animation(node).is_some_and(|a| {
                a.repeat_mode() != bevy::animation::RepeatAnimation::Forever && !a.is_finished() && !a.is_paused()
            });
            let out = tweens.get(&node).is_none_or(WeightTween::is_out) && !runs_on;
            if out {
                player.stop(node);
            }
            !out
        });
    }
}
