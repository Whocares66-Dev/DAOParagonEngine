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

impl WalkerAnimation<'_, '_, '_, '_> {
    /// The named leaves of the current tree (0x00AD4FC0, 0x00AD5060). Acquiring a
    /// target changes the weights and play rate within the combat tree, never its clips.
    fn loop_nodes(&self) -> [Option<AnimationNodeIndex>; 7] {
        let MoveClips {
            walk, run, run_lean, ..
        } = self.clips;
        if let Some(strafe) = self.strafe_clips.filter(|_| self.in_combat) {
            let [f, fl, fr, b, bl, br] = strafe.nodes;
            [f, fl, fr, b, bl, br, run.or(walk)]
        } else {
            let (left, right) = run_lean.unzip();
            [walk, run.filter(|&n| Some(n) != walk), left, right, None, None, None]
        }
    }

    fn drive_loops(&mut self, anim: &mut MovementAnimController<AnimationNodeIndex>, rate: f32) {
        let nodes = self.loop_nodes();
        let Some(player) = self.player.as_deref_mut() else {
            return;
        };
        if let (Some(set), Some(rows)) = (self.transitions.as_deref_mut(), self.rows.as_deref_mut()) {
            set.play_loops(rows, player, anim, &nodes, rate, MOVE_BLEND);
        } else if let Some(cycle) = if self.run { self.clips.run } else { self.clips.walk } {
            player.play(cycle).repeat().set_speed(rate);
        }
    }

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
        if let Some((_, rate)) = self.performer.and_then(|p| p.cycle(running)) {
            self.drive_loops(anim, rate);
        }
    }

    fn enter_idle(&mut self) {
        // `MovementAnimController::EnterIdle` (0x00A6ABF0): where the current animation is the movement tree
        // (`rows.current() == MOVEMENT_ANIMATION`), play the pause over `MOVE_BLEND`; leave casts, swings,
        // scripted rows, and an already-playing pause untouched.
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
        // Attacks, casts and scripted animations own their row. Their play, or EnterIdle,
        // already handed the movement group to the clip set to finish its fade.
        let owns_row = self
            .rows
            .as_deref()
            .is_none_or(|r| matches!(r.current(), MOVEMENT_ANIMATION | PAUSE_ROW));
        if !owns_row
            || controller.anim.held().is_some()
            || controller.motion != Motion::Moving
            || controller.speed <= 0.01
        {
            // DeactivateWhenFaded (0x00A69DF0) clears the direction tweens only once the
            // group is gone. A new order during the fade still blends from the old stride.
            if self.transitions.as_deref().and_then(ClipSet::movement_main).is_none() {
                controller.anim.set_move_weights(false, 0.0, None, None);
            }
            if self.transitions.is_none()
                && let Some(player) = self.player.as_deref_mut()
            {
                for node in [self.clips.walk, self.clips.run].into_iter().flatten() {
                    player.stop(node);
                }
            }
            return;
        }
        let clips = self.clips;
        let combat = controller.anim.combat();
        let anim_speed = input.speed;
        let rate = if let Some(strafe) = self.strafe {
            let pair = (strafe.speed, strafe.clip_speed);
            move_rate(anim_speed, pair, pair)
        } else {
            move_rate(
                anim_speed,
                (controller.walk_speed, controller.clip_speed),
                (controller.run_speed, controller.run_clip_speed),
            )
        };
        self.drive_loops(&mut controller.anim, rate);
        if let Some(strafe) = self.strafe {
            if let Some(set) = self.transitions.as_deref_mut() {
                set.set_strafe_targets(flags.strafe());
            }
            // UpdateStrafeWeights (0x00A6B9B0) fades the Run parent, leaving runf alone.
            let initial = controller.anim.weights().is_none().then_some(0.0);
            controller.anim.set_move_weights(true, 0.0, initial, None);
            if let Some(run) = clips.run.or(clips.walk).filter(|&n| n != strafe.forward()) {
                controller.anim.add_share(run, MoveShare::Run);
            }
            return;
        }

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
        controller
            .anim
            .set_move_weights(true, set.run, set.run_forward, set.run_lean);
        if self.combat_tree() {
            if let Some(run) = clips.run.or(clips.walk) {
                controller.anim.add_share(run, MoveShare::Run);
            }
        } else {
            let blended = clips.run.is_some() && clips.walk != clips.run;
            if let Some(walk) = clips.walk {
                controller.anim.add_share(walk, MoveShare::Walk { blended });
            }
            if blended && let Some(run) = clips.run {
                controller.anim.add_share(run, MoveShare::Run);
            }
            if let Some((left, right)) = clips.run_lean {
                controller.anim.add_share(left, MoveShare::LeanLeft);
                controller.anim.add_share(right, MoveShare::LeanRight);
            }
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
        let Some(mut set) = set else { continue };
        if let Some(strafe) = walker.strafe.filter(|s| set.movement_main() == Some(s.forward())) {
            let direction = walker.anim.loop_weights();
            set.step_strafe_shares(
                strafe.nodes,
                [direction.forward * direction.walk, direction.backward * direction.walk],
                dt,
            );
            set.add_cycle_shares(walker.anim.shares(), weights);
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
            nodes: STRAFE.map(|i| Some(node(i))),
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

        // Target dies but combat continues. The strafe fades into the combat pause.
        rig.controller.set_state(Motion::Idle);
        rig.step_loops(true, false, 0.0, MoveFlags::NONE);

        assert_eq!(
            rig.transitions.main(),
            Some(node(PAUSE_CBT)),
            "main clip hands back from strafe leaf to combat pause"
        );
        assert!(
            rig.transitions.is_releasing(node(STRAFE[0])),
            "outgoing strafe main leaf fades out over MOVE_BLEND"
        );
        assert!(
            rig.transitions.is_releasing(node(STRAFE[1])),
            "secondary strafe leaf fades with the movement group"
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
        assert!(STRAFE.into_iter().all(|i| !rig.player.is_playing_animation(node(i))));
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
        // With no target the combat run supplies the pose. All directional leaves play too.
        rig.step_loops(true, false, 4.66, forward_flags());
        assert_eq!(rig.transitions.main(), Some(node(STRAFE[0])));
        assert!(rig.player.is_playing_animation(node(RUN_CBT)));

        // Combat ends while still running.
        rig.step_loops(false, false, 6.0, forward_flags());
        assert!(rig.player.is_playing_animation(node(RUN_EXP)));
        assert!(!rig.player.is_playing_animation(node(RUN_CBT)));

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
}
