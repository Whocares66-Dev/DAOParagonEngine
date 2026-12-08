//! The walk: each creature the player can see moved by its movement controller a frame, its clips played and its place
//! and facing taken from the update into the rules' place, which its drawing follows.
//!
//! Core's `MovementController::update` (crates/core/src/ai/movement/frame_update.rs) decides the frame: the step, which
//! start, stop or turn clip begins or ends, the ends of a stop and a standing turn, the anim input. This system gathers
//! what it needs from the scene (the creature's place and facing, the ground under it, its pace, whether it is drawn,
//! the way to its move target), answers its movement animation ([`WalkerAnimation`]: the clips found in the creature's
//! trees, played on its animation player and clip set, carried by its root motion), then applies the answer: the facing
//! to the creature or its root motion, the capsule's step to its place, the camera's trail, the world's list of movers.

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::{RecordView, TransitionPlay};
use crate::movement::ground::Ground;
use crate::movement::transition::{ClipMotions, stop_clip_travel_left, stop_trigger_guard};
use crate::movement::walk::grid_overlay::Route;
use crate::movement::walk::start_stop::{
    MoveClips, clear_transition, enter_start, enter_stop, hands_back_to_pause, move_nodes, next_animation_clip,
    played_seconds, stop_row_of, transition_clip,
};
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::named;
use crate::scripting::performer::MOVE_BLEND;
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam, yaw_rotation};
use crate::world::level::hero::StrafeClips;
use crate::world::level::{ClipTree, Install, Walker};
use bevy::ecs::query::QueryState;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::ai::movement::anim_controller::MovementAnimController;
use paragon_core::ai::movement::frame_step::{Frame, StopClip};
use paragon_core::ai::movement::frame_update::MovementAnimation;
use paragon_core::ai::movement::movement_controller::{MovementController, StandingTurn};
use paragon_core::ai::movement::transition::{Held, Kind, TurnClip, enter_turn_in_place, turn_row};
use paragon_core::ai::movement::{Motion, MoveFlags, MoveInput, MoveShare, controller_ms, move_rate};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::game::Data;
use paragon_core::world::state::movement_controller::{MoveDirection, MovementOff, Moving};
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// The movement controller of a creature with an animation graph.
type Controller = MovementController<AnimationNodeIndex>;

/// A drawn creature's movement animation as core's update asks it (`MovementAnimController` with the creature's root
/// motion): its transition clips found in its trees (`transition_clip`), played on its animation player and clip set,
/// each carried by a root motion begun where the creature stood as the update began; its loops weighed by the anim
/// input.
struct WalkerAnimation<'a, 'r, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    entity: Entity,
    /// The creature as the update began.
    at: Transform,
    install: Option<&'a Install>,
    tree: Option<&'a ClipTree>,
    performer: Option<&'a crate::scripting::performer::Performer>,
    motions: &'a mut ClipMotions,
    player: Option<&'r mut AnimationPlayer>,
    transitions: Option<&'r mut ClipSet>,
    /// The rows its plays record (core's `PlayingRows`, held out of its object with the clip set).
    rows: Option<&'r mut PlayingRows>,
    /// The creature's root motion record as the update began, with the plays and resets the update queued.
    root: &'a mut RecordView,
    clips: MoveClips,
    /// The combat movement tree's strafe leaves, where the creature has them.
    strafe_clips: Option<StrafeClips>,
    /// The strafe leaves where they play: in combat with a move target, as the frame began.
    strafe: Option<StrafeClips>,
    in_combat: bool,
    /// Its move runs and it has a run (#34).
    run: bool,
    /// The combat tree's run is not the exploring tree's (the anim controller's combat byte +0x6C as the weights read
    /// it).
    combat: bool,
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
        let mut shares: Vec<(AnimationNodeIndex, f32)> = Vec::new();
        let mut phase: Option<f32> = None;
        // The loops still playing when the creature no longer walks: the group `StopLeafClips` (0x00A69AA0) stops. A
        // loop out of weight while the creature walks on is only stopped: the exe plays it on at no weight and calls no
        // `StopClipGroup`, so its sounds are kept.
        let mut leaves: Vec<AnimationNodeIndex> = Vec::new();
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
                } else if !leaves.contains(&node) {
                    leaves.push(node);
                }
            }
        }
        // The movement over, its loops stop together as `StopLeafClips` (0x00A69AA0) stops the tree's leaves, the
        // sounds their events kept let go (`StopClipGroup` 0x00A60740).
        if !leaves.is_empty() {
            match transitions.as_deref_mut() {
                Some(set) => set.stop_clip_group(player, &leaves),
                None => {
                    for &node in &leaves {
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
                        shares.push((node, weight));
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
            set.set_shares(&shares);
        }
    }
}

/// Whether a clip event of the creature drawn as `entity` reaches its walker's anim controller
/// (`MovementController::OnAnimEvent` 0x00A631F0, [`paragon_core::ai::movement::on_anim_event`]): a creature not drawn
/// drops it, and so does a drawing with no walker or no creature.
pub(super) fn reaches_walker(world: &World, entity: Entity) -> bool {
    world.get::<Walker>(entity).is_some()
        && crate::scripting::objects::drawn_id(world, entity)
            .is_some_and(|o| paragon_core::ai::movement::on_anim_event(rules::rules(world), o))
}

/// Each walker's frame of `CCCreature::UpdateMovement` (0x006BB890): its movement controller updated by core
/// (`MovementController::Update` 0x00A644E0 with the anim controller, [`MovementController::update`]; DAOLib
/// dev/ANIMATION.md, "Movement animation" and "Transition clips"), then the creature placed by the answer:
/// - the frame handed to core: whole milliseconds of the creature's gated time, its place and facing, the ground's
///   normal under a mover (`CCObject::RefreshGroundCache`, the frame's +0x20, for a run's slope), its pace (`GetSpeed`
///   0x00A63120: the table's speed for its gait, the follow's catch-up, the movement rate effects), the way to its move
///   target's strike point (`DirectionToTarget` 0x00A63770);
/// - its facing: the frame's turn is the creature's orientation (`SetOrientation` 0x00694CE0, at 0x006BBA45) where no
///   root-motion clip holds it; while one holds it, the turn is handed to the root motion where the clip has no turn of
///   its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A); a model looks along its +y at a facing of 0;
/// - its place is its capsule controller's (0x006B6880, 0x006B2220: `Ground::controller_step`, core's
///   movement/controller.rs): the step taken toward its way, stopped or turned by walls, placeables and other
///   creatures, its z the floor the capsule stands on; the grid's height only where the level has no collision; a
///   creature standing with no move or turn is not moved, its z kept (#177); a clip's root motion places it while it
///   holds;
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's (0x006BB9CA), which the
///   held world does not run (`World::update_held`); a cut's actors move by its tracks.
///
/// The place and facing are the rules' (the creature's +0x120 and +0x130, read into the controller's frame and written
/// back by the update, [`leave`]); the drawing follows them (scripting/performer/places.rs `draw_places`), and nothing
/// is read back from it. A walker with no creature (a level shown alone) has its drawing's.
///
/// The controller can ask core for a melee-ring strike point at several positions during one update. Its body is
/// borrowed across those queries and each step sees the places the previous walkers left.
pub(super) fn walk(
    world: &mut World,
    walkers: &mut QueryState<DrawnWalker, WalkFilter>,
    mut positions: Local<std::collections::HashMap<u32, CoreVec3>>,
    mut bodies: Local<Vec<HeldBody>>,
    mut queue: Local<CommandQueue>,
) {
    if !rules::has_rules(world) || world.get_resource::<WorldClock>().is_none_or(WorldClock::world_held) {
        return;
    }
    // The heights of the layout, where a level has no collision: the copy of the world's grid of the area shown.
    let Some(grid) = crate::movement::walk::current() else {
        return;
    };
    let Some(frame_dt) = world.get_resource::<Time>().map(Time::delta_secs) else {
        return;
    };
    let ground = Ground::walk_of(world).cloned();
    let install = world.get_resource::<Install>().cloned();
    let data = InstallData::of(install.as_ref().map(|i| &*i.0));
    positions.clear();
    bodies.clear();
    let objects = world.resource::<Objects>();
    for (entity, _, naming) in walkers.iter(world) {
        let object = named(world, naming);
        let creature = object.and_then(|id| objects.entity(id));
        if let Some((id, place)) = object.zip(creature.and_then(|e| world.get::<Place>(e))) {
            positions.insert(id, place.position);
        }
        bodies.push(HeldBody {
            entity,
            object,
            creature,
            holder: crate::creature::clipset::rows_holder(entity, naming.0),
            walker: None,
            player: None,
            transitions: None,
            rows: None,
        });
    }
    let frame = WalkFrame {
        dt: frame_dt,
        grid: &grid,
        ground: ground.as_ref(),
        install: install.as_ref(),
        data: data.as_ref(),
    };
    world.try_resource_scope(|world, mut motions: Mut<ClipMotions>| {
        for body in &mut *bodies {
            body.walker = take_body(world, body.entity, |_| Walker::default());
            body.player = take_body(world, body.entity, |_| AnimationPlayer::default());
            body.transitions = take_body(world, body.entity, |_| ClipSet::default());
            body.rows = take_body(world, body.holder, PlayingRows::held_out);
        }
        for body in &mut *bodies {
            if let Some(walker) = body.walker.as_mut() {
                let walker = WalkerBody {
                    entity: body.entity,
                    object: body.object,
                    creature: body.creature,
                    walker,
                    player: body.player.as_mut(),
                    transitions: body.transitions.as_mut(),
                    rows: body.rows.as_mut(),
                };
                walk_one(world, &mut queue, &mut motions, &frame, &mut positions, walker);
            }
        }
        for body in bodies.drain(..) {
            put_body(world, body.entity, body.walker);
            put_body(world, body.entity, body.player);
            put_body(world, body.entity, body.transitions);
            put_body(world, body.holder, body.rows);
        }
    });
    queue.apply(world);
}

pub(super) struct HeldBody {
    entity: Entity,
    object: Option<u32>,
    creature: Option<Entity>,
    holder: Entity,
    walker: Option<Walker>,
    player: Option<AnimationPlayer>,
    transitions: Option<ClipSet>,
    rows: Option<PlayingRows>,
}

fn take_body<C: Component<Mutability = bevy::ecs::component::Mutable>>(
    world: &mut World,
    entity: Entity,
    placeholder: impl FnOnce(&C) -> C,
) -> Option<C> {
    let mut slot = world.get_mut::<C>(entity)?;
    let held = placeholder(&slot);
    Some(std::mem::replace(slot.bypass_change_detection(), held))
}

fn put_body<C: Component<Mutability = bevy::ecs::component::Mutable>>(
    world: &mut World,
    entity: Entity,
    held: Option<C>,
) {
    if let Some(held) = held
        && let Some(mut slot) = world.get_mut::<C>(entity)
    {
        *slot.bypass_change_detection() = held;
    }
}

/// What the walk's frame gives every walker: the creatures' frame time, the copy of the area's grid, the level's ground
/// and the install's tables.
struct WalkFrame<'a> {
    dt: f32,
    grid: &'a paragon_core::ai::pathfinding::grid::WalkGrid,
    ground: Option<&'a Ground>,
    install: Option<&'a Install>,
    data: Option<&'a crate::scripting::install_data::InstallData<'a>>,
}

/// One walker as the walk holds it out of the world: its drawing, the creature it is, and its walker, player and clip
/// set.
struct WalkerBody<'b> {
    entity: Entity,
    object: Option<u32>,
    creature: Option<Entity>,
    walker: &'b mut Walker,
    player: Option<&'b mut AnimationPlayer>,
    transitions: Option<&'b mut ClipSet>,
    rows: Option<&'b mut PlayingRows>,
}

/// One walker's frame of [`walk`]: its controller updated with the rules' world read, then its facing and place taken
/// from the answer, written to its drawing's transform and the rules' lists of movers.
fn walk_one(
    world: &mut World,
    queue: &mut CommandQueue,
    motions: &mut ClipMotions,
    frame: &WalkFrame,
    positions: &mut std::collections::HashMap<u32, CoreVec3>,
    body: WalkerBody,
) {
    let WalkerBody {
        entity,
        object,
        creature,
        walker,
        player,
        transitions,
        rows,
    } = body;
    let Some(mut at) = world.get::<Transform>(entity).copied() else {
        return;
    };
    // The creature as the rules have it: `CCCreature::UpdateMovement` (0x006BB890) reads its +0x120 and +0x130 into the
    // controller's frame, so its controller turns from its orientation vector as the rules last left it (a script's
    // facing, a jump's). A walker with no creature (a level shown alone) stands where it is drawn.
    let mut began_facing = None;
    if let Some(place) = creature.and_then(|e| world.get::<Place>(e)) {
        at.translation = place.position.glam();
        at.rotation = yaw_rotation(place.orientation);
        walker.orientation = place.orientation;
        began_facing = Some(place.orientation);
    }
    // `CCCreature::ThrottleUpdate` (0x006A5200): a throttled frame skips the movement controller (slot 0x110 of slot
    // 0x160), a passing one is given all the time since the last (creature/update_gate.rs).
    let gate = world.get::<crate::creature::update_gate::UpdateGate>(entity);
    let Some(gated_dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame.dt) else {
        return;
    };
    // A script's facing ask (the facing apply 0x00655170 calls `MovementController::SetDesiredFacing` 0x00A638B0 inside
    // the script's call) is handed to the creature's controller, which makes the call once at this update's head.
    if let Some(mut c) = creature.and_then(|e| world.get_mut::<CreatureData>(e))
        && c.facing_asked.is_some()
    {
        walker.facing_asked = c.facing_asked.take();
    }
    let controlled_here = world.get::<crate::movement::follow::Controlled>(entity).is_some();
    let (updated, next, root, drawn) = {
        let performer = world.get::<crate::scripting::performer::Performer>(entity);
        let tree = world.get::<ClipTree>(entity);
        let w = rules::rules(world);
        // The controller's time is whole milliseconds, the fraction lost (`CCCreature::UpdateMovement` 0x006BB890,
        // 0x006BB8B0: `ftol(dt x 1000)`): its speed, its turn and its lean take this and no other.
        let ms = controller_ms(gated_dt);
        // The byte +0x74 (`CCCreature::SetVisible`) the controller's update tests for its anim controller.
        let drawn = object.is_some_and(|o| paragon_core::world::objects::scene::controller_drawn(w, o));
        // The combat flag (+0xF9, set with the combat trees): with a move target the strafe leaves play.
        let in_combat = performer.is_some_and(crate::scripting::performer::Performer::in_combat);
        let strafe = walker.strafe.filter(|_| in_combat && walker.move_target.is_some());
        // The speed wanted (`GetSpeed` 0x00A63120), core's: the apr_base column of the controller's flags, the follow's
        // catch-up and the movement rate effects. A walker with no script object has neither: its appearance's table
        // speed.
        let column = walker.speed_column(in_combat);
        let tables: &dyn Data = frame.data.map_or(&paragon_core::game::NoTables, |d| d);
        let pace = match object {
            Some(o) => paragon_core::ai::movement::get_speed(w, tables, o, column),
            None => performer.map_or(paragon_core::ai::movement::GET_SPEED_PRESET, |p| {
                column.table_speed(tables, p.appearance_row)
            }),
        };
        // The ground's normal under a creature that may step this frame (the frame's +0x20, `RefreshGroundCache`).
        let ground_normal = if walker.is_walking() || walker.motion == Motion::Moving {
            frame
                .ground
                .and_then(|g| g.ground_height(at.translation.to_array()))
                .map_or(Vec3::Z, |hit| Vec3::from_array(hit.normal))
        } else {
            Vec3::Z
        };
        // The creature's root motion record as its movement update begins (`CCCreature::UpdateMovement` 0x006BB890
        // reads it through `IsRootMotionClipHeld` 0x00695670); a creature with no script object has none.
        let mut root = object
            .and_then(|o| w.creature(o))
            .map_or_else(RecordView::default, |c| RecordView::of(&c.root_motion));
        let Walker {
            controller,
            walk,
            pause,
            run,
            run_lean,
            strafe: strafe_clips,
        } = &mut *walker;
        let mut commands = Commands::new(queue, world);
        let mut animation = WalkerAnimation {
            commands: &mut commands,
            entity,
            at,
            install: frame.install,
            tree,
            performer,
            motions,
            player,
            transitions,
            rows,
            root: &mut root,
            clips: MoveClips {
                walk: *walk,
                run: *run,
                pause: *pause,
                run_lean: *run_lean,
            },
            strafe_clips: *strafe_clips,
            strafe,
            in_combat,
            run: controller.running && run.is_some(),
            // The combat tree's (the anim controller's combat byte +0x6C): its run is not the exploring tree's.
            combat: performer.is_some_and(|p| p.exploring.as_ref().and_then(|s| s.run).map(|(node, _)| node) != *run),
        };
        let move_target = controller.move_target;
        let aim = |from: CoreVec3| {
            move_target.map(|target| {
                paragon_core::ai::strafe::direction_to_target(
                    from,
                    paragon_core::ai::strafe::aim_point(w, target, from),
                )
            })
        };
        let mut step = Frame {
            ms,
            position: at.translation.core(),
            orientation: controller.orientation,
            ground_normal: ground_normal.core(),
            pace,
            in_combat,
            drawn,
            aim: &aim,
        };
        let updated = controller.update(&mut step, Some(&mut animation));
        (updated, step.position.xy().glam(), root, drawn)
    };
    let moving = updated.moving;

    // The controller's answer (0x00A644E0, called at 0x006BB9CA): its state as the update began not 0 (#177: a creature
    // with no move or turn keeps its z as placed or loaded), so a walk whose stop ended in this update answers it too.
    let controlled = updated.stepped;
    // `CCCreature::UpdateMovement` (0x006BB890) tells the camera rig of the controlled creature's walk: the controller
    // answering false (state 0 with its anim controller still active) clears the trail, answering true with path points
    // and not driven (+0xB24) starts its half second's countdown (camera trail, `paragon_core::camera::Trail`).
    if controlled_here && let Some(mut camera) = world.get_resource_mut::<crate::camera::GameCamera>() {
        let camera = &mut *camera;
        if controlled {
            if !walker.path.is_empty() && !walker.driven {
                camera.rig.trail.arm();
            }
        } else if walker.anim.held().is_some() {
            camera.rig.trail.clear();
        }
    }
    // What the snap's search reads (`MovementController::IsMoving` 0x00A630E0, World::moving). A way given and not yet
    // stepped counts, as it does for `controlled`: the exe's state is set as the way is given.
    if let Some(entity) = creature {
        let mut creature = world.entity_mut(entity);
        if moving || walker.is_moving(!creature.contains::<MovementOff>(), drawn) {
            creature.insert(Moving);
        } else {
            creature.remove::<(Moving, MoveDirection)>();
        }
    }

    // The creature takes the frame's facing after the update (`CCCreature::UpdateMovement` 0x006BB890). While a clip
    // holds it, the turn is handed to its root motion (used where the clip has no turn of its own).
    let held_now = root.runs() || updated.clip_began;
    if let Some(turned) = updated.turned {
        if updated.clip_began {
            // A clip begun this frame holds the creature from the next, its root motion begun at the facing the update
            // began with.
        } else if root.is_root_motion_clip_held() {
            // With a root-motion clip held (0x006BBA22) the controller's turn goes to the root motion where the clip
            // has no turn of its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A), the turn as an angle, the
            // shorter way.
            let degrees = paragon_core::math::angle::wrap_degrees(
                turned.to_angle() - walker.facing(),
                -paragon_core::math::angle::HALF_TURN,
                paragon_core::math::angle::HALF_TURN,
            );
            crate::creature::root_motion::with_record(&mut Commands::new(queue, world), entity, move |r| {
                r.turn_by(degrees);
            });
        } else {
            // None held (none, or a lunge's): the frame's facing is the creature's orientation (`SetOrientation`
            // 0x00694CE0, called at 0x006BBA45).
            walker.orientation = turned;
            at.rotation = yaw_rotation(walker.orientation);
            leave(world, entity, object, None, Some(walker.orientation));
        }
    } else if !moving
        && matches!(walker.motion, Motion::Idle | Motion::Moving)
        && !held_now
        && object.is_some()
        && creature.is_none_or(|e| {
            world
                .get::<paragon_core::conversation::dialog_participant::Frozen>(e)
                .is_none()
        })
    {
        // A facing set at once while it stands, or while its walk is done and the state not yet (an attacker's turn to
        // its target, attack.rs), is drawn too.
        let facing = yaw_rotation(walker.orientation);
        if at.rotation.angle_between(facing) > 1e-3 {
            at.rotation = facing;
            leave(world, entity, object, None, Some(walker.orientation));
        }
    }
    // A turn the update made of the controller's orientation vector at once (a facing asked) is the creature's too
    // (`SetOrientation` 0x00694CE0 writes the frame's copy back), as the end of the world pass copied it before the
    // place was the rules' alone; a vector the update left as it was stays the rules' as they have it.
    if began_facing.is_some_and(|began| began != walker.orientation) {
        leave(world, entity, object, None, Some(walker.orientation));
    }

    // The capsule moved to the frame's place (0x006B6880, at 0x006BBA39) where the controller answered and no clip
    // holds the creature: a clip's root motion places it then, not the controller (core's `Updated::places`).
    if !updated.places(held_now) {
        return;
    }
    let feet = match (frame.ground, object) {
        // Its controller (0x006B1ED0's capsule, by its appearance and whether it is in the active party): walls,
        // placeables and the other creatures stop it or turn it along them, and its place is the capsule's.
        (Some(g), Some(o)) => controller_move(
            g,
            rules::rules_mut(world),
            frame.data.map(|d| d as &dyn Data),
            o,
            positions,
            at.translation,
            next,
            walker,
            gated_dt,
        ),
        // A walker outside the script world (a level shown alone) takes the ray.
        (Some(g), None) => next.extend(g.walk_height(at.translation.to_array(), [next.x, next.y])),
        (None, _) => {
            let (row, column) = frame.grid.cell_of(next.core());
            next.extend(frame.grid.height(row, column))
        }
    };
    // The controller's move direction (+0x80, creature+0xAB0), which the snap's NearestFree search negates: the step
    // just taken, kept when the creature did not move.
    let stepped = (feet - at.translation).truncate();
    leave(world, entity, object, Some(feet), None);
    if let Some(o) = object {
        positions.insert(o, feet.core());
        if let Some(entity) = creature
            && stepped.length_squared() > 1e-10
        {
            world.entity_mut(entity).insert(MoveDirection(stepped.core()));
        }
    }
}

/// What the walk leaves of a walker: its creature's place in the rules, put at `translation` and turned to
/// `orientation` where each is given (`UpdateController` 0x006B6880 sets +0x120, `CCObject::SetOrientation` 0x00694CE0
/// +0x130: [`paragon_core::world::World::move_place`], marked changed only where it moves), which its drawing follows
/// (scripting/performer/places.rs `draw_places`); a walker with no creature (a level shown alone), its drawing, which
/// is all it has.
pub(crate) fn leave(
    world: &mut World,
    entity: Entity,
    object: Option<u32>,
    translation: Option<Vec3>,
    orientation: Option<CoreVec3>,
) {
    if let Some(o) = object {
        leave_object(world, o, translation, orientation);
        return;
    }
    if let Some(mut drawn) = world.get_mut::<Transform>(entity) {
        if let Some(translation) = translation {
            drawn.translation = translation;
        }
        if let Some(orientation) = orientation {
            drawn.rotation = yaw_rotation(orientation);
        }
    }
}

/// Write only the object's place, preserving its change tick when neither value changes.
pub(crate) fn leave_object(world: &mut World, object: u32, translation: Option<Vec3>, orientation: Option<CoreVec3>) {
    let Some(entity) = world
        .get_resource::<paragon_core::world::state::object_table::Objects>()
        .and_then(|objects| objects.entity(object))
    else {
        return;
    };
    if let Some(place) = world.get_mut::<Place>(entity) {
        write_place(place, translation, orientation);
    }
}

pub(crate) fn write_place(mut place: Mut<Place>, translation: Option<Vec3>, orientation: Option<CoreVec3>) {
    if let Some(position) = translation.map(ToCore::core)
        && place.position != position
    {
        place.position = position;
    }
    if let Some(orientation) = orientation
        && place.orientation != orientation
    {
        place.orientation = orientation;
    }
}

/// The walkers' drawings, in movement order. Cutscene actors move by their tracks.
type DrawnWalker = (Entity, &'static Transform, crate::scripting::objects::Naming);
type WalkFilter = (With<Walker>, Without<crate::conversation::cutscene::Acting>);

/// A creature's step to `next` by its controller (0x006B6880, from the creature update 0x006BBA30; the move of
/// PATHFINDING.md, "How a walking creature gets its z"): walls, placeables and the other creatures stop it or turn it
/// along them, and its place is the capsule's, its z the floor the capsule stands on. The walk's step is this, and so
/// is a root motion's for a victim (creature/root_motion.rs, `ApplyRootMotion` 0x006A3150's vtable 0x11c).
pub(crate) fn controller_move(
    ground: &Ground,
    world: &mut paragon_core::world::World,
    data: Option<&dyn Data>,
    object: u32,
    positions: &std::collections::HashMap<u32, CoreVec3>,
    at: Vec3,
    next: Vec2,
    walker: &mut Walker,
    dt: f32,
) -> Vec3 {
    let tables = data.unwrap_or(&paragon_core::game::NoTables);
    let target = Vec3::new(next.x, next.y, at.z).core();
    let scene = crate::movement::walkgrid::SceneOf(Some(ground));
    if let Some(moved) = paragon_core::ai::movement::no_capsule_move(world, tables, &scene, object, target) {
        return moved.glam();
    }
    let capsule = paragon_core::world::placement::controller_of(world, tables, object);
    let others = paragon_core::ai::movement::obstacles(world, tables, object, positions, next.core());
    let mut step = CapsuleStep {
        ground,
        capsule,
        others: &others,
        walker,
        dt,
    };
    step.move_to(
        at,
        next,
        world.place(object).is_some_and(|o| o.placement.manual),
        |kept| paragon_core::world::placement::snap_placement(world, tables, object, kept),
    )
}

pub(crate) struct CapsuleStep<'a> {
    pub ground: &'a Ground,
    pub capsule: paragon_core::world::placement::Controller,
    pub others: &'a [(CoreVec3, paragon_core::world::placement::Controller)],
    pub walker: &'a mut Walker,
    pub dt: f32,
}

impl CapsuleStep<'_> {
    pub(crate) fn move_to(
        &mut self,
        at: Vec3,
        next: Vec2,
        manual: bool,
        snap: impl FnOnce(CoreVec3) -> CoreVec3,
    ) -> Vec3 {
        let Self {
            ground,
            capsule,
            others,
            walker,
            dt,
        } = self;
        // A step that found no ground left the capsule apart from the creature: it starts from there.
        let start = walker
            .capsule
            .take()
            .filter(|(was, _)| was.glam() == at)
            .map_or(at, |(_, c)| c.glam());
        let stepped = ground.controller_step(
            start.to_array(),
            [next.x, next.y],
            *capsule,
            others,
            &mut walker.slide,
            *dt,
        );
        // `CCCreature::SyncPositionFromController` (0x006B2220) reads nothing back while the creature's manual placement is
        // set (+0x420, the JNZ at 0x006B2240): `UpdateController` (0x006B6880) has moved the capsule all the same (it tests
        // only +0x770), so the creature stays where it is and its capsule where it went.
        if manual {
            walker.capsule = Some((at.core(), stepped.feet));
            return at;
        }
        if stepped.grounded {
            stepped.feet.glam()
        } else {
            // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
            // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
            // nearest safe place where it overlaps something, which the creature then takes too.
            let kept = Vec3::new(stepped.feet.x, stepped.feet.y, at.z);
            let snapped = snap(kept.core()).glam();
            let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
                snapped
            } else {
                kept
            };
            walker.capsule = Some((creature.core(), snapped.core()));
            creature
        }
    }
}

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
pub(super) fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker, With<crate::world::level::Player>>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path = route.path.clone().core();
        walker.next = 1;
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
        let Some(weights) = walker.anim.step_weights(dt) else {
            continue;
        };
        if let Some(mut set) = set {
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
mod physics_tests {
    use super::*;
    use crate::vector::{ToCore, ToGlam};

    /// Fixture: how far a test's step goes along x.
    const STEP: f32 = 0.3;
    /// Fixture: a test's frame.
    const FRAME: f32 = 1.0 / 30.0;
    /// Fixture: how high a falling creature starts.
    const START_Z: f32 = 5.0;
    /// Fixture: the ground's z the host answers.
    const GROUND_Z: f32 = 2.0;

    /// A scene with a floor whose top is z 0, 40 m square about the origin (a tree's box, which the walk's mask meets),
    /// or none.
    fn floor(with: bool) -> Ground {
        let g = Ground::empty();
        if with {
            let added = g.add_trees(&[paragon_assets::TreeActor {
                objects: std::sync::Arc::new(vec![paragon_assets::TreeObject {
                    kind: 2,
                    position: [0.0, 0.0, -0.5],
                    dimensions: [20.0, 20.0, 0.5],
                    angles: [0.0; 3],
                }]),
                at: [0.0; 3],
                yaw: 0.0,
                scale: 1.0,
            }]);
            assert_eq!(added, 1);
        }
        g
    }

    /// A world with one creature in an area, at `at`.
    fn one_creature(at: [f32; 3]) -> (paragon_core::world::World, u32) {
        let mut w = paragon_core::world::World::default();
        let area = w.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO.core(),
        );
        let id = w.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            CoreVec3::from_array(at),
        );
        (w, id)
    }

    /// A host whose ground is at [`GROUND_Z`] everywhere, and nothing overlaps.
    struct Ground2;
    impl Data for Ground2 {
        fn ground_height(&self, _: CoreVec3) -> Option<f32> {
            Some(GROUND_Z)
        }
    }

    fn step_x(
        ground: &Ground,
        script: &mut paragon_core::world::World,
        data: Option<&dyn Data>,
        id: u32,
        at: Vec3,
        to: f32,
        walker: &mut Walker,
    ) -> Vec3 {
        controller_move(
            ground,
            script,
            data,
            id,
            &std::collections::HashMap::new(),
            at,
            Vec2::new(to, 0.0),
            walker,
            FRAME,
        )
    }

    fn capsule_pair(walker: &Walker, msg: &str) -> (Vec3, Vec3) {
        walker.capsule.map(|(w, c)| (w.glam(), c.glam())).expect(msg)
    }

    /// `CCCreature::SyncPositionFromController` (0x006B2220): with its manual placement set (+0x420, 0x006B2240) the
    /// creature is not placed from its controller and stays exactly where it was, while `UpdateController` (0x006B6880,
    /// which tests only +0x770) has moved the capsule; the next step goes on from the capsule.
    #[test]
    fn sync_position_from_controller_leaves_a_manually_placed_creature() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        script.place_mut(id).unwrap().placement.manual = true;
        let mut walker = Walker::default();
        assert_eq!(
            step_x(&ground, &mut script, None, id, at, STEP, &mut walker),
            at,
            "the creature does not move"
        );
        let (was, capsule) = capsule_pair(&walker, "the capsule apart from the creature");
        assert_eq!(was, at);
        assert!((capsule.x - STEP).abs() < 0.01, "the capsule moved: {capsule:?}");
        assert_eq!(step_x(&ground, &mut script, None, id, at, 2.0 * STEP, &mut walker), at);
        let (_, capsule) = capsule_pair(&walker, "still apart");
        assert!(
            (capsule.x - 2.0 * STEP).abs() < 0.01,
            "on from where it was: {capsule:?}"
        );
    }

    /// 0x006B2220 where the capsule touched ground below (slot 0x38, IsCollidingDown: byte +0xC, flag bit 4 of `Move`
    /// 0x00838240): the creature takes the capsule's place, its feet the centre less +0x784, standing on the floor;
    /// nothing is kept apart.
    #[test]
    fn sync_position_from_controller_places_a_grounded_creature_at_its_capsule() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &mut script, None, id, at, STEP, &mut walker);
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert!(
            placed.z > -0.01 && placed.z < paragon_core::ai::movement::controller::SKIN + 0.01,
            "on the floor: {placed:?}"
        );
        assert!(walker.capsule.is_none());
    }

    /// 0x006B2220 where the capsule touched nothing below (0x006B22B3..0x006B22DF): the creature takes the capsule's x
    /// and y with its own z (+0x128), not the capsule's, which fell; then `SnapToGround(0)` (0x006B1790) puts the
    /// capsule on the ground's z (its slot 0x1C) and the creature too only where its capsule overlaps something there,
    /// which nothing does.
    #[test]
    fn sync_position_from_controller_keeps_a_falling_creatures_z_and_snaps_its_capsule() {
        let ground = floor(false);
        let at = Vec3::new(0.0, 0.0, START_Z);
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = step_x(&ground, &mut script, Some(&Ground2), id, at, STEP, &mut walker);
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert_eq!(placed.z, START_Z, "its own z, not the capsule's");
        let (was, capsule) = capsule_pair(&walker, "the capsule snapped apart");
        assert_eq!(was, placed);
        assert_eq!(
            capsule,
            Vec3::new(placed.x, placed.y, GROUND_Z),
            "the capsule on the ground"
        );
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
}
