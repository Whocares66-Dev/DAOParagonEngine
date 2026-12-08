//! Player drive input and the controller state read by steering.

use super::MovementController;
use crate::ai::drive::{Apply, Mover};
use crate::ai::movement::Motion;
use crate::math::{Vec2, Vec3};

impl<N> MovementController<N> {
    /// The direction `MovementController::Update` (0x00A644E0) steps the creature along this frame: its desired
    /// direction while it is driven (the branch on +0xF4 calls `StepPosition`, not `FollowPath`), else none.
    pub fn driving(&self) -> Option<Vec2> {
        self.desired.filter(|_| self.driven)
    }

    /// `PlayerSteering::Reset` (0x00763830, from `CCParty::SetSelection` 0x00636A61 for the creature the selection
    /// leaves): a creature the keys drive is stopped ([`Self::stop_moving`]), as the keys let go. The camera-turn latch
    /// it also clears (+0x3C) is the steering's own.
    pub fn reset_steering(&mut self) {
        if self.driven {
            self.stop_moving();
        }
    }

    /// `PlayerSteering::StopMoving` (0x00763810), the keys let go: a controller whose state (+0xB20, the controller's
    /// +0xF0) is neither idle nor stopping (0x00763820, 0x00763825) is asked for state 3 (`SetState(3)` 0x00A63800,
    /// [`Self::set_state`]), a standing turn as a walk or a run; idle or already stopping, nothing changes. Unlike
    /// [`Self::stop_movement`] it calls nothing else: no `MovementPath::Clear` (the search's record stays), no stamp
    /// (`PlaceObstacle`), and the drive's flag (+0xF4) and the desired facing are left, the flag going with the state 0
    /// the stop ends in. The state is read as [`Self::mover`] reads +0xB20: a drive given and not yet stepped is the
    /// exe's state 1 or 2 (`SetMoving` sets it at once) and goes to 3 as they do, so the stop's end clears its drive
    /// flag; left idle, the flag would outlive the drive. Paragon's bookkeeping of state 3, as [`Self::stop_movement`]
    /// keeps it: the drive's direction and the waypoints are dropped, since the controller's update steps nothing in
    /// state 3 (0x00A644E0) and the walk system takes whatever way is left for a new move; the speed is 0 as that
    /// update makes it; and the stop clip is asked of the walk system (`stop_pending`) where no clip is held.
    pub fn stop_moving(&mut self) {
        if !matches!(self.mover(), Mover::Moving | Mover::Turning) {
            return; // JZ at 0x00763820 (state 0) and at 0x00763825 (state 3)
        }
        self.path.clear();
        self.next = 0;
        self.desired = None;
        self.stop_at_end();
        self.stop_pending = self.anim.held().is_none();
    }

    /// What the drive gives the movement controller (`SetDesiredDirection` 0x007A23C0, `SetMoving` 0x007A8E7E, +0xB24
    /// set at 0x007A8E77): its direction, the gait, and the creature driven. The path of a click or a script the keys
    /// cut is dropped (`StopMovement`, 0x006A9430). The desired facing (`SetDesiredFacing` 0x00A638B0) is the walk's
    /// own turn toward its way (walk.rs): INFERRED (#169), a standing creature's turn to the heading before it sets off
    /// is not the controller's.
    pub fn give_drive(&mut self, apply: &Apply) {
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

    /// The controller's state as the drive reads it (the creature's +0xB20): a drive given and not yet stepped (the
    /// walk system takes the controller to its first state next) counts as moving, as `SetMoving` makes it at once.
    pub fn mover(&self) -> Mover {
        match self.motion {
            Motion::Idle if self.is_walking() => Mover::Moving,
            Motion::Idle => Mover::Idle,
            Motion::Moving => Mover::Moving,
            Motion::Stopping => Mover::Stopping,
            Motion::Turning => Mover::Turning,
        }
    }

    /// `PlayerSteering::StopIfNoInput` (0x00763C90, from `GameModeExplore::OnPausedChanged` 0x0070B950, call at
    /// 0x0070B96F when the game goes on): a creature that is driven (+0xB24 is 1) with the steering's kept direction
    /// zero is stopped (`StopMoving` 0x00763810: [`Self::stop_moving`]). The direction is the one the last update kept,
    /// not the keys now: during a pause none ran.
    pub fn stop_if_no_input(&mut self, kept: Vec3) {
        if crate::ai::drive::steering::PlayerSteering::ends_drive(kept, self.driven) {
            self.stop_moving();
        }
    }
}
