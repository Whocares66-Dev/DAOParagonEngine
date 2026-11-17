//! The conversations' files and talk tables: read, kept, their lines and voices.

use crate::audio::{VoiceClip, Voices};
use crate::conversation::dialogue::rules_host::LineRef;
#[cfg(feature = "gui")]
use crate::conversation::dialogue::text::CONTINUE;
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, Strings};
use paragon_core::conversation as rules;
use std::sync::{Arc, Mutex};

/// The game's talk tables (core's `install::Strings`, DAOLib #106, `dev/FILES.md` "Talk tables"), read through the
/// install: the core's, the add-ins' and offers' (when the index has them) and the campaign's, searched in the
/// game's order, the first table that holds an id answering. No lookup reads a gender: the hero's being female puts
/// the `_f` tables ahead (`set_female`). Shared with the scripts' host (`GetStringByStringId`, `GetTlkTableString`),
/// so cheap to clone.
#[derive(Resource, Clone, Default)]
pub struct Talks(Arc<Mutex<TalkState>>);

#[derive(Default)]
struct TalkState {
    index: Option<Arc<daolib_sys::Index>>,
    female: bool,
    strings: Option<Arc<Strings>>,
}

impl Talks {
    /// The game's tables for the install the index reads, in the order for a male hero until `set_female` says
    /// otherwise.
    pub fn new(index: Arc<daolib_sys::Index>) -> Self {
        let strings = Self::build(&index, false);
        Self(Arc::new(Mutex::new(TalkState {
            index: Some(index),
            female: false,
            strings,
        })))
    }

    fn build(index: &daolib_sys::Index, female: bool) -> Option<Arc<Strings>> {
        match Strings::build(index, female) {
            Ok(s) => Some(Arc::new(s)),
            Err(e) => {
                warn!("talk tables: {e}");
                None
            }
        }
    }

    /// The hero's gender as the tables' order follows it: when it changes the tables are read again in the other
    /// order (core's `TalkTables(index, female)`). The engine reorders the list in place each time the gender is
    /// set, as a campaign loads, by SetPartyLeader and by SetCreatureGender on the hero (DAOLib
    /// `TalkTables.cpp` has the addresses), so setting the same gender again reverses the list once more; here the
    /// order is the one a single setting gives (inferred: the repeated settings, which matter only where two tables
    /// hold one id with different text).
    pub fn set_female(&self, female: bool) {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.female == female {
            return;
        }
        state.female = female;
        if let Some(index) = state.index.clone() {
            state.strings = Self::build(&index, female);
        }
    }

    /// The tables in the order for the hero's gender.
    pub fn strings(&self) -> Option<Arc<Strings>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .strings
            .clone()
    }

    /// A string by its id, from the first table that has it, in the order of the hero's gender.
    pub fn string(&self, id: u32) -> Option<String> {
        self.strings()?.lookup(id)
    }

    /// A reply icon's label (`GameModeDialog::GetReplyIconLabel` 0x0068CD80, core's `text::reply_icon_label`), its row of
    /// table 202 `toolset_dlgicons` read here: the StrRef and the Name, none without the table. Every row of the shipped
    /// table has a StrRef: "Persuade" for 3.
    #[cfg(feature = "gui")]
    fn icon_label(&self, icon: i32) -> Option<String> {
        const TABLE: &str = "toolset_dlgicons.gda";
        let index = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .index
            .clone()?;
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

    /// A template's localised text as the game shows it (core's `install::TextOf`, which `read` asks of the tables
    /// given): none where the template has no such field or the text is empty.
    #[cfg(feature = "gui")]
    pub fn text_of(&self, read: impl FnOnce(&Strings) -> Option<String>) -> Option<String> {
        let strings = self.strings()?;
        read(&strings).filter(|t| !t.is_empty())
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
