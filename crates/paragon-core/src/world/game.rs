//! Host data and world state exposed to the game's script commands.

mod data;
mod templates;

pub use data::{Data, NO_TABLES, NoTables};
pub use templates::{ObjectTemplate, PlaceableTransition};

use crate::world::World;
use crate::world::state::object::ObjectType;

/// The tests' tables where only the personal spaces matter: every apr_base row's `PerSpace` a human's, 0.35, nothing
/// else.
#[cfg(test)]
pub(crate) const HUMAN_SPACES: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[(crate::TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, 0.35)],
    ..crate::test_support::Tables::NONE
};

/// Functions over `world` with [`HUMAN_SPACES`] for tables.
#[cfg(test)]
pub(crate) fn human_spaces(world: &mut crate::world::World) -> crate::scripting::commands::Functions<'_> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = &HUMAN_SPACES;
    f
}

/// The engine log's Script channel, the one `LogTrace` (0x006688A0) writes every entry on (`PUSH 0x14` at 0x006689B5,
/// the channel `ECLog::LogNoFlush` 0x004BFA20 reads at 0x004BFA21 of the log `EngineServices::GetLog` 0x004BFFD0
/// answers), whatever channel the script names.
pub const SCRIPT_LOG_CHANNEL: i32 = 0x14;

impl World {
    /// A creature's gore level as the scripts and a save are given it: a creature's gore (its appearance's +0x180), 0.0
    /// when the client's gore option (`interface.show_gore`) is off, and 0.0 for anything but a creature.
    pub fn gore_level(&self, object: u32) -> f32 {
        let shown = self.interface().show_gore;
        self.get(object)
            .filter(|o| o.kind == ObjectType::Creature)
            .and(self.model_state(object))
            .map_or(0.0, |m| if shown { m.gore } else { 0.0 })
    }
}

#[cfg(test)]
mod creature_tests;
#[cfg(test)]
mod data_tests;
#[cfg(test)]
mod interface_tests;
#[cfg(test)]
mod party_tests;
#[cfg(test)]
mod script_test_support;
#[cfg(test)]
mod text_tests;
