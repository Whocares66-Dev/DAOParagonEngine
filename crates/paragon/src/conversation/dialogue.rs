//! Conversations (dev/plan.md, milestone S4): a creature's conversation (`.dlg`, core's
//! ConversationFile) played on screen, its lines' text from the talk tables. The engine takes the
//! first line whose condition holds, from the conversation's starts and then each line's
//! children (0x007F1100); an NPC line offers the player lines among its children whose
//! conditions hold, and a chosen one is answered by the first of its children that holds.
//!
//! A line's condition and action, as lib-agent-2 read them (0x007F0D30, 0x007EF090, 0x007EEDC0):
//! a plot's flag tested or set, and a script. The test is a bool: the line holds when the flag's
//! being set equals it (255 and 1 "set", 0 "clear"), and an action writes it as the flag's value.
//! A script runs at once with the conversation's owner as OBJECT_SELF; a condition's holds when
//! it returns an int other than 0 (an empty one passes). A plot's flag is read and set as the engine does it, the plot's
//! script called (DAOLib dev/PLOTS.md; paragon-core's plots.rs): a defined flag (128 and up) is its answer. Every
//! action and condition first sets the two globals GetConversationEntryParameter and DialogIsAmbient read (`run_action`,
//! `Runner::holds`). An action answers whether its script could be run (RunScript 0x00A31E70's 1, not the script's own
//! return), and a reply's that cannot ends the conversation (`advance`, 0x007F1910). A conversation's end action
//! (ConversationEnd, 12003) runs as its object goes, whichever way it goes (`~Conversation` 0x007F0F50): a dialogue's end,
//! a bark's, a start that found no line. When the conversation ends the creature is sent
//! EVENT_TYPE_AMBIENT_CONTINUE with itself as object 0 (0x007F2800), so its ambient behaviour
//! resumes. A dialogue that reaches an ambient line after its first becomes a bark (`show_line`, PlayLine 0x007F1FF0).
//!
//! The conversation reading behind the end action, Advance and the ambient switch is paragon-agent-2's conv-4 (reconciled,
//! 2026-10-31, GOG 1.05), the condition's globals read in Ghidra at 0x007F0420 for this port.
//!
//! A line's Visibility (12206) limits how often it is offered (IsLineAvailable, 0x007F05B0 and
//! 0x007F0C80; PlayLine records the line, 0x007F1640 and 0x007F1700): 1 once in a conversation (by
//! its index, on the conversation), 2 once in a game (by its text's string reference, on the
//! player: paragon-core's `World::lines_spoken`). A line refused so is passed over as one whose
//! condition fails: an opening, an NPC answer, a reply offered, a bark's next line (#22: Mouse's
//! barks and lessons in the Harrowing are once in a game).
//!
//! A conversation whose opening line is ambient (ConversationLineAmbient), or that reaches an ambient line, is a bark, as
//! lib-agent-2 read the engine (DAOLib #174, dev/ notes on ambient lines): no dialogue mode, no
//! camera and no replies, play going on. Each line floats over its speaker's head, shown only when
//! the hero is within 35 m of it, for its voice's length but 2 s at least, or 7 s without a voice,
//! its action done; then the first player child that holds is taken by itself and answered by its
//! first NPC child that holds, while the lines are ambient. A bark clears the barks of its owner and
//! speaker, and a conversation the barks of its owner.
//!
//! A line's voice (audio.rs, #30) is its text's string reference in the conversation's voice bank,
//! the female variant first for a female hero, none for a line marked NoVOIngame. A conversation's
//! line that offers no reply, or only an empty "continue", goes on by itself when its voice ends
//! (inferred from play, not yet read in the exe); one without a voice waits for Space as before.
//!
//! T talks to the nearest creature with a conversation within 4 m of the camera; 1 to 9 choose a
//! reply, Space goes on past a line with none; PARAGON_TALK="tag" opens one at the start.

use crate::conversation::dialogue::barks::{bark_on, bark_place, clear_asked_barks, restore_barks};
use crate::conversation::dialogue::lines::{choose, voice_began, voice_line};
use crate::conversation::dialogue::open_conversation::{OpenAt, RepliesHeld};
use crate::conversation::dialogue::starting::{EntryAct, asked, entry_acts, start, talk_key, test_talk};
use crate::conversation::dialogue::talks::talk_tables_follow_hero;
use crate::conversation::dialogue::text::{setup_text, show};
use bevy::prelude::*;

pub(crate) mod barks;
mod lines;
pub(crate) mod open_conversation;
pub(crate) mod rules_host;
mod starting;
pub(crate) mod talks;
#[cfg(test)]
mod tests_support;
mod text;

pub(crate) use open_conversation::Dialogue;
pub(crate) use talks::Talks;

/// The conversation's systems: the mode's entry and its update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueSystems;

/// The dialogue mode's entry: the request taken, `BeginConversation`'s steps (the controlled creature's `SetState(0)`, the owner's
/// `HardStop` and standing turn) and the first line shown. `GameModeController::Update` (0x00641F90) runs `SwitchMode` (the
/// modes' `Leave` and `Enter`) first, then `ClientAIMaster::Update` and `World_Update`, so this runs before the client pass
/// (`UpdateGateSet`, walk, root motion) and `run_scripts`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueEntry;

/// The dialogue mode's update (`GameModeDialog::Update` 0x0068DDD0), the mode's slot 0x20 after `World_Update` in
/// `GameModeController::Update` (0x00641F90): the replies taken, the voice's end, the offer timer. The cutscenes' run before it
/// (`hold_replies` gives it the line cut's hold).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueUpdate;

/// A choice given from outside (the remote control): the reply's number from 1, or 0 to go on past
/// a line with none; taken as the keys are.
#[derive(Resource, Default)]
pub struct DialogueInput(pub Option<usize>);

/// Opens a creature's conversation (the creature, its tag, the conversation's name).
#[derive(Message)]
pub struct StartConversation {
    pub owner: u32,
    /// Its other party (`Conversation::Open`'s second id, +0x2C: core's `Playing::other`): BeginConversation's initiator,
    /// none for a slideshow's and for a start that is Paragon's own.
    pub other: u32,
    pub tag: String,
    pub file: String,
    /// Built forced (the conversation's force byte, GameModeDialog +0x20D): BeginSlideshow's, with no participants
    /// (0x0068CEE0(-1, -1, name, 1)). Dialogue mode even from an ambient line (Conversation::Start's refusal is
    /// overruled, 0x0068FDE3), the Slideshow scene shown in place of the Conversation one (the mode's enter 0x006913E0:
    /// GUI slot 0x90, 0x00610880 = ShowScene(0x30), against 0x88's ShowScene(4)), and no .dlb loaded.
    pub forced: bool,
}

/// Present when the game's conversation movie is played: the placeholder's text is not drawn.
#[derive(Resource)]
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub struct RealConversation;

pub struct DialoguePlugin;

impl Plugin for DialoguePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dialogue>()
            .init_resource::<DialogueInput>()
            .init_resource::<RepliesHeld>()
            .init_resource::<OpenAt>()
            .add_message::<StartConversation>()
            .add_message::<EntryAct>()
            .add_systems(Startup, setup_text)
            .add_systems(PreUpdate, talk_tables_follow_hero)
            .add_systems(
                Update,
                (talk_key, test_talk, asked, start, restore_barks, entry_acts)
                    .chain()
                    .in_set(DialogueSystems)
                    .in_set(DialogueEntry)
                    .before(crate::creature::update_gate::UpdateGateSet),
            )
            .add_systems(
                Update,
                (
                    choose,
                    voice_began,
                    voice_line,
                    show,
                    clear_asked_barks,
                    bark_on,
                    bark_place,
                )
                    .chain()
                    .in_set(DialogueSystems)
                    .in_set(DialogueUpdate)
                    .after(DialogueEntry)
                    .after(crate::scripting::run_scripts)
                    .after(crate::scripting::world_pass::update_creatures),
            );
    }
}
