//! Conversations as the app plays them: the rules are core's (`paragon_core::conversation`: the walk, the dialogue
//! mode, the barks), and this folder is their host. It reads the keys and the remote control into the dialogue's two
//! messages, runs the mode's entry and update and the bark manager's update in the game mode controller's order, and
//! plays what they ask: a line's voice, its gesture, the camera's pose, the text on screen, a bark's text over its
//! speaker.
//!
//! - `starting.rs`: the mode's entry (the requests taken, `BeginConversation`'s movements), T and PARAGON_TALK;
//! - `lines.rs`: the mode's frame (select, skip, the update) and the line shown voiced;
//! - `barks.rs`: the bark manager's frame and what it asks played, a save's barks;
//! - `open_conversation.rs`: the [`Dialogue`] resource the cutscene, the camera and the movie read;
//! - `rules_host.rs`: the scripts and the install's files as core's rules take them;
//! - `talks.rs`, `text.rs`: the talk tables, a reply's text, Paragon's own text where the interface is not played.
//!
//! T talks to the nearest creature with a conversation within 4 m of the camera; 1 to 9 choose a reply, Space goes on
//! past a line with none; PARAGON_TALK="tag" opens one at the start.

use crate::conversation::dialogue::barks::{Barks, bark_on, bark_place, bark_voiced, restore_barks};
use crate::conversation::dialogue::lines::{choose, voice_began, voice_line, voice_refused};
use crate::conversation::dialogue::open_conversation::{OpenAt, RepliesHeld};
use crate::conversation::dialogue::starting::{
    EntryAct, ask_talk, entry_acts, pass_on_entry_acts, start, talk_key, test_talk,
};
use crate::conversation::dialogue::talks::talk_tables_follow_hero;
use crate::conversation::dialogue::text::{setup_text, show, shown_text};
use bevy::prelude::*;

pub(crate) mod barks;
pub(crate) mod lines;
pub(crate) mod open_conversation;
pub(crate) mod rules_host;
mod starting;
pub(crate) mod talks;
mod text;

pub(crate) use open_conversation::Dialogue;

/// The conversation's systems: the mode's entry and its update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueSystems;

/// The dialogue mode's entry: the request filed before the frame's switch takes it, and in the switch's host part
/// (`crate::scripting::world_pass::FrameSwitched`) `BeginConversation`'s steps the enter made (the controlled
/// creature's `SetState(0)`, the owner's `HardStop` and standing turn). `GameModeController::Update` (0x00641F90) runs
/// `SwitchMode` (the modes' `Leave` and `Enter`, 0x00641F9A) first, then `ClientAIMaster::Update` (0x00641FC0) and
/// `World_Update`, so the steps are done before the client pass moves anyone.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueEntry;

/// The dialogue mode's update (`GameModeDialog::Update` 0x0068DDD0), the mode's slot 0x20 after `World_Update` in
/// `GameModeController::Update` (0x00641F90): the replies taken, the voice's end, the offer timer. The cutscenes' run
/// before it (`hold_replies` gives it the line cut's hold).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueUpdate;

/// A reply from the conversation movie (from 1) or a skip from the movie or remote control (0).
#[derive(Resource, Default)]
pub struct DialogueInput(pub Option<usize>);

/// Opens a creature's conversation (the creature, its tag, the conversation's name).
#[derive(Message)]
pub struct StartConversation {
    pub owner: u32,
    /// Its other party (`Conversation::Open`'s second id, +0x2C: core's `Playing::other`): BeginConversation's
    /// initiator, none for a slideshow's and for a start that is Paragon's own.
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
            .init_resource::<Barks>()
            .init_resource::<DialogueInput>()
            .init_resource::<RepliesHeld>()
            .init_resource::<OpenAt>()
            .init_resource::<crate::conversation::line_camera::LodOrigin>()
            .add_message::<StartConversation>()
            .add_message::<barks::BarkText>()
            .add_message::<EntryAct>()
            .add_message::<paragon_core::game::party::TalkGender>()
            .add_systems(Startup, setup_text)
            .add_systems(PreUpdate, talk_tables_follow_hero)
            .add_systems(
                Update,
                (
                    talk_key.pipe(ask_talk),
                    test_talk
                        .pipe(ask_talk)
                        .run_if(|settings: Option<Res<crate::settings::Settings>>| {
                            settings.is_some_and(|s| s.startup.talk.is_some())
                        }),
                    restore_barks,
                    start,
                )
                    .chain()
                    .in_set(DialogueSystems)
                    .in_set(DialogueEntry)
                    .before(crate::scripting::world_pass::world_frame),
            )
            .add_systems(
                crate::scripting::world_pass::FrameSwitched,
                (pass_on_entry_acts, entry_acts).chain().in_set(DialogueEntry),
            )
            .add_systems(
                Update,
                (
                    choose,
                    voice_began,
                    crate::conversation::cutscene::line_following::follow_dialogue_after_choice,
                    voice_line,
                    shown_text.pipe(show).run_if(not(resource_exists::<RealConversation>)),
                    bark_on,
                    bark_place,
                )
                    .chain()
                    .in_set(DialogueSystems)
                    .in_set(DialogueUpdate)
                    .before(crate::frame::FrameStepSet)
                    .after(DialogueEntry)
                    .after(crate::scripting::world_pass::world_frame),
            )
            // `PlayVoice`'s answer reaches a bark's line in the frame the line was played, as the exe's `PlayLine` takes it
            // inside its call: after the audio's decision, before the next frame's bark update.
            .add_systems(
                PostUpdate,
                (bark_voiced, voice_refused).after(crate::audio::VoiceDecideSet),
            )
            // A line without a cut is shot by the line camera, a mode's placing of the rig in the frame's camera work.
            .add_systems(
                PostUpdate,
                crate::conversation::line_camera::shot_parties
                    .pipe(crate::conversation::line_camera::dialogue_view)
                    .in_set(crate::camera::CameraSystems::Write),
            );
    }
}

#[cfg(test)]
impl DialoguePlugin {
    pub(crate) fn bark_on_system() -> std::any::TypeId {
        IntoSystem::into_system(bark_on).system_type()
    }
}
