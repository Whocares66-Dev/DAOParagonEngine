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
use super::transition::Held;
use super::walkgrid::PathSearch;
use super::{LeafPhase, Motion, MoveWeights};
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
    /// Its lean into a turn (core movement::motion).
    pub lean: Lean,
    /// Whether its move now runs.
    pub running: bool,
    /// Its speed now (+0xE0).
    pub speed: f32,
    /// Its orientation vector: the creature's +0x130, which the controller's frame copies (+0x10 of the frame,
    /// `MovementController::Update` 0x00A644E0) and turns (`TurnTowardMovement` 0x00A63B20), and the creature takes back
    /// (`CCObject::SetOrientation` 0x00694CE0). On the ground and unit as the controller writes it; the constructor's is
    /// (0, 1, 0) (0x006999E8).
    pub orientation: Vec3,
    /// The desired facing of a standing turn (`SetDesiredFacing` 0x00A638B0, +0x8C: a unit vector on the ground), until it
    /// faces it.
    pub turning: Option<Vec3>,
    /// Its state (`MovementController` +0xF0).
    pub motion: Motion,
    /// Its start, stop or turn clip under way, which its root motion places (`MovementAnimController` +0x5C while the root
    /// motion holds it).
    pub held: Option<Held<N>>,
    /// The stop clip's row its clips' event 25 last named (`MovementAnimController` +0x60), 0 for none.
    pub stop_row: i32,
    /// Whether its run weighs at least its walk (`OnAnimEvent`'s test for the run set's event 25).
    pub run_dominant: bool,
    /// Where the next restart of its walk and run loops takes them up (`MovementAnimController` +0x64, set by a clip's event
    /// 26, `MvmtSetOffset`).
    pub leaf_phase: LeafPhase,
    /// The desired facing (+0x8C) held through its stop, which its fast turn turns to while it stops (state 3): where it was
    /// going when its stop began.
    pub heading: Option<Vec3>,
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
    /// set and cleared by `IsWithinCombatApproachRange` (`crate::strafe::within_approach_range`) for the drive and a move's
    /// walk, cleared with the controller's idle (`SetState(0)` calls `ClearMoveTarget`, 0x00A63841). Only a creature with the
    /// strafe clips takes one.
    pub move_target: Option<u32>,
    /// The controller's move direction (`MovementController` +0x7C, a unit vector over the ground, zero before it has one): the
    /// path follower's blended heading (`AdvanceAlongPath` 0x00A63F40, stored by `FollowPath` 0x00A64350) or the drive's
    /// desired direction (`SetDesiredDirection` 0x007A23C0). Blended into by the next frame's.
    pub move_dir: Vec2,
    /// The desired facing (+0x8C, `SetDesiredFacing` 0x00A638B0: a unit vector, zero for none) its turn aims at while it moves.
    pub desired_facing: Vec2,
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
    /// The movement tree's weights as the animation has them (`crate::movement::MoveWeights`: each moves toward the
    /// controller's target at 4 a second). Mode 8 (a stop) sets no weights, so they stand through it; they are zeroed once the
    /// tree has faded in idle (`DeactivateWhenFaded` 0x00A69DF0 -> `ZeroTreeWeights` 0x00A69CF0; also `HardStop`, `SetCombat` and
    /// the constructor), and `OnEnterMotionMode` 0x00A6A830 (whose `ActivateTree` 0x00A69CC0 sets the tree's own weight) leaves
    /// them. Paragon blends by ratio, so the exe's rise from 0 shows as the mode's own fade-in: a walk begins at its targets.
    pub weights: Option<MoveWeights>,
    /// The start clip is locked (`MovementAnimController` +0x6E: its event 23 `MvmtLock` until its 24 `MvmtUnlock`): the
    /// controller stopping does not cut it.
    pub start_locked: bool,
    /// Its path's search between RequestPath's calls (the path object at `[creature+0xA40]`, [`PathSearch`]): kept while it
    /// answers, cleared with the path ([`Self::stop_movement`]).
    pub search: Option<PathSearch>,
    /// The model's level of detail when it was last built (`MovementController` +0x2C, the params' +0xC, which
    /// `CCCreature::SetupMovementPath` 0x006A2A40 writes at 0x006A2AB5 from the model holder's level, called at the end of
    /// `CCCreature::BuildModel` 0x006BDC70 and by `CCCreature::SetLocation` 0x006B6BC0): the path search's far-goal byte asks
    /// it ([`crate::approach::goal_far_from_camera_focus`]). None is the holder's -1 (`AnimBase::AnimBase` 0x00A60C7C), the
    /// level a holder has until a band pass gives it one: a creature's first figure is built with its spawn, before the app's
    /// band pass has run for it. A figure built again takes the level its band draws then.
    pub model_lod: Option<i32>,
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
            // `CCObject::CCObject`'s orientation (0x006999E8).
            orientation: Vec3::Y,
            turning: None,
            motion: Motion::Idle,
            held: None,
            stop_row: 0,
            run_dominant: false,
            leaf_phase: LeafPhase::default(),
            heading: None,
            slide: Slide::default(),
            capsule: None,
            stop_pending: false,
            driven: false,
            desired: None,
            move_target: None,
            move_dir: Vec2::ZERO,
            desired_facing: Vec2::ZERO,
            followed: None,
            slope: None,
            anim_z: 0.0,
            weights: None,
            start_locked: false,
            search: None,
            model_lod: None,
        }
    }
}

impl<N> MovementController<N> {
    /// `MovementController::SetState` (0x00A63800): the state, and with it 0 (idle) the drive over (0x00A63854: +0xF4 cleared),
    /// the move target cleared (`ClearMoveTarget`) and the speed zeroed (+0xE0, 0x00A6383F). A state equal to the current one
    /// changes nothing at all (the compare and return at 0x00A6380D). Every change of `motion` goes through here, so the flag
    /// never outlives the state it belongs to. Answers whether the state changed.
    pub fn set_state(&mut self, to: Motion) -> bool {
        if to == self.motion {
            return false; // CMP state,[+0xF0] / JZ at 0x00A6380D
        }
        self.motion = to;
        if to == Motion::Idle {
            self.driven = false;
            self.move_target = None;
            self.speed = 0.0;
        }
        true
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
    /// a creature the keys drive is stopped (`StopMoving`, 0x00763810), as the keys let go. The camera-turn latch it also clears
    /// (+0x3C) is the steering's own.
    pub fn reset_steering(&mut self) {
        if self.driven {
            self.stop_movement(true);
        }
    }

    /// `CCCreature::StopMovement` (0x006A9430): the path dropped (`MovementPath::Reset`) and, with `request_stop`
    /// (StopMovement(true)), `MovementController::RequestStop` (0x00A63AC0): a state 1 or 2 goes to 3, a 4 to 0. A
    /// walk's stop clip is then played by the walk system (`stop_pending`), a standing turn simply ends. Every place that
    /// drops a walk calls this one, so the controller never keeps a state with no path (`Motion::Moving` forever).
    pub fn stop_movement(&mut self, request_stop: bool) {
        self.path.clear();
        // `MovementPath::Clear` (0x00A62F30) zeroes the search's record with the waypoints.
        self.search = None;
        self.next = 0;
        self.desired = None;
        if !request_stop {
            return;
        }
        match self.motion {
            Motion::Moving => {
                self.set_state(Motion::Stopping);
                self.speed = 0.0;
                self.heading = None;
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
    /// is gone, and the anim controller, finding the state 0, settles to its idle (`UpdateNoMotion` 0x00A6BCC0). A clip
    /// already begun is not cut. Its callers read: a PlayAnimation's set-up (0x007A4636), `Conjure` (0x007A6728), and the
    /// move commands' end handlers (0x00746D7D, 0x00746DED: a move that did not end in success; the turn's end, 0x00746E10;
    /// `World::walk_drops` says which).
    pub fn drop_walk(&mut self) {
        self.stop_movement(false);
        // `SetState(0)` (CALL from 0x006A2A20) zeroes the speed and clears the move target only where the state changes
        // (0x00A6380D): a move target set while idle is kept.
        self.set_state(Motion::Idle);
        self.stop_pending = false;
        self.turning = None;
        self.heading = None;
    }

    /// Its facing, the engine's bearing in degrees (-180 to 180, 0 along +y, counter-clockwise): `Vector3::ToAngle`
    /// (0x004EE570) of its orientation, as the model's turn takes it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }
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

    /// The constructor's orientation (`CCObject::CCObject`, 0x006999E8) is (0, 1, 0): a facing of 0.
    #[test]
    fn a_new_controller_faces_along_y() {
        let w = MovementController::<()>::default();
        assert_eq!(w.orientation, Vec3::Y);
        assert_eq!(w.facing(), 0.0);
    }
}
