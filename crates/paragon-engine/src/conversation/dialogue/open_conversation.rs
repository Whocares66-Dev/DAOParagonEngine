//! The dialogue mode as the app holds it: core's mode (`paragon_core::conversation::dialogue_mode::DialogueMode`), and
//! the install's own reading of its file, whose lines' cuts and pictures the cutscene and the movie read.

use crate::conversation::dialogue::StartConversation;
use crate::conversation::dialogue::rules_host::talk;
#[cfg(feature = "gui")]
use crate::conversation::dialogue::rules_host::{InstallFiles, Installed};
#[cfg(any(feature = "gui", feature = "remote"))]
use crate::conversation::dialogue::talks::Talks;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
#[cfg(feature = "gui")]
use paragon_core::conversation::dialogue_mode::Reply;
use paragon_core::conversation::dialogue_mode::{DialogueMode, SkipDialog};
use paragon_core::conversation::participants::{Participants, Released};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::ModeData;
use paragon_formats::conversation::{Conversation, Line};

/// The dialogue mode: core's, and the install's reading of the active conversation's file.
#[derive(Resource, Default)]
pub struct Dialogue {
    pub(crate) mode: DialogueMode,
    /// The active conversation's file as paragon-formats read it, by name: its lines' cuts, stages and pictures.
    source: Option<(String, Conversation)>,
    /// The owner's tag, as the remote control's view names the speaker of an owner's line.
    pub(super) owner_tag: String,
}

impl Dialogue {
    /// The install's reading of the active conversation's file, read once a conversation.
    pub(in crate::conversation) fn follow_source(&mut self, install: &paragon_assets::Index) {
        let Some(name) = self.mode.file().map(|f| &f.name) else {
            self.source = None;
            return;
        };
        if self.source.as_ref().is_some_and(|(n, _)| n == name) {
            return;
        }
        self.source = paragon_core::conversation::file::open(name, |r| install.read(r).ok())
            .and_then(|bytes| Conversation::parse(&bytes).ok())
            .map(|c| (name.clone(), c));
    }

    /// The conversation the dialogue mode's enter has just made the active one followed: the install's reading of its
    /// file and its owner's tag.
    pub(crate) fn follow_conversation(&mut self, world: &paragon_core::world::World, install: &paragon_assets::Index) {
        self.follow_source(install);
        if let Some(owner) = self.owner() {
            self.owner_tag = world.get(owner).map_or_default(|o| o.tag.clone());
            debug!(owner, tag = %self.owner_tag, conversation = self.mode.file().map(|f| f.name.as_str()), "dialogue started");
        }
    }

    fn source_line(&self, line: u32) -> Option<&Line> {
        self.source
            .as_ref()
            .and_then(|(_, c)| c.lines.get(line as usize))
            .and_then(Option::as_ref)
    }

    /// Ends the conversation playing without its end (an area transition takes the party away, a load or the start menu
    /// replaces the world): its participants given back, the mode left, no end action run (core's
    /// `DialogueMode::stop`).
    #[cfg(feature = "gui")]
    pub fn stop(&mut self, world: &mut World) {
        if !self.mode.holds_conversation() {
            return;
        }
        let install = world.resource::<crate::world::level::Install>().0.clone();
        let talks = world.get_resource::<Talks>().cloned().unwrap_or_default();
        // ScriptCache clones share the loaded scripts. The stop can release participants and run an end action.
        let mut cache = world.resource::<crate::scripting::ScriptCache>().clone();
        let mut scripts = Installed {
            install: &install,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let files = InstallFiles {
            install: &install,
            talks: &talks,
        };
        self.mode
            .stop(crate::scripting::rules::rules_mut(world), &mut scripts, &files);
        self.source = None;
    }

    pub fn is_playing(&self) -> bool {
        self.mode.is_playing()
    }

    /// The conversation's dialogue mode begun (+0x34, `BeginConversation` 0x006913E0 run).
    pub fn begun(&self) -> bool {
        self.mode
            .conversation()
            .is_some_and(paragon_core::conversation::walk::Conversation::begun)
    }

    /// The slideshow's picture for the line shown (`Conversation.Picture`, 12218), empty for none.
    #[cfg(feature = "gui")]
    pub fn picture(&self) -> String {
        self.mode
            .shown_line()
            .and_then(|l| self.source_line(l))
            .and_then(|l| l.slide_show_texture.clone())
            .unwrap_or_default()
    }

    /// The object speaking the line shown, as resolved.
    pub fn speaker(&self) -> Option<u32> {
        self.mode.speaker()
    }

    /// The conversation's owner.
    pub fn owner(&self) -> Option<u32> {
        self.mode
            .conversation()
            .map(paragon_core::conversation::walk::Conversation::owner)
    }

    /// A Skip while a line's cut plays (cutscene.rs, whose player `seek` asks for its next skip marker; core's
    /// `DialogueMode::skip`), its replies offered over the app's rules' world (`OfferReplies` 0x007F1A40 asks each
    /// reply's `IsLineAvailable`, whose conditions run scripts and read plots). None without a conversation, or without
    /// the parts a conversation's rule runs with.
    pub(crate) fn cut_skipped(
        world: &mut World,
        seek: &mut dyn FnMut(&mut paragon_core::world::World) -> bool,
    ) -> Option<SkipDialog> {
        let mut dialogue = world.resource_mut::<Self>();
        if !dialogue.mode.is_playing() {
            return None;
        }
        let mut mode = std::mem::take(&mut dialogue.bypass_change_detection().mode);
        let mut ambient = world
            .get_resource_mut::<crate::conversation::dialogue::barks::Barks>()
            .map_or_default(|mut b| std::mem::take(&mut b.0));
        let result = talk(world, |talk| mode.skip(talk, &mut ambient, Some(seek)));
        if let Some(mut barks) = world.get_resource_mut::<crate::conversation::dialogue::barks::Barks>() {
            barks.0 = ambient;
        }
        let install = world
            .get_resource::<crate::world::level::Install>()
            .map(|i| i.0.clone());
        let mut dialogue = world.resource_mut::<Self>();
        dialogue.bypass_change_detection().mode = mode;
        if let Some(install) = install
            && matches!(result, Some(SkipDialog::Passed { .. }))
        {
            dialogue.bypass_change_detection().follow_source(&install);
        }
        if matches!(result, Some(SkipDialog::Sought | SkipDialog::Passed { .. })) {
            dialogue.set_changed();
        }
        result
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `GameModeDialog::Update` sees it: the
    /// replies offered over the app's rules' world, as a Skip's are ([`Dialogue::cut_skipped`]).
    pub fn cut_finished(&mut self, world: &mut World) {
        let mode = &mut self.mode;
        let mut ambient = world
            .get_resource_mut::<crate::conversation::dialogue::barks::Barks>()
            .map_or_default(|mut b| std::mem::take(&mut b.0));
        talk(world, |talk| mode.cut_finished(talk, &mut ambient));
        if let Some(mut barks) = world.get_resource_mut::<crate::conversation::dialogue::barks::Barks>() {
            barks.0 = ambient;
        }
        if let Some(install) = world.get_resource::<crate::world::level::Install>() {
            let install = install.0.clone();
            self.follow_source(&install);
        }
    }

    /// The conversation's camera offset (+0x80): what the last line's cut left, which the next one begins with.
    pub fn camera_offset(&self) -> Vec3 {
        self.mode
            .conversation()
            .map_or(Vec3::ZERO, |c| c.camera_offset().glam())
    }

    pub fn set_camera_offset(&mut self, offset: Vec3) {
        if let Some(c) = self.mode.conversation_mut() {
            c.set_camera_offset(offset.core());
        }
    }

    /// The creatures its line cuts have bound now.
    pub fn bound_objects(&self) -> Vec<u32> {
        self.mode
            .conversation()
            .map_or_else(Vec::new, |c| c.participants().bound_ids())
    }

    /// `Conversation::MakeLineCutscene`'s release for a line's cut that was built (0x007F0960); no one where no
    /// conversation plays.
    pub fn make_line_cutscene(&mut self, stage_at_current_location: bool, speaker: u32) -> Vec<Released> {
        self.mode
            .conversation_mut()
            .map_or_else(Vec::new, |c| c.make_line_cutscene(stage_at_current_location, speaker))
    }

    /// The participants its line cuts bind and let go (cutscene.rs).
    pub fn participants_mut(&mut self) -> Option<&mut Participants> {
        self.mode
            .conversation_mut()
            .map(paragon_core::conversation::walk::Conversation::participants_mut)
    }

    /// The NPC line shown: the conversation's file, the line's index, the line as the install read it, and the owner.
    pub fn current_line(&self) -> Option<(String, u32, Line, u32)> {
        self.current_line_ref()
            .map(|(file, line, source, owner)| (file.to_owned(), line, source.clone(), owner))
    }

    pub(in crate::conversation) fn current_line_ref(&self) -> Option<(&str, u32, &Line, u32)> {
        let line = self.mode.shown_line()?;
        let file = self.mode.file()?.name.as_str();
        Some((file, line, self.source_line(line)?, self.mode.conversation()?.owner()))
    }

    /// Whether the line shown is staged: not a slideshow's.
    pub fn stages_line(&self) -> bool {
        self.mode.is_playing() && self.mode.stages_line()
    }

    /// What the conversation movie shows (`gui::tree::ConversationView`): the NPC line's text, the replies offered with
    /// their icons once they are offered (not while the line's cut holds them back). `cut_runs_on` is a line cut that
    /// does not wait on its voice (PlayUntilVo 0): it takes away an empty reply's "(Continue.)" (ShowResponses
    /// 0x00690B70 clears +0x1B4).
    #[cfg(feature = "gui")]
    pub fn shown(
        &self,
        talks: &Talks,
        held: bool,
        cut_runs_on: bool,
        _now: f32,
    ) -> Option<paragon_core::gui::tree::ConversationView> {
        self.mode.shown_line()?;
        let file = self.mode.file()?;
        let offered = !self.mode.replies().is_empty() && !held;
        let waits = self.mode.continue_waits_for_click(cut_runs_on);
        Some(paragon_core::gui::tree::ConversationView {
            line: talks.npc_text(&self.mode),
            responses: self
                .mode
                .replies()
                .iter()
                .filter(|_| offered)
                .filter_map(|r| match r {
                    Reply::Continue => Some(talks.empty_reply(waits)),
                    Reply::Line(i) => file
                        .line(*i)
                        .map(|l| talks.reply(l.text, l.inline_text.as_deref(), l.icon, waits)),
                })
                .collect(),
            ready: offered,
            has_voice: self.mode.has_voice(),
            voice_over: self.mode.voice_over(),
            picture: if self.mode.slideshow() {
                self.picture()
            } else {
                String::new()
            },
            slideshow: self.mode.slideshow(),
        })
    }

    /// Who speaks, the line, and the replies offered, as shown.
    #[cfg(feature = "remote")]
    pub fn view(&self, talks: &Talks) -> Option<(String, String, Vec<String>)> {
        let line = self.mode.shown_line()?;
        let file = self.mode.file()?;
        let npc = file.line(line)?;
        let speaker = if let Some(tag) = self.mode.cut_speaker_tag() {
            tag.to_owned()
        } else if npc.speaker.is_empty() || npc.speaker.eq_ignore_ascii_case("OWNER") {
            self.owner_tag.clone()
        } else {
            npc.speaker.clone()
        };
        let replies = self
            .mode
            .replies()
            .iter()
            .map(|r| {
                let words = match r.line().and_then(|i| file.line(i)) {
                    Some(l) => talks.line_text(l.text, l.inline_text.as_deref()),
                    None => String::new(),
                };
                if words.is_empty() {
                    "[Continue]".to_owned()
                } else {
                    words
                }
            })
            .collect();
        Some((speaker, talks.npc_text(&self.mode), replies))
    }
}

/// Whether a line's cut holds the replies back (cutscene.rs): until its timer, the line's cut's run time less 0.3 s, or
/// until it is skipped past its last marker (0x0068DC10).
#[derive(Resource, Default)]
pub struct RepliesHeld(pub bool);

/// A line the next conversation opened opens at, its conditions not asked (the remote control's `talk` with a `line`:
/// for trying a line deep in a conversation, a line's cut).
#[derive(Resource, Default)]
pub struct OpenAt(pub Option<u32>);

/// The conversations asked and not yet started (waiting on the game-mode controller's stack with the cuts', DAOLib
/// CUTSCENES.md "Who takes it"), let go with the world they were asked in (a load, the start menu: #245), or a request
/// asked in the world left (Jowan's wake-up, asked in the mage origin's tower while the opening cutscene played) is
/// taken in the world loaded, its owner's id another object's there. That the engine's load drops the controller's
/// waiting requests is inferred (#169): a request's owner is an object of the module the load replaces.
pub fn let_go_requests(world: &mut World) {
    if world
        .resource::<GameModeController>()
        .requests()
        .iter()
        .any(|request| matches!(request.data, Some(ModeData::Conversation(_))))
    {
        // Core owns the queue and removes only conversation requests, preserving the remaining order.
        crate::scripting::rules::rules_mut(world).drop_conversations();
    }
    let mut messages = world.resource_mut::<Messages<StartConversation>>();
    if !messages.is_empty() {
        messages.clear();
    }
    world
        .resource_mut::<OpenAt>()
        .map_unchanged(|open| &mut open.0)
        .set_if_neq(None);
}

#[cfg(test)]
impl Dialogue {
    pub(in crate::conversation) fn set_source_for_test(&mut self, source: Conversation) {
        self.source = Some((self.mode.file().unwrap().name.clone(), source));
    }
}
