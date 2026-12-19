//! The engine's script functions (dev/plan.md, workstream 3), by their numbers in script.ldf. A call hands its handler
//! the command's number and the instruction's argument count and checks neither
//! (`CVirtualMachineCommands::ExecuteCommand` 0x0064DD60): a handler pops what its own code pops, and one with an
//! optional last argument pops it under its own test of the count.

use crate::game::Game;
use crate::scripting::events::EventData;

mod combat;
mod creature_commands;
mod dispatch;
pub(crate) mod effects;
mod event_delivery;
mod float_format;
pub(crate) mod gui;
pub(crate) mod items;
mod local_variables;
mod machine;
pub mod names;
mod object_properties;
pub(crate) mod party;
pub(crate) mod table;
pub(crate) mod tactics;
pub(crate) mod world;

pub use dispatch::is_here;
use event_delivery::EVENT;
use float_format::float_to_string;
#[cfg(test)]
pub(crate) use object_properties::{OBJECT_PROPERTY_GETTERS, OBJECT_PROPERTY_SETTERS};

#[cfg(test)]
mod tests;

/// `bNoPermDeath` of the script's `CreateObject` when none is wanted: its handler (0x00669550) keeps only a non-zero
/// one.
pub const NO_PERM_DEATH_CLEAR: i32 = 0;

/// The script functions for one script run on behalf of the machine's caller (`OBJECT_SELF`): the [`Game`] it runs in,
/// and what belongs to the call alone, the event it handles. The runner makes one ([`crate::scripting::delivery`]).
///
/// [`Game`]: crate::game::Game
pub struct Functions<'a> {
    /// The world, the tables, the scripts and the print log ([`crate::game`]).
    pub game: Game<'a>,
    /// The event the script is handling (`GetCurrentEvent`).
    pub event: Option<EventData>,
}

impl<'a> Functions<'a> {
    /// The script functions over `game`, handling no event yet.
    pub fn new(game: Game<'a>) -> Self {
        Self { game, event: None }
    }
}

/// AddCommand's behaviour when the call carries none: the handler's local starts at -1 (0x0066E165 path).
pub(crate) const BEHAVIOUR_UNSET: i32 = -1;

/// A script named as the scripts name one (HandleEvent's resource, SetEventScript's, a plot's
/// script), without its extension: ".ncs", or ".nss", as sp_module_item_acq's
/// RESOURCE_SCRIPT_PRE_ITEM_ACQUIRED (R"preev_item_acquired.nss") names the prelude's handler for
/// the darkspawn blood and the treaties (sf-creatures, #18). Only the commands that cut a name themselves cut it
/// (HandleEvent, SetEventScript): the VM's own loader does not. RunScript 0x00A31E70 hands the name to LoadScript
/// 0x00A2DC10, which formats L"%ls%ls" of the name and ".ncs" and asks `Resources::Find` (0x004D5BA0) for that,
/// stripping nothing, so "x.ncs" is asked as "x.ncs.ncs" and misses (DAOLib dev/FILES.md, "A name asked of
/// `Resources::Find`"; #46, #44).
pub(crate) fn script_stem(name: &str) -> &str {
    if name
        .as_bytes()
        .last_chunk::<4>()
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".ncs") || suffix.eq_ignore_ascii_case(b".nss"))
    {
        &name[..name.len() - 4]
    } else {
        name
    }
}

/// GetTeam's default object type number, the creature's (0x0066E5D6 keeps 6): floor(log2(mask)) + 1 of
/// OBJECT_TYPE_CREATURE.
pub(crate) const GET_TEAM_DEFAULT_TYPE: i32 = 6;

/// The argument count from which its handler 0x00665B20 pops the script name (`00665bbd CMP argc,5 / JL`, 5).
pub(crate) const PLOT_ACTION_COOLDOWN_SCRIPT_ARGS: u8 = 5;

/// The argument count from which `ScriptCommand::SHOWSTARTMENU` 0x0066A5A0 pops bShowCredits (`0066a5cf CMP argc,0 /
/// 0066a5dc JLE`: more than 0, so 1).
pub(crate) const SHOW_START_MENU_CREDITS_ARGS: u8 = 1;

/// A table of local variables written into without allocating a key.
pub(crate) trait VarTable<T> {
    /// A local variable set as the backends' setters do (`FindOrCreateVariable` 0x00703BF0 with create 0): the name's
    /// record must already be there, made by the object's template, area or campaign file, or a load; a name the table
    /// lacks is left alone. A variable of the five saved types goes in as a setter's store (the changed byte set,
    /// [`crate::world::state::script_variables::Vars`]); an event, effect or command variable is not saved.
    fn set_existing(&mut self, name: &str, value: T);
}
