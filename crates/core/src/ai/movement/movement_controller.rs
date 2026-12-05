//! A creature's movement controller (`MovementController`, the creature's +0xA30) as the app's walker holds it: its state,
//! its path and where it is along it, its speeds, the orientation it turns (the creature's +0x130 as the controller's
//! frame copies it, `MovementController::Update` 0x00A644E0 at +0x10 of its frame), the desired facing it turns toward
//! (+0x8C), its move direction (+0x7C), and the clip a transition holds. The app's `Walker` is this state and its Bevy
//! handles (the walk, pause, run and lean clips' nodes, the strafe leaves); `N` is the animation graph's node the held clip
//! plays on, `()` where no graph is.
//!
//! Values are held as the exe holds them: the orientation and every facing the controller turns toward are vectors on the
//! ground (`Vector3::ToAngle` 0x004EE570 reads their bearing, `Vector3::FromAngle` 0x004EAE30 makes one from a bearing), not
//! angles; the app converts to Bevy's rotation only where it writes the `Transform`.

use super::anim_controller::MovementAnimController;
#[cfg(test)]
use super::anim_controller::{ALL_OF_RUNF, Mode, NO_LEAN};
use super::controller::Slide;
#[cfg(test)]
use super::motion::Lean;
#[cfg(test)]
use super::transition::Held;
use super::transition::{fast_turn, turns_left};
use super::{DesiredFacing, Motion, TURN_ANGLE, advance_waypoint, set_desired_facing};
#[cfg(test)]
use super::{LeafPhase, MoveTweens, MoveWeights};
use crate::ai::pathfinding::request_path::PathSearch;
use crate::math::{Vec2, Vec3};

/// The controller's state for one creature. The fields the exe has are named with their offsets; the rest are Paragon's
/// bookkeeping of what the exe keeps elsewhere, each said where.
#[derive(Clone, Debug)]
pub struct MovementController<N = ()> {
    /// The path's points, the creature's start first (`MovementPath`, `[creature+0xA40]`'s waypoints).
    pub path: Vec<Vec3>,
    /// The waypoint walked to next.
    pub next: usize,
    /// The speed it walks at (apr_base's `Game_WalkSpeed` for its appearance) and the speed its walk cycle covers at its own
    /// rate (`Anim_WalkSpeed`).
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
    /// The speed it is asked to go at (+0xE4, `GetSpeed` 0x00A63120): written by `UpdateSpeed` (0x00A635D0) each frame it
    /// follows a way, zeroed by `SetState` 0 and 3 (0x00A63800), kept in the other frames. The anim controller's input takes
    /// it (`PushAnimInput` 0x00A63520, input +0x58).
    pub target_speed: f32,
    /// Its orientation vector: the creature's +0x130, which the controller's frame copies (+0x10 of the frame,
    /// `MovementController::Update` 0x00A644E0) and turns (`TurnTowardMovement` 0x00A63B20), and the creature takes back
    /// (`CCObject::SetOrientation` 0x00694CE0). On the ground and unit as the controller writes it; the constructor's is
    /// (0, 1, 0) (0x006999E8).
    pub orientation: Vec3,
    /// The facing a caller asks the controller to take standing, held until the controller is idle and free to take it: the
    /// `TurnToward` sub-action's vector 0 (0x007A51F0, which asks `SetDesiredFacing` on each run), a conversation's turn, the
    /// camera latch's, a stop that left the creature off its desired facing ([`Self::end_stop`]). Not the controller's own
    /// field: each frame the controller stands idle it is asked of `SetDesiredFacing` ([`Self::ask_turn`]), which writes
    /// [`Self::desired_facing`] and, off by more than a degree, begins the standing turn (state 4); faced, it is dropped.
    pub turning: Option<Vec3>,
    /// Its state (`MovementController` +0xF0).
    pub motion: Motion,
    /// The slide its controller carries on ground too steep to stand on (creature+0x788).
    pub slide: Slide,
    /// Where its controller's capsule stands (its feet) when that is not where the creature is, with the creature's place
    /// it belongs to: after a step that found no ground the creature keeps its z and the capsule is snapped (0x006B2220,
    /// 0x006B1790); the next step starts from the capsule while the creature is still there.
    pub capsule: Option<(Vec3, Vec3)>,
    /// A stop asked of a walk under way ([`Self::stop_movement`]) whose stop clip the walk system has yet to play
    /// (`FollowPath`'s `EnterStop` 0x00A6AD50 is the engine's, run in the controller's update).
    pub stop_pending: bool,
    /// Whether the keys drive it (`MovementController` +0xF4, `CCCreature` +0xB24): set by the drive sub-action
    /// (`CSSubActionHandler::Drive`, 0x007A8E77) for the controlled creature, cleared by `SetState(0)` (0x00A63854,
    /// [`Self::set_state`]) and by the move update where its path has no waypoint or the controller is idle
    /// (`CSSubActionHandler::MoveUpdate`, 0x007A937D). Its readers: `PlayerSteering::Update` (0x00764150) and
    /// `StopIfNoInput` (0x00763C90) stop a drive only while it is set, `PlayerSteering::Reset` (0x00763830) likewise, and
    /// `MovementController::Update` (0x00A644E0) steps along the desired direction where it is set, along the path where it
    /// is not (the steering's one-metre waypoint stands in for that step: the app's movement/steer.rs).
    pub driven: bool,
    /// The direction the drive gave the controller (`SetDesiredDirection` 0x007A23C0, +0x7C: a unit vector in the game's x and
    /// y, from `Drive` 0x007A8C20), which `MovementController::StepPosition` (0x00A63D50) steps along while the creature is
    /// driven and moving: the drive has no path. Dropped with the stop (state 3 steps nothing).
    pub desired: Option<Vec2>,
    /// The creature its controller faces and strafes toward (`MovementController` +0xD0 moveTargetId with +0xF8 hasMoveTarget):
    /// set and cleared by `IsWithinCombatApproachRange` (`crate::ai::strafe::within_approach_range`) for the drive and a move's
    /// walk, cleared with the controller's idle (`SetState(0)` calls `ClearMoveTarget`, 0x00A63841). Only a creature with the
    /// strafe clips takes one.
    pub move_target: Option<u32>,
    /// The controller's move direction (`MovementController` +0x7C, a unit vector over the ground, zero before it has one): the
    /// path follower's blended heading (`AdvanceAlongPath` 0x00A63F40, stored by `FollowPath` 0x00A64350) or the drive's
    /// desired direction (`SetDesiredDirection` 0x007A23C0). Blended into by the next frame's.
    pub move_dir: Vec2,
    /// The desired facing (+0x8C, `SetDesiredFacing` 0x00A638B0: a unit vector on the ground, zero for none): the one facing
    /// the controller turns toward (`TurnTowardMovement` 0x00A63B20 reads it in every state but idle). The path follower sets
    /// it each step (`FollowPath` 0x00A64350), the drive gives it, a standing turn's ask writes it; a stop (`RequestStop`
    /// 0x00A63AC0) and the walk's drop (`DropWalk` 0x006A2A20) leave it, so the stop turns on toward where the walk was going and
    /// its end asks it again ([`Self::end_stop`]).
    pub desired_facing: Vec3,
    /// The first point (the creature's start) of the path the follower last stepped along: a different one is a path new to the
    /// follower, whose first call (`NextWaypoint` 0 with the flag at +8 clear) takes the aim whole, not blended.
    pub followed: Option<Vec3>,
    /// The slope factor of the last frame the controller stepped (`MovementController` +0xD8, `SlopeFactor` 0x00A63450, reset to 1
    /// at each call, so cut only while it runs in state 2 out of combat); kept in the other states, where the anim input still
    /// multiplies the speed by it (`PushAnimInput` 0x00A63520). None: not yet computed, 1.
    pub slope: Option<f32>,
    /// Its path's search between RequestPath's calls (the path object at `[creature+0xA40]`, [`PathSearch`]): kept while it
    /// answers, cleared with the path ([`Self::stop_movement`]).
    pub search: Option<PathSearch>,
    /// The model's level of detail when it was last built (`MovementController` +0x2C, the params' +0xC, which
    /// `CCCreature::SetupMovementPath` 0x006A2A40 writes at 0x006A2AB5 from the model holder's level, called at the end of
    /// `CCCreature::BuildModel` 0x006BDC70 and by `CCCreature::SetLocation` 0x006B6BC0): the path search's far-goal byte asks
    /// it ([`crate::game::approach::goal_far_from_camera_focus`]). None is the holder's -1 (`AnimBase::AnimBase` 0x00A60C7C), the
    /// level a holder has until a band pass gives it one: a creature's first figure is built with its spawn, before the app's
    /// band pass has run for it. A figure built again takes the level its band draws then.
    pub model_lod: Option<i32>,
    /// A stamp placement asked by [`Self::stop_movement`] (`CCCreature::StopMovement` 0x006A9430 calls
    /// `CCCreature::PlaceObstacle` 0x006A3BC0 at its end) and not yet carried out. Paragon's own: the exe places at once, the
    /// stamps' sync ([`crate::ai::movement::creature_stamps`]) once a frame, in the state the stop left
    /// ([`crate::ai::pathfinding::CreatureStamp::placed_again`]).
    pub obstacle_due: bool,
    /// One call of `SetDesiredFacing` (0x00A638B0) made from outside the update and not yet carried out: a script's SetFacing,
    /// SetFacingPosition or SetFacingObject on an active creature (the facing apply 0x00655170), handed on by the host from
    /// the creature's `facing_asked`. The next update makes the call once, in the state it finds ([`Self::set_desired_facing_once`]),
    /// and forgets it: unlike [`Self::turning`] it is not asked again where the controller was not free to turn.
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
    /// `MovementController::SetState` (0x00A63800): the state, and with it 0 (idle) the drive over (0x00A63854: +0xF4 cleared),
    /// the move target cleared (`ClearMoveTarget`) and the speed and the target speed zeroed (+0xE0, +0xE4, 0x00A6383F); with 3
    /// (stopping) the target speed zeroed. A state equal to the current one changes nothing at all (the compare and return at
    /// 0x00A6380D). Every change of `motion` goes through here, so the flag never outlives the state it belongs to. Answers
    /// whether the state changed.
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

    /// `MovementController::SlopeFactor` (0x00A63450): the slope factor (+0xD8) set to 1 (0x00A63459), then, in state 2 (a
    /// run: moving and running) with the combat flag (+0xF9, `combat_speed`, `SetCombatSpeed` 0x00A631D0) clear, to
    /// [`super::slope_factor`] of the ground's `normal` and the `heading`; answers `step` times it, as a float (0x00A634DA).
    pub fn slope_factor(&mut self, step: f32, normal: Vec3, heading: Vec3, combat_speed: bool) -> f32 {
        let factor = if self.motion == Motion::Moving && self.running && !combat_speed {
            super::slope_factor(normal, heading)
        } else {
            1.0
        };
        self.slope = Some(factor);
        step * factor
    }

    /// The apr_base column `GetSpeed` (0x00A63120) reads this controller's wanted speed from in its moving states: by the
    /// combat flag `combat_speed` (+0xF9), its move target (+0xF8) and its run (state 2) or walk (state 1).
    pub fn speed_column(&self, combat_speed: bool) -> super::SpeedColumn {
        super::SpeedColumn::of(self.running, combat_speed, self.move_target.is_some())
    }

    /// `MovementController::ClearMoveTarget` (0x00742D30): no move target (+0xD0 = -1, +0xF8 = 0), whether or not it had one;
    /// nothing else of the controller changes. The point it zeroes (+0xC0..+0xC8) is zero whatever sets the target
    /// (`SetMoveTarget` 0x007A3400 zeroes it too), and the aim byte (+0xF7) goes with the target.
    pub fn clear_move_target(&mut self) {
        self.move_target = None;
    }

    /// `MovementController::SetMoveTarget` (0x007A3400): the object `target` is the move target (+0xD0, +0xF8 = 1), in place
    /// of any it had; nothing else of the controller changes. The id -1 ([`crate::scripting::value::OBJECT_INVALID`]) changes nothing: the
    /// target it had, or none, stays (CMP and JZ at 0x007A3404).
    ///
    /// Not carried: the point it zeroes (+0xC0..+0xC8), which is zero whatever sets the target (`ClearMoveTarget` zeroes it
    /// too) and has no field here; and the aim byte (+0xF7: aim at the target's strike point, not its position), which is 1
    /// from both callers that set a target here (`Drive` pushes 1 at 0x007A8EF4, `MoveUpdate` at 0x007A9427), so
    /// [`crate::ai::strafe::aim_point`] aims at the strike point. Its third caller, `CSSubActionHandler::TurnToward` (0x007A5345,
    /// the one that passes -1 for a turn to a point and 0 for an owner with a ranged weapon), sets no move target in Paragon:
    /// [`crate::game::carrier::turn_to_face`] gives the controller the way to that same point each run ([`crate::game::combat::attack::turn_toward::turn_goal`]
    /// chooses the strike point or the position by the same ranged test), and its call is that function's to port.
    pub fn set_move_target(&mut self, target: u32) {
        if target == crate::scripting::value::OBJECT_INVALID {
            return;
        }
        self.move_target = Some(target);
    }

    /// The approach range's answer (`IsWithinCombatApproachRange` 0x006A8380, [`crate::ai::strafe::within_approach_range`]) as the
    /// drive (0x007A8EEC) and the move update (0x007A941F) carry it out: its target is set as the move target
    /// ([`Self::set_move_target`]), none clears it ([`Self::clear_move_target`]).
    pub fn take_move_target(&mut self, target: Option<u32>) {
        match target {
            Some(target) => self.set_move_target(target),
            None => self.clear_move_target(),
        }
    }

    /// The direction `MovementController::Update` (0x00A644E0) steps the creature along this frame: its desired direction while
    /// it is driven (the branch on +0xF4 calls `StepPosition`, not `FollowPath`), else none.
    pub fn driving(&self) -> Option<Vec2> {
        self.desired.filter(|_| self.driven)
    }

    /// The creature's movement state byte (+0xB20) as `UpdateMovementSoundState` (0x006AD8F0) reads it: 0 standing, 1 walking,
    /// 2 running, 3 stopping, 4 a standing turn (DAOLib dev/AUDIO.md and PATHFINDING.md: "1 (walk) or 2 (run)", 0x006A3BDA). A
    /// walk with a way to go but no step yet counts as under way, as `SetMoving` makes it at once.
    pub fn sound_state(&self) -> u8 {
        // The states 0 to 4 of 0x006AD8F0's switch.
        match self.motion {
            Motion::Idle if !self.is_walking() => 0,
            Motion::Idle | Motion::Moving => 1 + u8::from(self.running),
            // The controller's state 3 (`MovementController::RequestStop` 0x00A63AC0 calls `SetState` 0x00A63800 with it,
            // `PUSH 0x3` at 0x00A63ADD; 0x006AD8F0's case 3 takes the gait to 0).
            Motion::Stopping => 3,
            // 0x006AD8F0's case 4.
            Motion::Turning => 4,
        }
    }

    /// Whether it has a way to go: a path left, or a drive.
    pub fn is_walking(&self) -> bool {
        self.next < self.path.len() || self.driving().is_some()
    }

    /// `PlayerSteering::Reset` (0x00763830, from `CCParty::SetSelection` 0x00636A61 for the creature the selection leaves):
    /// a creature the keys drive is stopped ([`Self::stop_moving`]), as the keys let go. The camera-turn latch it also clears
    /// (+0x3C) is the steering's own.
    pub fn reset_steering(&mut self) {
        if self.driven {
            self.stop_moving();
        }
    }

    /// `PlayerSteering::StopMoving` (0x00763810), the keys let go: a controller whose state (+0xB20, the controller's +0xF0) is
    /// neither idle nor stopping (0x00763820, 0x00763825) is asked for state 3 (`SetState(3)` 0x00A63800, [`Self::set_state`]),
    /// a standing turn as a walk or a run; idle or already stopping, nothing changes. Unlike [`Self::stop_movement`] it
    /// calls nothing else: no `MovementPath::Clear` (the search's record stays), no stamp (`PlaceObstacle`), and the drive's
    /// flag (+0xF4) and the desired facing are left, the flag going with the state 0 the stop ends in.
    /// The state is read as [`Self::mover`] reads +0xB20: a drive given and not yet stepped is the exe's state 1 or 2
    /// (`SetMoving` sets it at once) and goes to 3 as they do, so the stop's end clears its drive flag; left idle, the flag
    /// would outlive the drive.
    /// Paragon's bookkeeping of state 3, as [`Self::stop_movement`] keeps it: the drive's direction and the waypoints are
    /// dropped, since the controller's update steps nothing in state 3 (0x00A644E0) and the walk system takes whatever way is
    /// left for a new move; the speed is 0 as that update makes it; and the stop clip is asked of the walk system
    /// (`stop_pending`) where no clip is held.
    pub fn stop_moving(&mut self) {
        use crate::ai::drive::Mover;
        if !matches!(self.mover(), Mover::Moving | Mover::Turning) {
            return; // JZ at 0x00763820 (state 0) and at 0x00763825 (state 3)
        }
        self.path.clear();
        self.next = 0;
        self.desired = None;
        self.set_state(Motion::Stopping);
        self.speed = 0.0;
        self.stop_pending = self.anim.held().is_none();
    }

    /// `MovementPath::Clear` (0x00A62F30): the waypoints dropped and the search's record zeroed with them; the state, the
    /// stamp and the clips as they are. With the path the drive's direction goes, which the path stands for while driven.
    pub fn clear_path(&mut self) {
        self.path.clear();
        self.search = None;
        self.next = 0;
        self.desired = None;
    }

    /// `CCCreature::StopMovement` (0x006A9430): the path dropped (`MovementPath::Clear` 0x00A62F30, [`Self::clear_path`]) and,
    /// with `request_stop` (StopMovement(true)), `MovementController::RequestStop` (0x00A63AC0): a state 1 or 2 goes to 3, a 4
    /// to 0. A walk's stop clip is then played by the walk system (`stop_pending`), a standing turn simply ends. Last, with
    /// either argument, `CCCreature::PlaceObstacle` (0x006A3BC0, called at 0x006A9455) places the creature's stamp again in the
    /// state the stop leaves: [`Self::obstacle_due`], which the app's stamp system carries out.
    pub fn stop_movement(&mut self, request_stop: bool) {
        self.clear_path();
        self.obstacle_due = true;
        if !request_stop {
            return;
        }
        match self.motion {
            Motion::Moving => {
                self.set_state(Motion::Stopping);
                self.speed = 0.0;
                self.stop_pending = self.anim.held().is_none();
            }
            Motion::Turning => {
                self.set_state(Motion::Idle);
                self.turning = None;
            }
            _ => {}
        }
    }

    /// `CCCreature::DropWalk` (0x006A2A20): the path cleared (`MovementPath::Clear`) and `SetState(0)`, the speed zeroed with it
    /// (0x00A6383F). Unlike [`Self::stop_movement`] it asks for no stop clip: a stop asked before it (state 3, `stop_pending`)
    /// is gone, and the anim controller, finding the state 0, settles to its idle (`UpdateNoMotion` 0x00A6BCC0,
    /// [`Self::update_no_motion`]): a stop or turn clip under way is let go for the pause, a start not locked drops to a
    /// stop, which the next frame lets go likewise. It places no stamp (no `PlaceObstacle` call; `SetState` does no stamp
    /// work). Its callers
    /// read: a PlayAnimation's set-up (0x007A4636), `Conjure` (0x007A6728), and the move commands' end handlers (0x00746D7D,
    /// 0x00746DED: a move that did not end in success; `CommandEnd::drop_walk` says which). The turn's end (0x00746E10) is no
    /// caller: it sets the state 0 itself ([`Self::turn_end`]) and leaves the path; a carrier letting a cleared turn go
    /// takes this in place of a stop all the same, since that state 0 asks no stop clip either.
    pub fn drop_walk(&mut self) {
        self.clear_path();
        // `SetState(0)` (CALL from 0x006A2A20) zeroes the speed and clears the move target only where the state changes
        // (0x00A6380D): a move target set while idle is kept.
        self.set_state(Motion::Idle);
        self.stop_pending = false;
        self.turning = None;
    }

    /// What `Commands::TurnEnd` (0x00746E10) does to a creature's controller before its shared end: `SetDesiredFacing`
    /// (0x00A638B0, CALL at 0x00746E49) of the zero vector, which only zeroes the desired facing (+0x8C..+0x94: the length
    /// test's first branch) and so drops the standing ask with it, then `SetState(0)` (0x00A63800, CALL at 0x00746E52): idle,
    /// with the speed, the drive and the move target zeroed where the state changes, and no stop clip left asked (as
    /// [`Self::drop_walk`]'s `SetState(0)`). Unlike `DropWalk` the path is not touched. Every turn's end runs it, whatever its
    /// status; the shared end's stop (`RequestStop` 0x00A63AC0) then finds the state 0 and asks nothing.
    pub fn turn_end(&mut self) {
        self.desired_facing = Vec3::ZERO;
        self.turning = None;
        self.set_state(Motion::Idle);
        self.stop_pending = false;
    }

    /// `MovementController::HardStop` (0x00A63AF0): the controller idle at once, with no clip of its own left. `SetState(0)`
    /// where the state is not 0 already (0x00A63AF3; [`Self::set_state`], which also clears the drive, the move target and
    /// the speeds); then the animation controller's `HardStop` (0x00A6BE10, the tail jump at 0x00A63B0B): `SetMode(1, 0)`
    /// where its mode is not 1 already (0x00A6BE13: idle, whose `OnEnterIdleMode` 0x00A6B6C0 resets the lean, `EnterIdle`
    /// 0x00A6ABF0 -> `LeanController::Reset` 0x00A6E200, and lets the held start, stop or turn clip go, `ClearTransition`
    /// 0x00A6A2B0), `ZeroTreeWeights` (0x00A69CF0) and `StopLeafClips` (0x00A69AA0). No stop clip is asked, and a standing
    /// turn asked is dropped with the state. The run is over with the state: the exe's run is its state 2 (the byte +0xF6,
    /// 1 in that state alone, 0x00A63883), which [`Motion::Moving`] holds with [`Self::running`]. The path is not touched
    /// (`MovementPath` is not the controller's), nor the stop row named (+0x60), the start's lock (+0x6E) or the desired
    /// facing (+0x8C). The app ends the held clip's root motion (`RootMotion::Reset`, 0x00A6A2D2). Left to the app, not
    /// done: `EnterIdle`'s pause over the movement tree (0x00A6AC81), which needs the animation player; each caller plays
    /// its own animation after (the dialogue's pause, the death, the cut's tracks). The leaf clips' byte +0x6D and the
    /// animation controller's absence (+0x70 null, 0x00A63B06) have nothing here to stand for them.
    pub fn hard_stop(&mut self) {
        self.set_state(Motion::Idle);
        // No state but 2 runs (+0xF6, 0x00A63848).
        self.running = false;
        self.stop_pending = false;
        self.turning = None;
        self.anim.hard_stop();
    }

    /// The soft flag `CCCreature::PlaceObstacle` (0x006A3BC0) gives the stamp it places: the creature's movement state (+0xB20)
    /// 1 or 2, walking or running (`CMP [ESI+0xB20], 2` / `1`, 0x006A3BDA), as [`Self::mover`] reads it. Stopping (3), turning
    /// (4) and standing (0) place a hard one.
    pub fn stamps_soft(&self) -> bool {
        self.mover() == crate::ai::drive::Mover::Moving
    }

    /// Its facing, the engine's bearing in degrees (-180 to 180, 0 along +y, counter-clockwise): `Vector3::ToAngle`
    /// (0x004EE570) of its orientation, as the model's turn takes it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }

    /// `MovementController::DistanceToEnd` (0x00A63E80): the distance from a creature to its path's last point across the
    /// ground, 0 with no path (0x00A63EA2, 0x00A63EBF). The difference is taken in all four lanes (`SUBPS` at 0x00A63EFD),
    /// but only x and y are squared: the third term is `FLDZ; FMUL ST0` (0x00A63F15), 0. The squares and their sum stay on
    /// the x87 stack, rounded once to a float (0x00A63F1B) before the root, as [`crate::ai::in_way::length_2d`] does.
    pub fn distance_to_end(&self, at: Vec3) -> f32 {
        self.path
            .last()
            .map_or(0.0, |&end| crate::ai::in_way::length_2d(at - end))
    }

    /// Setting off (`MovementAnimController::UpdateMotion`'s mode 4, `EnterStart` 0x00A6AE30, with the controller's
    /// `SetState(1)`): the stop clip named is forgotten, the standing ask dropped, the loops' phase zeroed before the start
    /// clip's event 26 may set it (0x00A6B710) and the start unlocked.
    pub fn set_off(&mut self) {
        self.set_state(Motion::Moving);
        self.anim.enter_start_mode();
        self.turning = None;
        self.anim.start_locked = false;
    }

    /// The start clip a creature sets off with (`EnterStart` 0x00A6AE30): its row and yaw scale ([`super::transition::start_row`])
    /// by the angle between the move direction and the facing (`Vector3::AngleBetween` 0x004D4C90 of the anim input's +0xF0
    /// and +0x110, no test for a zero direction) and the side the facing turns to reach it (the turn bit 4 of
    /// `ComputeMoveFlags` 0x00A6A0B0), the run's start where `running` (`IsRunSpeed` 0x00A69C70 of the input's target speed).
    /// The move direction is the one this frame's step has just left (`FollowPath` 0x00A64350 stores it at +0x80 before
    /// `UpdateAnimController` 0x00A63CE0 pushes it; the drive's is the one it gave), not a prediction of the step: the anim
    /// controller's update, which enters the start, runs after the step.
    ///
    /// The row is chosen by the move flags (`ComputeMoveFlags` 0x00A6A0B0 out of the strafe): none with no speed (no motion
    /// bit, so `EnterStart` falls to `EndTransition` 0x00A6BF70, the loops); the backward start, row 86, where the move
    /// direction's dot with the desired facing is not above 0 (bit 2, tested first at 0x00A6AE6C); else the forward rows.
    pub fn start_clip(&self, running: bool) -> Option<(i32, f32)> {
        let way = self.move_dir.extend(0.0);
        if self.speed.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        if way.dot(self.desired_facing).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return Some((super::transition::START_BACKWARD_ROW, super::transition::UNSCALED));
        }
        Some(super::transition::start_row(
            self.orientation.angle_between(way),
            turns_left(self.orientation, way),
            running,
        ))
    }

    /// One call of `MovementController::SetDesiredFacing` (0x00A638B0) with `direction`, as a script's facing apply makes it
    /// (0x00655170, for an active creature): the desired facing (+0x90) is written whatever the state, cleared for a direction
    /// of no length; off the facing by more than [`TURN_ANGLE`], a controller standing idle (state 0) and free (not drawn, or
    /// no root-motion clip held) goes to the standing turn (`SetState(4)`, 0x00A6398D), and its clip's angle and side are
    /// answered. In any other state nothing more is done: a walk's follower writes its own desired facing over it at its next
    /// step (`FollowPath` 0x00A64350), a stop turns on toward it (`TurnTowardMovement` 0x00A63B20 reads +0x90 in state 3) and
    /// asks it again at its end (0x00A64591), a standing turn under way goes on to it. The call is made once: an idle
    /// controller held by a root-motion clip keeps the desired facing and never turns to it.
    pub fn set_desired_facing_once(
        &mut self,
        direction: Vec3,
        drawn: bool,
        root_clip_held: bool,
    ) -> Option<StandingTurn> {
        let set = set_desired_facing(
            direction,
            self.orientation,
            self.motion == Motion::Idle,
            drawn,
            root_clip_held,
        );
        self.desired_facing = set.desired();
        match set {
            DesiredFacing::Turn(desired) => {
                self.set_state(Motion::Turning);
                Some(StandingTurn {
                    degrees: self.orientation.angle_between(desired),
                    left: turns_left(self.orientation, desired),
                })
            }
            DesiredFacing::Held(_) | DesiredFacing::Faced(_) | DesiredFacing::Cleared => None,
        }
    }

    /// The standing ask ([`Self::turning`]) put to `SetDesiredFacing` (0x00A638B0, [`set_desired_facing`]) while the controller
    /// stands idle: the desired facing (+0x8C) written whatever comes of it; off by more than [`TURN_ANGLE`] with the controller
    /// free (not drawn, or no root-motion clip held) the standing turn begins (`SetState(4)`) and its clip's angle and side are
    /// answered, as `EnterTurnInPlace` (0x00A6AFF0) reads them from the anim input (`PushAnimInput` 0x00A63520: the desired
    /// facing at +0x20, the facing at +0x30): `Vector3::AngleBetween` (0x004D4C90) and the turn bit of `ComputeMoveFlags`
    /// (0x00A6A0B0). Held for a busy controller; dropped where faced or cleared.
    pub fn ask_turn(&mut self, drawn: bool, root_clip_held: bool) -> Option<StandingTurn> {
        let asked = self.turning?;
        let set = set_desired_facing(
            asked,
            self.orientation,
            self.motion == Motion::Idle,
            drawn,
            root_clip_held,
        );
        self.desired_facing = set.desired();
        match set {
            DesiredFacing::Turn(desired) => {
                self.set_state(Motion::Turning);
                Some(StandingTurn {
                    degrees: self.orientation.angle_between(desired),
                    left: turns_left(self.orientation, desired),
                })
            }
            DesiredFacing::Held(_) => None,
            DesiredFacing::Faced(_) | DesiredFacing::Cleared => {
                self.turning = None;
                None
            }
        }
    }

    /// The speed after this frame: 0 at once out of states 1 and 2 (states 3 and 4 zero it, `MovementController::Update`
    /// 0x00A644E0; state 0 by `SetState`); with a way to go, `UpdateSpeed` (0x00A635D0, [`super::update_speed`]) toward
    /// `pace`, by the dot of last frame's move direction (+0x7C) and desired facing (+0x8C).
    /// A mover in state 1 whose path was dropped by a retarget (`StopMovement(false)`, 0x006A9430) keeps its speed: `Update`
    /// calls `FollowPath`, which calls `UpdateSpeed`, only with a path point.
    /// `UpdateSpeed` writes `pace` as the target speed (+0xE4, 0x00A635F3) before it moves the speed toward it.
    ///
    /// The speed is the pace at once where the creature is `drawn` (the byte +0x74, 0x00A635F9) and its anim controller is in
    /// its start (mode 4, 0x00A63603): a start clip held from an earlier frame. The start a creature sets off with is entered
    /// by the anim controller's update (`UpdateMotion` 0x00A6BD80), which runs after `FollowPath` in the controller's update
    /// (`UpdateAnimController` 0x00A63CE0 is called after it in 0x00A644E0): the frame a run sets off in eases its speed up
    /// from standing, and the next takes the pace whole.
    pub fn step_speed(&mut self, moving: bool, pace: f32, ms: i32, drawn: bool) {
        let starting = drawn && self.anim.holds(super::transition::Kind::Start);
        if self.motion != Motion::Moving {
            self.speed = 0.0;
        } else if moving {
            self.target_speed = pace;
            // 0x00A63639: y x y + x x x (+ z x z, 0 for a move direction on the ground), each product and the sum in the
            // FPU's wider registers, rounded once to a float (0x00A63661); only its sign is tested, which per-product rounding
            // could lose where the two products nearly cancel.
            let alignment = (f64::from(self.move_dir.y) * f64::from(self.desired_facing.y)
                + f64::from(self.move_dir.x) * f64::from(self.desired_facing.x)) as f32;
            self.speed = super::update_speed(self.speed, pace, ms, starting, alignment);
        }
    }

    /// The target speed given to the anim controller (`PushAnimInput` 0x00A63520, input +0x58, from +0xE4) and taken by
    /// `SetInput` (0x00A6B180): the one its input held is kept as last frame's (+0xD8, 0x00A6B1DB..0x00A6B1E1) and this
    /// frame's written (+0x138, 0x00A6B232..0x00A6B235). Answers last frame's.
    pub fn push_anim_target(&mut self) -> f32 {
        self.anim.push_target_speed(self.target_speed)
    }

    /// `MovementController::PushAnimInput` (0x00A63520): with an anim controller (`animated`, the byte +0x74 tested at
    /// 0x00A6352C; none, nothing is pushed), the input `MovementAnimController::SetInput` (0x00A6B180) takes: the creature's
    /// position (its height `z` here, the last input's kept as the previous one), the move direction (+0x80), the desired
    /// facing (+0x90), the facing (+0xA0), and the speed times the slope factor (+0xE0 x +0xD8, 0x00A63536..0x00A6353F; a
    /// factor not yet computed is 1). The strafe byte (+0x6F) is set after `SetInput` from the anim controller's combat byte
    /// (+0x6C, `combat`) and the controller's move target (+0xF8): both, or not (0x00A635AA..0x00A635C2). The target speed of
    /// the same input is [`Self::push_anim_target`]'s, pushed earlier in the frame after the target speed's only writer.
    ///
    /// Not carried: the distance to the path's end (+0xE8 to the input's +0x50, 0x00A6357A), which the stop clip is given
    /// straight from the walk; the ground normal (+0xB0 to the input's +0x40, 0x00A6358D), which no reader Paragon has takes;
    /// and the zero at the input's +0x5C (0x00A63598): `SetInput` copies the input's +0x00..+0x58 and nothing past it (its
    /// last load is +0x58 at 0x00A6B232).
    pub fn push_anim_input(&mut self, animated: bool, z: f32, combat: bool) -> Option<super::MoveInput> {
        if !animated {
            return None;
        }
        let input = super::MoveInput {
            move_direction: self.move_dir.extend(0.0),
            desired_facing: self.desired_facing,
            facing: self.orientation,
            speed: self.speed * self.slope.unwrap_or(1.0),
            z,
            previous_z: self.anim.z,
            strafing: combat && self.move_target.is_some(),
        };
        self.anim.z = z;
        Some(input)
    }

    /// `MovementController::UpdateAnimController` (0x00A63CE0): the anim input pushed ([`Self::push_anim_input`], 0x00A63CE9),
    /// then, only with an anim controller (`animated`, the byte +0x74 tested again at 0x00A63CEE), its `Update` (0x00A6BF00)
    /// with the flags it acts on ([`super::anim_move_flags`]: none in states 0 and 3) kept (`Self::update_anim_flags`).
    /// Without one nothing is pushed or updated. Answers the input pushed.
    ///
    /// `Update`'s argument is the frame's whole milliseconds (the frame's +0x30, 0x00A63CF4), which only its weights take
    /// (`UpdateMotionWeights` 0x00A6B7A0 for the run's lean, `ComputeRunLean` 0x00A6A9A0): those are run by the walk with
    /// the input answered here and the same time ([`super::motion::update_motion_weights`]), so no time is taken here.
    pub fn update_anim_controller(&mut self, animated: bool, z: f32, combat: bool) -> Option<super::MoveInput> {
        // With no anim controller there is no active byte (+0x70 null, so `SetState` tells none, 0x00A6381D): none is kept.
        if !animated {
            self.anim.active = false;
        }
        let input = self.push_anim_input(animated, z, combat)?;
        self.anim.update_flags(super::anim_move_flags(self.motion, &input));
        Some(input)
    }

    /// `MovementAnimController::UpdateNoMotion` (0x00A6BCC0, [`super::transition::update_no_motion`]) for this controller,
    /// by its anim controller's mode, its state, the start's lock (+0x6E), the combat byte (+0x6C) and the turn bits of the
    /// frame's `flags` (+0x40).
    pub fn update_no_motion(&self, flags: &super::MoveFlags) -> super::transition::NoMotion {
        super::transition::update_no_motion(
            self.anim.mode().kind(),
            self.motion,
            self.anim.combat,
            flags.turning(),
            self.anim.start_locked,
        )
    }

    /// `SetState(3)` at the path's end, by the stop's band (0x00A643E6) or `AdvanceAlongPath`'s done (0x00A644B4): the speed 0;
    /// the desired facing (+0x8C) stays, which the fast turn turns to while it stops.
    pub fn stop_at_end(&mut self) {
        self.set_state(Motion::Stopping);
        self.speed = 0.0;
    }

    /// The path walked to its end: a clip's root motion carries the creature the rest of the way, or the controller's own step
    /// put it there (`AdvanceAlongPath` 0x00A63F40).
    pub fn finish_path(&mut self) {
        self.next = self.path.len();
    }

    /// The way `TurnTowardMovement` (0x00A63B20) turns the orientation this frame: none while idle (state 0, 0x00A63B9C), nor
    /// toward nothing; with a move target `aim`, `DirectionToTarget` (0x00A63770) of its strike point, in place of the desired
    /// facing (0x00A63B55); else the desired facing (+0x8C).
    pub fn turn_target(&self, aim: Option<Vec3>) -> Option<Vec3> {
        if self.motion == Motion::Idle {
            return None;
        }
        aim.or_else(|| (self.desired_facing != Vec3::ZERO).then_some(self.desired_facing))
    }

    /// The facing the frame's turn leaves (`TurnTowardMovement` 0x00A63B20 on the frame's orientation, +0x10 of the
    /// `MoveUpdateFrame`), where `MovementController::Update` (0x00A644E0) turns: in states 3 and 4 at once; in states 1 and 2
    /// at the end of `StepPosition` (0x00A63D50) for a driven controller (+0xF4) or of `FollowPath` (0x00A64350, called only
    /// for a path with points, `GetPathPointCount`); none in state 0. Toward [`Self::turn_target`] of `aim` by the fast turn
    /// for the frame's `ms`.
    ///
    /// The turn goes to the frame, not to [`Self::orientation`]: the controller's own facing (+0xA0) is the copy the update
    /// made at its head, which the anim input carries for the rest of the update (`PushAnimInput` 0x00A63520) and
    /// `SetDesiredFacing` (0x00A638B0) compares with. The creature takes the frame's facing after the update
    /// (`SetOrientation` 0x00694CE0 at 0x006BBA45, or the root motion's `AddRotation` at 0x006BBB2A while a clip is held).
    pub fn frame_turn(&self, aim: Option<Vec3>, ms: i32) -> Option<Vec3> {
        let turns = match self.motion {
            Motion::Idle => false,
            Motion::Stopping | Motion::Turning => true,
            Motion::Moving => self.driven || !self.path.is_empty(),
        };
        let toward = self.turn_target(aim).filter(|_| turns)?;
        Some(fast_turn(self.orientation, toward, ms))
    }

    /// The standing turn's end (`MovementController::Update` 0x00A644E0, state 4, 0x00A645B3..0x00A645FD): with the desired
    /// facing zero (`IsZeroXYZ` 0x0062EA50) or faced within [`TURN_ANGLE`] (`Vector3::AngleBetween` 0x004D4C90 of the
    /// frame's orientation, `facing`, the one this frame's turn left ([`Self::frame_turn`]), and +0x8C under the double at
    /// 0x00B596E0; a NaN angle goes on turning, the `JP` at 0x00A645DE), and the controller free, `SetState(0)`; the ask is
    /// answered and dropped. Free is the same test `SetDesiredFacing` makes: the byte +0x74 clear (`drawn`, 0x00A645E0), or
    /// no root-motion clip held (the anim controller's +0x10 null or its +0xC0 zero, 0x00A645E6..0x00A645F7:
    /// `root_clip_held`). A creature not drawn ends its turn once faced, a clip held or not.
    pub fn end_turn_when_faced(&mut self, drawn: bool, root_clip_held: bool, facing: Vec3) {
        if self.motion == Motion::Turning
            && (!drawn || !root_clip_held)
            && (self.desired_facing == Vec3::ZERO || facing.angle_between(self.desired_facing) < TURN_ANGLE)
        {
            self.set_state(Motion::Idle);
            self.turning = None;
        }
    }

    /// Whether the stop is over (`MovementController::Update` 0x00A644E0, state 3, 0x00A64575..0x00A6458D), after the anim
    /// controller's update: in state 3 with the byte +0x74 clear (`drawn`, 0x00A64580), or the anim controller's mode (+0x54)
    /// out of its start, stop and turn ([`crate::game::end_shared::MODE_START_STOP_TURN`], `TEST [EAX+0x54], 0x1C` at 0x00A64589:
    /// `transition_held` false: its mode holds the clip it plays). The caller
    /// then ends it ([`Self::end_stop`]); a creature not drawn ends its stop at once, its stop clip held or not.
    pub fn stop_over(&self, drawn: bool, transition_held: bool) -> bool {
        self.motion == Motion::Stopping && (!drawn || !transition_held)
    }

    /// The stop's end (`MovementController::Update` 0x00A644E0, state 3, once the anim controller has left its stop):
    /// `SetState(0)`, then `SetDesiredFacing` (0x00A638B0) of its own desired facing (+0x8C), which from idle begins a standing
    /// turn where the stop left the creature off it by more than [`TURN_ANGLE`]. The turn is asked ([`Self::turning`]), so the
    /// next frame begins it with its clip ([`Self::ask_turn`]), as the anim controller enters it on its next update
    /// (`UpdateAnimController` ran before this tail).
    pub fn end_stop(&mut self, drawn: bool, root_clip_held: bool) {
        self.set_state(Motion::Idle);
        let asked = set_desired_facing(self.desired_facing, self.orientation, true, drawn, root_clip_held);
        if let DesiredFacing::Turn(desired) = asked {
            self.turning = Some(desired);
        }
    }

    /// A waypoint passed (`AdvanceWaypoint` 0x00A63E10): the index moved on; at the last waypoint it refuses (0x00A63E4A), the
    /// path's end, which this controller marks by its index past the path.
    pub fn pass_waypoint(&mut self) {
        if self.next < self.path.len() {
            self.next = advance_waypoint(self.next, self.path.len()).unwrap_or(self.path.len());
        }
    }

    /// `MovementPath::HoldAtWaypoint` (0x00A62BC0): the waypoint a walk that is under way keeps while a new search runs (the
    /// held point at MovementPath +0x20, flag +0x18 = 1). The path's waypoint at its index (`Pathfinding::Path::GetWaypoint`
    /// 0x00A47620); nothing held (+0x18 = 0) when the path has no points. The engine's index never goes past the last
    /// waypoint (`AdvanceWaypoint` 0x00A63E10), so a walked path still holds its last one. This controller marks that end
    /// by an index past the path.
    pub fn hold_at_waypoint(&self) -> Option<Vec3> {
        self.path.get(self.next.min(self.path.len().saturating_sub(1))).copied()
    }

    /// `MovementController::IsMoving` (0x00A630E0): false at once for a controller that is off (the byte +0x75 clear,
    /// 0x00A630E4: `enabled` false, a creature a conversation or a cutscene has bound,
    /// [`crate::world::WorldState::movement_enabled`]). Else the state not 0 (the byte +0x76 `SetState` 0x00A63800 keeps, 0x00A6382D), or,
    /// with an anim controller (+0x70) and the byte +0x74 set (`drawn`, `CCCreature::SetVisible`), the anim controller
    /// still active ([`MovementAnimController::is_active`], its +0x70, 0x00A630F9): a creature gone idle whose movement tree has not yet
    /// faded. The two bytes ORed hold 0 or 1 alone (`SETNZ` at 0x00A6382D; 1 at 0x00A69CAA, 0 at 0x00A69E1F and
    /// 0x00A69F5B), so the answer is the 1 `SnapToGround` compares with (0x006B1840).
    pub fn is_moving(&self, enabled: bool, drawn: bool) -> bool {
        enabled && (self.motion != Motion::Idle || (drawn && self.anim.active))
    }

    /// Whether `MovementController::Update` (0x00A644E0) answers true this frame (its `local_11`: the state not 0), so that the
    /// creature update moves the capsule (0x006B6880, at 0x006BBA39, #177): a creature with no move or turn keeps its z. A way
    /// given and not yet stepped counts.
    pub fn controlled(&self, moving: bool) -> bool {
        moving || self.motion != Motion::Idle
    }

    /// What the drive gives the movement controller (`SetDesiredDirection` 0x007A23C0, `SetMoving` 0x007A8E7E, +0xB24 set at
    /// 0x007A8E77): its direction, the gait, and the creature driven. The path of a click or a script the keys cut is dropped
    /// (`StopMovement`, 0x006A9430). The desired facing (`SetDesiredFacing` 0x00A638B0) is the walk's own turn toward its way
    /// (walk.rs): INFERRED (#169), a standing creature's turn to the heading before it sets off is not the controller's.
    pub fn give_drive(&mut self, apply: &crate::ai::drive::Apply) {
        // `SetDesiredDirection` stores `Vector3::Normalized` (0x00451A30, called at 0x007A23D5) of what it is given:
        // (1, 0) for a direction of 1 mm or less.
        let direction = apply.direction.normalized();
        self.running = apply.run;
        if !self.driven || self.desired != Some(direction) {
            self.path.clear();
            self.next = 0;
        }
        self.desired = Some(direction);
        // `Drive` gives the controller its direction (`SetDesiredDirection` 0x007A23C0, +0x7C) and its facing
        // (`SetDesiredFacing` 0x00A638B0, +0x8C).
        self.move_dir = direction;
        self.desired_facing = apply.facing.extend(0.0);
        self.driven = true;
    }

    /// The controller's state as the drive reads it (the creature's +0xB20): a drive given and not yet stepped (the walk
    /// system takes the controller to its first state next) counts as moving, as `SetMoving` makes it at once.
    pub fn mover(&self) -> crate::ai::drive::Mover {
        use crate::ai::drive::Mover;
        match self.motion {
            Motion::Idle if self.is_walking() => Mover::Moving,
            Motion::Idle => Mover::Idle,
            Motion::Moving => Mover::Moving,
            Motion::Stopping => Mover::Stopping,
            Motion::Turning => Mover::Turning,
        }
    }

    /// `PlayerSteering::StopIfNoInput` (0x00763C90, from `GameModeExplore::OnPausedChanged` 0x0070B950, call at 0x0070B96F when
    /// the game goes on): a creature that is driven (+0xB24 is 1) with the steering's kept direction zero is stopped
    /// (`StopMoving` 0x00763810: [`Self::stop_moving`]). The direction is the one the last update kept, not the keys now:
    /// during a pause none ran.
    pub fn stop_if_no_input(&mut self, kept: Vec3) {
        if crate::ai::drive::steering::PlayerSteering::ends_drive(kept, self.driven) {
            self.stop_moving();
        }
    }

    /// `CSSubActionHandler::TurnToward` (0x007A51F0) runs one `MovementController::Update` (0x00A644E0) itself on a copy of
    /// the creature's frame, and sets the creature's orientation from it, when the byte at the movement controller's +0x74 is
    /// clear (`CMP byte ptr [EDI+0x74], 0` at 0x007A534A). That is the creature's +0xAA4 (the controller sits at creature
    /// +0xA30), the byte `CCCreature::SetVisible` stores its argument in (0x006AA8E2); the move update tests it too
    /// (0x007A94EC). A creature drawn has its controller stepped by its own update alone (the anim controller's, the app's
    /// walk); one not drawn gets this step too, in the command's step. After `SetDesiredFacing` (0x00A638B0: state 4 from
    /// idle, the angle over [`TURN_ANGLE`]) the update's state 4 turns by `TurnTowardMovement` ([`fast_turn`]) toward
    /// `toward`, the way asked, for the creature's update milliseconds (the frame's +0x30, `ObjectTimer` +8, whole). Only the
    /// orientation is written back: the step's place is dropped, as the exe's is. A creature moving (states 1, 2) or stopping
    /// (3) is turned toward its way by its own update, not toward the facing asked.
    pub fn turn_toward_update(&mut self, drawn: bool, toward: Vec3, ms: i32) {
        if drawn || !matches!(self.motion, Motion::Idle | Motion::Turning) {
            return;
        }
        self.orientation = fast_turn(self.orientation, toward, ms);
    }
}

/// A standing turn begun (state 4): the angle in degrees and the side its clip is chosen by (`EnterTurnInPlace` 0x00A6AFF0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandingTurn {
    pub degrees: f32,
    pub left: bool,
}

#[cfg(test)]
mod start_restart_tests {
    //! The anim controller's side of a move, frame by frame in the order the walk system takes it: `UpdateSpeed`
    //! (0x00A635D0) writes the target speed, `PushAnimInput` (0x00A63520) gives it to `SetInput` (0x00A6B180), and
    //! `UpdateMotion` (0x00A6BD80) in mode 4 begins the start again for a run.

    use super::*;
    use crate::ai::movement::MoveFlags;
    use crate::ai::movement::transition::restarts_start;

    /// Fixture: a walking speed (an appearance's Game_WalkSpeed), metres a second.
    const WALK: f32 = 1.5;
    /// Fixture: a running speed (Game_RunSpeed).
    const RUN: f32 = 4.5;
    /// Fixture: a 60 Hz frame as the controller takes it, whole milliseconds.
    const FRAME_MS: i32 = 16;
    /// Fixture: how far the start clip has played, milliseconds, inside the restart's quarter second.
    const EARLY_MS: i32 = 100;
    /// Fixture: a stop clip's row its clips' event 25 named.
    const STOP_ROW: i32 = 74;

    fn walker() -> MovementController {
        MovementController {
            walk_speed: WALK,
            run_speed: RUN,
            path: vec![Vec3::ZERO, Vec3::Y * 10.0],
            next: 1,
            ..Default::default()
        }
    }

    /// Fixture: the creature is drawn (the byte +0x74), so its anim controller runs.
    const DRAWN: bool = true;
    /// Fixture: the row of the start clip held.
    const START_ROW: i32 = 84;

    /// The start clip a drawn creature plays as it sets off (the anim controller's mode 4).
    fn start() -> Held {
        Held {
            kind: crate::ai::movement::transition::Kind::Start,
            row: START_ROW,
            node: (),
        }
    }

    /// One frame of a mover: the speed toward `pace` (a start held from an earlier frame: at once) and the target speed
    /// pushed to the anim controller; answers whether `UpdateMotion` in mode 4 begins the start again.
    fn frame(w: &mut MovementController, pace: f32, start_held: bool) -> bool {
        w.anim
            .set_mode(start_held.then(start).map_or(Mode::Motion, Mode::Transition));
        w.step_speed(true, pace, FRAME_MS, DRAWN);
        let previous = w.push_anim_target();
        start_held && restarts_start(EARLY_MS, previous, w.anim.target_speed, w.run_speed)
    }

    /// A run sets off from standing: in its first frame `FollowPath` (0x00A64350) steps the speed before the anim
    /// controller's update has entered the start (`UpdateAnimController` 0x00A63CE0 comes after it in `Update`
    /// 0x00A644E0), so the speed climbs from 0 at 8 m/s²; from the next frame, the start held (mode 4), `UpdateSpeed`
    /// (0x00A635D0, 0x00A63603) gives it the pace whole. A creature not drawn has no anim controller and always climbs.
    #[test]
    fn a_run_set_off_climbs_in_its_first_frame_and_takes_its_pace_once_its_start_plays() {
        let mut w = walker();
        w.set_off();
        frame(&mut w, RUN, false);
        assert_eq!(
            w.speed,
            crate::ai::movement::update_speed(0.0, RUN, FRAME_MS, false, 0.0)
        );
        assert!(w.speed < RUN, "the set-off frame climbs: {}", w.speed);
        frame(&mut w, RUN, true);
        assert_eq!(w.speed, RUN, "the start held: the pace at once");

        let mut hidden = walker();
        hidden.set_off();
        hidden.anim.set_mode(Mode::Transition(start()));
        hidden.step_speed(true, RUN, FRAME_MS, !DRAWN);
        assert!(hidden.speed < RUN, "not drawn: no anim mode is read");
    }

    /// `EnterStart` (0x00A6AE30) chooses the start by the move direction this frame's `FollowPath` (0x00A64350) has just
    /// stored (+0x80), which the anim input carries (+0xF0): a run facing +y whose path turns 20 cm to its right and then
    /// runs back behind it aims, on the follower's first call, past the near waypoint at the one after it, so it sets off
    /// with the start that turns it about (row 87, the 180-degree run to the right), not the 90-degree one the way to the
    /// near waypoint would give (row 91).
    #[test]
    fn a_start_is_chosen_by_the_way_the_frames_step_went() {
        /// Fixture: the near waypoint, 20 cm to the creature's right: within the half metre the follower looks past.
        const NEAR: Vec3 = Vec3::new(0.2, 0.0, 0.0);
        /// Fixture: the waypoint after it, five metres behind.
        const BEHIND: Vec3 = Vec3::new(0.2, -5.0, 0.0);
        /// The 180-degree run start to the right, and the 90-degree one (`EnterStart`'s rows 0x57 and 0x5B).
        const ABOUT_RIGHT: i32 = 87;
        const QUARTER_RIGHT: i32 = 91;
        let mut w = MovementController::<()> {
            run_speed: RUN,
            path: vec![Vec3::ZERO, NEAR, BEHIND],
            next: 1,
            ..Default::default()
        };
        w.set_off();
        w.step_speed(true, RUN, FRAME_MS, DRAWN);
        let points: Vec<Vec2> = w.path.iter().map(|p| p.xy()).collect();
        let followed = crate::ai::movement::follow_path(crate::ai::movement::FollowPathInput {
            remaining: w.distance_to_end(Vec3::ZERO),
            guard: Some(0.0),
            travel_left: 0.0,
            here: Vec2::ZERO,
            path: &points,
            next: w.next,
            stop_radius: 0.0,
            step: crate::ai::movement::step_length(w.speed, FRAME_MS),
            slope: 1.0,
            previous: w.move_dir,
            fresh: true,
            target_direction: None,
        })
        .step
        .expect("a distance left: the follower steps");
        w.move_dir = followed.move_dir;
        // The follower's desired facing along its way, which the move flags' forward bit reads.
        w.desired_facing = followed.desired_facing.extend(0.0);
        assert_eq!(w.start_clip(true).map(|s| s.0), Some(ABOUT_RIGHT));
        w.move_dir = NEAR.xy().normalized();
        assert_eq!(
            w.start_clip(true).map(|s| s.0),
            Some(QUARTER_RIGHT),
            "the way to the near waypoint alone"
        );
    }

    /// A walk set off and turned to a run while its start clip has played less than a quarter second: the next frame's
    /// target speed is a run's where the last was a walk's, and the start is begun again (0x00A6BDEF), once.
    #[test]
    fn update_motion_0x00a6bd80_begins_a_walks_start_again_for_a_run() {
        let mut w = walker();
        w.set_off();
        // The set-off frame (mode 1 to 4): `UpdateMotion` takes the mode-1 branch, no restart test.
        assert!(!frame(&mut w, WALK, false));
        assert_eq!(w.anim.target_speed, WALK);
        // The run asked: +0xD8 the walk's, +0x138 the run's.
        assert!(frame(&mut w, RUN, true));
        // The frame after: both the run's.
        assert!(!frame(&mut w, RUN, true));
    }

    /// A run set off as a run is never begun again: its first input's target is a run's, and the set-off frame takes the
    /// mode-1 branch, so no frame in mode 4 sees a walk's before a run's.
    #[test]
    fn update_motion_0x00a6bd80_leaves_a_runs_start() {
        let mut w = walker();
        w.set_off();
        assert!(!frame(&mut w, RUN, false));
        assert!(!frame(&mut w, RUN, true));
        // A run turned to a walk is not a restart either (0x00A6BDDC: last frame's is a run's).
        assert!(!frame(&mut w, WALK, true));
    }

    /// `OnEnterStartMode` (0x00A6B710, 0x00A6B714..0x00A6B719): the loops' phase an event 26 left is zeroed, so the loops'
    /// next restart is at 0; the start's lock (+0x6E) and the standing ask are not its.
    #[test]
    fn on_enter_start_mode_0x00a6b710_zeroes_the_loops_phase() {
        let mut w = walker();
        w.anim.leaf_phase.set_from_text("21");
        w.anim.start_locked = true;
        w.turning = Some(Vec3::X);
        w.anim.enter_start_mode();
        assert_eq!(w.anim.leaf_phase, LeafPhase::default());
        assert_eq!(w.anim.leaf_phase.restart(false, 0.0, 0.0), Some(0.0));
        assert!(w.anim.start_locked);
        assert_eq!(w.turning, Some(Vec3::X));
    }

    /// `OnEnterStartMode` (0x00A6B710, 0x00A6B71F): the stop row named (+0x60) is forgotten, so the chooser has none.
    #[test]
    fn on_enter_start_mode_0x00a6b710_forgets_the_stop_row() {
        let mut w = walker();
        w.anim.stop_row = STOP_ROW;
        w.anim.enter_start_mode();
        assert_eq!(w.anim.stop_row, 0);
        assert_eq!(crate::ai::movement::transition::stop_row(w.anim.stop_row), None);
    }

    /// Setting off from idle (`UpdateMotion` 0x00A6BDA2: mode 1 to 4) enters the start: the phase and the stop row go with
    /// the state's change to moving.
    #[test]
    fn on_enter_start_mode_0x00a6b710_setting_off_from_idle_enters_it() {
        let mut w = walker();
        w.anim.stop_row = STOP_ROW;
        w.anim.leaf_phase.set_from_text("34");
        w.set_off();
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!(w.anim.stop_row, 0);
        assert_eq!(w.anim.leaf_phase, LeafPhase::default());
    }

    /// A start begun again from a start (mode 4 to 4, `UpdateMotion` 0x00A6BDF5) enters it too: a phase or a stop row named
    /// under the first start is cleared, the state left moving.
    #[test]
    fn on_enter_start_mode_0x00a6b710_a_start_begun_again_clears_them_too() {
        let mut w = walker();
        w.set_off();
        w.anim.stop_row = STOP_ROW;
        w.anim.leaf_phase.set_from_text("4");
        w.anim.enter_start_mode();
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!(w.anim.stop_row, 0);
        assert_eq!(w.anim.leaf_phase, LeafPhase::default());
    }

    /// `UpdateMotion`'s head (0x00A6BD88..0x00A6BD98): a move that turns from forward to backward forgets the stop clip
    /// named; one that keeps its way keeps it; flags with no motion bit (`UpdateNoMotion`) forget nothing but are kept, so
    /// the next frame compares with them (0x00A6BF59).
    #[test]
    fn update_motion_0x00a6bd80_forgets_the_stop_when_the_backward_bit_changes() {
        let forward = MoveFlags {
            forward: true,
            ..MoveFlags::NONE
        };
        let backward = MoveFlags {
            backward: true,
            ..MoveFlags::NONE
        };
        let mut w = walker();
        w.anim.stop_row = STOP_ROW;
        w.anim.update_flags(forward);
        assert_eq!(w.anim.stop_row, STOP_ROW, "no backward bit before nor now");
        w.anim.update_flags(forward);
        assert_eq!(w.anim.stop_row, STOP_ROW, "the same way");
        w.anim.update_flags(backward);
        assert_eq!(w.anim.stop_row, 0, "forward to backward");

        w.anim.stop_row = STOP_ROW;
        w.anim.update_flags(MoveFlags::NONE);
        assert_eq!(
            w.anim.stop_row, STOP_ROW,
            "no motion bit: `UpdateNoMotion`, nothing forgotten"
        );
        assert_eq!(w.anim.kept_flags, MoveFlags::NONE);
        w.anim.update_flags(forward);
        assert_eq!(
            w.anim.stop_row, STOP_ROW,
            "compared with the kept none, not the backward before it"
        );
    }

    /// `UpdateMotion` in the stop's mode (8) or the turn's (0x10), 0x00A6BDA7..0x00A6BE04: a new move cuts the stop or the
    /// turn at once and sets off as from idle (`SetMode(4, 0)`), its start entered: the stop row named forgotten.
    #[test]
    fn update_motion_0x00a6bd80_a_move_cuts_a_stop_or_a_turn_and_sets_off() {
        for from in [Motion::Stopping, Motion::Turning] {
            let mut w = walker();
            w.set_state(from);
            w.anim.stop_row = STOP_ROW;
            w.set_state(Motion::Idle);
            w.set_off();
            assert_eq!(w.motion, Motion::Moving, "from {from:?}");
            assert_eq!(w.anim.stop_row, 0, "from {from:?}");
        }
    }

    /// `UpdateMotion` in the motion mode (2): neither a set-off nor a restart (0x00A6BDB4 `JNZ` to the return); with the
    /// way kept, the stop row named stays and the controller keeps moving.
    #[test]
    fn update_motion_0x00a6bd80_leaves_the_motion_mode_as_it_is() {
        let forward = MoveFlags {
            forward: true,
            ..MoveFlags::NONE
        };
        let mut w = walker();
        w.set_off();
        w.anim.stop_row = STOP_ROW;
        w.anim.update_flags(forward);
        w.anim.update_flags(forward);
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!(w.anim.stop_row, STOP_ROW);
    }
}

#[cfg(test)]
mod move_weight_tests {
    use super::*;
    use crate::ai::movement::WEIGHT_RATE;

    /// Fixture: a frame, seconds.
    const FRAME: f32 = 0.1;
    /// Fixture: a lean to the left.
    const LEAN: (f32, f32) = (0.25, 0.0);

    /// A walk begun stands at its targets at once (Paragon's blend is a ratio: the exe's rise from 0 is the mode's own
    /// fade-in), all of `runf` and no lean where the controller sets them not; then each weight goes toward what the
    /// controller sets at 4 a second (`UpdateMotionWeights` 0x00A6B7A0), and one it does not set goes on toward the target it
    /// last had.
    #[test]
    fn a_walk_begins_at_its_targets_and_then_fades_toward_them() {
        let mut c = MovementController::<()> {
            motion: Motion::Moving,
            ..Default::default()
        };
        c.anim.set_move_weights(true, 0.0, None, None);
        assert_eq!(
            c.anim.weights.map(|w| w.weights()),
            Some(MoveWeights {
                run: 0.0,
                straight: ALL_OF_RUNF,
                left: NO_LEAN,
                right: NO_LEAN,
            })
        );
        c.anim.set_move_weights(true, 1.0, None, Some(LEAN));
        let w = c.anim.weights.as_mut().unwrap().update(FRAME);
        assert!((w.run - WEIGHT_RATE * FRAME).abs() < 1e-6, "{w:?}");
        assert!((w.left - LEAN.0).abs() < 1e-6, "{w:?}");
        assert_eq!(w.straight, ALL_OF_RUNF);
    }

    /// Not walking the controller sets no weight (a stop, mode 8: they stand); idle with no transition held the tree has
    /// faded and its weights are zeroed (`DeactivateWhenFaded` 0x00A69DF0), so the next walk begins at its targets again.
    #[test]
    fn a_stop_keeps_the_weights_and_idle_zeroes_them() {
        let mut c = MovementController::<()> {
            motion: Motion::Stopping,
            ..Default::default()
        };
        c.anim.set_mode(Mode::Motion);
        c.anim.set_move_weights(true, 1.0, None, None);
        c.anim.set_move_weights(false, 0.0, None, None);
        assert!(c.anim.weights.is_some(), "a stop sets none: they stand");
        c.motion = Motion::Idle;
        c.anim.set_mode(Mode::Idle);
        c.anim.set_move_weights(false, 0.0, None, None);
        assert!(c.anim.weights.is_none());
    }
}

/// `MovementController::HardStop` (0x00A63AF0) and the animation controller's `HardStop` it ends in (0x00A6BE10).
#[cfg(test)]
mod hard_stop_tests {
    use super::*;
    use crate::ai::movement::transition::Kind;

    /// Fixture: an object id a move target names.
    const TARGET: u32 = 7;

    /// A controller running a path toward a move target, the keys driving it, a start clip held and its tree weighed.
    fn running() -> MovementController {
        let mut c = MovementController {
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            motion: Motion::Moving,
            running: true,
            speed: 5.0,
            target_speed: 5.0,
            driven: true,
            move_target: Some(TARGET),
            ..Default::default()
        };
        c.anim.set_mode(Mode::Transition(Held {
            kind: Kind::Start,
            row: 3,
            node: (),
        }));
        c.anim.weights = Some(MoveTweens::at(MoveWeights {
            run: 1.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        }));
        c
    }

    /// 0x00A6BE1D: `SetMode(1, 0)` from the motion mode runs `EnterIdle` (0x00A6ABF0), whose call at 0x00A6AC1D resets the
    /// lean controller (`LeanController::Reset` 0x00A6E200).
    #[test]
    fn hard_stop_0x00a63af0_resets_the_lean() {
        let mut c = running();
        c.anim.lean.update(100, Vec2::X);
        c.anim.lean.update(100, Vec2::Y);
        assert_ne!(c.anim.lean, Lean::default());
        c.hard_stop();
        assert_eq!(c.anim.lean, Lean::default());
    }

    /// 0x00A6BE1D: `SetMode(1, 0)` enters idle, whose `ClearTransition` (0x00A6A2B0) lets the held clip go, whatever its kind.
    #[test]
    fn hard_stop_0x00a63af0_lets_the_held_clip_go() {
        for kind in [Kind::Start, Kind::Stop, Kind::Turn] {
            let mut c = running();
            c.anim.set_mode(Mode::Transition(Held { kind, row: 3, node: () }));
            c.hard_stop();
            assert_eq!(c.anim.held(), None, "{kind:?}");
        }
    }

    /// 0x00A6BE24: `ZeroTreeWeights` (0x00A69CF0) zeroes the movement tree's weights.
    #[test]
    fn hard_stop_0x00a63af0_zeroes_the_tree_weights() {
        let mut c = running();
        c.hard_stop();
        assert!(c.anim.weights.is_none());
    }

    /// Neither `SetState`, `EnterIdle`, `ClearTransition`, `ZeroTreeWeights` nor `StopLeafClips` writes the stop row named
    /// (+0x60), the start's lock (+0x6E) or the desired facing (+0x8C).
    #[test]
    fn hard_stop_0x00a63af0_keeps_the_stop_row_the_lock_and_the_desired_facing() {
        let mut c = running();
        c.anim.stop_row = 74;
        c.anim.start_locked = true;
        c.desired_facing = Vec3::X;
        c.hard_stop();
        assert_eq!(c.anim.stop_row, 74);
        assert!(c.anim.start_locked);
        assert_eq!(c.desired_facing, Vec3::X);
    }

    /// 0x00A6BE13..0x00A6BE1D: from any mode the animation controller ends idle (mode 1) with no transition clip held:
    /// from a start, a stop or a turn, `SetMode(1, 0)` -> `OnEnterIdleMode` -> `ClearTransition` (0x00A6B6ED) zeroes +0x5C.
    #[test]
    fn hard_stop_0x00a6be10_ends_idle_with_no_clip_from_any_mode() {
        for (motion, kind) in [
            (Motion::Moving, Kind::Start),
            (Motion::Stopping, Kind::Stop),
            (Motion::Turning, Kind::Turn),
            (Motion::Idle, Kind::Turn),
        ] {
            let mut c = MovementController::<()> {
                motion,
                ..Default::default()
            };
            c.anim.set_mode(Mode::Transition(Held { kind, row: 3, node: () }));
            c.hard_stop();
            assert_eq!(c.motion, Motion::Idle, "{motion:?}");
            assert_eq!(c.anim.held(), None, "{motion:?} {kind:?}");
        }
    }

    /// 0x00A6BE17: already idle (mode 1), `SetMode` is skipped and idle is not entered again: nothing of `EnterIdle`
    /// (0x00A6ABF0) runs, so its `DeactivateWhenFaded` does not clear the active byte (+0x70), which `HardStop` itself
    /// never writes; no clip is held and the lean stays at rest.
    #[test]
    fn hard_stop_0x00a6be10_does_not_reenter_idle_when_already_idle() {
        let mut c = MovementController::<()>::default();
        c.anim.active = true;
        c.hard_stop();
        assert!(c.anim.active, "+0x70 is not written");
        assert_eq!(c.motion, Motion::Idle);
        assert_eq!(c.anim.held(), None);
        assert_eq!(c.anim.lean, Lean::default());
    }

    /// 0x00A6BE24: `ZeroTreeWeights` (0x00A69CF0) runs whatever the mode, after the `JZ` at 0x00A6BE17 joins: an idle
    /// controller whose tree still stands has its weights zeroed too.
    #[test]
    fn hard_stop_0x00a6be10_zeroes_the_weights_even_from_idle() {
        let mut c = MovementController::<()>::default();
        c.anim.weights = Some(MoveTweens::at(MoveWeights {
            run: 1.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        }));
        c.hard_stop();
        assert!(c.anim.weights.is_none());
    }

    /// 0x00A6BE2C: `StopLeafClips` (0x00A69AA0) stops the walk and run loops whatever the mode. The app plays them only while
    /// the controller's speed is past a walk's (walk.rs, `walking`), so a hard stop from any moving state leaves it 0 and the
    /// loops are stopped as a group.
    #[test]
    fn hard_stop_0x00a6be10_leaves_no_speed_for_the_leaf_loops() {
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut c = MovementController::<()> {
                motion,
                speed: 5.0,
                target_speed: 5.0,
                ..Default::default()
            };
            c.hard_stop();
            assert_eq!((c.speed, c.target_speed), (0.0, 0.0), "{motion:?}");
        }
    }

    /// `StopLeafClips` writes only +0x6D and +0x68 (0x00A69AAD, 0x00A69ACA); the phase an event 26 left (`leafStartOffset`,
    /// which `StartLeafClips` 0x00A69AD0 consumes) is kept for the loops' next start.
    #[test]
    fn hard_stop_0x00a6be10_keeps_the_leaf_phase() {
        let mut c = running();
        c.anim.leaf_phase.set_from_text("21");
        let kept = c.anim.leaf_phase;
        c.hard_stop();
        assert_eq!(c.anim.leaf_phase, kept);
        assert_ne!(c.anim.leaf_phase, LeafPhase::default());
    }
}

#[cfg(test)]
mod on_enter_idle_mode_tests {
    use super::*;
    use crate::ai::movement::transition::Kind;

    /// Fixture: the row of a held transition clip.
    const ROW: i32 = 3;

    /// A controller in the state the anim controller's mode `kind` holds (mode 4 a start and 8 a stop with the controller
    /// moving or stopping, 0x10 a turn while it turns), that clip held, and its lean off its rest.
    fn holding(kind: Option<Kind>) -> MovementController {
        let motion = match kind {
            None | Some(Kind::Start) => Motion::Moving,
            Some(Kind::Stop) => Motion::Stopping,
            Some(Kind::Turn) => Motion::Turning,
        };
        let mut c = MovementController {
            motion,
            ..Default::default()
        };
        c.anim.set_mode(match kind {
            Some(kind) => Mode::Transition(Held {
                kind,
                row: ROW,
                node: (),
            }),
            None => Mode::Motion,
        });
        c.anim.lean.update(100, Vec2::X);
        c.anim.lean.update(100, Vec2::Y);
        assert_ne!(c.anim.lean, Lean::default());
        c
    }

    /// The modes the idle is entered from (motion 2 with nothing held, start 4, stop 8, turn 0x10).
    const LEFT_MODES: [Option<Kind>; 4] = [None, Some(Kind::Start), Some(Kind::Stop), Some(Kind::Turn)];

    /// 0x00A6B6CF, 0x00A6B6E6: from the modes 2, 4, 8 and 0x10 (the byte table at 0x00A6B700) `EnterIdle` (0x00A6ABF0) runs,
    /// whose call at 0x00A6AC1D resets the lean controller (`LeanController::Reset` 0x00A6E200).
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_from_each_moving_mode_resets_the_lean() {
        for kind in LEFT_MODES {
            let mut c = holding(kind);
            c.hard_stop();
            assert_eq!(c.anim.lean, Lean::default(), "{kind:?}");
        }
    }

    /// 0x00A6B6ED: `ClearTransition` (0x00A6A2B0) runs whatever mode is left, and lets the held start, stop or turn clip go
    /// (+0x5C zeroed at 0x00A6A2F4).
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_lets_the_held_clip_of_any_mode_go() {
        for kind in LEFT_MODES {
            let mut c = holding(kind);
            c.hard_stop();
            assert_eq!(c.anim.held(), None, "{kind:?}");
            assert_eq!(c.motion, Motion::Idle, "{kind:?}");
        }
    }

    /// 0x00A6A2B8: from the motion mode nothing is held, and `ClearTransition` leaves nothing held; the stop row named (+0x60),
    /// which `ClearTransition` does not write, is kept.
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_with_nothing_held_clears_nothing_more() {
        let mut c = holding(None);
        c.anim.stop_row = 74;
        c.hard_stop();
        assert_eq!(c.anim.held(), None);
        assert_eq!(c.anim.stop_row, 74);
    }
}

#[cfg(test)]
mod update_anim_controller_tests {
    //! `MovementController::UpdateAnimController` (0x00A63CE0): `PushAnimInput` (0x00A63520), then, with an anim controller,
    //! `MovementAnimController::Update` (0x00A6BF00).
    use super::*;
    use crate::ai::movement::{MoveFlags, compute_move_flags};

    /// Fixture: a stop clip's row its clips' event 25 named.
    const STOP_ROW: i32 = 74;

    /// A controller running north-east, facing north, turning toward east, the flags it kept a backward move's.
    fn running() -> MovementController<()> {
        let mut w = MovementController {
            motion: Motion::Moving,
            speed: 4.0,
            move_dir: Vec2::new(0.6, 0.8),
            desired_facing: Vec3::X,
            orientation: Vec3::Y,
            slope: Some(0.5),
            ..Default::default()
        };
        w.anim.z = 1.0;
        w.anim.stop_row = STOP_ROW;
        w.anim.kept_flags = MoveFlags {
            backward: true,
            ..MoveFlags::NONE
        };
        w
    }

    /// `Update` (0x00A63CFB) runs after the push: the flags kept (+0x44) are this frame's input's, not the last frame's.
    #[test]
    fn update_anim_controller_0x00a63ce0_keeps_this_frames_flags() {
        let mut w = running();
        let first = w.update_anim_controller(true, 0.0, false).unwrap();
        assert_eq!(w.anim.kept_flags, compute_move_flags(&first));
        w.desired_facing = Vec3::new(-1.0, 0.0, 0.0);
        w.move_dir = Vec2::new(-0.6, 0.8);
        let second = w.update_anim_controller(true, 0.0, false).unwrap();
        assert_ne!(compute_move_flags(&first), compute_move_flags(&second));
        assert_eq!(w.anim.kept_flags, compute_move_flags(&second));
    }

    /// `Update` keeps no flags standing or stopping (states 0 and 3, 0x00A6BF22), whatever the input; moving or turning it
    /// keeps `ComputeMoveFlags`' (0x00A6A0B0).
    #[test]
    fn update_anim_controller_0x00a63ce0_keeps_no_flags_standing_or_stopping() {
        for motion in [Motion::Idle, Motion::Stopping] {
            let mut w = running();
            w.motion = motion;
            w.update_anim_controller(true, 0.0, false).unwrap();
            assert_eq!(w.anim.kept_flags, MoveFlags::NONE, "{motion:?}");
        }
        for motion in [Motion::Moving, Motion::Turning] {
            let mut w = running();
            w.motion = motion;
            let input = w.update_anim_controller(true, 0.0, false).unwrap();
            assert_eq!(w.anim.kept_flags, compute_move_flags(&input), "{motion:?}");
        }
    }

    /// A forward move after the kept backward one: `UpdateMotion` (0x00A6BD80) forgets the stop clip named (+0x60). Standing,
    /// no motion bit: `UpdateNoMotion`, nothing forgotten.
    #[test]
    fn update_anim_controller_0x00a63ce0_forgets_the_stop_when_the_backward_bit_changes() {
        let mut w = running();
        let input = w.update_anim_controller(true, 0.0, false).unwrap();
        let flags = compute_move_flags(&input);
        assert!(flags.forward && !flags.backward, "{flags:?}");
        assert_eq!(w.anim.stop_row, 0);

        let mut w = running();
        w.motion = Motion::Idle;
        w.update_anim_controller(true, 0.0, false).unwrap();
        assert_eq!(w.anim.stop_row, STOP_ROW);
    }
}

/// `MovementAnimController::OnAnimEvent` (0x00A6BFA0) case 0x19 on the controller: the stop row named (+0x60) by the clip
/// raising event 25, in the anim controller's mode and with the tree's weights.
#[cfg(test)]
mod on_anim_event {
    use super::*;
    use crate::ai::movement::MoveFlags;
    use crate::ai::movement::transition::{Held, Kind, RUN_LOOP_ROWS, WALK_LOOP_ROWS};

    /// A controller moving (mode 2: no transition held) with its tree at `run` (paramWalk the rest), going backward or not.
    fn moving(run: f32, backward: bool) -> MovementController {
        let mut c = MovementController::default();
        c.set_state(Motion::Moving);
        c.anim.set_mode(Mode::Motion);
        c.anim.weights = Some(MoveTweens::at_facing(
            MoveWeights {
                run,
                straight: 1.0,
                left: 0.0,
                right: 0.0,
            },
            backward,
        ));
        c.anim.kept_flags = MoveFlags {
            backward,
            forward: !backward,
            ..MoveFlags::NONE
        };
        c
    }

    /// 0x00A6C239..0x00A6C262: a run loop's event in mode 2 with its run dominant stores the named row.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_run_loop_stores_the_named_row() {
        let mut c = moving(0.8, false);
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 75);
    }

    /// 0x00A6C143: the walk above the run keeps the row named before.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_run_loop_walking_keeps_the_row_before() {
        let mut c = moving(0.2, false);
        c.anim.stop_row = 74;
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 74);
    }

    /// 0x00A6C10C: with a transition clip held the anim controller is not in mode 2, and a loop's event stores nothing; nor
    /// does it in the pause.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_loop_out_of_mode_2_stores_nothing() {
        let mut c = moving(0.8, false);
        c.anim.set_mode(Mode::Transition(Held {
            kind: Kind::Start,
            row: 84,
            node: (),
        }));
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 0);
        let mut c = moving(0.8, false);
        c.set_state(Motion::Stopping);
        // A stop with no clip falls to the pause at once (`EndTransition` 0x00A6BF70): mode 1, out of the loops.
        c.anim.set_mode(Mode::Idle);
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 0);
    }

    /// 0x00A6C1CB: a transition clip's event stores at once, held or not, moving or not.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_transition_clip_stores_at_once() {
        let mut c = MovementController::default();
        c.anim.set_mode(Mode::Transition(Held {
            kind: Kind::Start,
            row: 84,
            node: (),
        }));
        c.anim.on_set_transition(84, 97);
        assert_eq!(c.anim.stop_row, 97);
    }

    /// 0x00A6C256..0x00A6C262: a text naming no row stores 0, forgetting the stop named before.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_name_of_no_row_clears_the_stop() {
        let mut c = moving(0.8, false);
        c.anim.stop_row = 74;
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 0);
        assert_eq!(c.anim.stop_row, 0);
    }

    /// `GetWeight` (0x00A5EFA0) of a zeroed tree is 0 for every name: the compares tie, so a loop in mode 2 still stores.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_zeroed_tree_ties_and_stores() {
        let mut c = moving(0.8, false);
        c.anim.weights = None;
        assert_eq!(
            c.anim.loop_weights(),
            crate::ai::movement::transition::LoopWeights::default()
        );
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 75);
        c.anim.on_set_transition(WALK_LOOP_ROWS[0], 74);
        assert_eq!(c.anim.stop_row, 74);
    }

    /// 0x00A6C15B..0x00A6C1C1: a walk loop's event stores walking forward, not walking backward (paramWalkBackward 1 and
    /// paramWalkForward 0 by the backward bit, `UpdateMotionWeights` 0x00A6B930..0x00A6B99C), nor running.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_walk_loop_stores_only_walking_forward() {
        let mut c = moving(0.2, false);
        c.anim.on_set_transition(WALK_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 75);
        let mut c = moving(0.2, true);
        c.anim.on_set_transition(WALK_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 0);
        let mut c = moving(0.8, false);
        c.anim.on_set_transition(WALK_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 0);
    }

    /// paramWalk is the rest of paramRun (`UpdateMotionWeights` 0x00A6B7A0 sets 1 - run): a run of a half ties and stores
    /// for both loops.
    #[test]
    fn on_anim_event_0x00a6bfa0_paramwalk_is_the_rest_of_paramrun() {
        let c = moving(0.5, false);
        let w = c.anim.loop_weights();
        assert_eq!((w.run, w.walk, w.forward, w.backward), (0.5, 0.5, 1.0, 0.0));
        let mut c = moving(0.5, false);
        c.anim.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.anim.stop_row, 75);
        c.anim.on_set_transition(WALK_LOOP_ROWS[0], 74);
        assert_eq!(c.anim.stop_row, 74);
    }

    /// A controller holding a transition clip of a row.
    fn holding(kind: Kind, row: i32) -> MovementController {
        let mut c = MovementController::default();
        c.anim.set_mode(Mode::Transition(Held { kind, row, node: () }));
        c
    }

    /// 0x00A6C03F..0x00A6C073 and 0x00A6C07C..0x00A6C0B0: event 23 raised by the clip held sets the lock (+0x6E), event 24
    /// clears it; the test is asked of the row held (+0x5C).
    #[test]
    fn on_anim_event_0x00a6bfa0_the_held_clip_locks_and_unlocks_its_start() {
        let mut c = holding(Kind::Start, 84);
        c.anim.on_mvmt_lock(true, |row| row == 84);
        assert!(c.anim.start_locked);
        c.anim.on_mvmt_lock(false, |row| row == 84);
        assert!(!c.anim.start_locked);
    }

    /// 0x00A6C05A, 0x00A6C06D, 0x00A6C097, 0x00A6C0AA: an event of a clip that is not the one held, or with none held,
    /// leaves the lock as it was, set or clear.
    #[test]
    fn on_anim_event_0x00a6bfa0_another_clip_leaves_the_lock() {
        let mut c = holding(Kind::Start, 84);
        c.anim.on_mvmt_lock(true, |row| row == 85);
        assert!(!c.anim.start_locked);
        c.anim.start_locked = true;
        c.anim.on_mvmt_lock(false, |row| row == 85);
        assert!(c.anim.start_locked);
        let mut c = MovementController::<()>::default();
        c.anim.on_mvmt_lock(true, |_| true);
        assert!(!c.anim.start_locked);
    }

    /// The lock cases test no mode (no load of +0x54 from 0x00A6C03F to 0x00A6C073): a held stop or turn raising event 23
    /// sets the byte
    /// as a start does.
    #[test]
    fn on_anim_event_0x00a6bfa0_the_lock_tests_no_mode() {
        for kind in [Kind::Stop, Kind::Turn] {
            let mut c = holding(kind, 74);
            c.anim.on_mvmt_lock(true, |row| row == 74);
            assert!(c.anim.start_locked, "{kind:?}");
        }
    }
}

#[cfg(test)]
mod facing_asked_once_tests {
    use super::*;

    /// Fixture: the creature is drawn (the byte +0x74) and holds no root-motion clip.
    const DRAWN: bool = true;
    const NO_CLIP: bool = false;

    /// A controller standing idle, facing north.
    fn standing() -> MovementController {
        MovementController {
            orientation: Vec3::Y,
            ..Default::default()
        }
    }

    /// When a facing more than a degree off its own is asked of a movement controller that stands idle and is free of a
    /// root-motion clip, the controller shall keep the direction on the ground as its desired facing and go to its standing
    /// turn, its orientation left for its updates to turn. [`MovementController::SetDesiredFacing` 0x00A638B0: the store at
    /// 0x00A6391B, `SetState(4)` at 0x00A6398D]
    #[test]
    fn a_facing_asked_of_an_idle_controller_begins_its_standing_turn() {
        let mut c = standing();
        // East and up: only its part on the ground is kept.
        let turn = c
            .set_desired_facing_once(Vec3::new(3.0, 0.0, 4.0), DRAWN, NO_CLIP)
            .expect("the turn begins");
        assert_eq!(c.motion, Motion::Turning);
        assert!((c.desired_facing.x - 1.0).abs() < 1e-6 && c.desired_facing.y.abs() < 1e-6);
        assert_eq!(c.desired_facing.z, 0.0);
        assert!((turn.degrees - 90.0).abs() < 1e-3, "{turn:?}");
        assert_eq!(c.orientation, Vec3::Y);
    }

    /// While a movement controller is not idle, or stands held by a root-motion clip, or already faces the direction, a
    /// facing asked of it shall only be kept as its desired facing, its state as it was; and a direction of no length shall
    /// clear the desired facing. [`MovementController::SetDesiredFacing` 0x00A638B0: the state test at 0x00A6396B.., the
    /// angle's at 0x00A63969, the clear at 0x00A63999]
    #[test]
    fn a_facing_asked_of_a_controller_not_free_to_turn_is_only_kept() {
        // Walking: the follower's next step writes its own over it.
        let mut walking = standing();
        walking.motion = Motion::Moving;
        assert_eq!(walking.set_desired_facing_once(Vec3::X, DRAWN, NO_CLIP), None);
        assert_eq!(walking.motion, Motion::Moving);
        assert_eq!(walking.desired_facing, Vec3::X);
        // Standing, drawn, a root-motion clip held: kept, never begun.
        let mut held = standing();
        assert_eq!(held.set_desired_facing_once(Vec3::X, DRAWN, true), None);
        assert_eq!(held.motion, Motion::Idle);
        assert_eq!(held.desired_facing, Vec3::X);
        // Already faced: nothing to turn.
        let mut faced = standing();
        assert_eq!(faced.set_desired_facing_once(Vec3::Y, DRAWN, NO_CLIP), None);
        assert_eq!(faced.motion, Motion::Idle);
        // No direction: the desired facing is cleared.
        let mut cleared = standing();
        cleared.desired_facing = Vec3::X;
        assert_eq!(cleared.set_desired_facing_once(Vec3::ZERO, DRAWN, NO_CLIP), None);
        assert_eq!(cleared.desired_facing, Vec3::ZERO);
    }
}
