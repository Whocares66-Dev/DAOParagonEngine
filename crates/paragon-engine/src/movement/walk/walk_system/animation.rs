//! Movement transitions, locomotion loops and the movement tree's animation weights.

use crate::creature::clipset::{ClipSet, MOVEMENT_ANIMATION, PAUSE_ROW};
use crate::creature::root_motion::{RecordView, TransitionPlay};
use crate::movement::transition::{ClipMotions, StopClips};
use crate::movement::walk::start_stop::{
    MoveClips, clear_transition, enter_start, enter_stop, next_animation_clip, played_seconds, stop_row_of,
    transition_clip,
};
use crate::scripting::performer::MOVE_BLEND;
use crate::world::level::hero::StrafeClips;
use crate::world::level::{ClipTree, Install, Walker};
use bevy::prelude::*;
use paragon_core::ai::movement::anim_controller::MovementAnimController;
use paragon_core::ai::movement::frame_step::StopClip;
use paragon_core::ai::movement::frame_update::MovementAnimation;
use paragon_core::ai::movement::movement_controller::{MovementController, StandingTurn};
use paragon_core::ai::movement::transition::{Held, Kind, TurnClip, enter_turn_in_place, turn_row};
use paragon_core::ai::movement::{Motion, MoveFlags, MoveInput, MoveShare, move_rate};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::math::Vec3 as CoreVec3;

/// The movement controller of a creature with an animation graph.
type Controller = MovementController<AnimationNodeIndex>;

/// A drawn creature's movement animation as core's update asks it (`MovementAnimController` with the creature's root
/// motion): its transition clips found in its trees (`transition_clip`), played on its animation player and clip set,
/// each carried by a root motion begun where the creature stood as the update began; its loops weighed by the anim
/// input.
pub(super) struct WalkerAnimation<'a, 'r, 'w, 's> {
    pub(super) commands: &'a mut Commands<'w, 's>,
    pub(super) entity: Entity,
    /// The creature as the update began.
    pub(super) at: Transform,
    pub(super) install: Option<&'a Install>,
    pub(super) tree: Option<&'a ClipTree>,
    pub(super) performer: Option<&'a crate::scripting::performer::Performer>,
    pub(super) motions: &'a mut ClipMotions,
    pub(super) player: Option<&'r mut AnimationPlayer>,
    pub(super) transitions: Option<&'r mut ClipSet>,
    /// The rows its plays record (core's `PlayingRows`, held out of its object with the clip set).
    pub(super) rows: Option<&'r mut PlayingRows>,
    /// The creature's root motion record as the update began, with the plays and resets the update queued.
    pub(super) root: &'a mut RecordView,
    /// The creature's root motion record as the update began (none with no script object).
    pub(super) record: Option<&'a paragon_core::ai::movement::root_motion::Record>,
    pub(super) clips: MoveClips,
    /// The combat movement tree's strafe leaves, where the creature has them.
    pub(super) strafe_clips: Option<StrafeClips>,
    /// The strafe leaves where they play: in combat with a move target, as the frame began.
    pub(super) strafe: Option<StrafeClips>,
    pub(super) in_combat: bool,
    /// Its move runs and it has a run (#34).
    pub(super) run: bool,
}

/// The creature's desired locomotion loop mode for the current frame, mutually exclusive by construction.
#[derive(Clone, Copy)]
enum LocomotionMode {
    /// Standing still, stopping, or below the speed floor: no loop leaves should play.
    None,
    /// Walking, running, or leaning on the active stance's cycle leaves.
    Cycles { main: AnimationNodeIndex, rate: f32 },
    /// Strafing in combat toward a move target (`in_combat && move_target.is_some()`).
    Strafe {
        set: StrafeClips,
        rate: f32,
        weights: [f32; 6],
    },
}

impl WalkerAnimation<'_, '_, '_, '_> {
    /// Whether `node` belongs to the active stance's cycle or lean leaves.
    fn is_active_cycle_leaf(clips: &MoveClips, node: AnimationNodeIndex) -> bool {
        clips.walk == Some(node)
            || clips.run == Some(node)
            || clips.run_lean.is_some_and(|(l, r)| l == node || r == node)
    }

    /// Walk/run cycle nodes of any alternate stance (exploring vs. fighting) that are not in the
    /// active stance's `clips`: these can still be playing when `stance` swaps cycles mid-move.
    fn other_stance_nodes(&self) -> [Option<AnimationNodeIndex>; 4] {
        let mut out = [None; 4];
        let mut count = 0;
        if let Some(performer) = self.performer {
            for stance in [performer.exploring, performer.fighting].into_iter().flatten() {
                for node in [stance.walk, stance.run].into_iter().flatten().map(|(n, _)| n) {
                    if Some(node) != self.clips.walk
                        && Some(node) != self.clips.run
                        && !out[..count].contains(&Some(node))
                    {
                        out[count] = Some(node);
                        count += 1;
                    }
                }
            }
        }
        out
    }
}

/// Fades out an unwanted secondary leaf over `MOVE_BLEND`, or stops it directly when there is no `ClipSet`.
fn release_or_stop(player: &mut AnimationPlayer, transitions: Option<&mut ClipSet>, node: AnimationNodeIndex) {
    match transitions {
        Some(clip_set) => clip_set.let_go(player, node, MOVE_BLEND),
        None => {
            player.stop(node);
        }
    }
}

/// Whether `node` is a cycle the set is fading out (`ClipSet::is_releasing`): left to fade over the blend rather
/// than stopped with the speed (`0x00A6B6C0`, DAOLib dev/ANIMATION.md "Movement animation"), so a stop clip's first
/// frames are drawn over the stride, not over a bare pose.
fn is_releasing(transitions: Option<&ClipSet>, node: AnimationNodeIndex) -> bool {
    transitions.is_some_and(|c| c.is_releasing(node))
}

/// Ensures `node` is playing as a repeating loop at `speed`, seeking when newly started or restarted.
fn ensure_looping(player: &mut AnimationPlayer, node: AnimationNodeIndex, speed: f32, seek: Option<f32>) -> bool {
    if !player.is_playing_animation(node) {
        let active = player.play(node).repeat();
        if let Some(at) = seek {
            active.set_seek_time(at);
        }
    } else if let Some(at) = seek
        && let Some(active) = player.animation_mut(node)
    {
        active.set_seek_time(at);
    }
    if let Some(active) = player.animation_mut(node) {
        active.set_speed(speed);
        true
    } else {
        false
    }
}

/// Shared playback clock for a movement group (`MovementAnimController::StartLeafClips` 0x00A69AD0 /
/// `Object::PlayAnimationNodes` 0x00548730): keeps the active leaf time while armed with `Motion` weight >= 0.01,
/// and restarts at `MvmtSetOffset` (or 0.0) when unarmed or faded below 0.01.
#[derive(Clone, Copy)]
struct GroupClock {
    /// `(seek_time, max_weight)` of the strongest non-releasing playing leaf in the group.
    active: Option<(f32, f32)>,
    /// Resolved seek time once the group enters or starts a leaf this update, plus whether
    /// `restart_loops_phase` requested restarting already-playing silent leaves.
    resolved: Option<(f32, bool)>,
}

impl GroupClock {
    fn of(
        player: &AnimationPlayer,
        transitions: Option<&ClipSet>,
        leaves: impl IntoIterator<Item = AnimationNodeIndex>,
    ) -> Self {
        let mut active: Option<(f32, f32)> = None;
        for node in leaves {
            if is_releasing(transitions, node) {
                continue;
            }
            let Some(playing) = player.animation(node) else {
                continue;
            };
            let weight = playing.weight();
            if active.is_none_or(|(_, best)| weight > best) {
                active = Some((playing.seek_time(), weight));
            }
        }
        Self { active, resolved: None }
    }

    fn for_tree(
        player: &AnimationPlayer,
        transitions: Option<&ClipSet>,
        tree: &crate::creature::anim::MovementTreeNodes,
    ) -> Self {
        let leaves = [tree.walk_forward, tree.walk_backward, tree.run]
            .into_iter()
            .flatten()
            .chain(tree.run_lean.into_iter().flat_map(|(l, r)| [l, r]))
            .chain(tree.strafe.into_iter().flatten());
        Self::of(player, transitions, leaves)
    }

    fn resolve(&mut self, anim: &mut MovementAnimController<AnimationNodeIndex>) -> (f32, bool) {
        *self.resolved.get_or_insert_with(|| {
            let (armed, motion_weight) = self.active.map_or((false, 0.0), |(_, w)| (true, w));
            match anim.restart_loops_phase(armed, motion_weight) {
                Some(offset) => (offset, true),
                None => (self.active.map_or(0.0, |(seek, _)| seek), false),
            }
        })
    }

    fn seek_for(
        &mut self,
        player: &AnimationPlayer,
        node: AnimationNodeIndex,
        anim: &mut MovementAnimController<AnimationNodeIndex>,
    ) -> Option<f32> {
        if !player.is_playing_animation(node) {
            Some(self.resolve(anim).0)
        } else if let Some((seek, true)) = self.resolved {
            Some(seek)
        } else {
            None
        }
    }
}

impl WalkerAnimation<'_, '_, '_, '_> {
    /// The creature's clips as the stop band measures them: its trees' and its root motion record's.
    fn stop_clips(&self) -> StopClips<'_> {
        StopClips {
            install: self.install.map(|i| &*i.0),
            tree: self.tree.copied(),
            performer: self.performer,
            record: self.record,
        }
    }
}

impl StopClip for WalkerAnimation<'_, '_, '_, '_> {
    fn row_clip(&self, row: i32) -> Option<(CoreVec3, Option<CoreVec3>)> {
        self.stop_clips().row_clip(row)
    }

    fn root_clip(&self) -> Option<(CoreVec3, Option<CoreVec3>)> {
        self.stop_clips().root_clip()
    }
}

impl MovementAnimation<AnimationNodeIndex> for WalkerAnimation<'_, '_, '_, '_> {
    fn animated(&self) -> bool {
        self.player.is_some()
    }

    fn measures_stop_clip(&self) -> bool {
        self.install.is_some() && self.player.is_some()
    }

    fn combat_tree(&self) -> bool {
        self.in_combat
            && (self.strafe_clips.is_some()
                || self
                    .performer
                    .is_some_and(crate::scripting::performer::Performer::has_combat_movement_tree))
    }

    fn root_motion_clip_held(&self) -> bool {
        self.root.is_root_motion_clip_held()
    }

    fn played_ms(&self, node: &AnimationNodeIndex) -> i32 {
        paragon_core::animation::animation_time_ms(played_seconds(self.player.as_deref(), *node))
    }

    fn enter_start(
        &mut self,
        controller: &mut Controller,
        remaining: f32,
        target_speed: f32,
    ) -> Option<Held<AnimationNodeIndex>> {
        let combat_tree = self.combat_tree();
        let running = paragon_core::ai::movement::is_run_speed(target_speed, controller.run_speed);
        let mut cached = controller
            .start_clip(running)
            .and_then(|(row, _)| transition_clip(self.motions, self.install, self.performer, self.tree, row));
        if cached.is_some()
            && let (Some(p), Some(transitions)) = (self.performer, self.transitions.as_deref_mut())
            && p.movement.is_some()
        {
            transitions.activate_transition_group(combat_tree, MOVE_BLEND);
        }
        enter_start(
            self.commands,
            self.entity,
            controller,
            &self.at,
            self.root,
            remaining,
            target_speed,
            &mut |_| cached.take(),
            self.performer,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut().zip(self.rows.as_deref_mut()),
        )
    }

    fn enter_stop(&mut self, controller: &Controller, remaining: f32) -> Option<Held<AnimationNodeIndex>> {
        let combat_tree = self.combat_tree();
        let stop = transition_clip(
            self.motions,
            self.install,
            self.performer,
            self.tree,
            stop_row_of(controller),
        );
        if stop.is_some()
            && let (Some(p), Some(transitions)) = (self.performer, self.transitions.as_deref_mut())
            && p.movement.is_some()
        {
            transitions.activate_transition_group(combat_tree, MOVE_BLEND);
        }
        enter_stop(
            self.commands,
            self.entity,
            controller,
            &self.at,
            self.root,
            stop.map(|s| (s, remaining)),
            self.performer,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut().zip(self.rows.as_deref_mut()),
        )
    }

    fn enter_turn_in_place(&mut self, controller: &Controller, turn: StandingTurn) -> Option<Held<AnimationNodeIndex>> {
        let degrees = turn.degrees;
        let row = turn_row(degrees, turn.left)?;
        let combat_tree = self.combat_tree();
        let clip = transition_clip(self.motions, self.install, self.performer, self.tree, row);
        let (Some((node, Some((gad, _)))), Some(player), Some(transitions), Some(rows)) = (
            clip,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) else {
            return None;
        };
        if self.performer.is_some_and(|p| p.movement.is_some()) {
            transitions.activate_transition_group(combat_tree, MOVE_BLEND);
        }
        // The rate and yaw scale core's `enter_turn_in_place` gives of the clip's gob track.
        let TurnClip { rate, yaw_scale } = enter_turn_in_place(
            &crate::creature::root_motion::GadClip(gad.clone()),
            degrees,
            combat_tree,
        );
        debug!("turn row {row}: {degrees:.1} degrees, rate {rate:.3}, yaw x{yaw_scale:.3}");
        self.root.play(
            self.commands,
            self.entity,
            TransitionPlay {
                gad,
                row,
                place: self.at.translation,
                orientation: controller.orientation,
                translation_scale: 1.0,
                yaw_scale,
                rate,
            },
        );
        let next = next_animation_clip(rows, self.performer);
        transitions
            .play_transition(rows, player, node, MOVE_BLEND, next)
            .set_speed(rate);
        Some(Held {
            kind: Kind::Turn,
            row,
            node,
        })
    }

    fn clear_transition(&mut self, held: &Held<AnimationNodeIndex>) {
        clear_transition(
            self.commands,
            self.entity,
            held,
            self.root,
            self.player.as_deref(),
            self.transitions.as_deref_mut(),
        );
    }

    fn resume_loops(&mut self, anim: &mut MovementAnimController<AnimationNodeIndex>, running: bool) {
        // Its run takes up where a clip's MvmtSetOffset said (`StartLeafClips` 0x00A69AD0).
        let combat_tree = self.combat_tree();
        if let (Some(p), Some(player), Some(transitions), Some(rows)) = (
            self.performer,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) && let Some((cycle, rate)) = p.cycle(running)
        {
            if p.movement.is_some() {
                transitions.activate_motion(combat_tree, MOVE_BLEND);
            }
            let prev = (!transitions.is_releasing(cycle))
                .then(|| player.animation(cycle))
                .flatten()
                .map(|a| (a.seek_time(), a.weight()));
            let (armed, motion_weight) = prev.map_or((false, 0.0), |(_, w)| (true, w));
            let seek = anim
                .restart_loops_phase(armed, motion_weight)
                .or_else(|| prev.map(|(t, _)| t));
            let active = transitions
                .play_movement(rows, player, cycle, MOVE_BLEND)
                .repeat()
                .set_speed(rate);
            if let Some(seek) = seek {
                active.set_seek_time(seek);
            }
        }
    }

    fn enter_idle(&mut self) {
        // `MovementAnimController::EnterIdle` (0x00A6ABF0): where the current animation is the movement tree
        // (`rows.current() == MOVEMENT_ANIMATION`), play the pause over `MOVE_BLEND`; leave casts, swings,
        // scripted rows, and an already-playing pause untouched.
        if let Some(performer) = self.performer {
            if let Some(&(pause, _)) = performer.clips.get(&PAUSE_ROW) {
                if let (Some(player), Some(transitions), Some(rows)) = (
                    self.player.as_deref_mut(),
                    self.transitions.as_deref_mut(),
                    self.rows.as_deref_mut(),
                ) && let Some(active) = transitions.enter_idle(rows, player, pause, MOVE_BLEND)
                {
                    active.repeat();
                }
                return;
            }
            if self.install.is_some() {
                // `PAUSE_ROW` is not yet cached for the live `TreeSet` (e.g. `combat_sheathed` or a mode tree):
                // load and enter idle through the single live-tree `PAUSE_ROW` resolver instead of falling back
                // to the binary `performer.pause` side-channel.
                let entity = self.entity;
                self.commands.queue(move |world: &mut World| {
                    crate::scripting::performer::clips::enter_idle_in_world(world, entity);
                });
                return;
            }
        }
        let Some(pause) = self.performer.map(|p| p.pause).or(self.clips.pause) else {
            return;
        };
        let Some(player) = self.player.as_deref_mut() else {
            return;
        };
        if let (Some(transitions), Some(rows)) = (self.transitions.as_deref_mut(), self.rows.as_deref_mut()) {
            if let Some(active) = transitions.enter_idle(rows, player, pause, MOVE_BLEND) {
                active.repeat();
            }
        } else if self.performer.is_none() {
            player.play(pause).repeat();
        }
    }

    fn play_loops(&mut self, controller: &mut Controller, input: MoveInput, flags: MoveFlags, ms: i32) {
        if self.performer.is_some_and(|p| p.movement.is_some()) {
            self.play_loops_hierarchical(controller, input, flags, ms);
            return;
        }
        let other_stance = self.other_stance_nodes();
        let strafe_clips = self.strafe_clips;
        let clips = self.clips;
        let (strafe, run) = (self.strafe, self.run);
        // The anim controller's combat byte (+0x6C, `SetCombat` 0x00A6BE40), set by the update's head from the
        // creature's trees: the weights and the lean read it (`UpdateMotionWeights` 0x00A6B7A0, `ComputeRunLean`
        // 0x00A6A9A0).
        let combat = controller.anim.combat();
        let Some(player) = self.player.as_deref_mut() else {
            return;
        };
        let mut transitions = self.transitions.as_deref_mut();
        let rows = self.rows.as_deref_mut();
        let cycle = if run { clips.run } else { clips.walk };
        let anim_speed = input.speed;
        let rate = move_rate(
            anim_speed,
            (controller.walk_speed, controller.clip_speed),
            (controller.run_speed, controller.run_clip_speed),
        );

        // Phase 1: determine the single mutually exclusive locomotion mode for this frame.
        // Only run locomotion loops while the movement controller is actively moving and locomotion
        // owns the main clip (not during casts, attacks, sheathing, or scripted animations).
        let locomotion_owns_main = rows
            .as_deref()
            .is_none_or(|r| r.current() == MOVEMENT_ANIMATION || r.current() == PAUSE_ROW);
        let mode = if locomotion_owns_main && controller.motion == Motion::Moving && controller.speed > 0.01 {
            if let Some(set) = strafe {
                let strafe_pair = (set.speed, set.clip_speed);
                LocomotionMode::Strafe {
                    set,
                    rate: move_rate(anim_speed, strafe_pair, strafe_pair),
                    weights: paragon_core::ai::strafe::weights(flags.strafe()),
                }
            } else if let Some(main) = cycle {
                LocomotionMode::Cycles { main, rate }
            } else {
                LocomotionMode::None
            }
        } else {
            LocomotionMode::None
        };
        let walking = matches!(mode, LocomotionMode::Cycles { .. });
        let strafing = matches!(mode, LocomotionMode::Strafe { .. });

        // Update movement tree weight tweens (`UpdateMotionWeights` 0x00A6B7A0 / `ComputeRunLean` 0x00A6A9A0).
        let lean_clips = clips.run_lean.is_some();
        let (walk_speed, run_speed) = (controller.walk_speed, controller.run_speed);
        let heading = controller.orientation.xy();
        let lean = controller.anim.lean_mut();
        let set = paragon_core::ai::movement::motion::update_motion_weights(
            &flags,
            combat,
            anim_speed,
            walk_speed,
            run_speed,
            || {
                paragon_core::ai::movement::motion::compute_run_lean(
                    lean,
                    lean_clips,
                    combat,
                    &flags,
                    (anim_speed, run_speed),
                    ms,
                    heading,
                )
            },
        );
        if set.reset_lean {
            controller.anim.lean_mut().reset();
        }
        let blended = clips.walk.is_some() && clips.run.is_some() && clips.walk != clips.run && (run || !combat);
        let run_target = if flags.backward || blended || run { set.run } else { 1.0 };
        controller
            .anim
            .set_move_weights(walking, run_target, set.run_forward, set.run_lean);
        let now = controller.anim.weights().unwrap_or_default();
        let (left_target, right_target) = set.run_lean.unwrap_or((0.0, 0.0));
        let run_weight = now.run.max(run_target);

        let mut shares = [(AnimationNodeIndex::new(0), 0.0); 6];
        let mut share_count = 0;
        let mut active_leaves = [AnimationNodeIndex::new(0); 10];
        let mut leaf_count = 0;
        let mut group_clock = match mode {
            LocomotionMode::Strafe { set, .. } => GroupClock::of(player, transitions.as_deref(), set.nodes),
            LocomotionMode::Cycles { .. } => {
                let leaves = [clips.walk, clips.run]
                    .into_iter()
                    .flatten()
                    .chain(clips.run_lean.into_iter().flat_map(|(l, r)| [l, r]));
                GroupClock::of(player, transitions.as_deref(), leaves)
            }
            LocomotionMode::None => GroupClock {
                active: None,
                resolved: None,
            },
        };

        // Phase 2: reconcile `ClipSet::main` against `mode` before cleaning up leaves so any
        // crossfade between strafe, cycles, stance switches, or idle marks the outgoing main clip
        // `releasing` over `MOVE_BLEND`.
        if let (Some(clip_set), Some(rows)) = (transitions.as_deref_mut(), rows) {
            match mode {
                LocomotionMode::Strafe {
                    set, rate: strafe_rate, ..
                } => {
                    if clip_set.main() != Some(set.nodes[0]) {
                        let (seek, _) = group_clock.resolve(&mut controller.anim);
                        clip_set
                            .play_movement(rows, player, set.nodes[0], MOVE_BLEND)
                            .repeat()
                            .set_speed(strafe_rate)
                            .set_seek_time(seek);
                    }
                }
                LocomotionMode::Cycles { main, rate } => {
                    if !clip_set.main().is_some_and(|m| Self::is_active_cycle_leaf(&clips, m)) {
                        let (seek, _) = group_clock.resolve(&mut controller.anim);
                        clip_set
                            .play_movement(rows, player, main, MOVE_BLEND)
                            .repeat()
                            .set_speed(rate)
                            .set_seek_time(seek);
                    }
                }
                LocomotionMode::None => {}
            }
        }

        // Phase 3 & 4: start/update every desired leaf for `mode` and uniformly stop or release
        // every unwanted locomotion leaf (active stance cycles/leans, alternate stance cycles, and
        // all 6 strafe leaves).
        let mut stopped = [AnimationNodeIndex::new(0); 14];
        let mut stopped_count = 0;
        let mut queue_stop = |node: AnimationNodeIndex| {
            if !stopped[..stopped_count].contains(&node) {
                stopped[stopped_count] = node;
                stopped_count += 1;
            }
        };

        let lean_leaves = clips.run_lean.into_iter().flat_map(|(left, right)| {
            [
                (left, walking && now.left.max(left_target) > 0.0, MoveShare::LeanLeft),
                (
                    right,
                    walking && now.right.max(right_target) > 0.0,
                    MoveShare::LeanRight,
                ),
            ]
        });
        let cycle_leaves = [(clips.walk, MoveShare::Walk { blended }), (clips.run, MoveShare::Run)]
            .into_iter()
            .filter_map(|(node, share)| {
                let node = node?;
                let wanted = walking
                    && (Some(node) == cycle || (blended && (Some(node) != clips.run || run || run_weight > 0.0)));
                Some((node, wanted, share))
            });
        for (node, wanted, share) in lean_leaves.chain(cycle_leaves) {
            if wanted {
                let seek = group_clock.seek_for(player, node, &mut controller.anim);
                if ensure_looping(player, node, rate, seek) {
                    controller.anim.add_share(node, share);
                    if leaf_count < active_leaves.len() && !active_leaves[..leaf_count].contains(&node) {
                        active_leaves[leaf_count] = node;
                        leaf_count += 1;
                    }
                }
            } else if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                match mode {
                    LocomotionMode::Cycles { .. } => {
                        player.stop(node);
                    }
                    LocomotionMode::Strafe { .. } => release_or_stop(player, transitions.as_deref_mut(), node),
                    LocomotionMode::None => queue_stop(node),
                }
            }
        }

        for node in other_stance.into_iter().flatten() {
            if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                match mode {
                    LocomotionMode::None => queue_stop(node),
                    LocomotionMode::Cycles { .. } | LocomotionMode::Strafe { .. } => {
                        release_or_stop(player, transitions.as_deref_mut(), node);
                    }
                }
            }
        }

        if let Some(set) = strafe_clips {
            match mode {
                LocomotionMode::Strafe {
                    rate: strafe_rate,
                    weights,
                    ..
                } => {
                    for (i, (&node, weight)) in set.nodes.iter().zip(weights).enumerate() {
                        if weight > 0.0 || i == 0 {
                            let seek = group_clock.seek_for(player, node, &mut controller.anim);
                            if ensure_looping(player, node, strafe_rate, seek) {
                                shares[share_count] = (node, weight);
                                share_count += 1;
                                if leaf_count < active_leaves.len() && !active_leaves[..leaf_count].contains(&node) {
                                    active_leaves[leaf_count] = node;
                                    leaf_count += 1;
                                }
                            }
                        } else if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                            release_or_stop(player, transitions.as_deref_mut(), node);
                        }
                    }
                }
                LocomotionMode::Cycles { .. } => {
                    for &node in &set.nodes {
                        if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                            release_or_stop(player, transitions.as_deref_mut(), node);
                        }
                    }
                }
                LocomotionMode::None => {
                    for &node in &set.nodes {
                        if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                            queue_stop(node);
                        }
                    }
                }
            }
        }

        // Stop non-releasing locomotion leaves together (`StopLeafClips` 0x00A69AA0 / `StopClipGroup` 0x00A60740).
        let stopped = &stopped[..stopped_count];
        if !stopped.is_empty() {
            match transitions.as_deref_mut() {
                Some(set) => set.stop_clip_group(player, stopped),
                None => {
                    for &node in stopped {
                        player.stop(node);
                    }
                }
            }
        }
        if walking || strafing {
            stop_inactive_pause(self.performer, clips.pause, transitions.as_deref(), player);
        }
        if let Some(set) = transitions {
            set.set_strafe_shares(&shares[..share_count], flags.backward);
            set.set_movement_leaves(&active_leaves[..leaf_count]);
        }
    }
}

impl WalkerAnimation<'_, '_, '_, '_> {
    /// Hierarchical Bevy `MovementTreeGroups` locomotion loop update (`UpdateMotionWeights` 0x00A6B7A0 /
    /// `UpdateStrafeWeights` 0x00A6B9B0 / `DeactivateWhenFaded` 0x00A69DF0): supports exploring `walkb`, partial
    /// combat strafe trees, 4.0/s strafe leaf tweening, and tree-root fade-out to idle.
    fn play_loops_hierarchical(&mut self, controller: &mut Controller, input: MoveInput, flags: MoveFlags, ms: i32) {
        let Some(movement) = self.performer.and_then(|p| p.movement.as_ref()) else {
            return;
        };
        let combat_active = self.in_combat && movement.combat.is_some();
        let active_tree = movement.active(combat_active);
        let combat = controller.anim.combat();
        let Some(player) = self.player.as_deref_mut() else {
            return;
        };
        let mut transitions = self.transitions.as_deref_mut();
        let rows = self.rows.as_deref_mut();
        let anim_speed = input.speed;
        let rate = move_rate(
            anim_speed,
            (controller.walk_speed, controller.clip_speed),
            (controller.run_speed, controller.run_clip_speed),
        );
        let locomotion_owns_main = rows
            .as_deref()
            .is_none_or(|r| r.current() == MOVEMENT_ANIMATION || r.current() == PAUSE_ROW);
        let moving = locomotion_owns_main && controller.motion == Motion::Moving && controller.speed > 0.01;
        let strafe_ready = combat_active
            && controller.move_target.is_some()
            && active_tree.has_strafe()
            && movement.strafe_speed.is_some();
        let strafing = moving && strafe_ready;
        let cycle_anchor = if flags.backward {
            active_tree
                .walk_backward
                .or(active_tree.walk_forward)
                .or(active_tree.run)
        } else if self.run {
            active_tree.run.or(active_tree.walk_forward)
        } else {
            active_tree.walk_forward.or(active_tree.run)
        };
        let walking = moving && !strafing && cycle_anchor.is_some();

        let mut active_leaves: Vec<AnimationNodeIndex> = Vec::with_capacity(10);
        let mut leaf_weights: Vec<(AnimationNodeIndex, f32)> = Vec::with_capacity(10);
        let mut group_clock = GroupClock::for_tree(player, transitions.as_deref(), active_tree);

        if strafing {
            let strafe_speed = movement.strafe_speed.unwrap_or(controller.walk_speed);
            let strafe_pair = (strafe_speed, movement.strafe_clip_speed);
            let strafe_rate = move_rate(anim_speed, strafe_pair, strafe_pair);
            let raw_weights = paragon_core::ai::strafe::weights(flags.strafe());
            controller.anim.set_strafe_weights(flags.backward, raw_weights);
            let tweened = controller.anim.strafe_weights();
            let (fwd_w, bwd_w) = controller.anim.walk_direction();
            let anchor = active_tree
                .strafe
                .iter()
                .flatten()
                .copied()
                .next()
                .expect("checked has_strafe");
            if let (Some(clip_set), Some(rows)) = (transitions.as_deref_mut(), rows) {
                clip_set.activate_motion(true, MOVE_BLEND);
                if clip_set.main() != Some(anchor) {
                    let (seek, _) = group_clock.resolve(&mut controller.anim);
                    clip_set
                        .play_movement(rows, player, anchor, MOVE_BLEND)
                        .repeat()
                        .set_speed(strafe_rate)
                        .set_seek_time(seek);
                }
            }
            for (i, slot) in active_tree.strafe.into_iter().enumerate() {
                let Some(node) = slot else { continue };
                let leaf_w = tweened[i];
                if leaf_w > 0.0 || raw_weights[i] > 0.0 || node == anchor {
                    let seek = group_clock.seek_for(player, node, &mut controller.anim);
                    if ensure_looping(player, node, strafe_rate, seek) {
                        active_leaves.push(node);
                        leaf_weights.push((node, leaf_w));
                    }
                } else if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                    player.stop(node);
                }
            }
            if let Some(set) = transitions.as_deref_mut() {
                set.set_movement_group_state((1.0, 0.0, fwd_w, bwd_w), &leaf_weights);
                set.set_movement_leaves(&active_leaves);
            }
        } else if walking {
            let lean_clips = active_tree.run_lean.is_some();
            let (walk_speed, run_speed) = (controller.walk_speed, controller.run_speed);
            let heading = controller.orientation.xy();
            let lean = controller.anim.lean_mut();
            let set = paragon_core::ai::movement::motion::update_motion_weights(
                &flags,
                combat,
                anim_speed,
                walk_speed,
                run_speed,
                || {
                    paragon_core::ai::movement::motion::compute_run_lean(
                        lean,
                        lean_clips,
                        combat,
                        &flags,
                        (anim_speed, run_speed),
                        ms,
                        heading,
                    )
                },
            );
            if set.reset_lean {
                controller.anim.lean_mut().reset();
            }
            let has_walk = active_tree.walk_forward.is_some() || active_tree.walk_backward.is_some();
            let has_run = active_tree.run.is_some();
            let blended = has_walk && has_run && active_tree.walk_forward != active_tree.run && (self.run || !combat);
            let run_target = if flags.backward || blended || self.run {
                set.run
            } else if has_run {
                1.0
            } else {
                0.0
            };
            controller
                .anim
                .set_move_weights(true, run_target, set.run_forward, set.run_lean);
            let now = controller.anim.weights().unwrap_or_default();
            let (fwd_w, bwd_w) = controller.anim.walk_direction();
            let walkb_w = controller.anim.walk_backward_leaf();
            let (left_target, right_target) = set.run_lean.unwrap_or((0.0, 0.0));
            let run_weight = now.run.max(run_target);
            let anchor = cycle_anchor.expect("checked walking");
            if let (Some(clip_set), Some(rows)) = (transitions.as_deref_mut(), rows) {
                clip_set.activate_motion(combat_active, MOVE_BLEND);
                if !clip_set.main().is_some_and(|m| active_tree.contains_motion_leaf(m)) {
                    let (seek, _) = group_clock.resolve(&mut controller.anim);
                    clip_set
                        .play_movement(rows, player, anchor, MOVE_BLEND)
                        .repeat()
                        .set_speed(rate)
                        .set_seek_time(seek);
                }
            }
            let walk_group = if has_walk && has_run {
                1.0 - now.run
            } else if has_walk {
                1.0
            } else {
                0.0
            };
            let run_group = if has_walk && has_run {
                now.run
            } else if has_run {
                1.0
            } else {
                0.0
            };
            let mut drive_leaf = |node: AnimationNodeIndex, wanted: bool, weight: f32| {
                if wanted {
                    let seek = group_clock.seek_for(player, node, &mut controller.anim);
                    if ensure_looping(player, node, rate, seek) {
                        active_leaves.push(node);
                        leaf_weights.push((node, weight));
                    }
                } else if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                    player.stop(node);
                }
            };
            if let Some(wf) = active_tree.walk_forward {
                let wanted = !flags.backward || fwd_w > 0.0 || active_tree.walk_backward.is_none();
                let wf_w = if combat { 1.0 } else { now.straight };
                drive_leaf(wf, wanted, wf_w);
            }
            if let Some(wb) = active_tree.walk_backward {
                let wanted = flags.backward || bwd_w > 0.0;
                drive_leaf(wb, wanted, walkb_w.max(if flags.backward { 1.0 } else { 0.0 }));
            }
            if let Some(run_node) = active_tree.run {
                let wanted = Some(run_node) == cycle_anchor || (blended && (self.run || run_weight > 0.0));
                let run_leaf_w = if combat { 1.0 } else { now.straight };
                drive_leaf(run_node, wanted, run_leaf_w);
            }
            if let Some((left, right)) = active_tree.run_lean {
                drive_leaf(left, !combat && now.left.max(left_target) > 0.0, now.left);
                drive_leaf(right, !combat && now.right.max(right_target) > 0.0, now.right);
            }
            if let Some(set) = transitions.as_deref_mut() {
                let fwd_group = if active_tree.walk_backward.is_some() {
                    fwd_w
                } else {
                    1.0
                };
                let bwd_group = if active_tree.walk_backward.is_some() {
                    bwd_w
                } else {
                    0.0
                };
                set.set_movement_group_state((walk_group, run_group, fwd_group, bwd_group), &leaf_weights);
                set.set_movement_leaves(&active_leaves);
            }
        } else {
            controller.anim.set_move_weights(false, 0.0, None, None);
            // When the movement tree root is actively fading out to idle or an action (`DeactivateWhenFaded`
            // 0x00A69DF0), keep its leaves alive until `ClipSet::advance` finishes the fade and stops them together.
            if !transitions.as_deref().is_some_and(ClipSet::is_movement_deactivating) {
                let all: Vec<AnimationNodeIndex> = movement
                    .all_motion_leaves()
                    .into_iter()
                    .filter(|&node| player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node))
                    .collect();
                if !all.is_empty() {
                    match transitions.as_deref_mut() {
                        Some(set) => set.stop_clip_group(player, &all),
                        None => {
                            for node in all {
                                player.stop(node);
                            }
                        }
                    }
                }
            }
        }
        // Stop any leaves belonging to the inactive movement tree (e.g. exploring leaves after switching to combat).
        if walking || strafing {
            let inactive_tree = if combat_active {
                Some(&movement.exploring)
            } else {
                movement.combat.as_ref()
            };
            if let Some(other) = inactive_tree {
                let mut stale = Vec::new();
                other.push_motion_leaves(&mut stale);
                for node in stale {
                    if !active_leaves.contains(&node)
                        && player.is_playing_animation(node)
                        && !is_releasing(transitions.as_deref(), node)
                    {
                        player.stop(node);
                    }
                }
            }
            stop_inactive_pause(self.performer, self.clips.pause, transitions.as_deref(), player);
        }
    }
}

/// Stops any idle pause clip (`PAUSE_ROW` in the live `TreeSet`, or the fallback `pause` node) once locomotion is
/// active, unless the clip set is still fading it out.
fn stop_inactive_pause(
    performer: Option<&crate::scripting::performer::Performer>,
    fallback: Option<AnimationNodeIndex>,
    transitions: Option<&ClipSet>,
    player: &mut AnimationPlayer,
) {
    let live = performer.and_then(|p| p.clips.get(&PAUSE_ROW).map(|&(node, _)| node));
    for pause in [live, performer.map(|p| p.pause), fallback].into_iter().flatten() {
        if !is_releasing(transitions, pause) {
            player.stop(pause);
        }
    }
}

/// Part of `ModelAnimationTree::UpdateWeights` (0x00814340): the movement tree's tweens
/// ([`paragon_core::ai::movement::MoveTweens::update`]), every frame, whether or not the controller ran (a throttled
/// frame, `CCCreature::ThrottleUpdate` 0x006A5200; a stop; a held world), the tree's weight tweens step by the
/// creature's frame delta, and the cycles the controller last chose are weighed by what the weights come to. It runs
/// with the animation's update, after the frame's time scale is taken (`EclipseGame::FrameStep` 0x004025C0 runs
/// `AnimationManager::Update` 0x0080E280 after `FrameUpdate`), before the clip set weighs its clips.
///
/// The delta is `Object::GetFrameDelta` (0x005502D0, core's `scene_object::frame_delta`): a world creature's object
/// never has the real clock's flag 0x2000, which only the paperdoll's and character creation's figures are given
/// (`GUIPaperdoll::RefreshPaperCreature` 0x007B8600, `GUIPaperdoll::CommandCreateCreature::Execute` 0x007C0BF0,
/// `ScriptBackend::ForScript_PreloadCharGen` 0x007C0480), and no function changes its speed from its constructor's 1.0,
/// so its delta is the animation clock's game step (`Time<`[`crate::frame::Animation`]`>`): none while the game is
/// paused, and slowed with the time scale in the frame the scale is set.
pub fn step_move_weights(
    step: Res<Time<crate::frame::Animation>>,
    mut walkers: Query<
        (
            &mut Walker,
            Option<&mut ClipSet>,
            Option<&crate::scripting::performer::Performer>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
) {
    let dt = step.delta_secs();
    for (mut walker, set, performer) in &mut walkers {
        let Some(before) = walker.anim.weights() else {
            continue;
        };
        let weights = if dt == 0.0 {
            before
        } else {
            let before_loop = walker.anim.loop_weights();
            let before_strafe = walker.anim.strafe_weights();
            let before_wb = walker.anim.walk_backward_leaf();
            let Some(after) = walker.bypass_change_detection().anim.step_weights(dt) else {
                continue;
            };
            if after != before
                || walker.anim.loop_weights() != before_loop
                || walker.anim.strafe_weights() != before_strafe
                || walker.anim.walk_backward_leaf().to_bits() != before_wb.to_bits()
            {
                walker.set_changed();
            }
            after
        };
        let Some(mut set) = set else { continue };
        if let Some(movement) = performer.and_then(|p| p.movement.as_ref()) {
            let combat = walker.anim.combat() && movement.combat.is_some();
            let tree = movement.active(combat);
            let (fwd_w, bwd_w) = walker.anim.walk_direction();
            let has_walk = tree.walk_forward.is_some() || tree.walk_backward.is_some() || tree.has_strafe();
            let has_run = tree.run.is_some();
            let walk_group = if has_walk && has_run {
                1.0 - weights.run
            } else if has_walk {
                1.0
            } else {
                0.0
            };
            let run_group = if has_walk && has_run {
                weights.run
            } else if has_run {
                1.0
            } else {
                0.0
            };
            let fwd_group = if tree.walk_backward.is_some() || tree.has_strafe() {
                fwd_w
            } else {
                1.0
            };
            let bwd_group = if tree.walk_backward.is_some() || tree.has_strafe() {
                bwd_w
            } else {
                0.0
            };
            let strafe = walker.anim.strafe_weights();
            let mut leaf_updates: Vec<(AnimationNodeIndex, f32)> = Vec::with_capacity(10);
            if combat && tree.has_strafe() {
                for (slot, w) in tree.strafe.into_iter().zip(strafe) {
                    if let Some(node) = slot {
                        leaf_updates.push((node, w));
                    }
                }
            } else {
                if let Some(wf) = tree.walk_forward {
                    leaf_updates.push((wf, if combat { 1.0 } else { weights.straight }));
                }
                if let Some(wb) = tree.walk_backward {
                    leaf_updates.push((wb, walker.anim.walk_backward_leaf()));
                }
            }
            if let Some(run_node) = tree.run {
                leaf_updates.push((run_node, if combat { 1.0 } else { weights.straight }));
            }
            if let Some((left, right)) = tree.run_lean {
                leaf_updates.push((left, weights.left));
                leaf_updates.push((right, weights.right));
            }
            set.update_movement_groups_from_tweens((walk_group, run_group, fwd_group, bwd_group), &leaf_updates);
        } else if !walker.anim.shares().is_empty() {
            set.set_cycle_shares(walker.anim.shares(), weights);
        }
    }
}

#[cfg(test)]
mod tree_weight_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Fixture: a frame of the animation clock, 50 Hz.
    const FRAME: f32 = 0.02;
    /// Fixture: the walk cycle's node.
    const WALK: usize = 2;
    /// Fixture: the run cycle's node.
    const RUN: usize = 3;

    /// A walker whose run is fading in from a walk: the controller set `paramRun` to 1 once and has not run since (a
    /// throttled frame), its walk and run cycles weighed by the tree.
    fn fading_to_a_run() -> Walker {
        let mut walker = Walker::default();
        // A walk begun stands at its weights, then the run is asked: it fades in at 4 a second.
        walker.anim.set_move_weights(true, 0.0, Some(1.0), Some((0.0, 0.0)));
        walker.anim.set_move_weights(true, 1.0, None, None);
        walker
            .anim
            .add_share(AnimationNodeIndex::new(WALK), MoveShare::Walk { blended: true });
        walker.anim.add_share(AnimationNodeIndex::new(RUN), MoveShare::Run);
        walker
    }

    /// One frame of the tree's step at the animation clock's `step`: the run's weight after it, and the shares the clip
    /// set was given.
    fn one_frame(step: f32) -> (f32, Vec<(AnimationNodeIndex, f32)>) {
        let mut world = World::new();
        let mut clock = Time::<crate::frame::Animation>::default();
        clock.advance_by(std::time::Duration::from_secs_f32(step));
        world.insert_resource(clock);
        let walker = world.spawn((fading_to_a_run(), ClipSet::default())).id();
        world.run_system_once(step_move_weights).unwrap();
        let run = world.get::<Walker>(walker).unwrap().anim.weights().unwrap().run;
        let shares = world.get::<ClipSet>(walker).unwrap().shares();
        (run, shares)
    }

    /// UpdateWeights (0x00814340) uses the animation step (0x0080E280) even without a controller update.
    /// At four per second, the run gains 0.08 in a 50 Hz frame, 0.02 at quarter speed, and nothing while paused.
    #[test]
    fn movement_weights_follow_the_animation_clock_without_controller_updates() {
        let mut full = 0.0;
        for (dt, expected) in [(FRAME, 0.08), (FRAME * 0.25, 0.02), (0.0, 0.0)] {
            let (run, shares) = one_frame(dt);
            assert!((run - expected).abs() < 1e-6, "dt={dt}: {run}");
            if dt == FRAME {
                full = run;
            } else if dt == 0.0 {
                assert_eq!(run, 0.0);
            } else {
                assert!((run - full * 0.25).abs() < 1e-6);
            }
            assert_eq!(
                shares,
                vec![
                    (AnimationNodeIndex::new(WALK), 1.0 - run),
                    (AnimationNodeIndex::new(RUN), run)
                ]
            );
        }
    }

    #[test]
    fn step_move_weights_leaves_idle_and_paused_walkers_unchanged() {
        let mut world = World::new();
        let mut clock = Time::<crate::frame::Animation>::default();
        clock.advance_by(std::time::Duration::from_secs_f32(FRAME));
        world.insert_resource(clock);
        let idle = world.spawn((Walker::default(), ClipSet::default())).id();
        let steady = {
            let mut walker = Walker::default();
            walker.anim.set_move_weights(true, 1.0, Some(1.0), Some((0.0, 0.0)));
            world.spawn((walker, ClipSet::default())).id()
        };
        world.clear_trackers();
        world.run_system_once(step_move_weights).unwrap();
        assert_eq!(
            world.query_filtered::<Entity, Changed<Walker>>().iter(&world).count(),
            0,
            "idle and steady-state walkers are not dirtied"
        );
        assert_eq!(
            world.query_filtered::<Entity, Changed<ClipSet>>().iter(&world).count(),
            0,
            "empty move shares do not dirty ClipSet"
        );
        assert!(world.get::<Walker>(idle).is_some());
        assert!(world.get::<Walker>(steady).is_some());

        // Paused frame (dt = 0) does not dirty a fading walker either.
        let fading = world.spawn((fading_to_a_run(), ClipSet::default())).id();
        world.insert_resource(Time::<crate::frame::Animation>::default());
        world.clear_trackers();
        world.run_system_once(step_move_weights).unwrap();
        assert_eq!(
            world.query_filtered::<Entity, Changed<Walker>>().iter(&world).count(),
            0,
            "a zero-dt frame does not dirty a fading walker"
        );
        assert!(world.get::<Walker>(fading).is_some());
    }
}

#[cfg(test)]
mod strafe_and_stance_handoff_tests {
    use super::*;
    use crate::scripting::performer::{Performer, Stance};
    use bevy::ecs::world::CommandQueue;
    use bevy::platform::collections::HashMap;
    use paragon_core::ai::movement::anim_controller::Mode;

    const PAUSE_EXP: usize = 1;
    const WALK_EXP: usize = 2;
    const RUN_EXP: usize = 3;
    const PAUSE_CBT: usize = 4;
    const RUN_CBT: usize = 5;
    const STRAFE: [usize; 6] = [10, 11, 12, 13, 14, 15];
    const CAST: usize = 20;

    fn node(i: usize) -> AnimationNodeIndex {
        AnimationNodeIndex::new(i)
    }

    fn forward_flags() -> MoveFlags {
        MoveFlags {
            forward: true,
            ..MoveFlags::NONE
        }
    }

    fn strafe_clips() -> StrafeClips {
        StrafeClips {
            nodes: STRAFE.map(node),
            speed: 2.5,
            clip_speed: 2.5,
        }
    }

    fn make_performer(in_combat: bool) -> Performer {
        let exploring = Stance {
            pause: node(PAUSE_EXP),
            walk: Some((node(WALK_EXP), 1.0)),
            speed: 1.54,
            clip_speed: 1.54,
            run: Some((node(RUN_EXP), 1.0)),
            run_speed: 6.0,
            run_clip_speed: 3.62,
        };
        let fighting = Stance {
            pause: node(PAUSE_CBT),
            walk: Some((node(RUN_CBT), 1.0)),
            speed: 4.66,
            clip_speed: 2.33,
            run: Some((node(RUN_CBT), 1.0)),
            run_speed: 4.66,
            run_clip_speed: 2.33,
        };
        let active = if in_combat { fighting } else { exploring };
        let mut p = Performer::new(active.pause, HashMap::default());
        p.exploring = Some(exploring);
        p.fighting = Some(fighting);
        p.walk = active.walk;
        p.run = active.run;
        p
    }

    fn move_clips(in_combat: bool) -> MoveClips {
        if in_combat {
            MoveClips {
                walk: Some(node(RUN_CBT)),
                run: Some(node(RUN_CBT)),
                pause: Some(node(PAUSE_CBT)),
                run_lean: None,
            }
        } else {
            MoveClips {
                walk: Some(node(WALK_EXP)),
                run: Some(node(RUN_EXP)),
                pause: Some(node(PAUSE_EXP)),
                run_lean: None,
            }
        }
    }

    struct Rig {
        controller: Controller,
        player: AnimationPlayer,
        transitions: ClipSet,
        rows: PlayingRows,
        performer: Performer,
        motions: ClipMotions,
        root: RecordView,
    }

    impl Rig {
        fn new(in_combat: bool) -> Self {
            let controller = Controller {
                walk_speed: 1.54,
                clip_speed: 1.54,
                run_speed: 6.0,
                run_clip_speed: 3.62,
                ..Default::default()
            };
            Self {
                controller,
                player: AnimationPlayer::default(),
                transitions: ClipSet::new(),
                rows: PlayingRows::default(),
                performer: make_performer(in_combat),
                motions: ClipMotions::default(),
                root: RecordView::default(),
            }
        }

        fn step_loops(&mut self, in_combat: bool, has_target: bool, speed: f32, flags: MoveFlags) {
            self.controller.speed = speed;
            self.performer = make_performer(in_combat);
            let strafe_all = Some(strafe_clips());
            let strafe_active = strafe_all.filter(|_| in_combat && has_target);
            let input = MoveInput {
                speed,
                ..Default::default()
            };
            let mut world = World::new();
            let entity = world.spawn_empty().id();
            let mut queue = CommandQueue::default();
            let mut commands = Commands::new(&mut queue, &world);
            let mut anim = WalkerAnimation {
                commands: &mut commands,
                entity,
                at: Transform::IDENTITY,
                install: None,
                tree: None,
                performer: Some(&self.performer),
                motions: &mut self.motions,
                player: Some(&mut self.player),
                transitions: Some(&mut self.transitions),
                rows: Some(&mut self.rows),
                root: &mut self.root,
                record: None,
                clips: move_clips(in_combat),
                strafe_clips: strafe_all,
                strafe: strafe_active,
                in_combat,
                run: self.controller.running,
            };
            if self.controller.motion == Motion::Moving {
                // This fixture plays its chosen loops directly.
                self.controller.anim.take_enter();
                anim.play_loops(&mut self.controller, input, flags, 16);
            } else {
                // Stops must be delivered by the real controller, including those requested outside its update.
                let mut frame = paragon_core::ai::movement::frame_step::Frame {
                    ms: 16,
                    position: CoreVec3::ZERO,
                    orientation: CoreVec3::Y,
                    ground_normal: CoreVec3::Z,
                    pace: speed,
                    in_combat,
                    drawn: true,
                    aim: &|_| None,
                };
                self.controller.update(&mut frame, Some(&mut anim));
            }
        }
    }

    /// A fresh body has row zero, like a walking body, but has never entered motion. An ordinary idle
    /// frame only checks the fade (UpdateNoMotion 0x00A6BCC0), it does not request a new pause.
    #[test]
    fn already_idle_does_not_play_the_pause_over_a_fresh_body() {
        let mut rig = Rig::new(false);
        assert_eq!(rig.rows.current(), MOVEMENT_ANIMATION);
        rig.step_loops(false, false, 0.0, MoveFlags::NONE);
        assert_eq!(rig.rows.plays(), 0);
        assert_eq!(rig.transitions.main(), None);
    }

    /// When a creature strafing in combat loses its move target (e.g. target dies) and stops,
    /// `enter_idle` and `play_loops` must hand `ClipSet::main` back to the pause and stop or
    /// release every strafe leaf instead of looping `strafe.nodes[0]` forever.
    #[test]
    fn strafing_creature_stopping_after_losing_target_returns_to_pause() {
        let mut rig = Rig::new(true);
        rig.controller.set_state(Motion::Moving);
        rig.controller.anim.set_mode(Mode::Motion);
        let flags = MoveFlags {
            forward: true,
            strafe_left: true,
            strafe_weight: 0.5,
            ..MoveFlags::NONE
        };
        rig.step_loops(true, true, 2.0, flags);
        assert_eq!(rig.transitions.main(), Some(node(STRAFE[0])));
        assert!(rig.player.is_playing_animation(node(STRAFE[0])));
        assert!(rig.player.is_playing_animation(node(STRAFE[1])));

        // Target dies and combat ends: move_target clears, speed drops to 0, motion goes idle.
        rig.controller.set_state(Motion::Idle);
        rig.step_loops(false, false, 0.0, MoveFlags::NONE);

        assert_eq!(
            rig.transitions.main(),
            Some(node(PAUSE_EXP)),
            "main clip hands back from strafe leaf to exploring pause"
        );
        assert!(
            rig.transitions.is_releasing(node(STRAFE[0])),
            "outgoing strafe main leaf fades out over MOVE_BLEND"
        );
        assert!(
            !rig.player.is_playing_animation(node(STRAFE[1])),
            "secondary strafe leaf stops with the movement group"
        );
    }

    /// Leaving strafe while still moving (target dies or combat ends mid-walk) hands `ClipSet::main`
    /// over to the active walk/run cycle and releases all strafe leaves.
    #[test]
    fn leaving_strafe_while_moving_hands_off_to_walk_cycle() {
        let mut rig = Rig::new(true);
        rig.controller.set_state(Motion::Moving);
        rig.controller.running = false;
        let strafe_flags = MoveFlags {
            forward: true,
            strafe_right: true,
            strafe_weight: 0.5,
            ..MoveFlags::NONE
        };
        rig.step_loops(true, true, 2.0, strafe_flags);
        assert_eq!(rig.transitions.main(), Some(node(STRAFE[0])));
        assert!(rig.player.is_playing_animation(node(STRAFE[2])));

        // Combat ends while still walking forward.
        rig.step_loops(false, false, 1.54, forward_flags());

        assert_eq!(
            rig.transitions.main(),
            Some(node(WALK_EXP)),
            "main clip transitions from strafe leaf to exploring walk cycle"
        );
        assert!(rig.player.is_playing_animation(node(WALK_EXP)));
        assert!(rig.transitions.is_releasing(node(STRAFE[0])));
        assert!(rig.transitions.is_releasing(node(STRAFE[2])));
    }

    /// A `hard_stop` (which zeroes speed and puts both controller and anim mode to `Idle` directly)
    /// must still stop strafe leaves and return `main` to `pause` when no non-movement clip took over,
    /// without interrupting an active cast or swing.
    #[test]
    fn hard_stop_returns_strafe_to_pause_but_leaves_cast_alone() {
        let mut rig = Rig::new(true);
        rig.controller.set_state(Motion::Moving);
        rig.controller.anim.set_mode(Mode::Motion);
        rig.step_loops(true, true, 2.0, forward_flags());
        assert_eq!(rig.transitions.main(), Some(node(STRAFE[0])));

        // Hard stop while idle with no replacement clip.
        rig.controller.hard_stop();
        rig.step_loops(true, false, 0.0, MoveFlags::NONE);
        assert_eq!(rig.transitions.main(), Some(node(PAUSE_CBT)));
        assert!(rig.transitions.is_releasing(node(STRAFE[0])));

        // Now start strafing again, then start a cast clip before stopping.
        rig.controller.set_state(Motion::Moving);
        rig.controller.anim.set_mode(Mode::Motion);
        rig.step_loops(true, true, 2.0, forward_flags());
        rig.transitions
            .play(&mut rig.rows, &mut rig.player, 120, node(CAST), MOVE_BLEND);
        rig.controller.hard_stop();
        rig.step_loops(true, false, 0.0, MoveFlags::NONE);
        assert_eq!(
            rig.transitions.main(),
            Some(node(CAST)),
            "an active cast clip must not be overwritten by pause"
        );
    }

    /// Switching stance (combat <-> exploring) mid-run hands `main` to the new stance's cycle and
    /// stops/releases the old stance's cycle instead of leaving it orphaned.
    #[test]
    fn stance_switch_mid_run_releases_previous_stance_cycle() {
        let mut rig = Rig::new(true);
        rig.controller.set_state(Motion::Moving);
        rig.controller.anim.set_mode(Mode::Motion);
        rig.controller.running = true;
        // Moving in combat without a move target: main is combat run.
        rig.transitions
            .play_movement(&mut rig.rows, &mut rig.player, node(RUN_CBT), MOVE_BLEND)
            .repeat();
        rig.step_loops(true, false, 4.66, forward_flags());
        assert_eq!(rig.transitions.main(), Some(node(RUN_CBT)));

        // Combat ends while still running.
        rig.step_loops(false, false, 6.0, forward_flags());
        assert_eq!(rig.transitions.main(), Some(node(RUN_EXP)));
        assert!(rig.transitions.is_releasing(node(RUN_CBT)));

        // Then stops: returns to exploring pause cleanly.
        rig.controller.set_state(Motion::Idle);
        rig.step_loops(false, false, 0.0, MoveFlags::NONE);
        assert_eq!(rig.transitions.main(), Some(node(PAUSE_EXP)));
    }

    /// When a non-locomotion clip (e.g., spell cast or ranged attack) owns `ClipSet::main`,
    /// `play_loops` must not start or keep walk/run/strafe leaves playing underneath it even if
    /// stale speed remains on the controller, and dropping the walk returns cleanly to pause.
    #[test]
    fn cast_owning_main_stops_locomotion_leaves_even_with_nonzero_speed() {
        let mut rig = Rig::new(true);
        rig.controller.set_state(Motion::Moving);
        rig.controller.running = true;
        rig.step_loops(true, false, 4.66, forward_flags());
        assert!(rig.player.is_playing_animation(node(RUN_CBT)));

        // Cast takes over `ClipSet::main` while controller still has stale speed > 0.
        rig.transitions
            .play(&mut rig.rows, &mut rig.player, 120, node(CAST), MOVE_BLEND);
        // Simulate releasing fade finished on the old movement leaf.
        rig.player.stop(node(RUN_CBT));
        rig.step_loops(true, false, 4.66, forward_flags());

        assert_eq!(rig.transitions.main(), Some(node(CAST)));
        assert!(
            !rig.player.is_playing_animation(node(RUN_CBT)),
            "movement leaf must not restart underneath an active cast"
        );
        assert!(
            !rig.player.is_playing_animation(node(WALK_EXP)),
            "exploring walk leaf must not start underneath an active cast"
        );

        // Ability hands back (`drop_walk`) and combat ends -> exploring pause, no walk loop.
        rig.controller.drop_walk();
        rig.transitions
            .play(&mut rig.rows, &mut rig.player, PAUSE_ROW, node(PAUSE_EXP), MOVE_BLEND)
            .repeat();
        rig.step_loops(false, false, 0.0, MoveFlags::NONE);
        assert_eq!(rig.transitions.main(), Some(node(PAUSE_EXP)));
        assert!(!rig.player.is_playing_animation(node(WALK_EXP)));
        assert!(!rig.player.is_playing_animation(node(RUN_CBT)));
    }

    /// The loops' weights read the anim controller's combat byte (+0x6C, `SetCombat` 0x00A6BE40), which the update's
    /// head sets from the creature's trees, and no second test of the creature's clips: the same walk weighs otherwise
    /// with the byte set. [`UpdateMotionWeights` 0x00A6B7A0 reads +0x6C]
    #[test]
    fn the_loops_weigh_by_the_anim_controllers_combat_byte() {
        let weights = |combat: bool| {
            let mut rig = Rig::new(false);
            rig.controller.set_state(Motion::Moving);
            rig.controller.anim.set_mode(Mode::Motion);
            rig.controller.anim.set_combat(combat);
            rig.controller.running = false;
            rig.step_loops(false, false, 1.54, forward_flags());
            rig.controller.anim.weights()
        };
        assert_ne!(weights(false), weights(true));
    }

    /// `StopClipTravelLeft` (0x00A636B0) and `StopTriggerGuard` (0x00A6ACF0) find the clip `GetTransitionClipId`
    /// names by `GetNodeById` (0x00A5E390) in the creature's active tree: a stop row the tables give a file but the
    /// creature's trees no node (no clip of it in its performer) has no clip, so no travel and no guard, as `EnterStop`
    /// plays none for it.
    #[test]
    fn a_named_stop_with_no_node_in_the_tree_has_no_travel() {
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let install = crate::world::level::Install(index);
        // Appearance 1, the human male: the tables give row 74 (`runpausefl`) a clip of 0.0958 m.
        let tree = ClipTree {
            appearance: 1,
            gender: 1,
        };
        let mut rig = Rig::new(false);
        rig.controller.speed = 3.0;
        rig.controller.set_state(Motion::Moving);
        rig.controller.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetTransition,
            "",
            |row| row == 0,
            |_| 74,
        );
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let anim = WalkerAnimation {
            commands: &mut commands,
            entity,
            at: Transform::IDENTITY,
            install: Some(&install),
            tree: Some(&tree),
            performer: Some(&rig.performer),
            motions: &mut rig.motions,
            player: Some(&mut rig.player),
            transitions: Some(&mut rig.transitions),
            rows: Some(&mut rig.rows),
            root: &mut rig.root,
            record: None,
            clips: move_clips(false),
            strafe_clips: None,
            strafe: None,
            in_combat: false,
            run: true,
        };
        assert!(rig.performer.clips.get(&74).is_none(), "fixture: no node for the row");
        assert_eq!(rig.controller.stop_clip_travel_left(&anim), 0.0);
        assert_eq!(rig.controller.stop_trigger_guard(&anim), 0.0);
    }

    /// A walking exploring NPC (`running = false`, out of combat) must keep its walk cycle playing
    /// as `ClipSet::main` rather than having `play_loops` stop it as an alternate-stance node, and
    /// must smoothly crossfade out of pause (`is_releasing`) instead of abruptly stopping pause.
    #[test]
    fn walking_npc_plays_walk_cycle_and_crossfades_out_of_pause() {
        let mut rig = Rig::new(false);
        rig.transitions
            .play(
                &mut rig.rows,
                &mut rig.player,
                PAUSE_ROW,
                node(PAUSE_EXP),
                std::time::Duration::ZERO,
            )
            .repeat();
        rig.controller.set_state(Motion::Moving);
        rig.controller.running = false;

        rig.step_loops(false, false, 1.54, forward_flags());
        assert_eq!(rig.rows.current(), MOVEMENT_ANIMATION);
        assert_eq!(rig.transitions.main(), Some(node(WALK_EXP)));
        assert!(rig.player.is_playing_animation(node(WALK_EXP)));
        assert!(
            rig.transitions.is_releasing(node(PAUSE_EXP)) && rig.player.is_playing_animation(node(PAUSE_EXP)),
            "outgoing pause blends out over MOVE_BLEND rather than snapping off on frame 0"
        );

        // Stepping again while walking keeps the walk cycle alive.
        rig.step_loops(false, false, 1.54, forward_flags());
        assert_eq!(rig.transitions.main(), Some(node(WALK_EXP)));
        assert!(rig.player.is_playing_animation(node(WALK_EXP)));
    }

    struct HierarchicalRig {
        app: App,
        entity: Entity,
        graph_handle: Handle<AnimationGraph>,
        controller: Controller,
        motions: ClipMotions,
        root: RecordView,
        exp_groups: crate::creature::anim::MovementTreeGroups,
        walk_f: AnimationNodeIndex,
        run: AnimationNodeIndex,
        lean_l: AnimationNodeIndex,
        lean_r: AnimationNodeIndex,
        stop_clip: AnimationNodeIndex,
        strafe: [AnimationNodeIndex; 6],
    }

    impl HierarchicalRig {
        fn new() -> Self {
            use crate::creature::anim::{Layers, MovementGraph, MovementTreeGroups, MovementTreeNodes};

            let mut graph = AnimationGraph::new();
            let layers = Layers::new_for_creature(&mut graph);
            let pause = graph.add_clip(Handle::default(), 1.0, layers.base);
            let exp_groups = MovementTreeGroups::new(&mut graph, layers.base);
            let walk_f = graph.add_clip(Handle::default(), 1.0, exp_groups.walk_forward);
            let run = graph.add_clip(Handle::default(), 1.0, exp_groups.run);
            let lean_l = graph.add_clip(Handle::default(), 1.0, exp_groups.run);
            let lean_r = graph.add_clip(Handle::default(), 1.0, exp_groups.run);
            let stop_clip = graph.add_clip(Handle::default(), 1.0, exp_groups.transition);
            let mut exploring = MovementTreeNodes::new(exp_groups);
            exploring.walk_forward = Some(walk_f);
            exploring.run = Some(run);
            exploring.run_lean = Some((lean_l, lean_r));
            exploring
                .transitions
                .insert(74, (stop_clip, "mov.runpausefl.ani".to_owned()));

            let cbt_groups = MovementTreeGroups::new(&mut graph, layers.base);
            let strafe = [
                graph.add_clip(Handle::default(), 1.0, cbt_groups.walk_forward),
                graph.add_clip(Handle::default(), 1.0, cbt_groups.walk_forward),
                graph.add_clip(Handle::default(), 1.0, cbt_groups.walk_forward),
                graph.add_clip(Handle::default(), 1.0, cbt_groups.walk_backward),
                graph.add_clip(Handle::default(), 1.0, cbt_groups.walk_backward),
                graph.add_clip(Handle::default(), 1.0, cbt_groups.walk_backward),
            ];
            let mut combat = MovementTreeNodes::new(cbt_groups);
            combat.strafe = strafe.map(Some);
            combat.walk_forward = Some(strafe[0]);
            combat.walk_backward = Some(strafe[3]);

            let mut performer = Performer::new(pause, HashMap::default());
            performer.layers = Some(layers);
            performer.walk = Some((walk_f, 1.0));
            performer.run = Some((run, 1.0));
            performer.movement = Some(MovementGraph {
                exploring,
                combat: Some(combat),
                strafe_speed: Some(2.5),
                strafe_clip_speed: 2.5,
            });

            let mut app = App::new();
            app.init_resource::<Time>()
                .init_resource::<Assets<AnimationGraph>>()
                .init_resource::<Assets<AnimationClip>>()
                .add_systems(Update, crate::creature::clipset::advance);
            let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
            let entity = app
                .world_mut()
                .spawn((
                    performer,
                    AnimationPlayer::default(),
                    ClipSet::new(),
                    PlayingRows::default(),
                    AnimationGraphHandle(graph_handle.clone()),
                ))
                .id();
            let controller = Controller {
                walk_speed: 1.54,
                clip_speed: 1.54,
                run_speed: 6.0,
                run_clip_speed: 3.62,
                ..Default::default()
            };
            Self {
                app,
                entity,
                graph_handle,
                controller,
                motions: ClipMotions::default(),
                root: RecordView::default(),
                exp_groups,
                walk_f,
                run,
                lean_l,
                lean_r,
                stop_clip,
                strafe,
            }
        }

        fn with_anim_state(
            &mut self,
            f: impl FnOnce(&Performer, &mut AnimationPlayer, &mut ClipSet, &mut PlayingRows),
        ) {
            let world = self.app.world_mut();
            let performer = world.entity_mut(self.entity).take::<Performer>().unwrap();
            let mut player = world.entity_mut(self.entity).take::<AnimationPlayer>().unwrap();
            // Take `PlayingRows` before `ClipSet` so `ClipSet::unbodied` does not remove it first.
            let mut rows = world.entity_mut(self.entity).take::<PlayingRows>().unwrap();
            let mut transitions = world.entity_mut(self.entity).take::<ClipSet>().unwrap();
            f(&performer, &mut player, &mut transitions, &mut rows);
            world
                .entity_mut(self.entity)
                .insert((performer, player, rows, transitions));
        }

        fn run_loops(&mut self, in_combat: bool, speed: f32, flags: MoveFlags, ms: i32) {
            self.controller.speed = speed;
            let input = MoveInput {
                speed,
                ..Default::default()
            };
            let entity = self.entity;
            let walk_f = self.walk_f;
            let run = self.run;
            let lean_l = self.lean_l;
            let lean_r = self.lean_r;
            let world = self.app.world_mut();
            let performer = world.entity_mut(entity).take::<Performer>().unwrap();
            let mut player = world.entity_mut(entity).take::<AnimationPlayer>().unwrap();
            // Take `PlayingRows` before `ClipSet` so `ClipSet::unbodied` does not remove it first.
            let mut rows = world.entity_mut(entity).take::<PlayingRows>().unwrap();
            let mut transitions = world.entity_mut(entity).take::<ClipSet>().unwrap();
            {
                let mut queue = CommandQueue::default();
                let mut commands = Commands::new(&mut queue, world);
                let mut anim = WalkerAnimation {
                    commands: &mut commands,
                    entity,
                    at: Transform::IDENTITY,
                    install: None,
                    tree: None,
                    performer: Some(&performer),
                    motions: &mut self.motions,
                    player: Some(&mut player),
                    transitions: Some(&mut transitions),
                    rows: Some(&mut rows),
                    root: &mut self.root,
                    record: None,
                    clips: MoveClips {
                        walk: Some(walk_f),
                        run: Some(run),
                        pause: Some(performer.pause),
                        run_lean: Some((lean_l, lean_r)),
                    },
                    strafe_clips: None,
                    strafe: None,
                    in_combat,
                    run: self.controller.running,
                };
                anim.play_loops(&mut self.controller, input, flags, ms);
            }
            world.entity_mut(entity).insert((performer, player, rows, transitions));
        }

        fn advance_clipset(&mut self, secs: f32) {
            self.app
                .world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(secs));
            self.app.update();
        }
    }

    /// `MovementAnimController::PlayTransition` (0x00A6A300, `MovementAnimController.cpp:456-461`) fades `Motion` to 0
    /// while `Transition` fades to 1, and `UpdateNoMotion` (`StopMode`, 0x00A6BCC0, `:1104-1117`) calls
    /// `StopLeafClips` only once `s_paramMotion` reaches 0. With a hierarchical `MovementGraph`, the walk/run leaves
    /// must remain playing during the stop transition blend and stop once `Motion` fades out.
    #[test]
    fn stop_transition_keeps_motion_leaves_alive_until_motion_group_fades_out() {
        let mut rig = HierarchicalRig::new();
        rig.controller.set_state(Motion::Moving);
        rig.controller.running = true;
        rig.run_loops(false, 6.0, forward_flags(), 16);
        rig.advance_clipset(0.25);

        let player = rig.app.world().get::<AnimationPlayer>(rig.entity).unwrap();
        assert!(player.is_playing_animation(rig.walk_f));
        assert!(player.is_playing_animation(rig.run));

        // Begin stop transition (mirrors `WalkerAnimation::enter_stop` -> `activate_transition_group` + `play_transition`).
        let stop_clip = rig.stop_clip;
        rig.with_anim_state(|_, player, transitions, rows| {
            transitions.activate_transition_group(false, MOVE_BLEND);
            transitions.play_transition(rows, player, stop_clip, MOVE_BLEND, None);
        });
        rig.controller.set_state(Motion::Idle);

        // Frame 1 of the stop clip: `play_loops` sees `is_movement_deactivating() == true` and keeps motion leaves alive.
        rig.run_loops(false, 0.0, MoveFlags::NONE, 16);
        assert!(
            rig.app
                .world()
                .get::<ClipSet>(rig.entity)
                .unwrap()
                .is_movement_deactivating()
        );
        let player = rig.app.world().get::<AnimationPlayer>(rig.entity).unwrap();
        assert!(
            player.is_playing_animation(rig.walk_f) && player.is_playing_animation(rig.run),
            "walk/run leaves must stay alive on frame 1 of the stop clip to crossfade"
        );
        assert!(player.is_playing_animation(rig.stop_clip));

        // Mid-blend (half of MOVE_BLEND): Motion and Transition are both active and motion leaves are still playing.
        rig.advance_clipset(0.125);
        let player = rig.app.world().get::<AnimationPlayer>(rig.entity).unwrap();
        assert!(
            player.is_playing_animation(rig.walk_f) && player.is_playing_animation(rig.run),
            "walk/run leaves must remain alive mid-crossfade"
        );
        let graph = rig
            .app
            .world()
            .resource::<Assets<AnimationGraph>>()
            .get(&rig.graph_handle)
            .unwrap();
        assert!(graph.get(rig.exp_groups.motion).unwrap().weight > 0.1);
        assert!(graph.get(rig.exp_groups.transition).unwrap().weight > 0.1);

        // Once Motion fades out completely, `sync_movement_graph` stops the motion leaves cleanly.
        rig.advance_clipset(0.15);
        let player = rig.app.world().get::<AnimationPlayer>(rig.entity).unwrap();
        assert!(
            !player.is_playing_animation(rig.walk_f) && !player.is_playing_animation(rig.run),
            "walk/run leaves stop once Motion fades to 0"
        );
        assert!(
            player.is_playing_animation(rig.stop_clip),
            "stop transition clip continues playing"
        );
        assert!(
            !rig.app
                .world()
                .get::<ClipSet>(rig.entity)
                .unwrap()
                .is_movement_deactivating()
        );
    }

    /// `MovementAnimController::StartLeafClips` (0x00A69AD0, `MovementAnimController.cpp:110-121`) and
    /// `Object::PlayAnimationNodes` (0x00548730, `Object.cpp:2917-2940`) start all movement leaves together on one
    /// shared clock. Lazily started run, lean, and strafe leaves must therefore seek to the running leaf's current
    /// clip time rather than 0 (and use `restart_loops_phase()` only when no leaf of the active tree is playing).
    #[test]
    fn lazily_started_cycle_lean_and_strafe_leaves_sync_to_active_movement_clock() {
        // 1. Fresh start with no playing leaves uses `restart_loops_phase()` (MvmtSetOffset: frame count / 30s).
        let mut rig = HierarchicalRig::new();
        rig.controller.set_state(Motion::Moving);
        rig.controller.running = false;
        rig.controller.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetOffset,
            "9",
            |_| true,
            |_| 0,
        );
        rig.run_loops(false, 1.54, forward_flags(), 16);
        let walk_seek = rig
            .app
            .world()
            .get::<AnimationPlayer>(rig.entity)
            .unwrap()
            .animation(rig.walk_f)
            .unwrap()
            .seek_time();
        assert!(
            (walk_seek - 0.3).abs() < 1e-5,
            "fresh walk start uses MvmtSetOffset: {walk_seek}"
        );

        // 2. Advance walk to 0.42s, then start running while turning left so `run` and `lean_l` start lazily.
        rig.app
            .world_mut()
            .get_mut::<AnimationPlayer>(rig.entity)
            .unwrap()
            .animation_mut(rig.walk_f)
            .unwrap()
            .set_seek_time(0.42);
        rig.controller.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetOffset,
            "6",
            |_| true,
            |_| 0,
        );
        rig.controller.running = true;
        rig.controller.orientation = CoreVec3::Y;
        let turn_flags = MoveFlags {
            forward: true,
            turn_left: true,
            ..MoveFlags::NONE
        };
        // Prime lean controller with initial heading, then rotate heading so `compute_run_lean` asks for left lean.
        rig.run_loops(false, 6.0, turn_flags, 16);
        rig.controller.orientation = CoreVec3::new(-0.5, 0.866, 0.0);
        rig.app
            .world_mut()
            .get_mut::<AnimationPlayer>(rig.entity)
            .unwrap()
            .animation_mut(rig.walk_f)
            .unwrap()
            .set_seek_time(0.42);
        rig.run_loops(false, 6.0, turn_flags, 16);

        let player = rig.app.world().get::<AnimationPlayer>(rig.entity).unwrap();
        let run_seek = player.animation(rig.run).unwrap().seek_time();
        let lean_seek = player.animation(rig.lean_l).unwrap().seek_time();
        assert!(
            (run_seek - 0.42).abs() < 1e-5,
            "second cycle leaf must sync to running leaf clock, not 0 or MvmtSetOffset: {run_seek}"
        );
        assert!(
            (lean_seek - 0.42).abs() < 1e-5,
            "lazily started lean leaf must sync to running leaf clock, not 0: {lean_seek}"
        );

        // 3. Combat strafe: advance forward strafe leaf to 0.63s, then lazily start forward-left strafe leaf.
        let mut strafe_rig = HierarchicalRig::new();
        strafe_rig.controller.set_state(Motion::Moving);
        strafe_rig.controller.move_target = Some(1);
        strafe_rig.run_loops(true, 2.5, forward_flags(), 16);
        strafe_rig
            .app
            .world_mut()
            .get_mut::<AnimationPlayer>(strafe_rig.entity)
            .unwrap()
            .animation_mut(strafe_rig.strafe[0])
            .unwrap()
            .set_seek_time(0.63);
        let strafe_left = MoveFlags {
            forward: true,
            strafe_left: true,
            strafe_weight: 0.5,
            ..MoveFlags::NONE
        };
        strafe_rig.run_loops(true, 2.5, strafe_left, 16);
        let strafe_seek = strafe_rig
            .app
            .world()
            .get::<AnimationPlayer>(strafe_rig.entity)
            .unwrap()
            .animation(strafe_rig.strafe[1])
            .unwrap()
            .seek_time();
        assert!(
            (strafe_seek - 0.63).abs() < 1e-5,
            "lazily started strafe leaf must sync to running strafe leaf clock, not 0: {strafe_seek}"
        );
    }

    /// `MovementAnimController::StartLeafClips` (0x00A69AD0) restarts an already-playing movement group when its
    /// `Motion` weight has fallen below 0.01, and keeps the running clock (leaving `MvmtSetOffset` unconsumed) when
    /// weight is at least 0.01.
    #[test]
    fn reentering_motion_restarts_only_when_motion_weight_is_below_threshold() {
        let mut rig = HierarchicalRig::new();
        rig.controller.set_state(Motion::Moving);
        rig.run_loops(false, 1.54, forward_flags(), 16);

        // Leave the motion leaf playing at 0.55s while `main` switches to pause (e.g. mid-fade back to idle).
        let walk_f = rig.walk_f;
        rig.with_anim_state(|performer, player, transitions, rows| {
            let active = player.animation_mut(walk_f).unwrap();
            active.set_seek_time(0.55);
            active.set_weight(0.5);
            transitions.enter_idle(rows, player, performer.pause, MOVE_BLEND);
        });

        // Re-entering with weight >= 0.01 keeps the 0.55s clock and leaves MvmtSetOffset untouched.
        rig.controller.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetOffset,
            "9",
            |_| true,
            |_| 0,
        );
        rig.run_loops(false, 1.54, forward_flags(), 16);
        let kept = rig
            .app
            .world()
            .get::<AnimationPlayer>(rig.entity)
            .unwrap()
            .animation(walk_f)
            .unwrap()
            .seek_time();
        assert!(
            (kept - 0.55).abs() < 1e-5,
            "re-entering with weight >= 0.01 must keep running clock: {kept}"
        );

        // Now drop weight below 0.01 while `main` is pause again: re-entering must restart at the preserved 0.3s offset.
        rig.with_anim_state(|performer, player, transitions, rows| {
            let active = player.animation_mut(walk_f).unwrap();
            active.set_seek_time(0.75);
            active.set_weight(0.005);
            transitions.enter_idle(rows, player, performer.pause, MOVE_BLEND);
        });
        rig.run_loops(false, 1.54, forward_flags(), 16);
        let restarted = rig
            .app
            .world()
            .get::<AnimationPlayer>(rig.entity)
            .unwrap()
            .animation(walk_f)
            .unwrap()
            .seek_time();
        assert!(
            (restarted - 0.3).abs() < 1e-5,
            "re-entering with weight < 0.01 must restart at MvmtSetOffset: {restarted}"
        );
    }
}
