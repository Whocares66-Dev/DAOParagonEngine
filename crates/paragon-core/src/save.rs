//! Saving and loading a game (the exe's Save subsystem): whether a save or a load may begin, the order the holders are
//! written and read in, and the marks that tell the holders "this is a save's load" and "a save is being written". The
//! area is a sequencer: it holds no game state of its own beyond those marks, and what each holder writes and reads is
//! the holder's (the module's, the areas', the party's, each object class's). The save's bytes are DAOLib's to read and
//! write; the host reads the file, writes it, and builds the world from it.
//!
//! - [`ask`]: the save proxy's answers to a save, a load and a resume (`SaveLoadProxy`).
//! - [`worker`]: a save written, from the loading mode taking it to the game handed back (`GameModeLoading::Worker`).
//! - [`game_load`]: a saved game's load in the exe's order of steps (`GameModeLoading::UpdateGameLoad`).
//! - [`marks`]: the loading state's words and the areas' built-from-the-tree words the holders read.
//! - [`story_so_far`]: the story so far the save holds, which the game appends to as it is played.

pub mod ask;
#[cfg(test)]
pub(crate) mod contract_tests;
pub mod game_load;
pub mod labels;
pub mod marks;
pub mod story_so_far;
pub mod worker;
