//! The blocked state a creature's movement and command steps share between updates.

use crate::ai::in_way::Blocked;
use crate::ai::movement::movement_controller::MovementController;

/// What a creature's body keeps for its commands between its updates.
#[derive(Clone, Copy, Default)]
pub struct Carrying {
    /// Its movement controller's blocked state, a creature in its way (`[creature+0xA40]`'s +0 and +4, 0x007A3A20):
    /// ticked each frame (0x006BB890, [`Carrying::movement_tick`]), read by its walks' move update
    /// ([`crate::ai::in_way`]).
    pub blocked: Blocked,
}

impl Carrying {
    /// The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, slot 0x160's, the living's) of `ms` whole
    /// milliseconds: its blocked state counted down ([`Blocked::tick`]). A wait for a creature in its way with time
    /// left drops a walk under way (0x006A2A20: the path's data zeroed, the movement state 0), the creature standing
    /// where it is; the walk keeps its goal for the search after (its vector 1, `crate::game::carry_out::Walk::goal`).
    /// Whether it dropped one. No clip is played: the dropped walk's state 0 puts the movement controller in its idle,
    /// whose pause is its own (`EnterIdle` 0x00A6ABF0).
    pub fn movement_tick<N>(&mut self, walker: &mut MovementController<N>, ms: i32) -> bool {
        if !(self.blocked.tick(ms) && walker.next < walker.path.len()) {
            return false;
        }
        // `CALL 0x006a2a20` at 0x006BB8E7: the walk dropped, no stop asked (state 0, not `RequestStop`'s 3) and no
        // stamp placed.
        walker.drop_walk();
        true
    }
}
