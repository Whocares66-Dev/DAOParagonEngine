//! `Money`: whose purse a creature's money is.

use crate::game::party::membership::is_creature;
use crate::world::World;

/// Whose money a creature's is: the party's purse (`Inventory`+0x28 of the party object) for a member
/// of the party pool, else its own; none for anything not a creature.
pub(crate) fn purse(world: &World, o: u32) -> Option<u32> {
    is_creature(world, o).then(|| world.pack_of(o))
}
