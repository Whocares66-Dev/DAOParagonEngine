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
//! What it holds: nothing of its own. The state is the controller's ([`MovementController`]: its state, its path) and its
//! animation controller's ([`MovementAnimController`]: the mode and the clip it plays, the stop clip its clips last named,
//! the start's lock); a step is handed the creature's [`Frame`] and writes the creature's new place and facing into it.
//! Every change of the mode is made here, through [`MovementAnimController::set_mode`], with the enter it runs.
//!
//! What happens, in order ([`MovementController::update`]), for a creature that is drawn:
//! 0. the combat byte taken from the creature's trees: turning it on cuts a start to the loops and a stop or a turn to
//!    the pause;
//! 1. the transition clip whose root motion has run out ends: a start goes on to the loops (or to the stop, where the
//!    path ended under it), a stop or a turn to the pause;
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
pub trait MovementAnimation<N>: StopClip<N> {
    /// Whether the creature has an anim controller at all (an animation player): without one no input is pushed, no
    /// frame with no motion is read and no loop is played (`UpdateAnimController` 0x00A63CE0 tests +0x74 and +0x10).
    fn animated(&self) -> bool;
    /// Whether its clip files and player can say how far a stop clip would carry it ([`StopClip`]).
    fn measures_stop_clip(&self) -> bool;
    /// The anim controller's combat byte (+0x6C): the combat movement tree, in combat with the strafe clips.
    fn combat_tree(&self) -> bool;
    /// Whether the transition clip held is still carried by its root motion; once it is not, the clip has run out or a
    /// stop of its own cut it (the anim controller's Done, `EndTransition` 0x00A6BF70).
    fn transition_carried(&self) -> bool;
    /// `CCObject::IsRootMotionClipHeld` (0x00695670): a clip's root motion holds the creature (any clip's: a swing's too).
    fn root_motion_clip_held(&self) -> bool;
    /// How long the clip on `node` has played, whole milliseconds (`AnimBase::GetAnimationTime` 0x00A5F1E0).
    fn played_ms(&self, node: &N) -> i32;
    /// `EnterStart` (0x00A6AE30): the start clip [`MovementController::start_clip`] names, its translation made the
    /// distance `remaining`, played with its root motion; with none (a walk, a fight) the loops. The clip begun, which
    /// the controller holds as its mode.
    fn enter_start(
        &mut self,
        controller: &mut MovementController<N>,
        remaining: f32,
        target_speed: f32,
    ) -> Option<Held<N>>;
    /// `EnterStop` (0x00A6AD50): the stop clip the controller's clips last named, its translation made the distance
    /// `remaining` (a quarter of its travel at least; whole for a negative one), played with its root motion. The clip
    /// begun.
    fn enter_stop(&mut self, controller: &MovementController<N>, remaining: f32) -> Option<Held<N>>;
    /// `EnterTurnInPlace` (0x00A6AFF0): the turn clip for the turn's angle and side, at the rate that makes it last the
    /// angle over 120 degrees a second, played with its root motion. The clip begun.
    fn enter_turn_in_place(&mut self, controller: &MovementController<N>, turn: StandingTurn) -> Option<Held<N>>;
    /// `ClearTransition` (0x00A6A2B0): the clip `held`, which the controller has just let go of, faded out, and its
    /// root motion dropped.
    fn clear_transition(&mut self, held: &Held<N>);
    /// `EndTransition` to the loops (`OnEnterMotionMode` 0x00A6A830): the gait's cycle taken up where a clip's
    /// `MvmtSetOffset` said (`StartLeafClips` 0x00A69AD0).
    fn resume_loops(&mut self, anim: &mut MovementAnimController<N>, running: bool);
    /// `EnterIdle` (0x00A6ABF0): the pause, where the clip on `over` is still the creature's main clip.
    fn enter_idle(&mut self, over: &N);
    /// The stop over: the pause where the main clip is still one of the move's own (its cycles, its lean, or the
    /// transition clip that ended this frame, `ended`), which would leave the pose where it was.
    fn idle_after_stop(&mut self, controller: &MovementController<N>, ended: Option<&N>);
    /// The loops weighed by the anim input and its flags (`UpdateMotionWeights` 0x00A6B7A0, `UpdateStrafeWeights`
    /// 0x00A6B9B0, `UpdatePlayRate` 0x00A6B5D0) for the frame's `ms`.
    fn play_loops(&mut self, controller: &mut MovementController<N>, input: MoveInput, flags: MoveFlags, ms: i32);
}

/// What a frame's update leaves for the creature's side to place it by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Updated {
    /// Whether the controller had a state to step (`MovementController::Update`'s answer, its `local_11`): the capsule is
    /// moved and the facing set only then.
    pub stepped: bool,
    /// The facing the frame turned to, where it turned.
    pub turned: Option<Vec3>,
    /// Whether a way is left to go after the frame (a path's waypoint or a drive).
    pub moving: bool,
    /// Whether a start, stop or turn clip began this frame: its root motion holds the creature from the next frame, and
    /// this frame's place and turn are dropped.
    pub clip_began: bool,
}

impl<N> MovementController<N> {
    /// One frame's update of the controller (`MovementController::Update` 0x00A644E0), with the drawn creature's
    /// movement animation, or none for a creature not drawn (the controller's byte +0x74 clear).
    pub fn update(&mut self, frame: &mut Frame<'_>, animation: Option<&mut dyn MovementAnimation<N>>) -> Updated {
        match animation {
            Some(animation) => self.update_drawn(frame, animation),
            None => self.update_unanimated(frame),
        }
    }

    /// The update of a creature not drawn: it sets off where it has a way, steps, takes the frame's facing, and ends a
    /// stop or a standing turn with no clip to wait for.
    fn update_unanimated(&mut self, frame: &mut Frame<'_>) -> Updated {
        if self.is_walking() && self.motion != Motion::Moving {
            self.set_off();
        }
        let stepped = self.step_frame(frame, None);
        // The creature's facing is the frame's (the move update's `SetOrientation`).
        self.orientation = frame.orientation;
        // No clip is held for a creature that plays none.
        const NO_CLIP: bool = false;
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

        self.set_combat(animation);
        let ended = self.end_carried_transition(animation, start, drawn, &mut began);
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
        if !moving && self.motion == Motion::Idle {
            began |= self.begin_standing_turn(animation, drawn);
        }

        // The step, as `FollowPath` reads them: a start clip held, and the distance left before the step.
        let starting = self.holds(Kind::Start);
        let remaining = self.distance_to_end(start);
        let stop_clip = animation
            .measures_stop_clip()
            .then_some(&*animation as &dyn StopClip<N>);
        let stepped = self.step_frame(frame, stop_clip);
        let previous_target = self.push_anim_target();

        if stepped.is_some_and(|s| s.stopped) {
            began |= self.stop_at_paths_end(animation, remaining, starting, setting_off, &mut moving);
        }
        if self.motion == Motion::Moving {
            began |= self.update_motion(
                animation,
                remaining,
                frame.pace,
                setting_off,
                start_held,
                previous_target,
            );
        }
        began |= self.update_no_motion_cuts(animation, start, &mut moving);

        let root_clip_held = began || animation.root_motion_clip_held();
        let plays_transition = self.anim.held().is_some();
        let stop_ended = self.end_turn_or_stop(drawn, root_clip_held, plays_transition, frame.orientation);
        if stop_ended {
            animation.idle_after_stop(self, ended.as_ref());
        }
        // Entering idle or stop resets the run's lean controller (0x00A6ABF0, 0x00A6AD50 call 0x00A6E200).
        if matches!(self.motion, Motion::Idle | Motion::Stopping) {
            self.anim.lean.reset();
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

    /// `SetCombat` (0x00A6BE40) from the creature's trees ([`MovementAnimation::combat_tree`]): turned on under a start,
    /// the clip is let go and the loops begin (`SetMode(2)`, `OnEnterMotionMode` 0x00A6A830); under a stop or a turn, the
    /// clip is let go for the pause (`SetMode(1)`, `OnEnterIdleMode` 0x00A6B6C0).
    fn set_combat(&mut self, animation: &mut dyn MovementAnimation<N>) {
        let Some(cut) = self.anim.set_combat(animation.combat_tree()) else {
            return;
        };
        animation.clear_transition(&cut);
        match cut.kind {
            Kind::Start => animation.resume_loops(&mut self.anim, self.running),
            Kind::Stop | Kind::Turn => animation.enter_idle(&cut.node),
        }
    }

    /// `ClearTransition` (0x00A6A2B0) for the clip held: let go, and faded out by the creature's side; with none held
    /// nothing is done (0x00A6A2B8). The mode is the pause until the caller enters another.
    fn clear_transition(&mut self, animation: &mut dyn MovementAnimation<N>) {
        if let Some(held) = self.anim.let_go() {
            self.anim.set_mode(Mode::Idle);
            animation.clear_transition(&held);
        }
    }

    /// The mode a start, stop or turn enters: its clip where one began; else the transition ends at once
    /// (`EndTransition` 0x00A6BF70), a start in the loops and a stop or a turn in the pause. Whether a clip began.
    fn enter_transition(&mut self, kind: Kind, begun: Option<Held<N>>) -> bool {
        let began = begun.is_some();
        let to = match (begun, end_transition(kind)) {
            (Some(held), _) => Mode::Transition(held),
            (None, EndsIn::Motion) => Mode::Motion,
            (None, EndsIn::Idle) => Mode::Idle,
        };
        self.anim.set_mode(to);
        began
    }

    /// `EnterStop` (0x00A6AD50) for the stop clip the clips last named: begun by the creature's side, and the name
    /// forgotten (+0x60 zeroed) whether or not a clip began. Whether one began.
    fn enter_stop(&mut self, animation: &mut dyn MovementAnimation<N>, remaining: f32) -> bool {
        let begun = animation.enter_stop(self, remaining);
        self.anim.stop_row = 0;
        self.enter_transition(Kind::Stop, begun)
    }

    /// `EnterStart` (0x00A6AE30): the start begun by the creature's side, or the loops. Whether a clip began.
    fn enter_start(&mut self, animation: &mut dyn MovementAnimation<N>, remaining: f32, pace: f32) -> bool {
        let begun = animation.enter_start(self, remaining, pace);
        self.enter_transition(Kind::Start, begun)
    }

    /// The transition clip held whose root motion has run out, or which a stop of its own cut, ends (`EndTransition`
    /// 0x00A6BF70): a start goes on to the loops while the controller moves, or to the stop where its path ended under
    /// it (mode 2 with state 3: mode 8); a stop or a turn goes to the pause, a stop ending its state with it. Answers the
    /// node of the clip that ended: the main clip a creature may be left on.
    fn end_carried_transition(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        at: Vec3,
        drawn: bool,
        began: &mut bool,
    ) -> Option<N> {
        if animation.transition_carried() {
            return None;
        }
        let held = self.anim.let_go()?;
        match end_transition(held.kind) {
            EndsIn::Motion if self.motion == Motion::Moving => animation.resume_loops(&mut self.anim, self.running),
            EndsIn::Motion if self.motion == Motion::Stopping => {
                let remaining = self.distance_to_end(at);
                *began = self.enter_stop(animation, remaining);
            }
            // The loops under a controller gone idle fall to the pause (`UpdateNoMotion` 0x00A6BCC0, mode 2 in state 0).
            EndsIn::Motion => {
                self.anim.set_mode(Mode::Idle);
            }
            EndsIn::Idle => {
                if self.motion == Motion::Stopping {
                    // The clip has run out: no clip holds the creature as its stop ends.
                    const NO_CLIP: bool = false;
                    self.end_stop(drawn, NO_CLIP);
                }
                animation.enter_idle(&held.node);
            }
        }
        Some(held.node)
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

    /// A new move cuts a stop or a turn at once: its clip and its root motion (`UpdateMotion` from mode 8 or 0x10 to the
    /// start, `PlayTransition`'s reset of the clip held, 0x00A6A2B0), the controller back to idle to set off.
    fn cut_for_a_new_move(&mut self, animation: &mut dyn MovementAnimation<N>) {
        self.clear_transition(animation);
        self.set_state(Motion::Idle);
    }

    /// A standing turn (state 4, `SetDesiredFacing` 0x00A638B0, [`Self::ask_turn`]): the facing asked put to the
    /// controller standing idle; off by more than a degree and free of a root-motion clip, the turn begins, with its
    /// clip out of combat over 30 degrees (`EnterTurnInPlace` 0x00A6AFF0). Whether a clip began.
    fn begin_standing_turn(&mut self, animation: &mut dyn MovementAnimation<N>, drawn: bool) -> bool {
        let held_clip = animation.root_motion_clip_held();
        match self.ask_turn(drawn, held_clip) {
            Some(turn) => {
                let begun = animation.enter_turn_in_place(self, turn);
                self.enter_transition(Kind::Turn, begun)
            }
            None => false,
        }
    }

    /// The path's end (`SetState(3)` by the stop's band, 0x00A643E6, or on the last waypoint, 0x00A644B4): the anim
    /// controller's stop. A start clip under way is let end first while it is locked (its event 23, `MvmtLock`, until
    /// its 24 keeps mode 4 from the stop, `UpdateNoMotion` 0x00A6BCC0); one not locked is cut for the stop by the cuts
    /// after. A path that ends in the frame it sets off plays no stop: the anim controller is still in its idle (mode 1),
    /// where `UpdateNoMotion` enters none, and no start, the state 3 giving no move flags (`Update` 0x00A6BF00). With a
    /// clip its root motion carries the creature the rest of the way; without one the controller's own step puts it at
    /// the path's end (`AdvanceAlongPath` 0x00A63F40). Whether a clip began.
    fn stop_at_paths_end(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        remaining: f32,
        starting: bool,
        setting_off: bool,
        moving: &mut bool,
    ) -> bool {
        let began = !starting && !setting_off && self.enter_stop(animation, remaining);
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
    ///   second and the target speed a run's this frame but not the last, as a walk set off and turned to a run at once.
    ///   With the start held the speed is the target at once (`UpdateSpeed` 0x00A635D0 in mode 4), so the flags carry the
    ///   forward or backward bit (a strafe, +0x6F, holds no start: `EnterStart` ends it at once). `SetMode(4, 0)` from
    ///   mode 4: `PlayTransition` (0x00A6A300) clears the clip held (`ClearTransition` 0x00A6A2B0), `OnEnterStartMode`
    ///   (0x00A6B710) forgets the stop clip named and the loops' phase, and `EnterStart` takes the run's start by this
    ///   frame's way.
    fn update_motion(
        &mut self,
        animation: &mut dyn MovementAnimation<N>,
        remaining: f32,
        pace: f32,
        setting_off: bool,
        start_held: bool,
        previous_target: f32,
    ) -> bool {
        let mut began = false;
        if setting_off {
            began |= self.enter_start(animation, remaining, pace);
        }
        let played_ms = self
            .anim
            .held()
            .filter(|h| h.kind == Kind::Start)
            .map(|h| animation.played_ms(&h.node));
        if start_held
            && let Some(played_ms) = played_ms
            && restarts_start(played_ms, previous_target, self.anim.target_speed(), self.run_speed)
        {
            self.clear_transition(animation);
            self.anim.enter_start_mode();
            began |= self.enter_start(animation, remaining, pace);
        }
        began
    }

    /// The anim controller's `UpdateNoMotion` (0x00A6BCC0, [`Self::update_no_motion`]) where its `Update` (0x00A6BF00)
    /// finds no motion bit: in states 0 and 3, which give no move flags, with an anim controller. Its standing turn is
    /// the ask before the step, its fade the loops' weights after, its stop from the loops the path's end; the cuts are
    /// here. Whether a clip began.
    /// - A start clip (mode 4) the controller no longer moves under falls to a stop unless the clip has locked it (`+0x6E`
    ///   set by event 23 until event 24): the start is cut where the creature is and the stop clip played (`SetMode(8)` ->
    ///   `EnterStop` 0x00A6AD50, from mode 4). A tap of a key shorter than the clip's first moments is a stop, not a
    ///   whole start.
    /// - A stop or turn clip (mode 8 or 0x10) held while the controller has gone to state 0 (a walk dropped, a turn's
    ///   command ended) is let go for the pause (`SetMode(1)`: `OnEnterIdleMode` 0x00A6B6C0, `ClearTransition`
    ///   0x00A6A2B0 then `EnterIdle` 0x00A6ABF0, whose pause plays only over the movement's own clip).
    fn update_no_motion_cuts(&mut self, animation: &mut dyn MovementAnimation<N>, at: Vec3, moving: &mut bool) -> bool {
        if !animation.animated() || !matches!(self.motion, Motion::Idle | Motion::Stopping) {
            return false;
        }
        let no_motion = self.update_no_motion(&MoveFlags::NONE);
        match (no_motion, self.anim.mode().kind()) {
            (NoMotion::Stop, AnimMode::Transition(Kind::Start)) if animation.transition_carried() => {
                self.clear_transition(animation);
                let remaining = self.distance_to_end(at);
                let began = self.enter_stop(animation, remaining);
                self.finish_path();
                *moving = false;
                began
            }
            (NoMotion::Idle, AnimMode::Transition(Kind::Stop | Kind::Turn)) => {
                if let Some(held) = self.anim.let_go() {
                    animation.clear_transition(&held);
                    animation.enter_idle(&held.node);
                }
                false
            }
            // The loops under a controller gone idle (a walk dropped with no clip held) fall to the pause.
            (NoMotion::Idle, AnimMode::Motion) => {
                self.anim.set_mode(Mode::Idle);
                false
            }
            _ => false,
        }
    }

    /// The update's tail (0x00A64575..0x00A645FD): a standing turn ends once the frame's `facing` faces it and no
    /// root-motion clip holds the creature or it is not drawn ([`Self::end_turn_when_faced`]); a stop ends once the anim
    /// controller plays no start, stop or turn (its mode's bits 0x1C, `plays_transition`), at once for a creature not
    /// drawn, its `SetDesiredFacing` (0x00A645A1) making its own test of the root-motion clip held: another clip's (a
    /// swing's) holds the turn off ([`Self::end_stop`]). Whether a stop ended.
    fn end_turn_or_stop(&mut self, drawn: bool, root_clip_held: bool, plays_transition: bool, facing: Vec3) -> bool {
        self.end_turn_when_faced(drawn, root_clip_held, facing);
        let over = self.stop_over(drawn, plays_transition);
        if over {
            self.end_stop(drawn, root_clip_held);
            // The stop with no clip under it is over: the pause (`EndTransition` 0x00A6BF70, mode 8 to 1).
            self.anim.set_mode(Mode::Idle);
        }
        over
    }

    /// The anim input pushed and the anim controller updated (`UpdateAnimController` 0x00A63CE0, after the step, whatever
    /// clip plays; core's [`Self::update_anim_controller`]): the input's height is the creature's as the update began,
    /// and the combat byte the combat tree's. The loops are weighed by its flags (`ComputeMoveFlags` 0x00A6A0B0) while no
    /// start clip holds them back; the cycles' shares are recorded afresh each frame. A creature with no anim controller has
    /// nothing pushed or weighed.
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
mod tests {
    use super::{MovementAnimation, Updated};
    use crate::ai::movement::anim_controller::{Mode, MovementAnimController};
    use crate::ai::movement::frame_step::{Frame, StopClip};
    use crate::ai::movement::movement_controller::{MovementController, StandingTurn};
    use crate::ai::movement::transition::{Held, Kind};
    use crate::ai::movement::{Motion, MoveFlags, MoveInput};
    use crate::math::Vec3;

    /// Fixture: the pace, metres a second, and a 30 Hz frame, whole milliseconds.
    const PACE: f32 = 2.0;
    const FRAME_MS: i32 = 33;
    /// Fixture: the row of a stop clip a clip's event 25 named (`mov_stoprun`).
    const STOP_ROW: i32 = 74;
    /// Fixture: how far the stop clip carries the creature, metres; a quarter of it is its guard.
    const STOP_TRAVEL: f32 = 1.2;
    /// Fixture: the graph node the test's clips play on.
    const CLIP_NODE: u8 = 7;

    /// No move target: the controller faces its way.
    static NO_TARGET: fn(Vec3) -> Option<Vec3> = |_| None;

    /// A drawn creature's movement animation with or without a stop clip: what the controller's update asked of it.
    #[derive(Default)]
    struct Clips {
        /// It has a stop clip for the row named.
        stop_clip: bool,
        /// The root motion of the clip held still carries the creature.
        carried: bool,
        /// The distances the stops and starts were entered with, and the pauses entered.
        stops: Vec<f32>,
        starts: Vec<f32>,
        idles: usize,
        cleared: usize,
    }

    impl StopClip<u8> for Clips {
        fn stop_trigger_guard(&self, _: &MovementController<u8>) -> f32 {
            if self.stop_clip { STOP_TRAVEL / 4.0 } else { 0.0 }
        }
        fn stop_clip_travel_left(&self, _: &MovementController<u8>) -> f32 {
            if self.stop_clip { STOP_TRAVEL } else { 0.0 }
        }
    }

    impl MovementAnimation<u8> for Clips {
        fn animated(&self) -> bool {
            true
        }
        fn measures_stop_clip(&self) -> bool {
            true
        }
        fn combat_tree(&self) -> bool {
            false
        }
        fn transition_carried(&self) -> bool {
            self.carried
        }
        fn root_motion_clip_held(&self) -> bool {
            self.carried
        }
        fn played_ms(&self, _: &u8) -> i32 {
            0
        }
        fn enter_start(&mut self, _: &mut MovementController<u8>, remaining: f32, _: f32) -> Option<Held<u8>> {
            self.starts.push(remaining);
            None
        }
        fn enter_stop(&mut self, controller: &MovementController<u8>, remaining: f32) -> Option<Held<u8>> {
            self.stops.push(remaining);
            if !self.stop_clip || controller.anim.stop_row() != STOP_ROW {
                return None;
            }
            self.carried = true;
            Some(Held {
                kind: Kind::Stop,
                row: STOP_ROW,
                node: CLIP_NODE,
            })
        }
        fn enter_turn_in_place(&mut self, _: &MovementController<u8>, _: StandingTurn) -> Option<Held<u8>> {
            None
        }
        fn clear_transition(&mut self, _: &Held<u8>) {
            self.cleared += 1;
            self.carried = false;
        }
        fn resume_loops(&mut self, _: &mut MovementAnimController<u8>, _: bool) {}
        fn enter_idle(&mut self, _: &u8) {
            self.idles += 1;
        }
        fn idle_after_stop(&mut self, _: &MovementController<u8>, _: Option<&u8>) {}
        fn play_loops(&mut self, _: &mut MovementController<u8>, _: MoveInput, _: MoveFlags, _: i32) {}
    }

    /// A run along +y to `end`, set off from the origin, its last clip having named the stop clip.
    fn running_to(end: Vec3) -> MovementController<u8> {
        let mut w = MovementController {
            path: vec![Vec3::ZERO, end],
            next: 1,
            ..Default::default()
        };
        w.set_off();
        w.anim.set_mode(Mode::Motion);
        w.anim.stop_row = STOP_ROW;
        w.speed = PACE;
        w
    }

    fn update(w: &mut MovementController<u8>, at: Vec3, clips: &mut Clips) -> (Updated, Vec3) {
        let mut frame = Frame {
            ms: FRAME_MS,
            position: at,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: PACE,
            in_combat: false,
            drawn: true,
            aim: &NO_TARGET,
        };
        let updated = w.update(&mut frame, Some(clips));
        (updated, frame.position)
    }

    /// `FollowPath` (0x00A64350) then `EnterStop` (0x00A6AD50): a run whose stop clip would carry it farther than its
    /// path has left stops there, and its stop clip is scaled to the distance left as the frame began (the anim input's
    /// +0x130, `DistanceToEnd` before the step); the clip holds the creature, the path is done, and the stop goes on while
    /// the clip plays (the mode's bits 0x1C, 0x00A64589). Once its root motion has run out (`EndTransition` 0x00A6BF70)
    /// the stop ends and the pause is entered.
    #[test]
    fn a_runs_stop_clip_carries_it_from_where_the_frame_began_and_the_stop_ends_with_the_clip() {
        let end = Vec3::new(0.0, 1.0, 0.0);
        let start = Vec3::new(0.0, 0.1, 0.0);
        let mut w = running_to(end);
        let mut clips = Clips {
            stop_clip: true,
            ..Default::default()
        };
        let (updated, _) = update(&mut w, start, &mut clips);
        assert!(updated.clip_began && !updated.moving);
        assert_eq!(clips.stops, vec![w.distance_to_end(start)]);
        assert_eq!(
            (w.motion, w.anim.stop_row()),
            (Motion::Stopping, 0),
            "the stop clip named is forgotten"
        );

        let (updated, _) = update(&mut w, start, &mut clips);
        assert!(!updated.clip_began);
        assert_eq!(w.motion, Motion::Stopping, "the clip still plays");

        clips.carried = false;
        update(&mut w, end, &mut clips);
        assert_eq!(w.motion, Motion::Idle);
        assert_eq!((w.anim.held(), clips.idles), (None, 1));
        assert_eq!(w.anim.mode(), &Mode::Idle);
    }

    /// `EnterStop` (0x00A6AD50) with no clip for the row (`GetTransitionClipId` 0 or `PlayTransition` 0x00A6A300 finding
    /// none) forgets the stop clip named all the same (+0x60 zeroed at 0x00A6AE1F, after `EndTransition`); no clip plays,
    /// so the stop ends in the update that began it (0x00A64589).
    #[test]
    fn a_stop_with_no_clip_forgets_the_stop_clip_named_and_ends_at_once() {
        let mut w = running_to(Vec3::new(0.0, 0.05, 0.0));
        let mut clips = Clips::default();
        let (updated, _) = update(&mut w, Vec3::ZERO, &mut clips);
        assert!(!updated.clip_began);
        assert_eq!(clips.stops.len(), 1);
        assert_eq!((w.motion, w.anim.stop_row()), (Motion::Idle, 0));
        assert_eq!(w.anim.mode(), &Mode::Idle, "a stop with no clip falls to the pause");
    }

    /// A new way given while the stop clip plays cuts it at once (`UpdateMotion` from mode 8, `ClearTransition`
    /// 0x00A6A2B0) and the controller sets off again in that update, its start entered after the step with the distance
    /// left as the update began (`EnterStart` 0x00A6AE30 from mode 1).
    #[test]
    fn a_new_way_cuts_the_stop_clip_and_sets_off_in_the_same_update() {
        let mut w = running_to(Vec3::new(0.0, 0.5, 0.0));
        let mut clips = Clips {
            stop_clip: true,
            ..Default::default()
        };
        update(&mut w, Vec3::ZERO, &mut clips);
        assert!(w.anim.held().is_some());

        let far = Vec3::new(0.0, 5.0, 0.0);
        w.path = vec![Vec3::ZERO, far];
        w.next = 1;
        let (updated, _) = update(&mut w, Vec3::ZERO, &mut clips);
        assert_eq!((clips.cleared, w.anim.held()), (1, None));
        assert_eq!(w.anim.mode(), &Mode::Motion, "no start clip: the loops at once");
        assert_eq!(w.motion, Motion::Moving);
        assert!(updated.moving);
        assert_eq!(clips.starts, vec![far.y]);
    }

    /// A creature not drawn (no movement animation) ends its stop in the update the path ends in, whatever its clips
    /// named: `Update` 0x00A644E0 tests the byte +0x74 (0x00A64580) before the anim controller's mode.
    #[test]
    fn a_creature_not_drawn_stops_at_its_paths_end_in_one_update() {
        let mut w = running_to(Vec3::new(0.0, 0.05, 0.0));
        let mut frame = Frame {
            ms: FRAME_MS,
            position: Vec3::ZERO,
            orientation: Vec3::Y,
            ground_normal: Vec3::ZERO,
            pace: PACE,
            in_combat: false,
            drawn: false,
            aim: &NO_TARGET,
        };
        let updated = w.update(&mut frame, None);
        assert!(updated.stepped && !updated.clip_began);
        assert_eq!(w.motion, Motion::Idle);
        assert_eq!(frame.position, Vec3::new(0.0, 0.05, 0.0));
    }
}
