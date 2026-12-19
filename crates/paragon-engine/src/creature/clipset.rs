//! A creature's clip set: what the exe's animation set (AnimBase) holds, in Bevy's terms, in place of Bevy's
//! `AnimationTransitions` (review of #368, finding 3; #385).
//!
//! It owns which clip is the main one, every node's weight tween (the exe's `WeightTween`, kept in the node's entry
//! between plays: [`WeightTween`]), the shares of the clips played together under the main one, and where the Done rule
//! is raised. The rows the game reads (core's [`PlayingRows`](paragon_core::animation::playing::PlayingRows): the current, the previous and the next) are the rules'
//! own, a component of the object the creature's drawing draws ([`rows_holder`]): each play records its row there,
//! handed the rows by its caller (`&mut`, at once, as `SetCurrentAnimation` 0x00A5FCC0 records it within the play), and
//! the readers of the rows read them there ([`Rows`], [`RowsMut`]). The rows come and go with the set: a set put on a
//! drawing brings the rows it was made with (or a body's first, [`PlayingRows::default`](paragon_core::animation::playing::PlayingRows::default)) to the drawing's object, and
//! a set taken off takes them away ([`ClipSet`]'s hooks; [`take_rows`] and [`put_rows`] for a drawing made to draw
//! another object).
//!
//! Done: the rule is core's (`paragon_core::animation::clip_end::clip_done`), raised once a play when the main clip
//! ends (in Bevy "the main clip is not repeating and `is_finished()`", clip time, so it follows the play rate), or
//! earlier at the main clip's BlendStart mark ([`ClipSet::end_at_blend_start`], `CCObject::OnAnimEventBlendStart`
//! 0x00696BD0 on a normal clip). The client pass dispatches Done after the other marks from the sweep.
//! For standalone models [`advance`] follows the clips requested with [`ClipSet::then`] at
//! the blend 3.0 ([`DONE_BLEND`]). A clip's play clears what was asked for the clip before it. A death's clip is handed
//! on by Done as any one-shot is: the state `CCObject::OnAnimEventAnimationDone` (0x00696C50) tests is
//! `AnimBase::GetAnimationState` (0x00A5E8A0), 1 for an additive tree node and 2 for an override one, not the
//! Animations table's State column, so a death clip in the normal tree is not faded out and plays its next animation
//! (`TransitionTo`, which `SetCurrentAnimation` 0x00A5FCC0 files) at the blend 3.0, 1/3 s. The dead loop the
//! ExecuteEffect sub-action plays (`(3, 1.0, -2.0, loop)` at 0x007AB368) is a separate rule, for a creature left on a
//! loop that is not lying.
//!
//! The play codes of the exe's blend argument (3.0 a third of a second, 2 instant, -2.0 a fifth of the clip's length)
//! reach [`ClipSet::play`] as the duration they come to: the callers say which.

use std::time::Duration;

use bevy::animation::graph::AnimationNodeIndex;
use bevy::app::{AnimationSystems, PostUpdate};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::WeightTween;
use paragon_core::world::game::Data;

mod advance;
mod playback;
mod rows;
#[cfg(test)]
mod tests;
mod weights;

pub use advance::{Advancing, advance};
pub(crate) use advance::{event_row, finish_world_clips};
pub use playback::stop_animation;
pub use rows::{Rows, RowsMut, rows_holder, rows_in};
pub(crate) use rows::{put_rows, take_rows};
pub(crate) use weights::{apply_override, expire, sync_overrides_mix};

/// The blend the animation set's Done plays the next clip at: the blend code 3.0, a third of a second
/// (`OnAnimEventAnimationDone` 0x00696C50).
pub const DONE_BLEND: Duration = Duration::from_nanos(333_333_333);

/// anim_base's row 1, the pause.
pub const PAUSE_ROW: i32 = 1;

pub use paragon_core::ai::movement::transition::MOVEMENT_ANIMATION;

/// What a clip hands to when it is done: a node, its row where known, whether it loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Hierarchical blend weights driven onto a creature's Bevy `MovementTreeGroups` (`AnimationNodeType::Blend`) each
/// frame. Inactive for headless unit tests without a `MovementGraph`.
#[derive(Clone, Debug, Default)]
pub(crate) struct MovementBlend {
    /// Whether this clip set is driving a hierarchical `MovementGraph` (false in flat unit tests).
    pub(crate) enabled: bool,
    /// Active movement tree (`false` = exploring, `true` = combat).
    pub(crate) combat: bool,
    /// Root weight tween of the active movement tree (`MovementTree` / `CombatMoveTree`).
    pub(crate) tree_weight: WeightTween,
    /// `Motion` blend group weight tween under the movement tree root.
    pub(crate) motion_weight: WeightTween,
    /// `Transition` blend group weight tween under the movement tree root.
    pub(crate) transition_weight: WeightTween,
    /// Live group weights synced from `MoveTweens`: `(walk, run, walk_forward, walk_backward)`.
    pub(crate) group_weights: (f32, f32, f32, f32),
    /// Active movement leaf weights `(node, local_leaf_weight)` driven directly on `AnimationPlayer`.
    pub(crate) leaf_weights: Vec<(AnimationNodeIndex, f32)>,
    /// Waiting for `tree_weight` to reach 0 so `DeactivateWhenFaded` (0x00A69DF0) stops leaves.
    pub(crate) deactivating: bool,
    /// Waiting for `motion_weight` to reach 0 during a transition so motion leaves stop cleanly.
    pub(crate) motion_deactivating: bool,
}

/// A creature's clip set; on the entity of its [`AnimationPlayer`](bevy::animation::AnimationPlayer). Put on a drawing, it brings its body's rows to the
/// drawing's object ([`ClipSet::bodied`]); taken off, it takes them away ([`ClipSet::unbodied`]).
#[derive(Component, Default, Clone, Debug)]
#[component(on_insert = ClipSet::bodied, on_remove = ClipSet::unbodied)]
pub struct ClipSet {
    main: Option<AnimationNodeIndex>,
    /// The weight tween of each node played through the set, kept for good (the exe keeps it in the node's entry).
    tweens: HashMap<AnimationNodeIndex, WeightTween>,
    /// Root weight tween of each non-movement animation tree (`ModelAnimationTree::entries.Back().tween`,
    /// `AnimBase::PlayCurrentAnimation` 0x00A5F9C0 / `ModelAnimationTree::CollectActiveClips` 0x008149D0). Trees not
    /// yet faded out start at `1.0` (`AnimationTree::CreateInstance` 0x00813510, `AnimationTree.cpp:315-319`).
    tree_tweens: HashMap<String, WeightTween>,
    /// Non-movement root tree name (lowercased, without extension) owning each clip node (`AnimBase::FindTreeNameForClip`
    /// 0x00A5E730).
    node_trees: HashMap<AnimationNodeIndex, String>,
    /// The clips being let go, stopped when their weight is out.
    releasing: Vec<AnimationNodeIndex>,
    /// The clips whose weight was set to 0 by a play since the sounds attached to them were last released
    /// (`take_released`).
    released: Vec<AnimationNodeIndex>,
    /// The install whose animation table a play reads for the next animation (none in a set made without one).
    table: Option<AnimTable>,
    /// The clips Done is asked to hand to, in turn, when the main clip is done (0x00696C50).
    next: Vec<Next>,
    /// The movement tree's leaves, kept across frames in which the controller is throttled.
    shares: Vec<weights::MovementShare>,
    /// Hierarchical movement blend-tree state when driven via `Performer::movement`.
    movement: MovementBlend,
    /// The locomotion loop leaves currently driven by the movement controller (walk, run, run leans, and combat strafe
    /// leaves), so a non-movement play (`DIE`, `PAUSE`, attacks, casts) or `HardStop` (`StopLeafClips` 0x00A69AA0) can
    /// fade or stop every active companion leaf together.
    movement_leaves: Vec<AnimationNodeIndex>,
    /// The active one-shot overlays. A draw can still be playing when a sheathe starts.
    overlays: Vec<(AnimationNodeIndex, i32)>,
    /// The row of the main clip that can still raise Done. A mark in the same sweep
    /// can change the object's current row before this clip's end is dispatched.
    pending_done: Option<i32>,
    /// The main clip reached its BlendStart mark as the row playing: its Done comes now, before its end.
    ended_early: bool,
}

/// The animation table a clip set's plays read (`ClipSet::with_table`): the install's
/// (`paragon_data::install_data::InstallTable`).
#[derive(Clone)]
pub struct AnimTable(pub std::sync::Arc<dyn Data + Send + Sync>);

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
    pub fn with_table(table: std::sync::Arc<dyn Data + Send + Sync>) -> Self {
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
            ..Self::default()
        }
    }

    /// [`with_table`](Self::with_table) over the install's tables.
    pub fn of_install(install: &std::sync::Arc<paragon_assets::Index>) -> Self {
        Self::with_table(std::sync::Arc::new(paragon_data::install_data::InstallTable(
            install.clone(),
        )))
    }
}

/// Flushes `AssetEvent::Added` for newly spawned or replaced [`AnimationGraphHandle`]s before Bevy's
/// `AnimationSystems` runs in `PostUpdate`.
///
/// Bevy's `AssetEventSystems` runs after `AnimationSystems`, so without priming `thread_animation_graphs` on the
/// spawn frame, newly created or redrawn creatures (such as the character creation paperdoll, cutscene figures, and
/// redressed heroes) render in bind T-pose for one frame before their animation graph is threaded.
fn prime_new_animation_graphs(
    added: Query<&AnimationGraphHandle, Changed<AnimationGraphHandle>>,
    events: Option<ResMut<bevy::ecs::message::Messages<AssetEvent<AnimationGraph>>>>,
) {
    if added.is_empty() {
        return;
    }
    let Some(mut events) = events else { return };
    for handle in &added {
        events.write(AssetEvent::Added { id: handle.id() });
    }
}

pub struct ClipSetPlugin;

impl Plugin for ClipSetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                prime_new_animation_graphs.before(AnimationSystems),
                advance
                    .before(bevy::animation::advance_animations)
                    .in_set(AnimationSystems),
                expire.after(bevy::animation::animate_targets).in_set(AnimationSystems),
            ),
        );
    }
}
