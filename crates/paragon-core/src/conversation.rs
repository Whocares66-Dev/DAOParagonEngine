//! Conversations: a `.dlg` tree walked on behalf of its owner, NPC lines and the player's replies alternating, each
//! guarded by a condition and followed by an action.
//!
//! The area plays a conversation one of two ways. A dialogue takes over the game (game mode 4): one line on screen with
//! its voice, a camera on the speaker or the line's own cut, the replies, the participants held still. A bark runs
//! beside the game: floating text and voice over the speaker, no replies, the walk going on by itself. The same
//! conversation object serves both, and a dialogue becomes a bark the moment it reaches a line marked ambient.
//!
//! The flow, as the exe has it:
//! 1. a script asks ([`asking`], `CCObject::BeginConversation` 0x006976B0): the request for mode 4 is filed, nothing
//!    runs;
//! 2. the game mode controller takes it (its take asks [`dialogue_mode::DialogueMode::accept`]): the start line is
//!    probed, the mode entered and the start line played, or the conversation refused, or played as a bark;
//! 3. the walk ([`walk::Conversation`]): each line played, shown or passed over, its replies offered when its time is
//!    up, a reply taken and the next line played;
//! 4. barks ([`ambient::AmbientDialogs`]): their own walk, a line at a time, while the game goes on;
//! 5. the end ([`walk::Conversation::end`]): the end action, the participants given back.
//!
//! The mechanisms, a file each: [`file`](mod@file) (the `.dlg` as read), [`asking`], [`tags`] (who a tag names),
//! [`line_rules`] (a line's condition, action and switches), [`walk`], [`dialogue_mode`], [`ambient`], [`participants`]
//! (the participant list and the binding of objects into a line's cut), [`scene_objects`] (an object given back by a
//! scene), [`voice`] (a line's voice name), [`text`] (a line's text as drawn), [`globals`] (the two values a line's
//! scripts read), [`dialog_participant`] (who counts as in conversation), [`state`] (what the world keeps of them, one
//! resource). The cutscene a line plays is [`cutscene`]'s.
//!
//! The area does not own what a line's cut shows, how a voice or a gesture is played, or what a plot flag means: it
//! asks the scripts and plots through [`Scripts`], the install's files and talk tables through [`Files`], and tells the
//! host what to play.

pub mod ambient;
pub mod asking;
pub mod cutscene;
pub mod dialog_participant;
pub mod dialogue_mode;
pub mod file;
pub mod globals;
pub mod keep_out;
pub mod line_rules;
pub mod participants;
pub mod scene_objects;
pub mod state;
pub mod tags;
pub mod text;
pub mod voice;
pub mod walk;

#[cfg(test)]
mod contract_tests;

use crate::world::World;
use std::sync::Arc;

/// What a line's scripts and plots do: the script machine and the plots (the plot's own script called), the install's
/// or a test's.
pub trait Scripts {
    /// A script run at once for `owner` (OBJECT_SELF): the int it returns, if it returns one; an error where RunScript
    /// (0x00A31E70) answers 0 (no such script, the run aborted).
    fn run(&mut self, world: &mut World, name: &str, owner: u32) -> Result<Option<i32>, String>;
    /// Conditions and actions use the same plot rules as script commands, with the plot script enabled.
    fn plot_flag(&mut self, world: &mut World, plot: &str, flag: i32, owner: u32) -> bool {
        let mut result = false;
        self.with_game(world, &mut |game| {
            result = crate::world::plots::flags::plot_flag(game, plot, flag, owner, true);
        });
        result
    }
    fn set_plot_flag(&mut self, world: &mut World, plot: &str, flag: i32, value: bool, owner: u32) {
        self.with_game(world, &mut |game| {
            crate::world::plots::flags::set_plot_flag(game, plot, flag, value, owner, true);
        });
    }
    /// A participant's release (`Conversation::ReleaseParticipant` 0x007F0790 to `ReleaseObjectFromScene` 0x007F2800),
    /// made inside the call that lets it go: [`scene_objects::release_look_at`] with the install's data and scripts.
    fn release_look_at(&mut self, world: &mut World, creature: u32) -> Option<scene_objects::ReleaseShown>;
    /// Scene binding uses the world's installed script machine. Test hosts can observe the event inside the bind.
    fn deliver_now(&mut self, world: &mut World, receiver: u32, event: crate::scripting::events::EventData) {
        world.deliver_now(receiver, event, None);
    }
    /// `rule` run inside the call over a game of `world` with the install's tables and scripts, as
    /// [`Self::release_look_at`] is: what a line's switch, a cut's bind, a conversation's begin and its abort do to an
    /// object's effects (`CCObject::SetActive` 0x00698CD0, `SetVisible` 0x0069A950, `ResumeEffects` 0x006978F0) reads
    /// the tables. A host with no install (a test's) runs it over the world alone, with no tables or scripts.
    fn with_game(&mut self, world: &mut World, rule: &mut dyn FnMut(&mut crate::game::Game<'_>)) {
        rule(&mut crate::game::Game::bare(world));
    }
}

/// What the area reads from the install: a conversation's file by name (`Conversation::Open` 0x007EF310: none for no
/// name, no resource, or no conversation header), and whether a string of the talk tables is empty.
pub trait Files {
    fn open(&self, name: &str) -> Option<Arc<file::ConversationFile>>;
    fn text_empty(&self, strref: u32) -> bool;

    /// Whether a line's text shows nothing: no strref (-1), or an empty string of the talk tables.
    fn shows_no_text(&self, strref: u32) -> bool {
        strref == u32::MAX || self.text_empty(strref)
    }

    /// Whether a conversation line shows nothing: neither a non-empty embedded string nor a non-empty talk-table entry.
    fn line_shows_no_text(&self, line: &file::FileLine) -> bool {
        if line.inline_text.as_deref().is_some_and(|s| !s.is_empty()) {
            return false;
        }
        self.shows_no_text(line.text)
    }
}
