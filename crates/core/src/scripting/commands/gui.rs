//! The interface's script commands: the handlers' files, a family a file (the commands' table is scripting/commands/table.rs).

mod achievements;
mod atmosphere;
mod creatures;
mod journal;
mod levelling;
mod maps;
mod messages;
mod quickslots;
mod saving;
mod scoreboard;
mod screens;
#[cfg(test)]
pub(crate) mod sound_tests_support;
mod sounds;
mod system;
#[cfg(test)]
pub(crate) mod tests_support;
mod training;
mod world_map;
#[cfg(test)]
pub(crate) mod worldmap_tests_support;
