//! Plots: the game's story state. A plot is a record of a `.plo` file (plot.rs); the party's plot manager (manager.rs) holds
//! every plot and the party's stored flags of it; a flag is read and set through one door (flags.rs), and a flag set TRUE
//! tells the journal, the codex, the tutorials and the map what changed (told.rs); the journal (journal.rs) keeps what the
//! player has been told; a new game, a load and a save go through saves.rs.
//!
//! What happens, in order: the host gives the plot files once, when the world is made, and every plot is entered with its
//! file's flags; while the game runs, the scripts, the conversations and the job board read and set flags, a set possibly
//! filing, updating or completing a quest, unlocking a codex article or queuing a tutorial page; a save writes every plot's
//! flags and the journal, and a load puts them back and replays the journal through its own rules.
//!
//! What a script, a player or a save can observe of all this is asked by contract_tests.rs.

pub mod flags;
pub mod journal;
pub mod manager;
pub mod plot;
pub mod saves;
pub mod told;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod tests;
