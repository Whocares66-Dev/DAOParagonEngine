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

/// Ensures `node` is playing as a repeating loop at `speed`, seeking only when newly started.
fn ensure_looping(player: &mut AnimationPlayer, node: AnimationNodeIndex, speed: f32, seek: Option<f32>) -> bool {
    if !player.is_playing_animation(node) {
        let active = player.play(node).repeat();
        if let Some(at) = seek {
            active.set_seek_time(at);
        }
    }
    if let Some(active) = player.animation_mut(node) {
        active.set_speed(speed);
        true
    } else {
        false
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
        self.in_combat && self.strafe_clips.is_some()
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
        let Self {
            commands,
            entity,
            at,
            install,
            tree,
            performer,
            motions,
            player,
            transitions,
            rows,
            root,
            ..
        } = self;
        enter_start(
            commands,
            *entity,
            controller,
            at,
            root,
            remaining,
            target_speed,
            &mut |row| transition_clip(motions, *install, *performer, *tree, row),
            *performer,
            player.as_deref_mut(),
            transitions.as_deref_mut().zip(rows.as_deref_mut()),
        )
    }

    fn enter_stop(&mut self, controller: &Controller, remaining: f32) -> Option<Held<AnimationNodeIndex>> {
        let stop = transition_clip(
            self.motions,
            self.install,
            self.performer,
            self.tree,
            stop_row_of(controller),
        );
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
        let (Some((node, gad, _)), Some(player), Some(transitions), Some(rows)) = (
            clip,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) else {
            return None;
        };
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
        if let (Some(p), Some(player), Some(transitions), Some(rows)) = (
            self.performer,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) && let Some((cycle, rate)) = p.cycle(running)
        {
            let phase = anim.restart_loops_phase();
            transitions
                .play_movement(rows, player, cycle, MOVE_BLEND)
                .repeat()
                .set_speed(rate)
                .set_seek_time(phase);
        }
    }

    fn enter_idle(&mut self) {
        // `MovementAnimController::EnterIdle` (0x00A6ABF0): where the current animation is the movement tree
        // (`rows.current() == MOVEMENT_ANIMATION`), play the pause over `MOVE_BLEND`; leave casts, swings,
        // scripted rows, and an already-playing pause untouched.
        let pause = self.performer.map(|p| p.pause).or(self.clips.pause);
        if let (Some(pause), Some(player), Some(transitions), Some(rows)) = (
            pause,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) && let Some(active) = transitions.enter_idle(rows, player, pause, MOVE_BLEND)
        {
            active.repeat();
        }
    }

    fn play_loops(&mut self, controller: &mut Controller, input: MoveInput, flags: MoveFlags, ms: i32) {
        let other_stance = self.other_stance_nodes();
        let idle_pause = self.performer.map(|p| p.pause).or(self.clips.pause);
        let strafe_clips = self.strafe_clips;
        let clips = self.clips;
        let (strafe, run) = (self.strafe, self.run);
        // The anim controller's combat byte (+0x6C, `SetCombat` 0x00A6BE40), set by the update's head from the
        // creature's trees: the weights and the lean read it (`UpdateMotionWeights` 0x00A6B7A0, `ComputeRunLean`
        // 0x00A6A9A0).
        let combat = controller.anim.combat();
        let has_performer = self.performer.is_some();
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
        let mut phase: Option<f32> = None;

        // Phase 2: reconcile `ClipSet::main` against `mode` before cleaning up leaves so any
        // crossfade between strafe, cycles, stance switches, or idle marks the outgoing main clip
        // `releasing` over `MOVE_BLEND`.
        if let (Some(clip_set), Some(rows)) = (transitions.as_deref_mut(), rows) {
            match mode {
                LocomotionMode::Strafe { set, .. } => {
                    if clip_set.main() != Some(set.nodes[0]) {
                        clip_set.play_movement(rows, player, set.nodes[0], MOVE_BLEND).repeat();
                    }
                }
                LocomotionMode::Cycles { main, rate } => {
                    if !clip_set.main().is_some_and(|m| Self::is_active_cycle_leaf(&clips, m)) {
                        let seek = (!player.is_playing_animation(main))
                            .then(|| *phase.get_or_insert_with(|| controller.anim.restart_loops_phase()));
                        let active = clip_set
                            .play_movement(rows, player, main, MOVE_BLEND)
                            .repeat()
                            .set_speed(rate);
                        if let Some(at) = seek {
                            active.set_seek_time(at);
                        }
                    }
                }
                LocomotionMode::None
                    if controller.motion == Motion::Idle
                        && controller.anim.held().is_none()
                        && let Some(pause) = idle_pause
                        && let Some(active) = clip_set.enter_idle(rows, player, pause, MOVE_BLEND) =>
                {
                    active.repeat();
                }
                _ => {}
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
                (
                    left,
                    walking && now.left.max(left_target) > 0.0,
                    MoveShare::LeanLeft,
                    false,
                ),
                (
                    right,
                    walking && now.right.max(right_target) > 0.0,
                    MoveShare::LeanRight,
                    false,
                ),
            ]
        });
        let cycle_leaves = [(clips.walk, MoveShare::Walk { blended }), (clips.run, MoveShare::Run)]
            .into_iter()
            .filter_map(|(node, share)| {
                let node = node?;
                let wanted = walking
                    && (Some(node) == cycle || (blended && (Some(node) != clips.run || run || run_weight > 0.0)));
                Some((node, wanted, share, true))
            });
        for (node, wanted, share, seek_phase) in lean_leaves.chain(cycle_leaves) {
            if wanted {
                let seek = (seek_phase && !player.is_playing_animation(node))
                    .then(|| *phase.get_or_insert_with(|| controller.anim.restart_loops_phase()));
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
                            if ensure_looping(player, node, strafe_rate, None) {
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
        // The pause stops while walking (once any outgoing crossfade from `ClipSet::play_movement`
        // finishes). A creature that carries out commands (the hero) has its pause back from them,
        // not from here: its cast, its swing, its stance are not to be stood over by the pause.
        if let Some(pause) = clips.pause {
            if walking || strafing {
                if !is_releasing(transitions.as_deref(), pause) {
                    player.stop(pause);
                }
            } else if !has_performer && !player.is_playing_animation(pause) {
                player.play(pause).repeat();
            }
        }
        if let Some(set) = transitions {
            set.set_shares(&shares[..share_count]);
            set.set_movement_leaves(&active_leaves[..leaf_count]);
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
    mut walkers: Query<(&mut Walker, Option<&mut ClipSet>), Without<crate::conversation::cutscene::Acting>>,
) {
    let dt = step.delta_secs();
    for (mut walker, set) in &mut walkers {
        let Some(before) = walker.anim.weights() else {
            continue;
        };
        let weights = if dt == 0.0 {
            before
        } else {
            let before_loop = walker.anim.loop_weights();
            let Some(after) = walker.bypass_change_detection().anim.step_weights(dt) else {
                continue;
            };
            if after != before || walker.anim.loop_weights() != before_loop {
                walker.set_changed();
            }
            after
        };
        if !walker.anim.shares().is_empty()
            && let Some(mut set) = set
        {
            set.add_shares(
                walker
                    .anim
                    .shares()
                    .iter()
                    .map(|&(node, share)| (node, share.of(weights))),
            );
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
        let shares = world.get::<ClipSet>(walker).unwrap().shares().to_vec();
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
            anim.play_loops(&mut self.controller, input, flags, 16);
        }

        fn run_enter_idle(&mut self, in_combat: bool) {
            self.performer = make_performer(in_combat);
            let strafe_all = Some(strafe_clips());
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
                strafe: None,
                in_combat,
                run: self.controller.running,
            };
            anim.enter_idle();
        }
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
        rig.run_enter_idle(false);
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
        rig.step_loops(true, true, 2.0, forward_flags());
        assert_eq!(rig.transitions.main(), Some(node(STRAFE[0])));

        // Hard stop while idle with no replacement clip.
        rig.controller.hard_stop();
        rig.step_loops(true, false, 0.0, MoveFlags::NONE);
        assert_eq!(rig.transitions.main(), Some(node(PAUSE_CBT)));
        assert!(rig.transitions.is_releasing(node(STRAFE[0])));

        // Now start strafing again, then start a cast clip before stopping.
        rig.controller.set_state(Motion::Moving);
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
        rig.run_enter_idle(false);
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
}
