//! A creature's movement controller (`MovementController`, the creature's +0xA30) as the app's walker holds it: its
//! state, its path and where it is along it, its speeds, the orientation it turns (the creature's +0x130 as the
//! controller's frame copies it, `MovementController::Update` 0x00A644E0 at +0x10 of its frame), the desired facing it
//! turns toward (+0x8C), its move direction (+0x7C), and the clip a transition holds. The app's `Walker` is this state
//! and its Bevy handles (the walk, pause, run and lean clips' nodes, the strafe leaves); `N` is the animation graph's
//! node the held clip plays on, `()` where no graph is.
//!
//! Values are held as the exe holds them: the orientation and every facing the controller turns toward are vectors on
//! the ground (`Vector3::ToAngle` 0x004EE570 reads their bearing, `Vector3::FromAngle` 0x004EAE30 makes one from a
//! bearing), not angles; the app converts to Bevy's rotation only where it writes the `Transform`.
use super::Motion;
use super::anim_controller::MovementAnimController;
use super::controller::Slide;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::math::{Vec2, Vec3};

mod animation;
mod path;
mod steering;
mod turning;

pub use turning::StandingTurn;

#[cfg(test)]
mod facing_asked_once_tests;
#[cfg(test)]
mod hard_stop_tests;
#[cfg(test)]
mod move_weight_tests;
#[cfg(test)]
mod on_anim_event;
#[cfg(test)]
mod on_enter_idle_mode_tests;
#[cfg(test)]
mod start_restart_tests;
#[cfg(test)]
mod update_anim_controller_tests;

/// The controller's state for one creature. The fields the exe has are named with their offsets; the rest are Paragon's
/// bookkeeping of what the exe keeps elsewhere, each said where.
#[derive(Clone, Debug)]
pub struct MovementController<N = ()> {
    /// The path's points, the creature's start first (`MovementPath`, `[creature+0xA40]`'s waypoints).
    pub path: Vec<Vec3>,
    /// The waypoint walked to next.
    pub next: usize,
    /// The speed it walks at (apr_base's `Game_WalkSpeed` for its appearance) and the speed its walk cycle covers at
    /// its own rate (`Anim_WalkSpeed`).
    pub walk_speed: f32,
    pub clip_speed: f32,
    /// #34: the speed it runs at (apr_base's `Game_RunSpeed`) and the speed the run cycle covers (`Anim_RunSpeed`).
    pub run_speed: f32,
    pub run_clip_speed: f32,
    /// Its movement animation controller (`MovementAnimController`, held at +0x70): what its body plays as it moves.
    pub anim: MovementAnimController<N>,
    /// Whether its move now runs.
    pub running: bool,
    /// Its speed now (+0xE0).
    pub speed: f32,
    /// The speed it is asked to go at (+0xE4, `GetSpeed` 0x00A63120): written by `UpdateSpeed` (0x00A635D0) each frame
    /// it follows a way, zeroed by `SetState` 0 and 3 (0x00A63800), kept in the other frames. The anim controller's
    /// input takes it (`PushAnimInput` 0x00A63520, input +0x58).
    pub target_speed: f32,
    /// Its orientation vector: the creature's +0x130, which the controller's frame copies (+0x10 of the frame,
    /// `MovementController::Update` 0x00A644E0) and turns (`TurnTowardMovement` 0x00A63B20), and the creature takes
    /// back (`CCObject::SetOrientation` 0x00694CE0). On the ground and unit as the controller writes it; the
    /// constructor's is (0, 1, 0) (0x006999E8).
    pub orientation: Vec3,
    /// The facing a caller asks the controller to take standing, held until the controller is idle and free to take it:
    /// the `TurnToward` sub-action's vector 0 (0x007A51F0, which asks `SetDesiredFacing` on each run), a conversation's
    /// turn, the camera latch's, a stop that left the creature off its desired facing ([`Self::end_stop`]). Not the
    /// controller's own field: each frame the controller stands idle it is asked of `SetDesiredFacing`
    /// ([`Self::ask_turn`]), which writes [`Self::desired_facing`] and, off by more than a degree, begins the standing
    /// turn (state 4); faced, it is dropped.
    pub turning: Option<Vec3>,
    /// Its state (`MovementController` +0xF0).
    pub motion: Motion,
    /// The slide its controller carries on ground too steep to stand on (creature+0x788).
    pub slide: Slide,
    /// Where its controller's capsule stands (its feet) when that is not where the creature is, with the creature's
    /// place it belongs to: after a step that found no ground the creature keeps its z and the capsule is snapped
    /// (0x006B2220, 0x006B1790); the next step starts from the capsule while the creature is still there.
    pub capsule: Option<(Vec3, Vec3)>,
    /// A stop asked of a walk under way ([`Self::stop_movement`]) whose stop clip the walk system has yet to play
    /// (`FollowPath`'s `EnterStop` 0x00A6AD50 is the engine's, run in the controller's update).
    pub stop_pending: bool,
    /// Whether the keys drive it (`MovementController` +0xF4, `CCCreature` +0xB24): set by the drive sub-action
    /// (`CSSubActionHandler::Drive`, 0x007A8E77) for the controlled creature, cleared by `SetState(0)` (0x00A63854,
    /// [`Self::set_state`]) and by the move update where its path has no waypoint or the controller is idle
    /// (`CSSubActionHandler::MoveUpdate`, 0x007A937D). Its readers: `PlayerSteering::Update` (0x00764150) and
    /// `StopIfNoInput` (0x00763C90) stop a drive only while it is set, `PlayerSteering::Reset` (0x00763830) likewise,
    /// and `MovementController::Update` (0x00A644E0) steps along the desired direction where it is set, along the path
    /// where it is not (the steering's one-metre waypoint stands in for that step: the app's movement/steer.rs).
    pub driven: bool,
    /// The direction the drive gave the controller (`SetDesiredDirection` 0x007A23C0, +0x7C: a unit vector in the
    /// game's x and y, from `Drive` 0x007A8C20), which `MovementController::StepPosition` (0x00A63D50) steps along
    /// while the creature is driven and moving: the drive has no path. Dropped with the stop (state 3 steps nothing).
    pub desired: Option<Vec2>,
    /// The creature its controller faces and strafes toward (`MovementController` +0xD0 moveTargetId with +0xF8
    /// hasMoveTarget): set and cleared by `IsWithinCombatApproachRange` (`crate::ai::strafe::within_approach_range`)
    /// for the drive and a move's walk, cleared with the controller's idle (`SetState(0)` calls `ClearMoveTarget`,
    /// 0x00A63841). Only a creature with the strafe clips takes one.
    pub move_target: Option<u32>,
    /// The controller's move direction (`MovementController` +0x7C, a unit vector over the ground, zero before it has
    /// one): the path follower's blended heading (`AdvanceAlongPath` 0x00A63F40, stored by `FollowPath` 0x00A64350) or
    /// the drive's desired direction (`SetDesiredDirection` 0x007A23C0). Blended into by the next frame's.
    pub move_dir: Vec2,
    /// The desired facing (+0x8C, `SetDesiredFacing` 0x00A638B0: a unit vector on the ground, zero for none): the one
    /// facing the controller turns toward (`TurnTowardMovement` 0x00A63B20 reads it in every state but idle). The path
    /// follower sets it each step (`FollowPath` 0x00A64350), the drive gives it, a standing turn's ask writes it; a
    /// stop (`RequestStop` 0x00A63AC0) and the walk's drop (`DropWalk` 0x006A2A20) leave it, so the stop turns on
    /// toward where the walk was going and its end asks it again ([`Self::end_stop`]).
    pub desired_facing: Vec3,
    /// The first point (the creature's start) of the path the follower last stepped along: a different one is a path
    /// new to the follower, whose first call (`NextWaypoint` 0 with the flag at +8 clear) takes the aim whole, not
    /// blended.
    pub followed: Option<Vec3>,
    /// The slope factor of the last frame the controller stepped (`MovementController` +0xD8, `SlopeFactor` 0x00A63450,
    /// reset to 1 at each call, so cut only while it runs in state 2 out of combat); kept in the other states, where
    /// the anim input still multiplies the speed by it (`PushAnimInput` 0x00A63520). None: not yet computed, 1.
    pub slope: Option<f32>,
    /// Its path's search between RequestPath's calls (the path object at `[creature+0xA40]`, [`PathSearch`]): kept
    /// while it answers, cleared with the path ([`Self::stop_movement`]).
    pub search: Option<PathSearch>,
    /// The model's level of detail when it was last built (`MovementController` +0x2C, the params' +0xC, which
    /// `CCCreature::SetupMovementPath` 0x006A2A40 writes at 0x006A2AB5 from the model holder's level, called at the end
    /// of `CCCreature::BuildModel` 0x006BDC70 and by `CCCreature::SetLocation` 0x006B6BC0): the path search's far-goal
    /// byte asks it ([`crate::game::approach::goal_far_from_camera_focus`]). None is the holder's -1
    /// (`AnimBase::AnimBase` 0x00A60C7C), the level a holder has until a band pass gives it one: a creature's first
    /// figure is built with its spawn, before the app's band pass has run for it. A figure built again takes the level
    /// its band draws then.
    pub model_lod: Option<i32>,
    /// A stamp placement asked by [`Self::stop_movement`] (`CCCreature::StopMovement` 0x006A9430 calls
    /// `CCCreature::PlaceObstacle` 0x006A3BC0 at its end) and not yet carried out. Paragon's own: the exe places at
    /// once, the stamps' sync ([`crate::ai::movement::creature_stamps`]) once a frame, in the state the stop left
    /// ([`crate::ai::pathfinding::CreatureStamp::placed_again`]).
    pub obstacle_due: bool,
    /// One call of `SetDesiredFacing` (0x00A638B0) made from outside the update and not yet carried out: a script's
    /// SetFacing, SetFacingPosition or SetFacingObject on an active creature (the facing apply 0x00655170), handed on
    /// by the host from the creature's `facing_asked`. The next update makes the call once, in the state it finds
    /// ([`Self::set_desired_facing_once`]), and forgets it: unlike [`Self::turning`] it is not asked again where the
    /// controller was not free to turn.
    pub facing_asked: Option<Vec3>,
}

impl<N> Default for MovementController<N> {
    fn default() -> Self {
        Self {
            path: Vec::new(),
            next: 0,
            walk_speed: 0.0,
            clip_speed: 0.0,
            run_speed: 0.0,
            run_clip_speed: 0.0,
            anim: MovementAnimController::default(),
            running: false,
            speed: 0.0,
            target_speed: 0.0,
            // `CCObject::CCObject`'s orientation (0x006999E8).
            orientation: Vec3::Y,
            turning: None,
            motion: Motion::Idle,
            slide: Slide::default(),
            capsule: None,
            stop_pending: false,
            driven: false,
            desired: None,
            move_target: None,
            move_dir: Vec2::ZERO,
            desired_facing: Vec3::ZERO,
            followed: None,
            slope: None,
            search: None,
            model_lod: None,
            obstacle_due: false,
            facing_asked: None,
        }
    }
}

impl<N> MovementController<N> {
    /// `MovementController::SetState` (0x00A63800): the state, and with it 0 (idle) the drive over (0x00A63854: +0xF4
    /// cleared), the move target cleared (`ClearMoveTarget`) and the speed and the target speed zeroed (+0xE0, +0xE4,
    /// 0x00A6383F); with 3 (stopping) the target speed zeroed. A state equal to the current one changes nothing at all
    /// (the compare and return at 0x00A6380D). Every change of `motion` goes through here, so the flag never outlives
    /// the state it belongs to. Answers whether the state changed.
    pub fn set_state(&mut self, to: Motion) -> bool {
        if to == self.motion {
            return false; // CMP state,[+0xF0] / JZ at 0x00A6380D
        }
        self.motion = to;
        // The anim controller told the state (`MovementAnimController::SetState` 0x00A69C90, called at 0x00A63820).
        if to != Motion::Idle {
            self.anim.active = true;
        }
        match to {
            Motion::Idle => {
                self.driven = false;
                self.clear_move_target();
                self.speed = 0.0;
                self.target_speed = 0.0;
            }
            Motion::Stopping => self.target_speed = 0.0,
            Motion::Moving | Motion::Turning => {}
        }
        true
    }

    /// `MovementController::SetMoving` (0x00A639C0) enters state 1 or 2 when a drive or a path request
    /// starts movement. A path can outlive this state, including across a hard stop.
    pub fn set_moving(&mut self, run: bool) {
        self.running = run;
        self.set_state(Motion::Moving);
        self.stop_pending = false;
        self.turning = None;
    }

    /// `MovementController::ClearMoveTarget` (0x00742D30): no move target (+0xD0 = -1, +0xF8 = 0), whether or not it
    /// had one; nothing else of the controller changes. The point it zeroes (+0xC0..+0xC8) is zero whatever sets the
    /// target (`SetMoveTarget` 0x007A3400 zeroes it too), and the aim byte (+0xF7) goes with the target.
    pub fn clear_move_target(&mut self) {
        self.move_target = None;
    }

    /// `MovementController::SetMoveTarget` (0x007A3400): the object `target` is the move target (+0xD0, +0xF8 = 1), in
    /// place of any it had; nothing else of the controller changes. The id -1
    /// ([`crate::scripting::value::OBJECT_INVALID`]) changes nothing: the target it had, or none, stays (CMP and JZ at
    /// 0x007A3404).
    ///
    /// Not carried: the point it zeroes (+0xC0..+0xC8), which is zero whatever sets the target (`ClearMoveTarget`
    /// zeroes it too) and has no field here; and the aim byte (+0xF7: aim at the target's strike point, not its
    /// position), which is 1 from both callers that set a target here (`Drive` pushes 1 at 0x007A8EF4, `MoveUpdate` at
    /// 0x007A9427), so [`crate::ai::strafe::aim_point`] aims at the strike point. Its third caller,
    /// `CSSubActionHandler::TurnToward` (0x007A5345, the one that passes -1 for a turn to a point and 0 for an owner
    /// with a ranged weapon), sets no move target in Paragon: [`crate::game::carrier::turn_to_face`] gives the
    /// controller the way to that same point each run ([`crate::game::combat::attack::turn_toward::turn_goal`] chooses
    /// the strike point or the position by the same ranged test), and its call is that function's to port.
    fn set_move_target(&mut self, target: u32) {
        if target == crate::scripting::value::OBJECT_INVALID {
            return;
        }
        self.move_target = Some(target);
    }

    /// The approach range's answer (`IsWithinCombatApproachRange` 0x006A8380,
    /// [`crate::ai::strafe::within_approach_range`]) as the drive (0x007A8EEC) and the move update (0x007A941F) carry
    /// it out: its target is set as the move target ([`Self::set_move_target`]), none clears it
    /// ([`Self::clear_move_target`]).
    pub fn take_move_target(&mut self, target: Option<u32>) {
        match target {
            Some(target) => self.set_move_target(target),
            None => self.clear_move_target(),
        }
    }

    /// The creature's movement state byte (+0xB20) as `UpdateMovementSoundState` (0x006AD8F0) reads it: 0 standing, 1
    /// walking, 2 running, 3 stopping, 4 a standing turn (DAOLib dev/AUDIO.md and PATHFINDING.md: "1 (walk) or 2
    /// (run)", 0x006A3BDA). A walk with a way to go but no step yet counts as under way, as `SetMoving` makes it at
    /// once.
    pub fn sound_state(&self) -> u8 {
        // The states 0 to 4 of 0x006AD8F0's switch.
        match self.motion {
            Motion::Idle => 0,
            Motion::Moving => 1 + u8::from(self.running),
            // The controller's state 3 (`MovementController::RequestStop` 0x00A63AC0 calls `SetState` 0x00A63800 with
            // it, `PUSH 0x3` at 0x00A63ADD; 0x006AD8F0's case 3 takes the gait to 0).
            Motion::Stopping => 3,
            // 0x006AD8F0's case 4.
            Motion::Turning => 4,
        }
    }

    /// `CCCreature::StopMovement` (0x006A9430): the path dropped (`MovementPath::Clear` 0x00A62F30,
    /// [`Self::clear_path`]) and, with `request_stop` (StopMovement(true)), `MovementController::RequestStop`
    /// (0x00A63AC0): a state 1 or 2 goes to 3, a 4 to 0. A walk's stop clip is then played by the walk system
    /// (`stop_pending`), a standing turn simply ends. Last, with either argument, `CCCreature::PlaceObstacle`
    /// (0x006A3BC0, called at 0x006A9455) places the creature's stamp again in the state the stop leaves:
    /// [`Self::obstacle_due`], which the app's stamp system carries out.
    pub fn stop_movement(&mut self, request_stop: bool) {
        self.clear_path();
        self.obstacle_due = true;
        if request_stop {
            self.request_stop();
        }
    }

    /// The transition requested by MovementController::RequestStop (0x00A63AC0), also
    /// read by the host before it delivers a pending command end to this controller.
    pub fn stop_transition(&self) -> Option<Motion> {
        match self.motion {
            Motion::Moving => Some(Motion::Stopping),
            Motion::Turning => Some(Motion::Idle),
            Motion::Idle | Motion::Stopping => None,
        }
    }

    /// EndShared calls RequestStop directly, retaining the path and any pending obstacle update.
    pub(crate) fn request_stop(&mut self) {
        match self.stop_transition() {
            Some(Motion::Stopping) => {
                self.stop_at_end();
                self.stop_pending = self.anim.held().is_none();
            }
            Some(Motion::Idle) => {
                self.set_state(Motion::Idle);
                self.turning = None;
            }
            _ => {}
        }
    }

    /// `CCCreature::DropWalk` (0x006A2A20): the path cleared (`MovementPath::Clear`) and `SetState(0)`, the speed
    /// zeroed with it (0x00A6383F). Unlike [`Self::stop_movement`] it asks for no stop clip: a stop asked before it
    /// (state 3, `stop_pending`) is gone, and the anim controller, finding the state 0, settles to its idle
    /// (`UpdateNoMotion` 0x00A6BCC0, [`Self::update_no_motion`]): a stop or turn clip under way is let go for the
    /// pause, a start not locked drops to a stop, which the next frame lets go likewise. It places no stamp (no
    /// `PlaceObstacle` call; `SetState` does no stamp work). Its callers read: a PlayAnimation's set-up (0x007A4636),
    /// `Conjure` (0x007A6728), and the move commands' end handlers (0x00746D7D, 0x00746DED: a move that did not end in
    /// success; `CommandEnd::drop_walk` says which). The turn's end (0x00746E10) is no caller: it sets the state 0
    /// itself ([`Self::turn_end`]) and leaves the path; a carrier letting a cleared turn go takes this in place of a
    /// stop all the same, since that state 0 asks no stop clip either.
    pub fn drop_walk(&mut self) {
        self.clear_path();
        // `SetState(0)` (CALL from 0x006A2A20) zeroes the speed and clears the move target only where the state changes
        // (0x00A6380D): a move target set while idle is kept.
        self.set_state(Motion::Idle);
        self.stop_pending = false;
        self.turning = None;
    }

    /// `MovementController::HardStop` (0x00A63AF0): the controller idle at once, with no clip of its own left.
    /// `SetState(0)` where the state is not 0 already (0x00A63AF3; [`Self::set_state`], which also clears the drive,
    /// the move target and the speeds); then the animation controller's `HardStop` (0x00A6BE10, the tail jump at
    /// 0x00A63B0B): `SetMode(1, 0)` where its mode is not 1 already (0x00A6BE13: idle, whose `OnEnterIdleMode`
    /// 0x00A6B6C0 resets the lean, `EnterIdle` 0x00A6ABF0 -> `LeanController::Reset` 0x00A6E200, and lets the held
    /// start, stop or turn clip go, `ClearTransition` 0x00A6A2B0), `ZeroTreeWeights` (0x00A69CF0) and `StopLeafClips`
    /// (0x00A69AA0). No stop clip is asked, and a standing turn asked is dropped with the state. The run is over with
    /// the state: the exe's run is its state 2 (the byte +0xF6, 1 in that state alone, 0x00A63883), which
    /// [`Motion::Moving`] holds with [`Self::running`]. The path is not touched (`MovementPath` is not the
    /// controller's), nor the stop row named (+0x60), the start's lock (+0x6E) or the desired facing (+0x8C). The app
    /// ends the held clip's root motion (`RootMotion::Reset`, 0x00A6A2D2). The pause over the movement tree
    /// (0x00A6AC81) is requested through the animation controller's mode change.
    /// The leaf clips' byte +0x6D and the animation
    /// controller's absence (+0x70 null, 0x00A63B06) have nothing here to stand for them.
    pub fn hard_stop(&mut self) {
        self.set_state(Motion::Idle);
        // No state but 2 runs (+0xF6, 0x00A63848).
        self.running = false;
        self.stop_pending = false;
        self.turning = None;
        self.facing_asked = None;
        self.anim.hard_stop();
    }

    /// The soft flag `CCCreature::PlaceObstacle` (0x006A3BC0) gives the stamp it places: the creature's movement state
    /// (+0xB20) 1 or 2, walking or running (`CMP [ESI+0xB20], 2` / `1`, 0x006A3BDA), as [`Self::motion`] records it.
    /// Stopping (3), turning (4) and standing (0) place a hard one.
    pub fn stamps_soft(&self) -> bool {
        self.motion == Motion::Moving
    }

    /// `SetState(3)` at the path's end, by the stop's band (0x00A643E6) or `AdvanceAlongPath`'s done (0x00A644B4):
    /// `target_speed` is zeroed while `speed` stays until the next `MovementController::Update` (0x00A644E0) in state
    /// 3; the desired facing (+0x8C) stays, which the fast turn turns to while it stops.
    pub fn stop_at_end(&mut self) {
        self.set_state(Motion::Stopping);
    }

    /// Whether the stop is over (`MovementController::Update` 0x00A644E0, state 3, 0x00A64575..0x00A6458D), after the
    /// anim controller's update: in state 3 with the byte +0x74 clear (`drawn`, 0x00A64580), or the anim controller's
    /// mode (+0x54) out of its start, stop and turn (the bits 0x1C: start 4, stop 8, turn 0x10; `TEST [EAX+0x54], 0x1C`
    /// at 0x00A64589: `transition_held` false: its mode holds the clip it plays). The caller then ends it
    /// ([`Self::end_stop`]); a creature not drawn ends its stop at once, its stop clip held or not.
    pub fn stop_over(&self, drawn: bool, transition_held: bool) -> bool {
        self.motion == Motion::Stopping && (!drawn || !transition_held)
    }

    /// The stop's end (`MovementController::Update` 0x00A644E0, state 3, once the anim controller has left its stop):
    /// `SetState(0)`, then `SetDesiredFacing` (0x00A638B0) of its own desired facing (+0x8C), which from idle begins a
    /// standing turn where the stop left the creature off it by more than [`super::TURN_ANGLE`]. The turn is asked
    /// ([`Self::turning`]), so the next frame begins it with its clip ([`Self::ask_turn`]), as the anim controller
    /// enters it on its next update (`UpdateAnimController` ran before this tail).
    pub fn end_stop(&mut self, drawn: bool, root_clip_held: bool) {
        self.set_state(Motion::Idle);
        let asked = super::set_desired_facing(self.desired_facing, self.orientation, true, drawn, root_clip_held);
        if let super::DesiredFacing::Turn(desired) = asked {
            self.turning = Some(desired);
        }
    }

    /// `MovementController::IsMoving` (0x00A630E0): false at once for a controller that is off (the byte +0x75 clear,
    /// 0x00A630E4: `enabled` false, a creature a conversation or a cutscene has bound,
    /// [`crate::world::World::movement_enabled`]). Else the state not 0 (the byte +0x76 `SetState` 0x00A63800 keeps,
    /// 0x00A6382D), or, with an anim controller (+0x70) and the byte +0x74 set (`drawn`, `CCCreature::SetVisible`), the
    /// anim controller still active ([`MovementAnimController::is_active`], its +0x70, 0x00A630F9): a creature gone
    /// idle whose movement tree has not yet faded. The two bytes ORed hold 0 or 1 alone (`SETNZ` at 0x00A6382D; 1 at
    /// 0x00A69CAA, 0 at 0x00A69E1F and 0x00A69F5B), so the answer is the 1 `SnapToGround` compares with (0x006B1840).
    pub fn is_moving(&self, enabled: bool, drawn: bool) -> bool {
        enabled && (self.motion != Motion::Idle || (drawn && self.anim.active))
    }
}
