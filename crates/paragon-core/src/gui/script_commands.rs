//! The script functions of the interface, by their numbers in script.ldf.

mod achievements;
mod atmosphere;
mod audio;
mod dispatch;
mod hints;
mod training;

pub use atmosphere::{CLOUD_COLOUR, CLOUD_COLOUR_FLOATS, FOG_COLOUR, SUN_COLOUR, SUN_COLOUR_FLOATS};
pub use hints::{STRREF_HASH, set_death_hint, set_load_hint};

pub(crate) use achievements::{
    FIRST_ACHIEVEMENT_TARGET, achievement_id, achievement_target, largest_achievement_id, unlock_achievement_by_index,
};
pub(crate) use atmosphere::set_atmosphere;
pub(crate) use audio::{in_players_area, play_or_stop_music};
pub(crate) use dispatch::{GUIS, NOTHING_YET};
pub(crate) use training::set_training_mode;

/// The achievements table (`achievements.gda`, table 268, 0x10C): `InitializeOfflineAchievements` 0x00486B80 finds it
/// by the `PUSH 0x10c` at 0x00486BC5.
#[cfg(test)]
pub(crate) use crate::tables::achievements::ID as ACHIEVEMENTS;

/// The most achievements the initialiser takes from the table, the exe's own limit and no cell of the table (`CMP EDI,
/// 0x190` at 0x00486BE8; a longer table's count is set to it at 0x00486C8C).
pub(super) const MAX_ACHIEVEMENTS: i32 = 400;
/// The target of a record whose row's `UnlockedAt` is below 0 (the dword stored at 0x0048749B).
pub(super) const NO_ACHIEVEMENT_TARGET: i32 = -1;

#[cfg(test)]
mod tests;
