//! The machine's own script commands (printing, conversions, local variables, events, maths, strings): the handlers' files, a family a file (the commands' table is scripting/commands/table.rs).

mod conversions;
mod events;
mod local_variables;
mod maths;
mod object_identity;
mod printing;
mod scripts;
mod strings;
#[cfg(test)]
pub(crate) mod tests_support;
