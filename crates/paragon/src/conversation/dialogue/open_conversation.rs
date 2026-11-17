//! The dialogue mode as the app holds it: core's mode (`paragon_core::conversation::dialogue_mode::DialogueMode`), and the
//! install's own reading of its file, whose lines' cuts and pictures the cutscene and the movie read.

use crate::conversation::dialogue::StartConversation;
use crate::conversation::dialogue::rules_host::{InstallFiles, Installed, TalkWorld};
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine};
use paragon_core::conversation as rules;
use paragon_core::conversation::dialogue_mode::{DialogueMode, Reply, SkipDialog};
use paragon_core::conversation::participants::{Participants, Released};

/// The dialogue mode: core's, and the install's reading of the active conversation's file.
#[derive(Resource, Default)]
pub struct Dialogue {
    pub(super) mode: DialogueMode,
    /// The active conversation's file as the install parsed it, by name: its lines' cuts, stages and pictures.
    source: Option<(String, Conversation)>,
    /// The owner's tag, as the remote control's view names the speaker of an owner's line.
    owner_tag: String,
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl Dialogue {
    /// The install's reading of the active conversation's file, read once a conversation.
    pub(super) fn follow_source(&mut self, install: &daolib_sys::Index) {
        let Some(name) = self.mode.file().map(|f| f.name.clone()) else {
            self.source = None;
            return;
        };
        if self.source.as_ref().is_some_and(|(n, _)| *n == name) {
            return;
        }
        self.source = paragon_core::conversation::file::open(&name, |r| install.read(r).ok())
            .and_then(|bytes| Conversation::parse(&bytes).ok())
            .map(|c| (name, c));
    }

    fn source_line(&self, line: u32) -> Option<&ConversationLine> {
        self.source
            .as_ref()
            .and_then(|(_, c)| c.lines.get(line as usize))
            .and_then(Option::as_ref)
    }

    /// Ends the conversation playing without its end (an area transition takes the party away, a load or the start menu
    /// replaces the world): its participants given back, the mode left, no end action run (core's `DialogueMode::stop`).
    pub fn stop(&mut self, world: &mut World) {
        if !self.mode.is_playing() {
            return;
        }
        let install = world.resource::<crate::world::level::Install>().0.clone();
        let talks = world.get_resource::<Talks>().cloned().unwrap_or_default();
        world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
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
                .stop(&mut world.resource_mut::<ScriptWorld>().0, &mut scripts, &files);
        });
        self.source = None;
    }

    pub fn is_playing(&self) -> bool {
        self.mode.is_playing()
    }

    /// The conversation's dialogue mode begun (+0x34, `BeginConversation` 0x006913E0 run).
    pub fn begun(&self) -> bool {
        self.mode.conversation().is_some_and(|c| c.begun())
    }

    /// The slideshow's picture for the line shown (`Conversation.Picture`, 12218), empty for none.
    #[cfg(feature = "gui")]
    pub fn picture(&self) -> String {
        self.mode
            .shown_line()
            .and_then(|l| self.source_line(l))
            .map(|l| l.slideshow.clone())
            .unwrap_or_default()
    }

    /// The object speaking the line shown, as resolved.
    pub fn speaker(&self, _world: &ScriptWorld) -> Option<u32> {
        self.mode.speaker()
    }

    /// The conversation's owner.
    pub fn owner(&self) -> Option<u32> {
        self.mode.conversation().map(|c| c.owner())
    }

    /// A Skip while a line's cut plays (cutscene.rs, whose player `seek` asks for its next skip marker; core's
    /// `DialogueMode::skip`). None without a conversation.
    pub fn cut_skipped(&mut self, offer: &mut ReplyWorld<'_>, seek: &mut dyn FnMut() -> bool) -> Option<SkipDialog> {
        if !self.mode.is_playing() {
            return None;
        }
        let mode = &mut self.mode;
        offer.with(|talk| mode.skip(talk, Some(seek)))
    }

    /// Whether the line's cut holds its replies back.
    pub fn cut_holds_replies(&self) -> bool {
        self.mode.cut_holds_replies()
    }

    /// The line `file` `line`'s cut was made, `length` its timer's: the cut is made the pass after the line is shown
    /// (cutscene.rs `follow_dialogue`), where the exe makes it inside `ShowLine`.
    pub fn cut_line_shown(&mut self, file: &str, line: u32, length: f32) {
        if self.is_file(file) {
            self.mode.cut_line_shown(line, length);
        }
    }

    fn is_file(&self, file: &str) -> bool {
        self.mode.file().is_some_and(|f| f.name == file)
    }

    /// Whether a voice stopped now has its speaker's face reset at once (`StopVoice`'s cancelFade, 0x00A5D360).
    pub fn resets_face(&self) -> bool {
        self.mode.resets_face()
    }

    /// Whether the conversation's line has a voice playing at `now`.
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.mode.voice_speaking(now)
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `GameModeDialog::Update` sees it.
    pub fn cut_finished(&mut self, offer: &mut ReplyWorld<'_>, shows_continue: bool) {
        let mode = &mut self.mode;
        offer.with(|talk| mode.cut_finished(talk, shows_continue));
    }

    /// A line cut's voice started, for the line `file` `line`: it ends then.
    pub fn cut_voice_until(&mut self, file: &str, line: u32, until: f32) {
        if self.is_file(file) {
            self.mode.cut_voice_until(line, until);
        }
    }

    /// The conversation's voice began, `seconds` long, at `now`.
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        self.mode.voice_began(now, seconds);
    }

    /// A line cut with no voice of its own, for the line `file` `line`.
    pub fn cut_is_silent(&mut self, file: &str, line: u32, now: f32) {
        if self.is_file(file) {
            self.mode.cut_is_silent(line, now);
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

    /// `Conversation::MakeLineCutscene`'s release for a line's cut that was built (0x007F0960); no one where no conversation
    /// plays.
    pub fn make_line_cutscene(&mut self, stage_at_current_location: bool, speaker: u32) -> Vec<Released> {
        self.mode
            .conversation_mut()
            .map_or_else(Vec::new, |c| c.make_line_cutscene(stage_at_current_location, speaker))
    }

    /// The participants its line cuts bind and let go (cutscene.rs).
    pub fn participants_mut(&mut self) -> Option<&mut Participants> {
        self.mode.conversation_mut().map(|c| c.participants_mut())
    }

    /// The NPC line shown: the conversation's file, the line's index, the line as the install read it, and the owner.
    pub fn current_line(&self) -> Option<(String, u32, ConversationLine, u32)> {
        let line = self.mode.shown_line()?;
        let file = self.mode.file()?.name.clone();
        let l = self.source_line(line)?.clone();
        Some((file, line, l, self.mode.conversation()?.owner()))
    }

    /// Whether the line shown is staged: not a slideshow's.
    pub fn stages_line(&self) -> bool {
        self.mode.is_playing() && self.mode.stages_line()
    }

    /// Whether the line shown sets its speaker's and the camera partner's look-ats.
    pub fn sets_look_ats(&self) -> bool {
        self.mode.sets_look_ats()
    }

    /// What the conversation movie shows (`gui::tree::ConversationView`): the NPC line's text, the replies offered with their
    /// icons once they are offered (not while the line's cut holds them back). `cut_runs_on` is a line cut that does not wait
    /// on its voice (PlayUntilVo 0): it takes away an empty reply's "(Continue.)" (ShowResponses 0x00690B70 clears +0x1B4).
    #[cfg(feature = "gui")]
    pub fn shown(
        &self,
        talks: &Talks,
        held: bool,
        cut_runs_on: bool,
        _now: f32,
    ) -> Option<paragon_core::gui::tree::ConversationView> {
        let line = self.mode.shown_line()?;
        let file = self.mode.file()?;
        let npc = file.line(line)?;
        let offered = self.mode.offered() && !held;
        let waits = self.mode.continue_waits_for_click(cut_runs_on);
        Some(paragon_core::gui::tree::ConversationView {
            line: talks.text(npc.text),
            responses: self
                .mode
                .replies()
                .iter()
                .filter(|_| offered)
                .filter_map(|r| match r {
                    Reply::Continue => Some(talks.empty_reply(waits)),
                    Reply::Line(i) => file.line(*i).map(|l| talks.reply(l.text, l.icon, waits)),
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

    /// Whether the line's replies are on offer.
    pub fn offering(&self, held: bool) -> bool {
        self.mode.offering(held)
    }

    /// Whether a reply chosen now is taken by the next update.
    pub fn accepts_reply(&self, held: bool) -> bool {
        self.mode.accepts_reply(held)
    }

    /// Who speaks, the line, and the replies offered, as shown.
    pub fn view(&self, talks: &mut Talks) -> Option<(String, String, Vec<String>)> {
        let line = self.mode.shown_line()?;
        let file = self.mode.file()?;
        let npc = file.line(line)?;
        let speaker = if npc.speaker.is_empty() || npc.speaker.eq_ignore_ascii_case("OWNER") {
            self.owner_tag.clone()
        } else {
            npc.speaker.clone()
        };
        let replies = self
            .mode
            .replies()
            .iter()
            .map(|r| {
                let words = talks.text(r.line().map_or(u32::MAX, |i| file.text(i)));
                if words.is_empty() {
                    "[Continue]".to_owned()
                } else {
                    words
                }
            })
            .collect();
        Some((speaker, talks.text(npc.text), replies))
    }
}

/// Whether a line's cut holds the replies back (cutscene.rs): until its timer, the line's cut's run time less 0.3 s, or until
/// it is skipped past its last marker (0x0068DC10).
#[derive(Resource, Default)]
pub struct RepliesHeld(pub bool);

/// A line the next conversation opened opens at, its conditions not asked (the remote control's `talk` with a `line`: for
/// trying a line deep in a conversation, a line's cut).
#[derive(Resource, Default)]
pub struct OpenAt(pub Option<u32>);

/// The conversations asked and not yet started (waiting on the game-mode controller's stack with the cuts', DAOLib
/// CUTSCENES.md "Who takes it"), let go with the world they were asked in (a load, the start menu: #245), or a request asked
/// in the world left (Jowan's wake-up, asked in the mage origin's tower while the opening cutscene played) is taken in the
/// world loaded, its owner's id another object's there. That the engine's load drops the controller's waiting requests is
/// inferred (#169): a request's owner is an object of the module the load replaces.
pub fn let_go_requests(world: &mut World) {
    world.resource_mut::<ScriptWorld>().0.drop_conversations();
    world.resource_mut::<Messages<StartConversation>>().clear();
    world.resource_mut::<OpenAt>().0 = None;
}

/// The world an offer of the replies reads (`OfferReplies` 0x007F1A40 asks each reply's `IsLineAvailable`, whose conditions run
/// scripts and read plots), for the systems outside this module that offer them (cutscene.rs: a line cut's Skip and its
/// finish).
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ReplyWorld<'w> {
    talk: Option<TalkWorldParts<'w>>,
}

/// [`TalkWorld`]'s resources, each optional: an app with no install plays no conversation.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TalkWorldParts<'w> {
    install: Option<Res<'w, crate::world::level::Install>>,
    world: Option<ResMut<'w, ScriptWorld>>,
    cache: Option<ResMut<'w, crate::scripting::ScriptCache>>,
    talks: Option<Res<'w, Talks>>,
}

impl ReplyWorld<'_> {
    /// `rule` run with this world; none where a resource is missing.
    fn with<R>(&mut self, rule: impl FnOnce(&mut rules::walk::Talk<'_>) -> R) -> Option<R> {
        let parts = self.talk.as_mut()?;
        let (Some(install), Some(world), Some(cache), Some(talks)) = (
            parts.install.as_deref(),
            parts.world.as_deref_mut(),
            parts.cache.as_deref_mut(),
            parts.talks.as_deref(),
        ) else {
            return None;
        };
        let mut scripts = Installed {
            install: &install.0,
            cache,
            talks: Some(talks),
        };
        let files = InstallFiles {
            install: &install.0,
            talks,
        };
        Some(rule(&mut rules::walk::Talk {
            world: &mut world.0,
            scripts: &mut scripts,
            files: &files,
        }))
    }
}

/// The dialogue's take of the requests the controller handed over (`AcceptData` and `Enter`, core's
/// `DialogueMode::take_requests`): run by the mode's entry.
pub(super) fn take_requests(
    talk: &mut TalkWorld<'_>,
    dialogue: &mut Dialogue,
    barks: &mut crate::conversation::dialogue::barks::Barks,
    open_at: &mut Option<u32>,
) {
    let (mode, ambient) = (&mut dialogue.mode, &mut barks.0);
    talk.talk(|talk| mode.take_requests(talk, ambient, open_at));
    dialogue.follow_source(&talk.install.0);
    if let Some(owner) = dialogue.owner() {
        dialogue.owner_tag = talk.world.0.get(owner).map(|o| o.tag.clone()).unwrap_or_default();
    }
}
