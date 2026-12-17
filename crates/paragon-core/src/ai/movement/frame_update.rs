//! One frame's update of a creature's movement controller: the step, the movement's animation, and the ends of a stop
//! and of a standing turn.
//!
//! A creature walks, runs, comes to a stop and turns where it stands by its movement controller, updated once a frame.
//! A creature the player can see plays clips as it moves: a run sets off with a start clip, ends with a stop clip that
//! carries it to the path's end, and a standing turn over 30 degrees plays a turn clip; while a clip's root motion
//! holds the creature, the clip and not the controller places it. A creature the player cannot see plays none, and its
//! stop and its turn end as soon as the step allows. Both are updated here; the creature's side (its animation player,
//! its root motion, its capsule) answers through [`MovementAnimation`] and places the creature after the update.
//!
//! What it holds: nothing of its own. The state is the controller's ([`MovementController`]: its state, its path) and
//! its animation controller's ([`MovementAnimController`]: the mode and the clip it plays, the stop clip its clips last
//! named, the start's lock); a step is handed the creature's [`Frame`] and writes the creature's new place and facing
//! into it. Every change of the mode is made here, through [`MovementAnimController::set_mode`], with the enter it
//! runs.
//!
//! What happens, in order ([`MovementController::update`]), for a creature that is drawn:
//! 0. the combat byte taken from the creature's trees: turning it on cuts a start to the loops and a stop or a turn to
//!    the pause;
//! 1. the transition clip whose Done or BlendStart was heard ends: a start goes on to the loops (or to the stop, where
//!    the path ended under it), a stop or a turn to the pause;
//! 2. a stop asked from outside plays its stop clip;
//! 3. a new way cuts a stop or a standing turn at once, and the controller sets off;
//! 4. standing idle, the facing asked is put to the controller, which begins a standing turn with its clip;
//! 5. the step ([`MovementController::step_frame`]), the stop clip asked how far it would carry the creature;
//! 6. after the step, the anim controller's update: the stop clip at the path's end, the start a run sets off with, the
//!    start begun again for a run, and the cuts of a frame with no motion (a start the controller no longer moves under
//!    falls to the stop; a stop or turn clip under a controller gone idle is let go for the pause);
//! 7. the ends: a standing turn once faced and free of a root-motion clip, a stop once no start, stop or turn plays;
//! 8. the lean reset out of a move, the anim input pushed and the loops weighed by it.
//!
//! For a creature not drawn: 3 (the controller set off by a way given), 5 (with no stop clip), the facing taken, 7.
//!
//! In the exe: `MovementController::Update` 0x00A644E0 with its anim controller's `UpdateAnimController` 0x00A63CE0
//! (`MovementAnimController::Update` 0x00A6BF00: `UpdateMotion` 0x00A6BD80, `UpdateNoMotion` 0x00A6BCC0, `EnterStart`
//! 0x00A6AE30, `EnterStop` 0x00A6AD50, `EnterTurnInPlace` 0x00A6AFF0, `EndTransition` 0x00A6BF70), called by
//! `CCCreature::UpdateMovement` 0x006BB890 for a drawn creature and by the command steps for one not drawn
//! (`CSSubActionHandler::MoveUpdate` 0x007A9130, [`super::undrawn_step`]).
//!
//! Departures in order, none of which a player sees: the anim controller's ask of the standing turn (its mode 1's
//! `UpdateNoMotion`) and the moving state given by the move update (`SetMoving` 0x007A93D0) come before the step, where
//! the exe has them in the update before; the anim input is pushed and the loops weighed after the ends, where the exe
//! pushes it before its anim update: the ends read neither.

use super::anim_controller::{Mode, MovementAnimController};
use super::frame_step::{Frame, StopClip};
use super::movement_controller::{MovementController, StandingTurn};
use super::transition::{AnimMode, EndsIn, Held, Kind, NoMotion, end_transition, restarts_start};
use super::{Motion, MoveFlags, MoveInput, compute_move_flags};
use crate::math::Vec3;

/// A drawn creature's movement animation as the controller's update asks it (`MovementAnimController`, the controller's
/// +0x10, with the creature's root motion): the clips it plays and the root motion that carries them. The controller
/// decides which clip begins or ends and when; this side finds the clip, plays it and moves the creature by it.
pub trait MovementAnimation<N>: StopClip {
    /// Whether the creature has an anim controller at all (an animation player): without one no input is pushed, no
    /// frame with no motion is read and no loop is played (`UpdateAnimController` 0x00A63CE0 tests +0x74 and +0x10).
    fn animated(&self) -> bool;
    /// Whether its clip files and player can say how far a stop clip would carry it ([`StopClip`]).
    fn measures_stop_clip(&self) -> bool;
    /// The anim controller's combat byte (+0x6C): the combat movement tree, in combat with the strafe clips.
    fn combat_tree(&self) -> bool;
    /// Whether a clip's root motion holds the creature (any clip's: a swing's too), as its record answers
    /// ([`crate::ai::movement::root_motion::RootMotion::is_root_motion_clip_held`]).
    fn root_motion_clip_held(&self) -> bool;
    /// How long the clip on `node` has played, whole milliseconds (`AnimBase::GetAnimationTime` 0x00A5F1E0).
    fn played_ms(&self, node: &N) -> i32;
    /// The creature's side of the controller's start ([`MovementController::enter_start`]): the start clip
    /// [`MovementController::start_clip`] names, its translation made the distance `remaining`, played with its root
    /// motion; with none (a walk, a fight) the loops. The clip begun, which the controller holds as its mode.
    fn enter_start(
        &mut self,
        controller: &mut MovementController<N>,
        remaining: f32,
        target_speed: f32,
    ) -> Option<Held<N>>;
    /// The creature's side of the controller's stop ([`MovementController::enter_stop`]): the stop clip the
    /// controller's clips last named, its translation made the distance `remaining` (a quarter of its travel at least;
    /// whole for a negative one), played with its root motion. The clip begun.
    fn enter_stop(&mut self, controller: &MovementController<N>, remaining: f32) -> Option<Held<N>>;
    /// Part of `EnterTurnInPlace` (0x00A6AFF0) (the host's play): the turn clip for the turn's angle and side, at the
    /// rate that makes it last the angle over 120 degrees a second, played with its root motion. The clip begun.
    fn enter_turn_in_place(&mut self, controller: &MovementController<N>, turn: StandingTurn) -> Option<Held<N>>;
    /// The creature's side of the controller's letting go of a transition clip ([`MovementController::clear_transition`]):
    /// the clip `held` faded out, and its root motion dropped.
    fn clear_transition(&mut self, held: &Held<N>);
    /// `EndTransition` to the loops (`OnEnterMotionMode` 0x00A6A830): the gait's cycle taken up where a clip's
    /// `MvmtSetOffset` said (`StartLeafClips` 0x00A69AD0).
    fn resume_loops(&mut self, anim: &mut MovementAnimController<N>, running: bool);
    /// The pause the rule [`crate::ai::movement::transition::enter_idle`] asks played on the body, over `MOVE_BLEND`,
    /// where the current animation is the movement tree; any other current animation (a cast, a swing, a scripted
    /// row) is left untouched.
    fn enter_idle(&mut self);
    /// The loops weighed by the anim input and its flags (`UpdateMotionWeights` 0x00A6B7A0, `UpdateStrafeWeights`
    /// 0x00A6B9B0, `UpdatePlayRate` 0x00A6B5D0) for the frame's `ms`.
    fn play_loops(&mut self, controller: &mut MovementController<N>, input: MoveInput, flags: MoveFlags, ms: i32);
}

/// What a frame's update leaves for the creature's side to place it by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Updated {
    /// Whether the controller had a state to step (`MovementController::Update`'s answer, its `local_11`): the capsule
    /// is moved and the facing set only then.
    pub stepped: bool,
    /// The facing the frame turned to, where it turned.
    pub turned: Option<Vec3>,
    /// Whether a way is left to go after the frame (a path's waypoint or a drive).
    pub moving: bool,
    /// Whether a start, stop or turn clip began this frame: its root motion holds the creature from the next frame, and
    /// this frame's place and turn are dropped.
    pub clip_began: bool,
}

impl Updated {
    /// Whether the creature update places the creature at the frame's place by its controller
    /// (`CCCreature::UpdateMovement` 0x006BB890: `UpdateController` at 0x006BBA39 where `MovementController::Update`
    /// 0x00A644E0 answers true and no root-motion clip holds it, `IsRootMotionClipHeld` 0x00695670). The update's
    /// answer is the state as it began (its `moving`, set where the state was not 0 before the step): a frame that
    /// walks onto its path's end and ends its stop in it, with no stop clip (state 0 after), still places the creature
    /// on the last waypoint (#582). A creature standing with no move or turn is not placed and keeps its z (#177).
    /// `root_clip_held`: a clip's root motion holds the creature after the update.
    pub fn places(&self, root_clip_held: bool) -> bool {
        self.stepped && !root_clip_held
    }
}

impl<N> MovementController<N> {
    /// One frame's update of the controller (`MovementController::Update` 0x00A644E0), with the creature's movement
    /// animation where it has one. `UpdateAnimController` (0x00A63CE0) pushes the anim input whatever the creature, and
    /// updates the anim controller (its clips: the start, the stop, the turn, the loops) only where the controller's
    /// byte +0x74 is set (`frame.drawn`): a creature not drawn plays no clip of its movement, its animation or not.
    pub fn update(&mut self, frame: &mut Frame<'_>, animation: Option<&mut dyn MovementAnimation<N>>) -> Updated {
        match animation {
            Some(animation) if frame.drawn => self.update_drawn(frame, animation),
            Some(animation) => {
                let z = frame.position.z;
                let updated = self.update_unanimated(frame);
                self.update_anim_controller(animation.animated(), z, self.anim.combat);
                updated
            }
            None => self.update_unanimated(frame),
        }
    }

    /// The update of a creature not drawn: it sets off where it has a way, steps, takes the frame's facing, and ends a
    /// stop or a standing turn with no clip to wait for.
    fn update_unanimated(&mut self, frame: &mut Frame<'_>) -> Updated {
        // No clip is held for a creature that plays none.
        const NO_CLIP: bool = false;

        if self.is_walking() && self.motion != Motion::Moving {
            self.set_off();
        }
        // A script's facing ask, made once (`SetDesiredFacing` 0x00A638B0): a creature not drawn is free of any clip.
        if let Some(asked) = self.facing_asked.take() {
            const NO_CLIP_HELD: bool = false;
            self.set_desired_facing_once(asked, frame.drawn, NO_CLIP_HELD);
        }
        let stepped = self.step_frame(frame, None);
        // The creature's facing is the frame's (the move update's `SetOrientation`).
        self.orientation = frame.orientation;
        self.end_turn_or_stop(frame.drawn, NO_CLIP, NO_CLIP, frame.orientation);
        Updated {
            stepped: stepped.is_some(),
            turned: stepped.and_then(|s| s.turned),
            moving: self.is_walking(),
            clip_began: false,
        }
    }

    /// The update of a drawn creature, in the order of the file's head.
    fn update_drawn(&mut self, frame: &mut Frame<'_>, animation: &mut dyn MovementAnimation<N>) -> Updated {
        let drawn = frame.drawn;
        // Where the creature stands as the update begins: the distance its clips are scaled to is measured from here,
        // and the input's height is its.
        let start = frame.position;
        let mut moving = self.is_walking();
        let mut began = false;

        self.play_mode_enter(animation);
        self.set_combat(animation);
        self.end_heard_transition(animation, start, drawn, &mut began);
        // A new path after a stop asked and not yet played (`RequestStop` 0x00A63AC0's state 3, then the move update's
        // `SetMoving` 0x00A639C0 before the anim controller's update): the controller moves again, its loops going on
        // with no stop and no start (`UpdateMotion` 0x00A6BD80 does nothing from mode 2).
        if moving && self.motion == Motion::Stopping && self.stop_pending {
            self.stop_pending = false;
            self.set_state(Motion::Moving);
        }
        began |= self.stop_asked(animation);
        if moving && matches!(self.motion, Motion::Stopping | Motion::Turning) {
            self.cut_for_a_new_move(animation);
        }
        // The anim controller in its start, held from an earlier frame: only from there is the start begun again.
        let start_held = self.motion == Motion::Moving && self.holds(Kind::Start);
        let setting_off = moving && self.motion == Motion::Idle;
        if setting_off {
            self.set_off();
        }
        if let Some(asked) = self.facing_asked.take() {
            began |= self.take_facing_asked(animation, asked, drawn);
        }
        if !moving && self.motion == Motion::Idle {
            began |= self.begin_standing_turn(animation, drawn);
        }

        // The step, as `FollowPath` reads them: a start clip held, and the stop clip when following a path.
        let starting = self.holds(Kind::Start);
        let needs_stop_clip = self.motion == Motion::Moving && self.driving().is_none() && !self.path.is_empty();
        let stop_clip = (needs_stop_clip && animation.measures_stop_clip()).then_some(&*animation as &dyn StopClip);
        let stepped = self.step_frame(frame, stop_clip);
        let previous_target = self.push_anim_target();

        if stepped.is_some_and(|s| s.stopped) {
            began |= self.stop_at_paths_end(animation, start, starting, setting_off, &mut moving);
        }
        if self.motion == Motion::Moving {
            began |= self.update_motion(animation, start, frame.pace, setting_off, start_held, previous_target);
        }
        began |= self.update_no_motion_cuts(animation, start, &mut moving);

        if matches!(self.motion, Motion::Turning | Motion::Stopping) {
            let root_clip_held = began || animation.root_motion_clip_held();
            let plays_transition = self.anim.held().is_some();
            self.end_turn_or_stop(drawn, root_clip_held, plays_transition, frame.orientation);
            self.play_mode_enter(animation);
        }
        self.push_input_and_play_loops(animation, start.z, frame.ms);
        Updated {
            stepped: stepped.is_some(),
            turned: stepped.and_then(|s| s.turned),
            moving,
            clip_began: began,
        }
    }

    /// Whether the controller holds a transition clip of `kind`.
    fn holds(&self, kind: Kind) -> bool {
        self.anim.holds(kind)
    }

    /// Apply the play requested by `SetMode` (0x00A6BC40) with the creature's animation in hand.
    fn play_mode_enter(&mut self, animation: &mut dyn MovementAnimation<N>) {
        match self.anim.take_enter() {
            Some(EndsIn::Idle) => animation.enter_idle(),
            Some(EndsIn::Motion) => animation.resume_loops(&mut self.anim, self.running),
            None => {}
        }
    }

    /// `MovementAnimController::OnEnterIdleMode` (0x00A6B6C0): the pause followed by ClearTransition.
    fn enter_idle_mode(&mut self, animation: &mut dyn MovementAnimation<N>) {
        let old = self.anim.set_mode(Mode::Idle);
        self.play_mode_enter(animation);
        if let Mode::Transition(held) = old {
            animation.clear_transition(&held);
        }
    }

    /// Part of `SetCombat` (0x00A6BE40) (the controller's mode) from the creature's trees
    /// ([`MovementAnimation::combat_tree`]): turned on under a start, the clip is let go and the loops begin
    /// (`SetMode(2)`, `OnEnterMotionMode` 0x00A6A830); under a stop or a turn, the clip is let go for the pause
    /// (`SetMode(1)`, `OnEnterIdleMode` 0x00A6B6C0).
    fn set_combat(&mut self, animation: &mut dyn MovementAnimation<N>) {
        let Some(cut) = self.anim.set_combat(animation.combat_tree()) else {
            return;
        };
        self.play_mode_enter(animation);
        animation.clear_transition(&cut);
    }

    /// `ClearTransition` (0x00A6A2B0) before a replacement start or stop. The replacement takes the old
    /// clip's place directly, without an intermediate pause.
    fn clear_transition(&self, animation: &mut dyn MovementAnimation<N>) {
        if let Some(held) = self.anim.held() {
            animation.clear_transition(held);
        }
    }

    /// The mode a start, stop or turn enters: its clip where one began; else the transition ends at once
    /// (`EndTransition` 0x00A6BF70), a start in the loops and a stop or a turn in the pause, entered as `SetMode(1)`
    /// enters it (`OnEnterIdleMode` 0x00A6B6C0, [`Self::enter_idle_mode`]). Whether a clip began.
    fn enter_transition(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        kind: Kind,
        begun: Option<Held<N>>,
    ) -> bool {
        let began = begun.is_some();
        match (begun, end_transition(kind)) {
            (Some(held), _) => {
                self.anim.set_mode(Mode::Transition(held));
            }
            (None, EndsIn::Motion) => {
                self.anim.set_mode(Mode::Motion);
                self.play_mode_enter(animation);
            }
            (None, EndsIn::Idle) => {
                self.anim.set_mode(Mode::Idle);
                self.play_mode_enter(animation);
            }
        }
        began
    }

    /// `EnterStop` (0x00A6AD50) for the stop clip the clips last named: begun by the creature's side, and the name
    /// forgotten (+0x60 zeroed) whether or not a clip began. Whether one began.
    fn enter_stop(&mut self, animation: &mut dyn MovementAnimation<N>, remaining: f32) -> bool {
        self.clear_transition(animation);
        self.anim.lean.reset();
        let begun = animation.enter_stop(self, remaining);
        self.anim.stop_row = 0;
        self.enter_transition(animation, Kind::Stop, begun)
    }

    /// `EnterStart` (0x00A6AE30): the start begun by the creature's side, or the loops. Whether a clip began.
    fn enter_start(&mut self, animation: &mut dyn MovementAnimation<N>, remaining: f32, pace: f32) -> bool {
        self.anim.enter_start_mode();
        let begun = animation.enter_start(self, remaining, pace);
        self.enter_transition(animation, Kind::Start, begun)
    }

    /// The transition clip held whose Done or BlendStart was heard ([`MovementAnimController::on_anim_event`]) ends
    /// (`EndTransition` 0x00A6BF70): a start goes on to the loops while the controller moves, or to the stop where its
    /// path ended under it (mode 2 with state 3: mode 8); a stop or a turn goes to the pause, a stop ending its state
    /// with it. A clip whose event is not heard holds its mode, its root motion run out or reset or not (the exe's
    /// state 3 ends only once the anim controller has left its stop, 0x00A6459E).
    fn end_heard_transition(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        at: Vec3,
        drawn: bool,
        began: &mut bool,
    ) {
        if !self.anim.ended() {
            return;
        }
        let Some(held) = self.anim.let_go() else {
            return;
        };
        self.play_mode_enter(animation);
        animation.clear_transition(&held);
        match end_transition(held.kind) {
            EndsIn::Motion if self.motion == Motion::Moving => {}
            EndsIn::Motion if self.motion == Motion::Stopping => {
                let remaining = self.distance_to_end(at);
                *began = self.enter_stop(animation, remaining);
            }
            // The loops under a controller gone idle fall to the pause (`UpdateNoMotion` 0x00A6BCC0, mode 2 in state
            // 0).
            EndsIn::Motion => self.enter_idle_mode(animation),
            EndsIn::Idle => {
                if self.motion == Motion::Stopping {
                    // The clip has run out: no clip holds the creature as its stop ends.
                    const NO_CLIP: bool = false;
                    self.end_stop(drawn, NO_CLIP);
                }
            }
        }
    }

    /// A stop asked from outside ([`Self::stop_pending`]: a command's end, the keys let go) plays the stop clip the
    /// last update named, with the distance -1 the anim input holds before any update has written it, and so at its
    /// whole travel (the controller's remaining distance is not read to reach the anim: INFERRED, #169). Whether a clip
    /// began.
    fn stop_asked(&mut self, animation: &mut dyn MovementAnimation<N>) -> bool {
        /// The anim input's distance before an update has written it: the stop clip is played whole.
        const NO_DISTANCE: f32 = -1.0;
        std::mem::take(&mut self.stop_pending)
            && self.motion == Motion::Stopping
            && self.anim.held().is_none()
            && self.enter_stop(animation, NO_DISTANCE)
    }

    /// A new move cuts a stop or a turn at once: its clip and its root motion (`UpdateMotion` from mode 8 or 0x10 to
    /// the start, `PlayTransition`'s reset of the clip held, 0x00A6A2B0), the controller back to idle to set off.
    fn cut_for_a_new_move(&mut self, animation: &mut dyn MovementAnimation<N>) {
        self.clear_transition(animation);
        self.anim.set_mode(Mode::Idle);
        self.set_state(Motion::Idle);
    }

    /// A script's facing ask (`ScriptBackend::SetFacing` 0x00655170 for an active creature), made of the controller
    /// once ([`MovementController::set_desired_facing_once`]) after a move given this frame has set off, so the move
    /// keeps the state as it does in the exe, where the move's start follows the script's call. Where the standing turn
    /// begins, its clip does (`EnterTurnInPlace` 0x00A6AFF0, entered by the anim controller's update in state 4).
    /// Whether a clip began.
    fn take_facing_asked(&mut self, animation: &mut dyn MovementAnimation<N>, asked: Vec3, drawn: bool) -> bool {
        let held_clip = animation.root_motion_clip_held();
        match self.set_desired_facing_once(asked, drawn, held_clip) {
            Some(turn) => {
                let begun = animation.enter_turn_in_place(self, turn);
                self.enter_transition(animation, Kind::Turn, begun)
            }
            None => false,
        }
    }

    /// A standing turn (state 4, `SetDesiredFacing` 0x00A638B0, [`Self::ask_turn`]): the facing asked put to the
    /// controller standing idle; off by more than a degree and free of a root-motion clip, the turn begins, with its
    /// clip out of combat over 30 degrees (`EnterTurnInPlace` 0x00A6AFF0). Whether a clip began.
    fn begin_standing_turn(&mut self, animation: &mut dyn MovementAnimation<N>, drawn: bool) -> bool {
        if self.turning.is_none() {
            return false;
        }
        let held_clip = animation.root_motion_clip_held();
        match self.ask_turn(drawn, held_clip) {
            Some(turn) => {
                let begun = animation.enter_turn_in_place(self, turn);
                self.enter_transition(animation, Kind::Turn, begun)
            }
            None => false,
        }
    }

    /// The path's end (`SetState(3)` by the stop's band, 0x00A643E6, or on the last waypoint, 0x00A644B4): the anim
    /// controller's stop. A start clip under way is let end first while it is locked (its event 23, `MvmtLock`, until
    /// its 24 keeps mode 4 from the stop, `UpdateNoMotion` 0x00A6BCC0); one not locked is cut for the stop by the cuts
    /// after. A path that ends in the frame it sets off plays no stop: the anim controller is still in its idle (mode
    /// 1), where `UpdateNoMotion` enters none, and no start, the state 3 giving no move flags (`Update` 0x00A6BF00).
    /// With a clip its root motion carries the creature the rest of the way; without one the controller's own step puts
    /// it at the path's end (`AdvanceAlongPath` 0x00A63F40). Whether a clip began.
    fn stop_at_paths_end(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        start: Vec3,
        starting: bool,
        setting_off: bool,
        moving: &mut bool,
    ) -> bool {
        let began = !starting && !setting_off && {
            let remaining = self.distance_to_end(start);
            self.enter_stop(animation, remaining)
        };
        if began || starting {
            self.finish_path();
        }
        *moving = self.next < self.path.len();
        began
    }

    /// The anim controller's `UpdateMotion` (0x00A6BD80), run by its `Update` (0x00A6BF00) after the step with a motion
    /// bit in the flags (states 1 and 2, the speed above 0). Each start reads the move direction the step has just left
    /// ([`Self::start_clip`]). Whether a clip began.
    /// - From mode 1 (`SetMode(4)`, `EnterStart` 0x00A6AE30): a run out of combat plays its start by the angle to its
    ///   way; else (a walk, a fight) its cycle.
    /// - A start under way begun again for a run (0x00A6BDB1..0x00A6BDF5): the start clip played less than a quarter
    ///   second and the target speed a run's this frame but not the last, as a walk set off and turned to a run at
    ///   once. With the start held the speed is the target at once (`UpdateSpeed` 0x00A635D0 in mode 4), so the flags
    ///   carry the forward or backward bit (a strafe, +0x6F, holds no start: `EnterStart` ends it at once). `SetMode(4,
    ///   0)` from mode 4: `PlayTransition` (0x00A6A300) clears the clip held (`ClearTransition` 0x00A6A2B0),
    ///   `OnEnterStartMode` (0x00A6B710) forgets the stop clip named and the loops' phase, and `EnterStart` takes the
    ///   run's start by this frame's way.
    fn update_motion(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        start: Vec3,
        pace: f32,
        setting_off: bool,
        start_held: bool,
        previous_target: f32,
    ) -> bool {
        let mut began = false;
        if setting_off || (self.anim.mode().kind() == AnimMode::Idle && self.speed > 0.0) {
            let remaining = self.distance_to_end(start);
            began |= self.enter_start(animation, remaining, pace);
        }
        if start_held
            && let Some(played_ms) = self
                .anim
                .held()
                .filter(|h| h.kind == Kind::Start)
                .map(|h| animation.played_ms(&h.node))
            && restarts_start(played_ms, previous_target, self.anim.target_speed(), self.run_speed)
        {
            self.clear_transition(animation);
            let remaining = self.distance_to_end(start);
            began |= self.enter_start(animation, remaining, pace);
        }
        began
    }

    /// The anim controller's `UpdateNoMotion` (0x00A6BCC0, [`Self::update_no_motion`]) where its `Update` (0x00A6BF00)
    /// finds no motion bit: in states 0 and 3, which give no move flags, with an anim controller. Its standing turn is
    /// the ask before the step, its fade the loops' weights after, its stop from the loops the path's end; the cuts are
    /// here. Whether a clip began.
    /// - A start clip (mode 4) the controller no longer moves under falls to a stop unless the clip has locked it
    ///   (`+0x6E` set by event 23 until event 24): the start is cut where the creature is and the stop clip played
    ///   (`SetMode(8)` -> `EnterStop` 0x00A6AD50, from mode 4). A tap of a key shorter than the clip's first moments is
    ///   a stop, not a whole start.
    /// - A stop or turn clip (mode 8 or 0x10) held while the controller has gone to state 0 (a walk dropped, a turn's
    ///   command ended) is let go for the pause (`SetMode(1)`: `OnEnterIdleMode` 0x00A6B6C0, `ClearTransition`
    ///   0x00A6A2B0 then `EnterIdle` 0x00A6ABF0, whose pause plays only over the movement's own clip).
    fn update_no_motion_cuts(&mut self, animation: &mut dyn MovementAnimation<N>, at: Vec3, moving: &mut bool) -> bool {
        let mode_kind = self.anim.mode().kind();
        if mode_kind == AnimMode::Idle
            || !matches!(self.motion, Motion::Idle | Motion::Stopping)
            || !animation.animated()
        {
            return false;
        }
        let no_motion = self.update_no_motion(&MoveFlags::NONE);
        match (no_motion, mode_kind) {
            (NoMotion::Stop, AnimMode::Transition(Kind::Start)) => {
                let remaining = self.distance_to_end(at);
                let began = self.enter_stop(animation, remaining);
                self.finish_path();
                *moving = false;
                began
            }
            (NoMotion::Idle, AnimMode::Transition(Kind::Stop | Kind::Turn) | AnimMode::Motion) => {
                self.enter_idle_mode(animation);
                false
            }
            _ => false,
        }
    }

    /// The update's tail (0x00A64575..0x00A645FD): a standing turn ends once the frame's `facing` faces it and no
    /// root-motion clip holds the creature or it is not drawn ([`Self::end_turn_when_faced`]); a stop ends once the
    /// anim controller plays no start, stop or turn (its mode's bits 0x1C, `plays_transition`), at once for a creature
    /// not drawn, its `SetDesiredFacing` (0x00A645A1) making its own test of the root-motion clip held: another clip's
    /// (a swing's) holds the turn off ([`Self::end_stop`]).
    fn end_turn_or_stop(&mut self, drawn: bool, root_clip_held: bool, plays_transition: bool, facing: Vec3) {
        self.end_turn_when_faced(drawn, root_clip_held, facing);
        if self.stop_over(drawn, plays_transition) {
            self.end_stop(drawn, root_clip_held);
            // The stop with no clip under it is over: the pause (`EndTransition` 0x00A6BF70, mode 8 to 1).
            self.anim.set_mode(Mode::Idle);
        }
    }

    /// The anim input pushed and the anim controller updated (`UpdateAnimController` 0x00A63CE0, after the step,
    /// whatever clip plays; core's [`Self::update_anim_controller`]): the input's height is the creature's as the
    /// update began, and the combat byte the combat tree's. The loops are weighed by its flags (`ComputeMoveFlags`
    /// 0x00A6A0B0) while no start clip holds them back; the cycles' shares are recorded afresh each frame. A creature
    /// with no anim controller has nothing pushed or weighed.
    fn push_input_and_play_loops(&mut self, animation: &mut dyn MovementAnimation<N>, z: f32, ms: i32) {
        // The cycles weighed by the tree's weights are recorded afresh each frame the controller runs.
        self.anim.move_shares.clear();
        let Some(input) = self.update_anim_controller(animation.animated(), z, self.anim.combat) else {
            return;
        };
        if self.holds(Kind::Start) {
            return;
        }
        animation.play_loops(self, input, compute_move_flags(&input), ms);
    }
}

#[cfg(test)]
mod drop_walk_idle_tests {
    use super::*;

    #[derive(Default)]
    struct Spy {
        enter_start_calls: usize,
        resume_calls: usize,
        cleared: usize,
        enter_idle_calls: usize,
    }

    impl StopClip for Spy {
        fn row_clip(&self, _: i32) -> Option<(Vec3, Option<Vec3>)> {
            None
        }
        fn root_clip(&self) -> Option<(Vec3, Option<Vec3>)> {
            None
        }
    }

    impl MovementAnimation<u32> for Spy {
        fn animated(&self) -> bool {
            true
        }
        fn measures_stop_clip(&self) -> bool {
            false
        }
        fn combat_tree(&self) -> bool {
            true
        }
        fn root_motion_clip_held(&self) -> bool {
            false
        }
        fn played_ms(&self, _: &u32) -> i32 {
            0
        }
        fn enter_start(&mut self, _: &mut MovementController<u32>, _: f32, _: f32) -> Option<Held<u32>> {
            self.enter_start_calls += 1;
            None
        }
        fn enter_stop(&mut self, _: &MovementController<u32>, _: f32) -> Option<Held<u32>> {
            None
        }
        fn enter_turn_in_place(&mut self, _: &MovementController<u32>, _: StandingTurn) -> Option<Held<u32>> {
            None
        }
        fn clear_transition(&mut self, _: &Held<u32>) {
            self.cleared += 1;
        }
        fn resume_loops(&mut self, _: &mut MovementAnimController<u32>, _: bool) {
            self.resume_calls += 1;
        }
        fn enter_idle(&mut self) {
            self.enter_idle_calls += 1;
        }
        fn play_loops(&mut self, _: &mut MovementController<u32>, _: MoveInput, _: MoveFlags, _: i32) {}
    }

    /// HardStop (0x00A6BE10) outside the frame and a clipless stop (0x00A6AD50) both enter idle exactly once.
    /// In particular the controller's stop end at 0x00A6459E must not replay the pause.
    #[test]
    fn stops_enter_idle_once_even_when_the_body_was_not_available() {
        for hard in [false, true] {
            let mut controller = MovementController::<u32>::default();
            controller.set_state(Motion::Moving);
            controller.anim.set_mode(Mode::Motion);
            let mut spy = Spy::default();
            controller.play_mode_enter(&mut spy);
            if hard {
                controller.hard_stop();
                controller.hard_stop();
            } else {
                controller.stop_movement(true);
            }
            let mut frame = Frame {
                ms: 16,
                position: Vec3::ZERO,
                orientation: Vec3::Y,
                ground_normal: Vec3::Z,
                pace: 1.54,
                in_combat: true,
                drawn: true,
                aim: &|_| None,
            };
            for _ in 0..3 {
                controller.update(&mut frame, Some(&mut spy));
                assert_eq!(controller.anim.mode(), &Mode::Idle);
                assert_eq!(spy.enter_idle_calls, 1, "hard stop: {hard}");
            }
        }
    }

    /// Dropping a walk (`drop_walk` -> `Motion::Idle`) while the anim controller is in `Mode::Motion`
    /// must hand the loops back to idle (`enter_idle`) on the next update, and `set_combat(true)`
    /// must NOT silently overwrite `Mode::Motion` with `Mode::Idle` inside `let_go()`.
    #[test]
    fn drop_walk_from_motion_mode_hands_loops_back_to_idle() {
        let mut controller = MovementController::<u32>::default();
        controller.set_state(Motion::Moving);
        controller.speed = 2.0;
        controller.anim.set_mode(Mode::Motion);
        controller.drop_walk();

        let aim = |_: Vec3| None;
        let mut frame = Frame {
            ms: 16,
            position: Vec3::ZERO,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: 2.5,
            in_combat: true,
            drawn: true,
            aim: &aim,
        };
        let mut spy = Spy::default();
        controller.update(&mut frame, Some(&mut spy));
        assert_eq!(controller.anim.mode().kind(), AnimMode::Idle);
        assert_eq!(spy.enter_idle_calls, 1);
    }

    /// `MovementAnimController::let_go` (and `set_combat(true)` calling it) must leave `Mode::Motion`
    /// intact instead of clobbering it to `Mode::Idle`.
    #[test]
    fn let_go_and_set_combat_preserve_motion_mode() {
        let mut anim = MovementAnimController::<u32>::default();
        anim.set_mode(Mode::Motion);
        assert!(anim.let_go().is_none());
        assert_eq!(anim.mode(), &Mode::Motion);
        assert!(anim.set_combat(true).is_none());
        assert_eq!(anim.mode(), &Mode::Motion);
    }

    /// A creature that begins walking while undrawn (`update(&mut frame, None)` -> `Motion::Moving`,
    /// `Mode::Idle`) must invoke `enter_start` and enter `Mode::Motion` on its first drawn frame so
    /// it takes over `MOVEMENT_ANIMATION` instead of sliding in its previous ambient/idle pose.
    #[test]
    fn undrawn_walk_entering_view_enters_motion_mode() {
        let mut controller = MovementController::<u32> {
            path: vec![Vec3::ZERO, Vec3::new(0.0, 10.0, 0.0)],
            next: 1,
            walk_speed: 1.54,
            run_speed: 6.0,
            ..Default::default()
        };
        let aim = |_: Vec3| None;
        let mut undrawn = Frame {
            ms: 100,
            position: Vec3::ZERO,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: 1.54,
            in_combat: false,
            drawn: false,
            aim: &aim,
        };
        controller.update(&mut undrawn, None);
        assert_eq!(controller.motion, Motion::Moving);
        assert_eq!(controller.anim.mode().kind(), AnimMode::Idle);

        let mut drawn = Frame {
            ms: 16,
            position: undrawn.position,
            orientation: controller.orientation,
            ground_normal: Vec3::Z,
            pace: 1.54,
            in_combat: false,
            drawn: true,
            aim: &aim,
        };
        let mut spy = Spy::default();
        controller.update(&mut drawn, Some(&mut spy));
        assert_eq!(spy.enter_start_calls, 1);
        assert_eq!(controller.anim.mode(), &Mode::Motion);
        assert_eq!(spy.resume_calls, 1);

        // Subsequent drawn frames stay in Mode::Motion without re-entering start.
        controller.update(&mut drawn, Some(&mut spy));
        assert_eq!(spy.enter_start_calls, 1);
        assert_eq!(spy.resume_calls, 1);
    }

    #[test]
    fn audit_ai_hidden_controller_skips_animation_update() {
        // UpdateAnimController 0x00A63CE0 requires visibility even when an animation controller exists.
        let mut controller = MovementController::<u32> {
            path: vec![Vec3::ZERO, Vec3::Y * 10.0],
            next: 1,
            walk_speed: 1.54,
            run_speed: 6.0,
            ..Default::default()
        };
        let mut frame = Frame {
            ms: 16,
            position: Vec3::ZERO,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: 1.54,
            in_combat: true,
            drawn: false,
            aim: &|_| None,
        };
        let mut spy = Spy::default();
        controller.update(&mut frame, Some(&mut spy));
        assert_eq!(spy.enter_start_calls, 0);
    }

    #[test]
    fn audit_ai_new_path_before_update_keeps_motion_loops() {
        // RequestStop 0x00A63AC0 followed by SetMoving 0x00A639C0 before the animation update leaves
        // the controller moving. UpdateMotion 0x00A6BD80 does not re-enter Start from MotionMode.
        let mut controller = MovementController::<u32>::default();
        controller.set_state(Motion::Moving);
        controller.anim.set_combat(true);
        controller.anim.set_mode(Mode::Motion);
        controller.speed = 1.54;
        controller.stop_movement(true);
        controller.path = vec![Vec3::ZERO, Vec3::Y * 10.0];
        controller.next = 1;
        let mut frame = Frame {
            ms: 16,
            position: Vec3::ZERO,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: 1.54,
            in_combat: true,
            drawn: true,
            aim: &|_| None,
        };
        let mut spy = Spy::default();
        controller.update(&mut frame, Some(&mut spy));
        assert_eq!(spy.enter_start_calls, 0);
    }

    #[test]
    fn audit_ai_clipless_stop_enters_idle() {
        // EnterStop 0x00A6AD50 without a stop row calls EndTransition 0x00A6BF70, then
        // SetMode 0x00A6BC40 dispatches OnEnterIdleMode 0x00A6B6C0.
        let mut controller = MovementController::<u32>::default();
        controller.anim.set_mode(Mode::Motion);
        let mut spy = Spy::default();
        controller.enter_stop(&mut spy, 0.0);
        assert_eq!(spy.enter_idle_calls, 1);
    }

    #[test]
    fn audit_ai_setting_off_preserves_movement_lock() {
        // OnEnterStartMode 0x00A6B710 leaves the lock alone. OnAnimEvent 0x00A6BFA0 clears it.
        let mut controller = MovementController::<u32>::default();
        controller.anim.start_locked = true;
        controller.set_off();
        assert!(controller.anim.start_locked, "start cleared the movement lock");
    }

    #[test]
    fn audit_ai_stop_transition_survives_root_reset() {
        // OnAnimEvent 0x00A6BFA0 ends a stop on the transition's matching BlendStart or Done.
        // UpdateNoMotion 0x00A6BCC0 leaves StopMode intact in state 3 with neither event.
        let mut controller = MovementController::<u32>::default();
        controller.set_state(Motion::Stopping);
        controller.anim.set_combat(true);
        controller.anim.set_mode(Mode::Transition(Held {
            kind: Kind::Stop,
            row: 42,
            node: 1,
        }));
        let mut frame = Frame {
            ms: 16,
            position: Vec3::ZERO,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: 1.54,
            in_combat: true,
            drawn: true,
            aim: &|_| None,
        };
        let mut spy = Spy::default();
        controller.update(&mut frame, Some(&mut spy));
        assert!(controller.anim.holds(Kind::Stop), "ended without an animation event");
    }

    /// `OnAnimEvent` (0x00A6BFA0) cases 0xB and 0xD: the held clip's own BlendStart or Done unlocks the start and ends
    /// the transition (`EndTransition` 0x00A6BF70, a stop to the pause through `OnEnterIdleMode` 0x00A6B6C0), carried
    /// out at the next update, the stop's state ending with it (0x00A6459E); another clip's event ends nothing.
    #[test]
    fn a_stop_ends_on_its_own_clips_done_or_blend_start() {
        use crate::animation::clip_events::ClipEventKind;
        const STOP_ROW: i32 = 42;
        for kind in [ClipEventKind::AnimationDone, ClipEventKind::BlendStart] {
            let mut controller = MovementController::<u32>::default();
            controller.set_state(Motion::Stopping);
            // The spy's combat tree, set before the stop: the update's `SetCombat` cuts nothing.
            controller.anim.set_combat(true);
            controller.anim.set_mode(Mode::Transition(Held {
                kind: Kind::Stop,
                row: STOP_ROW,
                node: 1,
            }));
            controller.anim.start_locked = true;
            let mut frame = Frame {
                ms: 16,
                position: Vec3::ZERO,
                orientation: Vec3::Y,
                ground_normal: Vec3::Z,
                pace: 1.54,
                in_combat: true,
                drawn: true,
                aim: &|_| None,
            };
            let mut spy = Spy::default();
            controller
                .anim
                .on_anim_event(kind, "", |row| row == STOP_ROW + 1, |_| 0);
            controller.update(&mut frame, Some(&mut spy));
            assert!(controller.anim.holds(Kind::Stop), "{kind:?}: another clip's event");
            assert!(controller.anim.start_locked, "{kind:?}: another clip's event");
            controller.anim.on_anim_event(kind, "", |row| row == STOP_ROW, |_| 0);
            assert!(!controller.anim.start_locked, "{kind:?}");
            controller.update(&mut frame, Some(&mut spy));
            assert_eq!(controller.anim.mode(), &Mode::Idle, "{kind:?}");
            assert_eq!(controller.motion, Motion::Idle, "{kind:?}");
            assert_eq!(spy.enter_idle_calls, 1, "{kind:?}");
            assert_eq!(spy.cleared, 1, "{kind:?}");
        }
    }
}
