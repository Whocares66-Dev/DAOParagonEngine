//! The game's rules (combat, items, effects, the party, commands and what carries them out), and what every rule is
//! given to work with: the [`Game`].
//!
//! # What it is for the game
//!
//! In the exe a rule reaches what it works on through globals set once at start: the script machine `g_pVirtualMachine`
//! 0x00C1D080 (built in `CClientExoApp::Initialize` 0x005DB7F0, which runs every object, area and module script), the
//! rules object `g_rules` 0x00C1D090 through which every 2DA is read (`GdaTables::LoadAnimNames` 0x005CB4F0 reads
//! through it), the talk table `g_tlkTable` 0x00C1D08C, and the app `g_clientExoApp` 0x00C327EC that holds the module,
//! the areas and the objects. No rule is handed any of them; none of them is ever absent while a rule runs. The tables
//! in particular are loaded before the first object exists, so no rule of the exe has a branch for "no tables".
//!
//! # Passing data to a rule
//!
//! [`Game`] borrows the world and tables for one call. [`Game::scripts`] is optional.
//! A rule that only reads a property can take the object or the world directly. Pass
//! the tables alongside it when the rule needs to look up a row. Pass a mutable
//! `Game` when the rule can run a script, including through immediate event delivery
//! (`AIMaster::DeliverNow` 0x0064AD80 and `CCObject::RunEventScript` 0x00698960).
//!
//! [`crate::scripting::commands::Functions`] holds the game and the event handled
//! by this script call. [`crate::scripting::delivery`] lends the world, tables and
//! script access to nested calls and appends their printed lines in execution order.
//! [`Game::note`] keeps engine diagnostics separate from [`Game::printed`].
//!
//! # Tests
//!
//! [`Game::bare`] uses [`NO_TABLES`] and has no scripts. [`crate::scripting::delivery::functions`]
//! starts with the same setup. A test can supply its own tables and scripts before
//! calling a handler. [`Data::has_install`] distinguishes a missing install from a
//! missing row in an installed table.

pub mod abilities;
pub mod approach;
pub mod carrier;
pub mod carry_out;
pub mod cast;
pub mod chanters;
pub mod combat;
pub mod commands;
pub mod crafting;
pub mod creature_throttle;
pub mod creature_update;
pub mod data_arrays;
pub mod effects;
pub mod end_shared;
pub mod items;
pub mod move_marker;
pub mod party;
pub mod performing;
pub mod store;
pub mod swing;
pub mod sync;
pub mod traps;

use crate::scripting::events::Scripts;
use crate::world::World;
use crate::world::game::Data;
pub use crate::world::game::{NO_TABLES, NoTables};

/// What the exe's globals hold, for one call into the game: the world, the tables, the scripts, and what the scripts
/// printed (the module's head says why each is here). The runner makes one ([`crate::scripting::delivery`]).
pub struct Game<'g> {
    /// The module, its areas and objects, the clock, the walk grids (`g_clientExoApp` 0x00C327EC's).
    pub world: &'g mut World,
    /// The game's data tables and the talk table (`g_rules` 0x00C1D090, `g_tlkTable` 0x00C1D08C).
    pub tables: &'g dyn Data,
    /// Where a script is found by its name (`g_pVirtualMachine` 0x00C1D080's loader).
    pub scripts: Option<&'g mut dyn Scripts>,
    /// What the scripts printed in this call, in order, for the host's log (PrintString 0x0064E0F0 writes nothing in
    /// the exe; the lines are Paragon's trace).
    printed: Vec<String>,
}

impl<'g> Game<'g> {
    /// A game over `world` with the supplied tables and scripts and an empty print log.
    pub(crate) fn new(world: &'g mut World, tables: &'g dyn Data, scripts: Option<&'g mut dyn Scripts>) -> Self {
        Self {
            world,
            tables,
            scripts,
            printed: Vec::new(),
        }
    }

    /// A game over a world without installed tables or scripts.
    pub fn bare(world: &'g mut World) -> Self {
        Self::new(world, &NO_TABLES, None)
    }

    /// A line printed, after those printed before it.
    pub fn print(&mut self, line: String) {
        self.printed.push(line);
    }

    /// What has been printed, in order.
    pub fn printed(&self) -> &[String] {
        &self.printed
    }

    /// What has been printed, taken: the log is empty after.
    pub fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.printed)
    }

    /// A line for the developer that no script printed (a run that failed, an event dropped past its depth, a refusal's
    /// reason): the game's diagnostic, kept by the world for the host's log apart from the print log
    /// ([`World::take_notes`]).
    pub fn note(&mut self, line: String) {
        self.world.add_note(line);
    }

    /// Lines printed elsewhere (a nested run's, a dispatch's), after those printed here: the runner's alone.
    pub(crate) fn append_printed(&mut self, mut lines: Vec<String>) {
        self.printed.append(&mut lines);
    }
}
