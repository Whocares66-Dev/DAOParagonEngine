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
//! it returns an int other than 0 (an empty one passes), an action's answer is ignored. A plot's
//! flag is read and set as the engine does it, the plot's script called (DAOLib dev/PLOTS.md;
//! paragon-script's plots.rs): a defined flag (128 and up) is its answer. Not yet: the
//! condition's parameter (GetConversationEntryParameter). When the conversation ends the creature is sent
//! EVENT_TYPE_AMBIENT_CONTINUE with itself as object 0 (0x007F2800), so its ambient behaviour
//! resumes.
//!
//! A line's Visibility (12206) limits how often it is offered (IsLineAvailable, 0x007F05B0 and
//! 0x007F0C80; PlayLine records the line, 0x007F1640 and 0x007F1700): 1 once in a conversation (by
//! its index, on the conversation), 2 once in a game (by its text's string reference, on the
//! player: paragon-script's `World::lines_spoken`). A line refused so is passed over as one whose
//! condition fails: an opening, an NPC answer, a reply offered, a bark's next line (#22: Mouse's
//! barks and lessons in the Harrowing are once in a game).
//!
//! A conversation whose opening line is ambient (ConversationLineAmbient) is a bark, as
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
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, PlotCheck, Strings};
use paragon_script::GameMode;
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
    /// Ends the conversation playing without its end (an area transition takes the party away):
    /// its participants unfrozen, the game mode it came from back.
    pub fn stop(&mut self, world: &mut ScriptWorld) {
        if let Some(playing) = self.0.take() {
            finish(world, &playing);
        }
    }

    pub fn is_playing(&self) -> bool {
        self.0.is_some()
    }

    /// The slideshow's picture for the line shown (`Conversation.Picture`): its line's texture, empty for none (the movie
    /// keeps the one before).
    #[cfg(feature = "gui")]
    pub fn picture(&self) -> String {
        self.0
            .as_ref()
            .and_then(|p| p.slides.get(p.line as usize).cloned())
            .unwrap_or_default()
    }

    /// The object speaking the line shown, as resolved (an inactive speaker's line is the owner's).
    pub fn speaker(&self, world: &ScriptWorld) -> Option<u32> {
        let playing = self.0.as_ref()?;
        let l = line(&playing.conversation, playing.line)?;
        Some(speaker_of(world, playing.owner, l))
    }

    /// Whether the line shown offers one reply alone, an empty continue (which the engine takes by
    /// itself once the line's cut has finished, 0x0068DED1).
    pub fn lone_continue(&self, talks: &Talks) -> bool {
        self.0.as_ref().is_some_and(|p| {
            p.replies.len() == 1 && line(&p.conversation, p.replies[0]).is_some_and(|r| talks.text(r.text).is_empty())
        })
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
            has_voice: playing.voice_until.is_some(),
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
    /// cut, not in the second after a continue taken by itself (the input system's own tests). In the game they are not
    /// shown before, so there is nothing to choose.
    pub fn offering(&self, held: bool, now: f32) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| !p.replies.is_empty() && (p.offered || now >= p.offer_at) && !held && now >= p.deaf_until)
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

/// The conversation requests waiting to be taken (the game-mode controller's stack, DAOLib CUTSCENES.md "Who takes it":
/// first in, first out, a dialogue request waiting while a cutscene or another conversation plays). They belong to the
/// world they were asked in: a load or the start menu lets them go with it ([`let_go_requests`], #245), or a request
/// asked in the world left (Jowan's wake-up, asked in the mage origin's tower while the opening cutscene played) is
/// taken in the world loaded, its owner's id another object's there.
#[derive(Resource, Default)]
pub struct WaitingConversations(std::collections::VecDeque<StartConversation>);

/// The conversations asked and not yet started, let go with the world they were asked in (a load, the start menu: #245).
/// That the engine's load drops the controller's waiting requests is inferred (#169): a request's owner is an object of
/// the module the load replaces.
pub fn let_go_requests(world: &mut World) {
    world.resource_mut::<WaitingConversations>().0.clear();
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
    /// The line whose voice was asked for, and when that voice ends (none without one).
    voiced: Option<u32>,
    voice_until: Option<f32>,
    /// When the line's replies are offered: its timer, the voice's length less 0.3 s, run out (at
    /// once with no voice), or the line skipped (lib-agent-2's reading of ShowLine 0x0068E250).
    offer_at: f32,
    offered: bool,
    /// Choices and skips are not taken until then, a second after a continue taken by itself.
    deaf_until: f32,
    /// A slideshow's (BeginSlideshow, built forced): no participants, the Slideshow scene; and each line's picture by its
    /// index (`ConversationLineSlideShowTexture`, 12218), which the scene reads as `Conversation.Picture`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    slideshow: bool,
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    slides: Vec<String>,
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
struct Bark {
    owner: u32,
    owner_tag: String,
    speaker: u32,
    conversation: Conversation,
    line: u32,
    until: f32,
    /// The lines spoken that show once in a conversation (Visibility 1).
    once: HashSet<u32>,
}

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub(crate) fn hero_female(world: &ScriptWorld) -> bool {
    world
        .0
        .get(world.0.hero())
        .is_some_and(|h| h.state.get("gender") == Some(&2))
}

/// Whether the hero is within a bark's range of its speaker.
fn near_hero(world: &ScriptWorld, speaker: u32) -> bool {
    let at = |id: u32| world.0.get(id).map(|o| Vec3::from_array(o.position));
    match (at(speaker), at(world.0.hero())) {
        (Some(s), Some(h)) => s.distance(h) <= BARK_RANGE,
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
        paragon_script::leader(&world.0)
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
fn finish(world: &mut ScriptWorld, playing: &Playing) {
    let hero = world.0.hero();
    world.0.frozen.remove(&playing.owner);
    world.0.frozen.remove(&hero);
    // The release reads CREATURE_SPAWN_DEAD again (0x007F2800, at 0x007F2B12).
    world.0.spawn_dead_pending.extend([playing.owner, hero]);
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

/// The conversation's mode (4), forced, as BeginConversation asks it (0x006976B0). Where the controller has already taken
/// this conversation's request (a cut's end took it from the stack, `World::leave_cutscene`) the mode is 4 and the
/// conversation starts in it: asked again under 4 it would wait on the stack behind itself (a conversation takes no
/// request until it is over, `World::set_game_mode`).
fn enter_dialogue(world: &mut paragon_script::World) {
    if world.interface.game_mode != GameMode::Dialog {
        world.set_game_mode(GameMode::Dialog, true);
    }
}

pub struct DialoguePlugin;

impl Plugin for DialoguePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dialogue>()
            .init_resource::<DialogueInput>()
            .init_resource::<RepliesHeld>()
            .init_resource::<OpenAt>()
            .init_resource::<WaitingConversations>()
            .add_message::<StartConversation>()
            .add_systems(Startup, setup_text)
            .add_systems(PreUpdate, talk_tables_follow_hero)
            .add_systems(
                Update,
                (
                    talk_key, test_talk, asked, start, choose, voice_line, show, bark_on, bark_place,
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
    // camera's frame is an 8-bit gamma texture of its own (gamma.rs), so this camera has a texture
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

/// What the conditions and actions run with: the world, the install's scripts, and the owner.
struct Runner<'a> {
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: &'a Talks,
    owner: u32,
}

impl Runner<'_> {
    /// Whether a line's condition holds: its script's (an int other than 0), then its plot's.
    fn holds(&mut self, check: &PlotCheck) -> bool {
        if !check.script.is_empty() {
            match crate::scripting::run_now(
                self.world,
                self.install,
                self.cache,
                Some(self.talks),
                &check.script,
                self.owner,
            ) {
                Ok(Some(answer)) if answer != 0 => {}
                Ok(_) => return false,
                Err(e) => {
                    warn!("conversation condition {}: {e}", check.script);
                    return false;
                }
            }
        }
        if check.plot.is_empty() || check.flag < 0 {
            return true;
        }
        // As the engine reads it, the plot's script called: a defined flag is its answer.
        let set = crate::scripting::plots::plot_flag(
            self.world,
            self.install,
            self.cache,
            Some(self.talks),
            &check.plot,
            check.flag,
            self.owner,
        );
        set == (check.test != 0)
    }

    /// A line's action done: its script run, its plot's flag written as its test.
    fn act(&mut self, check: &PlotCheck) {
        if !check.script.is_empty()
            && let Err(e) = crate::scripting::run_now(
                self.world,
                self.install,
                self.cache,
                Some(self.talks),
                &check.script,
                self.owner,
            )
        {
            warn!("conversation action {}: {e}", check.script);
        }
        if !check.plot.is_empty() && check.flag >= 0 {
            crate::scripting::plots::set_plot_flag(
                self.world,
                self.install,
                self.cache,
                Some(self.talks),
                &check.plot,
                check.flag,
                check.test != 0,
                self.owner,
            );
        }
    }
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
    candidates.iter().copied().find(|&i| {
        line(c, i).is_some_and(|l| l.player == player && visible(run.world, once, i, l))
            && line(c, i).is_some_and(|l| run.holds(&l.condition))
    })
}

/// Shows an NPC line: its switches at its start, its action done, the replies it offers found. A
/// line passed over goes on by itself where none of its replies has text (through the first that
/// holds) or it has none (to its first NPC child that holds). None ends the conversation.
fn arrive(run: &mut Runner<'_>, playing: &mut Playing, npc: u32) -> bool {
    let mut npc = npc;
    for _ in 0..64 {
        if !show_line(run, playing, npc) {
            return false;
        }
        let l = match line(&playing.conversation, npc) {
            Some(l) => l.clone(),
            None => return false,
        };
        if !passed_over(run.talks, &l) {
            return true;
        }
        let worded = playing
            .replies
            .iter()
            .any(|&r| line(&playing.conversation, r).is_some_and(|r| !run.talks.text(r.text).is_empty()));
        if worded {
            return true;
        }
        switch(run.world, &l, false);
        let next = match playing.replies.first().copied() {
            Some(reply) => {
                let Some(r) = line(&playing.conversation, reply).cloned() else {
                    return false;
                };
                switch(run.world, &r, true);
                run.act(&r.action);
                spoken(run.world, &mut playing.once, reply, &r);
                switch(run.world, &r, false);
                first_holding(run, &playing.conversation, &r.children, false, &playing.once)
            }
            None => first_holding(run, &playing.conversation, &l.children, false, &playing.once),
        };
        match next {
            Some(n) => npc = n,
            None => return false,
        }
    }
    false
}

/// An NPC line made the one shown: its switches at its start, its action, kept as spoken, and the
/// replies it offers.
fn show_line(run: &mut Runner<'_>, playing: &mut Playing, npc: u32) -> bool {
    let Some(l) = line(&playing.conversation, npc).cloned() else {
        return false;
    };
    switch(run.world, &l, true);
    run.act(&l.action);
    spoken(run.world, &mut playing.once, npc, &l);
    playing.line = npc;
    let replies: Vec<u32> = l
        .children
        .iter()
        .copied()
        .filter(|&i| {
            line(&playing.conversation, i).is_some_and(|r| r.player && visible(run.world, &playing.once, i, r))
        })
        .collect();
    let mut offered: Vec<u32> = replies
        .into_iter()
        .filter(|&i| line(&playing.conversation, i).is_some_and(|r| run.holds(&r.condition)))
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
    let mut e = paragon_script::EventData::new(1026);
    e.target = owner;
    e.creator = owner;
    e.objects = vec![owner];
    let at = world.0.now;
    world.0.queue(paragon_script::Queued {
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
    mut waiting: ResMut<WaitingConversations>,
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
    waiting.0.extend(starts.read().map(|s| StartConversation {
        owner: s.owner,
        tag: s.tag.clone(),
        file: s.file.clone(),
        forced: s.forced,
    }));
    // A script's cutscene takes no request until it ends (GameModeCutscene's slots 10 and 12 false, 11 only once the cut is
    // over: DAOLib dev/CUTSCENES.md "Who takes it"), so a conversation asked during it waits, and is started (its line chosen)
    // when the cut is left (World::mode_request_waits).
    while dialogue.0.is_none() && !world.0.mode_request_waits(GameMode::Dialog) {
        let Some(s) = waiting.0.pop_front() else { break };
        let mut run = Runner {
            world: &mut world,
            install: &install.0,
            cache: &mut cache,
            talks: &talks,
            owner: s.owner,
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
                continue;
            }
        };
        let once = HashSet::new();
        let first = match open_at.0.take() {
            Some(at) => Some(at),
            None => first_holding(&mut run, &conversation, &conversation.starts.clone(), false, &once),
        };
        let Some(first) = first else {
            info!("conversation {file}: no opening line holds");
            continue;
        };
        // The line the start ends on (PlayLine's, through the empty and Skip lines: Conversation::Start tests
        // IsLineAmbient on it, 0x007F2342; DAOLib 034173c: PLOTS.md:35 and TURN_BASED.md:538, where the surrender asks twice
        // and the second plays as a bark): ambient, it plays as a bark and refuses
        // dialogue mode, so the next request is taken at once.
        // A forced one (the slideshow's) plays in dialogue mode all the same (0x0068FDE3: the mode's enter goes on when
        // Conversation::Start refuses and the force byte is set).
        let opening_ambient = !s.forced && line(&conversation, first).is_some_and(|l| l.ambient);
        let (conversation, once, bark_line, act) = if opening_ambient {
            (conversation, once, first, true)
        } else {
            // A conversation clears its owner's barks.
            for (entity, bark) in &barks {
                if bark.owner == s.owner {
                    commands.entity(entity).despawn();
                }
            }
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
                deaf_until: 0.0,
                voice_until: None,
                slideshow: s.forced,
                slides: if s.forced { slides(&install.0, file) } else { Vec::new() },
            };
            if !arrive(&mut run, &mut playing, first) {
                end(run.world, s.owner);
                continue;
            }
            if !s.forced && line(&playing.conversation, playing.line).is_some_and(|l| l.ambient) {
                // Its action was done as the line was reached.
                (playing.conversation, playing.once, playing.line, false)
            } else if s.forced {
                // A slideshow has no participants (0x0068CEE0(-1, -1, ...)): none is frozen or turned.
                info!("slideshow {file}");
                enter_dialogue(&mut run.world.0);
                dialogue.0 = Some(playing);
                continue;
            } else {
                info!("conversation {file} with {}", s.tag);
                // Dialogue mode (4), forced, as the engine's own switch is; its participants, the
                // owner and the hero, frozen (lib-agent-2: only they stop; the world goes on).
                let hero = run.world.0.hero();
                enter_dialogue(&mut run.world.0);
                run.world.0.frozen.insert(s.owner);
                run.world.0.frozen.insert(hero);
                dialogue.0 = Some(playing);
                continue;
            }
        };
        let Some(opening) = line(&conversation, bark_line).cloned() else {
            continue;
        };
        let mut once = once;
        // A bark: its owner's and speaker's barks cleared, its line done and shown.
        let speaker = speaker_of(run.world, s.owner, &opening);
        for (entity, bark) in &barks {
            if bark.owner == s.owner || bark.speaker == speaker {
                commands.entity(entity).despawn();
            }
        }
        if act {
            switch(run.world, &opening, true);
            run.act(&opening.action);
            spoken(run.world, &mut once, bark_line, &opening);
        }
        info!("bark {file} by {}", s.tag);
        bark_gesture(&mut rows, speaker, &opening);
        let voice = near_hero(run.world, speaker)
            .then(|| voice_of(&voices, run.world, &conversation, &opening))
            .flatten();
        let bark = commands.spawn((
            Bark {
                owner: s.owner,
                owner_tag: s.tag.clone(),
                speaker,
                conversation,
                line: bark_line,
                until: time.elapsed_secs() + bark_seconds(voice.as_ref().map(|v| v.seconds)),
                once,
            },
            Text::new(plain_line(&tags, &world, &talks.text(opening.text))),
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
            speak.write(Speak {
                slot: VoiceSlot::Bark(bark.id()),
                clip,
                speaker: Some(speaker),
            });
        }
    }
}

/// Each line's slideshow picture by its index (`ConversationLineSlideShowTexture`, 12218, DAOLib dev/gff4_fields.csv), read
/// from the file's lines as they are listed (12002): core's conversation reader does not keep the field.
fn slides(install: &daolib_sys::Index, file: &str) -> Vec<String> {
    install
        .read(&format!("{file}.dlg"))
        .ok()
        .and_then(|b| {
            let g = daolib_sys::Gff4::parse(&b).ok()?;
            let root = g.root()?;
            Some(
                root.list(12002)
                    .iter()
                    .map(|l| l.string(12218).unwrap_or_default())
                    .collect(),
            )
        })
        .unwrap_or_default()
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
            owner: paragon_script::OBJECT_INVALID,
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
    // A line's cut holding its replies: nothing is chosen until it lets them go (its skip is the cut's, cutscene.rs).
    if held.0 {
        return;
    }
    let owner = playing.owner;
    let mut run = Runner {
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: &talks,
        owner,
    };
    let now = time.elapsed_secs();
    let given = input.0.take();
    // For a second after a continue taken by itself, neither choices nor skips are taken.
    let deaf = now < playing.deaf_until;
    let skip = !deaf && (skipped || given == Some(0));
    // The replies come at the line's timer, or at once when it is skipped (the voice playing on
    // until the next line starts).
    if !playing.offered && (now >= playing.offer_at || skip) {
        playing.offered = true;
    }
    // A voiced line's lone empty "continue" is taken by itself once its voice (and its face, not
    // played yet) has ended, or at once when skipped; a line with no reply goes on as its voice
    // ends. A line without voice waits for the player.
    let voice_done = playing.voice_until.is_some_and(|t| now >= t);
    let lone_continue = playing.replies.len() == 1
        && line(&playing.conversation, playing.replies[0]).is_some_and(|r| talks.text(r.text).is_empty());
    let by_itself = lone_continue && (voice_done || (skip && playing.voice_until.is_some()));
    let chosen = if !playing.offered || deaf {
        None
    } else {
        response
            .or_else(|| given.filter(|g| *g > 0).map(|g| g - 1))
            .or_else(|| (lone_continue && skip).then_some(0))
    }
    .or_else(|| by_itself.then_some(0));
    if by_itself {
        playing.deaf_until = now + 1.0;
    }
    let next = if playing.replies.is_empty() {
        if !skip && !voice_done {
            return;
        }
        // An NPC line with no replies goes on to its first NPC child that holds, else ends.
        let left = line(&playing.conversation, playing.line).cloned();
        if let Some(left) = &left {
            switch(run.world, left, false);
        }
        let children = left.map(|l| l.children).unwrap_or_default();
        first_holding(&mut run, &playing.conversation, &children, false, &playing.once)
    } else {
        let Some(reply) = chosen.and_then(|i| playing.replies.get(i).copied()) else {
            return;
        };
        let Some(r) = line(&playing.conversation, reply).cloned() else {
            return;
        };
        if let Some(left) = line(&playing.conversation, playing.line).cloned() {
            switch(run.world, &left, false);
        }
        switch(run.world, &r, true);
        run.act(&r.action);
        spoken(run.world, &mut playing.once, reply, &r);
        switch(run.world, &r, false);
        first_holding(&mut run, &playing.conversation, &r.children, false, &playing.once)
    };
    let going_on = next.is_some_and(|n| arrive(&mut run, playing, n));
    if !going_on {
        if let Some(playing) = dialogue.0.take() {
            finish(&mut world, &playing);
        }
        info!("conversation ends");
    }
}

/// The voice of the conversation's line shown, asked for once as the line comes; stopped when the
/// conversation ends.
fn voice_line(
    time: Res<Time>,
    world: Res<ScriptWorld>,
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
    }
    let voice =
        line(&playing.conversation, playing.line).and_then(|l| voice_of(&voices, &world, &playing.conversation, l));
    let now = time.elapsed_secs();
    playing.voice_until = voice.as_ref().map(|v| now + v.seconds);
    // The line's timer: the voice's length less 0.3 s, none without a voice.
    playing.offer_at = voice.as_ref().map_or(now, |v| now + (v.seconds - 0.3).max(0.0));
    playing.offered = voice.is_none();
    match voice {
        Some(clip) => {
            info!("voice {} ({:.1} s)", clip.name, clip.seconds);
            speak.write(Speak {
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
        let mut run = Runner {
            world: &mut world,
            install: &install.0,
            cache: &mut cache,
            talks: &talks,
            owner,
        };
        if line(&bark.conversation, bark.line).is_some_and(|l| l.revert_animation) {
            rows.write(crate::scripting::performer::PlayRow {
                object: bark.speaker,
                row: 1,
            });
        }
        let children = line(&bark.conversation, bark.line)
            .map(|l| l.children.clone())
            .unwrap_or_default();
        let bark = &mut *bark;
        let next = first_holding(&mut run, &bark.conversation, &children, true, &bark.once).and_then(|reply| {
            let r = line(&bark.conversation, reply).cloned()?;
            run.act(&r.action);
            spoken(run.world, &mut bark.once, reply, &r);
            first_holding(&mut run, &bark.conversation, &r.children, false, &bark.once)
        });
        let next = next.and_then(|n| {
            line(&bark.conversation, n)
                .cloned()
                .filter(|l| l.ambient)
                .map(|l| (n, l))
        });
        match next {
            Some((n, l)) => {
                run.act(&l.action);
                spoken(run.world, &mut bark.once, n, &l);
                bark.speaker = speaker_of(run.world, owner, &l);
                bark.line = n;
                let voice = near_hero(run.world, bark.speaker)
                    .then(|| voice_of(&voices, run.world, &bark.conversation, &l))
                    .flatten();
                bark.until = now + bark_seconds(voice.as_ref().map(|v| v.seconds));
                if let Some(clip) = voice {
                    speak.write(Speak {
                        slot: VoiceSlot::Bark(entity),
                        clip,
                        speaker: Some(bark.speaker),
                    });
                }
                text.0 = plain_line(&tags, run.world, &talks.text(l.text));
                bark_gesture(&mut rows, bark.speaker, &l);
            }
            None => {
                commands.entity(entity).despawn();
                end(&mut world, owner);
                debug!("bark of {} ends", bark.owner_tag);
            }
        }
    }
}

/// Each bark over its speaker's head, shown while the hero is within 35 m of the speaker.
fn bark_place(
    world: Res<ScriptWorld>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    speakers: Query<(&ScriptObject, &GlobalTransform)>,
    mut barks: Query<(&Bark, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    for (bark, mut node, mut visibility, computed) in &mut barks {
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
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        if !game.join("bin_ship").exists() {
            return;
        }
        let index =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let talks = Talks::new(Arc::new(index));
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
        let mut world = ScriptWorld(paragon_script::World::default());
        let area = world
            .0
            .add(paragon_script::ObjectType::Area, "a", "a", world.0.module(), [0.0; 3]);
        let sten = world.0.add(
            paragon_script::ObjectType::Creature,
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
        let world = ScriptWorld(paragon_script::World::default());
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
        let mut world = ScriptWorld(paragon_script::World::default());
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
        world.init_resource::<WaitingConversations>();
        world.init_resource::<Messages<StartConversation>>();
        world.init_resource::<OpenAt>();
        let jowan = || StartConversation {
            owner: 221,
            tag: "bhm100cr_jowan".into(),
            file: "bhm100_jowan".into(),
            forced: false,
        };
        world.resource_mut::<WaitingConversations>().0.push_back(jowan());
        world.write_message(jowan());
        world.resource_mut::<OpenAt>().0 = Some(183);
        let_go_requests(&mut world);
        assert!(world.resource::<WaitingConversations>().0.is_empty());
        assert!(world.resource::<Messages<StartConversation>>().is_empty());
        assert_eq!(world.resource::<OpenAt>().0, None);
    }
}
