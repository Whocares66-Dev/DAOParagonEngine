//! What a creature's body keeps for its commands between its updates: the creature's own fields its commands' steps
//! share (the blocked state `[creature+0xA40]`, the approach countdown +0xCEC of a walk). The app's performer holds
//! one; [`super::step_commands`] carries the commands out over it.

use crate::ai::in_way::Blocked;
use crate::ai::movement::movement_controller::MovementController;
use crate::game::approach::Approach;

/// What a creature's body keeps for its commands between its updates.
#[derive(Default)]
pub struct Carrying {
    /// The approach countdown (+0xCEC), armed by an approach's first run where its float 5 is above 0 (`ApproachMelee`
    /// 0x007AA6A8, `ApproachRanged` 0x007AA312), ticked by the creature's own update ([`Carrying::tick_approach`]) and
    /// read by `ApproachTimedOut` (0x007A2210) for COMMAND_FAILED_TIMEOUT (-10). An attack's and a use's approach keep
    /// theirs with their step (`crate::game::carry_out::SubActionList::tick_approach`).
    pub approach_timer: Option<Approach>,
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
    /// Whether it dropped one: the pause is to play.
    pub fn movement_tick<N>(&mut self, walker: &mut MovementController<N>, ms: i32) -> bool {
        if !(self.blocked.tick(ms) && walker.next < walker.path.len()) {
            return false;
        }
        // `CALL 0x006a2a20` at 0x006BB8E7: the walk dropped, no stop asked (state 0, not `RequestStop`'s 3) and no
        // stamp placed.
        walker.drop_walk();
        true
    }

    /// `CCCreature::TickApproachTimer` (0x006A2D10) by the update's `update_ms`: the countdown of a walk's approach
    /// under way.
    pub fn tick_approach(&mut self, update_ms: f32) {
        if let Some(timer) = self.approach_timer.as_mut() {
            timer.tick_in_update(update_ms);
        }
    }

    /// `ApproachTimedOut` (0x007A2210) of a walk's approach: its countdown armed and run out.
    pub(crate) fn approach_timed_out(&mut self) -> bool {
        self.approach_timer.as_mut().is_some_and(Approach::timed_out)
    }
}
