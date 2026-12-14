//! A party member's tactics: the rows "against this target, in this condition, do this" that the player edits on the
//! tactics screen and the AI scripts read in a fight.
//!
//! The scripts (`ai_main_h_2`) choose the row. During command completion the script getter skips ability
//! rows that fail the cast command's cost check. The engine stores the rows on the creature and handles
//! the screen, presets and saves. Only the script getters, the screen and the save read a row
//! (`PartyTactics::GetEntryAt` 0x007ADA40 has one caller, `EntryOf` 0x007ADCF0, whose callers are the script handlers).
//!
//! What happens, in order:
//! 1. A creature that joins the party's pool is given a new
//!    [`PartyTactics`](crate::ai::tactics::party_tactics::PartyTactics) (`CCCreature::EnsurePartyTactics` 0x006A9030
//!    from `CCParty::AddToPool`): the party AI on, four empty rows, three custom slots of four rows. One that leaves
//!    the pool loses it (`DestroyTactics` 0x006A3710). A load gives it back to a creature whose save has one.
//! 2. The scripts fill it ([`script commands`](crate::scripting::commands::tactics)): the slot count (a level-up grants slots), a row at a time, and the
//!    predefined presets, whose rows a script writes when the engine runs event 83 on the creature.
//! 3. The player edits it on the tactics screen ([`screen`]): the movie asks what it may offer ([`offers`]), writes a
//!    row's attributes straight into the creature's own rows, and sends the six messages (a preset loaded or saved, the
//!    preset marked changed, a row's command checked, the items refreshed, the behaviour set).
//! 4. A save writes it with the creature and a load reads it back ([`saved`]).
//!
//! The files: [`party_tactics`] the object, [`row`] one row, [`offers`] the rules of what a row may hold (one set,
//! which the script command and the screen both ask), [`screen`] the screen's side, [`script commands`](crate::scripting::commands::tactics) the scripts'
//! side, [`saved`] the save's record.

pub mod controlled;
pub mod offers;
pub mod party_tactics;
pub mod row;
pub mod saved;
pub mod screen;
#[cfg(test)]
mod script_command_tests;

#[cfg(test)]
mod contract_tests;
