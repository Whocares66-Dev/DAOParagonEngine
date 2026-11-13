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
use crate::conversation::participants::{Participants, admit, erase, release_effects};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, PlotCheck, Strings};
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

    /// A reply icon's label (`GameModeDialog::GetReplyIconLabel` 0x0068CD80): "???" without table 202 `toolset_dlgicons`
    /// (0x0068CDD8); the row's StrRef as text where it is not 0, empty text included (0x0068CE20); else "?" and its Name
    /// (0x0068CE6B: the wide string at 0x00AEC7B4 is "?"), a missing row reading StrRef 0 and an empty Name. Every row of
    /// the shipped table has a StrRef: "Persuade" for 3.
    #[cfg(feature = "gui")]
    fn icon_label(&self, icon: i32) -> Option<String> {
        const TABLE: &str = "toolset_dlgicons.gda";
        let index = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .index
            .clone()?;
        if index.table_rows(TABLE).is_err() {
            return Some("???".to_owned());
        }
        let text = |column| index.table_cell(TABLE, icon, column).ok();
        let strref = text("StrRef").and_then(|c| c.number()).unwrap_or(0.0) as u32;
        Some(if strref != 0 {
            self.string(strref).unwrap_or_default()
        } else {
            let name = text("Name").and_then(|c| c.text().map(str::to_owned));
            format!("?{}", name.unwrap_or_default())
        })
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

    /// A reply's text and icon as `GameModeDialog::AddResponse` (0x00690810) gives them to the movie: an empty reply's
    /// icon is 0 and its text "(Continue.)" (string 181162) when `continue_text` (dialog +0x1B4), else nothing; any
    /// other's is "(<label>) " and its text when its icon is above 0 (0x00690921-0x006909E1), its own text otherwise.
    #[cfg(feature = "gui")]
    fn reply(&self, line: &ConversationLine, continue_text: bool) -> (String, i32) {
        let text = self.text(line.text);
        if text.is_empty() {
            return self.empty_reply(continue_text);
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
    // The party's names (`CCParty::SetHero` 0x00630240; `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0,
    // `GetFullNameString` 0x0062ECC0, `GetDogNameString` 0x0062ED50). With no party `ExpandDesignerTag` (0x0051D620) gives the
    // tag back as it is (0x0051D667), which the movie's htmlText then drops.
    let party = world.0.get(world.0.party()).is_some();
    let names = &world.0.party_state.names;
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>').map(|i| i + open) else {
            rest = &rest[open..];
            break;
        };
        match &rest[open..=close] {
            "<FirstName/>" if party => out.push_str(&names.first),
            "<LastName/>" if party => out.push_str(&names.last),
            "<FullName/>" if party => out.push_str(&names.full()),
            "<DogName/>" if party => out.push_str(&names.dog),
            _ => {}
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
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
                finish(&mut world.resource_mut::<ScriptWorld>(), &mut scripts, playing);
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
        Some(speaker_of(world, playing.owner, l))
    }

    /// The conversation's owner (dialog +0x170, the conversation's +0x28).
    pub fn owner(&self) -> Option<u32> {
        self.0.as_ref().map(|p| p.owner)
    }

    /// Whether Skip is ignored now: within the second after the update took a lone continue (`+0x258`, 0x0068DC3A).
    pub fn skip_locked(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.lockout.locked())
    }

    /// A Skip that a line's cut took (cutscene.rs, which holds the replies while the cut plays; `HandleMessage_SkipDialogMessage`
    /// 0x0068DC10): the flag set (0x0068DC67). Where the cut sought a skip marker (`sought`) that is all (0x0068DC9C). Otherwise
    /// the replies are offered where the timer has not (0x0068DCE6), and a first reply that is the empty continue is taken
    /// (`TakeReply(0)`, 0x0068DD20: queued here, so the update that follows takes it at its start); with none to take the flag
    /// is cleared again (0x0068DDA3, the Skip's last path).
    pub fn cut_skipped(&mut self, talks: Option<&Talks>, sought: bool) {
        self.1.skip();
        if sought {
            return;
        }
        let Some(p) = self.0.as_mut() else { return };
        p.timer.offer();
        let first_empty = talks.is_some_and(|talks| p.first_reply_empty(talks));
        if !p.replies.is_empty() && first_empty {
            p.queued.get_or_insert(0);
        } else {
            self.1.skip_took_nothing();
        }
    }

    /// Whether the line's cut holds its replies back: the line has a cut that plays (not a Skip line's), and its replies are
    /// not yet offered (`GameModeDialog::Update`'s cut path, 0x0068DE4E, runs no voice's end; the movie shows no reply before
    /// the offer).
    pub fn cut_holds_replies(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| line(&p.conversation, p.line).is_some_and(|l| l.cutscene && !l.skip) && !p.timer.offered())
    }

    /// The line `file` `line`'s cut was made: `ShowLine`'s cut branch writes its length to the line's timer, less the lead
    /// (0x0068E5BE-0x0068E5FF, then the tail 0x0068EBFC). The cut is made the pass after the line is shown (cutscene.rs
    /// `follow_dialogue`), where the exe makes it inside `ShowLine`.
    pub fn cut_line_shown(&mut self, file: &str, line: u32, length: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.timer.show(Some(length));
        }
    }

    /// Whether a voice stopped now has its speaker's face reset at once (`StopVoice`'s cancelFade, 0x00A5D360).
    pub fn resets_face(&self) -> bool {
        self.1.resets_face()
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

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `GameModeDialog::Update` sees it: the replies
    /// are offered at once where the line's timer has not offered them (0x0068DE8E, 0x0068DE9D), and a lone reply that is
    /// empty, with the offer showing no "(Continue.)", is then taken by itself (0x0068DED1: one reply, whose text is empty, and
    /// +0x1B4 clear).
    pub fn cut_finished(&mut self, talks: &Talks, shows_continue: bool) {
        if let Some(p) = self.0.as_mut() {
            p.timer.offer();
        }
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

    /// The conversation's voice began, `seconds` long, at `now`: where the line's voice was pending ([`Self::cut_voice_until`] or a
    /// line's own) it ends then.
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.voice_until == Some(f32::INFINITY)) {
            p.voice_until = Some(now + seconds);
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
        _now: f32,
    ) -> Option<crate::ui::tree::ConversationView> {
        let playing = self.0.as_ref()?;
        let npc = line(&playing.conversation, playing.line)?;
        let offered = playing.timer.offered() && !held;
        // OfferReplies (0x007F1E19) passes the NPC line's NoVOIngame as +0x1B4.
        let continue_text = npc.no_vo_in_game && !cut_runs_on;
        Some(crate::ui::tree::ConversationView {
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

    /// Whether the line's replies are on offer, so a reply can be chosen: past the line's offer time, not held back by its
    /// cut. In the game they are not shown before, so there is nothing to choose. The post-skip lockout does not hold a reply
    /// back (`QueueReply` 0x0068D020 tests the index alone); only Skip waits it out.
    pub fn offering(&self, held: bool, _now: f32) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| !p.replies.is_empty() && p.timer.offered() && !held)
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
    /// The line's timer (`+0x2C4`, core's `staging::LineTimer`): set as the line is shown (ShowLine 0x0068E250), counted down by
    /// the update (0x0068E1C7), the replies offered once it runs out, its cut finishes or the line is skipped; below 0 while
    /// they are on offer.
    timer: paragon_core::staging::LineTimer,
    /// A reply queued (`+0x254`, `QueueReply` 0x0068D020), taken at the start of the next update: the lone continue the update
    /// found (0x0068DDD0); an index into the offered replies.
    queued: Option<usize>,
    /// Who speaks the line's voice, and whether it is finished (`AnimBase::IsVoiceFinished` 0x00A5D440: the sound and the face
    /// both ended) with other replies than a lone continue: the movie is told each such frame (0x0068CC60). A line cut's is
    /// the sound's.
    voice_speaker: Option<u32>,
    voice_over: bool,
    /// Skip is ignored for a second after the update takes a lone continue (`+0x258`, `paragon_core::staging::Lockout`).
    lockout: paragon_core::staging::Lockout,
    /// A line cut's finish asked for the lone empty reply to be taken (`Dialogue::cut_finished`).
    continue_now: bool,
    /// Lines passed over in a row (the conversation's +0x90, 0x007F1EF0): a shown line sets it to 0.
    passed: u32,
    /// A slideshow's (BeginSlideshow, built forced): no participants, the Slideshow scene, which shows each line's picture.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    slideshow: bool,
    /// Its end action (ConversationEnd, 12003), run as it goes (`close`).
    end: PlotCheck,
    /// Ambient (+0x35): set by the first ambient line it plays (`show_line`), when it is handed over as a bark.
    ambient: bool,
    /// The player's participant (+0x30): the party's leader as the start line plays (`PlayStartLine` 0x007F2370), taken off
    /// the list by the ambient switch.
    player: u32,
    /// Dialogue mode begun (+0x34, `BeginOnce` 0x007EED30): at its first line shown.
    begun: bool,
    /// `GameModeDialog::BeginConversation` (0x006913E0) is due: the first line was shown (`show_line`), and its entry steps
    /// are the caller's to do (`start`).
    begin_due: bool,
    /// Its participants (`Conversation` +0x70): who is frozen (participants.rs).
    participants: Participants,
    /// The camera offset its line cuts hand on (`Conversation` +0x80, zero from the constructor 0x007F1850).
    camera_offset: Vec3,
}

impl Playing {
    /// A conversation taken by the mode (`GameModeDialog::AcceptData` 0x0068FDA0), at its opening line, before its enter plays
    /// it; the player participant (+0x30) is set by the start line (`PlayStartLine` 0x007F2370).
    #[allow(clippy::too_many_arguments)]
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
            owner,
            owner_tag: owner_tag.to_owned(),
            file: file.to_owned(),
            conversation,
            line,
            replies: Vec::new(),
            once,
            voiced: None,
            voice_until: None,
            spoken: false,
            timer: Default::default(),
            queued: None,
            voice_speaker: None,
            voice_over: false,
            lockout: Default::default(),
            continue_now: false,
            passed: 0,
            slideshow,
            end,
            ambient: false,
            player: paragon_core::OBJECT_INVALID,
            begun: false,
            begin_due: false,
            participants: Participants::default(),
            camera_offset: Vec3::ZERO,
        }
    }

    /// Whether the first reply offered is the empty "continue" (`Skip` 0x0068DC10 and the update's lone-reply test, 0x0068DDD0).
    fn first_reply_empty(&self, talks: &Talks) -> bool {
        self.replies.first().is_some_and(|&r| {
            r == rules::NO_REPLY || line(&self.conversation, r).is_some_and(|r| talks.text(r.text).is_empty())
        })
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
                    EntryStep::Face(way) => walker.turning = Some(f32::atan2(-way[0], way[1])),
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
}

/// The gender `Conversation::BuildVoiceOverName` compares the party leader's with (`CMP ..., 2` at 0x007F2C2A): 2, a woman.
const VOICE_FEMALE_GENDER: i32 = 2;

/// Whether a line's voice is looked for as `_f` first: `BuildVoiceOverName` (0x007F2B70) takes the party leader (the party's
/// attribute +0x1E8, then `GetCreatureById`, whose null answer is `_m`, 0x007F2C1F) and asks for the female event when that
/// creature's gender is 2 (0x007F2C2A); the voice is the `_f` event where it exists (0x007F2C5E), else `_m`. The speaker's own
/// gender is never read, so a bark's voice follows the leader as a conversation's does.
pub(crate) fn voice_female(world: &ScriptWorld) -> bool {
    world
        .0
        .get(world.0.party_state.leader)
        .is_some_and(|l| l.state.get("gender") == Some(&VOICE_FEMALE_GENDER))
}

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub(crate) fn hero_female(world: &ScriptWorld) -> bool {
    world
        .0
        .get(world.0.hero())
        .is_some_and(|h| h.state.get("gender") == Some(&2))
}

/// Whether the hero is within a bark's range of its speaker, in its area (`paragon_core::conversation::near_hero`).
fn near_hero(world: &ScriptWorld, speaker: u32) -> bool {
    rules::near_hero(&world.0, speaker)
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
    let female = voice_female(world); // ShowLine's CALL to BuildVoiceOverName, 0x0068E89C
    voices.voice(&c.voice_bank, l.text, female)
}

/// The object who speaks a line: its tag's, the owner for OWNER or none, the party's leader for PLAYER
/// (`Conversation::LineSpeaker` 0x007F0210 through the resolver 0x007F2D80: PLAYER is the party's +0x1E8, the leader,
/// so the city gates' reserve answers for the hero they stand in for, #297).
pub(crate) fn speaker_of(world: &ScriptWorld, owner: u32, line: &ConversationLine) -> u32 {
    rules::speaker_of(&world.0, owner, &line.speaker)
}

/// A line's switches of one time, its start or after it (`paragon_core::conversation::switch`).
fn switch(world: &mut ScriptWorld, owner: u32, l: &ConversationLine, at_start: bool) {
    rules::switch(&mut world.0, owner, &LineRef::new(l), at_start);
}

/// Whether an NPC line is passed over, by its text in the talk tables (`paragon_core::conversation::passed_over`). It is not
/// shown, but it is spoken and its action done.
fn passed_over(talks: &Talks, l: &ConversationLine) -> bool {
    rules::passed_over(talks.text(l.text).is_empty(), &LineRef::new(l))
}

/// The participants let go as `~Conversation` does (0x007F0F50): every bound one released (`ReleaseAllParticipants`
/// 0x007F0870(0): `ReleaseLookAt` 0x007F2800, its looks built again from what it has equipped, the helmet the cuts took off
/// back on), and the list gone with the conversation, so none of them frozen.
fn let_go(world: &mut paragon_core::World, scripts: &mut dyn rules::Scripts, participants: &mut Participants) {
    let released = participants.release_all(false);
    release_effects(world, scripts, &released);
    erase(world, &participants.ids());
}

/// A conversation stopped without its end (`Dialogue::stop`): its participants let go inside the controller's take, then
/// the owner's ambient behaviour going on.
fn finish(world: &mut ScriptWorld, scripts: &mut dyn rules::Scripts, playing: &mut Playing) {
    // The conversation's +0x2BC set (0x0068D810), the controller takes what was asked during it, the stack first (a mode
    // asked from a reply: ShowStartMenu's start menu, #251), else its standing base mode, explore or combat, never the
    // stack mode the conversation was asked from (a cutscene, a screen, a movie, DAOLib CUTSCENES.md "The request"/"Who
    // takes it": the base slot isn't cleared when a request is taken; #141: mode 5 kept after the opening conversation)
    // (`World::leave_dialogue`). A cutscene a reply loaded (LoadCutscene) is such a stack request, its cut waiting with
    // it (`World::load_cutscene`): the conversation ends into it, the host plays it from there, and the HUD stays down
    // while it plays (the Joining's, #187; the game lists none of the HUD's scenes in GM_CUTSCENE). A line's own cut is
    // not a mode request: it plays in mode 4 for its line (cutscene.rs `follow_dialogue`).
    let participants = &mut playing.participants;
    world.0.leave_dialogue_with(|w| let_go(w, scripts, participants));
}

/// A dialogue gone: the mode's leave (`GameModeDialog::Leave` 0x006910D0), on the controller's take after its +0x2BC
/// (0x0068D810), deletes the conversation (`~Conversation` 0x007F0F50) after the party's catch-up and the hostiles'
/// reactivation (`World::leave_dialogue_with`), and before the next mode's enter and its event 60. The destructor sets +0x94
/// first, so its participants are no longer the scene's own (`World::object_in_dialog_or_cutscene`), runs the end action
/// (its answer dropped, 0x007F0FE8), then releases every participant (`let_go`), and leaves dialogue mode
/// (`LeaveDialogueMode(false)`, CALL at 0x007F10A7): for a conversation that began it (+0x34, `begun`) the mode's
/// `AbortConversation` (0x0068F470, [`rules::abort_conversation`]) resumes the owner's effects; the owner is still the mode's
/// (+0x170) unless the conversation went ambient, whose `EndConversation` reset it.
fn close(run: &mut Runner<'_>, playing: &mut Playing) {
    let (owner, ambient) = (run.owner, playing.ambient);
    let mut entered = playing.begun;
    let abort_owner = (!ambient).then_some(owner);
    let end_action = playing.end.clone();
    let participants = &mut playing.participants;
    let scripts: &mut dyn rules::Scripts = &mut *run.scripts;
    run.world.0.leave_dialogue_with(|w| {
        w.conversation_ending = true;
        rules::run_action(w, scripts, owner, &CheckRef(&end_action), ambient);
        let_go(w, scripts, participants);
        if rules::leave_dialogue_mode(&mut entered, false) == rules::LeaveMode::Abort {
            rules::abort_conversation(w, abort_owner);
        }
        w.conversation_ending = false;
    });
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
        talks.set_female(world.0.party_state.talk_female.unwrap_or_else(|| hero_female(&world)));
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

    /// `IsLineAvailable` (0x007F0D30, `paragon_core::conversation::is_available`).
    fn available(&mut self, once: &HashSet<u32>, i: u32, l: &ConversationLine) -> bool {
        rules::is_line_available(
            &mut self.world.0,
            &mut *self.scripts,
            self.owner,
            once,
            self.passed,
            i,
            &LineRef::new(l),
        )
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

/// Shows an NPC line: its switches at its start, its action done, the replies it offers found. A
/// line passed over goes on by itself where none of its replies has text (through the first that
/// holds) or it has none (to its first NPC child that holds): OfferReplies' pass-through (0x007F1E78), whose Advance's
/// false it passes up. None ends the conversation. A line that made the conversation ambient stops here: it goes on as
/// a bark (`Playing::ambient`, the caller's to hand over).
fn arrive(run: &mut Runner<'_>, playing: &mut Playing, npc: u32, barks: &mut dyn ClearBarks) -> bool {
    let going_on = arrive_through(run, playing, npc, barks);
    playing.passed = run.passed;
    going_on
}

/// The loop of `arrive`: `PlayLine` counts a line passed over (+0x90 + 1, 0x007F2139) and `OfferReplies`' pass-through
/// counts it again (0x007F1A40) before `Advance`; a line shown sets the count to 0. The pass-through ends when
/// IsLineAvailable fails at 1000 in a row.
fn arrive_through(run: &mut Runner<'_>, playing: &mut Playing, npc: u32, barks: &mut dyn ClearBarks) -> bool {
    let mut npc = npc;
    loop {
        if !show_line(run, playing, npc, barks) {
            return false;
        }
        if playing.ambient {
            return true;
        }
        if run.passed == 0 {
            return true;
        }
        let worded = playing
            .replies
            .iter()
            .any(|&r| line(&playing.conversation, r).is_some_and(|r| !run.talks.text(r.text).is_empty()));
        if worded {
            run.passed = 0;
            return true;
        }
        run.passed += 1;
        let reply = playing.replies.first().copied().filter(|&r| r != rules::NO_REPLY);
        let next = advance(run, &playing.conversation, &mut playing.once, npc, reply, false);
        match next {
            Some(n) => npc = n,
            None => return false,
        }
    }
}

/// The speaker's name strref the journal records (`GameModeDialog::ShowLine` 0x0068E250: 0x0068E35A `call GetObjectById`,
/// 0x0068E367 `lea ecx, [eax+0xd4]` its name, 0x0068E381 `mov eax, [ebx+4]` the strref, 0x0068E3D4 `call
/// AddConversationLine`): the object's current name's strref (core's `name_strref`: the template's LocName as `ReadFields`
/// 0x0069AAD0 reads it, which `SetLocName` replaces and `SetName`'s `LocString::SetText` 0x004D1BB0 leaves), 0xFFFFFFFF
/// where it has none.
fn speaker_name_strref(world: &paragon_core::World, speaker: u32) -> u32 {
    world
        .get(speaker)
        .and_then(|o| o.state.get("name_strref"))
        .map_or(u32::MAX, |&s| s as u32)
}

/// An NPC line played (`PlayLine` 0x007F1EF0 with +0x3C set: the start line as the mode's enter plays it, and every line
/// after). In its order:
/// 1. its switches at its start (phase 0, 0x007F1FC1), and its speaker added to the participants (0x007F1FEB), so frozen;
/// 2. an ambient line releases every participant (0x007F2000); the first one also takes the player (+0x30) off the list and
///    makes the conversation ambient (+0x35 = 1, 0x007F2033): the caller leaves dialogue mode without deleting it
///    (`GameModeDialog::EndConversation` 0x0068F640) and hands it to the ambient manager (`StartAmbient` 0x006FF9E0,
///    `begin_bark`), which asks for the line (`RequestLine` 0x006FFAA0) and only then marks it and runs its action;
/// 3. a line not ambient in an ambient conversation fails (0x007F20BC: no marks, no action); else its speaker's barks are
///    cleared there and then (`CAmbientDialogManager::Clear(speaker, 0, 0)` at 0x007F20DD, [`ClearBarks`]), and a line passed over is counted (+0x90), any other is shown:
///    dialogue mode begun at the first (`BeginOnce` 0x007EED30, [`Playing::begin_due`]), the journal's line added
///    (`ShowLine` 0x0068E3D4: AddConversationLine 0x006F25E0, the speaker's name strref and the line's; a line passed over
///    is not, and a conversation that goes ambient before one is shown has no record, both seen against the original's
///    saves, #373; the speaker's strref is its object's name's, [`speaker_name_strref`]), +0x90 = 0;
/// 4. the tail (0x007F215A): marked seen (Visibility 2 then 1), then its action; one that cannot be run fails the line; else
///    the replies it offers found (`OfferReplies`, the caller's pass-through for a line passed over).
///
/// It answers what `PlayLine` answers: false ends the conversation.
fn show_line(run: &mut Runner<'_>, playing: &mut Playing, npc: u32, barks: &mut dyn ClearBarks) -> bool {
    let Some(l) = line(&playing.conversation, npc).cloned() else {
        return false;
    };
    // 0x007F1FC1 `call ApplyLineActiveSwitches(line, 0)`; 0x007F1FE1 `call LineSpeaker`; 0x007F1FEB `call AddParticipant`.
    switch(run.world, playing.owner, &l, true);
    let speaker = speaker_of(run.world, playing.owner, &l);
    admit(&mut run.world.0, &mut playing.participants, speaker);
    // 0x007F1FFA `test al, al; jz` (not ambient) past 0x007F2000 `call ReleaseAllParticipants(0)`; 0x007F2019
    // `cmp byte [esi+0x35], 0; jnz` past the switch: 0x007F2021 `call RemoveParticipant(+0x30)`, 0x007F2033 +0x35 = 1.
    if l.ambient {
        let released = playing.participants.release_all(false);
        release_effects(&mut run.world.0, run.scripts, &released);
        if !playing.ambient {
            let (released, listed) = playing.participants.remove(playing.player);
            release_effects(&mut run.world.0, run.scripts, &released.into_iter().collect::<Vec<_>>());
            if listed {
                erase(&mut run.world.0, &[playing.player]);
            }
            playing.player = paragon_core::OBJECT_INVALID;
            playing.ambient = true;
        }
        playing.line = npc;
        return true;
    }
    // 0x007F20BC `cmp byte [esi+0x35], 0; jnz fail`; 0x007F20DD `call CAmbientDialogManager::Clear(speaker, 0, 0)`.
    if playing.ambient {
        return false;
    }
    barks.clear_speaker(run.world, &mut *run.scripts, speaker);
    // 0x007F20EC `test al, al; jnz passed` (Skip), 0x007F20FB `jnz show` (text), 0x007F2107 `test al, al; jz passed` (no
    // cut); show: 0x007F2110 `test al, al; jz fail` (BeginOnce), 0x007F2128 `call ShowLine`, 0x007F212D +0x90 = 0.
    if passed_over(run.talks, &l) {
        run.passed += 1;
    } else {
        let once = rules::begin_once(&mut playing.begun, true);
        if once.begin {
            // GameModeDialog::BeginConversation (0x006913E0): the journal's record opened (BeginConversationRecord at
            // 0x0069156F); the rest of its steps are the caller's.
            run.world.0.journal.begin_conversation();
            playing.begin_due = true;
        }
        if !once.answer {
            return false;
        }
        let name = speaker_name_strref(&run.world.0, speaker);
        run.world.0.journal.add_conversation_line(name, l.text);
        run.passed = 0;
    }
    // The tail: 0x007F215D `call MarkLineSeenInGame`, 0x007F2165 `call MarkLineUsedThisConversation`, 0x007F216D +0x38,
    // 0x007F2170 `call RunLineAction`, 0x007F2177 `test al, al; jz fail`.
    spoken(run.world, &mut playing.once, npc, &l);
    playing.line = npc;
    // A line with a cut: `ShowLine` writes the cut's length to the timer (0x0068E5FF); here the cut is made by a later pass
    // (cutscene.rs `follow_dialogue`, `Dialogue::cut_line_shown`), so until then the timer stands at 0, offering nothing.
    if l.cutscene && !l.skip {
        playing.timer = Default::default();
    }
    if !run_action(run, &l.action, false) {
        return false;
    }
    let available: Vec<u32> = l
        .children
        .iter()
        .copied()
        .filter(|&i| line(&playing.conversation, i).is_some_and(|r| r.player && run.available(&playing.once, i, r)))
        .collect();
    // As the engine offers them (`paragon_core::conversation::offered_replies`): those with text, else the first empty one alone
    // or the -1 "continue" of a line with no reply, FastPath's first, six at most.
    playing.replies = rules::offered_replies(&available, playing.ambient, |i| {
        line(&playing.conversation, i).map_or((false, false), |r| (!run.talks.text(r.text).is_empty(), r.fast_path))
    });
    true
}

#[allow(clippy::too_many_arguments)]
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
        let first = match probe {
            rules::StartProbe::Opening(first) => first,
            rules::StartProbe::Refused if !s.forced => {
                info!("conversation {file}: refused at its start");
                run_action(&mut run, &end_of, false);
                run.world.0.refuse_conversation();
                continue;
            }
            rules::StartProbe::Refused => {
                // Forced (a slideshow's): accepted all the same (0x0068FDE3); the enter's PlayStartLine has no line (+0x3C -1,
                // 0x007F23D5) and fails, so the mode is finished at once (Enter 0x0068FE40: +0x2BC) and left at the next take,
                // which deletes the conversation (its end action, `close`).
                info!("slideshow {file}: no start line");
                run.world.0.enter_conversation();
                let mut playing = Playing::new(s.owner, &s.tag, file, conversation, 0, once, true, end_of);
                playing.player = paragon_core::leader(&run.world.0);
                admit(&mut run.world.0, &mut playing.participants, s.owner);
                admit(&mut run.world.0, &mut playing.participants, playing.player);
                close(&mut run, &mut playing);
                continue;
            }
        };
        // An ambient opening plays as a bark and refuses dialogue mode (`Start` answers !IsLineAmbient, 0x007F2342; DAOLib
        // 034173c: PLOTS.md:35 and TURN_BASED.md:538, where the surrender asks twice and the second plays as a bark), so the
        // next request is taken at once. A forced one (the slideshow's) is accepted all the same (0x0068FDE3), and its enter's
        // line then makes it ambient (`show_line`).
        let opening_ambient = !s.forced && line(&conversation, first).is_some_and(|l| l.ambient);
        let bark = if opening_ambient {
            run.world.0.refuse_conversation();
            BarkStart {
                owner: s.owner,
                owner_tag: s.tag.clone(),
                file: file.to_owned(),
                conversation,
                line: first,
                once,
                end: end_of,
                act: true,
                participants: vec![s.owner],
            }
        } else {
            let mut playing = Playing::new(s.owner, &s.tag, file, conversation, first, once, s.forced, end_of);
            playing.player = paragon_core::leader(&run.world.0);
            // Dialogue mode (4), forced, as the engine's own switch is; its enter plays the start line
            // (`PlayStartLine` 0x007F2370): the owner (+0x28) and the party's leader (+0x30) made participants, so frozen,
            // then the line played. Its failure ends the mode at once (Enter 0x0068FE40: +0x2BC), which deletes the
            // conversation.
            run.world.0.enter_conversation();
            admit(&mut run.world.0, &mut playing.participants, s.owner);
            admit(&mut run.world.0, &mut playing.participants, playing.player);
            let mut clearer = BarkClearer {
                commands: &mut commands,
                voice: &mut bark_voice,
                barks: &barks,
                ended: &mut ended,
            };
            let going_on = arrive(&mut run, &mut playing, first, &mut clearer);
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
                    owner_tag: s.tag.clone(),
                    file: playing.file,
                    conversation: playing.conversation,
                    line: playing.line,
                    once: playing.once,
                    end: playing.end,
                    act: false,
                    participants: playing.participants.ids(),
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
/// that line's switches and action are still to be done (an opening ambient line, which the mode's enter plays itself,
/// 0x007F2370; a line reached in PlayLine has had them).
struct BarkStart {
    owner: u32,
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
/// 0x006FF0B0), and the entry gone. The voice bank's unload after it (`SoundManager::UnloadProject`) frees what Paragon
/// reads per line, so nothing is left to unload.
fn end_entry(commands: &mut Commands, voice: &mut BarkVoice<'_>, entity: Entity, cancel_fade: bool) {
    if cancel_fade {
        voice.cancel.write(crate::audio::CancelFadeOut(VoiceSlot::Bark(entity)));
    }
    voice.hush.write(Hush(VoiceSlot::Bark(entity)));
    commands.entity(entity).despawn();
}

/// The barks the test picks ended (`EndEntry` 0x006FF020, from `Clear` 0x006FF8E0): each one's conversation deleted
/// (`EndEntry` deletes the entry's conversation, `~Conversation` 0x007F0F50), so its end action run, ambient.
#[allow(clippy::too_many_arguments)]
fn clear_barks(
    commands: &mut Commands,
    voice: &mut BarkVoice<'_>,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    cancel_fade: bool,
    clear: impl Fn(&Bark) -> bool,
) {
    for (entity, bark) in barks {
        if clear(bark) && ended.insert(entity) {
            run_action(&mut run.for_owner(bark.entry.owner), &bark.end, true);
            end_entry(commands, voice, entity, cancel_fade);
        }
    }
}

/// The barks the world asked to end (`World::bark_clears`: `ClearAmbientDialogs`, an object destroyed, a creature taken
/// out of its area, a cut's first bind of a participant), each request in order through `Clear` (0x006FF8E0: every one at
/// 0x006FF997, else those of the id, 0x006FF99F and 0x006FF9B4), paused or not: `Clear` is its callers', not the manager's
/// update's. Taken in the frame they were asked in, after the scripts and the cuts.
#[allow(clippy::too_many_arguments)]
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
        clear_barks(
            &mut commands,
            &mut bark_voice,
            &mut run,
            &barks,
            &mut ended,
            clear.cancel_fade,
            |bark| clear.takes(bark.entry.owner, &bark.participants),
        );
    }
}

/// What `CAmbientDialogManager::Clear(speaker, 0, 0)` (0x006FF8E0) does for a line a dialogue speaks (`PlayLine` 0x007F20DD):
/// every entry keyed by the speaker or whose conversation has it as a participant ([`rules::bark_of`]) ended (`EndEntry`
/// 0x006FF020), its conversation deleted, so its end action run.
trait ClearBarks {
    fn clear_speaker(&mut self, world: &mut ScriptWorld, scripts: &mut dyn rules::Scripts, speaker: u32);
}

/// The barks under way, as the systems that play a dialogue's lines hold them.
struct BarkClearer<'a, 'c, 's, 'qw, 'qs, 'b, 'v> {
    commands: &'a mut Commands<'c, 's>,
    voice: &'a mut BarkVoice<'v>,
    barks: &'a Query<'qw, 'qs, (Entity, &'b Bark)>,
    ended: &'a mut HashSet<Entity>,
}

impl ClearBarks for BarkClearer<'_, '_, '_, '_, '_, '_, '_> {
    fn clear_speaker(&mut self, world: &mut ScriptWorld, scripts: &mut dyn rules::Scripts, speaker: u32) {
        for (entity, bark) in self.barks {
            if rules::bark_of(bark.entry.owner, &bark.participants, speaker) && self.ended.insert(entity) {
                rules::run_action(&mut world.0, scripts, bark.entry.owner, &CheckRef(&bark.end), true);
                // `Clear(speaker, 0, 0)`: the face eases to rest (0x006FF0B0 with the flag 0).
                end_entry(self.commands, self.voice, entity, false); // Clear's EndEntry, 0x006FF9BE
            }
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
#[allow(clippy::too_many_arguments)]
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
    let speaker = speaker_of(run.world, owner, l);
    if !participants.contains(&speaker) {
        participants.push(speaker);
    }
    let armed = if run.talks.text(l.text).is_empty() {
        false
    } else {
        let near = near_hero(run.world, speaker);
        let (request, ended) = rules::arm_ambient_dialog(false, speaker, owner, started, others, near);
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
    clear_barks(out.commands, out.voice, run, barks, ended, false, |bark| {
        rules::bark_of(bark.entry.owner, &bark.participants, b.owner)
    });
    if b.act {
        // An opening ambient line, which the mode's refusal plays (AcceptData 0x0068FDA0 -> PlayStartLine 0x007F2370 ->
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
        end_entry(out.commands, out.voice, entity, true);
    }
    if played == BarkLine::Refused {
        info!("bark by {} refused: a bark of its speaker plays", b.owner_tag);
    }
    let armed = played == BarkLine::Armed;
    let speaker = speaker_of(run.world, b.owner, &opening);
    if armed {
        bark_gesture(out.rows, speaker, &opening);
    }
    // Armed, the line's `_m.fxe` and the bank's `.fev` are asked of the resource manager without waiting (0x006FF456,
    // 0x006FF4D5 `FindNoWait`) and the line plays once `IsReady`; the install's reads here are synchronous, so it is ready at
    // once.
    let voice = armed
        .then(|| voice_of(out.voices, run.world, &b.conversation, &opening))
        .flatten();
    let text = if armed {
        plain_line(out.tags, run.world, &run.talks.text(opening.text))
    } else {
        String::new()
    };
    let bark = out.commands.spawn((
        Bark {
            entry: rules::BarkEntry {
                owner: b.owner,
                speaker: if armed { speaker } else { paragon_core::OBJECT_INVALID },
                conversation: b.file,
                line_text: opening.text,
                timer: if armed { bark_seconds(voice.is_some()) } else { 0.0 }, // CALL 0x006FFAE7
                pending: false,
                revert_animation: armed && opening.revert_animation,
                started,
            },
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
        });
    }
}

/// The conversations the scripts asked for (BeginConversation, whose command has found the name and opened it:
/// `conversation_to_open`, `Data::conversation_opens`), its owner the target; and BeginSlideshow's, owned by no one and forced.
fn asked(mut world: ResMut<ScriptWorld>, mut starts: MessageWriter<StartConversation>) {
    if let Some(file) = world.0.interface.slideshow.take() {
        _ = starts.write(StartConversation {
            owner: paragon_core::OBJECT_INVALID,
            tag: String::new(),
            file,
            forced: true,
        });
    }
    for (_initiator, target, file) in std::mem::take(&mut world.0.conversations) {
        let tag = world.0.get(target).map(|o| o.tag.clone()).unwrap_or_default();
        _ = starts.write(StartConversation {
            owner: target,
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
    (faces, cutscenes, mut bark_voice): (
        Query<(&ScriptObject, &crate::creature::face::FacePlay)>,
        Option<Res<crate::conversation::cutscene::Cutscenes>>,
        BarkVoice,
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
    // The post-skip lockout runs down with the frame (0x0068DE0C).
    playing.lockout.tick(dt);
    // A line's cut holding its replies: nothing is chosen until they are offered (its skip is the cut's, cutscene.rs, and its
    // finish offers them, `cut_finished`), and the line's timer runs down as the update's tail has it on the cut's path too
    // (0x0068DE6E and 0x0068DF6C reach 0x0068E1C7; #436).
    if held.0 {
        playing.timer.tick(dt);
        return;
    }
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
    let now = time.elapsed_secs();
    let given = input.0.take();
    let first_empty = playing.first_reply_empty(&talks);
    // The update begins by taking the reply the last one queued (`Update` 0x0068DDD0, 0x0068DDF7: `TakeReply`).
    let mut take = playing.queued.take();
    // `SkipDialogMessage` (0x0068DC10): ignored for a second after the update took a lone continue (0x0068DC3A). Otherwise it
    // sets the cancel-fade flag (0x0068DC67), offers the replies now where the timer has not (0x0068DCE6), and takes a first
    // reply that is empty (`TakeReply(0)`, 0x0068DD20); with none to take it clears the flag again (0x0068DDA3).
    let skip = !playing.lockout.locked() && (skipped || given == Some(0));
    if skip {
        dialogue.1.skip();
        playing.timer.offer();
        if !playing.replies.is_empty() && first_empty {
            take = take.or(Some(0));
        } else {
            dialogue.1.skip_took_nothing();
        }
    }
    // `SelectResponseMessage` (0x0068D050): a reply chosen by key or by the movie is queued (`QueueReply` 0x0068D020) unless the
    // lockout runs, or it is empty and the line shows no "(Continue.)" (+0x1B4); that one is taken by Skip or by itself.
    let selected = response.or_else(|| given.filter(|g| *g > 0).map(|g| g - 1));
    if let Some(index) = selected.filter(|_| playing.timer.offered()) {
        let cut_runs_on = cutscenes
            .as_ref()
            .and_then(|c| c.playing.as_ref())
            .is_some_and(|p| p.runs_on_past_voice());
        let continue_text = line(&playing.conversation, playing.line).is_some_and(|l| l.no_vo_in_game) && !cut_runs_on;
        let texts: Vec<Option<bool>> = playing
            .replies
            .iter()
            .map(|&r| {
                (r != rules::NO_REPLY)
                    .then(|| line(&playing.conversation, r).is_some_and(|r| !talks.text(r.text).is_empty()))
            })
            .collect();
        let lockout = if playing.lockout.locked() { 1.0 } else { 0.0 };
        if rules::handle_select_response_message(false, lockout, continue_text, &texts, index)
            && index < playing.replies.len()
        {
            if take.is_none() {
                take = Some(index);
            } else {
                playing.queued = Some(index);
            }
        }
    }
    // What the update does of a voice that has ended, a line with no cut (0x0068DDD0): the lone continue of a speaker that has a
    // voice is queued, with the lockout started; with other replies the movie is told, each such frame. The offered replies are
    // those of the last offer (the vector, 0x0068DE0C's test), so before the offer there is none.
    let line_cut = line(&playing.conversation, playing.line).is_some_and(|l| l.cutscene && !l.skip);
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
    // The timer's tail (0x0068E1C7): while it is not below 0 it runs down by the frame; at 0 or less the replies are offered
    // (0x0068E1FD).
    playing.timer.tick(dt);
    let Some(reply) = take.and_then(|i| playing.replies.get(i).copied()) else {
        return;
    };
    // The reply as `TakeReply` has it (0x0068D8F0): -1 is the line's own continue, which is logged and goes on (`Advance(-1)`).
    let reply = (reply != rules::NO_REPLY).then_some(reply);
    // A reply with text goes to the journal (AddPlayerConversationLine 0x006F26B0).
    if let Some(r) = reply.and_then(|r| line(&playing.conversation, r))
        && !run.talks.text(r.text).is_empty()
    {
        run.world.0.journal.add_player_line(r.text);
    }
    let next = advance(
        &mut run,
        &playing.conversation,
        &mut playing.once,
        playing.line,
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
                owner_tag: playing.owner_tag,
                file: playing.file,
                conversation: playing.conversation,
                line: playing.line,
                once: playing.once,
                end: playing.end,
                act: false,
                participants: playing.participants.ids(),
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
#[allow(clippy::too_many_arguments)]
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
    let speaks = line(&playing.conversation, playing.line)
        .filter(|l| !playing.slideshow && !l.cutscene && world.0.get(speaker_of(&world, playing.owner, l)).is_some());
    if let Some(l) = speaks {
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
            let mut scripts = Installed {
                install: &install.0,
                cache: &mut cache,
                talks: Some(&talks),
            };
            crate::conversation::participants::enters_dialogue(&mut world.0, &mut scripts, speaker); // 0x0068E7E7
        }
    }
    // A line's cut has the voice, from its speak-line action (cutscene.rs `advance`), and the line's own isn't played; a Skip
    // line's cut never plays (DAOLib dev/PLOTS.md, "A line's cut"). Until then the last line's stops.
    let by_cut = line(&playing.conversation, playing.line).is_some_and(|l| l.cutscene && !l.skip);
    let voice = line(&playing.conversation, playing.line)
        .filter(|_| by_cut || speaks.is_some())
        .and_then(|l| voice_of(&voices, &world, &playing.conversation, l));
    playing.spoken = voice.is_some();
    let speaker = line(&playing.conversation, playing.line).map(|l| speaker_of(&world, playing.owner, l));
    playing.voice_speaker = speaker;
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
    playing.voice_until = if by_cut {
        None
    } else {
        voice.as_ref().map(|_| f32::INFINITY)
    };
    playing.voice_over = false;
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
        playing.timer.show(length);
        playing.timer.tick(time.delta_secs());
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
    let offered = playing.timer.offered() && !held.0;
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
            // entry (`EndEntry` 0x006FF020), deleting the conversation, its end action run.
            run_action(&mut run, &bark.end, true);
            commands.entity(entity).despawn();
            ended.insert(entity);
            debug!("bark of {} ends", bark.owner_tag);
            continue;
        }
        let Some((_, l)) = next else { continue };
        let armed = played == BarkLine::Armed;
        bark.entry.speaker = if armed {
            speaker_of(run.world, owner, &l)
        } else {
            paragon_core::OBJECT_INVALID
        };
        bark.entry.revert_animation = armed && l.revert_animation;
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
            });
        }
        text.0 = if armed {
            plain_line(&tags, run.world, &talks.text(l.text))
        } else {
            String::new()
        };
        if armed {
            bark_gesture(&mut rows, bark.entry.speaker, &l);
        }
    }
    // The entries `Arm` ended (`EndEntry(other, 1)` at 0x006FF32A): each conversation deleted, its end action run.
    for other in stop {
        if let Ok((_, bark, _)) = barks.get(other) {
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
        end_entry(&mut commands, &mut bark_voice, other, true); // Arm's, 0x006FF32A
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
/// lets the barks under way go (the world they ran in is gone). INFERRED (#169): the line is the conversation's first NPC
/// line of that text, and the speaker is the line's own (the saved one is not given to the line).
#[allow(clippy::too_many_arguments)]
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
        let (owner, _speaker, file, text) = rules::restored_start(&rules::BarkSave {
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
        let Some(at) = conversation
            .lines
            .iter()
            .position(|l| l.as_ref().is_some_and(|l| !l.player && l.text == text))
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
            owner_tag,
            file: saved.conversation.trim_end_matches(".dlg").to_owned(),
            conversation,
            line: at as u32,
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
        let near = near_hero(&world, bark.entry.speaker);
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

    /// `Conversation::BuildVoiceOverName` 0x007F2B70: the `_f` voice is asked for when the party leader's gender is 2
    /// (0x007F2C2A), whoever speaks; a leader that is not an object answers `_m` (0x007F2C1F).
    #[test]
    fn build_voice_over_name_0x007f2b70_follows_the_party_leaders_gender() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let area = world
            .0
            .add(paragon_core::ObjectType::Area, "a", "a", world.0.module(), [0.0; 3]);
        let leader = world
            .0
            .add(paragon_core::ObjectType::Creature, "l", "l", area, [0.0; 3]);
        assert!(!voice_female(&world), "no leader object: _m");
        world.0.party_state.leader = leader;
        world
            .0
            .get_mut(leader)
            .unwrap()
            .state
            .insert("gender", VOICE_FEMALE_GENDER);
        assert!(voice_female(&world));
        world.0.get_mut(leader).unwrap().state.insert("gender", 1);
        assert!(!voice_female(&world));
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

    /// ExpandDesignerTag (0x0051D620): the dog's name (GetDogNameString 0x0062ED50) as well as the hero's.
    #[test]
    fn expand_designer_tag_0x0051d620_a_drawn_line_gives_the_partys_names() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let names = &mut world.0.party_state.names;
        names.first = "Ana".to_owned();
        names.last = "Cousland".to_owned();
        names.dog = "Rex".to_owned();
        assert_eq!(
            plain_line(&[], &world, "<FirstName/>|<LastName/>|<FullName/>|<DogName/>"),
            "Ana|Cousland|Ana Cousland|Rex"
        );
    }

    /// ExpandDesignerTag (0x0051D620): with no party (GetParty 0x005D57C0 null) a name tag comes back as it is
    /// (0x0051D667), and the text field drops it as a tag it does not know.
    #[test]
    fn expand_designer_tag_0x0051d620_a_drawn_line_with_no_party_drops_the_name_tags() {
        let mut world = ScriptWorld(paragon_core::World::default());
        world.0.party_state.names.first = "Ana".to_owned();
        world.0.party_state.names.dog = "Rex".to_owned();
        let party = world.0.party();
        world.0.destroy(party);
        assert_eq!(
            plain_line(&[], &world, "Hail, <FirstName/> and <DogName/>!"),
            "Hail,  and !"
        );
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
        script.0.switch_mode(paragon_core::GameMode::Cutscene, true);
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

    /// The speakers whose barks a line cleared.
    #[derive(Default)]
    struct Cleared(Vec<u32>);

    impl ClearBarks for Cleared {
        fn clear_speaker(&mut self, _: &mut ScriptWorld, _: &mut dyn rules::Scripts, speaker: u32) {
            self.0.push(speaker);
        }
    }

    fn playing_of(c: Conversation, owner: u32, player: u32) -> Playing {
        let mut playing = Playing::new(
            owner,
            "",
            "",
            c,
            0,
            HashSet::new(),
            false,
            end_action(&Conversation::default()),
        );
        playing.player = player;
        playing
    }

    /// #1, PlayLine (0x007F1EF0) and HasParticipant (0x007F0930): every line's speaker joins the participants and is frozen
    /// while it stays listed, a third party (a companion interjecting) as much as the owner; a line spoken clears its
    /// speaker's barks (0x007F20DD); the first line shown begins dialogue mode once (BeginOnce 0x007EED30) and opens the
    /// journal's record, each line recorded with its speaker's current name strref (ShowLine 0x0068E381).
    #[test]
    fn a_lines_speaker_is_frozen_as_a_participant() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let area = world
            .0
            .add(paragon_core::ObjectType::Area, "a", "a", world.0.module(), [0.0; 3]);
        let owner = world
            .0
            .add(paragon_core::ObjectType::Creature, "o", "o", area, [0.0; 3]);
        let alistair = world.0.add(
            paragon_core::ObjectType::Creature,
            "alistair",
            "alistair",
            area,
            [2.0, 0.0, 0.0],
        );
        // Its name's strref now, as SetLocName left it (ShowLine 0x0068E381 reads the object's +0xD4).
        world.0.get_mut(alistair).unwrap().state.insert("name_strref", 4242);
        let talks = Talks::default();
        let mut mock = Mock::default();
        let c = Conversation {
            lines: vec![
                Some(ConversationLine::default()),
                Some(ConversationLine {
                    speaker: "alistair".into(),
                    text: 7,
                    ..Default::default()
                }),
            ],
            starts: vec![0],
            ..Default::default()
        };
        let mut playing = playing_of(c, owner, world.0.hero());
        let mut cleared = Cleared::default();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner,
            passed: 0,
        };
        assert!(show_line(&mut run, &mut playing, 0, &mut cleared));
        assert!(
            playing.begin_due && playing.begun,
            "the first line shown begins dialogue mode"
        );
        playing.begin_due = false;
        assert!(!run.world.0.frozen.contains(&alistair));
        assert!(show_line(&mut run, &mut playing, 1, &mut cleared));
        assert!(!playing.begin_due, "begun once");
        assert!(
            run.world.0.frozen.contains(&alistair),
            "the interjecting speaker is held"
        );
        assert_eq!(cleared.0, [owner, alistair]);
        assert_eq!(
            run.world.0.journal.conversations[0],
            [[u32::MAX, 0, 0], [4242, 7, 0]],
            "the journal names each speaker by its object's name strref, none for one with none"
        );
        // The conversation gone: none of them frozen.
        let_go(&mut run.world.0, run.scripts, &mut playing.participants);
        assert!(run.world.0.frozen.is_empty());
    }

    /// PlayLine's ambient switch (0x007F2000..0x007F2069): an ambient line releases the participants, takes the player off the
    /// list and makes the conversation ambient; its marks and its action wait for the ambient manager's request
    /// (`begin_bark`), so nothing of it runs here.
    #[test]
    fn the_first_ambient_line_makes_the_conversation_ambient() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        let hero = world.0.hero();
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
        let mut playing = playing_of(c, 9, hero);
        admit(&mut world.0, &mut playing.participants, 9);
        admit(&mut world.0, &mut playing.participants, hero);
        let mut cleared = Cleared::default();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 9,
            passed: 0,
        };
        assert!(show_line(&mut run, &mut playing, 0, &mut cleared));
        assert!(!playing.ambient, "a line not ambient changes nothing");
        assert!(show_line(&mut run, &mut playing, 1, &mut cleared));
        assert!(playing.ambient);
        assert!(!run.world.0.frozen.contains(&hero), "the player is off the list");
        assert!(mock.log.is_empty(), "the ambient line's action waits for its request");
    }

    /// #1 (`OfferReplies` 0x007F1A40, `ShowResponses` 0x00690B70): an NPC line with no reply child offers the empty "continue"
    /// (-1), which the mode's update then takes by itself when its voice ends; a line with a worded reply offers that alone.
    #[test]
    fn a_line_with_no_reply_offers_the_empty_continue() {
        let mut world = ScriptWorld(paragon_core::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        let c = Conversation {
            lines: vec![
                Some(ConversationLine::default()),
                Some(ConversationLine {
                    children: vec![2],
                    ..Default::default()
                }),
                Some(ConversationLine {
                    player: true,
                    text: u32::MAX,
                    ..Default::default()
                }),
            ],
            starts: vec![0],
            ..Default::default()
        };
        let mut playing = playing_of(c, 9, world.0.hero());
        let mut cleared = Cleared::default();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 9,
            passed: 0,
        };
        assert!(show_line(&mut run, &mut playing, 0, &mut cleared));
        assert_eq!(playing.replies, [rules::NO_REPLY], "no reply child: the -1 continue");
        assert!(playing.first_reply_empty(&talks));
        assert!(paragon_core::staging::lone_reply(playing.replies.len(), true));
        // A line whose only reply has no text offers that reply, the empty "continue" the file wrote.
        assert!(show_line(&mut run, &mut playing, 1, &mut cleared));
        assert_eq!(playing.replies, [2]);
        assert!(playing.first_reply_empty(&talks), "its text is empty");
    }

    /// #6 (`BeginConversation` 0x006913E0): the controlled creature's entry step is `MovementController::SetState(0)`, which leaves the
    /// stop clip to the animation controller; the owner's is a `HardStop` (0x00A63AF0), which lets every clip go.
    #[test]
    fn the_controlled_creature_is_set_to_state_zero_and_the_owner_hard_stopped() {
        use crate::movement::transition::Motion;
        use crate::scripting::performer::{Performer, PlayRowNow};
        use crate::world::level::Walker;
        use paragon_core::staging::EntryStep;
        let mut app = App::new();
        app.add_message::<EntryAct>()
            .add_message::<PlayRowNow>()
            .add_systems(Update, entry_acts);
        let running = || Walker {
            motion: Motion::Moving,
            speed: 1.0,
            stop_row: 4,
            running: true,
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
            (w.motion, w.speed, w.stop_row)
        };
        assert_eq!(
            walker(&app, controlled),
            (Motion::Idle, 0.0, 4),
            "state 0, its stop clip left"
        );
        assert_eq!(
            walker(&app, owner),
            (Motion::Idle, 0.0, 0),
            "a hard stop lets the clips go"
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
