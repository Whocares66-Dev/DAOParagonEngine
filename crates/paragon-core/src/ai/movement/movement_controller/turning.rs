//! Facing requests and turns applied to the current frame.

use super::MovementController;
use crate::ai::movement::transition::{fast_turn, turns_left};
use crate::ai::movement::{DesiredFacing, Motion, TURN_ANGLE, set_desired_facing};
use crate::math::Vec3;

impl<N> MovementController<N> {
    /// What `Commands::TurnEnd` (0x00746E10) does to a creature's controller before its shared end: `SetDesiredFacing`
    /// (0x00A638B0, CALL at 0x00746E49) of the zero vector, which only zeroes the desired facing (+0x8C..+0x94: the
    /// length test's first branch) and so drops the standing ask with it, then `SetState(0)` (0x00A63800, CALL at
    /// 0x00746E52): idle, with the speed, the drive and the move target zeroed where the state changes, and no stop
    /// clip left asked (as [`Self::drop_walk`]'s `SetState(0)`). Unlike `DropWalk` the path is not touched. Every
    /// turn's end runs it, whatever its status; the shared end's stop (`RequestStop` 0x00A63AC0) then finds the state 0
    /// and asks nothing.
    pub fn turn_end(&mut self) {
        self.desired_facing = Vec3::ZERO;
        self.turning = None;
        self.set_state(Motion::Idle);
        self.stop_pending = false;
    }

    /// Its facing, the engine's bearing in degrees (-180 to 180, 0 along +y, counter-clockwise): `Vector3::ToAngle`
    /// (0x004EE570) of its orientation, as the model's turn takes it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }

    /// One call of `MovementController::SetDesiredFacing` (0x00A638B0) with `direction`, as a script's facing apply
    /// makes it (0x00655170, for an active creature): the desired facing (+0x90) is written whatever the state, cleared
    /// for a direction of no length; off the facing by more than [`TURN_ANGLE`], a controller standing idle (state 0)
    /// and free (not drawn, or no root-motion clip held) goes to the standing turn (`SetState(4)`, 0x00A6398D), and its
    /// clip's angle and side are answered. In any other state nothing more is done: a walk's follower writes its own
    /// desired facing over it at its next step (`FollowPath` 0x00A64350), a stop turns on toward it
    /// (`TurnTowardMovement` 0x00A63B20 reads +0x90 in state 3) and asks it again at its end (0x00A64591), a standing
    /// turn under way goes on to it. The call is made once: an idle controller held by a root-motion clip keeps the
    /// desired facing and never turns to it.
    pub fn set_desired_facing_once(
        &mut self,
        direction: Vec3,
        drawn: bool,
        root_clip_held: bool,
    ) -> Option<StandingTurn> {
        let set = self.record_desired_facing(direction, drawn, root_clip_held);
        match set {
            DesiredFacing::Turn(desired) => Some(self.enter_standing_turn(desired)),
            DesiredFacing::Held(_) | DesiredFacing::Faced(_) | DesiredFacing::Cleared => None,
        }
    }

    /// The standing ask ([`Self::turning`]) put to `SetDesiredFacing` (0x00A638B0, [`set_desired_facing`]) while the
    /// controller stands idle: the desired facing (+0x8C) written whatever comes of it; off by more than [`TURN_ANGLE`]
    /// with the controller free (not drawn, or no root-motion clip held) the standing turn begins (`SetState(4)`) and
    /// its clip's angle and side are answered, as `EnterTurnInPlace` (0x00A6AFF0) reads them from the anim input
    /// (`PushAnimInput` 0x00A63520: the desired facing at +0x20, the facing at +0x30): `Vector3::AngleBetween`
    /// (0x004D4C90) and the turn bit of `ComputeMoveFlags` (0x00A6A0B0). Held for a busy controller; dropped where
    /// faced or cleared.
    pub fn ask_turn(&mut self, drawn: bool, root_clip_held: bool) -> Option<StandingTurn> {
        let asked = self.turning?;
        let set = self.record_desired_facing(asked, drawn, root_clip_held);
        match set {
            DesiredFacing::Turn(desired) => Some(self.enter_standing_turn(desired)),
            DesiredFacing::Held(_) => None,
            DesiredFacing::Faced(_) | DesiredFacing::Cleared => {
                self.turning = None;
                None
            }
        }
    }

    fn record_desired_facing(&mut self, direction: Vec3, drawn: bool, root_clip_held: bool) -> DesiredFacing {
        let set = set_desired_facing(
            direction,
            self.orientation,
            self.motion == Motion::Idle,
            drawn,
            root_clip_held,
        );
        self.desired_facing = set.desired();
        set
    }

    fn enter_standing_turn(&mut self, desired: Vec3) -> StandingTurn {
        self.set_state(Motion::Turning);
        StandingTurn {
            degrees: self.orientation.angle_between(desired),
            left: turns_left(self.orientation, desired),
        }
    }

    /// The way `TurnTowardMovement` (0x00A63B20) turns the orientation this frame: none while idle (state 0,
    /// 0x00A63B9C), nor toward nothing; with a move target `aim`, `DirectionToTarget` (0x00A63770) of its strike point,
    /// in place of the desired facing (0x00A63B55); else the desired facing (+0x8C).
    pub fn turn_target(&self, aim: Option<Vec3>) -> Option<Vec3> {
        if self.motion == Motion::Idle {
            return None;
        }
        aim.or_else(|| (self.desired_facing != Vec3::ZERO).then_some(self.desired_facing))
    }

    /// The facing the frame's turn leaves (`TurnTowardMovement` 0x00A63B20 on the frame's orientation, +0x10 of the
    /// `MoveUpdateFrame`), where `MovementController::Update` (0x00A644E0) turns: in states 3 and 4 at once; in states
    /// 1 and 2 at the end of `StepPosition` (0x00A63D50) for a driven controller (+0xF4) or of `FollowPath`
    /// (0x00A64350, called only for a path with points, `GetPathPointCount`); none in state 0. Toward
    /// [`Self::turn_target`] of `aim` by the fast turn for the frame's `ms`.
    ///
    /// The turn goes to the frame, not to [`Self::orientation`]: the controller's own facing (+0xA0) is the copy the
    /// update made at its head, which the anim input carries for the rest of the update (`PushAnimInput` 0x00A63520)
    /// and `SetDesiredFacing` (0x00A638B0) compares with. The creature takes the frame's facing after the update
    /// (`SetOrientation` 0x00694CE0 at 0x006BBA45, or the root motion's `AddRotation` at 0x006BBB2A while a clip is
    /// held).
    pub fn frame_turn(&self, aim: Option<Vec3>, ms: i32) -> Option<Vec3> {
        let turns = match self.motion {
            Motion::Idle => false,
            Motion::Stopping | Motion::Turning => true,
            Motion::Moving => self.driven || !self.path.is_empty(),
        };
        let toward = self.turn_target(aim).filter(|_| turns)?;
        Some(fast_turn(self.orientation, toward, ms))
    }

    /// The standing turn's end (`MovementController::Update` 0x00A644E0, state 4, 0x00A645B3..0x00A645FD): with the
    /// desired facing zero (`IsZeroXYZ` 0x0062EA50) or faced within [`TURN_ANGLE`] (`Vector3::AngleBetween` 0x004D4C90
    /// of the frame's orientation, `facing`, the one this frame's turn left ([`Self::frame_turn`]), and +0x8C under the
    /// double at 0x00B596E0; a NaN angle goes on turning, the `JP` at 0x00A645DE), and the controller free,
    /// `SetState(0)`; the ask is answered and dropped. Free is the same test `SetDesiredFacing` makes: the byte +0x74
    /// clear (`drawn`, 0x00A645E0), or no root-motion clip held (the anim controller's +0x10 null or its +0xC0 zero,
    /// 0x00A645E6..0x00A645F7: `root_clip_held`). A creature not drawn ends its turn once faced, a clip held or not.
    pub fn end_turn_when_faced(&mut self, drawn: bool, root_clip_held: bool, facing: Vec3) {
        if self.motion == Motion::Turning
            && (!drawn || !root_clip_held)
            && (self.desired_facing == Vec3::ZERO || facing.angle_between(self.desired_facing) < TURN_ANGLE)
        {
            self.set_state(Motion::Idle);
            self.turning = None;
        }
    }

    /// Store the requested way and run one `MovementController::Update` (0x00A644E0) on a
    /// copy of the creature's frame, and sets the creature's orientation from it, when the byte at the movement
    /// controller's +0x74 is clear (`CMP byte ptr [EDI+0x74], 0` at 0x007A534A). That is the creature's +0xAA4 (the
    /// controller sits at creature +0xA30), the byte `CCCreature::SetVisible` stores its argument in (0x006AA8E2); the
    /// move update tests it too (0x007A94EC). A creature drawn has its controller stepped by its own update alone (the
    /// anim controller's, the app's walk); one not drawn gets this step too, in the command's step. After
    /// `SetDesiredFacing` (0x00A638B0: state 4 from idle, the angle over [`TURN_ANGLE`]) the update's state 4 turns by
    /// `TurnTowardMovement` ([`fast_turn`]) toward `toward`, the way asked, for the creature's update milliseconds (the
    /// frame's +0x30, `ObjectTimer` +8, whole). Only the orientation is written back: the step's place is dropped, as
    /// the exe's is. A creature moving (states 1, 2) or stopping (3) is turned toward its way by its own update, not
    /// toward the facing asked.
    pub fn turn_toward_update(&mut self, drawn: bool, toward: Vec3, ms: i32) {
        self.turning = Some(toward);
        if drawn || !matches!(self.motion, Motion::Idle | Motion::Turning) {
            return;
        }
        self.orientation = fast_turn(self.orientation, toward, ms);
    }
}

/// A standing turn begun (state 4): the angle in degrees and the side its clip is chosen by (`EnterTurnInPlace`
/// 0x00A6AFF0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandingTurn {
    pub degrees: f32,
    pub left: bool,
}
