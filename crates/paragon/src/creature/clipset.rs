//! A creature's clip set: what the exe's animation set (AnimBase) holds, in Bevy's terms, in place of Bevy's
//! `AnimationTransitions` (review of #368, finding 3; #385).
//!
//! It owns which clip is the main one, every node's weight tween (the exe's `WeightTween`, kept in the node's entry
//! between plays: [`WeightTween`]), the shares of the clips played together under the main one, and where the Done rule
//! is raised. The rows the game reads (core's [`PlayingRows`]: the current, the previous and the next) are the rules'
//! own, a component of the object the creature's drawing draws ([`rows_holder`]): each play records its row there,
//! handed the rows by its caller (`&mut`, at once, as `SetCurrentAnimation` 0x00A5FCC0 records it within the play), and
//! the readers of the rows read them there ([`Rows`], [`RowsMut`]). The rows come and go with the set: a set put on a
//! drawing brings the rows it was made with (or a body's first, [`PlayingRows::default`]) to the drawing's object, and
//! a set taken off takes them away ([`ClipSet`]'s hooks; [`take_rows`] and [`put_rows`] for a drawing made to draw
//! another object).
//!
//! Done: the rule is core's (`paragon_core::animation::clip_end::clip_done`), raised once a play when the main clip ends
//! (in Bevy "the main clip is not repeating and `is_finished()`", clip time, so it follows the play rate), or earlier at
//! the main clip's BlendStart mark ([`ClipSet::end_at_blend_start`], `CCObject::OnAnimEventBlendStart` 0x00696BD0 on a
//! normal clip). [`advance`] then applies the hand on to what a caller asked of [`ClipSet::then`], at the blend 3.0
//! ([`DONE_BLEND`]). A clip's play clears what was asked for the clip before it. A death's clip is handed on by Done as any
//! one-shot is: the state `CCObject::OnAnimEventAnimationDone` (0x00696C50) tests is `AnimBase::GetAnimationState`
//! (0x00A5E8A0), 1 for an additive tree node and 2 for an override one, not the Animations table's State column, so a
//! death clip in the normal tree is not faded out and plays its next animation (`TransitionTo`, which
//! `SetCurrentAnimation` 0x00A5FCC0 files) at the blend 3.0, 1/3 s. The dead loop the ExecuteEffect sub-action plays
//! (`(3, 1.0, -2.0, loop)` at 0x007AB368) is a separate rule, for a creature left on a loop that is not lying.
//!
//! The play codes of the exe's blend argument (3.0 a third of a second, 2 instant, -2.0 a fifth of the clip's length) reach
//! [`ClipSet::play`] as the duration they come to: the callers say which.

use std::time::Duration;

use crate::creature::anim::ClipKinds;
use crate::scripting::objects::{Drawings, Draws};
use crate::scripting::rules;
use bevy::animation::{ActiveAnimation, AnimationPlayer, RepeatAnimation, graph::AnimationNodeIndex};
use bevy::app::{AnimationSystems, PostUpdate};
use bevy::ecs::lifecycle::HookContext;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::ecs::world::DeferredWorld;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_end::{AnimationDone, EndedClip, clip_done};
use paragon_core::animation::clip_set::{Sampling, normal_weight, share_weight};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::state::object_table::ObjectId;

/// The blend the animation set's Done plays the next clip at: the blend code 3.0, a third of a second
/// (`OnAnimEventAnimationDone` 0x00696C50).
pub const DONE_BLEND: Duration = Duration::from_nanos(333_333_333);

/// anim_base's row 1, the pause.
pub const PAUSE_ROW: i32 = 1;

pub use paragon_core::ai::movement::transition::MOVEMENT_ANIMATION;

/// What a clip hands to when it is done: a node, its row where known, whether it loops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Next {
    pub node: AnimationNodeIndex,
    pub row: i32,
    pub repeat: bool,
}

impl Next {
    /// A looping clip (the pause, a loop a one-shot enters).
    pub fn looping(node: AnimationNodeIndex, row: i32) -> Self {
        Self {
            node,
            row,
            repeat: true,
        }
    }

    /// A one-shot clip.
    pub fn once(node: AnimationNodeIndex, row: i32) -> Self {
        Self {
            node,
            row,
            repeat: false,
        }
    }
}

use paragon_core::animation::clip_set::WeightTween;

/// A creature's clip set; on the entity of its [`AnimationPlayer`]. Put on a drawing, it brings its body's rows to the
/// drawing's object ([`ClipSet::bodied`]); taken off, it takes them away ([`ClipSet::unbodied`]).
#[derive(Component, Default, Clone, Debug)]
#[component(on_insert = ClipSet::bodied, on_remove = ClipSet::unbodied)]
pub struct ClipSet {
    main: Option<AnimationNodeIndex>,
    /// The weight tween of each node played through the set, kept for good (the exe keeps it in the node's entry).
    tweens: HashMap<AnimationNodeIndex, WeightTween>,
    /// The clips being let go, stopped when their weight is out.
    releasing: Vec<AnimationNodeIndex>,
    /// The clips whose weight was set to 0 by a play since the sounds attached to them were last released (`take_released`).
    released: Vec<AnimationNodeIndex>,
    /// The install whose animation table a play reads for the next animation (none in a set made without one).
    table: Option<AnimTable>,
    /// The model the body's clips are of, whose trees a play asks before the table whether its row loops
    /// (`AnimBase::IsAnimationLooping` 0x00A5E940); none in a set made without one.
    model: Option<paragon_core::animation::BodyModel>,
    /// The clips Done is asked to hand to, in turn, when the main clip is done (0x00696C50).
    next: Vec<Next>,
    /// The shares of the clips played together under the main one (a walk and a run, the run's lean), by node: each is
    /// weighed relative to the main clip's share. Set every frame by the movement.
    shares: Vec<(AnimationNodeIndex, f32)>,
    /// The override rows' clips (the flinch, the equip overlays, the body overlay) and their weights this frame.
    overrides: Vec<(AnimationNodeIndex, f32)>,
    /// The main clip's end has raised its Done (0x00696C50), once a play: a clip's AnimationDone event comes once, at its end.
    done_raised: bool,
    /// The main clip reached its BlendStart mark as the row playing: its Done comes now, before its end.
    ended_early: bool,
}

/// The animation table a clip set's plays read (`ClipSet::with_table`): the install's
/// (`paragon_data::install_data::InstallTable`).
#[derive(Clone)]
pub struct AnimTable(pub std::sync::Arc<dyn paragon_core::world::game::Data + Send + Sync>);

impl std::fmt::Debug for AnimTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AnimTable")
    }
}

impl ClipSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// A clip set whose plays read `table` (the install's, `paragon_data::install_data::InstallTable`) for the next
    /// animation (+0x140).
    pub fn with_table(table: std::sync::Arc<dyn paragon_core::world::game::Data + Send + Sync>) -> Self {
        Self {
            table: Some(AnimTable(table)),
            ..Self::default()
        }
    }

    /// The set emptied for a cut, which plays its clips on the player itself: the table stays, and the rows, which are
    /// the object's, are left as they are, as the cutscene player never records a play
    /// ([`set_current_animation`](Self::set_current_animation)).
    pub fn cleared(&self) -> Self {
        Self {
            table: self.table.clone(),
            model: self.model,
            ..Self::default()
        }
    }

    /// The hook of a set put on a drawing (`on_insert`): the drawing's body has its rows on the object it draws
    /// ([`rows_holder`]). The rows the set was made with, carried in beside it on the drawing (a body made and its
    /// first play recorded), are moved to the object over any it had; a set brought with none gives the object a body's
    /// first rows (`AnimBase::AnimBase` 0x00A60B50) where it has none. A drawing that draws no object yet keeps them on
    /// itself until it does ([`put_rows`]).
    fn bodied(mut world: DeferredWorld, context: HookContext) {
        let drawing = context.entity;
        let Some(object) = world.get::<Draws>(drawing).map(|d| d.0) else {
            world
                .commands()
                .entity(drawing)
                .try_insert_if_new(PlayingRows::default());
            return;
        };
        let carried = world.get::<PlayingRows>(drawing).copied();
        let mut commands = world.commands();
        match carried {
            Some(rows) => {
                commands.entity(drawing).try_remove::<PlayingRows>();
                commands.entity(object).try_insert(rows);
            }
            None => {
                commands.entity(object).try_insert_if_new(PlayingRows::default());
            }
        }
    }

    /// The hook of a set taken off its drawing (`on_remove`, a despawn too): the body is gone, and its rows with it;
    /// the object has none until a body draws it again. Another drawing of the object with a set of its own (one made
    /// before the drawing it replaces is let go) keeps them.
    fn unbodied(mut world: DeferredWorld, context: HookContext) {
        let drawing = context.entity;
        let holder = rows_holder(drawing, world.get::<Draws>(drawing));
        let drawn_on = holder != drawing
            && world.get::<Drawings>(holder).is_some_and(|drawings| {
                drawings
                    .iter()
                    .any(|d| d != drawing && world.get::<ClipSet>(d).is_some())
            });
        if !drawn_on {
            world.commands().entity(holder).try_remove::<PlayingRows>();
        }
    }

    /// [`with_table`](Self::with_table) over the install's tables, for a body of `model` (none for one with no trees).
    pub fn of_install(
        install: &std::sync::Arc<daolib_sys::Index>,
        model: Option<paragon_core::animation::BodyModel>,
    ) -> Self {
        Self {
            model,
            ..Self::with_table(std::sync::Arc::new(paragon_data::install_data::InstallTable(
                install.clone(),
            )))
        }
    }

    /// The model the body's clips are of, none in a set made without one: what `AnimBase::IsAnimationLooping`
    /// (0x00A5E940, core's [`body_animation_loops`](paragon_core::animation::body_animation_loops)) asks of a row.
    pub fn model(&self) -> Option<paragon_core::animation::BodyModel> {
        self.model
    }

    /// Sets a node's weight tween to 0 over `blend` from the weight it has (`SetWeightById(node, 0, blend)`, 0x00A5F9C0), the
    /// sounds released where `AnimBase::SetWeight` (0x00A605E0, core's [`set_weight`](paragon_core::animation::clip_set::set_weight))
    /// lets them go.
    fn fade_to_zero(&mut self, node: AnimationNodeIndex, weight: f32, blend: Duration) {
        let tween = self.tweens.entry(node).or_insert_with(|| WeightTween::at(weight));
        if paragon_core::animation::clip_set::set_weight(tween, 0.0, blend) {
            // ReleaseClipAttachments, called at 0x00A60675.
            self.released.push(node);
        }
    }

    /// Plays the animation table's `row` as the main clip, `node` its clip, fading out the one before it over `blend`
    /// (zero: at once), the row recorded in the body's `rows` by
    /// [`set_current_animation`](Self::set_current_animation). It does not loop unless the caller asks; what was asked
    /// of [`ClipSet::then`] for the clip before is let go.
    pub fn play<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.set_current_animation(rows, row); // PlayOnAnimBase's call at 0x00695932
        self.play_node(player, node, blend)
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
        let table = self
            .table
            .as_ref()
            .map(|t| t.0.as_ref() as &dyn paragon_core::world::game::Data);
        rows.load_saved(row, table);
        self.play_node(player, node, blend)
    }

    /// A clip the movement controller plays as its tree's own (a cycle): recorded as the movement tree, [`MOVEMENT_ANIMATION`].
    /// A transition clip (a start, a stop, a standing turn) is [`play_transition`](Self::play_transition)'s.
    pub fn play_movement<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.play(rows, player, MOVEMENT_ANIMATION, node, blend)
    }

    /// `MovementAnimController::EnterIdle` (0x00A6ABF0) on the clip set, as core's
    /// [`enter_idle`](paragon_core::ai::movement::transition::enter_idle) rules: where the current animation is the movement
    /// tree (+0x13C 0, the test before the call at 0x00A6AC81), the pause (row 1, `pause` its clip) is played over `blend`
    /// (the tree's, +0x50) and made the next animation too (+0x140 = 1, 0x00A6ACA8, whatever the play's own
    /// `SetCurrentAnimation` read for it); any other animation the creature plays is left as it is.
    ///
    /// Left:
    /// - the null lean controller (+0x14, 0x00A6AC1B): the lean is a field of core's movement controller, always there;
    ///   its reset (0x00A6AC1D) is the controller's (`MovementController::hard_stop`, the walk's idle and stopping frames);
    /// - the empty clip and tree names, the speed 1 and the start 0 handed to `SetCurrentAnimation` (0x00A6AC32 on): a play
    ///   here starts the row's clip from its start at speed 1 ([`play`](Self::play));
    /// - the tree's weight to 0 over the blend (slot 0x88 at 0x00A6ACD5) and `DeactivateWhenFaded` (0x00A69DF0): the clip
    ///   set weighs clips, not trees. The movement tree's clip is the main one, which the pause's play fades out over the
    ///   same blend; over another animation the tree's clip was faded by that animation's play. The tree's weights are
    ///   zeroed by core's `MovementController::set_move_weights`.
    pub fn enter_idle<'p>(
        &mut self,
        rows: &mut PlayingRows,
        player: &'p mut AnimationPlayer,
        pause: AnimationNodeIndex,
        blend: Duration,
    ) -> Option<&'p mut ActiveAnimation> {
        let idle = paragon_core::ai::movement::transition::enter_idle(rows.current())?;
        let active = self.play(rows, player, idle.row, pause, blend);
        rows.set_next(idle.next);
        Some(active)
    }

    /// `MovementAnimController::PlayTransition` (0x00A6A300) once the transition clip at `node` is found: the clip is played up
    /// to weight 1 over `blend` (the tree's, +0x50; the animation base's slot 0x58 at 0x00A6A388) and the tree handed to it as
    /// [`play_transition`](paragon_core::ai::movement::transition::play_transition) rules, by the weight of the next animation
    /// (+0x140), `next` its clip where the creature has one:
    /// - the movement tree's row 0 is made the current animation once, or twice with the next animation wholly in (0x00A6A417
    ///   and 0x00A6A744), which leaves row 0 the previous one too;
    /// - the next animation is set to 0 over `blend` (`SetWeightById` 0x00A5C840 at 0x00A6A6CE);
    /// - the animation that was current goes out over `blend` or at the rate
    ///   [`LEFT_ANIMATION_RATE`](paragon_core::ai::movement::transition::LEFT_ANIMATION_RATE).
    ///
    /// The tree's `Motion` weight to 0 and its `Transition` weight to 1 over the blend (0x00A6A795, 0x00A6A7B8, after
    /// `ActivateTree` 0x00A69CC0) are the main clip changing hands here: the transition clip is the main one, and the move's
    /// cycles are weighed by their shares of it.
    ///
    /// Left:
    /// - the `FindBlendCurve` (0x00A5F350) branches at 0x00A6A44A, 0x00A6A571 and 0x00A6A689, with their `SetBlendCurveById`,
    ///   `SetRootBlendCurveById` and slot 0x84 calls: no curve is found in the shipped game (`play_transition`). The exe
    ///   chooses the pair's first row by `GetWeight` (0x00A5EFA0) of the tree's nodes: with `Motion` over 0.999999, row 0x46
    ///   where `Run` is over it too (0x00A6A517), else, with `Walk` over it, row 0x38 where `WalkForward` weighs more than
    ///   `WalkBackward` and 0x37 where not (0x00A6A56B, 0x00A6A56F); with `Motion` under it, the transition row held before
    ///   (0x00A6A688). Each pair's curve is null, and the path goes to the tail (0x00A6A6B9);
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
        // The next animation's clip: the main one where the current animation is its own next (a loop), else the caller's;
        // row 0 has none (`GetWeightById` 0x00A5F810 answers 0 for it).
        let next = match next_row {
            MOVEMENT_ANIMATION => None,
            row if row == rows.current() => self.main,
            _ => next,
        };
        let next_weight = next.map_or(0.0, |n| self.weight_of(player, n));
        let handover = play_transition(rows.current(), next_row, next_weight);
        for _ in 0..handover.records {
            self.set_current_animation(rows, MOVEMENT_ANIMATION);
        }
        // The next animation to 0 over the tree's blend (0x00A6A6CE); the main clip's fade is the play's below.
        if let Some(next) = next.filter(|&n| Some(n) != self.main && n != node)
            && let Some(active) = player.animation(next).filter(|a| !a.is_paused())
        {
            let weight = active.weight();
            if !self.releasing.contains(&next) {
                self.releasing.push(next);
            }
            self.fade_to_zero(next, weight, blend);
        }
        let left = match handover.left {
            LeftFade::Tree => blend,
            LeftFade::Animation => Duration::from_secs_f32(1.0 / LEFT_ANIMATION_RATE),
        };
        self.play_node_leaving(player, node, blend, left)
    }

    /// A clip's weight as the animation base answers it (`AnimBase::GetWeight` 0x00A5EFA0): its tween's, 0 for a clip not
    /// played.
    fn weight_of(&self, player: &AnimationPlayer, node: AnimationNodeIndex) -> f32 {
        player
            .animation(node)
            .filter(|a| !a.is_paused())
            .map_or(0.0, |a| self.tweens.get(&node).map_or(a.weight(), WeightTween::weight))
    }

    /// The clip itself: the main one replaced, the one before faded out over `blend`.
    fn play_node<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.play_node_leaving(player, node, blend, blend)
    }

    /// [`play_node`](Self::play_node) with the clip before the main one faded out over `left`.
    fn play_node_leaving<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
        left: Duration,
    ) -> &'p mut ActiveAnimation {
        // A looping clip asked for again is not restarted nor blended again (AnimBase's switch 0x00A5F9C0, returning at
        // 0x00A5FA21; the ids it compares are the same clip's here: DAOLib dev/ANIMATION.md). A one-shot always restarts.
        let looping_again = self.main == Some(node)
            && player
                .animation(node)
                .is_some_and(|a| !a.is_paused() && a.repeat_mode() == RepeatAnimation::Forever);
        if looping_again {
            self.next.clear();
            return player.animation_mut(node).expect("checked above");
        }
        // The clip before it is let go and this one taken up, both over the blend, from the weights they have
        // (0x00A5F9C0: `SetWeightById(previous, 0, blend)`, the node's own `SetLinear(1, blend)`).
        if let Some(old) = self.main.replace(node)
            && old != node
            && let Some(active) = player.animation(old)
            && !active.is_paused()
        {
            let weight = active.weight();
            self.releasing.push(old);
            self.fade_to_zero(old, weight, left); // the previous clip to 0 over the blend, 0x00A5F9C0
        }
        self.releasing.retain(|&n| n != node);
        self.tweens
            .entry(node)
            .or_insert_with(|| WeightTween::at(WeightTween::START))
            .set_linear(1.0, blend);
        self.next.clear();
        self.done_raised = false;
        self.ended_early = false;
        // A node played again keeps no repeat mode nor speed of its last play.
        let active = player.start(node);
        active.set_repeat(RepeatAnimation::Never).set_speed(1.0);
        active
    }

    /// A play recorded in the game's rows (`AnimBase::SetCurrentAnimation` 0x00A5FCC0, which every play of the exe goes
    /// through, whether or not the clip is started again), the next row read from the set's table and its model's
    /// trees.
    fn set_current_animation(&self, rows: &mut PlayingRows, row: i32) {
        let table = self
            .table
            .as_ref()
            .map(|t| t.0.as_ref() as &dyn paragon_core::world::game::Data);
        rows.play(row, table, self.model);
    }

    /// The main clip at `node` reached its BlendStart mark (`CCObject::OnAnimEventBlendStart` 0x00696BD0 on a normal
    /// clip, which is that clip's Done): its Done is raised now, while it still plays, so the next row blends in over it.
    /// A mark of any other clip does nothing here: a clip played over the body fades by its own layer's weight
    /// (scripting/performer/combat_moves.rs), and a clip that is not the main one is not the row playing (the body's
    /// `rows`).
    pub fn end_at_blend_start(&mut self, node: AnimationNodeIndex, rows: &PlayingRows) {
        if self.main == Some(node) && rows.current() != MOVEMENT_ANIMATION {
            self.ended_early = true;
        }
    }

    /// `AnimBase::ReleaseClipAttachments` (0x00A603C0) for the clip at `node`: the sounds its events kept are let go with the
    /// clips [`take_released`](Self::take_released) gives.
    pub fn release_attachments(&mut self, node: AnimationNodeIndex) {
        self.released.push(node);
    }

    /// `AnimBase::StopClipGroup` (0x00A60740), which `MovementAnimController::StopLeafClips` (0x00A69AA0, slot 0x70) calls on the
    /// movement loops: the clips are stopped on their tree together (the model's slot 0x44, the call at 0x00A6078E: each node
    /// leaves the player), then the sounds each one's events kept are let go in the group's order (`ReleaseClipAttachments`
    /// 0x00A603C0, the loop at 0x00A607A1), as [`release_attachments`](Self::release_attachments) does. The tree is the first
    /// clip's (`FindTreeNameForClip` 0x00A5E730, 0x00A6077C); a node is a clip on the creature's graph, so it always has one.
    ///
    /// Not ported: the answers of false for a base with no model (0x00A60753) or no animation system (0x00A60765), which a
    /// creature with a clip set and a player never is; the `s_default` name for an index past the group's end (0x00A607A6),
    /// which the loop's own bound (0x00A607E7) rules out; and the bool the tree's stop answers (0x00A607EE), which
    /// `StopLeafClips`, the only caller, drops (0x00A69AC6).
    pub fn stop_clip_group(&mut self, player: &mut AnimationPlayer, clips: &[AnimationNodeIndex]) {
        for &node in clips {
            player.stop(node);
        }
        for &node in clips {
            self.release_attachments(node);
        }
    }

    /// The clips let go since the last call, whose attached sounds are to be released (`AnimBase::ReleaseClipAttachments`
    /// 0x00A603C0: each kept event stopped, with the 400 ms fade of `StopEvent` 0x005BE650).
    pub fn take_released(&mut self) -> Vec<AnimationNodeIndex> {
        std::mem::take(&mut self.released)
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

    /// What follows what [`then`](Self::then) asked: a one-shot's TransitionTo is itself a one-shot with its own (an enter
    /// clip on to its loop).
    pub fn and_then(&mut self, next: Next) {
        self.next.push(next);
    }

    /// Whether the main clip is done: not looping, and played to its end, or gone from the player (the Done rule's test).
    pub fn done(&self, player: &AnimationPlayer) -> bool {
        self.main
            .is_some_and(|m| self.ended_early || player.animation(m).is_none_or(|a| a.is_finished()))
    }

    /// Asks the main clip to hand on through the TransitionTo of `from` to the first loop, as Done does clip by clip
    /// (0x00696C50): a row whose TransitionTo is 0 goes to the pause (row 1); `loops` is the rows' loop test and `node_of`
    /// finds the clip of a row (none ends the chain there). Whether the chain ends in a loop.
    pub fn follow(
        &mut self,
        from: i32,
        pause: AnimationNodeIndex,
        transition: impl Fn(i32) -> i32,
        loops: impl Fn(i32) -> bool,
        mut node_of: impl FnMut(i32) -> Option<AnimationNodeIndex>,
    ) -> bool {
        self.next.clear();
        let mut row = from;
        for _ in 0..4 {
            let next = match transition(row) {
                n if n > 0 => n,
                _ => PAUSE_ROW,
            };
            let node = if next == PAUSE_ROW { Some(pause) } else { node_of(next) };
            let Some(node) = node else { return false };
            let repeat = next == PAUSE_ROW || loops(next);
            self.next.push(Next {
                node,
                row: next,
                repeat,
            });
            if repeat {
                return true;
            }
            row = next;
        }
        false
    }

    /// Lets a clip played beside the main one go over `blend`, as a play lets the clip before it go: its weight fades from what it
    /// has to 0 and it is stopped when out (`expire`). Not the main clip (a play replaces that).
    pub fn let_go(&mut self, player: &AnimationPlayer, node: AnimationNodeIndex, blend: Duration) {
        if self.main == Some(node) || self.releasing.contains(&node) {
            return;
        }
        let Some(active) = player.animation(node).filter(|a| !a.is_paused()) else {
            return;
        };
        let weight = active.weight();
        self.releasing.push(node);
        self.fade_to_zero(node, weight, blend); // a clip to 0 over a blend, as the play switch does, 0x00A5F9C0
    }

    /// Whether a clip is being let go: faded out by a play after it, its weight on its way to 0 (it is stopped when out).
    pub fn is_releasing(&self, node: AnimationNodeIndex) -> bool {
        self.releasing.contains(&node)
    }

    /// An override row's clip's weight for this frame (set every frame; a row of State 1 or 2, played over the main clip),
    /// played as its clip's own list takes it ([`Sampling::layer_weight`]): a clip flagged override
    /// (`mh_o.arms`, `mh_o.rct_odmg_v1`, the equip overlays) replaces the normal pose by its weight, the override alone at 1
    /// or more (the sampler 0x00549E30); a clip with neither flag is a ratio of the normal tree's (0x008149D0).
    pub fn set_override(&mut self, node: AnimationNodeIndex, weight: f32) {
        self.overrides.push((node, weight));
    }

    /// The shares of the clips played together under the main one, for this frame ([`ClipSet`]'s `shares`).
    pub fn set_shares(&mut self, shares: &[(AnimationNodeIndex, f32)]) {
        self.shares.clear();
        self.shares.extend_from_slice(shares);
    }

    /// More shares for this frame beside those set ([`set_shares`](Self::set_shares)): the movement cycles', weighed by the
    /// movement tree's weights once they are stepped (movement/walk.rs `step_move_weights`).
    pub fn add_shares(&mut self, shares: impl IntoIterator<Item = (AnimationNodeIndex, f32)>) {
        self.shares.extend(shares);
    }

    /// The shares asked for this frame.
    #[cfg(test)]
    pub(crate) fn shares(&self) -> &[(AnimationNodeIndex, f32)] {
        &self.shares
    }
}

/// The weights of a set's clips from their tweens, advanced a frame (`WeightTween::Update`). Bevy's blend weighs by a ratio,
/// as the exe's normal tree does, so the weights need not total anything; a clip flagged override (`kinds`, the graph's) is
/// played at its share of the pose instead ([`Sampling::layer_weight`]), whether it is the main clip or an overlay.
fn advance_weights(set: &mut ClipSet, player: &mut AnimationPlayer, kinds: &ClipKinds, dt: f32) {
    let main = set.main;
    let mut main_weight = 1.0;
    for (&node, tween) in set.tweens.iter_mut() {
        let weight = tween.update(dt);
        if Some(node) == main {
            main_weight = weight;
        }
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(match kinds.of(node) {
                // An additive clip of no weight is in no list (0x008149D0): no `MIN_WEIGHT` floor adds a trace of it.
                Sampling::Override | Sampling::Additive => kinds.layer_weight(node, weight),
                // A normal clip of no weight is played at a weight its marks are not raised at (0x00811D10).
                Sampling::Normal => normal_weight(weight),
            });
        }
    }
    let Some(main) = main else {
        apply_overrides(set, player, kinds);
        return;
    };
    // The clips played with the main one are weighed against its share, to total what it has.
    // With the main clip not among them, their shares are their weights.
    let main_share = set.shares.iter().find(|(n, _)| *n == main).map(|&(_, s)| s);
    for &(node, share) in set.shares.iter().filter(|(n, _)| *n != main) {
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(share_weight(share, main_share, main_weight));
        }
    }
    apply_overrides(set, player, kinds);
}

/// The override rows' clips' weights, each as its clip's list plays it: an override clip's against the normal layer
/// ([`crate::creature::anim::Layers`], which the normal clips come to as a whole whatever they total).
fn apply_overrides(set: &mut ClipSet, player: &mut AnimationPlayer, kinds: &ClipKinds) {
    for &(node, weight) in &set.overrides {
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(kinds.layer_weight(node, weight));
        }
    }
}

/// The main clip's end as core's Done hears it ([`clip_done`](paragon_core::animation::clip_end::clip_done)): the clip
/// and the row played, none where nothing is handed on. A movement clip is the movement tree's, whose current animation
/// is 0 ([`MOVEMENT_ANIMATION`]) where the clip's own id is its name's row: never the current one, so its end does
/// nothing.
fn ended_clip(
    set: &ClipSet,
    rows: &PlayingRows,
    player: &AnimationPlayer,
    kinds: &ClipKinds,
    install: Option<&daolib_sys::Index>,
) -> Option<(EndedClip, i32)> {
    let main = set.main?;
    let playing = rows.current();
    if playing == MOVEMENT_ANIMATION {
        return None; // not the current animation, 0x00696CB2
    }
    let looping = player
        .animation(main)
        .is_some_and(|a| a.repeat_mode() == RepeatAnimation::Forever);
    // The event's row is its clip's name made an id (`AnimationEvent::GetAnimationId` 0x00694C40), against the row played
    // (+0x13C). A set made without the install (the app's own tests) has no names: the row played stands in.
    let row = install.map_or(playing, |install| {
        let data = crate::scripting::install_data::InstallData::new(install, None);
        paragon_core::animation::rows::get_animation_id(&data, playing, |name| {
            crate::movement::transition::row_named(install, name)
        })
    });
    let clip = EndedClip {
        row,
        looping,
        sampling: kinds.of(main),
    };
    Some((clip, playing))
}

/// Fades advanced and the Done rule applied, before the players advance their clips. The kinds of a creature's clips
/// are its performer's (the graph it plays); a player with none plays every clip as the normal tree's. A set whose body
/// has no rows yet (put on its drawing in this frame's commands, not yet applied) waits a frame.
///
/// Exclusive: the main clip's end raises its Done once (0x00696C50) for a script object, which core carries out over the
/// whole world (a deactivation pending: nothing is handed on then; a clip still current has its root motion's end time and
/// flags cleared after). A set whose Done is raised this frame has the rest of its frame after core's Done, in the sets'
/// order.
pub fn advance(world: &mut World, frame: &mut SystemState<Advancing>) {
    let has_rules = rules::has_rules(world);
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    let plain = ClipKinds::default();
    let (dt, raised) = {
        let Ok(mut f) = frame.get_mut(world) else { return };
        let dt = f.time.delta_secs();
        let mut raised = Vec::new();
        for (entity, mut set, mut player, performer, naming) in &mut f.sets {
            let Some(mut rows) = f.rows.of_mut(entity) else {
                continue;
            };
            let kinds = performer.map_or(&plain, |p| &p.kinds);
            // The main clip's end raises its Done once (0x00696C50).
            if !set.done_raised
                && set.done(&player)
                && let (Some(object), true) = (crate::scripting::objects::named_in(&f.ids, naming), has_rules)
            {
                set.done_raised = true;
                raised.push((
                    entity,
                    object,
                    ended_clip(&set, &rows, &player, kinds, install.as_deref()),
                ));
                continue;
            }
            advance_set(&mut set, &mut rows, &mut player, kinds, dt);
        }
        (dt, raised)
    };
    for (entity, object, ended) in raised {
        // The Done's deactivation runs over the rules' game, its effects taken off inside the call with the tables.
        let done = match ended {
            Some((clip, playing)) => rules::with_tables(world, |game| clip_done(game, object, clip, playing)),
            None => AnimationDone::Handled,
        };
        let Ok(mut f) = frame.get_mut(world) else { continue };
        let Ok((_, mut set, mut player, performer, _)) = f.sets.get_mut(entity) else {
            continue;
        };
        let Some(mut rows) = f.rows.of_mut(entity) else {
            continue;
        };
        if done == AnimationDone::Deactivated {
            // Deactivated in place of the next play (0x00696CC7): nothing is handed on.
            set.next.clear();
        }
        advance_set(
            &mut set,
            &mut rows,
            &mut player,
            performer.map_or(&plain, |p| &p.kinds),
            dt,
        );
    }
}

/// The clip sets' frame: the sets, their players, their creatures' performers and the objects they draw (with each
/// object's id), their bodies' rows, and the frame's time.
#[derive(SystemParam)]
pub struct Advancing<'w, 's> {
    time: Res<'w, Time>,
    rows: RowsMut<'w, 's>,
    sets: Query<
        'w,
        's,
        (
            Entity,
            &'static mut ClipSet,
            &'static mut AnimationPlayer,
            Option<&'static crate::scripting::performer::Performer>,
            crate::scripting::objects::Naming,
        ),
    >,
    ids: Query<'w, 's, &'static ObjectId>,
}

/// A set's frame after its Done: the Done rule (0x00696C50: the main clip finished, its next played at 3.0), the fades
/// advanced, and the shares and the overrides cleared, as they are asked for every frame.
fn advance_set(set: &mut ClipSet, rows: &mut PlayingRows, player: &mut AnimationPlayer, kinds: &ClipKinds, dt: f32) {
    if !set.next.is_empty() && set.done(player) {
        let mut queue = std::mem::take(&mut set.next);
        let next = queue.remove(0);
        let active = set.play(rows, player, next.row, next.node, DONE_BLEND);
        if next.repeat {
            active.repeat();
        }
        set.next = queue;
    }
    advance_weights(set, player, kinds, dt);
    set.shares.clear();
    set.overrides.clear();
}

/// The clips whose weight has gone to nothing are stopped (they leave the player); their tweens stay, at 0.
pub fn expire(mut sets: Query<(&mut ClipSet, &mut AnimationPlayer)>) {
    for (mut set, mut player) in &mut sets {
        let set = &mut *set;
        let tweens = &set.tweens;
        set.releasing.retain(|&node| {
            let out = tweens.get(&node).is_none_or(WeightTween::is_out);
            if out {
                player.stop(node);
            }
            !out
        });
    }
}

/// `AnimBase::StopAnimation` (0x00A606B0) on a creature (its animation set's slot 25, +0x64; the cutscene actor's
/// `RemoveAnimation` 0x007CE290 calls it on its mapped creature at 0x007CE2CD and on its own set at 0x007CE31E): `clip` is the
/// stopped clip's name (its animation tree node's), `node` the clip it plays as. In the exe's order:
/// - the root motion is reset where it holds that clip (core's `RootMotion::stop_animation`, by the row's name in the set's
///   table); a reset root motion runs nothing, so the component goes, as at the clip's end;
/// - the clip is stopped on its tree (the model's slot 0x24, `StopAnimationNode`, at 0x00A60723): the node leaves the player;
/// - the sounds its events kept are let go (`ReleaseClipAttachments` 0x00A603C0, called at 0x00A6072A), with the clips a play
///   lets go ([`ClipSet::release_attachments`]).
///
/// The tree is the one the caller gives, or the clip's own (`FindTreeNameForClip` 0x00A5E730) where it gives none; the stop and
/// the release run only where there is one (0x00A60716). A node is a clip on the creature's graph, so it always has its tree.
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

/// The entity a body's rows ([`PlayingRows`]) are on: the object its drawing draws ([`Draws`]), else the drawing itself
/// (a figure that draws no object, as the paperdoll's, or a drawing whose object is not yet in it).
pub fn rows_holder(drawing: Entity, draws: Option<&Draws>) -> Entity {
    draws.map_or(drawing, |d| d.0)
}

/// The bodies' rows read, each found from its drawing ([`rows_holder`]).
#[derive(SystemParam)]
pub struct Rows<'w, 's> {
    draws: Query<'w, 's, &'static Draws>,
    rows: Query<'w, 's, &'static PlayingRows>,
}

impl Rows<'_, '_> {
    /// The rows of the body drawn by `drawing`, none where it has none.
    pub fn of(&self, drawing: Entity) -> Option<&PlayingRows> {
        self.rows.get(rows_holder(drawing, self.draws.get(drawing).ok())).ok()
    }
}

/// The bodies' rows, to record plays in, each found from its drawing ([`rows_holder`]).
#[derive(SystemParam)]
pub struct RowsMut<'w, 's> {
    draws: Query<'w, 's, &'static Draws>,
    rows: Query<'w, 's, &'static mut PlayingRows>,
}

impl RowsMut<'_, '_> {
    /// The rows of the body drawn by `drawing`, none where it has none.
    pub fn of(&self, drawing: Entity) -> Option<&PlayingRows> {
        self.rows.get(rows_holder(drawing, self.draws.get(drawing).ok())).ok()
    }

    /// [`of`](Self::of), to record a play in.
    pub fn of_mut(&mut self, drawing: Entity) -> Option<Mut<'_, PlayingRows>> {
        let holder = rows_holder(drawing, self.draws.get(drawing).ok());
        self.rows.get_mut(holder).ok()
    }
}

/// The rows of the body drawn by `drawing`, in an exclusive system.
pub fn rows_in(world: &World, drawing: Entity) -> Option<&PlayingRows> {
    world.get::<PlayingRows>(rows_holder(drawing, world.get::<Draws>(drawing)))
}

/// The rows of the body `drawing` plays, taken from where they are before it is made to draw another object
/// (`scripting::objects::draw`): none where it has no clip set. A body whose rows went with the object it drew
/// (despawned) has its first ones (`AnimBase::AnimBase` 0x00A60B50).
pub(crate) fn take_rows(drawing: &mut EntityWorldMut) -> Option<PlayingRows> {
    if !drawing.contains::<ClipSet>() {
        return None;
    }
    let holder = rows_holder(drawing.id(), drawing.get::<Draws>());
    let taken = if holder == drawing.id() {
        drawing.take::<PlayingRows>()
    } else {
        drawing.world_scope(|world| {
            world
                .get_entity_mut(holder)
                .ok()
                .and_then(|mut object| object.take::<PlayingRows>())
        })
    };
    Some(taken.unwrap_or_default())
}

/// The rows [`take_rows`] took put where they are now that `drawing` draws another object (or none).
pub(crate) fn put_rows(drawing: &mut EntityWorldMut, rows: PlayingRows) {
    let holder = rows_holder(drawing.id(), drawing.get::<Draws>());
    if holder == drawing.id() {
        drawing.insert(rows);
    } else {
        drawing.world_scope(|world| {
            if let Ok(mut object) = world.get_entity_mut(holder) {
                object.insert(rows);
            }
        });
    }
}

pub struct ClipSetPlugin;

impl Plugin for ClipSetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                advance
                    .before(bevy::animation::advance_animations)
                    .in_set(AnimationSystems),
                expire.after(bevy::animation::animate_targets).in_set(AnimationSystems),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the row of the tests' first clip.
    const ROW_A: i32 = 103;
    /// Fixture: the row of the tests' second clip.
    const ROW_B: i32 = 104;
    /// Fixture: the row of the tests' third clip.
    const ROW_C: i32 = 105;
    /// Fixture: a blend of 0.4 s, the blend code 2.5.
    const BLEND_TWO_AND_A_HALF: Duration = Duration::from_millis(400);

    fn nodes() -> (AnimationNodeIndex, AnimationNodeIndex) {
        (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2))
    }

    /// A creature's body as the tests play it: its clip set, and the rows its plays record (the set's on the drawing,
    /// the rows on the object), each play given the rows as a system gives them.
    #[derive(Default)]
    struct Body {
        set: ClipSet,
        rows: PlayingRows,
    }

    impl Body {
        fn new() -> Self {
            Self::default()
        }

        fn with_table(table: std::sync::Arc<dyn paragon_core::world::game::Data + Send + Sync>) -> Self {
            Self {
                set: ClipSet::with_table(table),
                rows: PlayingRows::default(),
            }
        }

        fn play<'p>(
            &mut self,
            player: &'p mut AnimationPlayer,
            row: i32,
            node: AnimationNodeIndex,
            blend: Duration,
        ) -> &'p mut ActiveAnimation {
            self.set.play(&mut self.rows, player, row, node, blend)
        }

        fn load_saved<'p>(
            &mut self,
            player: &'p mut AnimationPlayer,
            row: i32,
            node: AnimationNodeIndex,
            blend: Duration,
        ) -> &'p mut ActiveAnimation {
            self.set.load_saved(&mut self.rows, player, row, node, blend)
        }

        fn play_movement<'p>(
            &mut self,
            player: &'p mut AnimationPlayer,
            node: AnimationNodeIndex,
            blend: Duration,
        ) -> &'p mut ActiveAnimation {
            self.set.play_movement(&mut self.rows, player, node, blend)
        }

        fn enter_idle<'p>(
            &mut self,
            player: &'p mut AnimationPlayer,
            pause: AnimationNodeIndex,
            blend: Duration,
        ) -> Option<&'p mut ActiveAnimation> {
            self.set.enter_idle(&mut self.rows, player, pause, blend)
        }

        fn play_transition<'p>(
            &mut self,
            player: &'p mut AnimationPlayer,
            node: AnimationNodeIndex,
            blend: Duration,
            next: Option<AnimationNodeIndex>,
        ) -> &'p mut ActiveAnimation {
            self.set.play_transition(&mut self.rows, player, node, blend, next)
        }

        fn row(&self) -> i32 {
            self.rows.current()
        }

        fn previous_row(&self) -> i32 {
            self.rows.previous()
        }

        fn next_animation(&self) -> i32 {
            self.rows.next()
        }

        fn plays(&self) -> u32 {
            self.rows.plays()
        }
    }

    impl std::ops::Deref for Body {
        type Target = ClipSet;

        fn deref(&self) -> &ClipSet {
            &self.set
        }
    }

    impl std::ops::DerefMut for Body {
        fn deref_mut(&mut self) -> &mut ClipSet {
            &mut self.set
        }
    }

    /// `CCObject::GetPlayingAnimation` (0x006956B0 at 0x006956BA) answers the base's +0x13C, which `SetCurrentAnimation`
    /// (0x00A5FCC0) sets at each play: the row of the last play.
    #[test]
    fn get_playing_animation_0x006956b0_is_the_last_play() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO);
        assert_eq!(set.row(), ROW_A);
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        assert_eq!(set.row(), ROW_B);
    }

    /// A creature restored from a save is shown in the row it was saved looping (`CCObject::LoadFromStruct` 0x00698ED0,
    /// #566): its clip takes the place of the pause the creature was drawn in, and the row is both its playing and its
    /// next one, the next set before the play (0x00698FDC) where a plain play leaves the pause.
    #[test]
    fn load_from_struct_0x00698ed0_shows_the_row_saved_looping_in_place_of_the_pause() {
        let (pause, sitting) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, PAUSE_ROW, pause, Duration::ZERO).repeat();
        set.load_saved(&mut player, ROW_B, sitting, BLEND_TWO_AND_A_HALF)
            .repeat();
        assert_eq!(set.main(), Some(sitting));
        assert_eq!((set.row(), set.next_animation()), (ROW_B, ROW_B));
        assert!(set.releasing.contains(&pause));
    }

    /// `AnimBase::AnimBase` (0x00A60B50) stores 0 in +0x13C and +0x144 (0x00A60C66, 0x00A60C76): a base that has played nothing
    /// answers 0, the movement tree, not "none".
    #[test]
    fn get_playing_animation_0x006956b0_is_0_before_any_play() {
        let set = Body::new();
        assert_eq!(set.row(), MOVEMENT_ANIMATION);
        assert_eq!(set.previous_row(), MOVEMENT_ANIMATION);
    }

    /// The movement controller's clips are recorded as 0 (`SetCurrentAnimation` from 0x00A6A90E and 0x00A6A417), so a creature
    /// walking answers 0.
    #[test]
    fn get_playing_animation_0x006956b0_is_0_over_the_movement_clips() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO);
        set.play_movement(&mut player, b, Duration::ZERO);
        assert_eq!(set.row(), MOVEMENT_ANIMATION);
        assert_eq!(set.previous_row(), ROW_A);
    }

    /// `MovementAnimController::EnterIdle` (0x00A6ABF0) over the movement tree (+0x13C 0, 0x00A6AC25) plays the pause
    /// (row 1, `SetCurrentAnimation` at 0x00A6AC81): the current animation becomes the pause and the previous the movement
    /// tree. A base that has played nothing is over the movement tree too (`AnimBase::AnimBase` 0x00A60C66).
    #[test]
    fn enter_idle_0x00a6abf0_plays_the_pause_over_the_movement_tree() {
        let (pause, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        assert!(set.enter_idle(&mut player, pause, Duration::ZERO).is_some());
        assert_eq!((set.row(), set.previous_row()), (PAUSE_ROW, MOVEMENT_ANIMATION));
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        set.play_movement(&mut player, b, Duration::ZERO);
        assert!(set.enter_idle(&mut player, pause, Duration::ZERO).is_some());
        assert_eq!(
            (set.row(), set.previous_row(), set.main()),
            (PAUSE_ROW, MOVEMENT_ANIMATION, Some(pause))
        );
    }

    /// Fixture: the tree's blend of the transition tests, a whole second.
    const TREE_BLEND: Duration = Duration::from_secs(1);

    /// `PlayTransition` 0x00A6A300 plays its clip from its start up to weight 1 over the tree's blend (slot 0x58 at
    /// 0x00A6A388, the blend +0x50) and hands it the tree (`Transition` to 1 at 0x00A6A7B8): the clip is the one shown.
    #[test]
    fn play_transition_0x00a6a300_plays_its_clip_to_weight_one_over_the_trees_blend() {
        let (pause, clip) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.enter_idle(&mut player, pause, Duration::ZERO);
        set.play_transition(&mut player, clip, TREE_BLEND, None);
        assert_eq!(set.main(), Some(clip));
        assert!(player.is_playing_animation(clip));
        assert_eq!(set.tweens[&clip].weight(), WeightTween::START);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        assert!((set.tweens[&clip].weight() - 0.5).abs() < 1e-5);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        assert_eq!(set.tweens[&clip].weight(), 1.0);
    }

    /// 0x00A6A3AE: with the next animation (the pause, its own next after `EnterIdle`) at weight 1, over 0.999999, row 0 is
    /// made current at 0x00A6A417 and again at 0x00A6A744: two plays, and row 0 the previous animation too. The pause is set
    /// to 0 over the tree's blend (0x00A6A6CE, after the first call's 2.5): at half after half of it.
    #[test]
    fn play_transition_0x00a6a300_records_row_0_twice_over_a_pause_wholly_in() {
        let (pause, clip) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.enter_idle(&mut player, pause, Duration::ZERO);
        let plays = set.plays();
        set.play_transition(&mut player, clip, TREE_BLEND, None);
        assert_eq!(
            (set.row(), set.previous_row()),
            (MOVEMENT_ANIMATION, MOVEMENT_ANIMATION)
        );
        assert_eq!(set.plays(), plays + 2);
        assert!(set.is_releasing(pause));
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        assert!((set.tweens[&pause].weight() - 0.5).abs() < 1e-5);
    }

    /// 0x00A6A3B9: with the pause still coming in (weight 0.5) row 0 is made current once (0x00A6A744), the pause the
    /// previous animation; that call's `PlayCurrentAnimation` sets it to 0 at 2.5 a second (0x00A5FBA9, the float at
    /// 0x00B03B08), after the tail's set: from 0.5 it is at 0.25 a tenth of a second on, not the 0.4 of the tree's blend.
    #[test]
    fn play_transition_0x00a6a300_fades_a_pause_not_wholly_in_at_the_left_animations_rate() {
        let (pause, clip) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.enter_idle(&mut player, pause, TREE_BLEND);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        let plays = set.plays();
        set.play_transition(&mut player, clip, TREE_BLEND, None);
        assert_eq!((set.row(), set.previous_row()), (MOVEMENT_ANIMATION, PAUSE_ROW));
        assert_eq!(set.plays(), plays + 1);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.1);
        assert!(
            (set.tweens[&pause].weight() - 0.25).abs() < 1e-4,
            "{:?}",
            set.tweens[&pause]
        );
    }

    /// 0x00A6A6CE: the next animation is set to 0 over the tree's blend, whichever animation is current. A one-shot played
    /// over the pause leaves the pause the next animation, going out over the one-shot's second: at 0.75 the tree's blend of
    /// half a second takes it (2 a second: 0.65 after 0.05 s), and the one-shot left, at 0.25, goes at 2.5 a second (0.125).
    #[test]
    fn play_transition_0x00a6a300_sets_the_next_animation_to_0_over_the_trees_blend() {
        let (pause, one_shot) = nodes();
        let clip = AnimationNodeIndex::new(3);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.enter_idle(&mut player, pause, Duration::ZERO);
        set.play(&mut player, ROW_B, one_shot, TREE_BLEND);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.25);
        assert_eq!(set.next_animation(), PAUSE_ROW);
        set.play_transition(&mut player, clip, Duration::from_millis(500), Some(pause));
        assert_eq!((set.row(), set.previous_row()), (MOVEMENT_ANIMATION, ROW_B));
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.05);
        assert!(
            (set.tweens[&pause].weight() - 0.65).abs() < 1e-4,
            "{:?}",
            set.tweens[&pause]
        );
        assert!(
            (set.tweens[&one_shot].weight() - 0.125).abs() < 1e-4,
            "{:?}",
            set.tweens[&one_shot]
        );
    }

    /// With row 0 current (a cycle of the movement tree) no animation is left (`SetWeightById` does nothing for row 0,
    /// 0x00A5C84F) and the next animation, row 0 on a base that has only moved, has no weight (`GetWeightById` 0x00A5F810): one
    /// `SetCurrentAnimation` (0x00A6A744), and the cycle goes out with `Motion` over the tree's blend (0x00A6A795).
    #[test]
    fn play_transition_0x00a6a300_over_a_movement_clip_fades_it_over_the_trees_blend() {
        let (cycle, clip) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play_movement(&mut player, cycle, Duration::ZERO).repeat();
        let plays = set.plays();
        set.play_transition(&mut player, clip, TREE_BLEND, None);
        assert_eq!(
            (set.row(), set.previous_row()),
            (MOVEMENT_ANIMATION, MOVEMENT_ANIMATION)
        );
        assert_eq!(set.plays(), plays + 1);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        assert!((set.tweens[&cycle].weight() - 0.5).abs() < 1e-5);
    }

    /// The animation table of the pause test: the pause row hands to [`ROW_C`], so the play's own `SetCurrentAnimation`
    /// would make that the next animation.
    struct PauseHandsOn;

    impl paragon_core::world::game::Data for PauseHandsOn {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (crate::scripting::performer::clips::TABLE_ANIMATIONS, "TransitionTo", PAUSE_ROW) => Some(ROW_C),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// 0x00A6ACA8: after the pause's play `EnterIdle` stores 1 in the next animation (+0x140), whatever the table's
    /// TransitionTo made of it, and with no table as well.
    #[test]
    fn enter_idle_0x00a6abf0_makes_the_pause_the_next_animation() {
        let (pause, _) = nodes();
        let mut player = AnimationPlayer::default();
        let mut set = Body::with_table(std::sync::Arc::new(PauseHandsOn));
        set.enter_idle(&mut player, pause, Duration::ZERO);
        assert_eq!(set.next_animation(), PAUSE_ROW);
        let mut bare = Body::new();
        bare.enter_idle(&mut player, pause, Duration::ZERO);
        assert_eq!(bare.next_animation(), PAUSE_ROW);
    }

    /// 0x00A6AC2C: over any animation but the movement tree (a scripted one, a cast) no pause is played, and the current,
    /// previous and next animations stay as they were.
    #[test]
    fn enter_idle_0x00a6abf0_leaves_another_animation_playing() {
        let (pause, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, b, Duration::ZERO);
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        let before = (
            set.row(),
            set.previous_row(),
            set.next_animation(),
            set.main(),
            set.plays(),
        );
        assert!(set.enter_idle(&mut player, pause, Duration::ZERO).is_none());
        assert_eq!(
            (
                set.row(),
                set.previous_row(),
                set.next_animation(),
                set.main(),
                set.plays()
            ),
            before
        );
    }

    /// 0x00A6ACD5: the movement tree's clip fades to 0 over the controller's blend +0x50 as the pause takes over (it is let
    /// go, stopped once out), and the pause is taken up.
    #[test]
    fn enter_idle_0x00a6abf0_fades_the_movement_tree_out() {
        let (pause, cycle) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play_movement(&mut player, cycle, crate::scripting::performer::MOVE_BLEND);
        set.enter_idle(&mut player, pause, crate::scripting::performer::MOVE_BLEND);
        assert!(set.is_releasing(cycle));
        assert!(!set.is_releasing(pause));
        assert_eq!(set.main(), Some(pause));
    }

    /// `AnimBase::SetCurrentAnimation` (0x00A5FCC0, the store at 0x00A5FD05): the row asked for becomes the current one, and a
    /// movement clip's play is recorded as the movement tree's row 0.
    #[test]
    fn set_current_animation_0x00a5fcc0_makes_the_row_asked_the_current_one() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_B, a, Duration::ZERO);
        assert_eq!(set.row(), ROW_B);
        set.play_movement(&mut player, b, Duration::ZERO);
        assert_eq!(set.row(), MOVEMENT_ANIMATION);
        set.play(&mut player, ROW_C, a, Duration::ZERO);
        assert_eq!(set.row(), ROW_C);
    }

    /// 0x00A5FCC0 (0x00A5FCED): the previous row becomes the one that was current before the call. A loop asked for again,
    /// which `PlayCurrentAnimation` then does not replay, still has its row recorded as both current and previous.
    #[test]
    fn set_current_animation_0x00a5fcc0_keeps_the_row_before_as_previous_even_when_asked_again() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        assert_eq!((set.row(), set.previous_row()), (ROW_A, ROW_B));
        let plays = set.plays();
        set.play(&mut player, ROW_A, a, Duration::ZERO);
        assert_eq!((set.row(), set.previous_row()), (ROW_A, ROW_A));
        assert_eq!(
            set.plays(),
            plays + 1,
            "the row is set again though the loop is not replayed"
        );
    }

    /// 0x00A5FCC0 ends in `PlayCurrentAnimation` (0x00A5FD8D): the row's clip becomes the main one, and the clip before it is
    /// faded out over the blend.
    #[test]
    fn set_current_animation_0x00a5fcc0_plays_the_row_after_recording_it() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.play(&mut player, ROW_B, b, Duration::from_secs(1));
        assert_eq!((set.main(), set.row()), (Some(b), ROW_B));
        assert!(player.animation(b).is_some_and(|x| !x.is_paused()));
        assert!(set.is_releasing(a));
    }

    /// A clip played over another fades the first out as the second comes in, the weights totalling 1, and the first
    /// is let go when it has no weight.
    #[test]
    fn a_play_fades_the_clip_before_it() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.0);
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.25);
        let (wa, wb) = (
            player.animation(a).unwrap().weight(),
            player.animation(b).unwrap().weight(),
        );
        assert!((wa - 0.75).abs() < 1e-5 && (wb - 0.25).abs() < 1e-5, "{wa} {wb}");
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 1.0);
        assert!(player.animation(a).unwrap().weight() <= paragon_core::animation::clip_set::MIN_WEIGHT);
        assert_eq!(set.releasing, [a]);
    }

    /// The rows follow the plays: the previous is the one before the current, also when it is asked again (0x00A5FCC0).
    /// A clip a play fades out is "releasing" until its weight is out: the movement leaves it to fade (a stop clip over the stride)
    /// instead of stopping it with the speed, which snapped the pose to the stop clip's first frame.
    #[test]
    fn a_clip_a_play_fades_is_releasing_until_out() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        assert!(!set.is_releasing(a));
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        assert!(set.is_releasing(a) && !set.is_releasing(b));
    }

    /// A player playing the nodes 1, 2 and 3, with nothing released yet.
    fn three_playing() -> (ClipSet, AnimationPlayer, [AnimationNodeIndex; 3]) {
        let nodes = [1, 2, 3].map(AnimationNodeIndex::new);
        let mut player = AnimationPlayer::default();
        for node in nodes {
            player.start(node).repeat();
        }
        (ClipSet::new(), player, nodes)
    }

    /// `StopClipGroup` (0x00A60740): the tree's stop (slot 0x44, 0x00A6078E) gets the whole group, so every clip of it leaves
    /// the player.
    #[test]
    fn stop_clip_group_0x00a60740_stops_every_clip_of_the_group() {
        let (mut set, mut player, [a, b, _]) = three_playing();
        set.stop_clip_group(&mut player, &[a, b]);
        assert!(!player.is_playing_animation(a));
        assert!(!player.is_playing_animation(b));
    }

    /// `StopClipGroup` (0x00A60740, the loop at 0x00A607A1): `ReleaseClipAttachments` (0x00A603C0) once for each clip, in the
    /// group's order.
    #[test]
    fn stop_clip_group_0x00a60740_releases_each_clip_once_in_the_groups_order() {
        let (mut set, mut player, [a, b, c]) = three_playing();
        set.stop_clip_group(&mut player, &[c, a, b]);
        assert_eq!(set.take_released(), [c, a, b]);
        assert!(set.take_released().is_empty(), "each released once");
    }

    /// `StopClipGroup` (0x00A60740): only the group is stopped and released; a clip outside it plays on and keeps its sounds.
    #[test]
    fn stop_clip_group_0x00a60740_leaves_a_clip_outside_the_group() {
        let (mut set, mut player, [a, b, c]) = three_playing();
        set.stop_clip_group(&mut player, &[a, b]);
        assert!(player.is_playing_animation(c));
        assert!(!set.take_released().contains(&c));
    }

    /// `StopClipGroup` (0x00A60740, the `JBE` at 0x00A6079D): a group of no clips releases nothing, and stops nothing.
    #[test]
    fn stop_clip_group_0x00a60740_releases_nothing_for_an_empty_group() {
        let (mut set, mut player, nodes) = three_playing();
        set.stop_clip_group(&mut player, &[]);
        assert!(set.take_released().is_empty());
        assert!(nodes.iter().all(|&n| player.is_playing_animation(n)));
    }

    /// `StopClipGroup` (0x00A60740): the stop (0x00A6078E) comes before the release loop (0x00A607A1), so when the sounds are
    /// let go every clip of the group is already stopped, the last as well as the first.
    #[test]
    fn stop_clip_group_0x00a60740_stops_the_group_before_releasing_it() {
        let (mut set, mut player, [a, b, _]) = three_playing();
        set.stop_clip_group(&mut player, &[a, b]);
        let released = set.take_released();
        assert_eq!(released, [a, b]);
        assert!(released.iter().all(|&n| !player.is_playing_animation(n)));
    }

    /// `StopClipGroup` on a single loop (as walk.rs stops a movement loop) adds to what a play already let go
    /// (`SetWeight` 0x00A605E0): both are released, the play's first.
    #[test]
    fn stop_clip_group_0x00a60740_adds_to_the_clips_a_play_let_go() {
        let (a, b) = nodes();
        let c = AnimationNodeIndex::new(3);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        player.start(c).repeat();
        set.stop_clip_group(&mut player, &[c]);
        assert_eq!(set.take_released(), [a, c]);
    }

    /// `AnimBase::SetWeight` (0x00A605E0, the jump at 0x00A60665): a clip let go while it has weight lets go its sounds; one already
    /// out of weight (the weight read back is 0) does not.
    #[test]
    fn set_weight_releases_the_sounds_only_of_a_clip_with_weight() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        assert_eq!(set.take_released(), [a]);
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.take_released();
        set.tweens.get_mut(&a).unwrap().set_immediate(0.0);
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        assert!(set.take_released().is_empty(), "no weight, no release");
    }

    /// `AnimBase::SetWeight` (0x00A605E0, the jump at 0x00A60665): a clip set to 0 at once (no blend: `SetImmediate`) reads back 0 and
    /// keeps its sounds; one faded over a blend, its weight still on, lets them go.
    #[test]
    fn set_weight_0x00a605e0_releases_only_a_blended_fade() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.play(&mut player, ROW_B, b, Duration::ZERO).repeat();
        assert!(
            set.take_released().is_empty(),
            "set to 0 at once: the weight read back is 0"
        );
        set.play(&mut player, ROW_A, a, Duration::from_secs(1)).repeat();
        assert_eq!(set.take_released(), [b]);
    }

    /// A clip played beside the main one and let go fades out over the blend and is stopped when out, as a play lets the clip
    /// before it go; the main clip is not let go.
    #[test]
    fn a_side_clip_let_go_fades_before_it_stops() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        player.start(b).repeat();
        set.let_go(&player, a, Duration::from_secs(1));
        assert!(!set.is_releasing(a), "the main clip is a play's to replace");
        set.let_go(&player, b, Duration::from_secs(1));
        assert!(set.is_releasing(b));
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.25);
        let w = player.animation(b).unwrap().weight();
        assert!((w - 0.75).abs() < 1e-5, "{w}");
    }

    #[test]
    fn the_rows_follow_the_plays() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, 1, a, Duration::ZERO);
        set.play(&mut player, ROW_A, b, Duration::ZERO);
        set.play(&mut player, ROW_A, b, Duration::ZERO);
        assert_eq!((set.row(), set.previous_row()), (ROW_A, ROW_A));
    }

    /// The clips played with the main one are weighed against its share.
    #[test]
    fn shares_are_relative_to_the_main_clip() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        player.start(b).repeat();
        set.set_shares(&[(a, 0.5), (b, 0.25)]);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.0);
        assert!((player.animation(b).unwrap().weight() - 0.5).abs() < 1e-5);
    }

    /// Done: a one-shot that is finished hands to what was asked, and what follows it queues behind; a looping clip is
    /// never done.
    #[test]
    fn done_hands_a_finished_one_shot_on() {
        let (a, b) = nodes();
        let c = AnimationNodeIndex::new(3);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO);
        set.then(Next::once(b, ROW_B));
        set.and_then(Next::looping(c, 1));
        assert!(!set.done(&player));
        player.animation_mut(a).unwrap().set_repeat(RepeatAnimation::Count(0));
        assert!(set.done(&player));
        let mut queue = std::mem::take(&mut set.next);
        let next = queue.remove(0);
        set.play(&mut player, next.row, next.node, DONE_BLEND);
        set.next = queue;
        assert_eq!((set.main(), set.next.is_empty()), (Some(b), false));
        set.play(&mut player, ROW_C, c, Duration::ZERO).repeat();
        set.then(Next::once(a, ROW_A));
        player.animation_mut(c).unwrap().set_seek_time(9.0);
        assert!(!set.done(&player));
    }

    /// A looping clip asked for again is not restarted; a one-shot is.
    #[test]
    fn a_loop_asked_again_is_a_no_op() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        player.animation_mut(a).unwrap().set_seek_time(0.5);
        let at = player.animation(a).unwrap().seek_time();
        set.play(&mut player, ROW_A, a, Duration::ZERO);
        assert_eq!(player.animation(a).unwrap().seek_time(), at);
        assert!(set.releasing.is_empty());
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        player.animation_mut(b).unwrap().set_seek_time(0.5);
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        assert_eq!(player.animation(b).unwrap().seek_time(), 0.0);
    }

    /// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0, the return at 0x00A5FA21): a looping animation asked for again in its
    /// tree is not played again. Its time and weight tween stay as they were, and the clip it replaced is not faded or
    /// released a second time.
    #[test]
    fn play_current_animation_0x00a5f9c0_a_loop_asked_again_returns_at_once() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        set.play(&mut player, ROW_A, a, Duration::from_secs(1)).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.25);
        player.animation_mut(a).unwrap().set_seek_time(0.5);
        set.take_released();
        let tween = set.tweens[&a];
        set.play(&mut player, ROW_A, a, BLEND_TWO_AND_A_HALF);
        assert_eq!(player.animation(a).unwrap().seek_time(), 0.5);
        assert_eq!(player.animation(a).unwrap().repeat_mode(), RepeatAnimation::Forever);
        assert_eq!(set.tweens[&a], tween, "the tween is not set again");
        assert!(set.take_released().is_empty());
        assert_eq!(set.releasing, [b]);
        assert_eq!(set.main(), Some(a));
    }

    /// 0x00A5F9C0: a one-shot asked for again is played from its start, and since neither the animation nor its tree
    /// changed (0x00A5FAEE-0x00A5FAFA), nothing is faded: not the clip itself, not anything else.
    #[test]
    fn play_current_animation_0x00a5f9c0_a_one_shot_asked_again_restarts_unfaded() {
        let (_, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_B, b, Duration::ZERO);
        player.animation_mut(b).unwrap().set_seek_time(0.5);
        set.play(&mut player, ROW_B, b, Duration::from_secs(1));
        assert_eq!(player.animation(b).unwrap().seek_time(), 0.0);
        assert!(set.releasing.is_empty());
        assert!(set.take_released().is_empty());
        assert_eq!(set.tweens[&b].weight(), 1.0, "the clip keeps its weight of 1");
    }

    /// 0x00A5F9C0 plays the current clip at weight 1.0 (0x00A5FA4C, 0x00A5FAD3) over the blend (+0x14C): a clip never
    /// played starts from its tween's start and is at 1 when the blend is over, linearly.
    #[test]
    fn play_current_animation_0x00a5f9c0_plays_its_clip_to_weight_one_over_the_blend() {
        let (a, _) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::from_secs(1));
        assert_eq!(set.tweens[&a].weight(), WeightTween::START);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        assert!((set.tweens[&a].weight() - 0.5).abs() < 1e-5);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        assert_eq!(set.tweens[&a].weight(), 1.0);
    }

    /// 0x00A5F9C0 with no blend curve (`SetWeightById(previous, 0.0, blend)` at 0x00A5FBA9): when the animation changes, the
    /// previous clip goes to 0 over the blend from the weight it has. A clip at 0.5 is out in half the blend.
    #[test]
    fn play_current_animation_0x00a5f9c0_fades_the_previous_clip_from_its_weight() {
        let (a, b) = nodes();
        let c = AnimationNodeIndex::new(3);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        set.play(&mut player, ROW_C, c, Duration::from_secs(1)).repeat();
        assert!(set.is_releasing(b));
        assert!((set.tweens[&b].weight() - 0.5).abs() < 1e-5);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.25);
        assert!((set.tweens[&b].weight() - 0.25).abs() < 1e-5);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.25);
        assert!(set.tweens[&b].is_out());
    }

    /// 0x00A5F9C0 fades the previous clip only while its tree is still among the set's (`StringList::Contains` at 0x00A5FB84,
    /// the jump at 0x00A5FB8B): a previous clip no longer on the player is not faded or released.
    #[test]
    fn play_current_animation_0x00a5f9c0_fades_no_previous_clip_that_is_gone() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        player.stop(a);
        set.play(&mut player, ROW_B, b, Duration::from_secs(1));
        assert!(!set.is_releasing(a));
        assert!(set.take_released().is_empty());
        assert_eq!(set.main(), Some(b));
    }

    /// The chain follows TransitionTo to the first loop: ROW_A to its loop ROW_C; a row with none goes to the pause; a row with
    /// no clip ends it.
    #[test]
    fn follow_walks_transition_to_the_first_loop() {
        let (pause, a) = nodes();
        let b = AnimationNodeIndex::new(3);
        let mut set = ClipSet::new();
        let transition = |r: i32| match r {
            ROW_A => ROW_B,
            ROW_B => ROW_C,
            _ => 0,
        };
        let loops = |r: i32| r == ROW_C;
        let node_of = |r: i32| match r {
            ROW_B => Some(a),
            ROW_C => Some(b),
            _ => None,
        };
        assert!(set.follow(ROW_A, pause, transition, loops, node_of));
        let rows: Vec<_> = set.next.iter().map(|n| (n.row, n.repeat)).collect();
        assert_eq!(rows, [(ROW_B, false), (ROW_C, true)]);
        assert!(set.follow(7, pause, transition, loops, node_of));
        assert_eq!(set.next, [Next::looping(pause, 1)]);
        assert!(!set.follow(ROW_A, pause, transition, loops, |_| None));
    }

    /// The blend's curve (0x00A5F9C0 with `WeightTween::SetLinear` 0x00815130): the old clip's weight goes 1 to 0 and the new
    /// node's, which starts at the 0 its entry has (`WeightTween::WeightTween` 0x008150f0; `PlayNode` leaves the weight), goes
    /// 0 to 1, both linear over 1 / blend, so at blend 2.5 (0.4 s) they cross at 0.2 s and the new one has all of it at 0.4 s.
    #[test]
    fn a_blend_is_linear_both_ways_over_its_time() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.0);
        set.play(&mut player, ROW_B, b, BLEND_TWO_AND_A_HALF).repeat();
        let mut seen = Vec::new();
        for _ in 0..4 {
            advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.1);
            seen.push((
                player.animation(a).unwrap().weight(),
                player.animation(b).unwrap().weight(),
            ));
        }
        for (i, (old, new)) in seen.iter().enumerate() {
            let t = 0.25 * (i + 1) as f32;
            assert!(
                (old - (1.0 - t)).abs() < 1e-4 && (new - t).abs() < 1e-4,
                "{i}: {old} {new}"
            );
        }
        assert_eq!(seen[3].1, 1.0);
    }

    /// A node keeps its weight between plays (`WeightTween` 0x008150F0, 0x00815130): one let go half way and played again
    /// starts at the half, not at what the others leave; one never played starts at 0.
    #[test]
    fn a_node_played_again_starts_at_the_weight_it_was_left_at() {
        let (a, b) = nodes();
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.0);
        set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 0.5);
        // a is at 0.5 and b at 0.5; a is asked for again over a third of a second.
        set.play(&mut player, ROW_A, a, DONE_BLEND).repeat();
        assert!((set.tweens[&a].weight() - 0.5).abs() < 1e-5);
        advance_weights(&mut set, &mut player, &ClipKinds::default(), 1.0 / 6.0);
        assert!((set.tweens[&a].weight() - 1.0).abs() < 1e-5, "{:?}", set.tweens[&a]);
        // b, let go, went the same way down from its half.
        assert!(set.tweens[&b].is_out());
    }

    /// `SetLinear`: the time is the distance over the rate, so a node at 0.5 reaches 0 in half the blend; a target already
    /// reached is immediate.
    #[test]
    fn a_tween_goes_at_its_rate_from_where_it_is() {
        let mut t = WeightTween::at(0.5);
        t.set_linear(0.0, Duration::from_secs(1));
        assert!((t.update(0.25) - 0.25).abs() < 1e-6);
        assert_eq!(t.update(0.25), 0.0);
        assert!(t.is_out());
        let mut u = WeightTween::at(1.0);
        u.set_linear(1.0, Duration::from_secs(1));
        assert_eq!(u.update(0.1), 1.0);
        let mut v = WeightTween::default();
        v.set_linear(1.0, Duration::ZERO);
        assert_eq!(v.weight(), 1.0);
    }

    /// The share an override clip played at `played` has of the pose: Bevy's blend of the normal layer (at
    /// [`paragon_core::animation::clip_set::NORMAL_LAYER_WEIGHT`]) and then the clip (`creature::anim::Layers`).
    fn override_share(played: f32) -> f32 {
        played / (paragon_core::animation::clip_set::NORMAL_LAYER_WEIGHT + played)
    }

    /// An overlay clip flagged override (#473) has its weight as its share of the pose whatever the normal clips weigh (the
    /// sampler 0x00545020: `slerp(Qn, Qo, Wo)`, the normal tree a ratio of its own): at 0.5 half, at 0 none, and at 1 all of
    /// it. An overlay clip with neither flag is played at its weight, a ratio of the normal tree's (0x008149D0).
    #[test]
    fn an_override_overlay_is_its_weight_of_the_whole() {
        let (a, o) = nodes();
        let normal = AnimationNodeIndex::new(3);
        let mut kinds = ClipKinds::default();
        kinds.insert(o, Sampling::Override);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        player.start(o).repeat();
        player.start(normal).repeat();
        for (base, weight) in [(1.0, 0.5), (1.0, 0.0), (0.4, 0.25)] {
            set.tweens.get_mut(&a).unwrap().set_immediate(base);
            set.set_override(o, weight);
            set.set_override(normal, weight);
            advance_weights(&mut set, &mut player, &kinds, 0.0);
            let wo = player.animation(o).unwrap().weight();
            assert!((override_share(wo) - weight).abs() < 1e-3, "{base} {weight}: {wo}");
            assert_eq!(player.animation(normal).unwrap().weight(), weight);
            set.overrides.clear();
        }
        set.set_override(o, 1.0);
        advance_weights(&mut set, &mut player, &kinds, 0.0);
        assert!(override_share(player.animation(o).unwrap().weight()) > 0.999);
    }

    /// A main clip flagged override (a row whose clip is an overlay's, played through the set) is played at its tween's
    /// weight as its share of the pose, not as a ratio: risen to 1 it is the pose alone where it keys, as the exe's override
    /// pass gives it (0x00545020), and no `MIN_WEIGHT` floor keeps a clip at 0 in the override list (0x008149D0 adds only
    /// entries of weight above 0).
    #[test]
    fn a_main_clip_flagged_override_is_its_tweens_share() {
        let (a, o) = nodes();
        let mut kinds = ClipKinds::default();
        kinds.insert(o, Sampling::Override);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
        set.play(&mut player, ROW_B, o, Duration::from_secs(1));
        advance_weights(&mut set, &mut player, &kinds, 0.0);
        assert_eq!(player.animation(o).unwrap().weight(), 0.0, "an override at 0 is out");
        advance_weights(&mut set, &mut player, &kinds, 0.25);
        let wo = player.animation(o).unwrap().weight();
        assert!((override_share(wo) - 0.25).abs() < 1e-3, "{wo}");
        advance_weights(&mut set, &mut player, &kinds, 1.0);
        assert!(override_share(player.animation(o).unwrap().weight()) > 0.999);
    }

    /// Fixture: the row of the clip the stop tests' root motion holds, and its `AnimName`.
    const HELD_ROW: i32 = 59;
    const HELD_NAME: &str = "turnr90";

    /// The Animations table's name of [`HELD_ROW`] alone.
    struct HeldName;

    impl paragon_core::world::game::Data for HeldName {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::scripting::performer::clips::TABLE_ANIMATIONS && column == "AnimName" && row == HELD_ROW)
                .then(|| HELD_NAME.to_owned())
        }
    }

    /// A creature holding a stop clip's root motion of [`HELD_ROW`], playing `node`; none without the install.
    fn holding(world: &mut World, node: AnimationNodeIndex) -> Option<Entity> {
        let install = crate::test_support::install()?;
        let gad = crate::creature::root_motion::gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("a stop's gad");
        let motion = paragon_core::ai::movement::root_motion::Record::start(
            crate::creature::root_motion::record_clip(gad),
            paragon_core::math::Vec3::ZERO,
            paragon_core::math::Vec3::Y,
            1.0,
            1.0,
            1.0,
        )
        .of_row(HELD_ROW);
        let mut script = paragon_core::world::World::default();
        let module = script.module();
        let object = script.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        script.creature_mut(object).unwrap().root_motion = motion;
        rules::rules_into(world, script);
        let mut player = AnimationPlayer::default();
        player.start(node);
        Some(crate::scripting::objects::spawn_drawing(
            world,
            object,
            (ClipSet::with_table(std::sync::Arc::new(HeldName)), player),
        ))
    }

    /// Whether the creature's record holds a clip.
    fn clip_held(world: &World, creature: Entity) -> bool {
        let object = crate::scripting::objects::drawn_id(world, creature).unwrap();
        rules::rules(world)
            .creature(object)
            .unwrap()
            .root_motion
            .is_root_motion_clip_held()
    }

    /// `AnimBase::StopAnimation` (0x00A606B0) of the clip the root motion holds: the root motion reset at once (0x00A606E3), so
    /// the creature is no longer carried by the clip; the clip stopped on its tree (0x00A60723) and its kept sounds let go
    /// (`ReleaseClipAttachments` 0x00A603C0, 0x00A6072A).
    #[test]
    fn stop_animation_0x00a606b0_of_the_held_clip_ends_its_root_motion() {
        let (node, _) = nodes();
        let mut world = World::new();
        let Some(creature) = holding(&mut world, node) else {
            return;
        };
        stop_animation(&mut world.entity_mut(creature), HELD_NAME, node);
        assert!(!clip_held(&world, creature));
        let e = world.entity(creature);
        assert!(!e.get::<AnimationPlayer>().unwrap().is_playing_animation(node));
        assert_eq!(world.get_mut::<ClipSet>(creature).unwrap().take_released(), [node]);
    }

    /// `AnimBase::StopAnimation` (0x00A606B0) of another clip: the root motion runs on (the names differ at 0x00A606DB), but the
    /// clip stopped is stopped and its sounds let go all the same.
    #[test]
    fn stop_animation_0x00a606b0_of_another_clip_keeps_the_root_motion() {
        let (_, node) = nodes();
        let mut world = World::new();
        let Some(creature) = holding(&mut world, node) else {
            return;
        };
        stop_animation(&mut world.entity_mut(creature), "pause", node);
        assert!(clip_held(&world, creature));
        let e = world.entity(creature);
        assert!(!e.get::<AnimationPlayer>().unwrap().is_playing_animation(node));
        assert_eq!(world.get_mut::<ClipSet>(creature).unwrap().take_released(), [node]);
    }

    /// `AnimBase::StopAnimation` (0x00A606B0) on a creature with no root motion at all (the `JZ` at 0x00A606C3 to 0x00A606E8):
    /// the clip is still stopped on its tree (0x00A60723) and its kept sounds let go (`ReleaseClipAttachments` 0x00A603C0,
    /// 0x00A6072A); the stop of one clip leaves the other playing.
    #[test]
    fn stop_animation_0x00a606b0_stops_and_releases_the_clip_with_no_root_motion() {
        let (node, other) = nodes();
        let mut world = World::new();
        let mut player = AnimationPlayer::default();
        player.start(node);
        player.start(other);
        let creature = world
            .spawn((ClipSet::with_table(std::sync::Arc::new(HeldName)), player))
            .id();
        stop_animation(&mut world.entity_mut(creature), HELD_NAME, node);
        let player = world.get::<AnimationPlayer>(creature).unwrap();
        assert!(!player.is_playing_animation(node));
        assert!(player.is_playing_animation(other));
        assert_eq!(world.get_mut::<ClipSet>(creature).unwrap().take_released(), [node]);
    }

    /// Fixture: the frame's step, and the length of a one-shot that ends a few steps in.
    const STEP: Duration = Duration::from_millis(100);
    const ONE_SHOT_LENGTH: f32 = 0.25;

    /// The frames at which a one-shot's end was seen: Bevy's player finished it, the world held its Done after the frame's
    /// animation, and the world's pass (in `Update`) first heard it.
    #[derive(Resource, Default)]
    struct DoneFrames {
        now: u32,
        ended: Option<u32>,
        applied: Option<u32>,
        heard: Option<u32>,
    }

    /// While the world's pass runs in `Update` and the clips in `PostUpdate`, a one-shot's Done shall be applied to the world
    /// in the `PostUpdate` of the frame after the one in which Bevy's player finished its clip (the set reads `is_finished`
    /// before the players advance), and the world's pass shall first hear it in the frame after that. Today's route, pinned
    /// for the decision on Done's: core's `clip_end` has the exe raise Done with the clip's marks (#532), a frame earlier.
    #[test]
    fn a_one_shots_done_reaches_the_world_after_the_next_frames_world_pass() {
        use bevy::animation::AnimationPlugin;
        use bevy::time::TimeUpdateStrategy;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, ClipSetPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
            .init_resource::<DoneFrames>();
        // A creature whose deactivation waits on its clip's end (`OnAnimEventAnimationDone` 0x00696C50 carries it out).
        let mut script = paragon_core::world::World::default();
        let module = script.module();
        let object = script.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        script.activity_mut(object).unwrap().deactivating = true;
        rules::rules_into(app.world_mut(), script);
        let mut clip = AnimationClip::default();
        clip.set_duration(ONE_SHOT_LENGTH);
        let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
        let (graph, node) = AnimationGraph::from_clip(clip);
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        let (mut set, mut player) = (Body::new(), AnimationPlayer::default());
        set.play(&mut player, ROW_A, node, Duration::ZERO);
        let creature = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            object,
            (set.set, set.rows, player, AnimationGraphHandle(graph)),
        );
        let done = move |world: &paragon_core::world::World| world.activity(object).is_some_and(|o| !o.deactivating);
        app.add_systems(First, |mut frames: ResMut<DoneFrames>| frames.now += 1)
            .add_systems(Update, move |world: &mut World| {
                let heard = done(rules::rules(world));
                let mut frames = world.resource_mut::<DoneFrames>();
                if frames.heard.is_none() && heard {
                    frames.heard = Some(frames.now);
                }
            })
            .add_systems(Last, move |world: &mut World| {
                let finished = world
                    .get::<AnimationPlayer>(creature)
                    .is_some_and(|p| p.animation(node).is_some_and(|a| a.is_finished()));
                let applied = done(rules::rules(world));
                let mut frames = world.resource_mut::<DoneFrames>();
                if frames.ended.is_none() && finished {
                    frames.ended = Some(frames.now);
                }
                if frames.applied.is_none() && applied {
                    frames.applied = Some(frames.now);
                }
            });
        for _ in 0..8 {
            app.update();
        }
        let frames = app.world().resource::<DoneFrames>();
        let ended = frames.ended.expect("the one-shot ended");
        assert_eq!(frames.applied, Some(ended + 1), "applied in the next frame's animation");
        assert_eq!(
            frames.heard,
            Some(ended + 2),
            "heard by the world's pass a frame after that"
        );
    }
}
