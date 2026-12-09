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
pub(in crate::scripting) use playback::{RowRules, play_rows};
pub(in crate::scripting) use requests::animation_requests;
pub(crate) use saved::keep_drawn_rows;
pub use saved::{LoopingRows, StartRow};
pub(in crate::scripting) use saved::{give_kept_rows, saved_animations, start_rows};
pub(in crate::scripting) use statues::{freeze_statues, statues};

/// The row a creature restored from a save was saved looping (SavegameObjectLoopingAnimation,
/// `CCObject::LoadFromStruct` 0x00698ED0): played by [`saved_animations`] when its performer is there.
#[derive(Component, Clone, Copy, Debug)]
pub struct SavedAnimation(pub i32);

/// A creature made a statue (`CCCreature::SetIsStatue` 0x0069F4A0): its clips stand paused at speed 0 until it is made
/// a creature again.
#[derive(Component, Clone, Copy, Debug)]
pub struct Statue;

/// A row of the animation tables played on a creature outside its commands, through its slot 44 (0x006AA7E0, then
/// 0x0069B3D0) as a conversation's line with no cut asks it: ShowLine (0x0068E250, at 0x0068E973) plays the line's
/// ConversationLineAnimation at speed 1.0 with the blend code -2.0, a fade over a fifth of the clip's length, and the
/// reply taken after a line marked RevertAnim (0x0068D8F0, at 0x0068D98C) plays row 1, the pause, the same way
/// (lib-agent-2, DAOLib dev/ANIMATION.md, "Conversation gestures on a line with no cut"). No command is queued: nothing
/// ends it but the next clip. The same clip again does nothing.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRow {
    pub object: u32,
    pub row: i32,
}

/// A row played with the blend code -1.0, the weight jumping to the clip at once (`CCCreature::Play` with blend -1.0,
/// DAOLib dev/ANIMATION.md, "The blend"): the pause `BeginConversation` (0x006913E0) gives its owner. Otherwise as
/// [`PlayRow`].
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRowNow {
    pub object: u32,
    pub row: i32,
}

/// The current animation played again after `SetCombatTrees` (0x006A7F30 at 0x006A8301: `Play(anim, 1.0, 2.5, 1)`): as
/// [`PlayRow`] with the blend rate [`paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND`] in place of the
/// fifth-of-the-clip code.
#[derive(Message, Clone, Copy, Debug)]
pub struct ReplayRow {
    pub object: u32,
    pub row: i32,
}
