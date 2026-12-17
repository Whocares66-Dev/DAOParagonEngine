//! An approach's rules as plain data: the walk a command makes to where it is done from. An attack (sub-actions 4 and
//! 15, `Commands::AttackStep` 0x00742FD0) and the use of an ability (sub-actions 4, 14 and 15, 0x00743F50) run the same
//! move update (`CSSubActionHandler::MoveUpdate` 0x007A9130; DAOLib dev/TURN_BASED.md, "What ends an approach
//! otherwise"), so they share this one state: the command's timeout, the goal it walks to, a ranged approach's band, a
//! path search under way and the standing counter. Positions are `[x, y]` in the game's own space; the app (`paragon`,
//! scripting/approach.rs) reads its components, calls these, and walks the path.
//!
//! The approach sub-actions that call the move update are MoveToLocation (14, 0x007A99B0), ApproachRanged (15,
//! 0x007AA200) and ApproachMelee (4, 0x007AA560). A walk ends in one place only: after the controller's update each
//! frame, `WithinBand(position, vector 1, float 2, 0)` (0x007A964C), the flat distance at most float 2 + 0.05, and then
//! `StopMovement(true)` (0x006A9430) and the answer 1, whatever the path or the speed (0x007A9770). Vector 1 is the
//! goal SetApproachGoal 0x007A6CA0 chose, not the target; float 2 is set once, to `most - least` (floats 0 and 1 after
//! ClampRangeFloats 0x007A2270) at the first run of 14 and 15, to 0 at that of 4. A walk that ends outside the band
//! stands, and the standing counter fails it with -4 ([`crate::game::combat::melee_ring::Stall`]). The sub-actions do
//! not cut the path: they walk toward the goal and the band stops them.

use crate::world::World;

pub mod away_goal;
mod path;
mod state;
mod target;
mod use_spot;

#[cfg(test)]
mod approach_tests;
#[cfg(test)]
mod tests;

pub(crate) use path::{
    LOOK_AHEAD_BUDGET, decides_run_or_walk, goal_far_from_camera_focus, goal_moved, look_ahead_approach, search_limit,
};
pub(crate) use state::approach_timeout;
pub use state::{Approach, Band, TIMEOUT, clamp_range};
pub(crate) use target::asks_away_goal;
pub use target::target_gone;
pub use use_spot::in_melee_reach;
pub(crate) use use_spot::{USE_SPOT_RENEW_MS, use_arrived, use_spot_due, use_spot_moved};

/// The distance a goal must be past from the camera's focus, in metres (the double at 0x00B22B10, 29.0, compared at
/// 0x007C4BB2).
pub(crate) const FAR_FROM_FOCUS: f32 = 29.0;

/// Whether the approach's standing limit is the one second (`Stall::stood`'s `quick`): the combat data's first dword,
/// the combat state (`CCCreature::SetCombatState` 0x006AE0A0 stores it there), and the byte at +0xCFC both set, else
/// doubled (`0x007A9130`, `0x007A9812`-`0x007A9830`). The byte (`CCCreature::UpdateByte0xCFC` `0x006A42E0`, read whole)
/// is cleared; then, the creature's model object (0x006958D0) being non-null (else it stays clear), it is set when that
/// object's flag word has bit 0x20, or the `CAppearance` (`+0x7B0`) has apr_base row 14 (Wisp), or the selection ring's
/// effect has that bit (`crate::game::creature_throttle::flagged`). The byte also lets the creature skip the update
/// throttle (`0x006A5200`, [`crate::game::creature_throttle`]). The throttle takes the byte as the host makes it (the
/// model drawn this frame, creature/update_gate.rs) ([`crate::ai::ai_slice::SliceState::set_flagged`]).
///
/// This is the combat state's test alone: `CMP dword ptr [EAX],0` at 0x007A9397, the run speed's test (`MoveUpdate`'s
/// `SetMoving` argument, [`crate::game::performing::runs`]); the standing limit adds the byte ([`quick_stall`]), and
/// the steering tests of `GetMovementMode` and the creatures in the way are `IsInCombat` ([`is_in_combat`], the state
/// equal to 1).
pub fn fighting(world: &World, object: u32) -> bool {
    world.creature(object).is_some_and(|o| !o.combat.state().is_out())
}

/// The approach's standing limit's `quick` (`MoveUpdate` 0x007A9812-0x007A9830): the combat state non-zero
/// ([`fighting`]) and the creature's byte +0xCFC set (`CMP byte ptr [EDI+0xCFC],0` at 0x007A9822), which the host's
/// gate makes ([`crate::ai::ai_slice::SliceState::is_flagged`]).
pub(crate) fn quick_stall(world: &World, object: u32) -> bool {
    fighting(world, object) && world.slice().is_flagged(object)
}

/// Part of `CCCreature::IsInCombat` (0x006A2580, `[[creature+0xC60]] == 1`)
/// ([`crate::game::combat::combat_data::CombatState::is_in_combat`] of a creature by its id): the combat state equal to
/// 1, not merely set. What `GetMovementMode` (0x00745250) and the creatures-in-the-way tests (0x007A9130's walk part,
/// `IsInCombat` at 0x006A2580) ask.
pub fn is_in_combat(world: &World, object: u32) -> bool {
    world.creature(object).is_some_and(|o| o.combat.state().is_in_combat())
}
