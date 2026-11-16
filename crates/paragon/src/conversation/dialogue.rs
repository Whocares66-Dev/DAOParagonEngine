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

use crate::audio::{Hush, Speak, VoiceClip, VoiceSlot, Voices};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, PlotCheck, Strings};
use paragon_core::conversation::bark_seconds;
use paragon_core::conversation::participants::{Participants, Released, erase};
use paragon_core::conversation::{self as rules, Request};
use std::collections::HashSet;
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
    fn empty_reply(&self, continue_text: bool) -> (String, i32) {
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
    fn reply(&self, line: &ConversationLine, continue_text: bool) -> (String, i32) {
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

    fn text(&self, id: u32) -> String {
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

/// The conversation being played, if one is, and the dialogue mode's cancel-fade flag (`GameModeDialog` +0x2C9, `CancelFade`), which
/// lives with the mode, not the conversation: a stop of the voice after the conversation's last reply takes it too.
#[derive(Resource, Default)]
pub struct Dialogue(Option<Playing>, paragon_core::staging::CancelFade);

// Read by the remote control alone (remote.rs).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl Dialogue {
    /// Ends the conversation playing without its end (an area transition takes the party away, a load or the start menu
    /// replaces the world): its participants unfrozen, the game mode it came from back. Its end action is not run
    /// (inferred, #169: the engine deletes the conversation, so runs it, but where in the transition or the load is not
    /// read; a load's world is replaced, and with it what the action would have set).
    pub fn stop(&mut self, world: &mut World) {
        let Some(mut playing) = self.0.take() else { return };
        let install = world.resource::<crate::world::level::Install>().0.clone();
        let end = |world: &mut World, talks: Option<&Talks>, playing: &mut Playing| {
            world.resource_scope(|world, mut cache: Mut<ScriptCache>| {
                let mut scripts = Installed {
                    install: &install,
                    cache: &mut cache,
                    talks,
                };
                playing
                    .state
                    .finish(&mut world.resource_mut::<ScriptWorld>().0, &mut scripts);
            });
        };
        if world.contains_resource::<Talks>() {
            world.resource_scope(|world, talks: Mut<Talks>| end(world, Some(&talks), &mut playing));
        } else {
            end(world, None, &mut playing);
        }
    }

    pub fn is_playing(&self) -> bool {
        self.0.is_some()
    }

    /// The conversation's dialogue mode begun (+0x34, `BeginOnce` 0x007EED30, `BeginConversation` 0x006913E0 run).
    pub fn begun(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.begun)
    }

    /// The slideshow's picture for the line shown (`Conversation.Picture`): its line's texture
    /// (`ConversationLineSlideShowTexture`, 12218), empty for none (the movie keeps the one before).
    #[cfg(feature = "gui")]
    pub fn picture(&self) -> String {
        self.0
            .as_ref()
            .and_then(|p| line(&p.conversation, p.line))
            .map(|l| l.slideshow.clone())
            .unwrap_or_default()
    }

    /// The object speaking the line shown, as resolved (an inactive speaker's line is the owner's).
    pub fn speaker(&self, world: &ScriptWorld) -> Option<u32> {
        let playing = self.0.as_ref()?;
        let l = line(&playing.conversation, playing.line)?;
        Some(rules::speaker_of(&world.0, playing.owner, &l.speaker))
    }

    /// The conversation's owner (dialog +0x170, the conversation's +0x28).
    pub fn owner(&self) -> Option<u32> {
        self.0.as_ref().map(|p| p.owner)
    }

    /// A Skip while a line's cut plays (cutscene.rs, whose player `seek` asks for its next skip marker;
    /// `HandleMessage_SkipDialogMessage` 0x0068DC10, core's `Playing::handle_message_skip_dialog_message`, which offers the
    /// replies with `offer`'s world). None without a conversation.
    pub fn cut_skipped(
        &mut self,
        offer: &mut ReplyWorld<'_>,
        seek: &mut dyn FnMut() -> bool,
    ) -> Option<rules::playing::SkipDialog> {
        let playing = self.0.as_mut()?;
        let fade = &mut self.1;
        offer.with(playing, |state, run, lines| {
            state.handle_message_skip_dialog_message(run, lines, fade, Some(seek))
        })
    }

    /// Whether the line's cut holds its replies back (core's `Playing::cut_holds_replies`).
    pub fn cut_holds_replies(&self) -> bool {
        self.0.as_ref().is_some_and(|p| {
            let shown = line(&p.conversation, p.line).map(LineRef::new);
            p.state.cut_holds_replies(shown.as_ref())
        })
    }

    /// The line `file` `line`'s cut was made (core's `Playing::cut_line_shown`). The cut is made the pass after the line is
    /// shown (cutscene.rs `follow_dialogue`), where the exe makes it inside `ShowLine`.
    pub fn cut_line_shown(&mut self, file: &str, line: u32, length: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.state.cut_line_shown(length);
        }
    }

    /// Whether a voice stopped now has its speaker's face reset at once (`StopVoice`'s cancelFade, 0x00A5D360).
    pub fn resets_face(&self) -> bool {
        self.1.resets_face()
    }

    /// Whether the conversation's line has a voice playing at `now` (core's `Playing::voice_speaking`).
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.voice_speaking(now))
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `GameModeDialog::Update` sees it (core's
    /// `Playing::cut_finished`, which offers the replies with `offer`'s world).
    pub fn cut_finished(&mut self, offer: &mut ReplyWorld<'_>, shows_continue: bool) {
        if let Some(p) = self.0.as_mut() {
            offer.with(p, |state, run, lines| state.cut_finished(run, lines, shows_continue));
        }
    }

    /// A line cut's voice started, for the line `file` `line`: it ends then. The movie's OnNPCLineFinished comes at that end
    /// (ActionSpeakLine's update, 0x007CFC69), and where the replies have not come by then (the line's timer, RunTime - 0.3 s,
    /// ShowResponses 0x00690B70) the movie never shows the line (Conversation.as, OnNPCLineFinished, HasResponses).
    pub fn cut_voice_until(&mut self, file: &str, line: u32, until: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.voice_until = Some(until);
        }
    }

    /// The conversation's voice began, `seconds` long, at `now` (core's `Playing::voice_began`; pending by
    /// [`Self::cut_voice_until`] or a line's own).
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        if let Some(p) = self.0.as_mut() {
            p.state.voice_began(now, seconds);
        }
    }

    /// A line cut with no voice of its own (core's `Playing::cut_is_silent`), for the line `file` `line`.
    pub fn cut_is_silent(&mut self, file: &str, line: u32, now: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.state.cut_is_silent(now);
        }
    }

    /// The conversation's camera offset (+0x80): what the last line's cut left, which the next one begins with
    /// (`MakeLineCutscene` 0x007F0B19) and fades away over its first 3 s.
    pub fn camera_offset(&self) -> Vec3 {
        self.0.as_ref().map_or(Vec3::ZERO, |p| p.camera_offset.glam())
    }

    pub fn set_camera_offset(&mut self, offset: Vec3) {
        if let Some(p) = self.0.as_mut() {
            p.camera_offset = offset.core();
        }
    }

    /// The creatures its line cuts have bound now.
    pub fn bound_objects(&self) -> Vec<u32> {
        self.0.as_ref().map_or_else(Vec::new, |p| p.participants.bound_ids())
    }

    /// `Conversation::MakeLineCutscene`'s release for a line's cut that was built (0x007F0960, core's
    /// `Playing::make_line_cutscene`); no one where no conversation plays.
    pub fn make_line_cutscene(&mut self, stage_at_current_location: bool, speaker: u32) -> Vec<Released> {
        self.0.as_mut().map_or_else(Vec::new, |p| {
            p.state.make_line_cutscene(stage_at_current_location, speaker)
        })
    }

    /// The participants its line cuts bind and let go (cutscene.rs).
    pub fn participants_mut(&mut self) -> Option<&mut Participants> {
        self.0.as_mut().map(|p| &mut p.state.participants)
    }

    /// The NPC line shown: the conversation's file, the line's index, the line, and the owner.
    pub fn current_line(&self) -> Option<(String, u32, ConversationLine, u32)> {
        let playing = self.0.as_ref()?;
        let l = line(&playing.conversation, playing.line)?.clone();
        Some((playing.file.clone(), playing.line, l, playing.owner))
    }

    /// Whether the line shown is staged (core's `Playing::stages_line`): not a slideshow's.
    pub fn stages_line(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.stages_line())
    }

    /// Whether the line shown sets its speaker's and the camera partner's look-ats (core's `Playing::sets_look_ats`).
    pub fn sets_look_ats(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| line(&p.conversation, p.line).is_some_and(|l| p.state.sets_look_ats(&LineRef::new(l))))
    }

    /// What the conversation movie shows (`gui_tree::ConversationView`): the NPC line's text, the replies offered with their
    /// icons, whether they are offered yet (not while the line's cut holds them back). `cut_runs_on` is a line cut that
    /// does not wait on its voice (PlayUntilVo 0): it takes away an empty reply's "(Continue.)" (ShowResponses 0x00690B70
    /// clears +0x1B4).
    #[cfg(feature = "gui")]
    pub fn shown(
        &self,
        talks: &Talks,
        held: bool,
        cut_runs_on: bool,
        _now: f32,
    ) -> Option<paragon_core::gui_tree::ConversationView> {
        let playing = self.0.as_ref()?;
        let npc = line(&playing.conversation, playing.line)?;
        let offered = playing.timer.offered() && !held;
        // OfferReplies (0x007F1E19) passes the NPC line's NoVOIngame as +0x1B4.
        let continue_text = rules::show_responses_continue(npc.no_vo_in_game, cut_runs_on.then_some(false));
        Some(paragon_core::gui_tree::ConversationView {
            line: talks.text(npc.text),
            responses: playing
                .replies
                .iter()
                .filter(|_| offered)
                .filter_map(|r| {
                    if *r == rules::NO_REPLY {
                        // The vector's -1: an empty response (`ShowResponses` 0x00690B70's second loop).
                        Some(talks.empty_reply(continue_text))
                    } else {
                        line(&playing.conversation, *r).map(|l| talks.reply(l, continue_text))
                    }
                })
                .collect(),
            ready: offered,
            has_voice: playing.spoken,
            voice_over: playing.voice_over,
            picture: if playing.slideshow {
                self.picture()
            } else {
                String::new()
            },
            slideshow: playing.slideshow,
        })
    }

    /// Whether the line's replies are on offer: past the line's offer time, not held back by its cut. In the game they are
    /// not shown before, so there is nothing to choose.
    pub fn offering(&self, held: bool) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.offering(held))
    }

    /// Whether a reply chosen now is taken by the next update (core's `Playing::accepts_reply`): on offer, and the lockout
    /// after a continue taken not running (0x0068D0A6).
    pub fn accepts_reply(&self, held: bool) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.accepts_reply(held))
    }

    /// Who speaks, the line, and the replies offered, as shown.
    pub fn view(&self, talks: &mut Talks) -> Option<(String, String, Vec<String>)> {
        let playing = self.0.as_ref()?;
        let npc = line(&playing.conversation, playing.line)?;
        let speaker = if npc.speaker.is_empty() || npc.speaker.eq_ignore_ascii_case("OWNER") {
            playing.owner_tag.clone()
        } else {
            npc.speaker.clone()
        };
        let replies = playing
            .replies
            .iter()
            .map(|r| {
                let words = talks.text(line(&playing.conversation, *r).map_or(u32::MAX, |l| l.text));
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

/// Whether a line's cut holds the replies back (cutscene.rs): until its timer, the line's cut's run
/// time less 0.3 s, or until it is skipped past its last marker (0x0068DC10).
#[derive(Resource, Default)]
pub struct RepliesHeld(pub bool);

/// A line the next conversation opened opens at, its conditions not asked (the remote control's
/// `talk` with a `line`: for trying a line deep in a conversation, a line's cut).
#[derive(Resource, Default)]
pub struct OpenAt(pub Option<u32>);

/// The conversations asked and not yet started (waiting on the game-mode controller's stack with the cuts', DAOLib
/// CUTSCENES.md "Who takes it"), let go with the world they were asked in (a load, the start menu: #245), or a request
/// asked in the world left (Jowan's wake-up, asked in the mage origin's tower while the opening cutscene played) is
/// taken in the world loaded, its owner's id another object's there.
/// That the engine's load drops the controller's waiting requests is inferred (#169): a request's owner is an object of
/// the module the load replaces.
pub fn let_go_requests(world: &mut World) {
    world.resource_mut::<ScriptWorld>().0.drop_conversations();
    world.resource_mut::<Messages<StartConversation>>().clear();
    world.resource_mut::<OpenAt>().0 = None;
}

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

struct Playing {
    /// What the conversation's rules keep of it (core's `conversation::playing::Playing`): the line shown and its replies,
    /// the line's timer, the voice's end, the participants.
    state: rules::playing::Playing,
    conversation: Conversation,
    /// Its end action (ConversationEnd, 12003), run as it goes (`close`).
    end: PlotCheck,
}

impl std::ops::Deref for Playing {
    type Target = rules::playing::Playing;
    fn deref(&self) -> &rules::playing::Playing {
        &self.state
    }
}

impl std::ops::DerefMut for Playing {
    fn deref_mut(&mut self) -> &mut rules::playing::Playing {
        &mut self.state
    }
}

impl Playing {
    /// A conversation taken by the mode (`GameModeDialog::AcceptData` 0x0068FDA0), at its opening line, before its enter plays
    /// it.
    fn new(
        owner: u32,
        owner_tag: &str,
        file: &str,
        conversation: Conversation,
        line: u32,
        once: HashSet<u32>,
        slideshow: bool,
        end: PlotCheck,
    ) -> Self {
        Self {
            state: rules::playing::Playing::new(owner, owner_tag, file, line, once, slideshow),
            conversation,
            end,
        }
    }

    /// Whether the first reply offered is the empty "continue", by the talk tables (core's `Playing::first_reply_empty`).
    fn first_reply_empty(&self, talks: &Talks) -> bool {
        self.state
            .first_reply_empty(&lines_of(&self.conversation), &|id| talks.text(id).is_empty())
    }
}

/// The conversation's end action (ConversationEnd, 12003): ConversationFile's EndScript (0x007EF010), EndScriptParameter
/// (0x007EF290), EndPlotGuid (0x007EEF90), EndPlotFlag (0x007EF190) and EndPlotTest (0x007EF210), the five fields a line's
/// action has, so run as one (`run_action`). With no 12003 struct: no script, no plot, flag 0, the test true, the
/// parameter 0 (0x007EF001, 0x007EF081, 0x007EF27F); a missing script is taken as empty (the engine reads a null there,
/// 0x007EF05B). Core's `ConversationFile::End()` (DAOLib #288) gives them with those defaults, through the shim.
fn end_action(conversation: &Conversation) -> PlotCheck {
    conversation.end.clone()
}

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

/// A step of the dialogue mode's entry the world cannot take itself (`BeginConversation` 0x006913E0, `paragon_core::staging::entry_steps`):
/// the creature's movement controller and its animation.
#[derive(Message)]
struct EntryAct {
    object: u32,
    step: paragon_core::staging::EntryStep,
}

/// The entry's steps done, in the order they came: the controlled creature's controller to state 0 (`MovementController::SetState(0)`
/// 0x00A63800, whose animation controller plays its own stop, `Walker::drop_walk`), the owner idle at once (`MovementController::
/// HardStop` 0x00A63AF0, [`hard_stop`](crate::scripting::performer::hard_stop), which also cuts the clips), the owner in its pause with the weight jumping (blend -1.0), then turned on its feet toward the
/// partner (`SetDesiredFacing` 0x00A638B0: the standing turn, no snap, walk.rs plays it).
fn entry_acts(
    mut commands: Commands,
    mut acts: MessageReader<EntryAct>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRowNow>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut crate::scripting::performer::Performer,
        &mut crate::world::level::Walker,
    )>,
) {
    use paragon_core::staging::EntryStep;
    for act in acts.read() {
        match act.step {
            EntryStep::PlayPause => {
                rows.write(crate::scripting::performer::PlayRowNow {
                    object: act.object,
                    row: 1,
                });
            }
            EntryStep::StopControlled | EntryStep::HardStop | EntryStep::Face(_) => {
                let Some((entity, _, mut performer, mut walker)) = creatures.iter_mut().find(|c| c.1.0 == act.object)
                else {
                    continue;
                };
                match act.step {
                    EntryStep::Face(way) => walker.turning = Some(way),
                    // `MovementController::SetState(0)` alone (0x006913E0, step 5): the controller idle with its target and speed
                    // zeroed, and the animation controller told, which plays its own stop; no clip is cut (`Walker::drop_walk`).
                    EntryStep::StopControlled => {
                        crate::scripting::performer::state_zero(&mut performer, &mut walker);
                    }
                    _ => crate::scripting::performer::hard_stop(&mut commands, entity, &mut performer, &mut walker),
                }
            }
            // The world's: done where the conversation starts.
            EntryStep::ClearCommands => {}
        }
    }
}

#[derive(Component)]
struct DialogueText;

/// Present when the game's conversation movie is played: the placeholder's text is not drawn.
#[derive(Resource)]
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub struct RealConversation;

/// "(Continue.)": an empty reply's text after a line with no voice in game (AddResponse 0x00690ABC).
#[cfg(feature = "gui")]
const CONTINUE: u32 = 181162;

/// A bark under way: its text over its speaker, the line shown and when it ends.
#[derive(Component)]
pub(crate) struct Bark {
    /// Its entry in the ambient manager (`AmbientDialogEntry`, `paragon_core::conversation::BarkEntry`): the owner, the
    /// speaker, the conversation's name, the line's text, the seconds left of the line, and whether the speaker's animation
    /// reverts at the line's end; what a save keeps of it (list 16530).
    entry: rules::BarkEntry,
    /// Its conversation's other party (`Conversation` +0x2C, core's `Playing::other`): who listens to a line with no
    /// listener of its own (`LineListener` 0x007F02F0), and whose look-at the entry's end clears with the owner's.
    other: u32,
    owner_tag: String,
    conversation: Conversation,
    line: u32,
    /// The line is voiced: the floaty layer shows a voiced line's text only with the subtitles above 1 (PlayLine 0x006FE4A0).
    voiced: bool,
    /// The lines spoken that show once in a conversation (Visibility 1).
    once: HashSet<u32>,
    /// Its conversation's end action, run as the bark goes (finished or replaced).
    end: PlotCheck,
    /// Its conversation's participants (`Conversation` +0x70): the owner and each line's speaker, which `Clear` and `Arm`
    /// match an entry by (`rules::bark_of`).
    participants: Vec<u32>,
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl Bark {
    /// The line spoken, its speaker, and whether it is voiced: what the floaty layer shows of it (floaty.rs).
    pub(crate) fn line(&self) -> u32 {
        self.line
    }

    pub(crate) fn speaker(&self) -> u32 {
        self.entry.speaker
    }

    pub(crate) fn voiced(&self) -> bool {
        self.voiced
    }

    /// The two whose look-ats its entry's end clears (`EndEntry` 0x006FF020): the entry's key, its conversation's owner
    /// (0x006FF0F3), and the conversation's other party (+0x2C, 0x006FF115).
    fn look_ats(&self) -> (u32, u32) {
        (self.entry.owner, self.other)
    }

    /// `PlayLine`'s look-ats (0x006FE4A0 at 0x006FE7CB) for its line `l` spoken by `speaker`: the listener `RequestLine` was
    /// given (`LineListener` 0x007F02F0 at 0x007F2085: the line's Listener tag resolved against the owner, else the
    /// conversation's other party), and the two turned to each other (core's `play_line_look_ats`).
    fn play_line_look_ats(world: &mut paragon_core::World, owner: u32, other: u32, speaker: u32, l: &ConversationLine) {
        let listener = rules::listener_of(world, owner, &l.listener, other);
        rules::play_line_look_ats(world, speaker, listener);
    }
}

/// A condition or action as the core's rules read it.
struct CheckRef<'a>(&'a PlotCheck);

impl rules::Check for CheckRef<'_> {
    fn plot(&self) -> &str {
        &self.0.plot
    }
    fn flag(&self) -> i32 {
        self.0.flag
    }
    fn test(&self) -> u8 {
        self.0.test
    }
    fn script(&self) -> &str {
        &self.0.script
    }
    fn parameter(&self) -> i32 {
        self.0.parameter
    }
}

/// A line as the core's rules read it (`paragon_core::conversation::Line`).
struct LineRef<'a> {
    line: &'a ConversationLine,
    condition: CheckRef<'a>,
    action: CheckRef<'a>,
}

impl<'a> LineRef<'a> {
    fn new(line: &'a ConversationLine) -> Self {
        Self {
            line,
            condition: CheckRef(&line.condition),
            action: CheckRef(&line.action),
        }
    }
}

impl<'a> rules::Line for LineRef<'a> {
    type Check = CheckRef<'a>;
    fn is_player(&self) -> bool {
        self.line.player
    }
    fn speaker(&self) -> &str {
        &self.line.speaker
    }
    fn text(&self) -> u32 {
        self.line.text
    }
    fn ambient(&self) -> bool {
        self.line.ambient
    }
    fn visibility(&self) -> i32 {
        self.line.visibility
    }
    fn condition(&self) -> &CheckRef<'a> {
        &self.condition
    }
    fn action(&self) -> &CheckRef<'a> {
        &self.action
    }
    fn children(&self) -> &[u32] {
        &self.line.children
    }
    fn fast_path(&self) -> bool {
        self.line.fast_path
    }
    fn skip(&self) -> bool {
        self.line.skip
    }
    fn has_cutscene(&self) -> bool {
        self.line.cutscene
    }
    fn switches(&self) -> &[(String, i32)] {
        &self.line.switches
    }
}

/// A conversation's lines as the core's rules read them, by index.
fn lines_of(c: &Conversation) -> Vec<Option<LineRef<'_>>> {
    c.lines.iter().map(|l| l.as_ref().map(LineRef::new)).collect()
}

/// A line's voice, unless it is the player's or marked to play without one in the game.
fn voice_of(voices: &Voices, world: &ScriptWorld, c: &Conversation, l: &ConversationLine) -> Option<VoiceClip> {
    if l.no_vo_in_game || l.player {
        return None;
    }
    let female = rules::playing::voice_female(&world.0); // ShowLine's CALL to BuildVoiceOverName, 0x0068E89C
    voices.voice(&c.voice_bank, l.text, female)
}

/// A line's switches of one time, its start or after it (`paragon_core::conversation::switch`).
fn switch(world: &mut ScriptWorld, owner: u32, l: &ConversationLine, at_start: bool) {
    rules::switch(&mut world.0, owner, &LineRef::new(l), at_start);
}

/// The app's runner as the core's rules take it (`paragon_core::conversation::playing::Run`): the talk tables say whether a
/// string is empty, and the count of lines passed over comes back.
fn with_run<R>(run: &mut Runner<'_>, rule: impl FnOnce(&mut rules::playing::Run<'_>) -> R) -> R {
    let talks = run.talks;
    let text_empty = |id: u32| talks.text(id).is_empty();
    let mut core = rules::playing::Run {
        world: &mut run.world.0,
        scripts: &mut *run.scripts,
        text_empty: &text_empty,
        owner: run.owner,
        passed: run.passed,
    };
    let answer = rule(&mut core);
    run.passed = core.passed;
    answer
}

/// The world an offer of the replies reads (`OfferReplies` 0x007F1A40 asks each reply's `IsLineAvailable`, whose conditions
/// run scripts and read plots), for the systems outside this module that offer them (cutscene.rs: a line cut's Skip and its
/// finish).
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ReplyWorld<'w> {
    install: Option<Res<'w, crate::world::level::Install>>,
    world: Option<ResMut<'w, ScriptWorld>>,
    cache: Option<ResMut<'w, ScriptCache>>,
    talks: Option<Res<'w, Talks>>,
}

impl ReplyWorld<'_> {
    /// `rule` run on the conversation's rules with its lines and this world; none where a resource is missing (an app with no
    /// install, which plays no conversation).
    fn with<R>(
        &mut self,
        playing: &mut Playing,
        rule: impl FnOnce(&mut rules::playing::Playing, &mut rules::playing::Run<'_>, &[Option<LineRef<'_>>]) -> R,
    ) -> Option<R> {
        let (Some(install), Some(world), Some(cache), Some(talks)) = (
            self.install.as_deref(),
            self.world.as_deref_mut(),
            self.cache.as_deref_mut(),
            self.talks.as_deref(),
        ) else {
            return None;
        };
        let mut scripts = Installed {
            install: &install.0,
            cache,
            talks: Some(talks),
        };
        let mut run = Runner {
            world,
            scripts: &mut scripts,
            talks,
            owner: playing.state.owner,
            passed: playing.state.passed,
        };
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        Some(with_run(&mut run, |run| rule(state, run, &lines)))
    }
}

/// A dialogue gone (core's `Playing::close`: the mode's leave deletes the conversation, `~Conversation` 0x007F0F50): its end
/// action run, its participants released, dialogue mode left.
fn close(run: &mut Runner<'_>, playing: &mut Playing) {
    let end = CheckRef(&playing.end);
    let state = &mut playing.state;
    with_run(run, |run| state.close(run, &end));
}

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

/// A conversation's voice began to sound (its speaker's face started it, 0x00850FB0, or no face did): the line's voice ends its
/// length after, where the line was waiting for it to begin.
fn voice_began(mut began: MessageReader<crate::audio::VoiceBegan>, mut dialogue: ResMut<Dialogue>, time: Res<Time>) {
    for b in began.read().filter(|b| b.slot == VoiceSlot::Conversation) {
        dialogue.voice_began(time.elapsed_secs(), b.seconds);
    }
}

/// The talk tables' order follows the gender last set: the hero's, or the party leader's after `SetPartyLeader` (`Talks::set_female`).
fn talk_tables_follow_hero(world: Option<Res<ScriptWorld>>, talks: Res<Talks>) {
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

fn setup_text(mut commands: Commands) {
    // The interface on a camera of its own, drawn over the frame after it is finished: the
    // vanilla path's colour grade (a full-screen pass) would otherwise draw over it. The vanilla
    // camera's frame is an 8-bit gamma texture of its own (frame_space.rs), so this camera has a texture
    // of its own too, which it clears to nothing each frame (not left as it was) and Bevy
    // blends over the frame.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        IsDefaultUiCamera,
    ));
    commands.spawn((
        DialogueText,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(20.0),
            ..default()
        },
        TextColor(Color::srgb(0.95, 0.92, 0.85)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(15.0),
            right: Val::Percent(15.0),
            bottom: Val::Px(40.0),
            padding: UiRect::all(Val::Px(12.0)),
            ..default()
        },
    ));
}

/// The install's scripts and plots.
pub(crate) struct Installed<'a> {
    pub install: &'a daolib_sys::Index,
    pub cache: &'a mut ScriptCache,
    pub talks: Option<&'a Talks>,
}

impl rules::Scripts for Installed<'_> {
    fn run(&mut self, world: &mut paragon_core::World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        let ran = crate::scripting::run_now_in(world, self.install, self.cache, self.talks, name, owner);
        if let Err(e) = &ran {
            warn!("conversation script {name}: {e}");
        }
        ran
    }

    fn plot_flag(&mut self, world: &mut paragon_core::World, plot: &str, flag: i32, owner: u32) -> bool {
        crate::scripting::plots::plot_flag(world, self.install, self.cache, self.talks, plot, flag, owner)
    }

    fn set_plot_flag(&mut self, world: &mut paragon_core::World, plot: &str, flag: i32, value: bool, owner: u32) {
        crate::scripting::plots::set_plot_flag(world, self.install, self.cache, self.talks, plot, flag, value, owner);
    }

    fn release_look_at(&mut self, world: &mut paragon_core::World, creature: u32) -> Option<rules::ReleaseShown> {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            f.release_look_at(creature, None)
        })
    }

    fn deliver_now(&mut self, world: &mut paragon_core::World, receiver: u32, event: paragon_core::EventData) {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            f.run_event_script(receiver, event) // DeliverNow's ProcessEvent, 0x0064ADD0
        });
    }
}

/// What the conditions and actions run with: the world, the scripts, the talk tables, and the owner.
struct Runner<'a> {
    world: &'a mut ScriptWorld,
    scripts: &'a mut dyn rules::Scripts,
    talks: &'a Talks,
    owner: u32,
    /// The conversation's count of lines passed over in a row (+0x90): IsLineAvailable fails from 1000.
    passed: u32,
}

impl Runner<'_> {
    /// The same, for another conversation's owner (a bark cleared by another's start).
    fn for_owner(&mut self, owner: u32) -> Runner<'_> {
        Runner {
            world: self.world,
            scripts: self.scripts,
            talks: self.talks,
            owner,
            passed: 0,
        }
    }
}

/// A conversation's action (`RunAction` 0x007EEDC0, `paragon_core::conversation::run_action`): a line's, a reply's, the end's.
/// It answers whether the script could be run. A run's unbalanced stack (RunScript's 0 at 0x00A32058..0x00A32087) is not
/// told apart: Paragon's machine answers such a run as run (inferred, #169).
fn run_action(run: &mut Runner<'_>, check: &PlotCheck, ambient: bool) -> bool {
    rules::run_action(
        &mut run.world.0,
        &mut *run.scripts,
        run.owner,
        &CheckRef(check),
        ambient,
    )
}

fn line(c: &Conversation, i: u32) -> Option<&ConversationLine> {
    c.lines.get(i as usize).and_then(Option::as_ref)
}

/// A line spoken, kept if its Visibility shows it once (`paragon_core::conversation::spoken`).
fn spoken(world: &mut ScriptWorld, once: &mut HashSet<u32>, i: u32, l: &ConversationLine) {
    rules::spoken(&mut world.0, once, i, &LineRef::new(l));
}

/// `Conversation::Advance` (0x007F1910) from the NPC line `cur`, by the reply taken or none (−1): the NPC line it plays
/// next, or none where it answers false (the caller ends the conversation: TakeReply's MarkFinished 0x0068DBD5, the
/// ambient manager's end of the bark):
/// 1. `cur`'s switches after it (phase 1, 0x007F0620(cur, 1) at 0x007F1939);
/// 2. no reply, not ambient: `cur`'s own NPC children are searched (0x007F197E → 0x007F199F), no reply acted;
///    no reply, ambient: its first available reply child (FirstAvailableReply 0x007F11F0) taken, none answering false,
///    and Advance starts again (0x007F1974 → 0x007F1920) with `cur` unchanged, so its switches after it apply twice;
/// 3. a reply: recorded as spoken (Visibility 2 then 1, 0x007F1700, 0x007F1640), then its action; one that cannot be run
///    answers false at once (0x007F199D), what was recorded staying recorded;
/// 4. the first available NPC child of the reply (FirstAvailable 0x007F1100 at 0x007F19B9), which the caller plays.
///
/// The reply's own switches, at its start and after it, are Paragon's earlier reading (the replies' phases), not placed
/// by conv-4: here about its action, the after ones run even where the action fails (inferred, #169).
fn advance(
    run: &mut Runner<'_>,
    c: &Conversation,
    once: &mut HashSet<u32>,
    cur: u32,
    reply: Option<u32>,
    ambient: bool,
) -> Option<u32> {
    rules::advance(
        &mut run.world.0,
        &mut *run.scripts,
        run.owner,
        &lines_of(c),
        once,
        run.passed,
        cur,
        reply,
        ambient,
    )
}

/// Shows an NPC line and goes on past the ones not shown (core's `Playing::arrive`: `PlayLine` 0x007F1EF0 and OfferReplies'
/// pass-through, 0x007F1E78). False ends the conversation. A line that made the conversation ambient stops here: it goes
/// on as a bark (`Playing::ambient`, the caller's to hand over).
fn arrive(run: &mut Runner<'_>, playing: &mut Playing, npc: u32, barks: &mut dyn ClearBarks) -> bool {
    let lines = lines_of(&playing.conversation);
    let state = &mut playing.state;
    with_run(run, |run| state.arrive(run, &lines, npc, barks))
}

/// Its ambient clears are what ClearAmbientDialogs (0x006510F0) asked: `Clear` 0x006FF8E0 ends each bark the creature is in.
fn start(
    mut commands: Commands,
    mut starts: MessageReader<StartConversation>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut dialogue: ResMut<Dialogue>,
    barks: Query<(Entity, &Bark)>,
    mut bark_voice: BarkVoice,
    mut open_at: ResMut<OpenAt>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRow>,
    mut entry: MessageWriter<EntryAct>,
    mut tags: Local<Vec<(String, String)>>,
) {
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    // The game-mode queue (0x00641220 inserts at the front, 0x00640C60 takes the back): first in, first out, and a
    // dialogue request waits while one is pending or playing (0x00640C80); its start line is chosen when it is taken
    // (Conversation::Start, 0x007F2210), with none that passes, or an ambient one, it is dropped and the next is taken.
    // DAOLib 56d70f6: dev/TURN_BASED.md:538 ("A second conversation waits for the first, and is tested again then"),
    // the first-in-first-out correction at TURN_BASED.md:485 and CUTSCENES.md:288. Sloth asks twice because the first
    // line's action clears SLOTH_SURRENDERS, whose SET case (bhm600pt_harrowing) calls UT_Talk again.
    // The request goes on the controller's one stack with the cuts' (World::ask_conversation): a script's cutscene or a
    // conversation takes no request until it ends (DAOLib dev/CUTSCENES.md "Who takes it"), so it waits there, and the
    // take hands it back here when it comes to it, mode unchanged until its start is accepted.
    for s in starts.read() {
        world.0.ask_conversation(paragon_core::ConversationRequest {
            owner: s.owner,
            other: s.other,
            tag: s.tag.clone(),
            file: s.file.clone(),
            forced: s.forced,
        });
    }
    // Barks ended this frame (their despawns wait for the frame's end), so none has its end action run twice.
    let mut ended = HashSet::new();
    while dialogue.0.is_none() {
        let Some(s) = world.0.conversation.take() else { break };
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner: s.owner,
            passed: 0,
        };
        let file = s.file.strip_suffix(".dlg").unwrap_or(&s.file);
        // `Conversation::Open` (0x007EF310): no name, no resource, or no conversation header opens nothing.
        let Some(bytes) = rules::open(&s.file, |resource| install.0.read(resource).ok()) else {
            warn!("conversation {file:?}: does not open (no name, no resource or no conversation header)");
            run.world.0.refuse_conversation();
            continue;
        };
        let conversation = match Conversation::parse(&bytes) {
            Ok(c) => c,
            Err(e) => {
                warn!("conversation {file}: {e}");
                run.world.0.refuse_conversation();
                continue;
            }
        };
        let end_of = end_action(&conversation);
        let mut once = HashSet::new();
        // Conversation::Start (0x007F2210) through AcceptData (0x0068FDA0): the probe finds the opening line
        // (`paragon_core::conversation::probe_start`), the lines it passes over spoken on the way. Refused (no start line,
        // a failed action, or worded replies under a line passed over), the conversation is deleted and its end action runs
        // (a forced one's enter plays no line either: `PlayStartLine` fails and the mode ends at once).
        let probe = match open_at.0.take() {
            Some(at) => rules::StartProbe::Opening(at),
            None => {
                let starts = conversation.starts.clone();
                rules::probe_start(
                    &mut run.world.0,
                    &mut *run.scripts,
                    s.owner,
                    &lines_of(&conversation),
                    &starts,
                    &mut once,
                    &mut run.passed,
                    |t| talks.text(t).is_empty(),
                )
            }
        };
        let start = match probe {
            rules::StartProbe::Opening(first) => Some(first),
            rules::StartProbe::Refused if !s.forced => {
                info!("conversation {file}: refused at its start");
                run_action(&mut run, &end_of, false);
                run.world.0.refuse_conversation();
                continue;
            }
            // Forced (a slideshow's): accepted all the same (0x0068FDE3), with no start line (+0x3C -1), so the enter's
            // PlayStartLine fails (0x007F2447).
            rules::StartProbe::Refused => {
                info!("slideshow {file}: no start line");
                None
            }
        };
        // An ambient opening plays as a bark and refuses dialogue mode (`Start` answers !IsLineAmbient, 0x007F2342; DAOLib
        // 034173c: PLOTS.md:35 and TURN_BASED.md:538, where the surrender asks twice and the second plays as a bark), so the
        // next request is taken at once. A forced one (the slideshow's) is accepted all the same (0x0068FDE3), and its enter's
        // line then makes it ambient (`show_line`). Either way the start line is played (`PlayStartLine` 0x007F2370, core's
        // `Playing::play_start_line`): by the mode's enter (0x0068FE81) once the mode is entered, or by `AcceptData` itself
        // (0x0068FDF1) before it refuses the mode (+0x2BC, 0x0068FE2C).
        let ambient_opening =
            start.is_some_and(|first| !s.forced && line(&conversation, first).is_some_and(|l| l.ambient));
        let mut playing = Playing::new(
            s.owner,
            &s.tag,
            file,
            conversation,
            start.unwrap_or(0),
            once,
            s.forced,
            end_of,
        );
        playing.state.other = s.other; // `Conversation::Open`, 0x007EF358
        if !ambient_opening {
            // Dialogue mode (4), forced, as the engine's own switch is. A start line that fails ends the mode at once (Enter
            // 0x0068FE40: +0x2BC), and the next take leaves it, which deletes the conversation (its end action, `close`).
            run.world.0.enter_conversation();
        }
        let going_on = {
            let mut clearer = BarkClearer {
                commands: &mut commands,
                voice: &mut bark_voice,
                barks: &barks,
                ended: &mut ended,
            };
            let lines = lines_of(&playing.conversation);
            let state = &mut playing.state;
            with_run(&mut run, |run| state.play_start_line(run, &lines, start, &mut clearer))
        };
        let bark = if ambient_opening {
            // The opening line made it ambient (`PlayLine`'s ambient switch): not the mode's, so its participants are not
            // frozen, and it is handed to the ambient manager with the line's switches done.
            run.world.0.refuse_conversation();
            erase(&mut run.world.0, &playing.participants.ids());
            BarkStart {
                owner: s.owner,
                other: playing.state.other,
                owner_tag: s.tag.clone(),
                file: playing.state.file,
                conversation: playing.conversation,
                line: playing.state.line,
                once: playing.state.once,
                end: playing.end,
                act: false,
                participants: playing.state.participants.ids(),
            }
        } else {
            if !going_on {
                close(&mut run, &mut playing);
                continue;
            }
            if playing.begin_due {
                playing.begin_due = false;
                // The rest of the mode's begin (BeginConversation 0x006913E0): the controlled creature stops, and the owner's
                // commands are cleared, it plays its pause, stops and turns to the camera partner.
                let controlled = paragon_core::controlled(&run.world.0);
                let hero = run.world.0.hero();
                let partner =
                    paragon_core::staging::partner_is(controlled, s.owner, hero, paragon_core::OBJECT_INVALID);
                let at = |id: u32| {
                    run.world
                        .0
                        .get(id)
                        .filter(|o| o.kind == paragon_core::ObjectType::Creature)
                        .map(|o| o.position)
                };
                let steps =
                    paragon_core::staging::entry_steps(run.world.0.get(controlled).is_some(), at(s.owner), at(partner));
                for step in steps {
                    match step {
                        paragon_core::staging::EntryStep::StopControlled => {
                            entry.write(EntryAct {
                                object: controlled,
                                step,
                            });
                        }
                        paragon_core::staging::EntryStep::ClearCommands => run.world.0.clear_all_commands(s.owner),
                        _ => {
                            entry.write(EntryAct { object: s.owner, step });
                        }
                    }
                }
            }
            if playing.ambient {
                // The start line made it ambient (a forced conversation's): dialogue mode left without deleting it
                // (EndConversation 0x0068F640), its participants no longer frozen, and handed to the ambient manager.
                erase(&mut run.world.0, &playing.participants.ids());
                run.world.0.leave_dialogue();
                BarkStart {
                    owner: s.owner,
                    other: playing.state.other,
                    owner_tag: s.tag.clone(),
                    file: playing.state.file,
                    conversation: playing.conversation,
                    line: playing.state.line,
                    once: playing.state.once,
                    end: playing.end,
                    act: false,
                    participants: playing.state.participants.ids(),
                }
            } else {
                info!("conversation {file} with {}", s.tag);
                dialogue.1.enter();
                dialogue.0 = Some(playing);
                continue;
            }
        };

        info!("bark {file} by {}", s.tag);
        let mut out = BarkOut {
            commands: &mut commands,
            voice: &mut bark_voice,
            voices: &voices,
            speak: &mut speak,
            rows: &mut rows,
            tags: &tags,
        };
        begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
    }
}

/// A conversation handed to the ambient manager (StartAmbient 0x006FF9E0): its owner, the line it is at, and whether
/// that line's switches and action are still to be done (a saved bark's line, restored by `Update` 0x006FF570 through
/// `PlayStartLine` 0x007F2370; a line reached in PlayLine, the opening one included, has had them).
struct BarkStart {
    owner: u32,
    /// Its conversation's other party (+0x2C, core's `Playing::other`).
    other: u32,
    owner_tag: String,
    /// The conversation's resource name, as a save keeps the bark.
    file: String,
    conversation: Conversation,
    line: u32,
    once: HashSet<u32>,
    end: PlotCheck,
    act: bool,
    /// Its conversation's participants as it is handed over.
    participants: Vec<u32>,
}

/// What a bark's start writes to: its entity, its voice and gesture, its text.
struct BarkOut<'a, 'c, 's, 'x, 'y, 'v> {
    commands: &'a mut Commands<'c, 's>,
    voice: &'a mut BarkVoice<'v>,
    voices: &'a Voices,
    speak: &'a mut MessageWriter<'x, Speak>,
    rows: &'a mut MessageWriter<'y, crate::scripting::performer::PlayRow>,
    tags: &'a [(String, String)],
}

/// What a bark's end writes: its voice stopped, and the fade of its speaker's face cut where the end says so.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct BarkVoice<'w> {
    hush: MessageWriter<'w, Hush>,
    cancel: MessageWriter<'w, crate::audio::CancelFadeOut>,
}

/// A bark's entry gone (`EndEntry(entry, flag)` 0x006FF020, its conversation's end action run by the caller): the speaker's
/// voice stopped, its face easing to rest or, with `cancel_fade`, at rest at once (`AnimBase::StopVoice(1, flag)` at
/// 0x006FF0B0), and the entry gone. Its line's floaty goes with it (`RemoveFloaty` at 0x006FF080): core's
/// `FloatyLayer::end_entries`, for each entry no longer there. The voice bank's unload after it
/// (`SoundManager::UnloadProject` at 0x006FF0DD) frees what Paragon reads per line, so nothing is left to unload.
/// Then the look-ats a line of it set (`PlayLine` 0x006FE7F6, 0x006FE808) are cleared on its `owner`, the entry's key, and
/// on its conversation's `other` party (0x006FF10D, 0x006FF12E: core's `end_entry_look_ats`), and its conversation deleted
/// (`~Conversation` 0x007F0F50 at 0x006FF148, its end action run by the caller) puts back the look-at of each of its
/// `participants` (core's `conversation_end_look_ats`; a bark binds none, so its release frees nothing).
fn end_entry(
    commands: &mut Commands,
    voice: &mut BarkVoice<'_>,
    world: &mut paragon_core::World,
    entity: Entity,
    bark: &Bark,
    cancel_fade: bool,
) {
    if cancel_fade {
        voice.cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Bark(entity)));
    }
    voice.hush.write(Hush(VoiceSlot::Bark(entity)));
    let (owner, other) = bark.look_ats();
    rules::end_entry_look_ats(world, owner, other);
    rules::conversation_end_look_ats(world, &bark.participants);
    commands.entity(entity).despawn();
}

/// The barks still live (not in `ended`), as the ambient manager's entries: each one's entity, and the entry `Clear` and
/// `Arm` compare.
fn live_barks<'q>(
    barks: &'q Query<(Entity, &Bark)>,
    ended: &HashSet<Entity>,
) -> (Vec<(Entity, &'q Bark)>, Vec<rules::ActiveBark<'q>>) {
    let live: Vec<(Entity, &Bark)> = barks.iter().filter(|(entity, _)| !ended.contains(entity)).collect();
    let active = live
        .iter()
        .map(|(_, bark)| rules::ActiveBark {
            owner: bark.entry.owner,
            participants: &bark.participants,
            started: bark.entry.started,
        })
        .collect();
    (live, active)
}

/// `Clear` (0x006FF8E0) with `clear`: the barks it takes ended in its order ([`rules::BarkClear::ended`]), each through
/// `EndEntry` (0x006FF020) with the clear's flag: its conversation deleted (`EndEntry` deletes the entry's conversation,
/// `~Conversation` 0x007F0F50), so its end action run, ambient.
fn clear_barks(
    commands: &mut Commands,
    voice: &mut BarkVoice<'_>,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    clear: rules::BarkClear,
) {
    let (live, active) = live_barks(barks, ended);
    for i in clear.ended(&active, &run.world.0.bark_buckets) {
        let (entity, bark) = live[i];
        ended.insert(entity);
        run_action(&mut run.for_owner(bark.entry.owner), &bark.end, true);
        end_entry(commands, voice, &mut run.world.0, entity, bark, clear.cancel_fade);
    }
}

/// The barks the world asked to end (`World::bark_clears`: `ClearAmbientDialogs`, an object destroyed, a creature taken
/// out of its area, a cut's first bind of a participant), each request in order through `Clear` (0x006FF8E0: every one at
/// 0x006FF997, else those of the id, 0x006FF99F and 0x006FF9B4), paused or not: `Clear` is its callers', not the manager's
/// update's. Taken in the frame they were asked in, after the scripts and the cuts.
fn clear_asked_barks(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    barks: Query<(Entity, &Bark)>,
    mut bark_voice: BarkVoice,
) {
    let asked = std::mem::take(&mut world.0.bark_clears);
    if asked.is_empty() {
        return;
    }
    let mut scripts = Installed {
        install: &install.0,
        cache: &mut cache,
        talks: Some(&talks),
    };
    let mut run = Runner {
        world: &mut world,
        scripts: &mut scripts,
        talks: &talks,
        owner: paragon_core::OBJECT_INVALID,
        passed: 0,
    };
    let mut ended = HashSet::new();
    for clear in asked {
        clear_barks(&mut commands, &mut bark_voice, &mut run, &barks, &mut ended, clear);
    }
}

use rules::playing::ClearBarks;

/// The barks under way, as the systems that play a dialogue's lines hold them.
struct BarkClearer<'a, 'c, 's, 'qw, 'qs, 'b, 'v> {
    commands: &'a mut Commands<'c, 's>,
    voice: &'a mut BarkVoice<'v>,
    barks: &'a Query<'qw, 'qs, (Entity, &'b Bark)>,
    ended: &'a mut HashSet<Entity>,
}

impl ClearBarks for BarkClearer<'_, '_, '_, '_, '_, '_, '_> {
    fn clear_speaker(&mut self, world: &mut paragon_core::World, scripts: &mut dyn rules::Scripts, speaker: u32) {
        // `Clear(speaker, 0, 0)`: the face eases to rest (0x006FF0B0 with the flag 0).
        let clear = rules::BarkClear::of(speaker, false);
        let (live, active) = live_barks(self.barks, self.ended);
        let order = clear.ended(&active, &world.bark_buckets);
        for i in order {
            let (entity, bark) = live[i];
            self.ended.insert(entity);
            rules::run_action(world, scripts, bark.entry.owner, &CheckRef(&bark.end), true);
            end_entry(self.commands, self.voice, world, entity, bark, clear.cancel_fade); // Clear's EndEntry, 0x006FF9BE
        }
    }
}

/// What `PlayLine`'s ambient branch made of a bark's line (0x007F206E..0x007F2177, +0x35 set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarkLine {
    /// `RequestLine` answered false (0x007F209E `jnz` not taken): no marks and no action.
    Refused,
    /// No text (0x007F207B `jz 0x007f2139`: +0x90 counted, no request), or the request true with the entry not armed: the tail
    /// ran, and the entry, unarmed, is advanced by the manager's next running update.
    Unarmed,
    /// Requested and armed: the tail ran, and the manager plays the line.
    Armed,
}

/// `PlayLine` (0x007F1EF0) for a line of a conversation the ambient manager holds: its speaker added to the conversation's
/// participants (0x007F1FEB `call AddParticipant`; the release at 0x007F2000 acts on bound records alone, and a bark's are
/// never bound), then a line with text asked of the manager (`RequestLine` 0x006FFAA0 -> `Arm` 0x006FF190,
/// [`rules::request_line`] against `others`, the live entries), then the tail: marked seen (0x007F215D, 0x007F2165) and its
/// action run, DialogIsAmbient 1 (0x007F2170). The entries `Arm` ended are put in `stopped`.
fn bark_line(
    run: &mut Runner<'_>,
    owner: u32,
    started: f64,
    at: u32,
    l: &ConversationLine,
    once: &mut HashSet<u32>,
    participants: &mut Vec<u32>,
    others: &[rules::ActiveBark],
    stopped: &mut Vec<usize>,
) -> BarkLine {
    let speaker = rules::speaker_of(&run.world.0, owner, &l.speaker);
    if !participants.contains(&speaker) {
        participants.push(speaker);
    }
    let armed = if run.talks.text(l.text).is_empty() {
        false
    } else {
        let near = rules::near_hero(&run.world.0, speaker);
        let in_dialogue = rules::speaker_in_dialogue(&run.world.0, speaker);
        let (request, ended) = rules::arm_ambient_dialog(in_dialogue, speaker, owner, started, others, near);
        *stopped = ended;
        match request {
            Request::Refused => return BarkLine::Refused,
            Request::Silent => false,
            Request::Plays => true,
        }
    };
    spoken(run.world, once, at, l);
    run_action(&mut run.for_owner(owner), &l.action, true);
    if armed { BarkLine::Armed } else { BarkLine::Unarmed }
}

/// A bark begun (StartAmbient 0x006FF9E0, keyed by its owner): the barks of its owner cleared (`Clear(owner, 0, 0)`, its
/// first call, [`rules::bark_of`]), its entry made (timer 0, not armed, its time +0x18 now; 0x006FE200), then its line played
/// ([`bark_line`]): armed, it is shown over its speaker and voiced; refused or not armed, the entry stays, hidden, and the
/// manager's next running update advances it (`Update` 0x006FF570: an entry with +0x2C clear takes dt off its timer, and at
/// 0 or below, with no speaker object to wait on (+4 is -1), calls `Advance(-1)`).
fn begin_bark(
    out: &mut BarkOut<'_, '_, '_, '_, '_, '_>,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    b: BarkStart,
) {
    let Some(opening) = line(&b.conversation, b.line).cloned() else {
        return;
    };
    let mut once = b.once;
    clear_barks(
        out.commands,
        out.voice,
        run,
        barks,
        ended,
        rules::BarkClear::of(b.owner, false),
    );
    // The entry's insert into the manager's map (`StartAmbient` 0x006FF9E0 -> 0x004D5FD0), over the entries the clear left.
    let held = barks.iter().filter(|(e, _)| !ended.contains(e)).count();
    run.world.0.bark_buckets.insert(held);
    if b.act {
        // A saved bark's line, which the manager's update restores (Update 0x006FF873 -> PlayStartLine 0x007F2370 ->
        // PlayLine): its switches at its start (0x007F1FC1).
        switch(run.world, b.owner, &opening, true);
    }
    let started = run.world.0.now;
    let mut participants = b.participants;
    let live: Vec<(Entity, &Bark)> = barks.iter().filter(|(e, _)| !ended.contains(e)).collect();
    let others: Vec<rules::ActiveBark> = live
        .iter()
        .map(|(_, bark)| rules::ActiveBark {
            owner: bark.entry.owner,
            participants: &bark.participants,
            started: bark.entry.started,
        })
        .collect();
    let mut stopped = Vec::new();
    let played = bark_line(
        run,
        b.owner,
        started,
        b.line,
        &opening,
        &mut once,
        &mut participants,
        &others,
        &mut stopped,
    );
    for i in stopped {
        let (entity, bark) = live[i];
        ended.insert(entity);
        run_action(&mut run.for_owner(bark.entry.owner), &bark.end, true);
        // `EndEntry(other, 1)` (0x006FF32A): its speaker's face at rest at once.
        end_entry(out.commands, out.voice, &mut run.world.0, entity, bark, true);
    }
    if played == BarkLine::Refused {
        info!("bark by {} refused: a bark of its speaker plays", b.owner_tag);
    }
    let armed = played == BarkLine::Armed;
    let speaker = rules::speaker_of(&run.world.0, b.owner, &opening.speaker);
    if armed {
        bark_gesture(out.rows, speaker, &opening);
        Bark::play_line_look_ats(&mut run.world.0, b.owner, b.other, speaker, &opening); // 0x006FE7CB
    }
    // Armed, the line's `_m.fxe` and the bank's `.fev` are asked of the resource manager without waiting (0x006FF456,
    // 0x006FF4D5 `FindNoWait`) and the line plays once `IsReady`; the install's reads here are synchronous, so it is ready at
    // once.
    let voice = armed
        .then(|| voice_of(out.voices, run.world, &b.conversation, &opening))
        .flatten();
    let text = if armed {
        rules::text::plain_line(out.tags, &run.world.0, &run.talks.text(opening.text))
    } else {
        String::new()
    };
    let mut entry = rules::BarkEntry::ambient_dialog_entry(b.owner, b.file, opening.text, started);
    if armed {
        entry.take_line(Some((speaker, opening.revert_animation)));
        entry.timer = bark_seconds(voice.is_some()); // CALL 0x006FFAE7
    }
    let bark = out.commands.spawn((
        Bark {
            entry,
            other: b.other,
            owner_tag: b.owner_tag,
            conversation: b.conversation,
            line: b.line,
            voiced: voice.is_some(),
            once,
            end: b.end,
            participants,
        },
        Text::new(text),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
        TextShadow::default(),
        Node {
            position_type: PositionType::Absolute,
            max_width: Val::Px(420.0),
            ..default()
        },
        Visibility::Hidden,
    ));
    if let Some(clip) = voice {
        out.speak.write(Speak {
            slot: VoiceSlot::Bark(bark.id()),
            clip,
            speaker: Some(speaker),
            reverb: String::new(),
            keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
        });
    }
}

/// The conversations the scripts asked for (BeginConversation, whose command has found the name and opened it:
/// `conversation_to_open`, `Data::conversation_opens`), its owner the target; and BeginSlideshow's, owned by no one and forced.
fn asked(mut world: ResMut<ScriptWorld>, mut starts: MessageWriter<StartConversation>) {
    if let Some(file) = world.0.interface.slideshow.take() {
        _ = starts.write(StartConversation {
            owner: paragon_core::OBJECT_INVALID,
            other: paragon_core::OBJECT_INVALID,
            tag: String::new(),
            file,
            forced: true,
        });
    }
    for (initiator, target, file) in std::mem::take(&mut world.0.conversations) {
        let tag = world.0.get(target).map(|o| o.tag.clone()).unwrap_or_default();
        _ = starts.write(StartConversation {
            owner: target,
            // `Create(target, initiator, name, 0)` (0x0068CEE0 from 0x006976B0) -> `Open` (0x007EF358): +0x2C.
            other: initiator,
            tag,
            file,
            forced: false,
        });
    }
}

/// T: the nearest creature with a conversation within 4 m of the camera. Paragon's own key for trying conversations,
/// not the game's.
fn talk_key(
    keys: Res<ButtonInput<KeyCode>>,
    dialogue: Res<Dialogue>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    creatures: Query<(&ScriptObject, &GlobalTransform), With<Name>>,
    world: Res<ScriptWorld>,
    mut starts: MessageWriter<StartConversation>,
) {
    if dialogue.0.is_some() || !keys.just_pressed(KeyCode::KeyT) {
        return;
    }
    let Some(eye) = cameras.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    let nearest = creatures
        .iter()
        .filter_map(|(o, at)| {
            let file = rules::conversation_resref(&world.0, o.0)?;
            Some((o, at.translation().distance(eye), file))
        })
        .filter(|(_, d, _)| *d < 4.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match nearest {
        Some((o, _, file)) => {
            let tag = world.0.get(o.0).map(|o| o.tag.clone()).unwrap_or_default();
            starts.write(StartConversation {
                owner: o.0,
                other: paragon_core::OBJECT_INVALID,
                tag,
                file: file.to_owned(),
                forced: false,
            });
        }
        None => info!("no one to talk to within 4 m"),
    }
}

/// PARAGON_TALK="tag": that creature's conversation, 3 s in.
fn test_talk(
    time: Res<Time>,
    mut done: Local<bool>,
    world: Res<ScriptWorld>,
    mut starts: MessageWriter<StartConversation>,
) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Ok(tag) = std::env::var("PARAGON_TALK") else { return };
    let Some(object) = world.0.by_tag(&tag, 0) else {
        warn!("PARAGON_TALK: no object tagged {tag}");
        return;
    };
    match rules::conversation_resref(&world.0, object) {
        Some(file) => {
            _ = starts.write(StartConversation {
                owner: object,
                other: paragon_core::OBJECT_INVALID,
                tag,
                file: file.to_owned(),
                forced: false,
            })
        }
        None => warn!("PARAGON_TALK: {tag} has no conversation"),
    }
}

/// The keys' messages through the conversation mode's group (input.rs; `Input::RegisterActions` 0x006E30D0's fixed
/// bindings): 1 to 6 `SelectResponseMessage 0..5`, a reply chosen; Escape `SkipDialogMessage`, the line skipped (Space
/// is the pause's, as in the game).
fn choose(
    time: Res<Time>,
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut input: ResMut<DialogueInput>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    mut dialogue: ResMut<Dialogue>,
    held: Res<RepliesHeld>,
    mut commands: Commands,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRow>,
    barks: Query<(Entity, &Bark)>,
    // (one parameter: a system takes sixteen at most)
    (faces, cutscenes, mut bark_voice, tree): (
        Query<(&ScriptObject, &crate::creature::face::FacePlay)>,
        Option<Res<crate::conversation::cutscene::Cutscenes>>,
        BarkVoice,
        Option<Res<crate::ui::gui::SharedTree>>,
    ),
    mut tags: Local<Vec<(String, String)>>,
) {
    // This frame's keys, read whatever happens below: a message left unread would be taken a frame late.
    let (mut skipped, mut response) = (false, None);
    for m in keys.read() {
        match *m {
            crate::input::KeyMessage::SkipDialog => skipped = true,
            crate::input::KeyMessage::SelectResponse(n) => response = Some(usize::from(n)),
            _ => {}
        }
    }
    let dialogue = &mut *dialogue;
    let Some(playing) = dialogue.0.as_mut() else { return };
    let dt = time.delta_secs();
    let owner = playing.owner;
    let mut scripts = Installed {
        install: &install.0,
        cache: &mut cache,
        talks: Some(&talks),
    };
    let mut run = Runner {
        world: &mut world,
        scripts: &mut scripts,
        talks: &talks,
        owner,
        passed: playing.passed,
    };
    // A line's cut holding its replies: nothing is chosen until they are offered (its skip is the cut's, cutscene.rs, and its
    // finish offers them, `cut_finished`), and the lockout (0x0068DE0C) and the line's timer run down as the update has them
    // on the cut's path too (0x0068DE6E and 0x0068DF6C reach 0x0068E1C7; #436), the timer's run out offering the replies
    // (`OfferReplies` at 0x0068E210, core's `Playing::tick_timer`).
    if held.0 {
        playing.lockout.tick(dt);
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        with_run(&mut run, |run| state.tick_timer(run, &lines, dt));
        return;
    }
    let given = input.0.take();
    // `SelectResponseMessage` (0x0068D050): a reply chosen by key or by the remote control is handled as the message is,
    // before the update: refused while the lockout runs, else queued (`QueueReply` 0x0068D020) over any reply queued, for
    // the update below to take, and the movie told of it (`Playing::handle_select_response_message`). The movie shows no
    // reply before the offer, so none is chosen.
    let selected = response.or_else(|| given.filter(|g| *g > 0).map(|g| g - 1));
    if let Some(index) = selected.filter(|_| playing.timer.offered()) {
        let cut_runs_on = cutscenes
            .as_ref()
            .and_then(|c| c.playing.as_ref())
            .is_some_and(|p| p.runs_on_past_voice());
        let continue_text = rules::show_responses_continue(
            line(&playing.conversation, playing.line).is_some_and(|l| l.no_vo_in_game),
            cut_runs_on.then_some(false),
        );
        let texts: Vec<Option<bool>> = playing
            .replies
            .iter()
            .map(|&r| {
                (r != rules::NO_REPLY)
                    .then(|| line(&playing.conversation, r).is_some_and(|r| !talks.text(r.text).is_empty()))
            })
            .collect();
        if let Some(call) = playing.handle_select_response_message(continue_text, &texts, index)
            && let Some(tree) = tree.as_ref()
        {
            tree.0.lock().unwrap().invokes.push(call);
        }
    }
    // `SkipDialogMessage` (0x0068DC10), handled as the message is, before the update and its lockout's tick: while a line's
    // cut plays it is cutscene.rs's `skip`, which asks the cut for its next marker; else core's
    // `Playing::handle_message_skip_dialog_message` with no cut, which queues the empty continue it takes.
    let cut_up = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .is_some_and(|p| p.is_line_cut());
    if !cut_up && (skipped || given == Some(0)) {
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        let fade = &mut dialogue.1;
        with_run(&mut run, |run| {
            state.handle_message_skip_dialog_message(run, &lines, fade, None)
        });
    }
    // The post-skip lockout runs down with the frame (0x0068DE0C).
    playing.lockout.tick(dt);
    let now = time.elapsed_secs();
    let first_empty = playing.first_reply_empty(&talks);
    // The update begins by taking the reply the last one queued (`Update` 0x0068DDD0, 0x0068DDF7: `TakeReply`).
    let mut take = playing.queued.take();
    // What the update does of a voice that has ended, a line with no cut (0x0068DDD0): the lone continue of a speaker that has a
    // voice is queued, with the lockout started; with other replies the movie is told, each such frame. The offered replies are
    // those of the last offer (the vector, 0x0068DE0C's test), so before the offer there is none.
    let line_cut = line(&playing.conversation, playing.line).is_some_and(|l| playing.state.plays_cut(&LineRef::new(l)));
    if line_cut {
        playing.voice_over = playing.voice_until.is_some_and(|t| now >= t);
    } else {
        let face_playing = playing
            .voice_speaker
            .is_some_and(|s| faces.iter().any(|(o, p)| o.0 == s && p.plays_conversation_voice()));
        let sound_playing = playing.voice_until.is_some_and(|t| now < t);
        let finished = paragon_core::staging::voice_finished(sound_playing, face_playing);
        let lone = playing.timer.offered() && paragon_core::staging::lone_reply(playing.replies.len(), first_empty);
        match paragon_core::staging::voice_end(lone, playing.spoken, finished) {
            paragon_core::staging::VoiceEnd::TakeContinue => {
                playing.queued.get_or_insert(0);
                playing.lockout.start();
                playing.voice_over = false;
            }
            paragon_core::staging::VoiceEnd::TellMovie => playing.voice_over = true,
            paragon_core::staging::VoiceEnd::Nothing => playing.voice_over = false,
        }
    }
    // A line cut that has finished, with a lone empty reply (GameModeDialog::Update 0x0068DED1): taken at once, whatever the
    // lockout, which it then starts (+0x258 = 1.0, 0x0068DF4A).
    if std::mem::take(&mut playing.continue_now) {
        take = take.or(Some(0));
        playing.lockout.start();
    }
    // The timer's tail (0x0068E1C7): while it is not below 0 it runs down by the frame; at 0 or less the replies of the line
    // shown are offered (0x0068E1FD, `OfferReplies` at 0x0068E210: core's `Playing::tick_timer`).
    {
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        with_run(&mut run, |run| state.tick_timer(run, &lines, dt));
    }
    // The reply as `TakeReply` has it (0x0068D8F0, `Playing::take_reply`): -1 is the line's own continue, which goes on
    // (`Advance(-1)`); a reply with text is journalled; the next line shown is voiced afresh, the same line again too.
    let Some(index) = take else { return };
    let text_empty = |id: u32| talks.text(id).is_empty();
    let taken = playing
        .state
        .take_reply(&mut run.world.0, &lines_of(&playing.conversation), &text_empty, index);
    let Some(reply) = taken else { return };
    let at = playing.line;
    let next = advance(
        &mut run,
        &playing.conversation,
        &mut playing.state.once,
        at,
        reply,
        false,
    );
    let mut ended = HashSet::new();
    let mut clearer = BarkClearer {
        commands: &mut commands,
        voice: &mut bark_voice,
        barks: &barks,
        ended: &mut ended,
    };
    let going_on = next.is_some_and(|n| arrive(&mut run, playing, n, &mut clearer));
    if going_on && playing.ambient {
        // The conversation turned ambient on the way (PlayLine's switch): dialogue mode is left without deleting it, its
        // participants no longer frozen (IsParticipant is dialogue mode's), and the ambient manager takes it as a bark
        // (GameModeDialog::EndConversation 0x0068F640, StartAmbient 0x006FF9E0).
        if let Some(playing) = dialogue.0.take() {
            erase(&mut run.world.0, &playing.participants.ids());
            run.world.0.leave_dialogue();
            if tags.is_empty() {
                *tags = dialog_tags(&install.0);
            }
            let mut out = BarkOut {
                commands: &mut commands,
                voice: &mut bark_voice,
                voices: &voices,
                speak: &mut speak,
                rows: &mut rows,
                tags: &tags,
            };
            let bark = BarkStart {
                owner: playing.owner,
                other: playing.state.other,
                owner_tag: playing.state.owner_tag,
                file: playing.state.file,
                conversation: playing.conversation,
                line: playing.state.line,
                once: playing.state.once,
                end: playing.end,
                act: false,
                participants: playing.state.participants.ids(),
            };
            begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
        }
        return;
    }
    if !going_on {
        if let Some(mut playing) = dialogue.0.take() {
            close(&mut run, &mut playing);
        }
        info!("conversation ends");
    }
}

/// The voice of the conversation's line shown, asked for once as the line comes; stopped when the
/// conversation ends. With it the rest of a no-cut line's `ShowLine` (0x0068E250): its animation, the revert and event 86.
fn voice_line(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    (install, mut cache, talks): (Res<crate::world::level::Install>, ResMut<ScriptCache>, Res<Talks>),
    voices: Res<Voices>,
    faces: crate::creature::face::FaceLookup,
    mut dialogue: ResMut<Dialogue>,
    mut speak: MessageWriter<Speak>,
    mut hush: MessageWriter<Hush>,
    mut cancel: MessageWriter<crate::audio::CancelFadeOut>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRow>,
    mut was_playing: Local<bool>,
    mut revert: Local<Option<u32>>,
) {
    // The previous voice's stop (`AnimBase::StopVoice` 0x00A5D360, which `TakeReply` and `ShowLine` call) resets its face at
    // once where the skip's flag is set (`CancelFadeOut` 0x0084E790), else the face eases to rest.
    let reset = dialogue.resets_face();
    let Some(playing) = dialogue.0.as_mut() else {
        if std::mem::take(&mut *was_playing) {
            if reset {
                cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
            }
            hush.write(Hush(VoiceSlot::Conversation));
        }
        // The conversation's last reply taken (inferred: that its end goes through the reply taken, 0x0068D8F0).
        if let Some(object) = revert.take() {
            rows.write(crate::scripting::performer::PlayRow { object, row: 1 });
        }
        return;
    };
    *was_playing = true;
    if playing.voiced == Some(playing.line) {
        return;
    }
    playing.voiced = Some(playing.line);
    // The body's gestures (crate::scripting::performer::PlayRow): the reply taken after a line with no cut marked RevertAnim puts its
    // speaker back in its pause (0x0068D8F0, at 0x0068D98C), then a line with no cut plays its Animation on its speaker
    // (ShowLine 0x0068E250, at 0x0068E973). A line's cut has its own actions.
    if let Some(object) = revert.take() {
        rows.write(crate::scripting::performer::PlayRow { object, row: 1 });
    }
    // `ShowLine` (0x0068E250) does the voice, the animation, the revert and event 86 only on its no-cut branch with the
    // speaker's object there (0x0068E728 not taken); a slideshow's line (the conversation forced, +0x20D, 0x0068E485) takes
    // neither branch and has only its picture and text.
    let speaks = line(&playing.conversation, playing.line).filter(|l| {
        !playing.slideshow
            && !l.cutscene
            && world
                .0
                .get(rules::speaker_of(&world.0, playing.owner, &l.speaker))
                .is_some()
    });
    if let Some(l) = speaks {
        let speaker = rules::speaker_of(&world.0, playing.owner, &l.speaker);
        if let Some(row) = l.animation {
            rows.write(crate::scripting::performer::PlayRow {
                object: speaker,
                row: row as i32,
            });
        }
        if l.revert_animation {
            *revert = Some(speaker);
        }
        // EVENT_TYPE_CREATURE_ENTERS_DIALOGUE, once for the line (ShowLine 0x0068E250): the speaker is a creature that exists.
        let creature = world
            .0
            .get(speaker)
            .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature);
        if paragon_core::staging::sends_enters_dialogue(false, creature) {
            let mut scripts = Installed {
                install: &install.0,
                cache: &mut cache,
                talks: Some(&talks),
            };
            paragon_core::conversation::participants::enters_dialogue(&mut world.0, &mut scripts, speaker); // 0x0068E7E7
        }
    }
    // A line's cut has the voice, from its speak-line action (cutscene.rs `advance`), and the line's own isn't played; a Skip
    // line's cut never plays (DAOLib dev/PLOTS.md, "A line's cut"). Until then the last line's stops.
    let by_cut = line(&playing.conversation, playing.line).is_some_and(|l| playing.state.plays_cut(&LineRef::new(l)));
    let voice = line(&playing.conversation, playing.line)
        .filter(|_| by_cut || speaks.is_some())
        .and_then(|l| voice_of(&voices, &world, &playing.conversation, l));
    playing.state.spoken = voice.is_some();
    let speaker =
        line(&playing.conversation, playing.line).map(|l| rules::speaker_of(&world.0, playing.owner, &l.speaker));
    playing.state.voice_speaker = speaker;
    // The speaker's face player starts the voice when its face's time passes 0 (`FacialAnimationPlayer::Update` 0x00850FB0,
    // `FxActorInstance::Tick` 0x00A0BAF0), the lead of its first key later; a head with no face, or a line with no `.fxe`,
    // starts it at once (`PlayVoice` 0x00A5DA60's tail). The line's length is the face's duration while the face plays, else
    // the sound's (`GetVoiceLength` 0x00A5D4D0), read by `ShowLine` into the timer.
    let timing = voice
        .as_ref()
        .filter(|_| !by_cut)
        .zip(speaker)
        .and_then(|(v, s)| faces.timing(s, &v.name));
    // The voice sounds when its speaker's face starts it (`voice_began` sets the end then); until then it is pending.
    playing.state.voice_until = if by_cut {
        None
    } else {
        voice.as_ref().map(|_| f32::INFINITY)
    };
    playing.state.voice_over = false;
    // The line's timer (ShowLine 0x0068E250, core's `LineTimer`): a speaking line's length, the voice's or 1.0 for a NoVOIngame
    // line (0x0068E944), less the lead; a slideshow's line or one whose speaker is gone writes no length (0x0068E485,
    // 0x0068E728), so the lead comes off what the timer held. A line's cut writes its own length once it is made
    // (`cut_line_shown`; `show_line` zeroes the timer until then) and never the voice's (0x0068E959 is on the no-cut branch
    // alone): given the voice's, counted only once the cut let go, the replies came a voice's length late (#436). The mode's
    // update shows the line and then runs its tail (0x0068E1C7), so this update's seconds count down the new timer too.
    let no_vo = line(&playing.conversation, playing.line).is_some_and(|l| l.no_vo_in_game);
    if !by_cut {
        let length = speaks.map(|_| {
            let voice = voice.as_ref().map_or(0.0, |v| {
                paragon_core::staging::voice_length(timing.map(|t| t.duration), Some(v.seconds))
            });
            paragon_core::staging::line_length(voice, no_vo)
        });
        playing.state.timer.show(length);
        // Its run out offers the replies of the line (`OfferReplies` at 0x0068E210, core's `Playing::tick_timer`).
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner: playing.owner,
            passed: playing.passed,
        };
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        with_run(&mut run, |run| state.tick_timer(run, &lines, time.delta_secs()));
    }
    if reset {
        cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Conversation));
    }
    match voice.filter(|_| !by_cut) {
        Some(clip) => {
            info!("voice {} ({:.1} s)", clip.name, clip.seconds);
            speak.write(Speak {
                slot: VoiceSlot::Conversation,
                clip,
                speaker,
                reverb: String::new(),
                keep_previous: Some(false), // the 0 pushed at 0x0068E8EF
            });
        }
        None => {
            hush.write(Hush(VoiceSlot::Conversation));
        }
    }
}

fn show(
    mut dialogue: ResMut<Dialogue>,
    talks: Res<Talks>,
    world: Res<ScriptWorld>,
    held: Res<RepliesHeld>,
    real: Option<Res<RealConversation>>,
    mut text: Query<(&mut Text, &mut BackgroundColor), With<DialogueText>>,
    install: Res<crate::world::level::Install>,
    mut tags: Local<Vec<(String, String)>>,
) {
    if real.is_some() {
        return;
    }
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let Ok((mut text, mut back)) = text.single_mut() else {
        return;
    };
    let Some(playing) = dialogue.0.as_mut() else {
        if !text.0.is_empty() {
            text.0.clear();
            back.0 = Color::srgba(0.0, 0.0, 0.0, 0.0);
        }
        return;
    };
    let Some(npc) = line(&playing.conversation, playing.line).cloned() else {
        return;
    };
    // Who speaks as resolved (an inactive speaker's line is the owner's); a passed-over line shows
    // its replies alone.
    let speaker = world
        .0
        .get(rules::speaker_of(&world.0, playing.owner, &npc.speaker))
        .map_or_else(|| playing.owner_tag.clone(), |o| o.tag.clone());
    let words = rules::text::plain_line(&tags, &world.0, &talks.text(npc.text));
    let mut shown = if words.is_empty() {
        String::new()
    } else {
        format!("{speaker}: {words}\n")
    };
    let offered = playing.timer.offered() && !held.0;
    if !offered {
        // A line's cut playing, or its voice: its replies come at its timer.
        shown.push_str("\n[Space: skip]");
    } else if playing.replies.is_empty() {
        shown.push_str("\n[Space]");
    }
    for (i, r) in playing.replies.iter().enumerate().filter(|_| offered) {
        let said = line(&playing.conversation, *r).map(|l| l.text).unwrap_or(u32::MAX);
        let words = rules::text::plain_line(&tags, &world.0, &talks.text(said));
        let words = if words.is_empty() {
            "[Continue]".to_owned()
        } else {
            words
        };
        shown.push_str(&format!("\n{}. {words}", i + 1));
    }
    if text.0 != shown {
        text.0 = shown;
        back.0 = Color::srgba(0.0, 0.0, 0.0, 0.6);
    }
}

/// A bark's line plays its Animation on its speaker as a conversation's does (the ambient manager's line, 0x006FE4A0: the
/// speaker's slot 44 with speed 1.0 and blend -2.0), whether or not the hero is near. Its RevertAnim, kept at +0x24, puts
/// the speaker back in its pause the same way when the line's timer runs out, before the bark goes on (the manager's
/// update, 0x006FF570, then Conversation::Advance).
fn bark_gesture(rows: &mut MessageWriter<crate::scripting::performer::PlayRow>, speaker: u32, l: &ConversationLine) {
    if let Some(row) = l.animation {
        rows.write(crate::scripting::performer::PlayRow {
            object: speaker,
            row: row as i32,
        });
    }
}

/// A bark's line at its end: the first player child that holds taken by itself, answered by its
/// first NPC child that holds, while that is ambient; else the bark ends.
fn bark_on(
    mut commands: Commands,
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut barks: Query<(Entity, &mut Bark, &mut Text)>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRow>,
    mut bark_voice: BarkVoice,
    mut tags: Local<Vec<(String, String)>>,
    mut manager: Local<rules::AmbientManager>,
    speaking: Query<&crate::audio::Speaking>,
) {
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    // `CAmbientDialogManager::Update` (0x006FF570): while the game is not running every timer is zeroed once, and nothing runs.
    // Not running is paused, or a mode whose slot 0x54 is false (`GameMode::ambient_barks`: explore and combat alone; the
    // dialogue mode's is 0x005C5E80, false, at its vtable 0x00B0E3DC + 0x54), so barks halt while a conversation runs.
    let running = !world.0.paused() && world.0.interface.game_mode.ambient_barks();
    let mut timers: Vec<f32> = barks.iter().map(|(_, b, _)| b.entry.timer).collect();
    let runs = manager.update(running, &mut timers);
    for ((_, mut bark, _), timer) in barks.iter_mut().zip(timers) {
        bark.entry.timer = timer;
    }
    if !runs {
        return;
    }
    let dt = time.delta_secs();
    // The live entries as `Arm` sees the others; the ones it ends this frame are ended after the walk.
    let snapshot: Vec<(Entity, u32, Vec<u32>, f64)> = barks
        .iter()
        .map(|(e, b, _)| (e, b.entry.owner, b.participants.clone(), b.entry.started))
        .collect();
    let mut ended: HashSet<Entity> = HashSet::new();
    let mut stop: Vec<Entity> = Vec::new();
    for (entity, mut bark, mut text) in &mut barks {
        if ended.contains(&entity) {
            continue;
        }
        // The entry's frame (`paragon_core::conversation::bark_tick`; `Update` 0x006FF570 with +0x2C clear, not waiting),
        // the timer less dt, and at 0 or below the speaker's voice asked: a voiced line waits while its voice still sounds
        // (HasVoice at 0x006FF736, IsVoiceFinished at 0x006FF741), its voice being the bark slot's while one is playing.
        let voice_done = bark
            .voiced
            .then(|| !speaking.iter().any(|s| s.0 == VoiceSlot::Bark(entity)));
        // `IsReady` (0x006FE2F0): the install's reads are synchronous, so no load is outstanding.
        let ready = rules::is_ready(&bark.entry, None, false, None);
        let revert = match rules::bark_tick(&mut bark.entry, dt, ready, voice_done) {
            rules::BarkTick::Advance { revert } => revert,
            rules::BarkTick::Wait | rules::BarkTick::PlayLine => continue,
        };
        let owner = bark.entry.owner;
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner,
            passed: 0,
        };
        if revert {
            rows.write(crate::scripting::performer::PlayRow {
                object: bark.entry.speaker,
                row: 1,
            });
        }
        let bark = &mut *bark;
        // Advance(-1) of an ambient conversation (0x007F1910): its first available reply taken by itself, then PlayLine of
        // the NPC line under it, whose answer is Advance's; false ends the entry (`Update` 0x006FF570 calls `EndEntry`).
        let next = advance(&mut run, &bark.conversation, &mut bark.once, bark.line, None, true);
        let next = next.and_then(|n| line(&bark.conversation, n).cloned().map(|l| (n, l)));
        let played = match &next {
            // A line not ambient in an ambient conversation fails (0x007F20BC `cmp byte [esi+0x35], 0; jnz fail`).
            Some((_, l)) if !l.ambient => BarkLine::Refused,
            Some((n, l)) => {
                // Its switches at its start (0x007F1FC1), then the ambient branch.
                switch(run.world, owner, l, true);
                let others: Vec<rules::ActiveBark> = snapshot
                    .iter()
                    .filter(|(e, ..)| !ended.contains(e))
                    .map(|(_, owner, participants, started)| rules::ActiveBark {
                        owner: *owner,
                        participants,
                        started: *started,
                    })
                    .collect();
                let mut stopped = Vec::new();
                let played = bark_line(
                    &mut run,
                    owner,
                    bark.entry.started,
                    *n,
                    l,
                    &mut bark.once,
                    &mut bark.participants,
                    &others,
                    &mut stopped,
                );
                let live: Vec<&(Entity, u32, Vec<u32>, f64)> =
                    snapshot.iter().filter(|(e, ..)| !ended.contains(e)).collect();
                for i in stopped {
                    let other = live[i].0;
                    ended.insert(other);
                    stop.push(other);
                }
                bark.line = *n;
                bark.entry.line_text = l.text;
                played
            }
            None => BarkLine::Refused,
        };
        if played == BarkLine::Refused {
            // Advance answered false (no line, a line not ambient, or PlayLine's request refused): `Update` 0x006FF570 ends the
            // entry (`EndEntry(entry, 0)` at 0x006FF6DB and 0x006FF7A8), deleting the conversation, its end action run.
            run_action(&mut run, &bark.end, true);
            end_entry(&mut commands, &mut bark_voice, &mut run.world.0, entity, &bark, false);
            ended.insert(entity);
            debug!("bark of {} ends", bark.owner_tag);
            continue;
        }
        let Some((_, l)) = next else { continue };
        let armed = played == BarkLine::Armed;
        bark.entry
            .take_line(armed.then(|| (rules::speaker_of(&run.world.0, owner, &l.speaker), l.revert_animation)));
        let voice = armed
            .then(|| voice_of(&voices, run.world, &bark.conversation, &l))
            .flatten();
        bark.entry.timer = if armed { bark_seconds(voice.is_some()) } else { 0.0 }; // CALL 0x006FF6C7
        bark.voiced = voice.is_some();
        if let Some(clip) = voice {
            speak.write(Speak {
                slot: VoiceSlot::Bark(entity),
                clip,
                speaker: Some(bark.entry.speaker),
                reverb: String::new(),
                keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
            });
        }
        text.0 = if armed {
            rules::text::plain_line(&tags, &run.world.0, &talks.text(l.text))
        } else {
            String::new()
        };
        if armed {
            bark_gesture(&mut rows, bark.entry.speaker, &l);
            Bark::play_line_look_ats(&mut run.world.0, owner, bark.other, bark.entry.speaker, &l); // 0x006FE7CB
        }
    }
    // The entries `Arm` ended (`EndEntry(other, 1)` at 0x006FF32A): each conversation deleted, its end action run.
    for other in stop {
        let Ok((_, bark, _)) = barks.get(other) else { continue };
        {
            let (owner, end) = (bark.entry.owner, bark.end.clone());
            let mut scripts = Installed {
                install: &install.0,
                cache: &mut cache,
                talks: Some(&talks),
            };
            let mut run = Runner {
                world: &mut world,
                scripts: &mut scripts,
                talks: &talks,
                owner,
                passed: 0,
            };
            run_action(&mut run, &end, true);
        }
        // `EndEntry(other, 1)` (0x006FF32A): its speaker's face at rest at once.
        end_entry(&mut commands, &mut bark_voice, &mut world.0, other, bark, true); // Arm's, 0x006FF32A
    }
}

/// The barks under way as a save keeps them (`CAmbientDialogManager::WriteToSave` 0x006FE900, list 16530): each entry's
/// owner, speaker, conversation and line, in the order they began (INFERRED, #169: the manager's own order is its entry
/// array's, taken as the order of making).
pub(crate) fn saved_barks(world: &bevy::ecs::world::World) -> Vec<daolib_sys::save::SavedBark> {
    let Some(mut query) = world.try_query::<(Entity, &Bark)>() else {
        return Vec::new();
    };
    let mut barks: Vec<(Entity, &Bark)> = query.iter(world).collect();
    barks.sort_by_key(|(e, _)| *e);
    let entries: Vec<rules::BarkEntry> = barks.iter().map(|(_, b)| b.entry.clone()).collect();
    rules::write_barks(&entries)
        .into_iter()
        .map(|b| daolib_sys::save::SavedBark {
            owner: b.owner,
            speaker: b.speaker,
            conversation: b.conversation,
            line: b.line_text,
        })
        .collect()
}

/// The barks a loaded save had under way, made again (`CAmbientDialogManager::ReadFromSave` 0x006FED90 queues them, and the
/// manager's next running `Update` 0x006FF570 takes them in `restore_order`): each its conversation opened for the saved
/// owner, started at the line of the saved text (`Start` with the start strref, then `PlayStartLine`), as a bark. A load
/// lets the barks under way go (the world they ran in is gone). The line is the conversation's first line of that text,
/// a player's or an NPC's ([`rules::start_line_of_text`], `Start` 0x007F2210). INFERRED (#169): the speaker is the line's
/// own (the saved one is `Open`'s other, +0x2C, not given to the line).
fn restore_barks(
    mut commands: Commands,
    loaded: Option<Res<crate::save::savegame::LoadedGame>>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    barks: Query<(Entity, &Bark)>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRow>,
    mut bark_voice: BarkVoice,
    mut queue: Local<Vec<daolib_sys::save::SavedBark>>,
    mut tags: Local<Vec<(String, String)>>,
) {
    if let Some(loaded) = loaded.filter(|l| l.is_changed()) {
        for (entity, _) in &barks {
            commands.entity(entity).despawn();
        }
        let saved = &loaded.save.campaign.ambient_dialogs;
        *queue = rules::restore_order(saved.len())
            .into_iter()
            .map(|i| saved[i].clone())
            .collect();
        return;
    }
    if queue.is_empty()
        || world.0.paused()
        || !world.0.interface.game_mode.ambient_barks()
        || queue.iter().any(|b| world.0.get(b.owner).is_none())
    {
        return;
    }
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let mut ended = HashSet::new();
    for saved in std::mem::take(&mut *queue) {
        let (owner, other, file, text) = rules::restored_start(&rules::BarkSave {
            owner: saved.owner,
            speaker: saved.speaker,
            conversation: saved.conversation.clone(),
            line_text: saved.line,
        });
        let Some(conversation) = file
            .as_deref()
            .and_then(|f| install.0.read(f).ok())
            .and_then(|b| Conversation::parse(&b).ok())
        else {
            warn!("saved bark {}: no conversation", saved.conversation);
            continue;
        };
        let Some(at) = rules::start_line_of_text(conversation.lines.iter().map(|l| l.as_ref().map(|l| l.text)), text)
        else {
            warn!("saved bark {}: no line {text}", saved.conversation);
            continue;
        };
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner,
            passed: 0,
        };
        let owner_tag = run.world.0.get(owner).map(|o| o.tag.clone()).unwrap_or_default();
        let mut out = BarkOut {
            commands: &mut commands,
            voice: &mut bark_voice,
            voices: &voices,
            speak: &mut speak,
            rows: &mut rows,
            tags: &tags,
        };
        let end = end_action(&conversation);
        let bark = BarkStart {
            owner,
            // `Open(owner, the saved speaker, name)` (0x006FF865): the saved entry's speaker is the conversation's other party.
            other,
            owner_tag,
            file: saved.conversation.trim_end_matches(".dlg").to_owned(),
            conversation,
            line: at,
            once: HashSet::new(),
            end,
            act: true,
            participants: vec![owner],
        };
        begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
    }
}

/// Each bark over its speaker's head, shown while the hero is within 35 m of the speaker: Paragon's own text, where the
/// floaty layer's movie is not played (else its ambient message is the line's, floaty.rs).
fn bark_place(
    floaty: Option<Res<crate::ui::FloatyLayerPlayed>>,
    world: Res<ScriptWorld>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    speakers: Query<(&ScriptObject, &GlobalTransform)>,
    mut barks: Query<(&Bark, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    for (bark, mut node, mut visibility, computed) in &mut barks {
        if floaty.is_some() {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let near = rules::near_hero(&world.0, bark.entry.speaker);
        // Over the head: the speaker's place two metres up, in Bevy's axes.
        let head = speakers
            .iter()
            .find(|(o, _)| o.0 == bark.entry.speaker)
            .map(|(_, at)| at.translation() + Vec3::Y * 2.1);
        let shown = near
            .then_some(head)
            .flatten()
            .and_then(|head| camera.world_to_viewport(eye, head).ok());
        match shown {
            Some(at) => {
                let size = computed.size() * computed.inverse_scale_factor();
                node.left = Val::Px(at.x - size.x / 2.0);
                node.top = Val::Px(at.y - size.y);
                if *visibility != Visibility::Inherited {
                    *visibility = Visibility::Inherited;
                }
            }
            None => {
                if *visibility != Visibility::Hidden {
                    *visibility = Visibility::Hidden;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// #355: a reply's text as AddResponse (0x00690810) gives it, against the install's tables: a Persuade reply (icon 3,
    /// toolset_dlgicons) prefixed "(Persuade) ", an empty one "(Continue.)" after a line with no voice in game, else
    /// nothing, its icon 0 either way.
    #[cfg(feature = "gui")]
    #[test]
    fn a_reply_reads_as_the_engine_builds_it() {
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let talks = Talks::new(index);
        // "What do you know of this place?", Leliana's reply in den211.
        let asked = ConversationLine {
            player: true,
            text: 34700,
            icon: 3,
            ..Default::default()
        };
        let (text, icon) = talks.reply(&asked, false);
        assert_eq!(icon, 3);
        assert!(text.starts_with("(Persuade) "), "{text}");
        assert!(text.len() > "(Persuade) ".len(), "{text}");
        let empty = ConversationLine {
            player: true,
            text: u32::MAX,
            icon: 5,
            ..Default::default()
        };
        assert_eq!(talks.reply(&empty, true), ("(Continue.)".to_owned(), 0));
        assert_eq!(talks.reply(&empty, false), (String::new(), 0));
    }

    /// #297: PLAYER is the party's leader (the resolver 0x007F2D80, party +0x1E8), so at the city gates the reserve's
    /// leader answers, and the hero, left inactive by the area, is not woken by speaking.
    #[test]
    fn a_player_line_is_the_party_leaders() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let area = world.0.add(
            paragon_core::ObjectType::Area,
            "a",
            "a",
            world.0.module(),
            Vec3::ZERO.core(),
        );
        let sten = world.0.add(
            paragon_core::ObjectType::Creature,
            "gen00fl_sten",
            "gen00fl_sten",
            area,
            Vec3::ZERO.core(),
        );
        let line = |speaker: &str| daolib_sys::ConversationLine {
            speaker: speaker.into(),
            ..Default::default()
        };
        assert_eq!(
            rules::speaker_of(&world.0, 7, &line("PLAYER").speaker),
            world.0.hero(),
            "the hero leads by default"
        );
        world.0.party_state.leader = sten;
        assert_eq!(rules::speaker_of(&world.0, 7, &line("PLAYER").speaker), sten);
        assert_eq!(rules::speaker_of(&world.0, 7, &line("OWNER").speaker), 7);
    }

    /// #245: a request waiting behind a cutscene (Jowan's wake-up, behind the tower's opening cutscene) is let go with the
    /// world it was asked in, not taken in the world a save brings.
    #[test]
    fn a_load_lets_the_waiting_conversations_go() {
        let mut world = World::new();
        world.insert_resource(ScriptWorld(paragon_core::World::default()));
        world.init_resource::<Messages<StartConversation>>();
        world.init_resource::<OpenAt>();
        let jowan = || StartConversation {
            owner: 221,
            other: paragon_core::OBJECT_INVALID,
            tag: "bhm100cr_jowan".into(),
            file: "bhm100_jowan".into(),
            forced: false,
        };
        let mut script = world.resource_mut::<ScriptWorld>();
        script.0.switch_mode(paragon_core::GameMode::Cutscene, true);
        script.0.ask_conversation(paragon_core::ConversationRequest {
            owner: 221,
            other: paragon_core::OBJECT_INVALID,
            tag: "bhm100cr_jowan".into(),
            file: "bhm100_jowan".into(),
            forced: false,
        });
        world.write_message(jowan());
        world.resource_mut::<OpenAt>().0 = Some(183);
        let_go_requests(&mut world);
        assert!(world.resource::<ScriptWorld>().0.interface.mode_requests.is_empty());
        assert!(world.resource::<Messages<StartConversation>>().is_empty());
        assert_eq!(world.resource::<OpenAt>().0, None);
    }

    /// A scripts double: records each call with the globals a script would read, and answers as told.
    #[derive(Default)]
    struct Mock {
        log: Vec<String>,
        fails: HashSet<String>,
        returns: std::collections::HashMap<String, i32>,
    }

    impl rules::Scripts for Mock {
        fn run(&mut self, world: &mut paragon_core::World, name: &str, owner: u32) -> Result<Option<i32>, String> {
            let g = world.conversation_globals;
            self.log.push(format!(
                "run {name} owner={owner} parameter={} ambient={}",
                g.parameter, g.ambient
            ));
            if self.fails.contains(name) {
                return Err("no such script".into());
            }
            Ok(self.returns.get(name).copied())
        }

        fn plot_flag(&mut self, _: &mut paragon_core::World, plot: &str, flag: i32, _: u32) -> bool {
            self.log.push(format!("get {plot} {flag}"));
            false
        }

        fn set_plot_flag(&mut self, _: &mut paragon_core::World, plot: &str, flag: i32, value: bool, _: u32) {
            self.log.push(format!("set {plot} {flag} {value}"));
        }

        fn release_look_at(&mut self, world: &mut paragon_core::World, creature: u32) -> Option<rules::ReleaseShown> {
            paragon_core::Functions::new(world).release_look_at(creature, None)
        }

        fn deliver_now(&mut self, world: &mut paragon_core::World, receiver: u32, event: paragon_core::EventData) {
            paragon_core::Functions::new(world).run_event_script(receiver, event);
        }
    }

    fn check(script: &str, parameter: i32, plot: &str, flag: i32, test: u8) -> PlotCheck {
        PlotCheck {
            plot: plot.into(),
            flag,
            test,
            script: script.into(),
            parameter,
        }
    }

    /// A conversation's end action runs as a line's does, its test written as the value.
    #[test]
    fn the_end_action_is_run_like_a_lines() {
        let c = Conversation {
            end: check("done", 7, "p", 2, 1),
            ..Default::default()
        };
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 4,
            passed: 0,
        };
        assert!(run_action(&mut run, &end_action(&c), true));
        assert_eq!(mock.log, ["run done owner=4 parameter=7 ambient=true", "set p 2 true"]);
    }

    /// A bark of `owner` with the end action `end`, `participants` its conversation's.
    fn bark(owner: u32, participants: Vec<u32>, end: PlotCheck) -> Bark {
        Bark {
            entry: rules::BarkEntry {
                owner,
                speaker: owner,
                conversation: "c".into(),
                line_text: 1,
                timer: 0.0,
                pending: false,
                revert_animation: false,
                started: 0.0,
            },
            other: paragon_core::OBJECT_INVALID,
            owner_tag: String::new(),
            conversation: Conversation::default(),
            line: 0,
            voiced: true,
            once: HashSet::new(),
            end,
            participants,
        }
    }

    fn voice_world() -> World {
        let mut world = World::new();
        world.init_resource::<Messages<Hush>>();
        world.init_resource::<Messages<crate::audio::CancelFadeOut>>();
        world
    }

    fn hushed(world: &mut World) -> Vec<VoiceSlot> {
        world.resource_mut::<Messages<Hush>>().drain().map(|h| h.0).collect()
    }

    fn cut(world: &mut World) -> Vec<VoiceSlot> {
        world
            .resource_mut::<Messages<crate::audio::CancelFadeOut>>()
            .drain()
            .map(|c| c.0)
            .collect()
    }

    /// `EndEntry(entry, flag)` (0x006FF020): the speaker's voice stopped (`AnimBase::StopVoice(1, flag)` at 0x006FF0B0), its
    /// face put at rest at once only with the flag (Arm's 1 at 0x006FF32A), else easing (Update's 0 at 0x006FF6DB); and the
    /// entry taken out of the manager (0x006FF13A).
    #[test]
    fn end_entry_0x006ff020_stops_the_voice_and_cuts_the_fade_by_its_flag() {
        use bevy::ecs::system::RunSystemOnce;
        for flag in [false, true] {
            let mut world = voice_world();
            let entity = world.spawn(bark(5, vec![5], PlotCheck::default())).id();
            world
                .run_system_once(move |mut c: Commands, mut v: BarkVoice| {
                    let mut script = paragon_core::World::default();
                    end_entry(
                        &mut c,
                        &mut v,
                        &mut script,
                        entity,
                        &bark(5, vec![5], PlotCheck::default()),
                        flag,
                    )
                })
                .unwrap();
            assert_eq!(hushed(&mut world), [VoiceSlot::Bark(entity)]);
            let expected: Vec<VoiceSlot> = if flag { vec![VoiceSlot::Bark(entity)] } else { vec![] };
            assert_eq!(cut(&mut world), expected, "flag {flag}");
            assert!(world.get_entity(entity).is_err(), "the entry is gone");
        }
    }

    /// `EndEntry` (0x006FF020) deletes the entry's conversation (`~Conversation` 0x007F0F50 at 0x006FF148) after it clears
    /// slot 1 on its owner and other party (0x006FF10D, 0x006FF12E). The destructor's loop (0x007F1000) then puts back the
    /// look-at of each creature in the conversation's participant list, in list order: eye offset let go, slot 1 cleared,
    /// look-at resumed.
    #[test]
    fn end_entry_0x006ff020_puts_back_each_participants_look_at_as_its_conversation_goes() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = voice_world();
        let entity = world.spawn(bark(5, vec![5], PlotCheck::default())).id();
        let (eyes, talk, resumes) = world
            .run_system_once(move |mut c: Commands, mut v: BarkVoice| {
                let mut script = paragon_core::World::default();
                let area = script.add(
                    paragon_core::ObjectType::Area,
                    "a",
                    "a",
                    script.module(),
                    paragon_core::math::Vec3::ZERO,
                );
                let add = |w: &mut paragon_core::World, tag: &str| {
                    w.add(
                        paragon_core::ObjectType::Creature,
                        tag,
                        tag,
                        area,
                        paragon_core::math::Vec3::ZERO,
                    )
                };
                let (owner, a, b) = (add(&mut script, "o"), add(&mut script, "a"), add(&mut script, "b"));
                let mut ended = bark(owner, vec![owner, a, b], PlotCheck::default());
                ended.other = a;
                end_entry(&mut c, &mut v, &mut script, entity, &ended, false);
                (
                    script.eye_offset_releases == [owner, a, b],
                    script.talk_look_ats == [(owner, None), (a, None), (owner, None), (a, None), (b, None)],
                    script.look_resumes == [owner, a, b],
                )
            })
            .unwrap();
        assert!(eyes, "each participant's eye offset let go");
        assert!(talk, "EndEntry's two clears, then the destructor's, one a participant");
        assert!(resumes, "each participant resumed");
    }

    /// `Clear(speaker, 0, 0)` (0x006FF8E0) through `EndEntry` (0x006FF020): each entry of the speaker (its owner or a
    /// participant) has its conversation deleted (`~Conversation` 0x007F0F50 at 0x006FF148), so its end action run, ambient,
    /// for its owner, and is ended once, its voice stopped with the face easing (flag 0); an entry not the speaker's stays.
    #[test]
    fn end_entry_0x006ff020_runs_the_end_action_and_ends_each_entry_once() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = voice_world();
        let owned = world.spawn(bark(5, vec![5], check("end_a", 1, "", 0, 0))).id();
        let joined = world.spawn(bark(6, vec![6, 5], check("end_b", 2, "", 0, 0))).id();
        let other = world.spawn(bark(7, vec![7], check("end_c", 3, "", 0, 0))).id();
        let log = world
            .run_system_once(
                move |mut c: Commands, mut v: BarkVoice, barks: Query<(Entity, &Bark)>| {
                    let mut script = paragon_core::World::default();
                    let mut mock = Mock::default();
                    let mut ended = HashSet::new();
                    let mut clearer = BarkClearer {
                        commands: &mut c,
                        voice: &mut v,
                        barks: &barks,
                        ended: &mut ended,
                    };
                    clearer.clear_speaker(&mut script, &mut mock, 5);
                    // Asked again in the same frame: already ended, not ended twice.
                    clearer.clear_speaker(&mut script, &mut mock, 5);
                    let mut log = mock.log;
                    log.sort();
                    log
                },
            )
            .unwrap();
        assert_eq!(
            log,
            [
                "run end_a owner=5 parameter=1 ambient=true",
                "run end_b owner=6 parameter=2 ambient=true"
            ]
        );
        let mut stopped = hushed(&mut world);
        stopped.sort_by_key(|s| format!("{s:?}"));
        let mut expected = vec![VoiceSlot::Bark(owned), VoiceSlot::Bark(joined)];
        expected.sort_by_key(|s| format!("{s:?}"));
        assert_eq!(stopped, expected);
        assert!(cut(&mut world).is_empty(), "Clear's flag 0: the faces ease to rest");
        assert!(world.get_entity(owned).is_err());
        assert!(world.get_entity(joined).is_err());
        assert!(world.get_entity(other).is_ok());
    }

    fn two_replies() -> Conversation {
        let npc = |children: Vec<u32>| {
            Some(ConversationLine {
                children,
                ..Default::default()
            })
        };
        let reply = |script: &str| {
            Some(ConversationLine {
                player: true,
                action: check(script, 0, "", -1, 1),
                children: vec![3],
                ..Default::default()
            })
        };
        Conversation {
            lines: vec![npc(vec![1, 2]), reply("bad"), reply("false"), npc(vec![])],
            starts: vec![0],
            ..Default::default()
        }
    }

    /// 0x007F1910: Advance answers false where a reply's script cannot be run, not where it returns FALSE.
    #[test]
    fn advance_ends_on_an_unrunnable_script_not_on_false() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        mock.fails.insert("bad".into());
        mock.returns.insert("false".into(), 0);
        let c = two_replies();
        let mut once = HashSet::new();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 9,
            passed: 0,
        };
        assert_eq!(advance(&mut run, &c, &mut once, 0, Some(1), false), None);
        assert_eq!(advance(&mut run, &c, &mut once, 0, Some(2), false), Some(3));
    }

    /// #6 (`BeginConversation` 0x006913E0): the controlled creature's entry step is `MovementController::SetState(0)`, which leaves the
    /// stop clip to the animation controller; the owner's is a `HardStop` (0x00A63AF0), which zeroes the movement tree's weights
    /// (`ZeroTreeWeights` 0x00A69CF0) and leaves the stop row named (+0x60) as `SetState` does.
    #[test]
    fn the_controlled_creature_is_set_to_state_zero_and_the_owner_hard_stopped() {
        use crate::scripting::performer::{Performer, PlayRowNow};
        use crate::world::level::Walker;
        use paragon_core::movement::Motion;
        use paragon_core::staging::EntryStep;
        let mut app = App::new();
        app.add_message::<EntryAct>()
            .add_message::<PlayRowNow>()
            .add_systems(Update, entry_acts);
        let running = || Walker {
            controller: paragon_core::movement::movement_controller::MovementController {
                motion: Motion::Moving,
                speed: 1.0,
                stop_row: 4,
                running: true,
                weights: Some(paragon_core::movement::MoveTweens::default()),
                ..Default::default()
            },
            ..Default::default()
        };
        let creature = |app: &mut App, id: u32| {
            app.world_mut()
                .spawn((
                    ScriptObject(id),
                    Performer::new(bevy::animation::graph::AnimationNodeIndex::new(0), Default::default()),
                    running(),
                ))
                .id()
        };
        let (controlled, owner) = (creature(&mut app, 7), creature(&mut app, 8));
        app.world_mut().write_message(EntryAct {
            object: 7,
            step: EntryStep::StopControlled,
        });
        app.world_mut().write_message(EntryAct {
            object: 8,
            step: EntryStep::HardStop,
        });
        app.update();
        let walker = |app: &App, e: Entity| {
            let w = app.world().get::<Walker>(e).unwrap();
            (w.motion, w.speed, w.stop_row, w.weights.is_some())
        };
        assert_eq!(
            walker(&app, controlled),
            (Motion::Idle, 0.0, 4, true),
            "state 0, its stop clip left"
        );
        assert_eq!(
            walker(&app, owner),
            (Motion::Idle, 0.0, 4, false),
            "a hard stop zeroes the tree's weights"
        );
    }

    /// `GameModeController::Update` (0x00641F90) switches modes, then runs the client pass and `World_Update`, then the mode's update:
    /// the dialogue's entry is ordered before the client pass (`UpdateGateSet`) and `run_scripts`, its update after `run_scripts`,
    /// the cutscenes' before its update, and the whole is a schedule with no cycle.
    #[test]
    fn the_dialogue_entry_precedes_the_creature_step_and_its_update_follows_it() {
        use bevy::ecs::schedule::Schedules;
        use bevy::ecs::system::System as _;
        use std::any::TypeId;
        let mut app = App::new();
        app.add_plugins((
            bevy::time::TimePlugin,
            crate::creature::update_gate::UpdateGatePlugin,
            crate::movement::walk::WalkPlugin,
            DialoguePlugin,
            crate::conversation::cutscene::CutscenePlugin,
            crate::creature::root_motion::RootMotionPlugin,
        ))
        // (`ScriptPlugin` holds more systems than this concerns; `run_scripts` and `update_creatures` are the ones the edges name.)
        .add_systems(
            Update,
            (
                crate::scripting::run_scripts,
                crate::scripting::world_pass::update_creatures.after(crate::scripting::run_scripts),
            ),
        );
        let mut schedules = app.world_mut().remove_resource::<Schedules>().unwrap();
        let schedule = schedules.get_mut(Update).unwrap();
        if let Err(e) = schedule.initialize(app.world_mut()) {
            panic!(
                "the Update schedule must build with no cycle: {}",
                e.to_string(schedule.graph(), app.world())
            );
        }
        let order: Vec<TypeId> = schedule
            .systems()
            .expect("initialized")
            .map(|(_, system)| system.system_type())
            .collect();
        fn id_of<M, F: IntoSystem<(), (), M>>(f: F) -> TypeId {
            IntoSystem::into_system(f).system_type()
        }
        let at = |id: TypeId| order.iter().position(|t| *t == id).expect("registered");
        assert!(at(id_of(start)) < at(id_of(crate::creature::update_gate::gate)));
        assert!(at(id_of(entry_acts)) < at(id_of(crate::scripting::run_scripts)));
        assert!(at(id_of(crate::scripting::run_scripts)) < at(id_of(choose)));
        // `World_Update` (the creatures' updates) precedes the mode's update.
        assert!(at(id_of(crate::scripting::world_pass::update_creatures)) < at(id_of(choose)));
        // A release's clip is played after each of the three places that make one.
        let settles: Vec<usize> = order
            .iter()
            .enumerate()
            .filter(|(_, t)| **t == id_of(crate::conversation::cutscene::settle))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(settles.len(), 3);
        assert!(at(id_of(entry_acts)) < settles[0] && settles[0] < at(id_of(crate::creature::update_gate::gate)));
        assert!(
            at(id_of(crate::scripting::world_pass::update_creatures)) < settles[1] && settles[1] < at(id_of(choose))
        );
        assert!(at(id_of(choose)) < settles[2]);
        assert!(at(id_of(crate::conversation::cutscene::hold_replies)) < at(id_of(choose)));
    }
}
