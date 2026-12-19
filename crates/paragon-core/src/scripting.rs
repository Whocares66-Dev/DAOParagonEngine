//! The script machine: a compiled script's instructions decoded and run on a stack of the game's values, the engine's
//! script functions it calls by number, the events that wake a script, and the add-ins' list scripts.

pub mod commands;
#[cfg(test)]
pub(crate) mod contract_tests;
pub mod decode;
pub mod delivery;
pub mod event_types;
pub mod events;
pub(crate) mod list_scripts;
pub mod machine;
pub mod strings;
pub mod trace;
pub mod value;
