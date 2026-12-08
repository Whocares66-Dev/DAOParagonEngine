//! The machine's own script commands (printing, conversions, local variables, events, maths, strings): the handlers'
//! files, a family a file (the commands' table is scripting/commands/table.rs).

mod conversions;
mod events;
pub(in crate::scripting::commands) mod helpers;
mod local_variables;
mod maths;
mod object_identity;
mod printing;
mod scripts;
mod strings;
