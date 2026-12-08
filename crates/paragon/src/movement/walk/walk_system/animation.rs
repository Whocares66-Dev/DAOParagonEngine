//! Movement transitions, locomotion loops and the movement tree's animation weights.

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::{RecordView, TransitionPlay};
use crate::movement::transition::{ClipMotions, stop_clip_travel_left, stop_trigger_guard};
use crate::movement::walk::start_stop::{
    MoveClips, clear_transition, enter_start, enter_stop, hands_back_to_pause, move_nodes, next_animation_clip,
    played_seconds, stop_row_of, transition_clip,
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
use paragon_core::ai::movement::{MoveFlags, MoveInput, MoveShare, move_rate};
use paragon_core::animation::playing::PlayingRows;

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
    pub(super) clips: MoveClips,
    /// The combat movement tree's strafe leaves, where the creature has them.
    pub(super) strafe_clips: Option<StrafeClips>,
    /// The strafe leaves where they play: in combat with a move target, as the frame began.
    pub(super) strafe: Option<StrafeClips>,
    pub(super) in_combat: bool,
    /// Its move runs and it has a run (#34).
    pub(super) run: bool,
    /// The combat tree's run is not the exploring tree's (the anim controller's combat byte +0x6C as the weights read
    /// it).
    pub(super) combat: bool,
}

impl WalkerAnimation<'_, '_, '_, '_> {
    fn enter_idle_if(
        &mut self,
        pause: Option<AnimationNodeIndex>,
        should_enter: impl FnOnce(&ClipSet, AnimationNodeIndex) -> bool,
    ) {
        if let (Some(pause), Some(player), Some(transitions), Some(rows)) = (
            pause,
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) && should_enter(transitions, pause)
            && let Some(active) = transitions.enter_idle(rows, player, pause, MOVE_BLEND)
        {
            active.repeat();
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

impl StopClip<AnimationNodeIndex> for WalkerAnimation<'_, '_, '_, '_> {
    fn stop_trigger_guard(&self, controller: &Controller) -> f32 {
        self.install.map_or(0.0, |install| {
            stop_trigger_guard(&install.0, self.tree, self.in_combat, controller)
        })
    }

    fn stop_clip_travel_left(&self, controller: &Controller) -> f32 {
        self.install.map_or(0.0, |install| {
            stop_clip_travel_left(
                &install.0,
                self.tree,
                self.in_combat,
                controller,
                self.player.as_deref(),
            )
        })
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

    fn transition_carried(&self) -> bool {
        self.root.runs()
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

    fn enter_idle(&mut self, over: &AnimationNodeIndex) {
        // `EnterIdle` (0x00A6ABF0): the pause over the movement tree (+0x13C 0, 0x00A6AC81), unless something else has
        // taken the creature's clip meanwhile.
        self.enter_idle_if(self.performer.map(|p| p.pause), |transitions, _| {
            transitions.main() == Some(*over)
        });
    }

    fn idle_after_stop(&mut self, _: &Controller, ended: Option<&AnimationNodeIndex>) {
        // The controller's mode 1 (`EndTransition` 0x00A6BF70, `0xA6BCC0`: a stop with no clip is a crossfade to the
        // idle, the Motion tree to 0 and the base idle back to 1) is the controller's own, whoever moved the creature:
        // a follower's follow has no command whose arrival would play the pause.
        let clips = self.clips;
        let ended = ended.copied();
        let pause = self.performer.map(|p| p.pause).or(clips.pause);
        self.enter_idle_if(pause, |set, pause| {
            // `EnterIdle` (0x00A6ABF0): the pause over the movement tree (+0x13C 0, 0x00A6AC81).
            hands_back_to_pause(set.main(), pause, &move_nodes(&clips, ended))
        });
    }

    fn play_loops(&mut self, controller: &mut Controller, input: MoveInput, flags: MoveFlags, ms: i32) {
        let Some(player) = self.player.as_deref_mut() else {
            return;
        };
        let mut transitions = self.transitions.as_deref_mut();
        let mut rows = self.rows.as_deref_mut();
        let clips = self.clips;
        let (strafe, run, combat) = (self.strafe, self.run, self.combat);
        let cycle = if run { clips.run } else { clips.walk };
        // The walk and run cycles (animmove, the engine's movement tree): both play at one rate from the speed, and
        // weigh in by it: the run as speed over Game_RunSpeed once the speed is past the walk speed, the walk as the
        // rest, so a creature accelerating passes through the two. The pause stops while they play. The speed the anim
        // controller's readers take is the input's (+0x134, as `PushAnimInput` 0x00A63520 gave it after the
        // controller's step: the speed and the slope factor as the step left them).
        let anim_speed = input.speed;
        // The combat movement tree's strafe leaves weigh by the angle between the move direction and the facing while a
        // move target holds (`ComputeMoveFlags` 0x00A6A0B0, `UpdateStrafeWeights` 0x00A6B9B0, `UpdatePlayRate`
        // 0x00A6B5D0: the rate is the speed over Anim_CbtStrFSpeed); the run and walk cycles are let go.
        let strafing = strafe.is_some() && controller.speed > 0.01;
        let walking = controller.speed > 0.01 && cycle.is_some() && strafe.is_none();
        let rate = move_rate(
            anim_speed,
            (controller.walk_speed, controller.clip_speed),
            (controller.run_speed, controller.run_clip_speed),
        );
        // The weights follow the speed, not the run flag (`UpdateMotionWeights` 0x00A6B7A0: Run = `ComputeRunBlend` of
        // the speed, Walk the rest): a run that drops to a walk (state 2 to 1) slows at 8 m/s^2 and its run cycle fades
        // out over the slowdown, the walk's fading in, not a pop. In combat the tree's one run leaf takes all (blend 1)
        // whatever the flag, which the old rule kept. `UpdateMotionWeights` (0x00A6B7A0,
        // `paragon_core::ai::movement::motion::update_motion_weights`): `paramRun` the run blend of the speed and the
        // flags (0 while backward); for a forward move out of combat `walkf` and `runf` 1 - |lean| and the lean's
        // sides, each set by name beside `paramRun` (Paragon's shares weigh the lean's by the run's weight).
        // `ComputeRunLean` (0x00A6A9A0, core's `compute_run_lean`) answers with the lean controller only out of combat,
        // with both lean clips, at the run speed (`IsRunSpeed` 0x00A69C70 of the animation's speed, the slope's cut
        // included) and with no strafe bit, else 0; the lean is also reset on entering idle and stop (EnterIdle
        // 0x00A6ABF0, 0x00A6AD50).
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
        // In combat the tree's one run leaf takes all (blend 1) whatever the flag; a creature with a walk alone walks.
        let blended = clips.walk.is_some() && clips.run.is_some() && clips.walk != clips.run && (run || !combat);
        let run_target = if flags.backward || blended || run { set.run } else { 1.0 };
        // The controller's `SetNodeWeight`s at 4 a second (blend 4.0, 0x00ADEF1C; core's `MoveTweens`), each a tween
        // the tree steps every frame (`step_move_weights`): a lean collapsing or a run dropping to a walk fades over
        // the quarter second, its clip playing on while it has weight. A weight not set this frame (a move not forward
        // sets no `runf`; one in combat no lean) goes on to the target it last had. A creature not walking sets none (a
        // stop, mode 8); idle with the tree faded zeroes them (`DeactivateWhenFaded` 0x00A69DF0), and the next walk
        // begins at its targets.
        controller
            .anim
            .set_move_weights(walking, run_target, set.run_forward, set.run_lean);
        // The weights as the tree has them now, before this frame's step: a clip is played while its weight or the one
        // it was just given is above 0.
        let now = controller.anim.weights().unwrap_or_default();
        let (left_target, right_target) = set.run_lean.unwrap_or((0.0, 0.0));
        // The cycles' shares (they total 1 while leaning) are the tree's weights after its step, which
        // `step_move_weights` gives the clip set from what is recorded here. The clip set weighs the others relative to
        // the main clip's, which the fades leave what they leave (ClipSet::set_shares; the exe's own weights are
        // absolute; review of #368, finding 2). The strafe's leaves are not the tree's tweens and go in as they are.
        let mut shares = [(AnimationNodeIndex::new(0), 0.0); 6];
        let mut share_count = 0;
        let mut phase: Option<f32> = None;
        // The loops still playing when the creature no longer walks: the group `StopLeafClips` (0x00A69AA0) stops. A
        // loop out of weight while the creature walks on is only stopped: the exe plays it on at no weight and calls no
        // `StopClipGroup`, so its sounds are kept.
        // The movement tree has two lean leaves, a walk and a run.
        let mut leaves = [AnimationNodeIndex::new(0); 4];
        let mut leaf_count = 0;
        let run_weight = now.run.max(run_target);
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
                // The loops restart together, at the phase a clip's event 26 left (`StartLeafClips` 0x00A69AD0).
                let seek = (seek_phase && !player.is_playing_animation(node))
                    .then(|| *phase.get_or_insert_with(|| controller.anim.restart_loops_phase()));
                if ensure_looping(player, node, rate, seek) {
                    controller.anim.add_share(node, share);
                }
            } else if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                if walking {
                    player.stop(node);
                } else if !leaves[..leaf_count].contains(&node) {
                    leaves[leaf_count] = node;
                    leaf_count += 1;
                }
            }
        }
        // The movement over, its loops stop together as `StopLeafClips` (0x00A69AA0) stops the tree's leaves, the
        // sounds their events kept let go (`StopClipGroup` 0x00A60740).
        let leaves = &leaves[..leaf_count];
        if !leaves.is_empty() {
            match transitions.as_deref_mut() {
                Some(set) => set.stop_clip_group(player, leaves),
                None => {
                    for &node in leaves {
                        player.stop(node);
                    }
                }
            }
        }
        if let Some(set) = strafe {
            // `UpdateStrafeWeights` (0x00A6B9B0) reads the flags' strafe bits and weight (`ComputeMoveFlags`
            // 0x00A6A0B0: the angle between the move direction, +0xF0, and the facing).
            let weights = paragon_core::ai::strafe::weights(flags.strafe());
            // `UpdatePlayRate` (0x00A6B5D0) with the strafe byte set: `ComputePlayRate` (0x00A6AA70) of the input's
            // speed over Anim_CbtStrFSpeed (+0x28, 0x00A6AA7F), its two speeds the one combat speed (+0x38) and so no
            // span.
            let strafe_pair = (set.speed, set.clip_speed);
            let strafe_rate = move_rate(anim_speed, strafe_pair, strafe_pair);
            if strafing
                && let Some(clip_set) = transitions.as_deref_mut()
                && let Some(rows) = rows.as_deref_mut()
            {
                // The first leaf is the main clip: the others weigh against it (`ClipSet`'s shares).
                if clip_set.main() != Some(set.nodes[0]) {
                    clip_set.play_movement(rows, player, set.nodes[0], MOVE_BLEND).repeat();
                }
            }
            for (i, (&node, weight)) in set.nodes.iter().zip(weights).enumerate() {
                if strafing && (weight > 0.0 || i == 0) {
                    if ensure_looping(player, node, strafe_rate, None) {
                        shares[share_count] = (node, weight);
                        share_count += 1;
                    }
                } else if player.is_playing_animation(node) && !is_releasing(transitions.as_deref(), node) {
                    // Out of the strafe: the controller fades the tree's leaves out at its blend as the movement
                    // tree's are (0x00A6B6C0; `ClipSet::let_go`, as a stop clip's play lets the stride go), the main
                    // clip back to the cycle that moves it, the others let go beside it.
                    if let Some(clip_set) = transitions.as_deref_mut() {
                        if i == 0
                            && clip_set.main() == Some(node)
                            && let Some(cycle) = cycle
                            && let Some(rows) = rows.as_deref_mut()
                        {
                            clip_set
                                .play_movement(rows, player, cycle, MOVE_BLEND)
                                .repeat()
                                .set_speed(rate);
                        } else {
                            clip_set.let_go(player, node, MOVE_BLEND);
                        }
                    } else {
                        player.stop(node);
                    }
                }
            }
        }
        // The pause stops while walking. A creature that carries out commands (the hero) has its pause back from them,
        // not from here: its cast, its swing, its stance are not to be stood over by the pause.
        if let Some(pause) = clips.pause {
            if walking || strafing {
                player.stop(pause);
            } else if self.performer.is_none() && !player.is_playing_animation(pause) {
                player.play(pause).repeat();
            }
        }
        if let Some(set) = transitions {
            set.set_shares(&shares[..share_count]);
        }
    }
}

/// `ModelAnimationTree::UpdateWeights` (0x00814340) of the movement tree: every frame, whether or not the controller
/// ran (a throttled frame, `CCCreature::ThrottleUpdate` 0x006A5200; a stop; a held world), the tree's weight tweens
/// step by the creature's frame delta, and the cycles the controller last chose are weighed by what the weights come
/// to. It runs with the animation's update, after the frame's time scale is taken (`EclipseGame::FrameStep` 0x004025C0
/// runs `AnimationManager::Update` 0x0080E280 after `FrameUpdate`), before the clip set weighs its clips.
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
    use paragon_core::ai::movement::WEIGHT_RATE;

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

    /// `UpdateWeights` (0x00814340) steps the tree's tweens every frame by the creature's frame delta, the animation
    /// clock's game step, whether or not the controller ran: the run fades in at 4 a second on a frame with no
    /// controller, and the cycles are weighed by the stepped weights.
    #[test]
    fn the_tree_steps_its_weights_by_the_animation_clock_without_the_controller() {
        let (run, shares) = one_frame(FRAME);
        assert!((run - WEIGHT_RATE * FRAME).abs() < 1e-6, "{run}");
        assert_eq!(
            shares,
            vec![
                (AnimationNodeIndex::new(WALK), 1.0 - run),
                (AnimationNodeIndex::new(RUN), run),
            ]
        );
    }

    /// The game clock's step is 0 while the game is paused (`AnimationManager::Update` 0x0080E280 leaves +0x88 at 0):
    /// the fade stands, and the cycles keep the weights they had.
    #[test]
    fn a_paused_game_holds_the_tree_weights() {
        let (run, shares) = one_frame(0.0);
        assert_eq!(run, 0.0);
        assert_eq!(
            shares,
            vec![
                (AnimationNodeIndex::new(WALK), 1.0),
                (AnimationNodeIndex::new(RUN), 0.0),
            ]
        );
    }

    /// The time scale slows the animation clock's step in the frame it is set (0x0080E280: `min(now - last, 0.1) x
    /// scale`), and the fade with it: at a quarter's scale the run fades in a quarter as far.
    #[test]
    fn the_time_scale_slows_the_tree_weights() {
        /// Fixture: a deathblow's slow motion, a quarter of the speed.
        const QUARTER: f32 = 0.25;
        let (full, _) = one_frame(FRAME);
        let (slowed, _) = one_frame(FRAME * QUARTER);
        assert!((slowed - full * QUARTER).abs() < 1e-6, "{slowed} against {full}");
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
