//! A creature that is not drawn is moved by its movement controller, one step at a time.
//!
//! A creature walks, turns and comes to a stop by its movement controller, which moves it a little each time it is
//! updated: along its path or the way it is driven, at a speed that eases toward its walk or its run, turning to face
//! its way. A creature the player can see has that update every frame, with its start, stop and turn clips. One the
//! player cannot see (hidden, in a room not shown, past the distance the scene shows) has no clips to play and no
//! capsule in the scene, yet it must still get where its commands send it: its own command steps update its
//! controller, on the creature's own clock, and put it where the controller says. That update is this file.
//!
//! What it holds: nothing of its own. The state is the controller's ([`MovementController`]); an update is handed the
//! creature's [`UndrawnFrame`] and writes the creature's new place into it.
//!
//! What happens, in order ([`MovementController::update_undrawn`]): the controller's one update
//! ([`MovementController::update`], [`super::frame_update`]) with no movement animation:
//! 1. a controller given a way and not yet moving sets off;
//! 2. the frame's step, the one a drawn creature takes too ([`MovementController::step_frame`]): nothing for a
//!    controller with no state, which says so; else the speed, one step along the path or the driven direction, the
//!    stop at the path's end, the turn toward the way, the move target or the facing asked;
//! 3. the creature takes the frame's facing;
//! 4. the ends: with no clip to wait for, a stop is over in the update that began it, and a standing turn once the
//!    creature faces the way asked.
//!
//! The creature is put at the frame's place only where the controller had a state to step.
//!
//! In the exe: `MovementController::Update` 0x00A644E0 for a controller whose drawn byte (+0x74) is clear: no anim
//! controller is updated between the step and the ends. Its callers for such a creature are the command steps:
//! `CSSubActionHandler::MoveUpdate` 0x007A9130 (the call at 0x007A950A, [`crate::game::carry_out`]'s move) and
//! `TurnToward` 0x007A51F0 (0x007A53D6, [`MovementController::turn_toward_update`]).
//!
//! Not here: the capsule a drawn creature is moved by after its update (`UpdateController` 0x006B6880, the app's walk
//! system, crates/paragon/src/movement/walk/walk_system.rs).

use crate::ai::movement::frame_step::Frame;
use crate::ai::movement::movement_controller::MovementController;
use crate::math::Vec3;

/// The creature this update moves is not drawn (the controller's byte +0x74 clear): no anim controller is asked.
const NOT_DRAWN: bool = false;

/// What a creature's command step hands its movement controller for one update (the exe's `MoveUpdateFrame`, as
/// `MoveUpdate` 0x007A9130 fills it at 0x007A9499): the creature's own timer step and its place. The record's ground
/// normal is left as its constructor made it, zero (0x0069F750), so the slope is asked of no ground.
pub struct UndrawnFrame<'a> {
    /// The creature's own timer step, whole milliseconds (the record's +0x30, from `ObjectTimer` +8).
    pub ms: i32,
    /// Where the creature is; the update writes where it goes.
    pub position: Vec3,
    /// The speed the creature is to go at now (`GetSpeed` 0x00A63120): its table speed for its gait, the follow's
    /// catch-up added, times its movement-rate effects.
    pub pace: f32,
    /// Whether the movement controller's combat-speed flag (+0xF9, `SetCombatSpeed` 0x00A631D0) is set: a run is
    /// slowed uphill only with it clear (`SlopeFactor` 0x00A63450).
    pub in_combat: bool,
    /// `DirectionToTarget` (0x00A63770) from a place, where the controller has a move target: the way to the
    /// target's strike point.
    pub aim: &'a dyn Fn(Vec3) -> Option<Vec3>,
}

impl<N> MovementController<N> {
    /// One update of the controller of a creature that is not drawn (`MovementController::Update` 0x00A644E0 with
    /// the byte +0x74 clear). Whether the controller had a state to update: the answer the caller places the
    /// creature by.
    ///
    /// A way given and not yet set off sets off first: the exe's move update sets the moving state itself before it
    /// makes the frame (`SetMoving`, 0x007A93D0), where ours leaves it to whichever update steps the controller.
    pub fn update_undrawn(&mut self, undrawn: &mut UndrawnFrame<'_>) -> bool {
        let mut frame = Frame {
            ms: undrawn.ms,
            position: undrawn.position,
            orientation: self.orientation,
            ground_normal: Vec3::ZERO,
            pace: undrawn.pace,
            in_combat: undrawn.in_combat,
            drawn: NOT_DRAWN,
            aim: undrawn.aim,
        };
        let updated = self.update(&mut frame, None);
        if updated.stepped {
            undrawn.position = frame.position;
        }
        updated.stepped
    }
}
