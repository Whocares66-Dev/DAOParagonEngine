//! Saved games: the original's loaded and written, Paragon's own captured, and the saving mode.

pub(crate) mod capture;
#[cfg(test)]
mod roundtrip;
pub(crate) mod savecommand;
pub(crate) mod savegame;
pub(crate) mod savewrite;
pub(crate) mod saving;
