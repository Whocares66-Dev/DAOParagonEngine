//! `PartyTactics`' `Enabled` switch of a follower, as the party's commands ask it.

use crate::game::party::membership::in_pool;
use crate::game::party::membership::is_creature;
use crate::world::World;

/// The party AI switch of a follower (`IsPartyAIEnabled`, the tactics' `Enabled`, +0x5C): the
/// tactics screen's AI button sets it, the host's here. Only followers have tactics (a
/// follower-map entry's): one outside the pool has none and answers false.
pub fn party_ai(world: &World, o: u32) -> bool {
    is_creature(world, o) && in_pool(world, o) && world.get(o).is_some_and(|c| !c.creature.party_ai_off)
}

/// Switches a follower's party AI (the tactics screen's AI button).
pub fn set_party_ai(world: &mut World, o: u32, on: bool) {
    if let Some(c) = world.get_mut(o) {
        c.creature.party_ai_off = !on;
    }
}
