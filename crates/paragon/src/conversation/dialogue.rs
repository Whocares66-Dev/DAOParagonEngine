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

use crate::audio::{Hush, Speak, VoiceClip, VoiceSlot, Voices, bark_seconds};
use crate::conversation::participants::{Participants, release_effects};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, PlotCheck, Strings};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// A creature's conversation, its template's DialogResRef.
#[derive(Component, Clone)]
pub struct Dialog(pub String);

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

    /// A reply icon's label (`GameModeDialog::DialogIconLabel` 0x0068CD80): the row of table 202 `toolset_dlgicons`,
    /// its StrRef as text, else its Name: "Persuade" for 3.
    #[cfg(feature = "gui")]
    fn icon_label(&self, icon: i32) -> Option<String> {
        let index = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .index
            .clone()?;
        let text = |column| index.table_cell("toolset_dlgicons.gda", icon, column).ok();
        text("StrRef")
            .and_then(|c| c.number())
            .filter(|&n| n > 0.0)
            .and_then(|n| self.string(n as u32))
            .filter(|t| !t.is_empty())
            .or_else(|| text("Name").and_then(|c| c.text().map(str::to_owned)))
            .filter(|t| !t.is_empty())
    }

    /// A reply's text and icon as `GameModeDialog::AddResponse` (0x00690810) gives them to the movie: an empty reply's
    /// icon is 0 and its text "(Continue.)" (string 181162) when `continue_text` (dialog +0x1B4), else nothing; any
    /// other's is "(<label>) " and its text when its icon is above 0 (0x00690921-0x006909E1), its own text otherwise.
    #[cfg(feature = "gui")]
    fn reply(&self, line: &ConversationLine, continue_text: bool) -> (String, i32) {
        let text = self.text(line.text);
        if text.is_empty() {
            let shown = if continue_text {
                self.text(CONTINUE)
            } else {
                String::new()
            };
            return (shown, 0);
        }
        match (line.icon > 0).then(|| self.icon_label(line.icon)).flatten() {
            Some(label) => (format!("({label}) {text}"), line.icon),
            None => (text, line.icon),
        }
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

/// A line as a text field shows it, for the text Paragon draws itself (a bark's floaty, the stand-ins without the
/// interface): the engine's ReplaceDesignerTags (0x0051F110: `dialog_tags`' rows replaced in order, `<emp>` to `<b>`,
/// `<desc>` to `<i>(`; then the hero's name tokens, 0x0051D620; DAOLib dev/GUI.md) and the movie's htmlText, which draws
/// the markup as styles and drops a tag it does not know. Paragon's text has no styles: the tags go, the words and the
/// brackets `<desc>` gives stay (inferred: the drawn text without the bold and italics). Key tokens, which only the
/// tutorials carry, are the interface's (gui_tree.rs).
pub fn plain_line(tags: &[(String, String)], world: &ScriptWorld, text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut text = text.to_owned();
    for (from, to) in tags {
        if !from.is_empty() {
            text = text.replace(from.as_str(), to);
        }
    }
    let full = world
        .0
        .get(world.0.hero())
        .and_then(|h| h.strings.get("name").cloned())
        .unwrap_or_default();
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>').map(|i| i + open) else {
            rest = &rest[open..];
            break;
        };
        match &rest[open..=close] {
            "<FirstName/>" => out.push_str(full.split_whitespace().next().unwrap_or("")),
            "<LastName/>" => out.push_str(&full.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")),
            "<FullName/>" => out.push_str(&full),
            _ => {}
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// The conversation being played, if one is.
#[derive(Resource, Default)]
pub struct Dialogue(Option<Playing>);

// Read by the remote control alone (remote.rs).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl Dialogue {
    /// Ends the conversation playing without its end (an area transition takes the party away, a load or the start menu
    /// replaces the world): its participants unfrozen, the game mode it came from back. Its end action is not run
    /// (inferred, #169: the engine deletes the conversation, so runs it, but where in the transition or the load is not
    /// read; a load's world is replaced, and with it what the action would have set).
    pub fn stop(&mut self, world: &mut ScriptWorld) {
        if let Some(mut playing) = self.0.take() {
            finish(world, &mut playing);
        }
    }

    pub fn is_playing(&self) -> bool {
        self.0.is_some()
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
        Some(speaker_of(world, playing.owner, l))
    }

    /// The conversation's owner (dialog +0x170, the conversation's +0x28).
    pub fn owner(&self) -> Option<u32> {
        self.0.as_ref().map(|p| p.owner)
    }

    /// Whether the line shown offers one reply alone, an empty continue (which the engine takes by
    /// itself once the line's cut has finished, 0x0068DED1).
    pub fn lone_continue(&self, talks: &Talks) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| paragon_core::staging::lone_reply(p.replies.len(), p.first_reply_empty(talks)))
    }

    /// Whether the conversation's line has a voice playing at `now` (the player's lines speaking, +0xE8, which
    /// `CutscenePlayer::IsFinished` 0x007CD290 waits on for a PlayUntilVo cut).
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.0.as_ref().is_some_and(|p| p.voice_until.is_some_and(|t| now < t))
    }

    /// Whether the line's reply is a lone one and the offer shows no "(Continue.)": the one `GameModeDialog::Update` takes by
    /// itself when the line's cut has finished (0x0068DED1: one reply, whose text is empty, and +0x1B4 clear).
    pub fn continue_by_cut(&mut self, talks: &Talks, shows_continue: bool) {
        if !shows_continue
            && self.lone_continue(talks)
            && let Some(p) = self.0.as_mut()
        {
            p.continue_now = true;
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

    /// A line cut with no voice of its own, its speak-line actions being all the voice it has (DAOLib dev/PLOTS.md, "the
    /// line's own voice isn't played"): the line is not voiced after all, and what waits on its voice goes on.
    pub fn cut_is_silent(&mut self, file: &str, line: u32, now: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line && p.spoken) {
            p.spoken = false;
            p.voice_until = Some(now);
        }
    }

    /// The conversation's camera offset (+0x80): what the last line's cut left, which the next one begins with
    /// (`MakeLineCutscene` 0x007F0B19) and fades away over its first 3 s.
    pub fn camera_offset(&self) -> Vec3 {
        self.0.as_ref().map_or(Vec3::ZERO, |p| p.camera_offset)
    }

    pub fn set_camera_offset(&mut self, offset: Vec3) {
        if let Some(p) = self.0.as_mut() {
            p.camera_offset = offset;
        }
    }

    /// The creatures its line cuts have bound now.
    pub fn bound_objects(&self) -> Vec<u32> {
        self.0.as_ref().map_or_else(Vec::new, |p| p.participants.bound_ids())
    }

    /// The participants its line cuts bind and let go (cutscene.rs).
    pub fn participants_mut(&mut self) -> Option<&mut Participants> {
        self.0.as_mut().map(|p| &mut p.participants)
    }

    /// The NPC line shown: the conversation's file, the line's index, the line, and the owner.
    pub fn current_line(&self) -> Option<(String, u32, ConversationLine, u32)> {
        let playing = self.0.as_ref()?;
        let l = line(&playing.conversation, playing.line)?.clone();
        Some((playing.file.clone(), playing.line, l, playing.owner))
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
        now: f32,
    ) -> Option<crate::ui::tree::ConversationView> {
        let playing = self.0.as_ref()?;
        let npc = line(&playing.conversation, playing.line)?;
        let offered = playing.offered && !held;
        // OfferReplies (0x007F1E19) passes the NPC line's NoVOIngame as +0x1B4.
        let continue_text = npc.no_vo_in_game && !cut_runs_on;
        Some(crate::ui::tree::ConversationView {
            line: talks.text(npc.text),
            responses: playing
                .replies
                .iter()
                .filter(|_| offered)
                .filter_map(|r| line(&playing.conversation, *r))
                .map(|l| talks.reply(l, continue_text))
                .collect(),
            ready: offered,
            has_voice: playing.spoken,
            voice_over: playing.voice_until.is_some_and(|t| now >= t),
            picture: if playing.slideshow {
                self.picture()
            } else {
                String::new()
            },
            slideshow: playing.slideshow,
        })
    }

    /// Whether the line's replies are on offer, so a reply can be chosen: past the line's offer time, not held back by its
    /// cut. In the game they are not shown before, so there is nothing to choose. The post-skip lockout does not hold a reply
    /// back (`QueueReply` 0x0068D020 tests the index alone); only Skip waits it out.
    pub fn offering(&self, held: bool, now: f32) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| !p.replies.is_empty() && (p.offered || now >= p.offer_at) && !held)
    }

    /// How many replies the line offers (a skip is `0` to `DialogueInput`, a reply its number from 1).
    #[cfg(feature = "gui")]
    pub fn reply_count(&self) -> usize {
        self.0.as_ref().map_or(0, |p| p.replies.len())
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

/// The conversation's systems, which the cutscenes' run before.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogueSystems;

/// A choice given from outside (the remote control): the reply's number from 1, or 0 to go on past
/// a line with none; taken as the keys are.
#[derive(Resource, Default)]
pub struct DialogueInput(pub Option<usize>);

struct Playing {
    owner: u32,
    owner_tag: String,
    /// The conversation's file, without its extension.
    file: String,
    conversation: Conversation,
    /// The NPC line shown, and the player lines it offers.
    line: u32,
    replies: Vec<u32>,
    /// The lines spoken that show once in a conversation (Visibility 1).
    once: HashSet<u32>,
    /// The line whose voice was asked for, and when that voice ends (none without one, or a line cut's until its speak-line
    /// action has started).
    voiced: Option<u32>,
    voice_until: Option<f32>,
    /// The line has a voice (the movie's `Conversation.HasVO`), a line cut's before its action has started too.
    spoken: bool,
    /// When the line's replies are offered: its timer, the voice's length less 0.3 s, run out (at
    /// once with no voice), or the line skipped (lib-agent-2's reading of ShowLine 0x0068E250).
    offer_at: f32,
    offered: bool,
    /// Skip is ignored for a second after the update takes a lone continue (`+0x258`, `paragon_core::staging::Lockout`).
    lockout: paragon_core::staging::Lockout,
    /// A line cut's finish asked for the lone empty reply to be taken (`Dialogue::continue_by_cut`).
    continue_now: bool,
    /// Lines passed over in a row (the conversation's +0x90, 0x007F1EF0): a shown line sets it to 0.
    passed: u32,
    /// A slideshow's (BeginSlideshow, built forced): no participants, the Slideshow scene, which shows each line's picture.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    slideshow: bool,
    /// Its end action (ConversationEnd, 12003), run as it goes (`close`).
    end: PlotCheck,
    /// Ambient (+0x35): set by the first ambient line after the first (`show_line`), when it is handed over as a bark.
    ambient: bool,
    /// A line played (+0x3C set): PlayLine's ambient switch is on its branch for a line after the first (0x007F1FBE).
    started: bool,
    /// The journal's record for it is open (`Journal::BeginConversationRecord`), made at its first shown line.
    recorded: bool,
    /// Its participants, the owner and the hero, bound (frozen in dialogue mode); a release (0x007F0790) lets go only a
    /// bound one. How the engine binds these two is not read (inferred, #169: its dialogue mode's own freeze); the list below
    /// holds the creatures its line cuts bind.
    bound: bool,
    /// The creatures its line cuts have bound (`Conversation` +0x70).
    participants: Participants,
    /// The camera offset its line cuts hand on (`Conversation` +0x80, zero from the constructor 0x007F1850).
    camera_offset: Vec3,
}

impl Playing {
    /// Whether the first reply offered is the empty "continue" (`Skip` 0x0068DC10 and the update's lone-reply test, 0x0068DDD0).
    fn first_reply_empty(&self, talks: &Talks) -> bool {
        self.replies
            .first()
            .is_some_and(|&r| line(&self.conversation, r).is_some_and(|r| talks.text(r.text).is_empty()))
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

/// The entry's steps done, in the order they came: the controlled creature and the owner idle at once (`MovementController::
/// HardStop` 0x00A63AF0, [`hard_stop`](crate::scripting::performer::hard_stop); the controlled creature's `SetState(0)` is taken as
/// the same, INFERRED #169), the owner in its pause with the weight jumping (blend -1.0), then turned on its feet toward the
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
                    EntryStep::Face(way) => walker.turning = Some(f32::atan2(-way[0], way[1])),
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

/// How near the hero must be to a bark's speaker for its line to show (and its voice to play).
const BARK_RANGE: f32 = 35.0;

/// "(Continue.)": an empty reply's text after a line with no voice in game (AddResponse 0x00690ABC).
#[cfg(feature = "gui")]
const CONTINUE: u32 = 181162;

/// A bark under way: its text over its speaker, the line shown and when it ends.
#[derive(Component)]
pub(crate) struct Bark {
    owner: u32,
    owner_tag: String,
    speaker: u32,
    conversation: Conversation,
    line: u32,
    until: f32,
    /// The line is voiced: the floaty layer shows a voiced line's text only with the subtitles above 1 (PlayLine 0x006FE4A0).
    voiced: bool,
    /// The lines spoken that show once in a conversation (Visibility 1).
    once: HashSet<u32>,
    /// Its conversation's end action, run as the bark goes (finished or replaced).
    end: PlotCheck,
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl Bark {
    /// The line spoken, its speaker, and whether it is voiced: what the floaty layer shows of it (floaty.rs).
    pub(crate) fn line(&self) -> u32 {
        self.line
    }

    pub(crate) fn speaker(&self) -> u32 {
        self.speaker
    }

    pub(crate) fn voiced(&self) -> bool {
        self.voiced
    }
}

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub(crate) fn hero_female(world: &ScriptWorld) -> bool {
    world
        .0
        .get(world.0.hero())
        .is_some_and(|h| h.state.get("gender") == Some(&2))
}

/// Whether the hero is within a bark's range of its speaker, in its area (0x006FF3CD: the controlled creature's, taken
/// as the hero, inferred, #169).
fn near_hero(world: &ScriptWorld, speaker: u32) -> bool {
    match (world.0.get(speaker), world.0.get(world.0.hero())) {
        (Some(s), Some(h)) => {
            s.area == h.area && Vec3::from_array(s.position).distance(Vec3::from_array(h.position)) <= BARK_RANGE
        }
        _ => false,
    }
}

/// A line's voice, unless it is the player's or marked to play without one in the game.
fn voice_of(voices: &Voices, world: &ScriptWorld, c: &Conversation, l: &ConversationLine) -> Option<VoiceClip> {
    if l.no_vo_in_game || l.player {
        return None;
    }
    voices.voice(&c.voice_bank, l.text, hero_female(world))
}

/// The object who speaks a line: its tag's, the owner for OWNER or none, the party's leader for PLAYER
/// (`Conversation::LineSpeaker` 0x007F0210 through the resolver 0x007F2D80: PLAYER is the party's +0x1E8, the leader,
/// so the city gates' reserve answers for the hero they stand in for, #297).
pub(crate) fn speaker_of(world: &ScriptWorld, owner: u32, line: &ConversationLine) -> u32 {
    let tag = line.speaker.as_str();
    if tag.is_empty() || tag.eq_ignore_ascii_case("OWNER") {
        owner
    } else if tag.eq_ignore_ascii_case("PLAYER") {
        paragon_core::leader(&world.0)
    } else {
        // The tag's first active object: the engine never plays a line with an inactive speaker,
        // so one with none falls back to the owner (lib-agent-2's reading of the lines).
        world
            .0
            .tagged(tag)
            .into_iter()
            .find(|&id| world.0.get(id).is_some_and(|o| o.active))
            .unwrap_or(owner)
    }
}

/// A line's switches of one time (its start, or after it): each object of the tag, inactive ones
/// included, activated or deactivated (ConversationLineActive, DAOLib #178).
fn switch(world: &mut ScriptWorld, l: &ConversationLine, at_start: bool) {
    for (tag, value) in &l.switches {
        let (activate, start) = match value {
            1 => (true, true),
            2 => (true, false),
            3 => (false, true),
            4 => (false, false),
            _ => continue,
        };
        if start != at_start || tag.is_empty() {
            continue;
        }
        if let Some(o) = world.0.by_tag(tag, 0).and_then(|id| world.0.get_mut(id)) {
            o.active = activate;
        }
    }
}

/// Whether an NPC line is passed over: its skip set, or no text and no cutscene; an ambient line on
/// no text alone (lib-agent-2's reading). It is not shown, but it is spoken and its action done.
fn passed_over(talks: &Talks, l: &ConversationLine) -> bool {
    let empty = talks.text(l.text).is_empty();
    !l.player
        && if l.ambient {
            empty
        } else {
            l.skip || (empty && !l.cutscene)
        }
}

/// A conversation's end: its participants unfrozen, the controller's take (a mode asked during it, else the standing
/// base), the owner's ambient behaviour going on.
fn finish(world: &mut ScriptWorld, playing: &mut Playing) {
    unfreeze(world, playing.owner);
    // Each creature its line cuts bound released (0x007F2D75, ReleaseAllParticipants 0x007F0870: ReleaseLookAt 0x007F2800):
    // its looks built again from what it has equipped (RebuildAppearanceFromEquipment 0x006C1BF0), the helmet the cuts took
    // off back on.
    let released = playing.participants.release_all(false);
    release_effects(world, &released);
    // The conversation's +0x2BC set (0x0068D810), the controller takes what was asked during it, the stack first (a mode
    // asked from a reply: ShowStartMenu's start menu, #251), else its standing base mode, explore or combat, never the
    // stack mode the conversation was asked from (a cutscene, a screen, a movie, DAOLib CUTSCENES.md "The request"/"Who
    // takes it": the base slot isn't cleared when a request is taken; #141: mode 5 kept after the opening conversation)
    // (`World::leave_dialogue`). A cutscene a reply loaded (LoadCutscene) is such a stack request, its cut waiting with
    // it (`World::load_cutscene`): the conversation ends into it, the host plays it from there, and the HUD stays down
    // while it plays (the Joining's, #187; the game lists none of the HUD's scenes in GM_CUTSCENE). A line's own cut is
    // not a mode request: it plays in mode 4 for its line (cutscene.rs `follow_dialogue`).
    world.0.leave_dialogue();
    end(world, playing.owner);
}

/// A dialogue gone (`~Conversation` 0x007F0F50, as dialogue mode deletes it): its end action first, its answer dropped
/// (0x007F0FE8; the next push is 0x007F0870's 0), then its participants released and dialogue mode left (`finish`).
/// That the end action's script runs before the controller's take (`World::leave_dialogue`) is inferred (#169):
/// MarkFinished (0x0068D810) comes before the delete, but where the take falls between them is not read.
fn close(run: &mut Runner<'_>, playing: &mut Playing) {
    // Its participants are no longer the scene's own from the destructor's first store (+0x94, 0x007F0F50), the end action
    // included (`World::object_in_dialog_or_cutscene`).
    run.world.0.conversation_ending = true;
    run_action(run, &playing.end, playing.ambient);
    finish(run.world, playing);
    run.world.0.conversation_ending = false;
}

/// The owner and the hero let go (the participants' release 0x007F0790): no longer frozen, and their CREATURE_SPAWN_DEAD
/// read again (0x007F2800, at 0x007F2B12).
fn unfreeze(world: &mut ScriptWorld, owner: u32) {
    let hero = world.0.hero();
    world.0.frozen.remove(&owner);
    world.0.frozen.remove(&hero);
    world.0.spawn_dead_pending.extend([owner, hero]);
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
                (
                    talk_key, test_talk, asked, start, entry_acts, choose, voice_line, show, bark_on, bark_place,
                )
                    .chain()
                    .in_set(DialogueSystems),
            );
    }
}

/// The talk tables' order follows the hero's gender (`Talks::set_female`).
fn talk_tables_follow_hero(world: Option<Res<ScriptWorld>>, talks: Res<Talks>) {
    if let Some(world) = world {
        talks.set_female(hero_female(&world));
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

/// What a conversation's conditions and actions call: the scripts and the plots, the install's (`Installed`) or a test's.
trait ConversationScripts {
    /// A script run at once for `owner` (OBJECT_SELF): the int it returns, if it returns one; an error where RunScript
    /// (0x00A31E70) answers 0 (no such script, the run aborted).
    fn run(&mut self, world: &mut ScriptWorld, name: &str, owner: u32) -> Result<Option<i32>, String>;
    /// A plot's flag as the engine reads it, the plot's script called.
    fn plot_flag(&mut self, world: &mut ScriptWorld, plot: &str, flag: i32, owner: u32) -> bool;
    /// A plot's flag set as the engine sets it (SetPlotFlag 0x0075F7E0), the plot's script told.
    fn set_plot_flag(&mut self, world: &mut ScriptWorld, plot: &str, flag: i32, value: bool, owner: u32);
    /// The name's string reference of a creature made from this template (its LocName), 0xFFFFFFFF for none.
    fn name_strref(&self, _template: &str) -> u32 {
        u32::MAX
    }
}

/// The install's scripts and plots.
struct Installed<'a> {
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: &'a Talks,
}

impl ConversationScripts for Installed<'_> {
    fn run(&mut self, world: &mut ScriptWorld, name: &str, owner: u32) -> Result<Option<i32>, String> {
        crate::scripting::run_now(world, self.install, self.cache, Some(self.talks), name, owner)
    }

    fn plot_flag(&mut self, world: &mut ScriptWorld, plot: &str, flag: i32, owner: u32) -> bool {
        crate::scripting::plots::plot_flag(world, self.install, self.cache, Some(self.talks), plot, flag, owner)
    }

    fn set_plot_flag(&mut self, world: &mut ScriptWorld, plot: &str, flag: i32, value: bool, owner: u32) {
        crate::scripting::plots::set_plot_flag(
            world,
            self.install,
            self.cache,
            Some(self.talks),
            plot,
            flag,
            value,
            owner,
        );
    }

    fn name_strref(&self, template: &str) -> u32 {
        self.install
            .read(&format!("{template}.utc"))
            .ok()
            .and_then(|b| daolib_sys::Creature::parse(&b).ok())
            .and_then(|c| c.name_strref())
            .unwrap_or(u32::MAX)
    }
}

/// What the conditions and actions run with: the world, the scripts, the talk tables, and the owner.
struct Runner<'a> {
    world: &'a mut ScriptWorld,
    scripts: &'a mut dyn ConversationScripts,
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

    /// `IsLineAvailable` (0x007F0D30): the script condition (0x007F0420), the plot condition (0x007EF090), not seen in the
    /// game for Visibility 2 (0x007F0C80), not used in this conversation for Visibility 1 (0x007F05B0) and fewer than 1000
    /// lines passed over in a row (+0x90), all evaluated and ANDed with `&`, none skipped: a failed script still has its
    /// plot condition asked, and its plot script run.
    fn available(&mut self, once: &HashSet<u32>, i: u32, l: &ConversationLine) -> bool {
        let script = self.script_holds(l);
        let plot = self.plot_holds(l);
        let unseen = visible(self.world, once, i, l);
        script & plot & unseen & (self.passed < 1000)
    }

    /// The line's script condition (`RunLineConditionScript` 0x007F0420; the script must run, answer an int and not 0). It
    /// first sets the client app's +0x210 to the condition's parameter and +0x214 to the line's own ConversationLineAmbient
    /// (12207), whether or not it has a script (stores at 0x007F0486 and 0x007F04CA). No script is true.
    fn script_holds(&mut self, l: &ConversationLine) -> bool {
        let check = &l.condition;
        self.world.0.conversation_globals = paragon_core::ConversationGlobals {
            parameter: check.parameter,
            ambient: l.ambient,
        };
        if check.script.is_empty() {
            return true;
        }
        match self.scripts.run(self.world, &check.script, self.owner) {
            Ok(Some(answer)) => answer != 0,
            Ok(None) => false,
            Err(e) => {
                warn!("conversation condition {}: {e}", check.script);
                false
            }
        }
    }

    /// The line's plot condition (`PlotConditionHolds` 0x007EF090): no plot is true, else the flag's value (the plot's
    /// script called, as the engine's GetPlotFlag does) is the test.
    fn plot_holds(&mut self, l: &ConversationLine) -> bool {
        let check = &l.condition;
        if check.plot.is_empty() || check.flag < 0 {
            return true;
        }
        let set = self.scripts.plot_flag(self.world, &check.plot, check.flag, self.owner);
        set == (check.test != 0)
    }
}

/// A conversation's action (`RunAction` 0x007EEDC0: a line's, a reply's through 0x007F0560, the end's through
/// `~Conversation`), in its order:
/// 1. the client app's +0x210 = the action's parameter (0x007EEDF1), what GetConversationEntryParameter reads;
/// 2. +0x214 = the conversation's ambient flag (+0x35, 0x007EEE00), what DialogIsAmbient reads; neither restored after;
/// 3. its script, if it names one, run with the conversation's owner as OBJECT_SELF (0x007EEE1C–0x007EEE3E);
/// 4. then, whatever the script did, a plot named has its flag set to the test (0x007EEE59, `setnz` at 0x007EEE96): the
///    test is the value written, not a condition.
///
/// It answers whether the script could be run (RunScript's 1 after a balanced run, 0 for a missing script or an aborted
/// run, 0x00A31E70), not what the script returned. The engine also answers false when a plot is named and there is no
/// party plot manager (0x007EEEDA); Paragon's world always has its plots. The flag is not tested by the engine: a flag of
/// -1 goes to SetPlotFlag, which finds no such flag and leaves (0x00760203; inferred there that -1 is never a flag), so
/// here it is not passed. A run's unbalanced stack (RunScript's 0 at 0x00A32058–0x00A32087) is not told apart: Paragon's
/// machine answers such a run as run (inferred, #169).
fn run_action(run: &mut Runner<'_>, check: &PlotCheck, ambient: bool) -> bool {
    run.world.0.conversation_globals = paragon_core::ConversationGlobals {
        parameter: check.parameter,
        ambient,
    };
    let mut ran = true;
    if !check.script.is_empty()
        && let Err(e) = run.scripts.run(run.world, &check.script, run.owner)
    {
        warn!("conversation action {}: {e}", check.script);
        ran = false;
    }
    if !check.plot.is_empty() && check.flag >= 0 {
        run.scripts
            .set_plot_flag(run.world, &check.plot, check.flag, check.test != 0, run.owner);
    }
    ran
}

fn line(c: &Conversation, i: u32) -> Option<&ConversationLine> {
    c.lines.get(i as usize).and_then(Option::as_ref)
}

/// Whether a line's Visibility lets it be offered: not yet spoken in this conversation (1), or in
/// this game (2).
fn visible(world: &ScriptWorld, once: &HashSet<u32>, i: u32, l: &ConversationLine) -> bool {
    match l.visibility {
        1 => !once.contains(&i),
        2 => !world.0.lines_spoken.contains(&l.text),
        _ => true,
    }
}

/// A line spoken, kept if its Visibility shows it once.
fn spoken(world: &mut ScriptWorld, once: &mut HashSet<u32>, i: u32, l: &ConversationLine) {
    match l.visibility {
        1 => _ = once.insert(i),
        2 => _ = world.0.lines_spoken.insert(l.text),
        _ => {}
    }
}

/// The first line of `candidates` of the kind wanted that may be offered and whose condition holds.
fn first_holding(
    run: &mut Runner<'_>,
    c: &Conversation,
    candidates: &[u32],
    player: bool,
    once: &HashSet<u32>,
) -> Option<u32> {
    candidates
        .iter()
        .copied()
        .find(|&i| line(c, i).is_some_and(|l| l.player == player && run.available(once, i, l)))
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
    let left = line(c, cur)?.clone();
    switch(run.world, &left, false);
    let reply = match reply {
        Some(reply) => reply,
        None if !ambient => return first_holding(run, c, &left.children, false, once),
        None => {
            let reply = first_holding(run, c, &left.children, true, once)?;
            switch(run.world, &left, false);
            reply
        }
    };
    let r = line(c, reply)?.clone();
    switch(run.world, &r, true);
    spoken(run.world, once, reply, &r);
    let ran = run_action(run, &r.action, ambient);
    switch(run.world, &r, false);
    if !ran {
        return None;
    }
    first_holding(run, c, &r.children, false, once)
}

/// Shows an NPC line: its switches at its start, its action done, the replies it offers found. A
/// line passed over goes on by itself where none of its replies has text (through the first that
/// holds) or it has none (to its first NPC child that holds): OfferReplies' pass-through (0x007F1E78), whose Advance's
/// false it passes up. None ends the conversation. A line that made the conversation ambient stops here: it goes on as
/// a bark (`Playing::ambient`, the caller's to hand over).
fn arrive(run: &mut Runner<'_>, playing: &mut Playing, npc: u32) -> bool {
    let going_on = arrive_through(run, playing, npc);
    playing.passed = run.passed;
    going_on
}

/// The loop of `arrive`: PlayLine counts a line passed over (+0x90 + 1, 0x007F1EF0) and a shown one sets the count to 0;
/// the pass-through ends when IsLineAvailable fails at 1000 in a row, where it used to end at 64.
fn arrive_through(run: &mut Runner<'_>, playing: &mut Playing, npc: u32) -> bool {
    let mut npc = npc;
    loop {
        if !show_line(run, playing, npc) {
            return false;
        }
        if playing.ambient {
            return true;
        }
        let l = match line(&playing.conversation, npc) {
            Some(l) => l.clone(),
            None => return false,
        };
        if !passed_over(run.talks, &l) {
            run.passed = 0;
            return true;
        }
        run.passed += 1;
        let worded = playing
            .replies
            .iter()
            .any(|&r| line(&playing.conversation, r).is_some_and(|r| !run.talks.text(r.text).is_empty()));
        if worded {
            return true;
        }
        let reply = playing.replies.first().copied();
        let next = advance(run, &playing.conversation, &mut playing.once, npc, reply, false);
        match next {
            Some(n) => npc = n,
            None => return false,
        }
    }
}

/// An NPC line made the one shown (PlayLine 0x007F1EF0): its switches at its start, PlayLine's ambient switch, its
/// action, kept as spoken, and the replies it offers.
///
/// The ambient switch, for a line after the first (0x007F1FF0–0x007F2069): an ambient line (12207) releases every
/// participant (0x007F0870(0)), the conversation ambient or not; the first such, the conversation not yet ambient, also
/// drops the player from the participants (RemoveParticipant 0x007F1370) and makes it ambient (+0x35 = 1, 0x007F2033),
/// and the caller then leaves dialogue mode without deleting it (GameModeDialog::EndConversation 0x0068F640) and hands it
/// to the ambient manager (StartAmbient 0x006FF9E0, `begin_bark`). Here the participants are the owner and the hero,
/// both let go; a bark's are frozen by nothing, so its later ambient lines' release does nothing. The release sends the
/// owner AMBIENT_CONTINUE as a dialogue's end does (inferred, #169: that 0x007F0790 reaches 0x007F2800). That the line's
/// action runs after the switch, so sees DialogIsAmbient 1, is inferred (#169): it is in PlayLine's part after
/// 0x007F206E, not read here.
fn show_line(run: &mut Runner<'_>, playing: &mut Playing, npc: u32) -> bool {
    let Some(l) = line(&playing.conversation, npc).cloned() else {
        return false;
    };
    switch(run.world, &l, true);
    if !l.ambient && !passed_over(run.talks, &l) {
        // GameModeDialog::ShowLine (0x0068E3D4) adds the line to the journal's newest conversation (AddConversationLine
        // 0x006F25E0): the speaker's name strref and the line's. The dialogue mode opens the record (BeginConversation
        // 0x0069156F) when the start ends on a line to show, so a line passed over (a blank one, which no saved record
        // holds) is not added and a conversation that goes ambient before one is shown has no record; both seen against the
        // original's saves (#373). The strref of a speaker with no name (the hero's, which the player gave) is INFERRED (#169).
        if !std::mem::replace(&mut playing.recorded, true) {
            run.world.0.journal.begin_conversation();
        }
        let speaker = speaker_of(run.world, playing.owner, &l);
        let name = run
            .world
            .0
            .get(speaker)
            .map_or(u32::MAX, |o| run.scripts.name_strref(&o.resref));
        run.world.0.journal.add_conversation_line(name, l.text);
    }
    if playing.started && l.ambient && std::mem::take(&mut playing.bound) {
        // ReleaseAllParticipants (0x007F0870(0)), the cut-bound ones with the owner and the hero.
        let released = playing.participants.release_all(false);
        release_effects(run.world, &released);
        unfreeze(run.world, playing.owner);
        end(run.world, playing.owner);
    }
    if playing.started && l.ambient {
        playing.ambient = true;
    }
    playing.started = true;
    run_action(run, &l.action, playing.ambient);
    spoken(run.world, &mut playing.once, npc, &l);
    playing.line = npc;
    let mut offered: Vec<u32> = l
        .children
        .iter()
        .copied()
        .filter(|&i| line(&playing.conversation, i).is_some_and(|r| r.player && run.available(&playing.once, i, r)))
        .collect();
    // As the engine offers them (lib-agent-2: OfferReplies 0x007F1A40, ShowResponses 0x00690B70):
    // those with text, the empty "continue" only where none has; the first with FastPath moved to
    // the top, the rest in the file's order; six at most.
    let worded = |i: &u32| line(&playing.conversation, *i).is_some_and(|r| !run.talks.text(r.text).is_empty());
    if offered.iter().any(worded) {
        offered.retain(worded);
    }
    if let Some(at) = offered
        .iter()
        .position(|&i| line(&playing.conversation, i).is_some_and(|r| r.fast_path))
    {
        let fast = offered.remove(at);
        offered.insert(0, fast);
    }
    offered.truncate(6);
    playing.replies = offered;
    true
}

fn end(world: &mut ScriptWorld, owner: u32) {
    // EVENT_TYPE_AMBIENT_CONTINUE (1026), object 0 the creature itself.
    let mut e = paragon_core::EventData::new(1026);
    e.target = owner;
    e.creator = owner;
    e.objects = vec![owner];
    let at = world.0.now;
    world.0.queue(paragon_core::Queued {
        at,
        event: e,
        script: None,
    });
}

#[allow(clippy::too_many_arguments)]
fn start(
    mut commands: Commands,
    time: Res<Time>,
    mut starts: MessageReader<StartConversation>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut dialogue: ResMut<Dialogue>,
    barks: Query<(Entity, &Bark)>,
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
            talks: &talks,
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner: s.owner,
            passed: 0,
        };
        let file = s.file.strip_suffix(".dlg").unwrap_or(&s.file);
        let conversation = match install
            .0
            .read(&format!("{file}.dlg"))
            .and_then(|b| Conversation::parse(&b))
        {
            Ok(c) => c,
            Err(e) => {
                warn!("conversation {file}: {e}");
                run.world.0.refuse_conversation();
                continue;
            }
        };
        let end_of = end_action(&conversation);
        let once = HashSet::new();
        let first = match open_at.0.take() {
            Some(at) => Some(at),
            None => first_holding(&mut run, &conversation, &conversation.starts.clone(), false, &once),
        };
        let Some(first) = first else {
            info!("conversation {file}: no opening line holds");
            // Start failed, and GameModeDialogData deletes the conversation all the same, so its end action runs
            // (0x0068CC0D; inferred, #169, that this happens in play).
            run_action(&mut run, &end_of, false);
            run.world.0.refuse_conversation();
            continue;
        };
        // The line the start ends on (PlayLine's, through the empty and Skip lines: Conversation::Start tests
        // IsLineAmbient on it, 0x007F2342; DAOLib 034173c: PLOTS.md:35 and TURN_BASED.md:538, where the surrender asks twice
        // and the second plays as a bark): ambient, it plays as a bark and refuses
        // dialogue mode, so the next request is taken at once.
        // A forced one (the slideshow's) plays in dialogue mode all the same (0x0068FDE3: the mode's enter goes on when
        // Conversation::Start refuses and the force byte is set).
        let opening_ambient = !s.forced && line(&conversation, first).is_some_and(|l| l.ambient);
        let bark = if opening_ambient {
            run.world.0.refuse_conversation();
            BarkStart {
                owner: s.owner,
                owner_tag: s.tag.clone(),
                conversation,
                line: first,
                once,
                end: end_of,
                act: true,
            }
        } else {
            // A conversation clears its owner's barks.
            clear_barks(&mut commands, &mut run, &barks, &mut ended, |b| b.owner == s.owner);
            let mut playing = Playing {
                owner: s.owner,
                owner_tag: s.tag.clone(),
                file: file.to_owned(),
                conversation,
                line: first,
                replies: Vec::new(),
                once,
                voiced: None,
                offer_at: 0.0,
                offered: false,
                lockout: Default::default(),
                continue_now: false,
                passed: 0,
                voice_until: None,
                spoken: false,
                slideshow: s.forced,
                end: end_of,
                ambient: false,
                started: false,
                recorded: false,
                bound: false,
                participants: Participants::default(),
                camera_offset: Vec3::ZERO,
            };
            if !arrive(&mut run, &mut playing, first) {
                run_action(&mut run, &playing.end, playing.ambient);
                end(run.world, s.owner);
                run.world.0.refuse_conversation();
                continue;
            }
            if playing.ambient || (!s.forced && line(&playing.conversation, playing.line).is_some_and(|l| l.ambient)) {
                // Its action was done as the line was reached.
                run.world.0.refuse_conversation();
                BarkStart {
                    owner: s.owner,
                    owner_tag: s.tag.clone(),
                    conversation: playing.conversation,
                    line: playing.line,
                    once: playing.once,
                    end: playing.end,
                    act: false,
                }
            } else if s.forced {
                // A slideshow has no participants (0x0068CEE0(-1, -1, ...)): none is frozen or turned.
                info!("slideshow {file}");
                run.world.0.enter_conversation();
                dialogue.0 = Some(playing);
                continue;
            } else {
                info!("conversation {file} with {}", s.tag);
                // Dialogue mode (4), forced, as the engine's own switch is; its participants, the
                // owner and the hero, frozen (lib-agent-2: only they stop; the world goes on).
                let hero = run.world.0.hero();
                run.world.0.enter_conversation();
                run.world.0.frozen.insert(s.owner);
                run.world.0.frozen.insert(hero);
                playing.bound = true;
                // The mode's entry (BeginConversation 0x006913E0): the controlled creature stops, and the owner's commands are
                // cleared, it plays its pause, stops and turns to the camera partner.
                let controlled = paragon_core::controlled(&run.world.0);
                let partner =
                    paragon_core::staging::partner_is(controlled, s.owner, hero, paragon_core::OBJECT_INVALID);
                let at = |id: u32| run.world.0.get(id).map(|o| o.position);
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
                dialogue.0 = Some(playing);
                continue;
            }
        };
        info!("bark {file} by {}", s.tag);
        let mut out = BarkOut {
            commands: &mut commands,
            voices: &voices,
            speak: &mut speak,
            rows: &mut rows,
            tags: &tags,
            now: time.elapsed_secs(),
        };
        begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
    }
}

/// A conversation handed to the ambient manager (StartAmbient 0x006FF9E0): its owner, the line it is at, and whether
/// that line's switches and action are still to be done (an opening ambient line, which the mode's enter plays itself,
/// 0x007F2370; a line reached in PlayLine has had them).
struct BarkStart {
    owner: u32,
    owner_tag: String,
    conversation: Conversation,
    line: u32,
    once: HashSet<u32>,
    end: PlotCheck,
    act: bool,
}

/// What a bark's start writes to: its entity, its voice and gesture, its text.
struct BarkOut<'a, 'c, 's, 'x, 'y> {
    commands: &'a mut Commands<'c, 's>,
    voices: &'a Voices,
    speak: &'a mut MessageWriter<'x, Speak>,
    rows: &'a mut MessageWriter<'y, crate::scripting::performer::PlayRow>,
    tags: &'a [(String, String)],
    now: f32,
}

/// The barks the test picks removed, each one's conversation's end action run first, ambient (the manager deletes it:
/// 0x006FF020 at 0x006FF148, so `~Conversation`'s end action, 0x007F0F50). That a bark cleared (0x006FF8E0, by a
/// conversation's or another bark's start) goes the same way is inferred (#169).
fn clear_barks(
    commands: &mut Commands,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    clear: impl Fn(&Bark) -> bool,
) {
    for (entity, bark) in barks {
        if clear(bark) && ended.insert(entity) {
            run_action(&mut run.for_owner(bark.owner), &bark.end, true);
            commands.entity(entity).despawn();
        }
    }
}

/// A bark's priority in the ambient manager (entry +0x18, a double): where it comes from is not read, so all are equal
/// (inferred, #169), a bark playing for its speaker then refusing another's.
const BARK_PRIORITY: f64 = 0.0;

/// What the ambient manager answers a line's request (`CAmbientDialogManager::RequestLine` 0x006FFAA0, which answers true
/// or false; the admission 0x006FF190).
#[derive(Debug, PartialEq, Eq)]
enum Request {
    /// False: PlayLine fails (0x007F209E).
    Refused,
    /// True, the entry not armed (0x006FF3CD): the speaker is missing, in another area or beyond 35 m, and the bark is
    /// never played.
    Silent,
    /// True, armed, played once loaded (0x006FFAE4, or `Update` 0x006FF570 later).
    Plays,
}

/// The admission (0x006FF190): refused while the speaker is in the running conversation (game mode 4 and 0x0068CC30; the
/// reading is [I] there); refused where an active bark of the same speaker has a priority at least ours, else it is
/// stopped (0x006FF020; the indexes into `active` returned, ascending). Then silent unless `near` (the speaker is in the
/// hero's area and within 35.0 of it, `near_hero`). The reading's "same speaker or 0x007F0930 matches" is taken as the
/// same speaker alone (inferred, #169: 0x007F0930 is not read).
fn request_line(
    in_conversation: bool,
    speaker: u32,
    priority: f64,
    active: &[(u32, f64)],
    near: bool,
) -> (Request, Vec<usize>) {
    if in_conversation {
        return (Request::Refused, Vec::new());
    }
    let mut stopped = Vec::new();
    for (i, &(other, theirs)) in active.iter().enumerate() {
        if other != speaker {
            continue;
        }
        if theirs >= priority {
            return (Request::Refused, Vec::new());
        }
        stopped.push(i);
    }
    (if near { Request::Plays } else { Request::Silent }, stopped)
}

/// A bark begun (StartAmbient 0x006FF9E0, keyed by its owner): its owner's barks cleared (0x006FF8E0), its
/// line done if it is still to be, shown over its speaker and voiced while the hero is near.
fn begin_bark(
    out: &mut BarkOut<'_, '_, '_, '_, '_>,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    b: BarkStart,
) {
    let Some(opening) = line(&b.conversation, b.line).cloned() else {
        return;
    };
    let mut once = b.once;
    let speaker = speaker_of(run.world, b.owner, &opening);
    clear_barks(out.commands, run, barks, ended, |bark| bark.owner == b.owner);
    if b.act {
        // An opening ambient line's action sees DialogIsAmbient 1 (DAOLib dev/PLOTS.md, "How it plays": +0x214 is 1 in an
        // ambient line's script; inferred, #169, for the opening line, which the mode's enter plays, 0x007F2370).
        switch(run.world, &opening, true);
        run_action(&mut run.for_owner(b.owner), &opening.action, true);
        spoken(run.world, &mut once, b.line, &opening);
    }
    // The ambient manager's request for the line (PlayLine 0x007F2097 -> RequestLine 0x006FFAA0). No dialogue is running
    // here (`start` takes a request only while none plays, and a conversation turned bark has released its participants).
    let live: Vec<(Entity, &Bark)> = barks.iter().filter(|(e, _)| !ended.contains(e)).collect();
    let active: Vec<(u32, f64)> = live.iter().map(|(_, bark)| (bark.speaker, BARK_PRIORITY)).collect();
    let near = near_hero(run.world, speaker);
    let (request, stopped) = request_line(false, speaker, BARK_PRIORITY, &active, near);
    for i in stopped {
        let (entity, bark) = live[i];
        ended.insert(entity);
        run_action(&mut run.for_owner(bark.owner), &bark.end, true);
        out.commands.entity(entity).despawn();
    }
    match request {
        Request::Refused => {
            // PlayLine fails (0x007F209E), the conversation is deleted: its end action runs.
            info!("bark by {} refused: a bark of its speaker plays", b.owner_tag);
            run_action(&mut run.for_owner(b.owner), &b.end, true);
            return;
        }
        // Accepted and never played (0x006FF3CD: beyond 35 m or in another area): the manager's entry is never armed, so
        // never advances; not kept here (its end action, when the entry is cleared, is not run: inferred, #169).
        Request::Silent => return,
        Request::Plays => {}
    }
    bark_gesture(out.rows, speaker, &opening);
    // The voice is read from the install at once, so loaded when requested: whatever Update 0x006FF570 would wait for
    // (`_m.fxe`, `.fev`, 0x006FE2F0) is not waited for here (inferred, #169).
    let voice = voice_of(out.voices, run.world, &b.conversation, &opening);
    let text = plain_line(out.tags, run.world, &run.talks.text(opening.text));
    let bark = out.commands.spawn((
        Bark {
            owner: b.owner,
            owner_tag: b.owner_tag,
            speaker,
            conversation: b.conversation,
            line: b.line,
            until: out.now + bark_seconds(voice.as_ref().map(|v| v.seconds)),
            voiced: voice.is_some(),
            once,
            end: b.end,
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
            after: 0.0,
            slot: VoiceSlot::Bark(bark.id()),
            clip,
            speaker: Some(speaker),
        });
    }
}

/// The conversations the scripts asked for (BeginConversation): the target's own, or the one
/// named, its owner the target; and BeginSlideshow's, owned by no one and forced.
fn asked(
    mut world: ResMut<ScriptWorld>,
    creatures: Query<(&ScriptObject, &Dialog)>,
    mut starts: MessageWriter<StartConversation>,
) {
    if let Some(file) = world.0.interface.slideshow.take() {
        _ = starts.write(StartConversation {
            owner: paragon_core::OBJECT_INVALID,
            tag: String::new(),
            file,
            forced: true,
        });
    }
    for (_initiator, target, named) in std::mem::take(&mut world.0.conversations) {
        let file = Some(named)
            .filter(|n| !n.is_empty())
            .or_else(|| creatures.iter().find(|(o, _)| o.0 == target).map(|(_, d)| d.0.clone()));
        let tag = world.0.get(target).map(|o| o.tag.clone()).unwrap_or_default();
        match file {
            Some(file) => {
                _ = starts.write(StartConversation {
                    owner: target,
                    tag,
                    file,
                    forced: false,
                })
            }
            None => warn!("BeginConversation: {tag} has no conversation"),
        }
    }
}

/// T: the nearest creature with a conversation within 4 m of the camera. Paragon's own key for trying conversations,
/// not the game's.
fn talk_key(
    keys: Res<ButtonInput<KeyCode>>,
    dialogue: Res<Dialogue>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    creatures: Query<(&ScriptObject, &GlobalTransform, &Dialog, &Name)>,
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
        .map(|(o, at, d, _)| (o, at.translation().distance(eye), d))
        .filter(|(_, d, _)| *d < 4.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match nearest {
        Some((o, _, d)) => {
            let tag = world.0.get(o.0).map(|o| o.tag.clone()).unwrap_or_default();
            starts.write(StartConversation {
                owner: o.0,
                tag,
                file: d.0.clone(),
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
    creatures: Query<(&ScriptObject, &Dialog)>,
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
    match creatures.iter().find(|(o, _)| o.0 == object) {
        Some((_, d)) => {
            _ = starts.write(StartConversation {
                owner: object,
                tag,
                file: d.0.clone(),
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
    let Some(playing) = dialogue.0.as_mut() else { return };
    // The post-skip lockout runs down with the frame (0x0068DE0C).
    playing.lockout.tick(time.delta_secs());
    // A line's cut holding its replies: nothing is chosen until it lets them go (its skip is the cut's, cutscene.rs).
    if held.0 {
        return;
    }
    let owner = playing.owner;
    let mut scripts = Installed {
        install: &install.0,
        cache: &mut cache,
        talks: &talks,
    };
    let mut run = Runner {
        world: &mut world,
        scripts: &mut scripts,
        talks: &talks,
        owner,
        passed: playing.passed,
    };
    let now = time.elapsed_secs();
    let given = input.0.take();
    // For a second after the update took a lone continue, Skip is ignored (0x0068DC3A); a reply chosen is not.
    let skip = !playing.lockout.locked() && (skipped || given == Some(0));
    // The replies come at the line's timer, or at once when it is skipped (the voice playing on
    // until the next line starts).
    if !playing.offered && (now >= playing.offer_at || skip) {
        playing.offered = true;
    }
    // A voiced line's lone empty "continue" is taken by itself once its voice (and its face, not
    // played yet) has ended, or at once when skipped; a line with no reply goes on as its voice
    // ends. A line without voice waits for the player.
    let voice_done = playing.voice_until.is_some_and(|t| now >= t);
    let first_empty = playing.first_reply_empty(&talks);
    let lone = paragon_core::staging::lone_reply(playing.replies.len(), first_empty);
    let by_itself = lone && voice_done;
    // A line cut that has finished, with a lone empty reply (GameModeDialog::Update 0x0068DED1): taken by itself, whatever
    // the lockout, which it then starts (+0x258 = 1.0, 0x0068DF4A).
    let by_cut = std::mem::take(&mut playing.continue_now);
    let by_itself = by_itself || by_cut;
    // Skip takes a first reply that is empty by itself (0x0068DD20), with no lockout of its own.
    let chosen = if playing.offered {
        response
            .or_else(|| given.filter(|g| *g > 0).map(|g| g - 1))
            .or_else(|| {
                (skip && paragon_core::staging::skip_takes_reply(playing.replies.len(), first_empty)).then_some(0)
            })
    } else {
        None
    }
    .or_else(|| by_itself.then_some(0));
    if by_itself {
        playing.lockout.start();
    }
    let next = if playing.replies.is_empty() {
        if !skip && !voice_done {
            return;
        }
        // An NPC line with no replies goes on to its first NPC child that holds, else ends (Advance(-1), 0x007F1910).
        advance(
            &mut run,
            &playing.conversation,
            &mut playing.once,
            playing.line,
            None,
            false,
        )
    } else {
        let Some(reply) = chosen.and_then(|i| playing.replies.get(i).copied()) else {
            return;
        };
        // TakeReply (0x0068DB86): a reply with text goes to the journal (AddPlayerConversationLine 0x006F26B0).
        if let Some(r) = line(&playing.conversation, reply)
            && !run.talks.text(r.text).is_empty()
        {
            run.world.0.journal.add_player_line(r.text);
        }
        advance(
            &mut run,
            &playing.conversation,
            &mut playing.once,
            playing.line,
            Some(reply),
            false,
        )
    };
    let going_on = next.is_some_and(|n| arrive(&mut run, playing, n));
    if going_on && playing.ambient {
        // The conversation turned ambient on the way (PlayLine's switch): dialogue mode is left without deleting it, and
        // the ambient manager takes it as a bark (GameModeDialog::EndConversation 0x0068F640, StartAmbient 0x006FF9E0).
        if let Some(playing) = dialogue.0.take() {
            run.world.0.leave_dialogue();
            if tags.is_empty() {
                *tags = dialog_tags(&install.0);
            }
            let mut ended = HashSet::new();
            let mut out = BarkOut {
                commands: &mut commands,
                voices: &voices,
                speak: &mut speak,
                rows: &mut rows,
                tags: &tags,
                now,
            };
            let bark = BarkStart {
                owner: playing.owner,
                owner_tag: playing.owner_tag,
                conversation: playing.conversation,
                line: playing.line,
                once: playing.once,
                end: playing.end,
                act: false,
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
/// conversation ends.
fn voice_line(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    voices: Res<Voices>,
    mut dialogue: ResMut<Dialogue>,
    mut speak: MessageWriter<Speak>,
    mut hush: MessageWriter<Hush>,
    mut rows: MessageWriter<crate::scripting::performer::PlayRow>,
    mut was_playing: Local<bool>,
    mut revert: Local<Option<u32>>,
) {
    let Some(playing) = dialogue.0.as_mut() else {
        if std::mem::take(&mut *was_playing) {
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
    if let Some(l) = line(&playing.conversation, playing.line).filter(|l| !l.cutscene) {
        let speaker = speaker_of(&world, playing.owner, l);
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
            crate::conversation::participants::enters_dialogue(&mut world, speaker);
        }
    }
    let voice =
        line(&playing.conversation, playing.line).and_then(|l| voice_of(&voices, &world, &playing.conversation, l));
    let now = time.elapsed_secs();
    // A line's cut has the voice, from its speak-line action (cutscene.rs `advance`), and the line's own isn't played; a Skip
    // line's cut never plays (DAOLib dev/PLOTS.md, "A line's cut"). Until then the last line's stops.
    let by_cut = line(&playing.conversation, playing.line).is_some_and(|l| l.cutscene && !l.skip);
    playing.spoken = voice.is_some();
    playing.voice_until = if by_cut {
        None
    } else {
        voice.as_ref().map(|v| now + v.seconds)
    };
    // The line's timer (ShowLine 0x0068E250): the voice's length, or 1.0 (0x00C01814) for a NoVOIngame line, less 0.3
    // (0x00C01810), none below 0: 0.7 s for a NoVOIngame line, none for a line with no voice file.
    let no_vo = line(&playing.conversation, playing.line).is_some_and(|l| l.no_vo_in_game);
    playing.offer_at = now + paragon_core::staging::line_timer(voice.as_ref().map(|v| v.seconds), no_vo);
    playing.offered = voice.is_none() && !no_vo;
    match voice.filter(|_| !by_cut) {
        Some(clip) => {
            info!("voice {} ({:.1} s)", clip.name, clip.seconds);
            speak.write(Speak {
                after: 0.0,
                slot: VoiceSlot::Conversation,
                clip,
                speaker: line(&playing.conversation, playing.line).map(|l| speaker_of(&world, playing.owner, l)),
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
        .get(speaker_of(&world, playing.owner, &npc))
        .map_or_else(|| playing.owner_tag.clone(), |o| o.tag.clone());
    let words = plain_line(&tags, &world, &talks.text(npc.text));
    let mut shown = if words.is_empty() {
        String::new()
    } else {
        format!("{speaker}: {words}\n")
    };
    let offered = playing.offered && !held.0;
    if !offered {
        // A line's cut playing, or its voice: its replies come at its timer.
        shown.push_str("\n[Space: skip]");
    } else if playing.replies.is_empty() {
        shown.push_str("\n[Space]");
    }
    for (i, r) in playing.replies.iter().enumerate().filter(|_| offered) {
        let said = line(&playing.conversation, *r).map(|l| l.text).unwrap_or(u32::MAX);
        let words = plain_line(&tags, &world, &talks.text(said));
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
    mut tags: Local<Vec<(String, String)>>,
) {
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let now = time.elapsed_secs();
    for (entity, mut bark, mut text) in &mut barks {
        if now < bark.until {
            continue;
        }
        let owner = bark.owner;
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: &talks,
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner,
            passed: 0,
        };
        if line(&bark.conversation, bark.line).is_some_and(|l| l.revert_animation) {
            rows.write(crate::scripting::performer::PlayRow {
                object: bark.speaker,
                row: 1,
            });
        }
        let bark = &mut *bark;
        // Advance(-1) of an ambient conversation (0x007F1910): its first available reply taken by itself.
        let next = advance(&mut run, &bark.conversation, &mut bark.once, bark.line, None, true);
        let next = next.and_then(|n| {
            line(&bark.conversation, n)
                .cloned()
                .filter(|l| l.ambient)
                .map(|l| (n, l))
        });
        match next {
            Some((n, l)) => {
                switch(run.world, &l, true);
                run_action(&mut run, &l.action, true);
                spoken(run.world, &mut bark.once, n, &l);
                bark.speaker = speaker_of(run.world, owner, &l);
                bark.line = n;
                let voice = near_hero(run.world, bark.speaker)
                    .then(|| voice_of(&voices, run.world, &bark.conversation, &l))
                    .flatten();
                bark.until = now + bark_seconds(voice.as_ref().map(|v| v.seconds));
                bark.voiced = voice.is_some();
                if let Some(clip) = voice {
                    speak.write(Speak {
                        after: 0.0,
                        slot: VoiceSlot::Bark(entity),
                        clip,
                        speaker: Some(bark.speaker),
                    });
                }
                text.0 = plain_line(&tags, run.world, &talks.text(l.text));
                bark_gesture(&mut rows, bark.speaker, &l);
            }
            None => {
                // The bark ends where Advance fails or the next line is not ambient: the manager deletes the conversation
                // (0x006FF148), its end action run.
                run_action(&mut run, &bark.end, true);
                commands.entity(entity).despawn();
                end(run.world, owner);
                debug!("bark of {} ends", bark.owner_tag);
            }
        }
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
        let near = near_hero(&world, bark.speaker);
        // Over the head: the speaker's place two metres up, in Bevy's axes.
        let head = speakers
            .iter()
            .find(|(o, _)| o.0 == bark.speaker)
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
        let area = world
            .0
            .add(paragon_core::ObjectType::Area, "a", "a", world.0.module(), [0.0; 3]);
        let sten = world.0.add(
            paragon_core::ObjectType::Creature,
            "gen00fl_sten",
            "gen00fl_sten",
            area,
            [0.0; 3],
        );
        let line = |speaker: &str| daolib_sys::ConversationLine {
            speaker: speaker.into(),
            ..Default::default()
        };
        assert_eq!(
            speaker_of(&world, 7, &line("PLAYER")),
            world.0.hero(),
            "the hero leads by default"
        );
        world.0.party_state.leader = sten;
        assert_eq!(speaker_of(&world, 7, &line("PLAYER")), sten);
        assert_eq!(speaker_of(&world, 7, &line("OWNER")), 7);
    }

    #[test]
    fn a_line_drawn_by_paragon_shows_the_markup_taken() {
        let world = ScriptWorld(paragon_core::World::default());
        let tags = vec![
            ("<emp>".to_owned(), "<b>".to_owned()),
            ("</emp>".to_owned(), "</b>".to_owned()),
            ("<desc>".to_owned(), "<i>(".to_owned()),
            ("</desc>".to_owned(), ")</i>".to_owned()),
        ];
        assert_eq!(
            plain_line(&tags, &world, "<desc>sighs</desc> I <emp>told</emp> you. <"),
            "(sighs) I told you. <"
        );
        assert_eq!(plain_line(&tags, &world, "no markup"), "no markup");
    }

    #[test]
    fn a_line_shown_once_is_passed_over_after() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let line = |visibility, text| ConversationLine {
            text,
            visibility,
            ..Default::default()
        };
        let (always, conversation, game) = (line(0, 10), line(1, 11), line(2, 12));
        let mut once = HashSet::new();
        for (i, l) in [(0, &always), (1, &conversation), (2, &game)] {
            assert!(visible(&world, &once, i, l));
            spoken(&mut world, &mut once, i, l);
        }
        assert!(visible(&world, &once, 0, &always));
        assert!(!visible(&world, &once, 1, &conversation));
        assert!(!visible(&world, &once, 2, &game));
        // Another conversation: the once-in-a-conversation line comes back, the once-in-a-game
        // line (kept by its text) does not, in this conversation or any other.
        let fresh = HashSet::new();
        assert!(visible(&world, &fresh, 1, &conversation));
        assert!(!visible(&world, &fresh, 7, &game));
        assert_eq!(world.0.lines_spoken, HashSet::from([12]));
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
            tag: "bhm100cr_jowan".into(),
            file: "bhm100_jowan".into(),
            forced: false,
        };
        let mut script = world.resource_mut::<ScriptWorld>();
        script.0.set_game_mode(paragon_core::GameMode::Cutscene, true);
        script.0.ask_conversation(paragon_core::ConversationRequest {
            owner: 221,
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

    impl ConversationScripts for Mock {
        fn run(&mut self, world: &mut ScriptWorld, name: &str, owner: u32) -> Result<Option<i32>, String> {
            let g = world.0.conversation_globals;
            self.log.push(format!(
                "run {name} owner={owner} parameter={} ambient={}",
                g.parameter, g.ambient
            ));
            if self.fails.contains(name) {
                return Err("no such script".into());
            }
            Ok(self.returns.get(name).copied())
        }

        fn plot_flag(&mut self, _: &mut ScriptWorld, plot: &str, flag: i32, _: u32) -> bool {
            self.log.push(format!("get {plot} {flag}"));
            false
        }

        fn set_plot_flag(&mut self, _: &mut ScriptWorld, plot: &str, flag: i32, value: bool, _: u32) {
            self.log.push(format!("set {plot} {flag} {value}"));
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

    /// 0x007EEDC0: the parameter and the ambient flag are set, then the script run for the owner, then the plot's flag
    /// set to the test (the value written, not a condition), whatever the script did.
    #[test]
    fn an_action_sets_globals_runs_then_writes_the_plot_test() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        mock.fails.insert("bad".into());
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 9,
            passed: 0,
        };
        assert!(run_action(&mut run, &check("s", 5, "p", 3, 0), true));
        assert_eq!(run.world.0.conversation_globals.parameter, 5);
        assert!(run.world.0.conversation_globals.ambient);
        // The default test is true, written as the value.
        assert!(run_action(&mut run, &check("", 0, "p", 4, 1), false));
        // A script that cannot be run: the answer is false, the plot still written.
        assert!(!run_action(&mut run, &check("bad", 1, "p", 5, 1), false));
        assert_eq!(
            mock.log,
            [
                "run s owner=9 parameter=5 ambient=true",
                "set p 3 false",
                "set p 4 true",
                "run bad owner=9 parameter=1 ambient=false",
                "set p 5 true",
            ]
        );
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

    /// IsLineAvailable (0x007F0D30): every term is evaluated, none skipped (a failed script still has its plot asked), a
    /// spoken line's script is run, and 1000 lines passed over in a row fail it.
    #[test]
    fn a_spoken_lines_condition_is_still_run() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        mock.returns.insert("yes".into(), 1);
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 3,
            passed: 0,
        };
        let once_only = ConversationLine {
            visibility: 1,
            condition: check("yes", 2, "", -1, 1),
            ..Default::default()
        };
        let mut once = HashSet::new();
        assert!(run.available(&once, 0, &once_only));
        once.insert(0);
        assert!(!run.available(&once, 0, &once_only));
        // A script that fails still has the plot condition asked.
        let failing = ConversationLine {
            condition: check("no", 0, "p", 4, 0),
            ..once_only.clone()
        };
        assert!(!run.available(&once, 1, &failing));
        run.passed = 1000;
        assert!(!run.available(&HashSet::new(), 2, &once_only));
        run.passed = 999;
        assert!(run.available(&HashSet::new(), 2, &once_only));
        assert_eq!(mock.log[2..4], ["run no owner=3 parameter=0 ambient=false", "get p 4"]);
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

    /// PlayLine's ambient switch (0x007F1FF0): the first ambient line after the first releases the participants and makes
    /// the conversation ambient; the action then sees DialogIsAmbient 1.
    #[test]
    fn the_first_ambient_line_makes_the_conversation_ambient() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        let hero = world.0.hero();
        world.0.frozen.insert(9);
        world.0.frozen.insert(hero);
        let c = Conversation {
            lines: vec![
                Some(ConversationLine::default()),
                Some(ConversationLine {
                    ambient: true,
                    action: check("s", 2, "", -1, 1),
                    ..Default::default()
                }),
            ],
            starts: vec![0],
            ..Default::default()
        };
        let mut playing = Playing {
            owner: 9,
            owner_tag: String::new(),
            file: String::new(),
            conversation: c,
            line: 0,
            replies: Vec::new(),
            once: HashSet::new(),
            voiced: None,
            voice_until: None,
            spoken: false,
            offer_at: 0.0,
            offered: false,
            lockout: Default::default(),
            continue_now: false,
            passed: 0,
            slideshow: false,
            end: end_action(&Conversation::default()),
            ambient: false,
            started: false,
            recorded: false,
            bound: true,
            participants: Participants::default(),
            camera_offset: Vec3::ZERO,
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 9,
            passed: 0,
        };
        assert!(show_line(&mut run, &mut playing, 0));
        assert!(
            !playing.ambient && playing.bound,
            "the first line alone changes nothing"
        );
        assert!(show_line(&mut run, &mut playing, 1));
        assert!(playing.ambient && !playing.bound);
        assert!(run.world.0.frozen.is_empty());
        assert_eq!(mock.log, ["run s owner=9 parameter=2 ambient=true"]);
    }

    /// RequestLine's admission (0x006FF190): refused in the speaker's running conversation or by a bark of its speaker of
    /// equal or higher priority, a lower one stopped; true but silent beyond 35 m or in another area.
    #[test]
    fn a_line_request_is_refused_stopped_or_silent() {
        assert_eq!(request_line(true, 1, 0.0, &[], true).0, Request::Refused);
        assert_eq!(request_line(false, 1, 0.0, &[(1, 0.0)], true).0, Request::Refused);
        assert_eq!(request_line(false, 1, 0.0, &[(1, 1.0)], true).0, Request::Refused);
        assert_eq!(
            request_line(false, 1, 1.0, &[(2, 5.0), (1, 0.0)], true),
            (Request::Plays, vec![1])
        );
        assert_eq!(request_line(false, 1, 0.0, &[(2, 5.0)], true), (Request::Plays, vec![]));
        assert_eq!(request_line(false, 1, 0.0, &[], false), (Request::Silent, vec![]));
    }

    #[test]
    fn the_range_of_a_bark_is_35_m_in_the_same_area() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let module = world.0.module();
        let hero = world.0.hero();
        let a = world.0.add(paragon_core::ObjectType::Area, "a", "a", module, [0.0; 3]);
        let b = world.0.add(paragon_core::ObjectType::Area, "b", "b", module, [0.0; 3]);
        let mut at = |tag: &str, area: u32, x: f32| {
            world
                .0
                .add(paragon_core::ObjectType::Creature, tag, tag, area, [x, 0.0, 0.0])
        };
        let near = at("near", a, 35.0);
        let far = at("far", a, 35.5);
        let other = at("other", b, 1.0);
        if let Some(h) = world.0.get_mut(hero) {
            h.area = a;
            h.position = [0.0; 3];
        }
        assert!(near_hero(&world, near));
        assert!(!near_hero(&world, far));
        assert!(!near_hero(&world, other));
    }
}
