//! `MovementController`'s enabled byte. To go to `ai/movement/`.

use crate::world::WorldState;

impl WorldState {
    /// The creature's movement controller's byte +0x75 (`MovementController::IsMoving` 0x00A630E0 tests it first, 0x00A630E0):
    /// set but between a bind and its release ([`crate::world::WorldState::movement_off`]).
    pub fn movement_enabled(&self, id: u32) -> bool {
        !self.movement_off.contains(&id)
    }
}
