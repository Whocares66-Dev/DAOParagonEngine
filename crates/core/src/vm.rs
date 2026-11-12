//! The script machine: a compiled script's instructions decoded and run on a stack of the game's values, the engine's
//! script functions it calls by number, the events that wake a script, and the add-ins' list scripts.

pub mod commands;
pub(crate) mod decode;
pub(crate) mod events;
pub(crate) mod functions;
pub(crate) mod list_scripts;
pub(crate) mod machine;
pub(crate) mod strings;
pub(crate) mod value;
