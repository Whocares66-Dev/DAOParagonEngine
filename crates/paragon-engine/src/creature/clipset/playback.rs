use std::time::Duration;

use bevy::animation::{ActiveAnimation, AnimationPlayer, RepeatAnimation, graph::AnimationNodeIndex};
use bevy::prelude::*;
use paragon_core::animation::clip_set::WeightTween;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::game::Data;

use super::{ClipSet, DONE_BLEND, MOVEMENT_ANIMATION, Next};

impl ClipSet {
    /// The set's animation table as [`Data`], if one was attached.
    fn table_ref(&self) -> Option<&dyn Data> {
        self.table.as_ref().map(|t| t.0.as_ref() as &dyn Data)
    }

    /// Plays the animation table's `row` as the main clip, `node` its clip, fading out the one before it over `blend`
    /// (zero: at once), the row recorded in the body's `rows` (`AnimBase::SetCurrentAnimation` 0x00A5FCC0, core's
    /// [`PlayingRows::play`], which says whether the clip starts again) and shown ([`show`](Self::show)).
    pub fn play<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        let restart = rows.play(row, self.table_ref()); // PlayOnAnimBase's call at 0x00695932
        self.show(player, row, node, blend, restart)
    }

    /// Part of `AnimBase::PlayCurrentAnimation` (0x00A5F9C0): the row recorded already shown as the main clip, `node`
    /// its clip, the one before faded out over `blend`; a clip not started again (`restart` false: a looping row
    /// that was already the current one in the same tree, the return at 0x00A5FA21) goes on as it was. It does not
    /// loop unless the caller asks; what was asked of [`ClipSet::then`] for the clip before is let go.
    pub fn show<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
        restart: bool,
    ) -> &'p mut ActiveAnimation {
        if row != MOVEMENT_ANIMATION {
            if self.movement.enabled {
                self.fade_movement_tree(blend);
            } else {
                self.release_movement_leaves(player, node, blend);
            }
        }
        self.next.clear();
        self.play_node_leaving(player, row, node, blend, blend, restart)
    }

    /// The row a creature restored from a save was saved looping, `node` its clip, played as the main clip over `blend`
    /// (`CCObject::LoadFromStruct` 0x00698ED0), the rows recorded as core's
    /// [`load_saved`](paragon_core::animation::playing::PlayingRows::load_saved) has it: made the next row, then
    /// played. It does not loop unless the caller asks.
    pub fn load_saved<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        let restart = rows.load_saved(row, self.table_ref());
        self.show(player, row, node, blend, restart)
    }

    /// A clip the movement controller plays as its tree's own (a cycle): recorded as the movement tree,
    /// [`MOVEMENT_ANIMATION`]. A transition clip (a start, a stop, a standing turn) is
    /// [`play_transition`](Self::play_transition)'s.
    pub fn play_movement<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.play(rows, player, MOVEMENT_ANIMATION, node, blend)
    }

    /// Part of `MovementAnimController::EnterIdle` (0x00A6ABF0): the pause on the clip set, as core's
    /// [`enter_idle`](paragon_core::ai::movement::transition::enter_idle) rules: where the current animation is the
    /// movement tree (+0x13C 0, the test before the call at 0x00A6AC81), the pause (row 1, `pause` its clip) is played
    /// over `blend` (the tree's, +0x50) and made the next animation too (+0x140 = 1, 0x00A6ACA8, whatever the play's
    /// own `SetCurrentAnimation` read for it); any other animation the creature plays is left as it is.
    ///
    /// Left:
    /// - the null lean controller (+0x14, 0x00A6AC1B): the lean is a field of core's movement controller, always there;
    ///   its reset (0x00A6AC1D) is the controller's (`MovementController::hard_stop`, the walk's idle and stopping
    ///   frames);
    /// - the empty clip and tree names, the speed 1 and the start 0 handed to `SetCurrentAnimation` (0x00A6AC32 on): a
    ///   play here starts the row's clip from its start at speed 1 ([`play`](Self::play));
    /// - the tree's weight to 0 over the blend (slot 0x88 at 0x00A6ACD5) and `DeactivateWhenFaded` (0x00A69DF0): the
    ///   clip set weighs clips, not trees. The movement tree's clip is the main one, which the pause's play fades out
    ///   over the same blend; over another animation the tree's clip was faded by that animation's play. The tree's
    ///   weights are zeroed by core's `MovementController::set_move_weights`.
    pub fn enter_idle<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        pause: AnimationNodeIndex,
        blend: Duration,
    ) -> Option<&'p mut ActiveAnimation> {
        let idle = paragon_core::ai::movement::transition::enter_idle(rows.current())?;
        // Movement's `EnterIdle` fades out only the main movement leaf here while `play_loops` stops any secondary
        // locomotion leaves together via `StopClipGroup` (`StopLeafClips` 0x00A69AA0).
        let restart = rows.play(idle.row, self.table_ref());
        self.next.clear();
        if self.movement.enabled {
            self.fade_movement_tree(blend);
        }
        let active = self.play_node_leaving(player, idle.row, pause, blend, blend, restart);
        rows.set_next(idle.next);
        Some(active)
    }

    /// `MovementAnimController::PlayTransition` (0x00A6A300) once the transition clip at `node` is found: the clip is
    /// played up to weight 1 over `blend` (the tree's, +0x50; the animation base's slot 0x58 at 0x00A6A388) and the
    /// tree handed to it as [`play_transition`](paragon_core::ai::movement::transition::play_transition) rules, by the
    /// weight of the next animation (+0x140), `next` its clip where the creature has one:
    /// - the movement tree's row 0 is made the current animation once, or twice with the next animation wholly in
    ///   (0x00A6A417 and 0x00A6A744), which leaves row 0 the previous one too;
    /// - the next animation is set to 0 over `blend` (`SetWeightById` 0x00A5C840 at 0x00A6A6CE);
    /// - the animation that was current goes out over `blend` or at the rate
    ///   [`LEFT_ANIMATION_RATE`](paragon_core::ai::movement::transition::LEFT_ANIMATION_RATE).
    ///
    /// The tree's `Motion` weight to 0 and its `Transition` weight to 1 over the blend (0x00A6A795, 0x00A6A7B8, after
    /// `ActivateTree` 0x00A69CC0) are the main clip changing hands here: the transition clip is the main one, and the
    /// move's cycles are weighed by their shares of it.
    ///
    /// Left:
    /// - the `FindBlendCurve` (0x00A5F350) branches at 0x00A6A44A, 0x00A6A571 and 0x00A6A689, with their
    ///   `SetBlendCurveById`, `SetRootBlendCurveById` and slot 0x84 calls: no curve is found in the shipped game
    ///   (`play_transition`). The exe chooses the pair's first row by `GetWeight` (0x00A5EFA0) of the tree's nodes:
    ///   with `Motion` over 0.999999, row 0x46 where `Run` is over it too (0x00A6A517), else, with `Walk` over it, row
    ///   0x38 where `WalkForward` weighs more than `WalkBackward` and 0x37 where not (0x00A6A56B, 0x00A6A56F); with
    ///   `Motion` under it, the transition row held before (0x00A6A688). Each pair's curve is null, and the path goes
    ///   to the tail (0x00A6A6B9);
    /// - `SetRootWeightById` (0x00A5F2A0 at 0x00A6A6E6): a clip here has one weight, its root's with it;
    /// - the fade of the left animation's tree and the rise of the empty-named one (`PlayCurrentAnimation` 0x00A5FBD4,
    ///   0x00A5FBF5): the clip set weighs clips, not trees.
    pub fn play_transition<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
        next: Option<AnimationNodeIndex>,
    ) -> &'p mut ActiveAnimation {
        use paragon_core::ai::movement::transition::{LEFT_ANIMATION_RATE, LeftFade, play_transition};
        let next_row = rows.next();
        // The next animation's clip: the main one where the current animation is its own next (a loop), else the
        // caller's; row 0 has none (`GetWeightById` 0x00A5F810 answers 0 for it).
        let next = match next_row {
            MOVEMENT_ANIMATION => None,
            row if row == rows.current() => self.main,
            _ => next,
        };
        let next_weight = next.map_or(0.0, |n| self.weight_of(player, n));
        let handover = play_transition(rows.current(), next_row, next_weight);
        for _ in 0..handover.records {
            rows.play(MOVEMENT_ANIMATION, self.table_ref());
        }
        // The next animation to 0 over the tree's blend (0x00A6A6CE), and its tree root to 0 (`SetRootWeightById`
        // 0x00A5F2A0 at 0x00A6A6E6); the main clip's fade is the play's below.
        if let Some(next) = next.filter(|&n| Some(n) != self.main && n != node) {
            self.release_active(player, next, blend);
            if let Some(tree) = self.node_trees.get(&next).cloned() {
                self.tree_tweens
                    .entry(tree)
                    .or_insert_with(|| WeightTween::at(1.0))
                    .set_linear(0.0, blend);
            }
        }
        let left = match handover.left {
            LeftFade::Tree => blend,
            LeftFade::Animation => Duration::from_secs_f32(1.0 / LEFT_ANIMATION_RATE),
        };
        if self.movement.enabled {
            self.activate_transition_group(self.movement.combat, blend);
        } else {
            self.release_movement_leaves(player, node, left);
        }
        self.next.clear();
        self.play_node_leaving(player, MOVEMENT_ANIMATION, node, blend, left, true)
    }

    /// A clip's weight as the animation base answers it (`AnimBase::GetWeight` 0x00A5EFA0): its tween's, 0 for a clip
    /// not played.
    fn weight_of(&self, player: &AnimationPlayer, node: AnimationNodeIndex) -> f32 {
        player
            .animation(node)
            .map_or(0.0, |a| self.tweens.get(&node).map_or(a.weight(), WeightTween::weight))
    }

    /// The clip itself: the main one replaced, the one before faded out over `left`, the new one taken up over `blend`;
    /// the main clip not `restart`ed goes on as it was.
    fn play_node_leaving<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
        left: Duration,
        restart: bool,
    ) -> &'p mut ActiveAnimation {
        if !restart && self.main == Some(node) && player.animation(node).is_some() {
            self.shares.clear();
            return player.animation_mut(node).expect("checked above");
        }
        // `AnimBase::PlayCurrentAnimation` (0x00A5F9C0, `AnimBase.cpp:1565-1589`): when the new clip's root tree
        // differs from the previous main clip's root tree, fade the new tree root to `1.0` over `blend` and the
        // previous tree root to `0.0` over `left`. Newly used non-movement trees start at `1.0`
        // (`AnimationTree::CreateInstance` 0x00813510, `AnimationTree.cpp:315-319`), so the first play does not fade
        // its root from `0.0`.
        let prev_tree = self.main.and_then(|old| self.node_trees.get(&old).cloned());
        let cur_tree = (row != MOVEMENT_ANIMATION)
            .then(|| self.node_trees.get(&node).cloned())
            .flatten();
        if prev_tree != cur_tree {
            if let Some(cur) = cur_tree {
                self.tree_tweens
                    .entry(cur)
                    .or_insert_with(|| WeightTween::at(1.0))
                    .set_linear(1.0, blend);
            }
            if let Some(prev) = prev_tree {
                self.tree_tweens
                    .entry(prev)
                    .or_insert_with(|| WeightTween::at(1.0))
                    .set_linear(0.0, left);
            }
        } else if cur_tree.is_some() {
            // `AnimBase::PlayAnimationByName` (0x00A5F860, `AnimBase.cpp:1507-1510`): recover a tree whose root was
            // zeroed earlier even if the same tree is re-entered.
            self.fade_in_tree_if_silent(node, blend);
        }
        // The clip before it is let go and this one taken up, both over the blend, from the weights they have
        // (0x00A5F9C0: `SetWeightById(previous, 0, blend)`, the node's own `SetLinear(1, blend)`).
        // When hierarchical movement blending owns `old`, the tree/motion group fades all leaves uniformly together.
        if let Some(old) = self.main.replace(node)
            && old != node
            && !(self.movement.enabled && self.movement_leaves.contains(&old))
        {
            self.release_active(player, old, left); // the previous clip to 0 over the blend, 0x00A5F9C0
        }
        self.shares.clear();
        self.releasing.retain(|&n| n != node);
        self.tweens
            .entry(node)
            .or_insert_with(|| WeightTween::at(WeightTween::START))
            .set_linear(1.0, blend);
        // Movement plays tree 0, which never matches a clip's own row (0x00696CB2).
        self.pending_done = (row != MOVEMENT_ANIMATION).then_some(row);
        self.ended_early = false;
        // A node played again keeps no repeat mode nor speed of its last play.
        let active = player.start(node);
        active.set_repeat(RepeatAnimation::Never).set_speed(1.0);
        active
    }

    /// `AnimBase::PlayAnimationById` (0x00A5E670) for a clip played beside the main one (an animation request,
    /// `CCObject::UpdateMovement` 0x00697C90): rises to 1 over `blend` from its existing tween weight (or 0 when first
    /// played), matching `ModelAnimationTree::PlayNode` (0x00813D70) + `WeightTween::SetLinear` (0x00815130). Its root
    /// motion's start with the byte set is core's
    /// [`begin_root_motion`](paragon_core::animation::play::begin_root_motion), which the caller asks.
    pub fn play_beside<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.releasing.retain(|&n| n != node);
        let tween = self
            .tweens
            .entry(node)
            .or_insert_with(|| WeightTween::at(WeightTween::START));
        tween.set_linear(1.0, blend);
        let tween_weight = tween.weight();
        let start_weight = if self.node_tree_weight(node) <= 0.0 {
            0.0
        } else {
            tween_weight
        };
        let active = player.start(node);
        active.set_weight(start_weight);
        active
    }

    pub(crate) fn overlays(&self) -> &[(AnimationNodeIndex, i32)] {
        &self.overlays
    }

    /// Registers a non-looping beside/request clip so `finish_overlays` cleans it up once finished.
    pub(crate) fn track_overlay(&mut self, node: AnimationNodeIndex, row: i32) {
        self.overlays.retain(|&(n, _)| n != node);
        self.overlays.push((node, row));
    }

    pub(crate) fn play_overlay(
        &mut self,
        player: &mut AnimationPlayer,
        node: AnimationNodeIndex,
        row: i32,
        blend: f32,
    ) {
        self.play_beside(player, node, Duration::from_secs_f32(1.0 / blend))
            .set_repeat(RepeatAnimation::Never)
            .set_speed(1.0);
        self.overlays.retain(|&(n, _)| n != node);
        self.overlays.push((node, row));
    }

    /// Done of a clip played beside the main one. Clear its weight immediately and stop its attached sounds.
    pub fn finish_overlay(&mut self, player: &mut AnimationPlayer, node: AnimationNodeIndex) {
        self.overlays.retain(|&(n, _)| n != node);
        if self.main == Some(node) {
            return;
        }
        if let Some(tween) = self.tweens.get_mut(&node) {
            paragon_core::game::performing::fade_out_finished_animation(tween);
        }
        self.releasing.retain(|&n| n != node);
        if player.animation(node).is_some() {
            player.stop(node);
            self.release_attachments(node);
        }
    }

    /// The main clip at `node` reached its BlendStart mark (`CCObject::OnAnimEventBlendStart` 0x00696BD0 on a normal
    /// clip, which is that clip's Done): its Done is raised now, while it still plays, so the next row blends in over
    /// it. A mark of any other clip does nothing here: a clip played over the body fades by its own layer's weight
    /// (scripting/performer/combat_moves.rs), and a clip that is not the main one is not the row playing (the body's
    /// `rows`).
    pub fn end_at_blend_start(&mut self, node: AnimationNodeIndex, rows: &PlayingRows) {
        if self.main == Some(node) && rows.current() != MOVEMENT_ANIMATION {
            self.ended_early = true;
        }
    }

    /// Part of `AnimBase::ReleaseClipAttachments` (0x00A603C0) (the clip's release recorded) for the clip at `node`:
    /// the sounds its events kept are let go with the clips [`take_released`](Self::take_released) gives.
    pub fn release_attachments(&mut self, node: AnimationNodeIndex) {
        self.released.push(node);
    }

    /// `AnimBase::StopClipGroup` (0x00A60740), which `MovementAnimController::StopLeafClips` (0x00A69AA0, slot 0x70)
    /// calls on the movement loops: the clips are stopped on their tree together (the model's slot 0x44, the call at
    /// 0x00A6078E: each node leaves the player), then the sounds each one's events kept are let go in the group's order
    /// (`ReleaseClipAttachments` 0x00A603C0, the loop at 0x00A607A1), as
    /// [`release_attachments`](Self::release_attachments) does. The tree is the first clip's (`FindTreeNameForClip`
    /// 0x00A5E730, 0x00A6077C); a node is a clip on the creature's graph, so it always has one.
    ///
    /// Not ported: the answers of false for a base with no model (0x00A60753) or no animation system (0x00A60765),
    /// which a creature with a clip set and a player never is; the `s_default` name for an index past the group's end
    /// (0x00A607A6), which the loop's own bound (0x00A607E7) rules out; and the bool the tree's stop answers
    /// (0x00A607EE), which `StopLeafClips`, the only caller, drops (0x00A69AC6).
    pub fn stop_clip_group(&mut self, player: &mut AnimationPlayer, clips: &[AnimationNodeIndex]) {
        for &node in clips {
            player.stop(node);
        }
        for &node in clips {
            self.release_attachments(node);
        }
    }

    /// The clips let go since the last call, whose attached sounds are to be released
    /// (`AnimBase::ReleaseClipAttachments` 0x00A603C0: each kept event stopped, with the 400 ms fade of `StopEvent`
    /// 0x005BE650).
    pub fn take_released(&mut self) -> Vec<AnimationNodeIndex> {
        std::mem::take(&mut self.released)
    }

    /// Visits the pending releases and keeps their buffer for the next frame.
    pub(crate) fn with_released(&mut self, handle: impl FnOnce(&[AnimationNodeIndex])) {
        if !self.released.is_empty() {
            let mut released = self.take_released();
            handle(&released);
            released.clear();
            self.released = released;
        }
    }

    /// The main clip.
    pub fn main(&self) -> Option<AnimationNodeIndex> {
        self.main
    }

    /// What the main clip hands to when it is done (its TransitionTo, 0x00696C50); replaces what was asked before.
    pub fn then(&mut self, next: Next) {
        self.next.clear();
        self.next.push(next);
    }

    /// Done of a body that draws no object (`CCObject::OnAnimEventAnimationDone` 0x00696C50, its `Play` of
    /// `GetNextAnimation` at 0x00696CEB): the body's next row as the clip ends played at the blend 3.0, its clip the
    /// one [`then`](Self::then) or [`and_then`](Self::and_then) gave for that row. The remaining clips stay queued.
    pub(super) fn play_next(
        &mut self,
        rows: &mut PlayingRows,
        player: &mut AnimationPlayer,
        random: Option<&mut paragon_core::random::Randoms>,
    ) {
        if self.next.is_empty() || !self.done(player) {
            return;
        }
        let row = rows.next();
        let play = paragon_core::animation::play::play_body(
            rows,
            self.table_ref(),
            row,
            1.0,
            paragon_core::animation::clip_end::DONE_BLEND,
            0,
            random,
        );
        let Some(at) = self.next.iter().position(|n| n.row == row) else {
            self.next.clear();
            return;
        };
        let next = self.next.remove(at);
        self.next.drain(..at);
        if next.row != MOVEMENT_ANIMATION {
            self.release_movement_leaves(player, next.node, DONE_BLEND);
        }
        let active = self.play_node_leaving(player, next.row, next.node, DONE_BLEND, DONE_BLEND, play.restart);
        active.set_speed(play.speed);
        if next.repeat {
            active.repeat();
        }
    }

    /// What follows what [`then`](Self::then) asked: a one-shot's TransitionTo is itself a one-shot with its own (an
    /// enter clip on to its loop).
    pub fn and_then(&mut self, next: Next) {
        self.next.push(next);
    }

    /// Whether the main clip is done: not looping, and played to its end, or gone from the player (the Done rule's
    /// test).
    pub fn done(&self, player: &AnimationPlayer) -> bool {
        self.main
            .is_some_and(|m| self.ended_early || player.animation(m).is_none_or(ActiveAnimation::is_finished))
    }
}

/// `AnimBase::StopAnimation` (0x00A606B0) on a creature (its animation set's slot 25, +0x64; the cutscene actor's
/// `RemoveAnimation` 0x007CE290 calls it on its mapped creature at 0x007CE2CD and on its own set at 0x007CE31E): `clip`
/// is the stopped clip's name (its animation tree node's), `node` the clip it plays as. In the exe's order:
/// - the root motion is reset where it holds that clip (core's `RootMotion::stop_animation`, by the row's name in the
///   set's table); a reset root motion runs nothing, so the component goes, as at the clip's end;
/// - the clip is stopped on its tree (the model's slot 0x24, `StopAnimationNode`, at 0x00A60723): the node leaves the
///   player;
/// - the sounds its events kept are let go (`ReleaseClipAttachments` 0x00A603C0, called at 0x00A6072A), with the clips
///   a play lets go ([`ClipSet::release_attachments`]).
///
/// The tree is the one the caller gives, or the clip's own (`FindTreeNameForClip` 0x00A5E730) where it gives none; the
/// stop and the release run only where there is one (0x00A60716). A node is a clip on the creature's graph, so it
/// always has its tree.
pub fn stop_animation(creature: &mut EntityWorldMut, clip: &str, node: AnimationNodeIndex) {
    let table = creature.get::<ClipSet>().and_then(|s| s.table.clone());
    if let Some(table) = table {
        let entity = creature.id();
        creature.world_scope(|world| {
            crate::creature::root_motion::write_record(world, entity, |record| {
                record.stop_animation(table.0.as_ref(), clip);
            });
        });
    }
    if let Some(mut player) = creature.get_mut::<AnimationPlayer>() {
        player.stop(node);
    }
    if let Some(mut set) = creature.get_mut::<ClipSet>() {
        set.release_attachments(node);
    }
}
