//! Saved games: the original's loaded and written, Paragon's own captured, and the saving mode.

pub mod capture;
pub mod profile;
#[cfg(test)]
mod roundtrip;
pub mod savecommand;
pub mod savegame;
pub mod savewrite;
pub mod saving;
#[cfg(test)]
mod test_support;
