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

use super::controller::Slide;
use super::motion::Lean;
use super::transition::{Held, fast_turn, turns_left};
use super::{
    DesiredFacing, LeafPhase, Motion, MoveShare, MoveTweens, MoveWeights, TURN_ANGLE, advance_waypoint,
    set_desired_facing,
};
use crate::ai::pathfinding::request_path::PathSearch;
use crate::math::{Vec2, Vec3};

/// `runf`'s weight where the controller has set none: all of it, the tree's rest (the lean group's straight leaf).
const ALL_OF_RUNF: f32 = 1.0;
/// A lean side's weight where the controller has set none.
const NO_LEAN: f32 = 0.0;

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
    /// Its lean into a turn (core movement::motion).
    pub lean: Lean,
    /// Whether its move now runs.
    pub running: bool,
    /// Its speed now (+0xE0).
    pub speed: f32,
    /// The speed it is asked to go at (+0xE4, `GetSpeed` 0x00A63120): written by `UpdateSpeed` (0x00A635D0) each frame it
    /// follows a way, zeroed by `SetState` 0 and 3 (0x00A63800), kept in the other frames. The anim controller's input takes
    /// it (`PushAnimInput` 0x00A63520, input +0x58).
    pub target_speed: f32,
    /// The target speed the anim controller's input holds (`MovementAnimController` +0x138, `SetInput` 0x00A6B180 from the
    /// input's +0x58), as of the last input pushed ([`Self::push_anim_target`]); the constructor's is 0 (0x00A6A042).
    pub anim_target_speed: f32,
    /// The move flags the anim controller kept from its last update (`MovementAnimController` +0x44, `Update` 0x00A6BF00 at
    /// 0x00A6BF59; the constructor's is 0, 0x00A69F28), which the next `UpdateMotion` compares (0x00A6BD88).
    pub kept_flags: super::MoveFlags,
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
    /// Its start, stop or turn clip under way, which its root motion places (`MovementAnimController` +0x5C while the root
    /// motion holds it).
    pub held: Option<Held<N>>,
    /// The stop clip's row its clips' event 25 last named (`MovementAnimController` +0x60), 0 for none.
    pub stop_row: i32,
    /// Where the next restart of its walk and run loops takes them up (`MovementAnimController` +0x64, set by a clip's event
    /// 26, `MvmtSetOffset`).
    pub leaf_phase: LeafPhase,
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
    /// The height of the position the anim controller's input holds (`MovementAnimController::SetInput` 0x00A6B180 moves it to
    /// the kept input, +0x88, as the next one comes), which `ComputeMoveFlags` (0x00A6A0B0) compares the next frame's with for
    /// bit 0x40. The constructor (0x00A69EC0) sets it 0 (`FLDZ`, then `FST` to +0xE8 at 0x00A69FE0), so the first input is
    /// compared with a height of 0.
    pub anim_z: f32,
    /// The movement tree's weights as the animation has them ([`MoveTweens`]: each moves toward the controller's target at 4
    /// a second, stepped by the tree every frame). Mode 8 (a stop) sets no weights, so they go on to the last targets through
    /// it; they are zeroed once the tree has faded in idle (`DeactivateWhenFaded` 0x00A69DF0 -> `ZeroTreeWeights` 0x00A69CF0;
    /// also `HardStop`, `SetCombat` and the constructor), and `OnEnterMotionMode` 0x00A6A830 (whose `ActivateTree` 0x00A69CC0
    /// sets the tree's own weight) leaves them. Paragon blends by ratio, so the exe's rise from 0 shows as the mode's own
    /// fade-in: a walk begins at its targets.
    pub weights: Option<MoveTweens>,
    /// The cycles the move plays and which of the tree's weights each one's share is made of ([`MoveShare`]), as the last
    /// controller frame left them: the app weighs them by the weights each frame, after the tree has stepped them.
    pub move_shares: Vec<(N, MoveShare)>,
    /// The start clip is locked (`MovementAnimController` +0x6E: its event 23 `MvmtLock` until its 24 `MvmtUnlock`): the
    /// controller stopping does not cut it.
    pub start_locked: bool,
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
    /// app's stamp system (movement/creature_stamps.rs) once a frame, in the state the stop left
    /// ([`crate::ai::pathfinding::CreatureStamp::placed_again`]).
    pub obstacle_due: bool,
    /// The anim controller's active byte (`MovementAnimController` +0x70): set by its `SetState` (0x00A69C90, at 0x00A69CAA)
    /// for any state but 0, which the controller's `SetState` calls on each change (0x00A63820); cleared once its movement
    /// tree has faded (`DeactivateWhenFaded` 0x00A69DF0, at 0x00A69E1F). The constructor's is 0 (0x00A69F5B). It keeps a
    /// creature gone idle moving for [`Self::is_moving`] until its tree has faded. Paragon's tree has faded on the first
    /// idle frame with no transition clip held ([`Self::set_move_weights`], where its weights are zeroed), not once the
    /// tree's own weight has blended under 1e-6 (0x00A69E04): Paragon keeps no such weight.
    pub anim_active: bool,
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
            lean: Lean::default(),
            running: false,
            speed: 0.0,
            target_speed: 0.0,
            anim_target_speed: 0.0,
            kept_flags: super::MoveFlags::NONE,
            // `CCObject::CCObject`'s orientation (0x006999E8).
            orientation: Vec3::Y,
            turning: None,
            motion: Motion::Idle,
            held: None,
            stop_row: 0,
            leaf_phase: LeafPhase::default(),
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
            anim_z: 0.0,
            weights: None,
            move_shares: Vec::new(),
            start_locked: false,
            search: None,
            model_lod: None,
            obstacle_due: false,
            anim_active: false,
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
            self.anim_active = true;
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
        self.stop_pending = self.held.is_none();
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
                self.stop_pending = self.held.is_none();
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
        // `EnterIdle` (0x00A6ABF0, CALL 0x00A6AC1D): the lean controller reset. An idle mode already entered has reset it.
        self.lean.reset();
        // `ClearTransition` (0x00A6A2B0): +0x5C, the clip held, zeroed.
        self.held = None;
        // `ZeroTreeWeights` (0x00A69CF0).
        self.weights = None;
    }

    /// The controller's `SetNodeWeight`s of a frame on the movement tree's weights (`UpdateMotionWeights` 0x00A6B7A0 at
    /// [`super::WEIGHT_RATE`], [`MoveTweens::set`]): while `walking`, `paramRun` toward `run`, `runf` toward `straight`
    /// where the move is forward, the lean pair toward `lean` where it is set, each going on to the target it last had where
    /// it is not set this frame. A tree with no weights (a walk begun) stands at its targets at once, all of `runf` and no
    /// lean where they are not given: Paragon's blend is a ratio, so the exe's rise from 0 shows as the mode's own fade-in
    /// ([`Self::weights`]). Not walking, the controller sets none (a stop, mode 8), and once idle with no transition held the
    /// tree has faded and its weights are zeroed (`DeactivateWhenFaded` 0x00A69DF0 -> `ZeroTreeWeights` 0x00A69CF0).
    pub fn set_move_weights(&mut self, walking: bool, run: f32, straight: Option<f32>, lean: Option<(f32, f32)>) {
        if !walking {
            if self.motion == Motion::Idle && self.held.is_none() {
                self.weights = None;
                // `DeactivateWhenFaded` clears the active byte with the weights (0x00A69E1F).
                self.anim_active = false;
            }
            return;
        }
        match self.weights.as_mut() {
            Some(w) => w.set(run, straight, lean),
            None => {
                let (left, right) = lean.unwrap_or((NO_LEAN, NO_LEAN));
                self.weights = Some(MoveTweens::at(MoveWeights {
                    run,
                    straight: straight.unwrap_or(ALL_OF_RUNF),
                    left,
                    right,
                }));
            }
        }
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
        self.enter_start_mode();
        self.turning = None;
        self.start_locked = false;
    }

    /// `MovementAnimController::OnEnterStartMode` (0x00A6B710), whatever mode it is entered from: the loops' phase zeroed
    /// (+0x64, 0x00A6B719) and the stop clip named forgotten (+0x60, 0x00A6B71F), before `EnterStart` (0x00A6AE30) plays the
    /// start.
    pub fn enter_start_mode(&mut self) {
        self.stop_row = 0;
        self.leaf_phase.clear();
    }

    /// The start clip a creature sets off with (`EnterStart` 0x00A6AE30): its row and yaw scale ([`super::transition::start_row`])
    /// by the angle between the move direction and the facing (`Vector3::AngleBetween` 0x004D4C90 of the anim input's +0xF0
    /// and +0x110, no test for a zero direction) and the side the facing turns to reach it (the turn bit 4 of
    /// `ComputeMoveFlags` 0x00A6A0B0), the run's start where `running` (`IsRunSpeed` 0x00A69C70 of the input's target speed).
    /// The move direction is the one this frame's step has just left (`FollowPath` 0x00A64350 stores it at +0x80 before
    /// `UpdateAnimController` 0x00A63CE0 pushes it; the drive's is the one it gave), not a prediction of the step: the anim
    /// controller's update, which enters the start, runs after the step.
    pub fn start_clip(&self, running: bool) -> (i32, f32) {
        let way = self.move_dir.extend(0.0);
        super::transition::start_row(
            self.orientation.angle_between(way),
            turns_left(self.orientation, way),
            running,
        )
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
        use super::transition::{AnimMode, Kind};
        let starting = drawn && self.anim_mode() == AnimMode::Transition(Kind::Start);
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
        std::mem::replace(&mut self.anim_target_speed, self.target_speed)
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
            previous_z: self.anim_z,
            strafing: combat && self.move_target.is_some(),
        };
        self.anim_z = z;
        Some(input)
    }

    /// `MovementAnimController::Update` (0x00A6BF00) with this frame's flags ([`super::anim_move_flags`]): with a motion bit
    /// it runs `UpdateMotion` (0x00A6BD80), whose head forgets the stop clip named (+0x60) where the backward bit has changed
    /// since the flags it kept ([`super::transition::forgets_stop_row`]); the flags are then kept (+0x44, 0x00A6BF59) whatever
    /// it ran.
    pub fn update_anim_flags(&mut self, flags: super::MoveFlags) {
        if flags.moves() && super::transition::forgets_stop_row(&flags, &self.kept_flags) {
            self.stop_row = 0;
        }
        self.kept_flags = flags;
    }

    /// `MovementController::UpdateAnimController` (0x00A63CE0): the anim input pushed ([`Self::push_anim_input`], 0x00A63CE9),
    /// then, only with an anim controller (`animated`, the byte +0x74 tested again at 0x00A63CEE), its `Update` (0x00A6BF00)
    /// with the flags it acts on ([`super::anim_move_flags`]: none in states 0 and 3) kept ([`Self::update_anim_flags`]).
    /// Without one nothing is pushed or updated. Answers the input pushed.
    ///
    /// `Update`'s argument is the frame's whole milliseconds (the frame's +0x30, 0x00A63CF4), which only its weights take
    /// (`UpdateMotionWeights` 0x00A6B7A0 for the run's lean, `ComputeRunLean` 0x00A6A9A0): those are run by the walk with
    /// the input answered here and the same time ([`super::motion::update_motion_weights`]), so no time is taken here.
    pub fn update_anim_controller(&mut self, animated: bool, z: f32, combat: bool) -> Option<super::MoveInput> {
        // With no anim controller there is no active byte (+0x70 null, so `SetState` tells none, 0x00A6381D): none is kept.
        if !animated {
            self.anim_active = false;
        }
        let input = self.push_anim_input(animated, z, combat)?;
        self.update_anim_flags(super::anim_move_flags(self.motion, &input));
        Some(input)
    }

    /// The movement tree's weights `OnAnimEvent` (0x00A6BFA0) compares for event 25 (`AnimBase::GetWeight` 0x00A5EFA0), as the
    /// tree holds them now: none with its weights zeroed ([`Self::weights`] none: `ZeroTreeWeights` 0x00A69CF0). `paramRun` is
    /// the tween's; `paramWalk` the rest of it (`UpdateMotionWeights` 0x00A6B7A0 sets it 1 - `paramRun` at the same rate, and
    /// Paragon's tweens begin at their targets). `paramWalkForward` and `paramWalkBackward` are 1 and 0 by the backward bit of
    /// the flags of the anim controller's last update (+0x40, which `UpdateMotionWeights` reads at 0x00A6B933 and `Update`
    /// 0x00A6BF00 then keeps at +0x44): Paragon carries no tween for them, so the quarter second they take to cross after the
    /// bit flips is not.
    pub fn loop_weights(&self) -> super::transition::LoopWeights {
        let Some(tweens) = self.weights else {
            return super::transition::LoopWeights::default();
        };
        let run = tweens.weights().run;
        let backward = self.kept_flags.backward;
        super::transition::LoopWeights {
            run,
            walk: 1.0 - run,
            forward: if backward { 0.0 } else { 1.0 },
            backward: if backward { 1.0 } else { 0.0 },
        }
    }

    /// `MovementAnimController::OnAnimEvent` (0x00A6BFA0) case 0x19, a clip's event 25 (`MvmtSetTransition`) reaching the anim
    /// controller: `named`, the row its text names (`GetAnimId` 0x005CB780 of +0x1C, 0 for none), becomes the stop clip to play
    /// next (+0x60, the store at 0x00A6C262) where [`super::transition::takes_set_transition`] lets the clip raising it
    /// (`raising`, its Animations row) name it: the anim controller in its mode 2 (+0x54, the loops played: the controller
    /// moving with no transition clip held) and the tree's weights ([`Self::loop_weights`]).
    pub fn on_set_transition(&mut self, raising: i32, named: i32) {
        let moving_mode = self.motion == Motion::Moving && self.held.is_none();
        if super::transition::takes_set_transition(raising, moving_mode, self.loop_weights()) {
            self.stop_row = named;
        }
    }

    /// `MovementAnimController::OnAnimEvent` (0x00A6BFA0) cases 0x17 and 0x18, a clip's event 23 (`MvmtLock`) or 24
    /// (`MvmtUnlock`) reaching the anim controller: the start's lock (+0x6E) set (0x00A6C073) or cleared (0x00A6C0B0), only
    /// where the clip raising the event is the transition clip held: the event's clip name (+0x18, 0x00A6C060 and 0x00A6C09D)
    /// equal to the `AnimName` of the row held (`GetAnimName` 0x005CB720 of +0x5C, and found). `raised_by` answers whether
    /// the raising clip is a row's own. These cases load neither the event's text (+0x1C) nor the mode (+0x54): a held
    /// stop or turn raising one sets the byte as a start does. With no clip held (+0x5C 0) none is its own.
    pub fn on_mvmt_lock(&mut self, locked: bool, raised_by: impl FnOnce(i32) -> bool) {
        if self.held.as_ref().is_some_and(|held| raised_by(held.row)) {
            self.start_locked = locked;
        }
    }

    /// The anim controller's mode (+0x54) as Paragon holds it: a start, stop or turn while its clip is held (Paragon's anim
    /// controller is in those modes exactly while it holds their clip, [`Self::stop_over`]); else the loops (2) while the
    /// controller moves, or stops with its stop not yet entered ([`Self::stop_pending`]: the loops' `UpdateNoMotion` enters
    /// it), and the pause (1) while it stands or turns standing.
    ///
    /// Paragon keeps no mode of its own, so two of the exe's frames are not told apart from the state: the loops (2) on the
    /// frame the state went to 0 under them (a walk dropped with no clip held) read as the pause, and the pause a stop with
    /// no clip fell to at once (`EndTransition` 0x00A6BF70), in state 3 until the controller's tail ends the stop, reads as
    /// the loops.
    pub fn anim_mode(&self) -> super::transition::AnimMode {
        use super::transition::AnimMode;
        match (&self.held, self.motion) {
            (Some(held), _) => AnimMode::Transition(held.kind),
            (None, Motion::Moving | Motion::Stopping) => AnimMode::Motion,
            (None, Motion::Idle | Motion::Turning) => AnimMode::Idle,
        }
    }

    /// `MovementAnimController::UpdateNoMotion` (0x00A6BCC0, [`super::transition::update_no_motion`]) for this controller,
    /// by its mode ([`Self::anim_mode`]), its state, the start's lock (+0x6E), the anim controller's combat byte (+0x6C,
    /// `combat`) and the turn bits of the frame's `flags` (+0x40).
    pub fn update_no_motion(&self, combat: bool, flags: &super::MoveFlags) -> super::transition::NoMotion {
        super::transition::update_no_motion(
            self.anim_mode(),
            self.motion,
            combat,
            flags.turning(),
            self.start_locked,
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
    /// `transition_held` false, Paragon's anim controller being in those modes exactly while it holds their clip). The caller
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
    /// [`crate::world::World::movement_enabled`]). Else the state not 0 (the byte +0x76 `SetState` 0x00A63800 keeps, 0x00A6382D), or,
    /// with an anim controller (+0x70) and the byte +0x74 set (`drawn`, `CCCreature::SetVisible`), the anim controller
    /// still active ([`Self::anim_active`], its +0x70, 0x00A630F9): a creature gone idle whose movement tree has not yet
    /// faded. The two bytes ORed hold 0 or 1 alone (`SETNZ` at 0x00A6382D; 1 at 0x00A69CAA, 0 at 0x00A69E1F and
    /// 0x00A69F5B), so the answer is the 1 `SnapToGround` compares with (0x006B1840).
    pub fn is_moving(&self, enabled: bool, drawn: bool) -> bool {
        enabled && (self.motion != Motion::Idle || (drawn && self.anim_active))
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
mod set_state_tests {
    use super::*;

    /// Fixture: an object id a move target names.
    const TARGET: u32 = 7;
    /// Fixture: a walking speed in metres a second.
    const SPEED: f32 = 1.5;

    /// A controller in `from` with a move target, the drive set and a speed.
    fn walker_in(from: Motion) -> MovementController {
        MovementController {
            motion: from,
            move_target: Some(TARGET),
            driven: true,
            speed: SPEED,
            ..Default::default()
        }
    }

    fn kept(w: &MovementController) -> (Option<u32>, bool, f32) {
        (w.move_target, w.driven, w.speed)
    }

    /// The drive's ask (`Drive` 0x007A8C20 calls `SetMoving` at 0x007A8E7E with the drive's run flag).
    fn drive(run: bool) -> crate::ai::drive::Apply {
        crate::ai::drive::Apply {
            direction: Vec2::new(0.0, 1.0),
            facing: Vec2::new(0.0, 1.0),
            run,
        }
    }

    /// `MovementController::SetMoving` (0x00A639C0): a run flag set is state 2 (0x00A639C7), the byte +0xB20 its readers see,
    /// from standing with the drive given and under way.
    #[test]
    fn set_moving_0x00a639c0_a_run_is_state_2() {
        let mut w = MovementController::<()>::default();
        w.give_drive(&drive(true));
        assert_eq!(w.sound_state(), 2);
        w.set_state(Motion::Moving);
        assert_eq!(w.sound_state(), 2);
    }

    /// 0x00A639D4: a run flag clear is state 1, walking.
    #[test]
    fn set_moving_0x00a639c0_no_run_is_state_1() {
        let mut w = MovementController::<()>::default();
        w.give_drive(&drive(false));
        assert_eq!(w.sound_state(), 1);
        w.set_state(Motion::Moving);
        assert_eq!(w.sound_state(), 1);
    }

    /// States 1 and 2 are different to `SetState`'s test (0x00A6380D): under way, the state follows each new flag.
    #[test]
    fn set_moving_0x00a639c0_switches_between_walk_and_run_under_way() {
        let mut w = MovementController::<()>::default();
        w.give_drive(&drive(false));
        w.set_state(Motion::Moving);
        w.give_drive(&drive(true));
        assert_eq!(w.sound_state(), 2);
        w.give_drive(&drive(false));
        assert_eq!(w.sound_state(), 1);
    }

    /// `SetState` 1 and 2 (0x00A63878, 0x00A63883) write only the state: the drive, the move target, the speed and the
    /// target speed stay, walking or running.
    #[test]
    fn set_moving_0x00a639c0_keeps_drive_target_and_speeds() {
        for run in [false, true] {
            let mut w = walker_in(Motion::Moving);
            w.target_speed = SPEED;
            w.give_drive(&drive(run));
            w.set_state(Motion::Moving);
            assert_eq!(kept(&w), (Some(TARGET), true, SPEED), "run {run}");
            assert_eq!(w.target_speed, SPEED, "run {run}");
        }
    }

    /// Both states are moving to their other readers: a soft stamp (`PlaceObstacle` 0x006A3BDA) and the drive's `Mover::Moving`.
    #[test]
    fn set_moving_0x00a639c0_walk_and_run_both_count_as_moving() {
        for run in [false, true] {
            let mut w = MovementController::<()>::default();
            w.give_drive(&drive(run));
            w.set_state(Motion::Moving);
            assert_eq!(w.mover(), crate::ai::drive::Mover::Moving, "run {run}");
            assert!(w.stamps_soft(), "run {run}");
        }
    }

    /// `MovementController::ClearMoveTarget` (0x00742D30): a move target set is gone (+0xD0 = -1 at 0x00742D34, +0xF8 = 0 at
    /// 0x00742D56), from every state.
    #[test]
    fn clear_move_target_0x00742d30_drops_the_target() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(motion);
            w.clear_move_target();
            assert_eq!(w.move_target, None, "{motion:?}");
        }
    }

    /// 0x00742D30: the stores are unconditional: a controller with no move target still has none.
    #[test]
    fn clear_move_target_0x00742d30_with_none_leaves_none() {
        let mut w = MovementController::<()>::default();
        w.clear_move_target();
        assert_eq!(w.move_target, None);
        w.clear_move_target();
        assert_eq!(w.move_target, None);
    }

    /// 0x00742D30 writes +0xC0..+0xC8, +0xD0, +0xF7 and +0xF8 only: the state, the speed, the target speed, the drive, the
    /// path and the facing stay (unlike `SetState(0)`, which calls it and zeroes the speed and the drive itself).
    #[test]
    fn clear_move_target_0x00742d30_changes_nothing_else() {
        let mut w = MovementController::<()> {
            motion: Motion::Moving,
            move_target: Some(TARGET),
            driven: true,
            speed: SPEED,
            target_speed: SPEED,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            desired: Some(Vec2::X),
            desired_facing: Vec3::X,
            orientation: Vec3::Y,
            ..Default::default()
        };
        w.clear_move_target();
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!((w.driven, w.speed, w.target_speed), (true, SPEED, SPEED));
        assert_eq!((w.path.len(), w.next), (2, 1));
        assert_eq!(w.desired, Some(Vec2::X));
        assert_eq!((w.desired_facing, w.orientation), (Vec3::X, Vec3::Y));
    }

    /// `SetState(0)` (0x00A63800) calls `ClearMoveTarget` at 0x00A63841 only where the state changes: a new idle drops the
    /// target, an idle controller told idle again keeps it (0x00A6380D).
    #[test]
    fn clear_move_target_0x00742d30_runs_from_set_state_only_on_a_change_to_idle() {
        let mut moving = walker_in(Motion::Moving);
        moving.set_state(Motion::Idle);
        assert_eq!(moving.move_target, None);
        let mut idle = walker_in(Motion::Idle);
        idle.set_state(Motion::Idle);
        assert_eq!(idle.move_target, Some(TARGET));
        let mut stopping = walker_in(Motion::Moving);
        stopping.set_state(Motion::Stopping);
        assert_eq!(stopping.move_target, Some(TARGET), "state 3 does not clear it");
    }

    /// `MovementController::SetMoveTarget` (0x007A3400): an id other than -1 is the move target (+0xD0 at 0x007A341D, +0xF8 = 1
    /// at 0x007A342D), from every state.
    #[test]
    fn set_move_target_0x007a3400_sets_the_target() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = MovementController::<()> {
                motion,
                ..Default::default()
            };
            w.set_move_target(TARGET);
            assert_eq!(w.move_target, Some(TARGET), "{motion:?}");
        }
    }

    /// 0x007A341D stores the id whatever the controller had: a new target replaces the old.
    #[test]
    fn set_move_target_0x007a3400_replaces_the_target() {
        let mut w = walker_in(Motion::Moving);
        w.set_move_target(9);
        assert_eq!(w.move_target, Some(9));
    }

    /// The id -1 changes nothing (CMP EAX,-1 / JZ to the RET at 0x007A3404..0x007A3407): a controller with a move target
    /// keeps it, one with none still has none.
    #[test]
    fn set_move_target_0x007a3400_minus_one_changes_nothing() {
        let mut w = walker_in(Motion::Moving);
        w.set_move_target(crate::scripting::value::OBJECT_INVALID);
        assert_eq!(w.move_target, Some(TARGET));
        let mut none = MovementController::<()>::default();
        none.set_move_target(crate::scripting::value::OBJECT_INVALID);
        assert_eq!(none.move_target, None);
    }

    /// Only -1 is turned away (CMP EAX,-1 at 0x007A3404): every other id, 0 among them, is taken.
    #[test]
    fn set_move_target_0x007a3400_turns_away_only_minus_one() {
        let mut w = MovementController::<()>::default();
        w.set_move_target(0);
        assert_eq!(w.move_target, Some(0));
    }

    /// 0x007A3400 writes +0xC0..+0xC8, +0xD0, +0xF7 and +0xF8 only: the state, the speeds, the drive, the path and the
    /// facings stay.
    #[test]
    fn set_move_target_0x007a3400_changes_nothing_else() {
        let mut w = MovementController::<()> {
            motion: Motion::Moving,
            driven: true,
            speed: SPEED,
            target_speed: SPEED,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            desired: Some(Vec2::X),
            desired_facing: Vec3::X,
            orientation: Vec3::Y,
            ..Default::default()
        };
        w.set_move_target(TARGET);
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!((w.driven, w.speed, w.target_speed), (true, SPEED, SPEED));
        assert_eq!((w.path.len(), w.next), (2, 1));
        assert_eq!(w.desired, Some(Vec2::X));
        assert_eq!((w.desired_facing, w.orientation), (Vec3::X, Vec3::Y));
    }

    /// `Drive` (0x007A8EEC) and `MoveUpdate` (0x007A941F) set the target `IsWithinCombatApproachRange` answers with
    /// `SetMoveTarget`, and clear it (`ClearMoveTarget`) where it answers none: a target found replaces the old, none drops it.
    #[test]
    fn set_move_target_0x007a3400_takes_the_approach_range_answer() {
        let mut w = MovementController::<()>::default();
        w.take_move_target(Some(TARGET));
        assert_eq!(w.move_target, Some(TARGET));
        w.take_move_target(Some(9));
        assert_eq!(w.move_target, Some(9));
        w.take_move_target(None);
        assert_eq!(w.move_target, None);
        w.take_move_target(None);
        assert_eq!(w.move_target, None);
    }

    /// `MovementController::SetState` (0x00A63800): a state equal to the current one changes nothing (CMP and JZ at
    /// 0x00A6380D), even state 0 given to an idle controller: its move target, drive and speed stay.
    #[test]
    fn set_state_0x00a63800_changes_nothing_for_the_same_state() {
        for s in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(s);
            w.set_state(s);
            assert_eq!(w.motion, s);
            assert_eq!(kept(&w), (Some(TARGET), true, SPEED), "{s:?} given {s:?}");
        }
    }

    /// 0x00A63817: a different state is stored (+0xF0), from and to each of the four.
    #[test]
    fn set_state_0x00a63800_stores_a_new_state() {
        let all = [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning];
        for from in all {
            for to in all.into_iter().filter(|&t| t != from) {
                let mut w = walker_in(from);
                w.set_state(to);
                assert_eq!(w.motion, to, "{from:?} to {to:?}");
            }
        }
    }

    /// 0x00A6382D: the not-idle flag (+0x76, `IsMoving` 0x00A630E0) is the new state != 0: set for 1/2, 3 and 4, clear
    /// for 0.
    #[test]
    fn set_state_0x00a63800_not_idle_follows_the_state() {
        for to in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(Motion::Idle);
            w.set_state(to);
            assert_ne!(w.motion, Motion::Idle, "{to:?}");
            w.set_state(Motion::Idle);
            assert_eq!(w.motion, Motion::Idle, "{to:?} back to 0");
        }
    }

    /// The case for state 0 (0x00A6383F): `ClearMoveTarget` (0x00742D30) drops the move target, +0xF4 (the drive) is cleared
    /// and the speed +0xE0 zeroed, from each of the other states.
    #[test]
    fn set_state_0x00a63800_to_idle_clears_target_drive_and_speed() {
        for from in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(from);
            w.set_state(Motion::Idle);
            assert_eq!(kept(&w), (None, false, 0.0), "{from:?} to 0");
        }
    }

    /// The case for state 3 (0x00A63865) writes only +0xF6 and the target speed: the move target, the drive and the speed
    /// +0xE0 stay, from walking or turning.
    #[test]
    fn set_state_0x00a63800_to_stopping_keeps_target_drive_and_speed() {
        for from in [Motion::Moving, Motion::Turning] {
            let mut w = walker_in(from);
            w.set_state(Motion::Stopping);
            assert_eq!(kept(&w), (Some(TARGET), true, SPEED), "{from:?} to 3");
        }
    }

    /// The cases for states 1 and 4 (0x00A63878) and 2 (0x00A63883) write only +0xF6: the move target, the drive and the
    /// speed stay.
    #[test]
    fn set_state_0x00a63800_to_moving_or_turning_keeps_target_drive_and_speed() {
        for (from, to) in [
            (Motion::Idle, Motion::Moving),
            (Motion::Stopping, Motion::Moving),
            (Motion::Turning, Motion::Moving),
            (Motion::Idle, Motion::Turning),
            (Motion::Moving, Motion::Turning),
            (Motion::Stopping, Motion::Turning),
        ] {
            let mut w = walker_in(from);
            w.set_state(to);
            assert_eq!(kept(&w), (Some(TARGET), true, SPEED), "{from:?} to {to:?}");
        }
    }

    /// A stop that runs its course (the walk: state 3, then 0 when the stop clip ends): the stop keeps the move target and
    /// drive, the idle that follows clears them, as `SetState(3)` then `SetState(0)` do.
    #[test]
    fn set_state_0x00a63800_stop_then_idle_clears_only_at_the_idle() {
        let mut w = walker_in(Motion::Moving);
        w.set_state(Motion::Stopping);
        assert_eq!(kept(&w), (Some(TARGET), true, SPEED));
        w.set_state(Motion::Idle);
        assert_eq!(kept(&w), (None, false, 0.0));
    }

    /// 0x00A63800: states 0 and 3 zero the target speed (+0xE4), 1 and 4 leave it, so a stopped controller's anim input
    /// holds no run speed.
    #[test]
    fn set_state_0x00a63800_zeroes_the_target_speed_for_idle_and_stopping() {
        for (from, to, target) in [
            (Motion::Moving, Motion::Idle, 0.0),
            (Motion::Moving, Motion::Stopping, 0.0),
            (Motion::Turning, Motion::Idle, 0.0),
            (Motion::Idle, Motion::Moving, SPEED),
            (Motion::Idle, Motion::Turning, SPEED),
        ] {
            let mut w = MovementController::<()> {
                target_speed: SPEED,
                ..walker_in(from)
            };
            w.set_state(to);
            assert_eq!(w.target_speed, target, "{from:?} to {to:?}");
        }
    }

    /// 0x00A6380D: a state equal to the current one leaves the target speed (+0xE4) too, even states 0 and 3, which zero it
    /// on a change.
    #[test]
    fn set_state_0x00a63800_same_state_keeps_the_target_speed() {
        for s in [Motion::Idle, Motion::Stopping] {
            let mut w = MovementController::<()> {
                target_speed: SPEED,
                ..walker_in(s)
            };
            w.set_state(s);
            assert_eq!(w.target_speed, SPEED, "{s:?} given {s:?}");
        }
    }

    /// 0x00A63820: the anim controller is told the new state (`MovementAnimController::SetState` 0x00A69C90, its +0x13C),
    /// so its update acts on no flags in states 0 and 3 and on the computed ones in 1, 2 and 4 (0x00A6BF09..0x00A6BF22).
    /// The input moves (a speed above 0, which `ComputeMoveFlags` 0x00A6A131 needs for bit 1), so the computed flags are not
    /// none.
    #[test]
    fn set_state_0x00a63800_tells_the_anim_controller_the_state() {
        use crate::ai::movement::{MoveFlags, MoveInput, anim_move_flags};
        let input = MoveInput {
            move_direction: Vec3::X,
            desired_facing: Vec3::X,
            facing: Vec3::X,
            speed: 1.0,
            ..Default::default()
        };
        for (from, to, none) in [
            (Motion::Idle, Motion::Moving, false),
            (Motion::Idle, Motion::Turning, false),
            (Motion::Moving, Motion::Stopping, true),
            (Motion::Moving, Motion::Idle, true),
        ] {
            let mut w = walker_in(from);
            w.set_state(to);
            let flags = anim_move_flags(w.motion, &input);
            assert_eq!(flags == MoveFlags::NONE, none, "{from:?} to {to:?}");
        }
    }

    /// The constructor's orientation (`CCObject::CCObject`, 0x006999E8) is (0, 1, 0): a facing of 0.
    #[test]
    fn a_new_controller_faces_along_y() {
        let w = MovementController::<()>::default();
        assert_eq!(w.orientation, Vec3::Y);
        assert_eq!(w.facing(), 0.0);
    }
}

#[cfg(test)]
mod drop_walk_tests {
    //! `CCCreature::DropWalk` (0x006A2A20): `MovementPath::Clear` (0x00A62F30) on the creature's path, then
    //! `MovementController::SetState(0)` (0x00A63800).
    use super::*;

    /// Fixture: an object id a move target names.
    const TARGET: u32 = 7;
    /// Fixture: a walking speed in metres a second.
    const SPEED: f32 = 1.5;

    /// A controller in `motion`, halfway along a path, with a drive, a move target, speeds and a desired facing.
    fn walker_in(motion: Motion) -> MovementController {
        MovementController {
            motion,
            path: vec![Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)],
            next: 1,
            desired: Some(Vec2::new(1.0, 0.0)),
            driven: true,
            move_target: Some(TARGET),
            speed: SPEED,
            target_speed: SPEED,
            desired_facing: Vec3::X,
            ..Default::default()
        }
    }

    /// 0x006A2A2A: `MovementPath::Clear` on `Movement()`'s record: no waypoints, no search and nowhere to go, from any state.
    #[test]
    fn drop_walk_0x006a2a20_clears_the_path() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(motion);
            w.drop_walk();
            assert!(w.path.is_empty(), "{motion:?}");
            assert_eq!(w.next, 0, "{motion:?}");
            assert!(w.search.is_none(), "{motion:?}");
            assert!(!w.is_walking(), "{motion:?}");
        }
    }

    /// 0x006A2A2F..0x006A2A37: `SetState(0)`: idle from walking, stopping or turning. A stop asked before (state 3, its clip
    /// still to play) is replaced, so the clip never plays.
    #[test]
    fn drop_walk_0x006a2a20_sets_state_0_from_any_state() {
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(motion);
            w.drop_walk();
            assert_eq!(w.motion, Motion::Idle, "{motion:?}");
        }
        let mut stopping = walker_in(Motion::Moving);
        stopping.stop_movement(true);
        assert!(stopping.stop_pending);
        stopping.drop_walk();
        assert_eq!(stopping.motion, Motion::Idle);
        assert!(!stopping.stop_pending, "the stop's clip is not to play");
    }

    /// `SetState(0)` changing the state (0x00A6383F, 0x00A63854) zeroes the speed and target speed, ends the drive and clears
    /// the move target. A controller already idle changes nothing (0x00A6380D), so it keeps all of them.
    #[test]
    fn drop_walk_0x006a2a20_zeroes_speed_drive_and_target_only_on_a_change() {
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(motion);
            w.drop_walk();
            assert_eq!(
                (w.speed, w.target_speed, w.driven, w.move_target),
                (0.0, 0.0, false, None),
                "{motion:?}"
            );
        }
        let mut idle = walker_in(Motion::Idle);
        idle.drop_walk();
        assert_eq!(
            (idle.speed, idle.target_speed, idle.driven, idle.move_target),
            (SPEED, SPEED, true, Some(TARGET))
        );
    }

    /// Unlike `StopMovement` (0x006A9430), DropWalk asks no stop (no `RequestStop`, so no state 3) and places no stamp (no
    /// `PlaceObstacle`); neither call it makes writes the desired facing (+0x8C).
    #[test]
    fn drop_walk_0x006a2a20_asks_no_stop_places_no_stamp_and_keeps_the_facing() {
        let mut w = walker_in(Motion::Moving);
        w.drop_walk();
        assert_ne!(w.motion, Motion::Stopping);
        assert!(!w.stop_pending);
        assert!(!w.obstacle_due);
        assert_eq!(w.desired_facing, Vec3::X);
    }
}

#[cfg(test)]
mod turn_end_tests {
    //! `Commands::TurnEnd` (0x00746E10) on a creature's controller: `SetDesiredFacing` (0x00A638B0) of the zero vector, then
    //! `SetState(0)` (0x00A63800), before `EndShared` (0x00746900).
    use super::*;
    use crate::game::end_shared::end_controller;

    /// Fixture: an object id a move target names.
    const TARGET: u32 = 7;
    /// Fixture: a walking speed in metres a second.
    const SPEED: f32 = 1.5;

    /// A controller in `motion`, halfway along a path, driven, with a move target, speeds, a desired facing and a standing
    /// turn asked.
    fn walker_in(motion: Motion) -> MovementController {
        MovementController {
            motion,
            path: vec![Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)],
            next: 1,
            driven: true,
            move_target: Some(TARGET),
            speed: SPEED,
            target_speed: SPEED,
            desired_facing: Vec3::X,
            turning: Some(Vec3::X),
            ..Default::default()
        }
    }

    /// 0x00746E2E..0x00746E49: `SetDesiredFacing` of (0, 0, 0) takes its length test's first branch (under 1e-6), which zeroes
    /// +0x8C..+0x94 and nothing else: the desired facing is zero, the standing turn asked with it gone.
    #[test]
    fn turn_end_0x00746e10_zeroes_the_desired_facing() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(motion);
            w.turn_end();
            assert_eq!(w.desired_facing, Vec3::ZERO, "{motion:?}");
            assert_eq!(w.turning, None, "{motion:?}");
        }
    }

    /// 0x00746E4E..0x00746E52: `SetState(0)`: idle from a walk, a stop or a standing turn, the speeds, the drive and the move
    /// target zeroed with the change (0x00A6380D), and a stop asked before (state 3) left with no clip to play.
    #[test]
    fn turn_end_0x00746e10_sets_state_0() {
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = walker_in(motion);
            w.turn_end();
            assert_eq!(w.motion, Motion::Idle, "{motion:?}");
            assert_eq!(
                (w.speed, w.target_speed, w.driven, w.move_target),
                (0.0, 0.0, false, None),
                "{motion:?}"
            );
        }
        let mut stopping = walker_in(Motion::Moving);
        stopping.stop_movement(true);
        assert!(stopping.stop_pending);
        stopping.turn_end();
        assert!(!stopping.stop_pending);
    }

    /// TurnEnd calls only `SetDesiredFacing` and `SetState`, not `MovementPath::Clear` (unlike `DropWalk` 0x006A2A20): the path
    /// and the index along it stay.
    #[test]
    fn turn_end_0x00746e10_keeps_the_path() {
        let mut w = walker_in(Motion::Moving);
        w.turn_end();
        assert_eq!(w.path.len(), 3);
        assert_eq!(w.next, 1);
    }

    /// The turn's state 0 comes before `EndShared` (0x00746E5E): its stop (`RequestStop` 0x00A63AC0) finds state 0 and asks no
    /// stop clip, and since state 0 clears the drive the shared end stops a creature whose keys drove it and drops its move
    /// target.
    #[test]
    fn a_turns_end_runs_before_the_shared_end_so_no_stop_clip_is_asked() {
        let mut w = walker_in(Motion::Moving);
        end_controller(&mut w, false, true);
        assert_eq!(w.motion, Motion::Idle);
        assert!(!w.stop_pending);
        assert_eq!(w.move_target, None);
        assert_eq!(w.desired_facing, Vec3::ZERO);
    }

    /// Any other command's end skips TurnEnd's part: a walk not driven by the keys gets the shared end's stop (state 3,
    /// its clip to play), the desired facing kept; a driven one is not stopped at all.
    #[test]
    fn another_commands_end_has_no_turn_end() {
        let mut w = walker_in(Motion::Moving);
        w.driven = false;
        end_controller(&mut w, false, false);
        assert_eq!(w.motion, Motion::Stopping);
        assert!(w.stop_pending);
        assert_eq!(w.desired_facing, Vec3::X);
        let mut driven = walker_in(Motion::Moving);
        end_controller(&mut driven, false, false);
        assert_eq!(driven.motion, Motion::Moving);
        assert_eq!(driven.move_target, Some(TARGET));
    }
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
        w.held = start_held.then(start);
        w.step_speed(true, pace, FRAME_MS, DRAWN);
        let previous = w.push_anim_target();
        start_held && restarts_start(EARLY_MS, previous, w.anim_target_speed, w.run_speed)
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
        hidden.held = Some(start());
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
        assert_eq!(w.start_clip(true).0, ABOUT_RIGHT);
        w.move_dir = NEAR.xy().normalized();
        assert_eq!(
            w.start_clip(true).0,
            QUARTER_RIGHT,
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
        assert_eq!(w.anim_target_speed, WALK);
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

    /// A stop (state 3) zeroes the target speed (0x00A63800), so the input after it holds no run speed.
    #[test]
    fn set_state_0x00a63800_stop_zeroes_the_target_the_anim_input_takes() {
        let mut w = walker();
        w.set_off();
        frame(&mut w, RUN, false);
        w.stop_at_end();
        assert_eq!(w.push_anim_target(), RUN);
        assert_eq!(w.anim_target_speed, 0.0);
    }

    /// `OnEnterStartMode` (0x00A6B710, 0x00A6B714..0x00A6B719): the loops' phase an event 26 left is zeroed, so the loops'
    /// next restart is at 0; the start's lock (+0x6E) and the standing ask are not its.
    #[test]
    fn on_enter_start_mode_0x00a6b710_zeroes_the_loops_phase() {
        let mut w = walker();
        w.leaf_phase.set_from_text("21");
        w.start_locked = true;
        w.turning = Some(Vec3::X);
        w.enter_start_mode();
        assert_eq!(w.leaf_phase, LeafPhase::default());
        assert_eq!(w.leaf_phase.restart(false, 0.0, 0.0), Some(0.0));
        assert!(w.start_locked);
        assert_eq!(w.turning, Some(Vec3::X));
    }

    /// `OnEnterStartMode` (0x00A6B710, 0x00A6B71F): the stop row named (+0x60) is forgotten, so the chooser has none.
    #[test]
    fn on_enter_start_mode_0x00a6b710_forgets_the_stop_row() {
        let mut w = walker();
        w.stop_row = STOP_ROW;
        w.enter_start_mode();
        assert_eq!(w.stop_row, 0);
        assert_eq!(crate::ai::movement::transition::stop_row(w.stop_row), None);
    }

    /// Setting off from idle (`UpdateMotion` 0x00A6BDA2: mode 1 to 4) enters the start: the phase and the stop row go with
    /// the state's change to moving.
    #[test]
    fn on_enter_start_mode_0x00a6b710_setting_off_from_idle_enters_it() {
        let mut w = walker();
        w.stop_row = STOP_ROW;
        w.leaf_phase.set_from_text("34");
        w.set_off();
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!(w.stop_row, 0);
        assert_eq!(w.leaf_phase, LeafPhase::default());
    }

    /// A start begun again from a start (mode 4 to 4, `UpdateMotion` 0x00A6BDF5) enters it too: a phase or a stop row named
    /// under the first start is cleared, the state left moving.
    #[test]
    fn on_enter_start_mode_0x00a6b710_a_start_begun_again_clears_them_too() {
        let mut w = walker();
        w.set_off();
        w.stop_row = STOP_ROW;
        w.leaf_phase.set_from_text("4");
        w.enter_start_mode();
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!(w.stop_row, 0);
        assert_eq!(w.leaf_phase, LeafPhase::default());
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
        w.stop_row = STOP_ROW;
        w.update_anim_flags(forward);
        assert_eq!(w.stop_row, STOP_ROW, "no backward bit before nor now");
        w.update_anim_flags(forward);
        assert_eq!(w.stop_row, STOP_ROW, "the same way");
        w.update_anim_flags(backward);
        assert_eq!(w.stop_row, 0, "forward to backward");

        w.stop_row = STOP_ROW;
        w.update_anim_flags(MoveFlags::NONE);
        assert_eq!(
            w.stop_row, STOP_ROW,
            "no motion bit: `UpdateNoMotion`, nothing forgotten"
        );
        assert_eq!(w.kept_flags, MoveFlags::NONE);
        w.update_anim_flags(forward);
        assert_eq!(
            w.stop_row, STOP_ROW,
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
            w.stop_row = STOP_ROW;
            w.set_state(Motion::Idle);
            w.set_off();
            assert_eq!(w.motion, Motion::Moving, "from {from:?}");
            assert_eq!(w.stop_row, 0, "from {from:?}");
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
        w.stop_row = STOP_ROW;
        w.update_anim_flags(forward);
        w.update_anim_flags(forward);
        assert_eq!(w.motion, Motion::Moving);
        assert_eq!(w.stop_row, STOP_ROW);
    }
}

#[cfg(test)]
mod steering_tests {
    use super::*;

    /// A controller walking a path of two points, driven by the keys.
    fn driven_walker() -> MovementController {
        MovementController {
            motion: Motion::Moving,
            speed: 4.0,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            driven: true,
            ..Default::default()
        }
    }

    /// A drive let go, or blocked, leaves the controller stopping with no path (state 3), not `Moving` with nothing to follow.
    #[test]
    fn a_drive_let_go_stops_through_the_controller() {
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            speed: 4.0,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            ..Default::default()
        };
        walker.stop_movement(true);
        assert!(walker.path.is_empty());
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.stop_pending);
    }

    /// A controller in `motion` with a path of two points under way and a drive's direction.
    fn under_way(motion: Motion) -> MovementController<()> {
        MovementController {
            motion,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            desired: Some(Vec2::X),
            driven: true,
            ..Default::default()
        }
    }

    /// `CCCreature::StopMovement` (0x006A9430) calls `MovementPath::Clear` (0x00A62F30, at 0x006A9440) whatever its
    /// argument: no waypoints, the next index 0, no search and nowhere to drive.
    #[test]
    fn stop_movement_0x006a9430_clears_the_path_with_either_argument() {
        for request_stop in [true, false] {
            for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
                let mut w = under_way(motion);
                w.stop_movement(request_stop);
                assert!(w.path.is_empty(), "{motion:?} {request_stop}");
                assert_eq!(w.next, 0, "{motion:?} {request_stop}");
                assert!(w.search.is_none(), "{motion:?} {request_stop}");
                assert_eq!(w.driving(), None, "{motion:?} {request_stop}");
                assert!(!w.is_walking(), "{motion:?} {request_stop}");
            }
        }
    }

    /// With its argument set, `RequestStop` (0x00A63AC0, called at 0x006A944E): a walker in state 1 or 2 goes to state 3.
    #[test]
    fn stop_movement_0x006a9430_with_true_takes_a_walker_to_stopping() {
        for running in [false, true] {
            let mut w = under_way(Motion::Moving);
            w.running = running;
            w.stop_movement(true);
            assert_eq!(w.motion, Motion::Stopping, "running {running}");
            assert_eq!(w.sound_state(), 3, "running {running}");
        }
    }

    /// With its argument set, `RequestStop` (0x00A63AC0): a standing turn (state 4) ends at idle (`SetState(0)`).
    #[test]
    fn stop_movement_0x006a9430_with_true_ends_a_standing_turn_at_idle() {
        let mut w = under_way(Motion::Turning);
        w.stop_movement(true);
        assert_eq!(w.motion, Motion::Idle);
        assert_eq!(w.sound_state(), 0);
    }

    /// With its argument set, `RequestStop` (0x00A63AC0) leaves states 0 and 3 as they are.
    #[test]
    fn stop_movement_0x006a9430_with_true_leaves_standing_and_stopping() {
        for motion in [Motion::Idle, Motion::Stopping] {
            let mut w = under_way(motion);
            w.stop_movement(true);
            assert_eq!(w.motion, motion);
        }
    }

    /// A controller `under_way` in `motion` with a move target, a target speed and a desired facing.
    fn targeted(motion: Motion) -> MovementController<()> {
        MovementController {
            move_target: Some(7),
            target_speed: 1.5,
            desired_facing: Vec3::X,
            ..under_way(motion)
        }
    }

    /// `RequestStop` (0x00A63AC0) takes a walk or a run (1, 2) to `SetState(3)` (0x00A63ADD): the target speed is zeroed,
    /// the move target and the drive kept (SetState's case 3, 0x00A63865).
    #[test]
    fn request_stop_0x00a63ac0_walk_or_run_stops_keeping_target_and_drive() {
        for running in [false, true] {
            let mut w = targeted(Motion::Moving);
            w.running = running;
            w.stop_movement(true);
            assert_eq!(w.motion, Motion::Stopping, "running {running}");
            assert_eq!(w.target_speed, 0.0, "running {running}");
            assert_eq!((w.move_target, w.driven), (Some(7), true), "running {running}");
        }
    }

    /// `RequestStop` (0x00A63AC0) takes a standing turn (4) to `SetState(0)` (0x00A63AD5): the move target cleared, the drive
    /// over, the speed and the target speed zeroed (SetState's case 0, 0x00A6383F).
    #[test]
    fn request_stop_0x00a63ac0_standing_turn_goes_idle_and_clears() {
        let mut w = MovementController::<()> {
            speed: 1.5,
            ..targeted(Motion::Turning)
        };
        w.stop_movement(true);
        assert_eq!(w.motion, Motion::Idle);
        assert_eq!((w.move_target, w.driven), (None, false));
        assert_eq!((w.speed, w.target_speed), (0.0, 0.0));
    }

    /// `RequestStop` (0x00A63AC0) calls nothing for states 0 and 3 (JNZ at 0x00A63AD3): the move target, the drive and the
    /// target speed stay.
    #[test]
    fn request_stop_0x00a63ac0_idle_or_stopping_is_left() {
        for motion in [Motion::Idle, Motion::Stopping] {
            let mut w = targeted(motion);
            w.stop_movement(true);
            assert_eq!(w.motion, motion);
            assert_eq!(
                (w.move_target, w.driven, w.target_speed),
                (Some(7), true, 1.5),
                "{motion:?}"
            );
        }
    }

    /// `RequestStop` (0x00A63AC0) writes only through `SetState` (0x00A63800), which leaves the desired facing (+0x8C): from
    /// every state the stop keeps it.
    #[test]
    fn request_stop_0x00a63ac0_keeps_the_desired_facing() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = targeted(motion);
            w.stop_movement(true);
            assert_eq!(w.desired_facing, Vec3::X, "{motion:?}");
        }
    }

    /// With its argument clear, the JZ at 0x006A944A skips `RequestStop`: every state is kept, a walker in state 1 still
    /// walking with only its path dropped, a standing turn still turning.
    #[test]
    fn stop_movement_0x006a9430_with_false_keeps_the_state() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut w = under_way(motion);
            w.stop_movement(false);
            assert_eq!(w.motion, motion);
            assert!(w.path.is_empty());
        }
    }

    /// `PlaceObstacle` (0x006A3BC0, at 0x006A9455) is called with either argument and from every state, after the stop.
    #[test]
    fn stop_movement_0x006a9430_places_the_stamp_from_every_state() {
        for request_stop in [true, false] {
            for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
                let mut w = under_way(motion);
                w.stop_movement(request_stop);
                assert!(w.obstacle_due, "{motion:?} {request_stop}");
            }
        }
    }

    /// `CCCreature::StopMovement` (0x006A9430) calls `PlaceObstacle` (0x006A3BC0, at 0x006A9455) with either argument: the stop
    /// that ends a walk leaves state 3, so its stamp is hard; a retarget's `StopMovement(false)` leaves state 1, so its stamp is
    /// soft. `DropWalk` (0x006A2A20) and `MovementPath::Clear` (0x00A62F30) place nothing.
    #[test]
    fn stop_movement_0x006a9430_asks_a_stamp_in_the_state_it_leaves() {
        let walking = || MovementController::<()> {
            motion: Motion::Moving,
            speed: 4.0,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            ..Default::default()
        };
        let mut ended = walking();
        assert!(ended.stamps_soft());
        ended.stop_movement(true);
        assert!(ended.obstacle_due);
        assert!(!ended.stamps_soft(), "state 3 places a hard stamp");
        let mut retarget = walking();
        retarget.stop_movement(false);
        assert!(retarget.obstacle_due);
        assert!(retarget.stamps_soft(), "state 1 places a soft stamp");
        let mut dropped = walking();
        dropped.drop_walk();
        assert!(!dropped.obstacle_due);
        let mut cleared = walking();
        cleared.clear_path();
        assert!(!cleared.obstacle_due);
        assert!(cleared.path.is_empty() && cleared.next == 0 && cleared.search.is_none());
        assert_eq!(cleared.motion, Motion::Moving, "Clear leaves the state");
    }

    /// A walk a click gave the creature is not the keys': with the steering nothing it goes on.
    #[test]
    fn a_click_walk_is_not_stopped_by_no_input() {
        let mut walker = driven_walker();
        walker.driven = false;
        walker.stop_if_no_input(Vec3::ZERO);
        assert_eq!(walker.motion, Motion::Moving);
        assert_eq!(walker.path.len(), 2);
        assert!(!walker.stop_pending);
    }

    /// `StopIfNoInput` (0x00763C90): driven and a kept direction of zero stops; a kept direction does not.
    #[test]
    fn the_game_going_on_stops_a_drive_the_keys_let_go_in_the_pause() {
        let mut walker = driven_walker();
        walker.stop_if_no_input(Vec3::Y);
        assert_eq!(walker.motion, Motion::Moving);
        walker.stop_if_no_input(Vec3::ZERO);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.driven, "StopMoving's SetState(3) leaves the drive flag");
        assert!(walker.path.is_empty());
        assert!(walker.stop_pending);
    }

    /// `StopIfNoInput` (0x00763C90): each of the three components is tested (the exits at 0x00763CA5, 0x00763CAF, 0x00763CB9):
    /// any one of them nonzero keeps the drive going.
    #[test]
    fn stop_if_no_input_0x00763c90_any_component_keeps_the_drive() {
        for kept in [Vec3::X, Vec3::Y, Vec3::Z] {
            let mut walker = driven_walker();
            walker.stop_if_no_input(kept);
            assert_eq!(walker.motion, Motion::Moving, "{kept:?}");
            assert_eq!(walker.path.len(), 2);
            assert!(!walker.stop_pending);
        }
    }

    /// `StopIfNoInput` (0x00763C90): `FCOM` counts -0 equal to 0, so negative zeros stop the drive.
    #[test]
    fn stop_if_no_input_0x00763c90_negative_zero_is_zero() {
        let mut walker = driven_walker();
        walker.stop_if_no_input(Vec3::new(-0.0, -0.0, -0.0));
        assert_eq!(walker.motion, Motion::Stopping);
    }

    /// `StopIfNoInput` (0x00763C90): a NaN compares unordered (parity set, `JP` leaves), so it is not zero and the drive goes on.
    #[test]
    fn stop_if_no_input_0x00763c90_nan_is_not_zero() {
        for kept in [
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(0.0, f32::NAN, 0.0),
            Vec3::new(0.0, 0.0, f32::NAN),
        ] {
            let mut walker = driven_walker();
            walker.stop_if_no_input(kept);
            assert_eq!(walker.motion, Motion::Moving);
        }
    }

    /// `SetState(0)` clears the drive (0x00A63854), the stop (state 3) does not: the flag outlives the stop clip.
    #[test]
    fn the_drive_ends_with_the_controllers_idle() {
        let mut walker = driven_walker();
        walker.stop_movement(true);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.driven, "still driven while it stops");
        walker.set_state(Motion::Idle);
        assert!(!walker.driven);
        // And a new state never sets it.
        walker.set_state(Motion::Moving);
        assert!(!walker.driven);
    }

    /// `PlayerSteering::Reset` (0x00763830): a driven walk (+0xB24 is 1) is stopped through `StopMoving` (0x00763810): state 3,
    /// still driven.
    #[test]
    fn reset_0x00763830_stops_a_driven_walk() {
        let mut walker = driven_walker();
        walker.reset_steering();
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.driven);
        assert!(walker.stop_pending);
    }

    /// `PlayerSteering::Reset` (0x00763830): a driven standing turn goes to state 3 through `StopMoving`, not to idle.
    #[test]
    fn reset_0x00763830_stops_a_driven_turn_into_state_3() {
        let mut walker = MovementController::<()> {
            motion: Motion::Turning,
            driven: true,
            ..Default::default()
        };
        walker.reset_steering();
        assert_eq!(walker.motion, Motion::Stopping);
    }

    /// `PlayerSteering::Reset` (0x00763830): a walk that is not driven (a click's) is left as it is (JNZ at 0x0076383D).
    #[test]
    fn reset_0x00763830_leaves_a_walk_not_driven() {
        let mut walking = driven_walker();
        walking.driven = false;
        walking.reset_steering();
        assert_eq!(walking.motion, Motion::Moving);
        assert_eq!(walking.path.len(), 2);
        assert_eq!(walking.next, 1);
        assert_eq!(walking.speed, 4.0);
        assert!(!walking.stop_pending);
    }

    /// `PlayerSteering::Reset` (0x00763830): a driven creature idle or already stopping is left as it is (`StopMoving`'s 0 and
    /// 3).
    #[test]
    fn reset_0x00763830_leaves_a_driven_idle_or_stopping_creature() {
        for motion in [Motion::Idle, Motion::Stopping] {
            let mut walker = MovementController::<()> {
                motion,
                speed: 2.0,
                driven: true,
                ..Default::default()
            };
            walker.reset_steering();
            assert_eq!(walker.motion, motion);
            assert_eq!(walker.speed, 2.0);
            assert!(walker.driven);
            assert!(!walker.stop_pending);
        }
    }

    /// `StopMoving` (0x00763810): a walk or a run (state 1, 2) is asked for state 3, its target speed zeroed (`SetState(3)`).
    #[test]
    fn stop_moving_0x00763810_puts_a_walk_into_the_stop() {
        let mut walker = driven_walker();
        walker.target_speed = 4.0;
        walker.stop_moving();
        assert_eq!(walker.motion, Motion::Stopping);
        assert_eq!(walker.target_speed, 0.0);
    }

    /// `StopMoving` (0x00763810): only 0 and 3 are left, so a standing turn (4) goes to stopping, not to idle as
    /// `RequestStop` (0x00A63AC0) takes it.
    #[test]
    fn stop_moving_0x00763810_puts_a_standing_turn_into_the_stop() {
        let mut walker = MovementController::<()> {
            motion: Motion::Turning,
            driven: true,
            ..Default::default()
        };
        walker.stop_moving();
        assert_eq!(walker.motion, Motion::Stopping);
    }

    /// `StopMoving` (0x00763810): an idle controller (state 0) is left as it is.
    #[test]
    fn stop_moving_0x00763810_leaves_an_idle_controller() {
        let mut walker = MovementController::<()> {
            driven: true,
            ..Default::default()
        };
        walker.stop_moving();
        assert_eq!(walker.motion, Motion::Idle);
        assert!(!walker.anim_active);
        assert!(!walker.stop_pending);
        assert!(!walker.obstacle_due);
    }

    /// `StopMoving` (0x00763810): a controller already stopping (state 3) is left as it is.
    #[test]
    fn stop_moving_0x00763810_leaves_a_stop_under_way() {
        let mut walker = MovementController::<()> {
            motion: Motion::Stopping,
            speed: 2.0,
            driven: true,
            ..Default::default()
        };
        walker.stop_moving();
        assert_eq!(walker.motion, Motion::Stopping);
        assert_eq!(walker.speed, 2.0);
        assert!(!walker.stop_pending);
        assert!(!walker.obstacle_due);
    }

    /// `StopMoving` (0x00763810): `SetState(3)` clears the drive only for state 0, so the creature stays driven while it stops.
    #[test]
    fn stop_moving_0x00763810_keeps_the_drive_flag() {
        let mut walker = driven_walker();
        walker.stop_moving();
        assert!(walker.driven);
    }

    /// `StopMoving` (0x00763810) calls nothing but `SetState`: the desired facing is kept and no stamp is placed, unlike
    /// `CCCreature::StopMovement` (0x006A9430, `PlaceObstacle`).
    #[test]
    fn stop_moving_0x00763810_keeps_the_facing_and_places_no_stamp() {
        let mut walker = driven_walker();
        walker.desired_facing = Vec3::X;
        walker.stop_moving();
        assert_eq!(walker.desired_facing, Vec3::X);
        assert!(!walker.obstacle_due);
    }

    /// `StopMoving` (0x00763810): with no clip held the stop clip is asked; with one held (a start) it is not.
    #[test]
    fn stop_moving_0x00763810_asks_the_stop_clip_only_with_none_held() {
        let mut walker = driven_walker();
        walker.stop_moving();
        assert!(walker.stop_pending);
        let mut starting = driven_walker();
        starting.held = Some(Held {
            kind: crate::ai::movement::transition::Kind::Start,
            row: 3,
            node: (),
        });
        starting.stop_moving();
        assert_eq!(starting.motion, Motion::Stopping);
        assert!(!starting.stop_pending);
    }

    /// The drive's direction goes with the stop (state 3 steps nothing, 0x00A644E0), so the walk system has no way left.
    #[test]
    fn stop_moving_0x00763810_drops_the_drives_direction() {
        let mut walker = driven_walker();
        walker.desired = Some(Vec2::Y);
        walker.stop_moving();
        assert_eq!(walker.driving(), None);
        assert!(!walker.is_walking());
    }

    /// `StopMoving` (0x00763810): a drive given and not yet stepped is state 1 or 2 already (`SetMoving` sets +0xB20 at once),
    /// so it goes to state 3 still driven, and the stop's end (`SetState(0)`, 0x00A63854) clears the drive.
    #[test]
    fn stop_moving_0x00763810_stops_a_drive_not_yet_stepped_and_its_end_clears_the_drive() {
        let mut walker = MovementController::<()> {
            driven: true,
            desired: Some(Vec2::Y),
            ..Default::default()
        };
        walker.stop_moving();
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.driven);
        assert_eq!(walker.driving(), None);
        walker.end_stop(true, false);
        assert_eq!(walker.motion, Motion::Idle);
        assert!(!walker.driven);
    }

    /// `StopIfNoInput` (0x00763C90) jumps to `StopMoving`: a driven standing turn with no kept direction goes to stopping.
    #[test]
    fn stop_if_no_input_0x00763c90_stops_a_driven_turn_through_stop_moving() {
        let mut walker = MovementController::<()> {
            motion: Motion::Turning,
            driven: true,
            ..Default::default()
        };
        walker.stop_if_no_input(Vec3::ZERO);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(!walker.obstacle_due);
    }

    /// The drive has no path: it is its desired direction, dropped by the stop (state 3 steps nothing), and the controller with
    /// it only while driven.
    #[test]
    fn the_drive_is_a_direction_and_the_stop_drops_it() {
        let mut walker = MovementController::<()> {
            driven: true,
            desired: Some(Vec2::Y),
            ..Default::default()
        };
        assert_eq!(walker.driving(), Some(Vec2::Y));
        assert!(walker.is_walking());
        walker.stop_movement(true);
        assert_eq!(walker.driving(), None);
        assert!(!walker.is_walking());
        // A direction left with no drive (the controller idle) steps nothing.
        walker.desired = Some(Vec2::Y);
        walker.driven = false;
        assert_eq!(walker.driving(), None);
    }

    /// `Drive` (0x007A8C20): `SetDesiredDirection` (0x007A23C0, +0x7C) and the desired facing (+0x8C) given, the creature driven
    /// (+0xB24, 0x007A8E77), a path the keys cut dropped; the same direction again keeps nothing to drop.
    #[test]
    fn drive_0x007a8c20_gives_the_direction_the_facing_and_the_drive() {
        let mut walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            ..Default::default()
        };
        let apply = crate::ai::drive::Apply {
            direction: Vec2::Y,
            facing: Vec2::Y,
            run: true,
        };
        walker.give_drive(&apply);
        assert!(walker.path.is_empty() && walker.next == 0);
        assert!(walker.driven && walker.running);
        assert_eq!(walker.desired, Some(Vec2::Y));
        assert_eq!(walker.move_dir, Vec2::Y);
        assert_eq!(walker.desired_facing, Vec3::Y);
        assert_eq!(
            walker.mover(),
            crate::ai::drive::Mover::Moving,
            "given and not yet stepped counts as moving"
        );
    }

    fn drive_toward(direction: Vec2) -> crate::ai::drive::Apply {
        crate::ai::drive::Apply {
            direction,
            facing: Vec2::Y,
            run: false,
        }
    }

    /// `MovementController::Update` (0x00A644E0): the frame's turn (`TurnTowardMovement` 0x00A63B20) goes to the frame's
    /// orientation, before the anim controller's update; the anim input (`PushAnimInput` 0x00A63520) still carries the
    /// facing the update copied at its head (+0xA0), and the standing turn's end (0x00A645B3) tests the turned one: a
    /// creature two degrees short of the facing asked (more than the one-degree end) both turns and ends the turn in one
    /// frame, its anim input facing where it stood.
    #[test]
    fn the_anim_input_carries_the_facing_the_update_began_with_and_a_turn_ends_by_the_frames() {
        /// Fixture: a 30 Hz frame as the controller takes it, whole milliseconds.
        const FRAME_MS: i32 = 33;
        /// Fixture: the bearing the standing turn asks for, and the creature's, two degrees short of it.
        const ASKED: f32 = 30.0;
        const SHORT_OF_IT: f32 = 28.0;
        const DRAWN: bool = true;
        const NO_CLIP_HELD: bool = false;
        let asked = Vec3::from_angle(ASKED);
        let began = Vec3::from_angle(SHORT_OF_IT);
        let mut walker = MovementController::<()> {
            orientation: began,
            desired_facing: asked,
            motion: Motion::Turning,
            ..Default::default()
        };
        let turned = walker.frame_turn(None, FRAME_MS).expect("state 4 turns");
        assert!(turned.angle_between(asked) < TURN_ANGLE, "one frame's turn reaches it");
        let input = walker.push_anim_input(true, 0.0, false).expect("an anim controller");
        assert_eq!(input.facing, began, "the input's facing is the update's head's");
        walker.end_turn_when_faced(DRAWN, NO_CLIP_HELD, turned);
        assert_eq!(walker.motion, Motion::Idle, "ended by the frame's turned facing");
    }

    /// `Update` (0x00A644E0) calls `FollowPath` only for a path with points: a controller in state 1 whose path a retarget
    /// dropped (`StopMovement(false)`, 0x006A9430), not driven, is not turned that frame; driven, `StepPosition` turns it;
    /// stopping (3), it turns; idle, never.
    #[test]
    fn a_frame_turns_only_where_the_update_steps_or_stands_turning() {
        /// Fixture: a 30 Hz frame as the controller takes it, whole milliseconds.
        const FRAME_MS: i32 = 33;
        let toward = Vec3::X;
        let mut walker = MovementController::<()> {
            desired_facing: toward,
            motion: Motion::Moving,
            ..Default::default()
        };
        assert_eq!(
            walker.frame_turn(None, FRAME_MS),
            None,
            "moving with no path and no drive"
        );
        walker.driven = true;
        assert!(
            walker.frame_turn(None, FRAME_MS).is_some(),
            "driven: StepPosition turns"
        );
        walker.driven = false;
        walker.path = vec![Vec3::ZERO, Vec3::X];
        assert!(walker.frame_turn(None, FRAME_MS).is_some(), "a path: FollowPath turns");
        walker.path.clear();
        walker.motion = Motion::Stopping;
        assert!(walker.frame_turn(None, FRAME_MS).is_some(), "stopping turns");
        walker.motion = Motion::Idle;
        assert_eq!(walker.frame_turn(None, FRAME_MS), None);
    }

    /// `SetDesiredDirection` (0x007A23C0) stores `Vector3::Normalized` (0x00451A30, called at 0x007A23D5) of what it is
    /// given at +0x7C: a longer direction is stored unit.
    #[test]
    fn set_desired_direction_0x007a23c0_stores_the_direction_normalized() {
        let mut walker = MovementController::<()>::default();
        walker.give_drive(&drive_toward(Vec2::new(0.0, 3.0)));
        assert_eq!(walker.move_dir, Vec2::Y);
        assert_eq!(walker.desired, Some(Vec2::Y));
        walker.give_drive(&drive_toward(Vec2::new(3.0, 4.0)));
        assert_eq!(walker.move_dir, Vec2::new(0.6, 0.8));
        assert_eq!(walker.desired, Some(Vec2::new(0.6, 0.8)));
    }

    /// 0x00451A30's fallback: a direction whose squared length is 1e-6 or less, zero included, is stored as (1, 0).
    #[test]
    fn set_desired_direction_0x007a23c0_stores_no_direction_as_x() {
        let mut walker = MovementController::<()>::default();
        walker.give_drive(&drive_toward(Vec2::ZERO));
        assert_eq!(walker.move_dir, Vec2::X);
        assert_eq!(walker.desired, Some(Vec2::X));
        walker.give_drive(&drive_toward(Vec2::new(0.0, 5e-4)));
        assert_eq!(walker.move_dir, Vec2::X);
        assert_eq!(walker.desired, Some(Vec2::X));
    }

    /// The store (`MOVAPS` at 0x007A23E0) replaces the old direction whole: nothing of a blended heading is kept.
    #[test]
    fn set_desired_direction_0x007a23c0_replaces_the_direction_whole() {
        let mut walker = MovementController::<()> {
            move_dir: Vec2::new(0.6, 0.8),
            ..Default::default()
        };
        walker.give_drive(&drive_toward(Vec2::new(-2.0, 0.0)));
        assert_eq!(walker.move_dir, Vec2::new(-1.0, 0.0));
        assert_eq!(walker.desired, Some(Vec2::new(-1.0, 0.0)));
    }

    /// The creature's +0xB20 as the drive reads it: each state its own, an idle controller with a way counted as moving.
    #[test]
    fn the_mover_state_is_the_controllers() {
        use crate::ai::drive::Mover;
        let mut walker = MovementController::<()>::default();
        assert_eq!(walker.mover(), Mover::Idle);
        for (state, mover) in [
            (Motion::Moving, Mover::Moving),
            (Motion::Stopping, Mover::Stopping),
            (Motion::Turning, Mover::Turning),
        ] {
            walker.motion = state;
            assert_eq!(walker.mover(), mover);
        }
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;

    /// Fixture: a 30 Hz frame as the controller takes it, whole milliseconds.
    const FRAME_MS: i32 = 33;

    /// A controller idle and facing +y, asked to face `asked`.
    fn asked(asked: Vec3) -> MovementController {
        MovementController {
            turning: Some(asked),
            ..Default::default()
        }
    }

    /// `SetDesiredFacing` (0x00A638B0) from idle: off by more than a degree the standing turn begins (state 4) and the desired
    /// facing (+0x8C) is the ask on the ground, made unit; `EnterTurnInPlace` (0x00A6AFF0) reads the angle and side from it, so
    /// an ask with a height turns by its bearing alone.
    #[test]
    fn a_standing_ask_begins_the_turn_by_the_desired_facing_on_the_ground() {
        let mut walker = asked(Vec3::new(-2.0, 0.0, 2.0));
        let turn = walker.ask_turn(false, false).expect("a turn");
        assert_eq!(walker.motion, Motion::Turning);
        assert_eq!(walker.desired_facing, Vec3::new(-1.0, 0.0, 0.0));
        assert!((turn.degrees - 90.0).abs() < 1e-4, "{turn:?}");
        assert!(turn.left);
    }

    /// Within a degree the ask is faced and dropped; a drawn controller holding a root-motion clip keeps it for later
    /// (0x00A63985: no `SetState(4)`), the desired facing written either way.
    #[test]
    fn a_faced_ask_is_dropped_and_a_busy_one_held() {
        let mut faced = asked(Vec3::from_angle(0.5));
        assert_eq!(faced.ask_turn(false, false), None);
        assert_eq!(faced.turning, None);
        assert_eq!(faced.motion, Motion::Idle);
        let mut busy = asked(Vec3::X);
        assert_eq!(busy.ask_turn(true, true), None);
        assert_eq!(busy.turning, Some(Vec3::X));
        assert_eq!(busy.desired_facing, Vec3::X);
        assert_eq!(busy.motion, Motion::Idle);
    }

    /// `RequestStop` (0x00A63AC0) leaves the desired facing: the stop (state 3) turns on toward where the walk was going
    /// (`MovementController::Update` 0x00A644E0 calls `TurnTowardMovement` in state 3).
    #[test]
    fn a_stop_turns_on_toward_the_desired_facing() {
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            desired_facing: Vec3::X,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            ..Default::default()
        };
        walker.stop_movement(true);
        assert_eq!(walker.motion, Motion::Stopping);
        assert_eq!(walker.turn_target(None), Some(Vec3::X));
        walker.drop_walk();
        assert_eq!(walker.desired_facing, Vec3::X, "DropWalk 0x006A2A20 leaves +0x8C");
        assert_eq!(walker.turn_target(None), None, "idle turns nothing");
    }

    /// `TurnTowardMovement` (0x00A63B20): a move target's direction in place of the desired facing (0x00A63B55); nothing toward
    /// a zero desired facing; nothing at all while idle.
    #[test]
    fn turn_toward_movement_0x00a63b20_aims_at_the_move_target_else_the_desired_facing() {
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            desired_facing: Vec3::Y,
            ..Default::default()
        };
        assert_eq!(walker.turn_target(Some(Vec3::X)), Some(Vec3::X));
        assert_eq!(walker.turn_target(None), Some(Vec3::Y));
        walker.desired_facing = Vec3::ZERO;
        assert_eq!(walker.turn_target(None), None);
        walker.motion = Motion::Idle;
        assert_eq!(walker.turn_target(Some(Vec3::X)), None);
    }

    /// `TurnTowardMovement` (0x00A63B95..0x00A63B9C): state 0 turns nothing, toward a move target or a desired facing; every
    /// other state turns.
    #[test]
    fn turn_toward_movement_0x00a63b20_turns_in_every_state_but_idle() {
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let walker = MovementController::<()> {
                motion,
                desired_facing: Vec3::Y,
                ..Default::default()
            };
            assert_eq!(walker.turn_target(None), Some(Vec3::Y), "{motion:?}");
            assert_eq!(walker.turn_target(Some(Vec3::X)), Some(Vec3::X), "{motion:?}");
        }
        let idle = MovementController::<()> {
            desired_facing: Vec3::Y,
            ..Default::default()
        };
        assert_eq!(idle.turn_target(None), None);
        assert_eq!(idle.turn_target(Some(Vec3::X)), None);
    }

    /// State 3's end (0x00A644E0): `SetState(0)` then `SetDesiredFacing(+0x8C)`; a stop that left the creature a quarter turn
    /// off asks the standing turn, which the next frame begins; one that left it facing asks nothing.
    #[test]
    fn the_stops_end_asks_the_turn_it_left_undone() {
        let mut walker = MovementController::<()> {
            motion: Motion::Stopping,
            desired_facing: Vec3::X,
            ..Default::default()
        };
        walker.end_stop(false, false);
        assert_eq!(walker.motion, Motion::Idle);
        assert_eq!(walker.turning, Some(Vec3::X));
        assert!(walker.ask_turn(false, false).is_some());
        assert_eq!(walker.motion, Motion::Turning);
        let mut faced = MovementController::<()> {
            motion: Motion::Stopping,
            desired_facing: Vec3::Y,
            ..Default::default()
        };
        faced.end_stop(false, false);
        assert_eq!((faced.motion, faced.turning), (Motion::Idle, None));
    }

    /// State 3's end calls `SetDesiredFacing` (0x00A645A1), which makes its own test of the controller free
    /// (0x00A63974..0x00A63987): a drawn creature holding a root-motion clip (another clip's than the stop's) is set idle and
    /// asked no turn, a quarter turn off or not; drawn with none held, or not drawn with one, the turn is asked.
    #[test]
    fn update_0x00a644e0_the_stops_end_asks_no_turn_of_a_drawn_creature_with_a_root_clip() {
        let stopping = || MovementController::<()> {
            motion: Motion::Stopping,
            desired_facing: Vec3::X,
            ..Default::default()
        };
        let mut held = stopping();
        held.end_stop(true, true);
        assert_eq!((held.motion, held.turning), (Motion::Idle, None));
        assert_eq!(held.desired_facing, Vec3::X, "+0x8C is written whatever comes of it");
        let mut free = stopping();
        free.end_stop(true, false);
        assert_eq!((free.motion, free.turning), (Motion::Idle, Some(Vec3::X)));
        let mut not_drawn = stopping();
        not_drawn.end_stop(false, true);
        assert_eq!((not_drawn.motion, not_drawn.turning), (Motion::Idle, Some(Vec3::X)));
        // Faced (the constructor's orientation is +y), none is asked.
        let mut faced = MovementController::<()> {
            motion: Motion::Stopping,
            desired_facing: Vec3::Y,
            ..Default::default()
        };
        faced.end_stop(true, false);
        assert_eq!((faced.motion, faced.turning), (Motion::Idle, None));
    }

    /// State 4's end (0x00A645B3..0x00A645FD): faced within a degree of +0x8C, or with it zero, and no clip held, state 0 and
    /// the ask dropped; a clip held keeps the turn.
    #[test]
    fn the_standing_turn_ends_once_faced_with_no_clip_held() {
        let turning = |desired: Vec3| MovementController::<()> {
            motion: Motion::Turning,
            desired_facing: desired,
            turning: Some(desired),
            ..Default::default()
        };
        let mut faced = turning(Vec3::from_angle(0.5));
        faced.end_turn_when_faced(true, true, faced.orientation);
        assert_eq!(faced.motion, Motion::Turning, "a clip held");
        faced.end_turn_when_faced(true, false, faced.orientation);
        assert_eq!((faced.motion, faced.turning), (Motion::Idle, None));
        let mut off = turning(Vec3::X);
        off.end_turn_when_faced(true, false, off.orientation);
        assert_eq!(off.motion, Motion::Turning);
        let mut none = turning(Vec3::ZERO);
        none.end_turn_when_faced(true, false, none.orientation);
        assert_eq!(none.motion, Motion::Idle);
    }

    /// `MovementController::Update` (0x00A644E0) in state 3 or 4: `TurnTowardMovement` (0x00A64560) turns it and the speed is 0
    /// at once (0x00A64565), whether or not a way is given; neither `StepPosition` nor `FollowPath` steps it.
    #[test]
    fn update_0x00a644e0_states_three_and_four_turn_and_zero_the_speed() {
        for motion in [Motion::Stopping, Motion::Turning] {
            for way in [false, true] {
                let mut walker = MovementController::<()> {
                    motion,
                    speed: 3.0,
                    desired_facing: Vec3::X,
                    ..Default::default()
                };
                walker.step_speed(way, 4.0, FRAME_MS, false);
                assert_eq!(walker.speed, 0.0, "{motion:?} way {way}");
                assert_eq!(walker.target_speed, 0.0, "{motion:?}: no UpdateSpeed");
                assert_eq!(walker.turn_target(None), Some(Vec3::X), "{motion:?}");
            }
        }
    }

    /// 0x00A6453B..0x00A64545: a driven controller in state 1 or 2 steps along its desired direction (`StepPosition`), not a
    /// path; one not driven steps no direction.
    #[test]
    fn update_0x00a644e0_a_driven_controller_steps_its_desired_direction() {
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            desired: Some(Vec2::X),
            driven: true,
            ..Default::default()
        };
        assert_eq!(walker.driving(), Some(Vec2::X));
        walker.driven = false;
        assert_eq!(walker.driving(), None);
        // Not driven and with no path point (0x00A64553), `FollowPath` is not called: the speed it had is kept.
        walker.speed = 1.0;
        walker.step_speed(false, 4.0, FRAME_MS, false);
        assert_eq!(walker.speed, 1.0);
    }

    /// State 3's tail (0x00A64575..0x00A6458D): a creature not drawn (+0x74 clear) ends its stop whatever its anim controller
    /// holds; a drawn one once its anim controller has left start, stop and turn (+0x54 & 0x1C zero).
    #[test]
    fn update_0x00a644e0_a_stop_ends_not_drawn_or_out_of_the_transition() {
        let stopping = MovementController::<()> {
            motion: Motion::Stopping,
            ..Default::default()
        };
        assert!(stopping.stop_over(false, true));
        assert!(stopping.stop_over(false, false));
        assert!(stopping.stop_over(true, false));
    }

    /// State 3's tail: drawn, with its anim controller still in a start, stop or turn mode, the stop goes on (the `JNZ` at
    /// 0x00A6458D past `SetState`); and only state 3 has this tail.
    #[test]
    fn update_0x00a644e0_a_drawn_stop_holds_while_its_transition_plays() {
        let stopping = MovementController::<()> {
            motion: Motion::Stopping,
            ..Default::default()
        };
        assert!(!stopping.stop_over(true, true));
        for motion in [Motion::Idle, Motion::Moving, Motion::Turning] {
            let walker = MovementController::<()> {
                motion,
                ..Default::default()
            };
            assert!(!walker.stop_over(false, false), "{motion:?}");
        }
    }

    /// State 4's tail (0x00A645E0..0x00A645F7): faced, a creature not drawn ends its turn with a root-motion clip held; a drawn
    /// one only with none.
    #[test]
    fn update_0x00a644e0_a_faced_turn_ends_unless_drawn_with_a_root_clip() {
        let turning = || MovementController::<()> {
            motion: Motion::Turning,
            desired_facing: Vec3::from_angle(0.5),
            turning: Some(Vec3::from_angle(0.5)),
            ..Default::default()
        };
        let mut not_drawn = turning();
        not_drawn.end_turn_when_faced(false, true, not_drawn.orientation);
        assert_eq!((not_drawn.motion, not_drawn.turning), (Motion::Idle, None));
        let mut drawn = turning();
        drawn.end_turn_when_faced(true, true, drawn.orientation);
        assert_eq!(drawn.motion, Motion::Turning);
        drawn.end_turn_when_faced(true, false, drawn.orientation);
        assert_eq!(drawn.motion, Motion::Idle);
        // Off by more than TURN_ANGLE, no creature ends it.
        let mut off = MovementController::<()> {
            motion: Motion::Turning,
            desired_facing: Vec3::X,
            ..Default::default()
        };
        off.end_turn_when_faced(false, false, off.orientation);
        assert_eq!(off.motion, Motion::Turning);
    }

    /// The tail's `SetState(0)` (0x00A63800, called at 0x00A645FD and 0x00A64593) is SetState's own: the speeds zeroed, the
    /// drive over and the move target cleared.
    #[test]
    fn update_0x00a644e0_the_tails_idle_is_set_states() {
        let mut turned = MovementController::<()> {
            motion: Motion::Turning,
            desired_facing: Vec3::Y,
            speed: 2.0,
            target_speed: 2.0,
            driven: true,
            move_target: Some(7),
            ..Default::default()
        };
        turned.end_turn_when_faced(false, false, turned.orientation);
        assert_eq!(turned.motion, Motion::Idle);
        assert_eq!(
            (turned.speed, turned.target_speed, turned.driven, turned.move_target),
            (0.0, 0.0, false, None)
        );
        let mut stopped = MovementController::<()> {
            motion: Motion::Stopping,
            desired_facing: Vec3::Y,
            speed: 2.0,
            driven: true,
            move_target: Some(7),
            ..Default::default()
        };
        assert!(stopped.stop_over(false, true));
        stopped.end_stop(false, false);
        assert_eq!(stopped.motion, Motion::Idle);
        assert_eq!((stopped.speed, stopped.driven, stopped.move_target), (0.0, false, None));
    }

    /// The turn of a sub-action's own update (`TurnToward` 0x007A51F0): only for a creature not drawn, idle or turning; the
    /// fast turn over the update's whole milliseconds.
    #[test]
    fn turn_toward_0x007a51f0_turns_only_a_creature_not_drawn_and_standing() {
        let mut walker = MovementController::<()>::default();
        walker.turn_toward_update(true, Vec3::X, FRAME_MS);
        assert_eq!(walker.orientation, Vec3::Y, "drawn: its own update turns it");
        walker.turn_toward_update(false, Vec3::X, FRAME_MS);
        assert_eq!(walker.orientation, fast_turn(Vec3::Y, Vec3::X, FRAME_MS));
        let mut moving = MovementController::<()> {
            motion: Motion::Moving,
            ..Default::default()
        };
        moving.turn_toward_update(false, Vec3::X, FRAME_MS);
        assert_eq!(moving.orientation, Vec3::Y);
    }

    /// `UpdateSpeed` (0x00A635D0) only in states 1 and 2 with a way; 0 in any other state; a moving controller with no way
    /// (a retarget's search) keeps its speed.
    #[test]
    fn the_speed_steps_only_while_moving_with_a_way() {
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            speed: 1.0,
            ..Default::default()
        };
        walker.step_speed(false, 4.0, FRAME_MS, false);
        assert_eq!(walker.speed, 1.0);
        walker.step_speed(true, 4.0, FRAME_MS, false);
        assert_eq!(walker.speed, super::super::update_speed(1.0, 4.0, FRAME_MS, false, 0.0));
        walker.held = Some(Held {
            kind: super::super::transition::Kind::Start,
            row: 0,
            node: (),
        });
        walker.step_speed(true, 4.0, FRAME_MS, true);
        assert_eq!(walker.speed, 4.0, "a start clip takes the speed at once");
        walker.held = None;
        walker.motion = Motion::Stopping;
        walker.step_speed(true, 4.0, FRAME_MS, false);
        assert_eq!(walker.speed, 0.0);
    }

    /// 0x00A635F3: `UpdateSpeed` writes the speed asked (+0xE4) before it moves the speed, ramping or not.
    #[test]
    fn update_speed_writes_the_target_speed() {
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            speed: 1.0,
            ..Default::default()
        };
        walker.step_speed(true, 4.0, FRAME_MS, false);
        assert_eq!(walker.target_speed, 4.0);
        assert!(walker.speed < 4.0);
        walker.held = Some(Held {
            kind: super::super::transition::Kind::Start,
            row: 0,
            node: (),
        });
        walker.step_speed(true, 2.5, FRAME_MS, true);
        assert_eq!(walker.target_speed, 2.5);
        assert_eq!(walker.speed, 2.5);
    }

    /// 0x00A63639-0x00A63669: the alignment's products and sum are rounded once to a float, so where the products nearly
    /// cancel its sign is the exact sum's: here a sum of floats rounded per product is 0, the exact one is -2^-24, and a
    /// lower target is taken at once.
    #[test]
    fn the_alignment_keeps_the_sign_of_its_exact_sum() {
        let a = 1.0 + 2f32.powi(-12);
        let b = 1.0 + 2f32.powi(-11);
        let move_dir = Vec2::new(-a, 1.0);
        let desired_facing = Vec3::new(a, b, 0.0);
        assert_eq!(-a * a + b, 0.0, "rounded per product the sum cancels");
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            speed: 3.5,
            move_dir,
            desired_facing,
            ..Default::default()
        };
        walker.step_speed(true, 1.5, FRAME_MS, false);
        assert_eq!(walker.speed, 1.5);
    }

    /// `AdvanceWaypoint` (0x00A63E10), called by `AdvanceAlongPath` (0x00A63F40) for each waypoint passed: from index 1 the
    /// walker takes each waypoint in turn; at the last the exe refuses (0x00A63E4A) and keeps its index there, which this
    /// controller marks by an index past the path, and a further pass changes nothing. The point the end holds is still the
    /// last waypoint.
    #[test]
    fn a_waypoint_passed_moves_the_index_on_and_the_last_ends_the_path() {
        let mut walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            next: 1,
            ..Default::default()
        };
        walker.pass_waypoint();
        assert_eq!(walker.next, 2);
        walker.pass_waypoint();
        assert_eq!(walker.next, 3);
        assert_eq!(walker.hold_at_waypoint(), Some(Vec3::Y));
        walker.pass_waypoint();
        assert_eq!(walker.next, 3);
        assert_eq!(walker.hold_at_waypoint(), Some(Vec3::Y));
    }

    /// `AdvanceWaypoint` (0x00A63E10) refuses on a path with no points (0x00A63E3E): passing a waypoint there leaves the
    /// index alone.
    #[test]
    fn a_waypoint_passed_on_an_empty_path_changes_nothing() {
        let mut walker = MovementController::<()>::default();
        walker.pass_waypoint();
        assert_eq!(walker.next, 0);
        assert!(walker.path.is_empty());
    }

    fn walker_on(path: Vec<Vec3>) -> MovementController<()> {
        MovementController::<()> {
            path,
            ..Default::default()
        }
    }

    /// `DistanceToEnd` (0x00A63E80) measures to the path's last point (`GetWaypoint` of count - 1, 0x00A63EE7), straight,
    /// not along the waypoints nor to the next one.
    #[test]
    fn the_distance_to_the_end_is_to_the_last_point() {
        let walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0)],
            next: 1,
            ..Default::default()
        };
        assert_eq!(walker.distance_to_end(Vec3::ZERO), 5.0);
        assert_eq!(walker.distance_to_end(Vec3::new(3.0, 1.0, 0.0)), 3.0);
    }

    /// `DistanceToEnd` (0x00A63E80) squares x and y only; its third term is 0 x 0 (0x00A63F15): a height between the creature
    /// and the last point does not count.
    #[test]
    fn the_distance_to_the_end_is_across_the_ground() {
        let walker = walker_on(vec![Vec3::ZERO, Vec3::new(3.0, 4.0, 2.0)]);
        assert_eq!(walker.distance_to_end(Vec3::ZERO), 5.0);
        assert_eq!(walker.distance_to_end(Vec3::new(0.0, 0.0, -10.0)), 5.0);
        assert_eq!(walker.distance_to_end(Vec3::new(3.0, 4.0, 7.0)), 0.0);
    }

    /// `DistanceToEnd` (0x00A63E80): a path with no points gives 0 (0x00A63EA2, 0x00A63EBF), wherever the creature is.
    #[test]
    fn the_distance_to_the_end_of_no_path_is_zero() {
        let none = MovementController::<()>::default();
        assert_eq!(none.distance_to_end(Vec3::X), 0.0);
        assert_eq!(none.distance_to_end(Vec3::new(100.0, -50.0, 3.0)), 0.0);
        let one = walker_on(vec![Vec3::new(1.0, 1.0, 0.0)]);
        assert_eq!(
            one.distance_to_end(Vec3::new(4.0, 5.0, 0.0)),
            5.0,
            "one point is a path with an end"
        );
    }

    /// `DistanceToEnd` (0x00A63E80): the squares and their sum are kept wide and rounded once to a float (0x00A63F1B) before
    /// the root. Here dx² = 1 + 2^-11 + 2^-24 and dy² = 2^-23 + 2^-26: rounded once the sum is 1 + 2^-11 + 2^-22, while each
    /// square rounded to a float first gives 1 + 2^-11 + 2^-23, whose root is a different float.
    #[test]
    fn the_distance_to_the_end_rounds_its_squared_sum_once() {
        let (dx, dy) = (1.0 + 2f32.powi(-12), 3.0 * 2f32.powi(-13));
        let walker = walker_on(vec![Vec3::ZERO, Vec3::new(0.0, 0.0, 5.0)]);
        let once = ((1.0 + 2f64.powi(-11) + 2f64.powi(-22)) as f32).sqrt();
        let per_square = (dx * dx + dy * dy).sqrt();
        assert_ne!(once, per_square);
        assert_eq!(walker.distance_to_end(Vec3::new(dx, dy, 0.0)), once);
    }

    /// `FollowPath` (0x00A64350) keeps `DistanceToEnd` as the distance left (+0xE8): on a straight path, a frame's step along
    /// it ([`crate::ai::movement::aim_along_path`]) takes that much off.
    #[test]
    fn the_distance_to_the_end_drops_by_the_step_taken_along_a_straight_path() {
        let walker = walker_on(vec![Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0)]);
        let ground = [Vec2::ZERO, Vec2::new(3.0, 4.0)];
        assert_eq!(walker.distance_to_end(Vec3::ZERO), 5.0);
        let advance = crate::ai::movement::aim_along_path(Vec2::ZERO, &ground, 1, 0.0, 1.0, Vec2::new(0.6, 0.8));
        let after = walker.distance_to_end(Vec3::new(advance.position.x, advance.position.y, 0.0));
        assert!((after - 4.0).abs() < 1e-6, "{after}");
    }

    fn three_point_walker(next: usize) -> MovementController<()> {
        MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)],
            next,
            ..Default::default()
        }
    }

    /// `HoldAtWaypoint` (0x00A62BC0): a path with points holds the waypoint at its index (`GetWaypoint(+0x88)` into +0x20,
    /// +0x18 = 1).
    #[test]
    fn hold_at_waypoint_0x00a62bc0_holds_the_waypoint_at_the_index() {
        assert_eq!(three_point_walker(0).hold_at_waypoint(), Some(Vec3::ZERO));
        assert_eq!(three_point_walker(1).hold_at_waypoint(), Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(three_point_walker(2).hold_at_waypoint(), Some(Vec3::new(4.0, 5.0, 6.0)));
    }

    /// `HoldAtWaypoint` (0x00A62BC0): a path with no points holds nothing (+0x18 = 0, 0x00A62C1A), whatever its index.
    #[test]
    fn hold_at_waypoint_0x00a62bc0_holds_nothing_on_an_empty_path() {
        assert_eq!(MovementController::<()>::default().hold_at_waypoint(), None);
        let walker = MovementController::<()> {
            next: 1,
            ..Default::default()
        };
        assert_eq!(walker.hold_at_waypoint(), None);
    }

    /// `HoldAtWaypoint` (0x00A62BC0): the engine's index stays on the last waypoint at the path's end (`AdvanceWaypoint`
    /// 0x00A63E10 refuses at 0x00A63E4A), so a walked path holds its last waypoint. This controller's end marker, an index
    /// past the path, holds that waypoint too.
    #[test]
    fn hold_at_waypoint_0x00a62bc0_holds_the_last_waypoint_of_a_walked_path() {
        let last = Vec3::new(4.0, 5.0, 6.0);
        let mut passed = three_point_walker(2);
        passed.pass_waypoint();
        assert_eq!(passed.hold_at_waypoint(), Some(last));
        let mut finished = three_point_walker(1);
        finished.finish_path();
        assert_eq!(finished.next, 3);
        assert_eq!(finished.hold_at_waypoint(), Some(last));
    }

    /// Setting off (`EnterStart` 0x00A6AE30 with `SetState(1)`): state 1, the stop clip named and the ask forgotten, the start
    /// unlocked.
    #[test]
    fn setting_off_forgets_the_stop_named_and_the_ask() {
        let mut walker = MovementController::<()> {
            stop_row: 74,
            turning: Some(Vec3::X),
            start_locked: true,
            ..Default::default()
        };
        walker.set_off();
        assert_eq!(walker.motion, Motion::Moving);
        assert_eq!((walker.stop_row, walker.turning, walker.start_locked), (0, None, false));
    }

    /// `CCCreature::UpdateMovement` (0x006BB890) places the creature by its controller (`UpdateController` 0x006B6880, at
    /// 0x006BBA39) only when `MovementController::Update` (0x00A644E0) answers true: state 0 with no way given answers false,
    /// so a creature standing with no move or turn is not moved; any other state, or a way given, answers true.
    #[test]
    fn update_movement_places_the_creature_only_when_the_controller_answers_true() {
        let idle = MovementController::<()>::default();
        assert!(!idle.controlled(false));
        assert!(idle.controlled(true));
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            let walker = MovementController::<()> {
                motion,
                ..Default::default()
            };
            assert!(walker.controlled(false), "{motion:?}");
        }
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
        c.set_move_weights(true, 0.0, None, None);
        assert_eq!(
            c.weights.map(|w| w.weights()),
            Some(MoveWeights {
                run: 0.0,
                straight: ALL_OF_RUNF,
                left: NO_LEAN,
                right: NO_LEAN,
            })
        );
        c.set_move_weights(true, 1.0, None, Some(LEAN));
        let w = c.weights.as_mut().unwrap().update(FRAME);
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
        c.set_move_weights(true, 1.0, None, None);
        c.set_move_weights(false, 0.0, None, None);
        assert!(c.weights.is_some(), "a stop sets none: they stand");
        c.motion = Motion::Idle;
        c.set_move_weights(false, 0.0, None, None);
        assert!(c.weights.is_none());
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
        MovementController {
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            motion: Motion::Moving,
            running: true,
            speed: 5.0,
            target_speed: 5.0,
            driven: true,
            move_target: Some(TARGET),
            held: Some(Held {
                kind: Kind::Start,
                row: 3,
                node: (),
            }),
            weights: Some(MoveTweens::at(MoveWeights {
                run: 1.0,
                straight: 1.0,
                left: 0.0,
                right: 0.0,
            })),
            ..Default::default()
        }
    }

    /// 0x00A63AF3 to 0x00A63AFE: a controller not in state 0 is set to it, `SetState(0)` clearing the drive, the move target
    /// and both speeds.
    #[test]
    fn hard_stop_0x00a63af0_sets_a_moving_controller_idle() {
        let mut c = running();
        c.hard_stop();
        assert_eq!(c.motion, Motion::Idle);
        assert!(!c.driven);
        assert_eq!(c.move_target, None);
        assert_eq!((c.speed, c.target_speed), (0.0, 0.0));
    }

    /// 0x00A63AFA: a controller already in state 0 is not given `SetState`, so a move target set while idle is kept.
    #[test]
    fn hard_stop_0x00a63af0_leaves_an_idle_controllers_state_alone() {
        let mut c = MovementController::<()> {
            move_target: Some(TARGET),
            ..Default::default()
        };
        c.hard_stop();
        assert_eq!(c.motion, Motion::Idle);
        assert_eq!(c.move_target, Some(TARGET));
    }

    /// The run is the state 2 (the byte +0xF6 is 1 in that state alone, 0x00A63883, and zeroed by `SetState`'s case 0,
    /// 0x00A63848): at state 0 nothing runs, whichever state the controller was in.
    #[test]
    fn hard_stop_0x00a63af0_ends_the_run() {
        let mut c = running();
        c.hard_stop();
        assert!(!c.running);
        let mut idle = MovementController::<()> {
            running: true,
            ..Default::default()
        };
        idle.hard_stop();
        assert!(!idle.running);
    }

    /// 0x00A6BE1D: `SetMode(1, 0)` from the motion mode runs `EnterIdle` (0x00A6ABF0), whose call at 0x00A6AC1D resets the
    /// lean controller (`LeanController::Reset` 0x00A6E200).
    #[test]
    fn hard_stop_0x00a63af0_resets_the_lean() {
        let mut c = running();
        c.lean.update(100, Vec2::X);
        c.lean.update(100, Vec2::Y);
        assert_ne!(c.lean, Lean::default());
        c.hard_stop();
        assert_eq!(c.lean, Lean::default());
    }

    /// 0x00A6BE1D: `SetMode(1, 0)` enters idle, whose `ClearTransition` (0x00A6A2B0) lets the held clip go, whatever its kind.
    #[test]
    fn hard_stop_0x00a63af0_lets_the_held_clip_go() {
        for kind in [Kind::Start, Kind::Stop, Kind::Turn] {
            let mut c = running();
            c.held = Some(Held { kind, row: 3, node: () });
            c.hard_stop();
            assert_eq!(c.held, None, "{kind:?}");
        }
    }

    /// 0x00A6BE24: `ZeroTreeWeights` (0x00A69CF0) zeroes the movement tree's weights.
    #[test]
    fn hard_stop_0x00a63af0_zeroes_the_tree_weights() {
        let mut c = running();
        c.hard_stop();
        assert!(c.weights.is_none());
    }

    /// The animation controller goes to idle mode, not the stop's mode 8: a stop asked of a walk (`stop_movement`, state 3)
    /// and not yet played is not played.
    #[test]
    fn hard_stop_0x00a63af0_plays_no_stop() {
        let mut c = running();
        c.held = None;
        c.stop_movement(true);
        assert!(c.stop_pending);
        c.hard_stop();
        assert!(!c.stop_pending);
        assert_eq!(c.motion, Motion::Idle);
    }

    /// A standing turn (state 4) ends at state 0, and the facing it was asked for is not asked again.
    #[test]
    fn hard_stop_0x00a63af0_ends_a_standing_turn() {
        let mut c = MovementController::<()> {
            motion: Motion::Turning,
            turning: Some(Vec3::X),
            ..Default::default()
        };
        c.hard_stop();
        assert_eq!(c.motion, Motion::Idle);
        assert_eq!(c.turning, None);
    }

    /// Neither `SetState`, `EnterIdle`, `ClearTransition`, `ZeroTreeWeights` nor `StopLeafClips` writes the stop row named
    /// (+0x60), the start's lock (+0x6E) or the desired facing (+0x8C).
    #[test]
    fn hard_stop_0x00a63af0_keeps_the_stop_row_the_lock_and_the_desired_facing() {
        let mut c = running();
        c.stop_row = 74;
        c.start_locked = true;
        c.desired_facing = Vec3::X;
        c.hard_stop();
        assert_eq!(c.stop_row, 74);
        assert!(c.start_locked);
        assert_eq!(c.desired_facing, Vec3::X);
    }

    /// `MovementController::HardStop` does not touch the path (`MovementPath` is the creature's +0xA40, not the controller's):
    /// the move sub-action finds its waypoints and sets the controller moving again (0x007A935F).
    #[test]
    fn hard_stop_0x00a63af0_keeps_the_path() {
        let mut c = running();
        c.hard_stop();
        assert_eq!(c.path, vec![Vec3::ZERO, Vec3::X]);
        assert_eq!(c.next, 1);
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
                held: Some(Held { kind, row: 3, node: () }),
                ..Default::default()
            };
            c.hard_stop();
            assert_eq!(c.motion, Motion::Idle, "{motion:?}");
            assert_eq!(c.held, None, "{motion:?} {kind:?}");
        }
    }

    /// 0x00A6BE17: already idle (mode 1), `SetMode` is skipped and idle is not entered again: nothing of `EnterIdle`
    /// (0x00A6ABF0) runs, so its `DeactivateWhenFaded` does not clear the active byte (+0x70), which `HardStop` itself
    /// never writes; no clip is held and the lean stays at rest.
    #[test]
    fn hard_stop_0x00a6be10_does_not_reenter_idle_when_already_idle() {
        let mut c = MovementController::<()> {
            anim_active: true,
            ..Default::default()
        };
        c.hard_stop();
        assert!(c.anim_active, "+0x70 is not written");
        assert_eq!(c.motion, Motion::Idle);
        assert_eq!(c.held, None);
        assert_eq!(c.lean, Lean::default());
    }

    /// 0x00A6BE24: `ZeroTreeWeights` (0x00A69CF0) runs whatever the mode, after the `JZ` at 0x00A6BE17 joins: an idle
    /// controller whose tree still stands has its weights zeroed too.
    #[test]
    fn hard_stop_0x00a6be10_zeroes_the_weights_even_from_idle() {
        let mut c = MovementController::<()> {
            weights: Some(MoveTweens::at(MoveWeights {
                run: 1.0,
                straight: 1.0,
                left: 0.0,
                right: 0.0,
            })),
            ..Default::default()
        };
        c.hard_stop();
        assert!(c.weights.is_none());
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
        c.leaf_phase.set_from_text("21");
        let kept = c.leaf_phase;
        c.hard_stop();
        assert_eq!(c.leaf_phase, kept);
        assert_ne!(c.leaf_phase, LeafPhase::default());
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
            held: kind.map(|kind| Held {
                kind,
                row: ROW,
                node: (),
            }),
            ..Default::default()
        };
        c.lean.update(100, Vec2::X);
        c.lean.update(100, Vec2::Y);
        assert_ne!(c.lean, Lean::default());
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
            assert_eq!(c.lean, Lean::default(), "{kind:?}");
        }
    }

    /// 0x00A6B6ED: `ClearTransition` (0x00A6A2B0) runs whatever mode is left, and lets the held start, stop or turn clip go
    /// (+0x5C zeroed at 0x00A6A2F4).
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_lets_the_held_clip_of_any_mode_go() {
        for kind in LEFT_MODES {
            let mut c = holding(kind);
            c.hard_stop();
            assert_eq!(c.held, None, "{kind:?}");
            assert_eq!(c.motion, Motion::Idle, "{kind:?}");
        }
    }

    /// 0x00A6A2B8: from the motion mode nothing is held, and `ClearTransition` leaves nothing held; the stop row named (+0x60),
    /// which `ClearTransition` does not write, is kept.
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_with_nothing_held_clears_nothing_more() {
        let mut c = holding(None);
        c.stop_row = 74;
        c.hard_stop();
        assert_eq!(c.held, None);
        assert_eq!(c.stop_row, 74);
    }
}

#[cfg(test)]
mod push_anim_input_tests {
    //! `MovementController::PushAnimInput` (0x00A63520) and the input `MovementAnimController::SetInput` (0x00A6B180) takes.
    use super::*;

    /// Fixture: a target the controller faces.
    const TARGET: u32 = 7;

    /// A controller running north-east, facing north, turning toward east.
    fn running() -> MovementController<()> {
        MovementController {
            motion: Motion::Moving,
            speed: 4.0,
            move_dir: Vec2::new(0.6, 0.8),
            desired_facing: Vec3::X,
            orientation: Vec3::Y,
            slope: Some(0.5),
            anim_z: 1.0,
            ..Default::default()
        }
    }

    /// No anim controller (+0x74 clear, the `JZ` at 0x00A63530): nothing is pushed, the kept height left.
    #[test]
    fn push_anim_input_0x00a63520_pushes_nothing_without_an_anim_controller() {
        let mut w = running();
        assert_eq!(w.push_anim_input(false, 3.0, true), None);
        assert_eq!(w.anim_z, 1.0);
    }

    /// The move direction (+0x80), the desired facing (+0x90) and the facing (+0xA0) go into the input as they are.
    #[test]
    fn push_anim_input_0x00a63520_carries_the_directions_as_they_are() {
        let mut w = running();
        let input = w.push_anim_input(true, 3.0, false).expect("an anim controller");
        assert_eq!(input.move_direction, Vec3::new(0.6, 0.8, 0.0));
        assert_eq!(input.desired_facing, Vec3::X);
        assert_eq!(input.facing, Vec3::Y);
    }

    /// The input's speed is the speed (+0xE0) times the slope factor (+0xD8); a factor not yet computed is 1.
    #[test]
    fn push_anim_input_0x00a63520_gives_the_speed_times_the_slope_factor() {
        let mut w = running();
        assert_eq!(w.push_anim_input(true, 0.0, false).unwrap().speed, 2.0);
        w.slope = None;
        assert_eq!(w.push_anim_input(true, 0.0, false).unwrap().speed, 4.0);
    }

    /// The speed is read at the push (0x00A63536), after the controller's step: a controller the step stopped (`SetState(3)`,
    /// its speed 0) pushes a speed of 0, and `ComputeMoveFlags` (0x00A6A0B0) gives that input no motion bit.
    #[test]
    fn push_anim_input_0x00a63520_reads_the_speed_as_the_step_left_it() {
        let mut w = running();
        w.stop_at_end();
        let input = w.push_anim_input(true, 0.0, false).unwrap();
        assert_eq!(input.speed, 0.0);
        assert!(!crate::ai::movement::compute_move_flags(&input).moves());
    }

    /// `SetInput` keeps the last input's height as the previous one (0x00A6B186..0x00A6B1F6): a second push has the first's.
    #[test]
    fn push_anim_input_0x00a63520_keeps_the_height_for_the_next_input() {
        let mut w = running();
        let first = w.push_anim_input(true, 3.0, false).unwrap();
        assert_eq!((first.z, first.previous_z), (3.0, 1.0));
        let second = w.push_anim_input(true, 5.0, false).unwrap();
        assert_eq!((second.z, second.previous_z), (5.0, 3.0));
        assert_eq!(w.anim_z, 5.0);
    }

    /// The strafe byte (+0x6F, 0x00A635AA..0x00A635C2): the anim controller's combat byte (+0x6C) and the move target (+0xF8),
    /// both or not at all.
    #[test]
    fn push_anim_input_0x00a63520_strafes_only_in_combat_with_a_move_target() {
        for (combat, target, strafing) in [
            (false, None, false),
            (true, None, false),
            (false, Some(TARGET), false),
            (true, Some(TARGET), true),
        ] {
            let mut w = running();
            w.move_target = target;
            let input = w.push_anim_input(true, 0.0, combat).unwrap();
            assert_eq!(input.strafing, strafing, "combat {combat}, target {target:?}");
        }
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
        MovementController {
            motion: Motion::Moving,
            speed: 4.0,
            move_dir: Vec2::new(0.6, 0.8),
            desired_facing: Vec3::X,
            orientation: Vec3::Y,
            slope: Some(0.5),
            anim_z: 1.0,
            stop_row: STOP_ROW,
            kept_flags: MoveFlags {
                backward: true,
                ..MoveFlags::NONE
            },
            ..Default::default()
        }
    }

    /// No anim controller (+0x74 clear: 0x00A6352C in the push, the `JZ` at 0x00A63CF2 before `Update`): nothing is pushed
    /// and nothing updated, the kept height, the kept flags and the stop clip named as they were.
    #[test]
    fn update_anim_controller_0x00a63ce0_does_nothing_without_an_anim_controller() {
        let mut w = running();
        assert_eq!(w.update_anim_controller(false, 3.0, false), None);
        assert_eq!(w.anim_z, 1.0);
        assert_eq!(
            w.kept_flags,
            MoveFlags {
                backward: true,
                ..MoveFlags::NONE
            }
        );
        assert_eq!(w.stop_row, STOP_ROW);
    }

    /// With an anim controller the input is pushed (0x00A63CE9): the speed times the slope factor, the directions as they
    /// are, and its height kept for the next frame.
    #[test]
    fn update_anim_controller_0x00a63ce0_pushes_the_input() {
        let mut w = running();
        let input = w.update_anim_controller(true, 3.0, false).expect("an anim controller");
        assert_eq!(input.speed, 2.0);
        assert_eq!(input.move_direction, Vec3::new(0.6, 0.8, 0.0));
        assert_eq!(input.desired_facing, Vec3::X);
        assert_eq!(input.facing, Vec3::Y);
        assert_eq!((input.z, input.previous_z), (3.0, 1.0));
        assert_eq!(w.anim_z, 3.0);
    }

    /// `Update` (0x00A63CFB) runs after the push: the flags kept (+0x44) are this frame's input's, not the last frame's.
    #[test]
    fn update_anim_controller_0x00a63ce0_keeps_this_frames_flags() {
        let mut w = running();
        let first = w.update_anim_controller(true, 0.0, false).unwrap();
        assert_eq!(w.kept_flags, compute_move_flags(&first));
        w.desired_facing = Vec3::new(-1.0, 0.0, 0.0);
        w.move_dir = Vec2::new(-0.6, 0.8);
        let second = w.update_anim_controller(true, 0.0, false).unwrap();
        assert_ne!(compute_move_flags(&first), compute_move_flags(&second));
        assert_eq!(w.kept_flags, compute_move_flags(&second));
    }

    /// `Update` keeps no flags standing or stopping (states 0 and 3, 0x00A6BF22), whatever the input; moving or turning it
    /// keeps `ComputeMoveFlags`' (0x00A6A0B0).
    #[test]
    fn update_anim_controller_0x00a63ce0_keeps_no_flags_standing_or_stopping() {
        for motion in [Motion::Idle, Motion::Stopping] {
            let mut w = running();
            w.motion = motion;
            w.update_anim_controller(true, 0.0, false).unwrap();
            assert_eq!(w.kept_flags, MoveFlags::NONE, "{motion:?}");
        }
        for motion in [Motion::Moving, Motion::Turning] {
            let mut w = running();
            w.motion = motion;
            let input = w.update_anim_controller(true, 0.0, false).unwrap();
            assert_eq!(w.kept_flags, compute_move_flags(&input), "{motion:?}");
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
        assert_eq!(w.stop_row, 0);

        let mut w = running();
        w.motion = Motion::Idle;
        w.update_anim_controller(true, 0.0, false).unwrap();
        assert_eq!(w.stop_row, STOP_ROW);
    }
}

#[cfg(test)]
mod is_moving_tests {
    //! `MovementController::IsMoving` (0x00A630E0): off (+0x75 clear) never; on, the state not idle (+0x76), or, drawn (+0x74) with an anim controller
    //! (+0x70), the anim controller still active (its +0x70).
    use super::*;
    use crate::ai::movement::transition::Kind;

    const NOT_IDLE: [Motion; 3] = [Motion::Moving, Motion::Stopping, Motion::Turning];

    fn idle(anim_active: bool) -> MovementController {
        MovementController {
            motion: Motion::Idle,
            anim_active,
            ..Default::default()
        }
    }

    /// 0x00A630EE: the state byte +0x76 is the answer's base, so any state but idle answers moving, drawn or not, the anim
    /// controller active or not.
    #[test]
    fn is_moving_0x00a630e0_any_state_but_idle_is_moving() {
        for motion in NOT_IDLE {
            for anim_active in [false, true] {
                for drawn in [false, true] {
                    let w = MovementController::<()> {
                        motion,
                        anim_active,
                        ..Default::default()
                    };
                    assert!(
                        w.is_moving(true, drawn),
                        "{motion:?}, active {anim_active}, drawn {drawn}"
                    );
                }
            }
        }
    }

    /// 0x00A630E0..0x00A630E8: a controller that is off (+0x75 clear, between `BindLookAt` 0x007F25BD and `ReleaseLookAt`
    /// 0x007F2A9D) answers not moving before anything else is read: whatever the state, drawn or not, active or not.
    #[test]
    fn is_moving_0x00a630e0_a_controller_that_is_off_is_not_moving() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            for anim_active in [false, true] {
                for drawn in [false, true] {
                    let w = MovementController::<()> {
                        motion,
                        anim_active,
                        ..Default::default()
                    };
                    assert!(
                        !w.is_moving(false, drawn),
                        "{motion:?}, active {anim_active}, drawn {drawn}"
                    );
                }
            }
        }
    }

    /// 0x00A630F9: idle, drawn, its anim controller still active: the anim controller's byte is ORed in, moving.
    #[test]
    fn is_moving_0x00a630e0_idle_drawn_with_the_anim_controller_active_is_moving() {
        assert!(idle(true).is_moving(true, true));
    }

    /// 0x00A630F7: idle and not drawn (+0x74 clear): the anim controller is not asked, not moving.
    #[test]
    fn is_moving_0x00a630e0_idle_not_drawn_is_not_moving() {
        assert!(!idle(true).is_moving(true, false));
        assert!(!idle(false).is_moving(true, false));
    }

    /// 0x00A630F1: with no anim controller (+0x70 null) `SetState` tells none (0x00A6381D), so a creature that walked and
    /// stopped, drawn, answers not moving once idle.
    #[test]
    fn is_moving_0x00a630e0_idle_with_no_anim_controller_is_not_moving() {
        let mut w = MovementController::<()>::default();
        w.set_state(Motion::Moving);
        w.set_state(Motion::Idle);
        w.update_anim_controller(false, 0.0, false);
        assert!(!w.is_moving(true, true));
    }

    /// Idle with the anim controller not active: never made so (the constructor's 0, 0x00A69F5B), or deactivated once its
    /// tree faded (`DeactivateWhenFaded` 0x00A69DF0, 0x00A69E1F): not moving, drawn or not.
    #[test]
    fn is_moving_0x00a630e0_idle_with_the_anim_controller_faded_is_not_moving() {
        let fresh = MovementController::<()>::default();
        assert!(!fresh.anim_active);
        assert!(!fresh.is_moving(true, true) && !fresh.is_moving(true, false));

        let mut w = idle(true);
        // Not walking, idle, no transition held: the tree has faded and is deactivated.
        w.set_move_weights(false, 0.0, None, None);
        assert!(!w.anim_active);
        assert!(!w.is_moving(true, true) && !w.is_moving(true, false));
    }

    /// `SetState` (0x00A63800) tells the anim controller each change (0x00A63820), whose `SetState` (0x00A69C90) sets its
    /// active byte for a state not 0 (0x00A69CAA) and does not clear it for 0: a drawn creature just gone idle still moves.
    #[test]
    fn is_moving_0x00a630e0_a_creature_just_gone_idle_still_moves_while_drawn() {
        for motion in NOT_IDLE {
            let mut w = MovementController::<()>::default();
            w.set_state(motion);
            assert!(w.anim_active, "{motion:?}");
            w.set_state(Motion::Idle);
            assert!(w.anim_active, "{motion:?}: idle does not clear it");
            assert!(w.is_moving(true, true), "{motion:?}");
            assert!(!w.is_moving(true, false), "{motion:?}");
        }
    }

    /// A stop clip still held keeps the tree from fading (`DeactivateWhenFaded` runs in the idle mode alone, 0x00A6BCC0):
    /// the anim controller stays active and the drawn creature moving.
    #[test]
    fn is_moving_0x00a630e0_a_held_stop_clip_keeps_the_anim_controller_active() {
        let mut w = MovementController::<()>::default();
        w.set_state(Motion::Stopping);
        w.set_state(Motion::Idle);
        w.held = Some(Held {
            kind: Kind::Stop,
            row: 0,
            node: (),
        });
        w.set_move_weights(false, 0.0, None, None);
        assert!(w.is_moving(true, true));
    }

    /// `HardStop` (0x00A63AF0) zeroes the tree's weights (`ZeroTreeWeights` 0x00A69CF0) but not the active byte, which only
    /// `DeactivateWhenFaded` clears (0x00A69E1F): a drawn creature hard-stopped from a walk is still moving.
    #[test]
    fn is_moving_0x00a630e0_hard_stop_leaves_the_anim_controller_active() {
        let mut w = MovementController::<()>::default();
        w.set_state(Motion::Moving);
        w.hard_stop();
        assert_eq!(w.motion, Motion::Idle);
        assert!(w.is_moving(true, true));
    }
}

#[cfg(test)]
mod slope_factor_tests {
    use super::*;
    use crate::ai::movement::SLOPE_CUT;

    /// Ground sloping up toward +y at 30 degrees: its normal leans back, (0, -sin 30, cos 30).
    const UP_30: Vec3 = Vec3::new(0.0, -0.5, 0.866_025_4);
    const LEVEL: Vec3 = Vec3::new(0.0, 0.0, 1.0);
    const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    /// A controller in state 2: moving, running.
    fn run() -> MovementController<()> {
        MovementController {
            motion: Motion::Moving,
            running: true,
            speed: 4.0,
            ..Default::default()
        }
    }

    /// The factor straight up `UP_30` with a unit heading: d = 0.5 x 0.65, stored as a float, and 1 - d.
    fn up_30_factor() -> f32 {
        1.0 - (0.5 * SLOPE_CUT) as f32
    }

    /// 0x00A6345F: only state 2 cuts. Idle, stopping, turning and a walk (state 1) take the whole step uphill, the factor 1.
    #[test]
    fn slope_factor_0x00a63450_outside_state_2_takes_the_whole_step() {
        for (motion, running) in [
            (Motion::Idle, true),
            (Motion::Stopping, true),
            (Motion::Turning, true),
            (Motion::Moving, false),
        ] {
            let mut w = MovementController::<()> {
                motion,
                running,
                ..Default::default()
            };
            assert_eq!(w.slope_factor(2.0, UP_30, NORTH, false), 2.0);
            assert_eq!(w.slope, Some(1.0));
        }
    }

    /// 0x00A6346C: with the combat flag (+0xF9) set a run uphill is not cut.
    #[test]
    fn slope_factor_0x00a63450_combat_flag_takes_the_whole_step() {
        let mut w = run();
        assert_eq!(w.slope_factor(2.0, UP_30, NORTH, true), 2.0);
        assert_eq!(w.slope, Some(1.0));
    }

    /// 0x00A63459: the factor is set to 1 at each call: one cut before is not kept by a call that does not cut.
    #[test]
    fn slope_factor_0x00a63450_resets_the_factor_each_call() {
        let mut w = run();
        w.slope_factor(1.0, UP_30, NORTH, false);
        assert_eq!(w.slope, Some(up_30_factor()));
        assert_eq!(w.slope_factor(1.0, LEVEL, NORTH, false), 1.0);
        assert_eq!(w.slope, Some(1.0));
        w.slope = Some(0.5);
        w.set_state(Motion::Stopping);
        w.slope_factor(1.0, UP_30, NORTH, false);
        assert_eq!(w.slope, Some(1.0));
    }

    /// 0x00A634B4: d not above 0 cuts nothing: level ground, downhill, across the slope.
    #[test]
    fn slope_factor_0x00a63450_level_downhill_and_across_take_the_whole_step() {
        let mut w = run();
        for (normal, heading) in [
            (LEVEL, NORTH),
            (UP_30, Vec3::new(0.0, -1.0, 0.0)),
            (UP_30, Vec3::new(1.0, 0.0, 0.0)),
        ] {
            assert_eq!(w.slope_factor(3.0, normal, heading, false), 3.0);
            assert_eq!(w.slope, Some(1.0));
        }
    }

    /// 0x00A634B9..0x00A634CA: climbing, the factor is 1 - d: straight up 30 degrees, 1 - 0.325.
    #[test]
    fn slope_factor_0x00a63450_climbing_takes_one_less_d() {
        let mut w = run();
        let factor = up_30_factor();
        assert_eq!(w.slope_factor(2.0, UP_30, NORTH, false), 2.0 * factor);
        assert_eq!(w.slope, Some(factor));
        assert!((factor - 0.675).abs() < 1e-6);
    }

    /// 0x00A634C6 to 0x00A634E5: 1 - d at or under 0 makes the factor 0, and the step 0.
    #[test]
    fn slope_factor_0x00a63450_d_of_one_or_more_stops_the_step() {
        let mut w = run();
        let wall = Vec3::new(0.0, -1.0, 0.0);
        assert_eq!(w.slope_factor(2.0, wall, Vec3::new(0.0, 2.0, 0.0), false), 0.0);
        assert_eq!(w.slope, Some(0.0));
    }

    /// 0x00A63476..0x00A63492: the heading is read as given, not normalised: twice as long, twice the d.
    #[test]
    fn slope_factor_0x00a63450_does_not_normalise_the_heading() {
        let mut w = run();
        let factor = 1.0 - SLOPE_CUT as f32;
        assert_eq!(w.slope_factor(1.0, UP_30, Vec3::new(0.0, 2.0, 0.0), false), factor);
        assert!(factor < up_30_factor());
    }

    /// 0x00A634B4: an unordered d (a NaN heading) cuts nothing.
    #[test]
    fn slope_factor_0x00a63450_nan_cuts_nothing() {
        let mut w = run();
        assert_eq!(w.slope_factor(2.0, UP_30, Vec3::new(f32::NAN, 1.0, 0.0), false), 2.0);
        assert_eq!(w.slope, Some(1.0));
    }

    /// 0x00A634CA..0x00A634DA: the answer is the step times the factor kept at +0xD8, which `PushAnimInput` (0x00A63520)
    /// then multiplies the speed by.
    #[test]
    fn slope_factor_0x00a63450_keeps_the_factor_for_the_anim_input() {
        let mut w = run();
        let factor = up_30_factor();
        assert_eq!(w.slope_factor(0.5, UP_30, NORTH, false), 0.5 * factor);
        assert_eq!(w.push_anim_input(true, 0.0, false).unwrap().speed, 4.0 * factor);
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
        c.weights = Some(MoveTweens::at(MoveWeights {
            run,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        }));
        c.kept_flags = MoveFlags {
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
        c.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 75);
    }

    /// 0x00A6C143: the walk above the run keeps the row named before.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_run_loop_walking_keeps_the_row_before() {
        let mut c = moving(0.2, false);
        c.stop_row = 74;
        c.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 74);
    }

    /// 0x00A6C10C: with a transition clip held the anim controller is not in mode 2, and a loop's event stores nothing; nor
    /// does it in any state but moving.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_loop_out_of_mode_2_stores_nothing() {
        let mut c = moving(0.8, false);
        c.held = Some(Held {
            kind: Kind::Start,
            row: 84,
            node: (),
        });
        c.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 0);
        let mut c = moving(0.8, false);
        c.set_state(Motion::Stopping);
        c.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 0);
    }

    /// 0x00A6C1CB: a transition clip's event stores at once, held or not, moving or not.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_transition_clip_stores_at_once() {
        let mut c = MovementController {
            held: Some(Held {
                kind: Kind::Start,
                row: 84,
                node: (),
            }),
            ..MovementController::default()
        };
        c.on_set_transition(84, 97);
        assert_eq!(c.stop_row, 97);
    }

    /// 0x00A6C256..0x00A6C262: a text naming no row stores 0, forgetting the stop named before.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_name_of_no_row_clears_the_stop() {
        let mut c = moving(0.8, false);
        c.stop_row = 74;
        c.on_set_transition(RUN_LOOP_ROWS[0], 0);
        assert_eq!(c.stop_row, 0);
    }

    /// `GetWeight` (0x00A5EFA0) of a zeroed tree is 0 for every name: the compares tie, so a loop in mode 2 still stores.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_zeroed_tree_ties_and_stores() {
        let mut c = moving(0.8, false);
        c.weights = None;
        assert_eq!(
            c.loop_weights(),
            crate::ai::movement::transition::LoopWeights::default()
        );
        c.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 75);
        c.on_set_transition(WALK_LOOP_ROWS[0], 74);
        assert_eq!(c.stop_row, 74);
    }

    /// 0x00A6C15B..0x00A6C1C1: a walk loop's event stores walking forward, not walking backward (paramWalkBackward 1 and
    /// paramWalkForward 0 by the backward bit, `UpdateMotionWeights` 0x00A6B930..0x00A6B99C), nor running.
    #[test]
    fn on_anim_event_0x00a6bfa0_a_walk_loop_stores_only_walking_forward() {
        let mut c = moving(0.2, false);
        c.on_set_transition(WALK_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 75);
        let mut c = moving(0.2, true);
        c.on_set_transition(WALK_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 0);
        let mut c = moving(0.8, false);
        c.on_set_transition(WALK_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 0);
    }

    /// paramWalk is the rest of paramRun (`UpdateMotionWeights` 0x00A6B7A0 sets 1 - run): a run of a half ties and stores
    /// for both loops.
    #[test]
    fn on_anim_event_0x00a6bfa0_paramwalk_is_the_rest_of_paramrun() {
        let c = moving(0.5, false);
        let w = c.loop_weights();
        assert_eq!((w.run, w.walk, w.forward, w.backward), (0.5, 0.5, 1.0, 0.0));
        let mut c = moving(0.5, false);
        c.on_set_transition(RUN_LOOP_ROWS[0], 75);
        assert_eq!(c.stop_row, 75);
        c.on_set_transition(WALK_LOOP_ROWS[0], 74);
        assert_eq!(c.stop_row, 74);
    }

    /// A controller holding a transition clip of a row.
    fn holding(kind: Kind, row: i32) -> MovementController {
        MovementController {
            held: Some(Held { kind, row, node: () }),
            ..MovementController::default()
        }
    }

    /// 0x00A6C03F..0x00A6C073 and 0x00A6C07C..0x00A6C0B0: event 23 raised by the clip held sets the lock (+0x6E), event 24
    /// clears it; the test is asked of the row held (+0x5C).
    #[test]
    fn on_anim_event_0x00a6bfa0_the_held_clip_locks_and_unlocks_its_start() {
        let mut c = holding(Kind::Start, 84);
        c.on_mvmt_lock(true, |row| row == 84);
        assert!(c.start_locked);
        c.on_mvmt_lock(false, |row| row == 84);
        assert!(!c.start_locked);
    }

    /// 0x00A6C05A, 0x00A6C06D, 0x00A6C097, 0x00A6C0AA: an event of a clip that is not the one held, or with none held,
    /// leaves the lock as it was, set or clear.
    #[test]
    fn on_anim_event_0x00a6bfa0_another_clip_leaves_the_lock() {
        let mut c = holding(Kind::Start, 84);
        c.on_mvmt_lock(true, |row| row == 85);
        assert!(!c.start_locked);
        c.start_locked = true;
        c.on_mvmt_lock(false, |row| row == 85);
        assert!(c.start_locked);
        let mut c = MovementController::<()>::default();
        c.on_mvmt_lock(true, |_| true);
        assert!(!c.start_locked);
    }

    /// The lock cases test no mode (no load of +0x54 from 0x00A6C03F to 0x00A6C073): a held stop or turn raising event 23
    /// sets the byte
    /// as a start does.
    #[test]
    fn on_anim_event_0x00a6bfa0_the_lock_tests_no_mode() {
        for kind in [Kind::Stop, Kind::Turn] {
            let mut c = holding(kind, 74);
            c.on_mvmt_lock(true, |row| row == 74);
            assert!(c.start_locked, "{kind:?}");
        }
    }
}
