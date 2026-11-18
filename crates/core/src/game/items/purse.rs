//! `Money`: whose purse a creature's money is.

use crate::game::party::membership::is_creature;
use crate::scripting::commands::Functions;

impl Functions<'_> {
    /// Whose money a creature's is: the party's purse (`Inventory`+0x28 of the party object) for a member
    /// of the party pool, else its own; none for anything not a creature.
    pub(crate) fn purse(&self, o: u32) -> Option<u32> {
        is_creature(self.game.world, o).then(|| self.game.world.pack_of(o))
    }
}
