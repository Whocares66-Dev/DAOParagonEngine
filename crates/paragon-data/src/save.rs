//! Save files, records, capture and restoration on the rules world.
pub mod area;
pub mod campaign;
pub mod capture;
pub mod catalog;
pub mod datetime;
#[cfg(test)]
mod follower_combat_tests;
pub mod map_notes;
pub mod profile;
#[cfg(test)]
mod roundtrip;
pub mod savecommand;
pub mod savegame;
pub mod savewrite;
#[cfg(test)]
mod test_support;
