//! The script commands on the world's objects and the game's state: the handlers' files, a family a file (the commands'
//! table is scripting/commands/table.rs).

mod activation;
mod area_transition;
mod areas_of_effect;
mod conversation;
mod creation;
mod creature_abilities;
#[cfg(test)]
pub(crate) mod creature_tests_support;
mod creature_values;
mod game_state;
mod groups;
mod identity;
mod locations;
mod nearest;
mod object_states;
mod party_members;
mod placeable_fields;
mod plot_flags;
mod plots;
mod position;
mod roaming;
mod search;
mod table_cells;
mod tables;
#[cfg(test)]
pub(crate) mod tests_support;
mod variables;
