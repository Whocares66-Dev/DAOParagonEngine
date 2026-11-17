//! The conversations' files and talk tables: read, kept, their lines and voices. The talk tables themselves are
//! paragon-data's (`paragon_data::talk_tables::Talks`); [`Talks`] here is the app's resource around them, with the
//! conversation's own texts (a reply's text and icon).

use crate::audio::{VoiceClip, Voices};
use crate::conversation::dialogue::rules_host::LineRef;
#[cfg(feature = "gui")]
use crate::conversation::dialogue::text::CONTINUE;
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine};
use paragon_core::conversation as rules;
use std::sync::Arc;

/// The game's talk tables as the app's resource: paragon-data's tables (`paragon_data::talk_tables::Talks`, which this
/// derefs to: a string by its id, a template's text, the tables themselves), shared with the scripts' host
/// (`GetStringByStringId`, `GetTlkTableString`), so cheap to clone. A reading that fails is logged here.
#[derive(Resource, Clone, Default)]
pub struct Talks(paragon_data::talk_tables::Talks);

impl std::ops::Deref for Talks {
    type Target = paragon_data::talk_tables::Talks;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The log's line for talk tables that could not be read.
fn warn_unread(unread: Option<daolib_sys::Error>) {
    if let Some(e) = unread {
        warn!("talk tables: {e}");
    }
}

impl Talks {
    /// The game's tables for the install the index reads, in the order for a male hero until `set_female` says
    /// otherwise.
    pub fn new(index: Arc<daolib_sys::Index>) -> Self {
        let (tables, unread) = paragon_data::talk_tables::Talks::new(index);
        warn_unread(unread);
        Self(tables)
    }

    /// The hero's gender as the tables' order follows it (`paragon_data::talk_tables::Talks::set_female`).
    pub fn set_female(&self, female: bool) {
        warn_unread(self.0.set_female(female));
    }

    /// A reply icon's label (`GameModeDialog::GetReplyIconLabel` 0x0068CD80, core's `text::reply_icon_label`), its row of
    /// table 202 `toolset_dlgicons` read here: the StrRef and the Name, none without the table. Every row of the shipped
    /// table has a StrRef: "Persuade" for 3.
    #[cfg(feature = "gui")]
    fn icon_label(&self, icon: i32) -> Option<String> {
        const TABLE: &str = "toolset_dlgicons.gda";
        let index = self.index()?;
        let row = index.table_rows(TABLE).is_ok().then(|| {
            let text = |column| index.table_cell(TABLE, icon, column).ok();
            let strref = text("StrRef").and_then(|c| c.number()).unwrap_or(0.0) as u32;
            (strref, text("Name").and_then(|c| c.text().map(str::to_owned)))
        });
        Some(rules::text::reply_icon_label(row, |id| self.string(id)))
    }

    /// An empty response (a reply with no text, or the vector's -1): icon 0, and "(Continue.)" when `continue_text`.
    #[cfg(feature = "gui")]
    pub(super) fn empty_reply(&self, continue_text: bool) -> (String, i32) {
        let shown = if continue_text {
            self.text(CONTINUE)
        } else {
            String::new()
        };
        (shown, 0)
    }

    /// A reply's text and icon as `GameModeDialog::AddResponse` (0x00690810, core's `text::reply_text`) gives them to the
    /// movie, "(Continue.)" being string 181162 when `continue_text` (dialog +0x1B4).
    #[cfg(feature = "gui")]
    pub(super) fn reply(&self, line: &ConversationLine, continue_text: bool) -> (String, i32) {
        rules::text::reply_text(
            self.text(line.text),
            line.icon,
            |icon| self.icon_label(icon),
            || self.empty_reply(continue_text).0,
        )
    }

    pub(super) fn text(&self, id: u32) -> String {
        if id == u32::MAX {
            return String::new();
        }
        self.string(id).unwrap_or_else(|| format!("<{id}>"))
    }
}

/// The talk tables' markup (`dialog_tags`, table 143: DialogTag, MarkupTag, in row order).
pub fn dialog_tags(install: &daolib_sys::Index) -> Vec<(String, String)> {
    install
        .worksheet_rows(143)
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let cell = |c: &str| {
                install
                    .worksheet_cell(143, row, c)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
                    .unwrap_or_default()
            };
            (cell("DialogTag"), cell("MarkupTag"))
        })
        .collect()
}

/// A conversation's lines as the core's rules read them, by index.
pub(super) fn lines_of(c: &Conversation) -> Vec<Option<LineRef<'_>>> {
    c.lines.iter().map(|l| l.as_ref().map(LineRef::new)).collect()
}

/// A line's voice, unless it is the player's or marked to play without one in the game.
pub(super) fn voice_of(
    voices: &Voices,
    world: &ScriptWorld,
    c: &Conversation,
    l: &ConversationLine,
) -> Option<VoiceClip> {
    if l.no_vo_in_game || l.player {
        return None;
    }
    let female = rules::playing::voice_female(&world.0); // ShowLine's CALL to BuildVoiceOverName, 0x0068E89C
    voices.voice(&c.voice_bank, l.text, female)
}

/// The talk tables' order follows the gender last set: the hero's, or the party leader's after `SetPartyLeader` (`Talks::set_female`).
pub(super) fn talk_tables_follow_hero(world: Option<Res<ScriptWorld>>, talks: Res<Talks>) {
    if let Some(world) = world {
        // The gender `SetPartyLeader` last set (0x006361D5), the hero's until then.
        talks.set_female(
            world
                .0
                .party_state
                .talk_female
                .unwrap_or_else(|| rules::playing::hero_female(&world.0)),
        );
    }
}
