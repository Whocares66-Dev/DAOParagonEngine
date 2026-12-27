use std::ops::DerefMut;
use std::time::Duration;

use crate::creature::anim::sampling::{
    NORMAL_LAYER_WEIGHT, SILENT_WEIGHT, layer_weight, marks_raised, normal_weight, override_weight, share_weight,
};
use bevy::animation::{
    AnimationPlayer,
    graph::{AnimationNodeIndex, AnimationNodeType},
};
use bevy::prelude::*;
use paragon_core::ai::movement::{MoveShare, MoveWeights};
use paragon_core::animation::clip_set::{Sampling, WeightTween};

use super::ClipSet;
use crate::creature::anim::{
    ClipKinds, Layers, MovementGraph, MovementTreeGroups, MovementTreeNodes, REST_BASELINE_WEIGHT,
};

#[derive(Clone, Copy, Debug)]
pub(super) struct MovementShare {
    node: AnimationNodeIndex,
    leaf: f32,
    share: f32,
}

impl ClipSet {
    /// Records the non-movement root animation tree that owns `node` (`AnimBase::FindTreeNameForClip` 0x00A5E730).
    pub(crate) fn set_node_tree(&mut self, node: AnimationNodeIndex, tree: impl Into<String>) {
        let tree = tree.into();
        if !tree.is_empty() {
            self.node_trees.insert(node, tree);
        }
    }

    /// Returns all nodes registered under the non-movement root tree `tree` (case-insensitive, without `.anb`).
    pub(crate) fn nodes_of_tree(&self, tree: &str) -> Vec<AnimationNodeIndex> {
        let target = tree.strip_suffix(".anb").unwrap_or(tree);
        self.node_trees
            .iter()
            .filter_map(|(&node, owner)| owner.eq_ignore_ascii_case(target).then_some(node))
            .collect()
    }

    /// `AnimBase::FadeInTreeIfSilent` (0x00A5F250, `AnimBase.cpp:1330-1337`): if `node`'s non-movement tree root is
    /// silent (`<= 0.0`), fade it back to `1.0` over `blend`.
    pub(crate) fn fade_in_tree_if_silent(&mut self, node: AnimationNodeIndex, blend: Duration) {
        if let Some(tree) = self.node_trees.get(&node)
            && let Some(tween) = self.tree_tweens.get_mut(tree)
            && tween.weight() <= 0.0
        {
            tween.set_linear(1.0, blend);
        }
    }

    /// Root weight of `node`'s non-movement tree (`1.0` when `node` has no registered non-movement tree or its tree
    /// root has not yet been faded out: `AnimationTree::CreateInstance` 0x00813510, `AnimationTree.cpp:315-319`).
    pub(super) fn node_tree_weight(&self, node: AnimationNodeIndex) -> f32 {
        self.node_trees
            .get(&node)
            .and_then(|tree| self.tree_tweens.get(tree))
            .map_or(1.0, WeightTween::weight)
    }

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
        self.releasing.retain(|node| !self.movement_leaves.contains(node));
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
        self.movement.tree_weight = WeightTween::at(0.0);
        self.movement.motion_weight = WeightTween::at(0.0);
        self.movement.transition_weight = WeightTween::at(0.0);
        self.movement.leaf_weights.clear();
        self.movement.deactivating = false;
        self.movement.motion_deactivating = false;
    }

    /// Activates the hierarchical movement tree's `Motion` group over `blend` (`ActivateTree` 0x00A69CC0 +
    /// `ApplyModeWeights` 0x00A69E30). Switching between exploring and combat resets the previous tree's weight.
    pub(crate) fn activate_motion(&mut self, combat: bool, blend: Duration) {
        self.movement.enabled = true;
        if self.movement.combat != combat {
            self.movement.combat = combat;
            self.movement.tree_weight = WeightTween::at(0.0);
            self.movement.motion_weight = WeightTween::at(0.0);
            self.movement.transition_weight = WeightTween::at(0.0);
            self.movement.leaf_weights.clear();
        }
        self.movement.tree_weight.set_linear(1.0, blend);
        self.movement.motion_weight.set_linear(1.0, blend);
        self.movement.transition_weight.set_linear(0.0, blend);
        self.movement.deactivating = false;
        self.movement.motion_deactivating = false;
    }

    /// Activates the hierarchical movement tree's `Transition` group over `blend` while fading `Motion` out.
    pub(crate) fn activate_transition_group(&mut self, combat: bool, blend: Duration) {
        self.movement.enabled = true;
        if self.movement.combat != combat {
            self.movement.combat = combat;
            self.movement.tree_weight = WeightTween::at(0.0);
            self.movement.motion_weight = WeightTween::at(0.0);
            self.movement.transition_weight = WeightTween::at(0.0);
            self.movement.leaf_weights.clear();
        }
        self.movement.tree_weight.set_linear(1.0, blend);
        self.movement.motion_weight.set_linear(0.0, blend);
        self.movement.transition_weight.set_linear(1.0, blend);
        self.movement.deactivating = false;
        self.movement.motion_deactivating = !self.movement.leaf_weights.is_empty();
    }

    /// Fades the active movement tree root to 0 over `blend` (`EnterIdle` 0x00A6ABF0), keeping its leaves alive until
    /// `DeactivateWhenFaded` (0x00A69DF0) stops them once `tree_weight` reaches 0.
    pub(crate) fn fade_movement_tree(&mut self, blend: Duration) {
        if self.movement.tree_weight.weight() > 0.0 || !self.movement.leaf_weights.is_empty() {
            self.movement.tree_weight.set_linear(0.0, blend);
            self.movement.deactivating = true;
        }
    }

    /// Whether the movement tree root or its `Motion` group is fading out toward `DeactivateWhenFaded` (0x00A69DF0)
    /// or `UpdateNoMotion` `StopMode` (`MovementAnimController.cpp:1104-1110`, 0x00A6BCC0).
    pub(crate) fn is_movement_deactivating(&self) -> bool {
        self.movement.enabled && (self.movement.deactivating || self.movement.motion_deactivating)
    }

    /// Updates hierarchical movement group weights `(walk, run, walk_forward, walk_backward)` and active leaf weights.
    pub(crate) fn set_movement_group_state(
        &mut self,
        group_weights: (f32, f32, f32, f32),
        leaves: &[(AnimationNodeIndex, f32)],
    ) {
        self.movement.enabled = true;
        self.movement.group_weights = group_weights;
        self.movement.leaf_weights.clear();
        self.movement.leaf_weights.extend_from_slice(leaves);
    }

    /// Updates only the hierarchical group weights from stepped `MoveTweens` (used by `step_move_weights` on throttled
    /// frames when `play_loops` did not run).
    pub(crate) fn update_movement_groups_from_tweens(
        &mut self,
        group_weights: (f32, f32, f32, f32),
        leaf_updates: &[(AnimationNodeIndex, f32)],
    ) {
        if !self.movement.enabled {
            return;
        }
        self.movement.group_weights = group_weights;
        for &(node, weight) in leaf_updates {
            if let Some(slot) = self.movement.leaf_weights.iter_mut().find(|(n, _)| *n == node) {
                slot.1 = weight;
            }
        }
    }

    /// BlendStart fades an overlay from its current share. Its marks still fire until Done stops it.
    pub fn fade_overlay(&mut self, node: AnimationNodeIndex) {
        if self.main != Some(node)
            && let Some(tween) = self.tweens.get_mut(&node)
        {
            paragon_core::game::performing::fade_overlay(tween);
        }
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

    /// The weight the movement tree `tree` counts at among the normal layer's clips: the greatest path weight of its
    /// clips, a clip's path weight its own tween's weight times each group's above it up to the root's, as
    /// `ModelAnimationTree::CollectActiveClips` 0x008149D0 walks each clip leaf's parents
    /// (ModelAnimationTree.cpp:615-621) and stores the greatest as the tree's root weight (`cachedRoot.weight =
    /// maximumWeight`, :665-670). A walk and a run at half each count the tree at half against the other trees. Which
    /// group a leaf is under is read from the graph's own edges; a leaf under none of this tree's groups counts for
    /// nothing, and a transition clip counts while the player plays it.
    fn movement_root_weight(&self, tree: &MovementTreeNodes, graph: &AnimationGraph, player: &AnimationPlayer) -> f32 {
        let blend = &self.movement;
        let groups = tree.groups;
        let (walk, run, forward, backward) = blend.group_weights;
        let root = blend.tree_weight.weight();
        let motion = blend.motion_weight.weight();
        let transition = blend.transition_weight.weight();
        let under = |group: AnimationNodeIndex, leaf: AnimationNodeIndex| graph.graph.contains_edge(group, leaf);
        let cycles = blend.leaf_weights.iter().map(|&(leaf, weight)| {
            if under(groups.walk_forward, leaf) {
                path_weight(weight, &[forward, walk, motion, root])
            } else if under(groups.walk_backward, leaf) {
                path_weight(weight, &[backward, walk, motion, root])
            } else if under(groups.run, leaf) {
                path_weight(weight, &[run, motion, root])
            } else {
                0.0
            }
        });
        let transitions = tree
            .transitions
            .values()
            .map(|&(leaf, _)| leaf)
            .filter(|&leaf| player.is_playing_animation(leaf))
            .map(|leaf| {
                let weight = self.tweens.get(&leaf).map_or(0.0, WeightTween::weight);
                path_weight(weight, &[transition, root])
            });
        cycles.chain(transitions).fold(0.0, f32::max)
    }

    #[cfg(test)]
    pub(crate) fn shares(&self) -> Vec<(AnimationNodeIndex, f32)> {
        self.shares.iter().map(|s| (s.node, s.share)).collect()
    }
}

/// Played weight of `node` given its own tween `weight` and its non-movement tree root's `tree_weight`
/// (`ModelAnimationTree::CollectActiveClips` 0x008149D0, `ModelAnimationTree.cpp:582-621`).
fn tween_target_weight(
    kinds: &ClipKinds,
    node: AnimationNodeIndex,
    weight: f32,
    tree_weight: f32,
    has_override_mix: bool,
) -> f32 {
    match kinds.of(node) {
        // `CollectActiveClips` (ModelAnimationTree.cpp:582): when a tree's root weight is `<= 0.0`, the entire tree
        // is skipped so override and additive entries in that tree contribute nothing. When active (`> 0.0`),
        // `AppendContribution` (:552-558) uses the entry's own weight directly.
        Sampling::Override if tree_weight <= 0.0 => 0.0,
        Sampling::Override if has_override_mix => weight.max(0.0),
        Sampling::Additive if tree_weight <= 0.0 => 0.0,
        // An additive clip of no weight is in no list (0x008149D0): no `MIN_WEIGHT` floor adds a trace of it.
        sampling @ (Sampling::Override | Sampling::Additive) => layer_weight(sampling, weight),
        // A normal clip's path weight multiplies its own weight by its tree root's weight (:615-621), and a normal
        // clip of no weight plays at `SILENT_WEIGHT` so its marks are not raised (0x00811D10).
        Sampling::Normal => normal_weight(path_weight(weight, &[tree_weight])),
    }
}

/// A clip leaf's weight through the groups above it, nearest first: multiplied by each in turn while it is above 0
/// (`CollectActiveClips` 0x008149D0, the walk up the parents at ModelAnimationTree.cpp:617-621).
fn path_weight(leaf: f32, above: &[f32]) -> f32 {
    above
        .iter()
        .fold(leaf, |path, &group| if path > 0.0 { path * group } else { path })
}

/// Sets a playing clip's weight where it differs, so a player whose weights stand is not marked changed.
fn set_weight_if_changed<P: DerefMut<Target = AnimationPlayer>>(player: &mut P, node: AnimationNodeIndex, target: f32) {
    if player.animation(node).is_some_and(|active| active.weight() != target)
        && let Some(active) = player.animation_mut(node)
    {
        active.set_weight(target);
    }
}

fn set_graph_weight_if_changed(graph: &mut AnimationGraph, node: AnimationNodeIndex, target: f32) {
    if let Some(graph_node) = graph.get_mut(node)
        && graph_node.weight.to_bits() != target.to_bits()
    {
        graph_node.weight = target;
    }
}

fn zero_movement_groups(graph: &mut AnimationGraph, groups: MovementTreeGroups) {
    set_graph_weight_if_changed(graph, groups.root, SILENT_WEIGHT);
    set_graph_weight_if_changed(graph, groups.motion, SILENT_WEIGHT);
    set_graph_weight_if_changed(graph, groups.transition, SILENT_WEIGHT);
    set_graph_weight_if_changed(graph, groups.walk, SILENT_WEIGHT);
    set_graph_weight_if_changed(graph, groups.run, SILENT_WEIGHT);
    set_graph_weight_if_changed(graph, groups.walk_forward, SILENT_WEIGHT);
    set_graph_weight_if_changed(graph, groups.walk_backward, SILENT_WEIGHT);
}

/// The clip a graph node plays, where the node is a clip's and the clip is in the assets.
fn node_clip<'c>(
    graph: &AnimationGraph,
    clips: &'c Assets<AnimationClip>,
    node: AnimationNodeIndex,
) -> Option<&'c AnimationClip> {
    match &graph.get(node)?.node_type {
        AnimationNodeType::Clip(handle) => clips.get(handle.id()),
        _ => None,
    }
}

/// Whether the clips of two graph nodes key a bone in common. A node with no clip in the assets keys none.
fn key_a_common_bone(
    graph: &AnimationGraph,
    clips: &Assets<AnimationClip>,
    a: AnimationNodeIndex,
    b: AnimationNodeIndex,
) -> bool {
    let (Some(a), Some(b)) = (node_clip(graph, clips, a), node_clip(graph, clips, b)) else {
        return false;
    };
    let (few, many) = if a.curves().len() <= b.curves().len() {
        (a, b)
    } else {
        (b, a)
    };
    few.curves().keys().any(|&bone| many.curves_for_target(bone).is_some())
}

/// The override clips a player plays with a weight above 0, each with that weight: the entries the exe's override
/// list holds (`CollectActiveClips` 0x008149D0 adds an override entry only for a weight above 0, the compare at
/// 0x00814B99).
fn playing_overrides(player: &AnimationPlayer, kinds: &ClipKinds) -> impl Iterator<Item = (AnimationNodeIndex, f32)> {
    player
        .playing_animations()
        .map(|(&node, active)| (node, active.weight()))
        .filter(move |&(node, weight)| weight > 0.0 && kinds.of(node) == Sampling::Override)
}

/// Weighs a creature's own override clips against the normal layer, bone by bone, on a graph made with
/// [`Layers::new_for_creature`]; a cut's layers (no `overrides_mix`) are left as they are.
///
/// The exe totals the override weights a bone at a time: `ExportValue::BlendRotations` 0x00544510 takes up only the
/// override entries that have a track for the bone (Object.cpp:1225-1239), and `UpdateRotationController` 0x00545020
/// puts their mean over the normal blend by that bone's total, the mean alone at 1 or more (Object.cpp:1485-1499). So
/// an overlay of the arms at 0.2 stays a fifth of the arms whatever another override clip weighs on the legs, and two
/// clips of the same bones at a half each replace the normal pose there, a half each.
///
/// The clips are children of `layers.over` beside the normal layer, where Bevy's blend counts for a bone only the
/// children that key it, and each is played at its entry's own weight. Its graph node carries what makes the bone's
/// total the override share: among override clips that total `W` on its bones a clip's node weighs
/// `override_weight(W, NORMAL_LAYER_WEIGHT) / W`, so the played weights sum to that `override_weight` against the
/// normal layer and keep the ratio of the entries' own weights. `W` is the clip's weight and that of every other
/// playing override clip that keys a bone it keys.
///
/// Not the exe's where two override clips share only some of their bones: a graph node has one weight for all its
/// bones, so the bones one of the two keys alone are weighed by the total of both. Nor where two share a bone and key
/// different channels of it, which the exe totals a channel at a time.
pub(crate) fn sync_overrides_mix(
    graph: &mut AnimationGraph,
    layers: Layers,
    kinds: &ClipKinds,
    player: &AnimationPlayer,
    clips: &Assets<AnimationClip>,
) {
    if layers.overrides_mix.is_none() {
        return;
    }
    for (node, _) in playing_overrides(player, kinds) {
        let made: &AnimationGraph = graph;
        let total: f32 = playing_overrides(player, kinds)
            .filter(|&(other, _)| other == node || key_a_common_bone(made, clips, node, other))
            .map(|(_, weight)| weight)
            .sum();
        set_graph_weight_if_changed(graph, node, override_weight(total, NORMAL_LAYER_WEIGHT) / total);
    }
}

/// Keeps the creature's rest-pose baseline clip playing at [`REST_BASELINE_WEIGHT`] on `layers.base` whenever any
/// additive clip is active so additive deltas add onto the skeleton's rest pose instead of collapsing toward origin.
pub(crate) fn sync_rest_baseline<P: DerefMut<Target = AnimationPlayer>>(
    player: &mut P,
    kinds: &ClipKinds,
    rest_baseline: Option<AnimationNodeIndex>,
) {
    let Some(baseline) = rest_baseline else { return };
    let has_additive = player
        .playing_animations()
        .any(|(&node, active)| kinds.of(node) == Sampling::Additive && active.weight() > 0.0);
    let playing = player.is_playing_animation(baseline);
    if has_additive && playing {
        set_weight_if_changed(player, baseline, REST_BASELINE_WEIGHT);
    } else if has_additive {
        player.play(baseline).repeat().set_weight(REST_BASELINE_WEIGHT);
    } else if playing {
        player.stop(baseline);
    }
}

/// Applies hierarchical movement group weights to `graph` (the asset reached without a change event, so the graph is
/// not threaded again) and stops leaves once the fading tree or motion group reaches 0 (`DeactivateWhenFaded`
/// 0x00A69DF0). The tree's root is weighed by its clips' greatest path weight ([`ClipSet::movement_root_weight`]).
pub(super) fn sync_movement_graph(
    set: &mut Mut<'_, ClipSet>,
    movement: &MovementGraph,
    graph: &mut AnimationGraph,
    player: &mut Mut<'_, AnimationPlayer>,
) {
    if !set.movement.enabled {
        zero_movement_groups(graph, movement.exploring.groups);
        if let Some(combat) = &movement.combat {
            zero_movement_groups(graph, combat.groups);
        }
        return;
    }
    if set.movement.deactivating && set.movement.tree_weight.is_out() {
        let all = movement.all_motion_leaves();
        set.stop_movement_leaves(player, &all);
        zero_movement_groups(graph, movement.exploring.groups);
        if let Some(combat) = &movement.combat {
            zero_movement_groups(graph, combat.groups);
        }
        return;
    }
    if set.movement.motion_deactivating && set.movement.motion_weight.is_out() {
        let all = movement.all_motion_leaves();
        let playing: Vec<AnimationNodeIndex> = all
            .into_iter()
            .filter(|&node| player.animation(node).is_some())
            .collect();
        if !playing.is_empty() {
            set.stop_clip_group(player, &playing);
        }
        set.movement_leaves.clear();
        set.movement.leaf_weights.clear();
        set.movement.motion_deactivating = false;
    }
    let active_combat = set.movement.combat && movement.combat.is_some();
    if active_combat {
        zero_movement_groups(graph, movement.exploring.groups);
    } else if let Some(combat) = &movement.combat {
        zero_movement_groups(graph, combat.groups);
    }
    let tree = movement.active(active_combat);
    let groups = tree.groups;
    let (walk_w, run_w, fwd_w, bwd_w) = set.movement.group_weights;
    let root_w = set.movement_root_weight(tree, graph, player);
    set_graph_weight_if_changed(graph, groups.root, root_w.max(SILENT_WEIGHT));
    set_graph_weight_if_changed(
        graph,
        groups.motion,
        set.movement.motion_weight.weight().max(SILENT_WEIGHT),
    );
    set_graph_weight_if_changed(
        graph,
        groups.transition,
        set.movement.transition_weight.weight().max(SILENT_WEIGHT),
    );
    set_graph_weight_if_changed(graph, groups.walk, walk_w.max(SILENT_WEIGHT));
    set_graph_weight_if_changed(graph, groups.run, run_w.max(SILENT_WEIGHT));
    set_graph_weight_if_changed(graph, groups.walk_forward, fwd_w.max(SILENT_WEIGHT));
    set_graph_weight_if_changed(graph, groups.walk_backward, bwd_w.max(SILENT_WEIGHT));
    for &(node, leaf_weight) in &set.movement.leaf_weights {
        set_weight_if_changed(&mut *player, node, normal_weight(leaf_weight));
    }
}

/// The weights of a set's clips from their tweens, advanced a frame (`WeightTween::Update`). Bevy's blend weighs by a
/// ratio, as the exe's normal tree does, so the weights need not total anything; a clip flagged override (`kinds`, the
/// graph's) is played at its entry's own weight where the graph's nodes weigh the override clips (`has_override_mix`,
/// [`sync_overrides_mix`]) or via [`layer_weight`] otherwise.
pub(super) fn advance_weights_mut(
    set: &mut Mut<'_, ClipSet>,
    player: &mut Mut<'_, AnimationPlayer>,
    kinds: &ClipKinds,
    has_override_mix: bool,
    dt: f32,
) {
    advance_weights_inner(set.reborrow(), player.reborrow(), kinds, has_override_mix, dt);
}

#[cfg(test)]
pub(super) fn advance_weights(set: &mut ClipSet, player: &mut AnimationPlayer, kinds: &ClipKinds, dt: f32) {
    advance_weights_inner(set, player, kinds, false, dt);
}

fn advance_weights_inner<S, P>(mut set: S, mut player: P, kinds: &ClipKinds, has_override_mix: bool, dt: f32)
where
    S: DerefMut<Target = ClipSet>,
    P: DerefMut<Target = AnimationPlayer>,
{
    if set.movement.enabled {
        let movement_moving = set.movement.tree_weight != WeightTween::at(set.movement.tree_weight.weight())
            || set.movement.motion_weight != WeightTween::at(set.movement.motion_weight.weight())
            || set.movement.transition_weight != WeightTween::at(set.movement.transition_weight.weight());
        if movement_moving {
            set.movement.tree_weight.update(dt);
            set.movement.motion_weight.update(dt);
            set.movement.transition_weight.update(dt);
        }
    }
    // The tweens are stepped only while one of them moves, so a set at rest is read and not marked changed.
    if set.tree_tweens.values().any(|t| *t != WeightTween::at(t.weight())) {
        for tween in set.tree_tweens.values_mut() {
            tween.update(dt);
        }
    }
    if set.tweens.values().any(|t| *t != WeightTween::at(t.weight())) {
        for tween in set.tweens.values_mut() {
            tween.update(dt);
        }
    }
    let set = &*set;
    let hierarchical_leaves = set.movement.enabled && !set.movement.leaf_weights.is_empty();
    let shared_main = set.main.filter(|&main| set.shares.iter().any(|s| s.node == main));
    let mut tree_weight = 1.0;
    for (&node, tween) in &set.tweens {
        if hierarchical_leaves && set.movement.leaf_weights.iter().any(|&(n, _)| n == node) {
            continue;
        }
        let weight = tween.weight();
        if Some(node) == shared_main {
            tree_weight = weight;
        } else {
            let root_weight = set.node_tree_weight(node);
            set_weight_if_changed(
                &mut player,
                node,
                tween_target_weight(kinds, node, weight, root_weight, has_override_mix),
            );
        }
    }
    if !hierarchical_leaves && set.main.is_some() {
        for s in &set.shares {
            set_weight_if_changed(&mut player, s.node, share_weight(s.leaf, s.share, tree_weight));
        }
    }
}

/// Apply the controller's overlay after the base and movement weights. Where the creature's graph weighs its override
/// clips by its own nodes (`has_override_mix`), an override clip takes its entry's own weight and
/// [`sync_overrides_mix`] gives its node the override share.
pub(crate) fn apply_override(
    mut player: impl DerefMut<Target = AnimationPlayer>,
    kinds: &ClipKinds,
    has_override_mix: bool,
    node: AnimationNodeIndex,
    weight: f32,
) {
    let target = if has_override_mix && kinds.of(node) == Sampling::Override {
        weight.max(0.0)
    } else {
        kinds.layer_weight(node, weight)
    };
    set_weight_if_changed(&mut player, node, target);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the row a transition clip is filed under in its tree's map; no test reads the row.
    const TRANSITION_ROW: i32 = 56;

    /// When the movement tree's clips are collected, the animation shall count the tree among the normal clips at the
    /// greatest path weight of its clips, a clip's own weight times each group's above it up to the root's: a walk and
    /// a run at half each count the tree at half, a transition clip counts through the transition group while it is
    /// played, and a root of no weight counts for nothing. [ModelAnimationTree::CollectActiveClips 0x008149D0,
    /// ModelAnimationTree.cpp:615-621 and 665-670]
    #[test]
    fn collect_active_clips_0x008149d0_the_movement_trees_root_is_its_greatest_clip_path() {
        let mut graph = AnimationGraph::new();
        let layers = Layers::new_for_creature(&mut graph);
        let groups = MovementTreeGroups::new(&mut graph, layers.base);
        let [walk, run, start] = [groups.walk_forward, groups.run, groups.transition]
            .map(|group| graph.add_clip(Handle::default(), 1.0, group));
        let mut tree = MovementTreeNodes::new(groups);
        tree.transitions.insert(TRANSITION_ROW, (start, String::new()));
        let mut player = AnimationPlayer::default();
        let mut set = ClipSet::new();

        set.activate_motion(false, Duration::ZERO);
        set.set_movement_group_state((1.0, 0.0, 1.0, 0.0), &[(walk, 1.0)]);
        assert_eq!(set.movement_root_weight(&tree, &graph, &player), 1.0, "a walk alone");
        set.set_movement_group_state((0.5, 0.5, 1.0, 0.0), &[(walk, 1.0), (run, 1.0)]);
        assert_eq!(
            set.movement_root_weight(&tree, &graph, &player),
            0.5,
            "a walk and a run at half each"
        );
        // The walk's path is 1 x 1 x 0.25, the run's 0.5 x 0.75.
        set.set_movement_group_state((0.25, 0.75, 1.0, 0.0), &[(walk, 1.0), (run, 0.5)]);
        assert_eq!(
            set.movement_root_weight(&tree, &graph, &player),
            0.375,
            "the greater of the two paths"
        );

        // The transition group in and the motion group out: the transition clip counts, once the player plays it.
        set.activate_transition_group(false, Duration::ZERO);
        set.tweens.insert(start, WeightTween::at(0.25));
        assert_eq!(
            set.movement_root_weight(&tree, &graph, &player),
            0.0,
            "a transition clip not played"
        );
        player.start(start);
        assert_eq!(set.movement_root_weight(&tree, &graph, &player), 0.25);

        set.movement.tree_weight = WeightTween::at(0.0);
        assert_eq!(
            set.movement_root_weight(&tree, &graph, &player),
            0.0,
            "a root of no weight"
        );
    }

    /// When a clip's weight is taken up through its parents, the animation shall multiply it by each parent's weight
    /// in turn only while it is above 0. [ModelAnimationTree::CollectActiveClips 0x008149D0,
    /// ModelAnimationTree.cpp:617-621: `while (pathWeight > 0.0f && parent != ~0u)`]
    #[test]
    fn collect_active_clips_0x008149d0_a_path_weight_is_multiplied_on_only_while_above_zero() {
        assert_eq!(path_weight(1.0, &[0.5, 0.5]), 0.25);
        assert_eq!(path_weight(0.0, &[2.0]), 0.0);
        assert_eq!(path_weight(1.0, &[0.0, 4.0]), 0.0);
        assert_eq!(path_weight(1.0, &[-1.0, -1.0]), -1.0);
    }

    /// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0, `AnimBase.cpp:1565-1589`) tweens both the clip leaves and the
    /// old/new non-movement tree roots when switching trees, and `ModelAnimationTree::CollectActiveClips` (0x008149D0,
    /// `ModelAnimationTree.cpp:582-670`) + `Object::BuildClipLists` (0x0054D4B0, `Object.cpp:4048-4075`) weigh each
    /// normal clip by `leaf_weight * root_weight`.
    /// - First play in a tree keeps its root at `1.0` (`AnimationTree::CreateInstance` 0x00813510, `:315-319`).
    /// - Cross-tree crossfade between previously used trees yields `(1 - t)^2 : t^2` shares.
    /// - Same-tree crossfade keeps the shared tree root at `1.0`, yielding `(1 - t) : t` shares.
    /// - Additive and override clips in a tree whose root weight is `0.0` contribute `0.0` (`:582`), and
    ///   `fade_in_tree_if_silent` (`AnimBase::FadeInTreeIfSilent` 0x00A5F250) fades a silent tree's root back up.
    #[test]
    fn play_current_animation_0x00a5f9c0_cross_tree_crossfade_squares_shares_while_same_tree_stays_linear() {
        use paragon_core::animation::playing::PlayingRows;

        const BLEND: Duration = Duration::from_secs(1);
        let pause_a = AnimationNodeIndex::new(1);
        let idle_a = AnimationNodeIndex::new(2);
        let swing_b = AnimationNodeIndex::new(3);
        let additive_a = AnimationNodeIndex::new(4);
        let override_a = AnimationNodeIndex::new(5);

        let mut kinds = ClipKinds::default();
        kinds.insert(additive_a, Sampling::Additive);
        kinds.insert(override_a, Sampling::Override);

        let mut set = ClipSet::new();
        set.set_node_tree(pause_a, "hm_base");
        set.set_node_tree(idle_a, "hm_base");
        set.set_node_tree(swing_b, "mh_o_cbt");
        set.set_node_tree(additive_a, "hm_base");
        set.set_node_tree(override_a, "hm_base");

        let mut rows = PlayingRows::default();
        let mut player = AnimationPlayer::default();

        // 1. First play in "hm_base" over a non-zero blend does not fade the tree root from 0.
        set.play(&mut rows, &mut player, 1, pause_a, BLEND).repeat();
        advance_weights(&mut set, &mut player, &kinds, 0.25);
        assert!(
            (player.animation(pause_a).unwrap().weight() - 0.25).abs() < 1e-5,
            "first play leaf weight is t * 1.0, not t^2: {}",
            player.animation(pause_a).unwrap().weight()
        );
        advance_weights(&mut set, &mut player, &kinds, 0.75);
        assert!((player.animation(pause_a).unwrap().weight() - 1.0).abs() < 1e-5);

        // 2. Same-tree crossfade (pause_a -> idle_a, both in "hm_base") stays linear: (1 - t) : t.
        set.play(&mut rows, &mut player, 2, idle_a, BLEND);
        advance_weights(&mut set, &mut player, &kinds, 0.25);
        let w_pause = player.animation(pause_a).unwrap().weight();
        let w_idle = player.animation(idle_a).unwrap().weight();
        assert!((w_pause - 0.75).abs() < 1e-5, "same-tree outgoing: {w_pause}");
        assert!((w_idle - 0.25).abs() < 1e-5, "same-tree incoming: {w_idle}");
        advance_weights(&mut set, &mut player, &kinds, 0.75);

        // 3. Switch to "mh_o_cbt" and complete the fade so "hm_base" root reaches 0.0 (and "mh_o_cbt" is at 1.0).
        set.play(&mut rows, &mut player, 107, swing_b, BLEND);
        advance_weights(&mut set, &mut player, &kinds, 1.0);
        assert_eq!(set.node_tree_weight(pause_a), 0.0);
        assert_eq!(set.node_tree_weight(swing_b), 1.0);

        // Additive and override clips in the silent "hm_base" tree contribute 0 while its root weight is 0.
        set.play_beside(&mut player, additive_a, Duration::ZERO);
        set.play_beside(&mut player, override_a, Duration::ZERO);
        advance_weights(&mut set, &mut player, &kinds, 0.0);
        assert_eq!(player.animation(additive_a).unwrap().weight(), 0.0);
        assert_eq!(player.animation(override_a).unwrap().weight(), 0.0);

        // 4. Cross-tree crossfade ("mh_o_cbt" -> "hm_base"): both roots and leaves tween, yielding (1 - t)^2 : t^2.
        set.play(&mut rows, &mut player, 1, pause_a, BLEND).repeat();
        advance_weights(&mut set, &mut player, &kinds, 0.25);
        let w_swing = player.animation(swing_b).unwrap().weight();
        let w_pause = player.animation(pause_a).unwrap().weight();
        let expected_out = 0.75 * 0.75; // (1 - t)^2 = 0.5625
        let expected_in = 0.25 * 0.25; // t^2 = 0.0625
        assert!(
            (w_swing - expected_out).abs() < 1e-5,
            "cross-tree outgoing weight must be (1-t)^2={expected_out}, got {w_swing}"
        );
        assert!(
            (w_pause - expected_in).abs() < 1e-5,
            "cross-tree incoming weight must be t^2={expected_in}, got {w_pause}"
        );
        let share_swing = w_swing / (w_swing + w_pause);
        let share_pause = w_pause / (w_swing + w_pause);
        assert!((share_swing - 0.9).abs() < 1e-5, "share_swing={share_swing}");
        assert!((share_pause - 0.1).abs() < 1e-5, "share_pause={share_pause}");

        // Finish fade back to "hm_base", then verify FadeInTreeIfSilent restores a silent tree for an override clip.
        advance_weights(&mut set, &mut player, &kinds, 0.75);
        assert_eq!(set.node_tree_weight(swing_b), 0.0);
        let override_b = AnimationNodeIndex::new(6);
        kinds.insert(override_b, Sampling::Override);
        set.set_node_tree(override_b, "mh_o_cbt");
        set.fade_in_tree_if_silent(override_b, BLEND);
        set.play_beside(&mut player, override_b, BLEND);
        advance_weights(&mut set, &mut player, &kinds, 0.5);
        assert!(set.node_tree_weight(override_b) > 0.0);
        assert!(player.animation(override_b).unwrap().weight() > 0.0);
    }
}
