//! The script commands' handlers of an object's own states (its group, team, combat state, rank, plot and immortal
//! flags, AI level, gender and race), each a slot of the exe's `CVirtualMachineCommands` table.

mod behavior;
mod creature;
mod standing;

#[cfg(test)]
mod tests;
