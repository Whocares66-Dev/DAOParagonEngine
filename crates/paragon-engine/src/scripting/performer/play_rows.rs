//! Rows of the animation table played: asked, started, replayed, the idle's plays and twitches, the statues.

mod idle_twitch;
mod playback;
mod requests;
mod saved;
mod statues;
#[cfg(test)]
mod tests;

use bevy::prelude::*;

pub(in crate::scripting) use idle_twitch::idle_twitch;
pub(in crate::scripting) use playback::play_rows;
pub(crate) use playback::{Shown, show_played};
pub(in crate::scripting) use requests::animation_requests;
pub use saved::{LoopingRows, StartRow};
pub(in crate::scripting) use saved::{give_kept_rows, saved_animations, start_rows};
pub(crate) use saved::{keep_drawn_rows, start_drawn_bodies};
pub(in crate::scripting) use statues::{freeze_statues, statues};

/// The row a creature restored from a save was saved looping (SavegameObjectLoopingAnimation,
/// `CCObject::LoadFromStruct` 0x00698ED0): played by [`saved_animations`] when its performer is there.
#[derive(Component, Clone, Copy, Debug)]
pub struct SavedAnimation(pub i32);

/// A creature made a statue (`CCCreature::SetIsStatue` 0x0069F4A0): its clips stand paused at speed 0 until it is made
/// a creature again.
#[derive(Component, Clone, Copy, Debug)]
pub struct Statue;
