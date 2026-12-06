//! `CCCreature::IsPickable`.

use crate::game::party::membership::in_party;
use crate::world::World;

/// `CCCreature::IsPickable` (0x006BA810, the creature's slot 0x190): its interactive byte (+0x42C) with no stealth
/// (+0x7F0), or else the cached in-party byte (+0x4F8, [`in_party`]): a stealthed or non-interactive party member is
/// still pickable (the second test, 0x006BA822 to 0x006BA82F). The rule is [`crate::gui::floaty_stats::is_pickable`]'s;
/// this reads its inputs.
pub fn is_pickable(world: &World, o: u32) -> bool {
    if world.get(o).is_none() {
        return false;
    }
    let interactive = world.standing(o).is_some_and(crate::world::interact::interactive);
    let stealth = world.creature(o).is_some_and(|c| c.concealment.stealth_mode != 0);
    crate::gui::floaty_stats::is_pickable(interactive, stealth, in_party(world, o))
}
