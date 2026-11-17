//! The conversation area's contract, asked at its boundary: the eleven properties of the area's page (the conversation as
//! the exe has it, GOG 1.05), in the page's order. A test files a request as BeginConversation does
//! (`World::ask_conversation`), takes it as the game mode controller's update does (`World::update_game_mode` with
//! [`DialogueHost`]: `AcceptData` inside the take, the start line in the enter, the deletion in the leave), voices
//! a line as the host does ([`DialogueMode::line_voiced`]), sends the two messages ([`DialogueMode::select`],
//! [`DialogueMode::skip`]), runs the mode's and the bark manager's updates, and reads what a script, a player or a save
//! observes: the scripts run and their globals, the plot flags set, the journal, the game mode, who stands still, the events
//! told, the barks the host is asked to play, the save's list. None reads a mechanism's insides.

use super::ambient::{AmbientDialogs, BarkEvent, BarkSave};
use super::dialogue_mode::{DialogueHost, DialogueMode, Reply};
use super::file::{Check, ConversationFile, FileLine};
use super::walk::{Conversation, Talk};
use super::{Files, Scripts, scene_objects::ReleaseShown};
use crate::gui::{ConversationRequest, GameMode};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What a script saw as it ran.
#[derive(Clone, Debug, PartialEq)]
struct Ran {
    name: String,
    /// GetConversationEntryParameter and DialogIsAmbient.
    parameter: i32,
    ambient: bool,
    /// The game mode, and whether the conversation's owner counts as in conversation (`IsParticipant` 0x0068CC30).
    mode: GameMode,
    owner_in_conversation: bool,
    /// The lines seen once a game so far.
    seen: Vec<u32>,
}

/// The scripts and plots of these tests: every script runs and answers what `returns` says (none by default) but those in
/// `fails`, which cannot be run; a plot flag reads as set where `flags` holds it.
#[derive(Default)]
struct Book {
    owner: u32,
    ran: Vec<Ran>,
    /// Every call in order: `run <name>`, `get <plot> <flag>`, `set <plot> <flag> <value>`.
    calls: Vec<String>,
    fails: HashSet<&'static str>,
    returns: HashMap<&'static str, i32>,
    flags: HashSet<(&'static str, i32)>,
    /// The events delivered at once: the receiver, the event's number, its creator.
    told: Vec<(u32, i32, u32)>,
}

impl Scripts for Book {
    fn run(&mut self, world: &mut World, name: &str, _owner: u32) -> Result<Option<i32>, String> {
        self.calls.push(format!("run {name}"));
        self.ran.push(Ran {
            name: name.to_owned(),
            parameter: world.conversation_globals.parameter,
            ambient: world.conversation_globals.ambient,
            mode: world.game_mode_controller.mode(),
            owner_in_conversation: world.is_participant(self.owner),
            seen: world.lines_spoken.clone(),
        });
        if self.fails.contains(name) {
            return Err("no such script".into());
        }
        Ok(self.returns.get(name).copied())
    }

    fn plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, _: u32) -> bool {
        self.calls.push(format!("get {plot} {flag}"));
        self.flags.iter().any(|(p, f)| *p == plot && *f == flag)
    }

    fn set_plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, value: bool, _: u32) {
        self.calls.push(format!("set {plot} {flag} {value}"));
    }

    fn release_look_at(&mut self, world: &mut World, creature: u32) -> Option<ReleaseShown> {
        crate::scripting::commands::Functions::new(world).release_look_at(creature, None)
    }

    fn deliver_now(&mut self, _: &mut World, receiver: u32, event: crate::scripting::events::EventData) {
        self.told.push((receiver, event.kind, event.creator));
    }
}

impl Book {
    fn ran(&self, name: &str) -> Vec<&Ran> {
        self.ran.iter().filter(|r| r.name == name).collect()
    }
}

/// The install of these tests: the conversations by name; a string is empty where its strref is 0.
#[derive(Default)]
struct Library(HashMap<String, Arc<ConversationFile>>);

impl Files for Library {
    fn open(&self, name: &str) -> Option<Arc<ConversationFile>> {
        self.0.get(name).cloned()
    }

    fn text_empty(&self, strref: u32) -> bool {
        strref == 0
    }
}

/// An NPC line with text and children.
fn npc(text: u32, children: &[u32]) -> Option<FileLine> {
    Some(FileLine {
        text,
        children: children.to_vec(),
        ..FileLine::default()
    })
}

/// A reply with text (0 for none) and children.
fn reply(text: u32, children: &[u32]) -> Option<FileLine> {
    Some(FileLine {
        player: true,
        text,
        children: children.to_vec(),
        ..FileLine::default()
    })
}

fn script(name: &str) -> Check {
    Check {
        script: name.into(),
        ..Check::default()
    }
}

/// A conversation named "talk" of `lines`, opening at the first of `starts` that is available, its end action the script
/// "end".
fn file(lines: Vec<Option<FileLine>>, starts: &[u32]) -> ConversationFile {
    ConversationFile {
        name: "talk".into(),
        lines,
        starts: starts.to_vec(),
        end: script("end"),
        ..ConversationFile::default()
    }
}

/// A world with the hero (the party's leader and the controlled creature) at the origin and the conversation's owner a metre
/// away, active, in one area; the dialogue mode and the bark manager; the install holding the conversation.
struct Stage {
    world: World,
    book: Book,
    library: Library,
    mode: DialogueMode,
    barks: AmbientDialogs,
    area: u32,
    owner: u32,
    now: f32,
}

impl Stage {
    fn new(conversation: ConversationFile) -> Self {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let owner = world.add(ObjectType::Creature, "owner", "owner", area, Vec3::new(1.0, 0.0, 0.0));
        let mut library = Library::default();
        library.0.insert("talk".into(), Arc::new(conversation));
        Stage {
            world,
            book: Book {
                owner,
                ..Book::default()
            },
            library,
            mode: DialogueMode::default(),
            barks: AmbientDialogs::default(),
            area,
            owner,
            now: 0.0,
        }
    }

    fn creature(&mut self, tag: &str, at: Vec3) -> u32 {
        self.world.add(ObjectType::Creature, tag, tag, self.area, at)
    }

    /// BeginConversation's request for `owner`'s conversation `name`.
    fn ask_of(&mut self, owner: u32, name: &str) {
        self.world.ask_conversation(ConversationRequest {
            owner,
            other: OBJECT_INVALID,
            tag: String::new(),
            file: name.into(),
            forced: false,
        });
    }

    fn ask(&mut self) {
        let owner = self.owner;
        self.ask_of(owner, "talk");
    }

    /// `rule` run on the mode and the barks with this world.
    fn with<R>(&mut self, rule: impl FnOnce(&mut DialogueMode, &mut AmbientDialogs, &mut Talk<'_>) -> R) -> R {
        let mut talk = Talk {
            world: &mut self.world,
            scripts: &mut self.book,
            files: &self.library,
        };
        rule(&mut self.mode, &mut self.barks, &mut talk)
    }

    /// The controller's update at a frame's head (`GameModeController::Update` 0x00641F90): a request waiting taken, its
    /// conversation offered to the dialogue mode and the mode entered; a finished mode left, its conversation deleted.
    fn take(&mut self) {
        let mut host = DialogueHost {
            mode: &mut self.mode,
            barks: &mut self.barks,
            scripts: &mut self.book,
            files: &self.library,
            open_at: None,
        };
        self.world.update_game_mode(&mut host);
    }

    /// The host voices the line shown: a voice of `seconds` where there is one, which begins at once; the line's length its
    /// voice's, or 1.0 for a NoVOIngame line.
    fn voice(&mut self, seconds: Option<f32>) {
        if !self.mode.take_line_to_voice() {
            return;
        }
        let no_vo = self
            .mode
            .shown_line()
            .and_then(|l| self.mode.file()?.line(l))
            .is_some_and(|l| l.no_vo_in_game);
        let speaker = self.mode.speaker();
        let length = crate::game_modes::staging::line_length(seconds.unwrap_or(0.0), no_vo);
        let now = self.now;
        self.with(|mode, _, talk| mode.line_voiced(talk, speaker, seconds.is_some(), Some(length), false, 0.0));
        if let Some(seconds) = seconds {
            self.mode.voice_began(now, seconds);
        }
    }

    /// One frame of the dialogue mode, `dt` seconds on, then the next frame's head: the controller's update, which leaves
    /// the mode where this frame finished it.
    fn update(&mut self, dt: f32) {
        self.now += dt;
        let now = self.now;
        self.with(|mode, barks, talk| mode.update(talk, barks, dt, now, Default::default(), false));
        self.take();
    }

    fn select(&mut self, index: usize) -> bool {
        let waits = self.mode.continue_waits_for_click(false);
        self.mode.select(&self.library, waits, index).is_some()
    }

    fn skip(&mut self) {
        self.with(|mode, _, talk| mode.skip(talk, None));
    }

    /// One frame of the bark manager, `dt` seconds on, each bark's voice answered by `voice_done`.
    fn barks(&mut self, dt: f32, voice_done: &dyn Fn(u32) -> Option<bool>) {
        let mut talk = Talk {
            world: &mut self.world,
            scripts: &mut self.book,
            files: &self.library,
        };
        self.barks.update(&mut talk, dt, voice_done);
    }

    /// The lines the host was asked to play over their speakers, by text, and the barks ended, by owner, since the last call.
    fn bark_events(&mut self) -> (Vec<u32>, Vec<u32>) {
        let mut played = Vec::new();
        let mut ended = Vec::new();
        for e in self.barks.take_events() {
            match e {
                BarkEvent::Play(p) => played.push(p.text),
                BarkEvent::Ended { owner, .. } => ended.push(owner),
                BarkEvent::LineOver { .. } => {}
            }
        }
        (played, ended)
    }

    fn game_mode(&self) -> GameMode {
        self.world.game_mode_controller.mode()
    }

    /// The journal's newest conversation record: (speaker's name strref, text, the player's) per line.
    fn journal(&self) -> Vec<[u32; 3]> {
        self.world.journal.conversations.first().cloned().unwrap_or_default()
    }
}

/// Two lines with one worded reply between: line 0 (text 10) -> reply 1 (text 11) -> line 2 (text 12).
fn line_reply_line() -> ConversationFile {
    file(vec![npc(10, &[1]), reply(11, &[2]), npc(12, &[])], &[0])
}

// ---- 1. Asking and taking.

/// Property 1 (`CCObject::BeginConversation` 0x006976B0, `TakeRequest` 0x00640C60, `AcceptData` 0x0068FDA0): a request runs
/// no condition, action or event until the controller takes it; the take chooses the start line and enters mode 4.
#[test]
fn a_request_runs_nothing_until_the_controller_takes_it() {
    let mut first = npc(10, &[]);
    first.as_mut().unwrap().condition = script("cond");
    let mut s = Stage::new(file(vec![first], &[0]));
    s.book.returns.insert("cond", 1);
    s.ask();
    assert!(s.book.calls.is_empty(), "nothing runs as the request is filed");
    assert_eq!(s.game_mode(), GameMode::Explore);
    s.take();
    assert_eq!(s.book.calls, ["run cond"]);
    assert_eq!(s.game_mode(), GameMode::Dialog);
    assert_eq!(s.mode.shown_line(), Some(0));
}

/// Property 1 (0x0068FE22, 0x00640DDC): a start that finds no available line enters no mode, raises no event 60, and its
/// conversation is not deleted, so its end action does not run.
#[test]
fn a_start_that_finds_no_line_enters_no_mode_and_runs_no_end_action() {
    let mut first = npc(10, &[]);
    first.as_mut().unwrap().condition = script("cond");
    let mut s = Stage::new(file(vec![first], &[0]));
    s.book.returns.insert("cond", 0);
    s.ask();
    s.take();
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(!s.mode.is_playing());
    assert!(s.book.ran("end").is_empty(), "the refused conversation is not deleted");
    assert!(
        !s.world
            .take_raised_now()
            .iter()
            .any(|(_, e)| e.kind == crate::game_modes::game_mode_controller::GAMEMODE_CHANGE),
        "no event 60"
    );
}

/// Property 1 (`GameModeDialog` is not interruptible, slot 12): a request filed while a dialogue runs waits on the
/// controller's stack and is taken when that dialogue has ended.
#[test]
fn a_second_request_waits_for_the_dialogue_before_it() {
    let mut s = Stage::new(line_reply_line());
    s.ask();
    s.take();
    s.ask();
    s.take();
    assert_eq!(s.mode.shown_line(), Some(0), "the second waits");
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    s.voice(None);
    s.update(1.0);
    assert_eq!(s.mode.replies(), [Reply::Continue]);
    s.skip();
    s.update(0.0);
    assert_eq!(s.book.ran("end").len(), 1, "the first ended");
    s.take();
    assert!(s.mode.is_playing(), "the second is taken after it");
    assert_eq!(s.mode.shown_line(), Some(0));
}

// ---- 2. A line tested.

/// Property 2 (`IsLineAvailable` 0x007F0D30, `RunLineConditionScript` 0x007F0420, `FirstAvailable` 0x007F1100): lines are
/// tried in file order; each runs its condition script with its parameter and its own ambient byte, then has its plot flag
/// read whatever the script answered; the first available is taken, every line before it having been tested.
#[test]
fn lines_are_tried_in_order_each_script_then_plot() {
    let tested = |text, name: &str, plot: &str, parameter| {
        let mut l = npc(text, &[]);
        l.as_mut().unwrap().condition = Check {
            script: name.into(),
            plot: plot.into(),
            flag: 1,
            test: 1,
            parameter,
        };
        l
    };
    let lines = vec![tested(10, "no", "p", 7), tested(11, "yes", "q", 8), npc(12, &[])];
    let mut s = Stage::new(file(lines, &[0, 1, 2]));
    s.book.returns.insert("no", 0);
    s.book.returns.insert("yes", 1);
    s.ask();
    s.take();
    assert_eq!(s.book.calls[..4], ["run no", "get p 1", "run yes", "get q 1"]);
    assert_eq!((s.book.ran[0].parameter, s.book.ran[1].parameter), (7, 8));
    assert!(!s.book.ran[0].ambient);
    assert_eq!(
        s.mode.shown_line(),
        Some(2),
        "the first line whose script and plot both hold"
    );
}

/// Property 2 (0x007F0C80, 0x007F05B0): a once-a-game line is not offered again once its text was seen.
#[test]
fn a_once_a_game_line_is_not_offered_again() {
    let mut once = npc(10, &[]);
    once.as_mut().unwrap().visibility = 2;
    let mut s = Stage::new(file(vec![once, npc(11, &[])], &[0, 1]));
    s.world.lines_spoken.push(10);
    s.ask();
    s.take();
    assert_eq!(s.mode.shown_line(), Some(1));
}

// ---- 3. A line played.

/// Property 3 (`PlayLine` 0x007F1EF0, `RunAction` 0x007EEDC0): a line played is marked seen before its action; the action
/// sets the two globals, runs its script, then sets its plot flag to its value.
#[test]
fn a_played_line_is_marked_before_its_action_and_its_flag_is_set_after_its_script() {
    let mut first = npc(10, &[]);
    let l = first.as_mut().unwrap();
    l.visibility = 2;
    l.action = Check {
        script: "act".into(),
        plot: "p".into(),
        flag: 2,
        test: 1,
        parameter: 5,
    };
    let mut s = Stage::new(file(vec![first], &[0]));
    s.ask();
    s.take();
    let act = s.book.ran("act")[0].clone();
    assert_eq!((act.parameter, act.ambient), (5, false));
    assert_eq!(act.seen, [10], "marked before its action");
    let at = |c: &str| s.book.calls.iter().position(|x| x == c).unwrap();
    assert!(at("run act") < at("set p 2 true"));
}

/// Property 3 (`Advance` 0x007F1910, `TakeReply` 0x0068D8F0): a reply whose script cannot be run ends the conversation at
/// that reply, its flag set and its marks kept; the line below it is not shown.
#[test]
fn a_reply_whose_script_cannot_run_ends_the_conversation_there() {
    let mut conversation = line_reply_line();
    let r = conversation.lines[1].as_mut().unwrap();
    r.visibility = 2;
    r.action = Check {
        script: "missing".into(),
        plot: "r".into(),
        flag: 1,
        test: 1,
        parameter: 0,
    };
    let mut s = Stage::new(conversation);
    s.book.fails.insert("missing");
    s.ask();
    s.take();
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    assert!(!s.mode.is_playing());
    assert!(s.book.calls.contains(&"set r 1 true".to_owned()));
    assert!(s.world.lines_spoken.contains(&11));
    assert!(!s.journal().iter().any(|l| l[1] == 12), "line 2 never shown");
}

// ---- 4. Lines passed over.

/// Property 4 (`PlayLine` 0x007F1EF0, `OfferReplies` 0x007F1A40, `Start` 0x007F2210): a Skip line before the first shown
/// line is passed over while the request is taken, before the mode is entered: marked, its action run, never journalled,
/// the walk going on through its empty reply.
#[test]
fn a_line_passed_over_runs_its_action_before_the_mode_is_entered() {
    let mut skipped = npc(10, &[1]);
    let l = skipped.as_mut().unwrap();
    l.skip = true;
    l.action = script("passed");
    let mut s = Stage::new(file(vec![skipped, reply(0, &[2]), npc(12, &[])], &[0]));
    s.ask();
    s.take();
    assert_eq!(s.book.ran("passed")[0].mode, GameMode::Explore);
    assert_eq!(s.mode.shown_line(), Some(2));
    assert_eq!(
        s.journal().iter().map(|l| l[1]).collect::<Vec<_>>(),
        [12],
        "only the line shown"
    );
}

// ---- 5 and 6. Replies, their time and the continue.

/// Properties 5 and 6 (`ShowLine` 0x0068E250, `Update` 0x0068DDD0, `ShowResponses` 0x00690B70): the replies come at the
/// line's length less 0.3 seconds; those available with text, in file order, the first fast-path one at the top.
#[test]
fn the_replies_come_at_the_lines_time_fast_path_first() {
    let mut fast = reply(13, &[]);
    fast.as_mut().unwrap().fast_path = true;
    let mut hidden = reply(14, &[]);
    hidden.as_mut().unwrap().condition = script("no");
    let lines = vec![npc(10, &[1, 2, 3, 4]), reply(11, &[]), reply(0, &[]), fast, hidden];
    let mut s = Stage::new(file(lines, &[0]));
    s.book.returns.insert("no", 0);
    s.ask();
    s.take();
    s.voice(Some(1.0));
    s.update(0.5);
    assert!(!s.mode.offered(), "0.2 s left of 0.7");
    s.update(0.3);
    assert!(s.mode.offered());
    assert_eq!(s.mode.replies(), [Reply::Line(3), Reply::Line(1)]);
}

/// Properties 5 and 6 (`Update` 0x0068DDD0, `HandleMessage_SelectResponseMessage` 0x0068D050): a voiced line's lone
/// continue cannot be clicked; it is taken when the voice ends, and for 1.0 second after, a reply chosen is refused.
#[test]
fn a_voiced_lines_lone_continue_is_taken_when_its_voice_ends() {
    let lines = vec![npc(10, &[1]), reply(0, &[2]), npc(12, &[3]), reply(13, &[])];
    let mut s = Stage::new(file(lines, &[0]));
    s.ask();
    s.take();
    s.voice(Some(2.0));
    s.update(1.8);
    assert_eq!(s.mode.replies(), [Reply::Line(1)]);
    assert!(!s.select(0), "a continue under a voice is not clicked");
    s.update(0.1);
    assert_eq!(s.mode.shown_line(), Some(0), "the voice still sounds");
    s.update(0.2);
    s.update(0.0);
    assert_eq!(s.mode.shown_line(), Some(2), "taken once the voice ended");
    s.voice(None);
    s.update(0.0);
    assert!(s.mode.offered());
    assert!(!s.select(0), "the lockout after a continue taken by itself");
    s.update(1.0);
    assert!(s.select(0));
}

/// Properties 5 and 6 (`OfferReplies` 0x007F1A40, `AddResponse` 0x00690810): a NoVOIngame line with no reply offers one
/// continue, after 0.7 seconds, that waits for its click.
#[test]
fn a_no_voice_lines_continue_waits_for_its_click() {
    let mut quiet = npc(10, &[]);
    quiet.as_mut().unwrap().no_vo_in_game = true;
    let mut s = Stage::new(file(vec![quiet], &[0]));
    s.ask();
    s.take();
    s.voice(None);
    s.update(0.6);
    assert!(!s.mode.offered());
    s.update(0.2);
    assert_eq!(s.mode.replies(), [Reply::Continue]);
    assert!(s.mode.continue_waits_for_click(false));
    assert!(s.select(0));
    s.update(0.0);
    assert!(!s.mode.is_playing(), "the continue goes on to no line");
}

/// Property 6 (`HandleMessage_SkipDialogMessage` 0x0068DC10): a skip offers the replies at once and takes a continue.
#[test]
fn a_skip_offers_the_replies_at_once_and_takes_a_continue() {
    let lines = vec![npc(10, &[1]), reply(0, &[2]), npc(12, &[])];
    let mut s = Stage::new(file(lines, &[0]));
    s.ask();
    s.take();
    s.voice(Some(5.0));
    s.skip();
    s.update(0.0);
    assert_eq!(s.mode.shown_line(), Some(2));
}

// ---- 7. Speakers, listeners and switches.

/// Property 7 (`ApplyLineActiveSwitches` 0x007F0620, `LineSpeaker` 0x007F0210, `ResolveObjectTag` 0x007F2D80): a line's
/// phase-0 switches act first, inactive objects included, so the speaker they wake speaks; its phase-1 switches act as the
/// walk leaves it.
#[test]
fn a_lines_switches_act_before_its_speaker_is_found_and_as_the_walk_leaves_it() {
    let mut first = npc(10, &[1]);
    let l = first.as_mut().unwrap();
    l.speaker = "guard".into();
    l.switches = vec![("guard".into(), 1), ("guard".into(), 4)];
    let mut s = Stage::new(file(vec![first, reply(11, &[2]), npc(12, &[])], &[0]));
    let guard = s.creature("guard", Vec3::new(2.0, 0.0, 0.0));
    s.world.set_active(guard, false);
    s.ask();
    s.take();
    assert_eq!(s.mode.speaker(), Some(guard));
    assert!(s.world.get(guard).unwrap().is_active());
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    assert!(
        !s.world.get(guard).unwrap().is_active(),
        "deactivated as the walk left line 0"
    );
    assert_eq!(s.mode.speaker(), Some(s.owner), "an empty tag is the owner");
}

/// Property 7 (`LineListener` 0x007F02F0): a listener no tag finds is the conversation's other party.
#[test]
fn a_listener_no_tag_finds_is_the_other_party() {
    let mut first = npc(10, &[]);
    first.as_mut().unwrap().listener = "nobody".into();
    let s = Stage::new(file(vec![first], &[0]));
    let conversation = Conversation::open(Arc::clone(&s.library.0["talk"]), s.owner, 77);
    assert_eq!(conversation.listener_of(&s.world, 0), 77);
}

// ---- 8. The dialogue holds its participants.

/// Property 8 (`IsParticipant` 0x0068CC30, `ShowLine` 0x0068E250): the owner, the party's leader and the speaker stand still,
/// and the module is told event 86 for a no-cut line's creature speaker.
#[test]
fn a_dialogues_participants_stand_still_and_the_module_hears_of_its_speaker() {
    let mut s = Stage::new(line_reply_line());
    s.ask();
    s.take();
    let hero = s.world.hero();
    assert!(s.world.is_frozen(s.owner) && s.world.is_frozen(hero));
    let module = s.world.module();
    assert!(s.book.told.contains(&(module, 86, s.owner)));
}

/// Property 8 (`ShowLine` 0x0068E3F1 to 0x0068E43F, `RemoveMarkedParticipants` 0x007F12E0): a line with no cut lets go the
/// actors the last line's cut bound and did not bind again; they stand still no more.
#[test]
fn a_line_without_a_cut_lets_go_the_last_cuts_actors() {
    let mut s = Stage::new(line_reply_line());
    let actor = s.creature("actor", Vec3::new(3.0, 0.0, 0.0));
    s.ask();
    s.take();
    let list = s.mode.conversation_mut().unwrap().participants_mut();
    super::participants::bind_object(&mut s.world, &mut s.book, Some(list), actor);
    s.mode.conversation_mut().unwrap().participants_mut().mark(actor);
    assert!(s.world.is_frozen(actor));
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    assert_eq!(s.mode.shown_line(), Some(2));
    assert!(!s.world.is_frozen(actor));
    assert!(!s.mode.conversation().unwrap().participants().ids().contains(&actor));
}

// ---- 9. The end.

/// Property 9 (`Leave` 0x006910D0, `~Conversation` 0x007F0F50): the end action runs once, inside the mode's leave (mode 4
/// still current), its participants no longer in conversation, DialogIsAmbient false; the mode is left and event 60 raised.
/// The journal has one record: a line per line shown and the reply's text.
#[test]
fn the_end_action_runs_once_inside_the_modes_leave() {
    let mut s = Stage::new(line_reply_line());
    s.ask();
    s.take();
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    s.voice(None);
    s.update(1.0);
    s.skip();
    s.update(0.0);
    let end = s.book.ran("end");
    assert_eq!(end.len(), 1);
    assert_eq!(
        (end[0].mode, end[0].owner_in_conversation, end[0].ambient),
        (GameMode::Dialog, false, false)
    );
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(s.world.take_raised_now().iter().any(|(_, e)| e.kind == 60));
    assert_eq!(
        s.journal().iter().map(|l| (l[1], l[2])).collect::<Vec<_>>(),
        [(10, 0), (11, 1), (12, 0)]
    );
    assert!(!s.world.is_frozen(s.owner));
}

// ---- 10. Barks.

/// An ambient line 0 (text 10) -> reply 1 -> ambient line 2 (text 12).
fn bark_lines() -> ConversationFile {
    let ambient = |text, children: &[u32]| {
        let mut l = npc(text, children);
        l.as_mut().unwrap().ambient = true;
        l
    };
    file(vec![ambient(10, &[1]), reply(0, &[2]), ambient(12, &[])], &[0])
}

/// Property 10 (`AcceptData` 0x0068FDA0, `StartAmbient` 0x006FF9E0, `PlayLine` 0x006FE4A0): an ambient start line refuses the
/// mode and plays as a bark over its speaker.
#[test]
fn an_ambient_start_plays_as_a_bark() {
    let mut s = Stage::new(bark_lines());
    s.ask();
    s.take();
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(!s.mode.is_playing());
    assert!(s.barks.entry(s.owner).is_some());
    assert_eq!(s.bark_events().0, [10]);
    assert!(!s.world.is_frozen(s.owner), "a bark holds no one");
}

/// Property 10 (`PlayLine` 0x007F1EF0, `EndConversation` 0x0068F640): a dialogue that reaches an ambient line becomes a bark
/// there, the mode finished without the end action.
#[test]
fn a_dialogue_reaching_an_ambient_line_becomes_a_bark_without_its_end_action() {
    let mut lines = line_reply_line();
    lines.lines[2].as_mut().unwrap().ambient = true;
    let mut s = Stage::new(lines);
    s.ask();
    s.take();
    s.voice(None);
    s.update(1.0);
    assert!(s.select(0));
    s.update(0.0);
    assert_eq!(s.game_mode(), GameMode::Explore);
    assert!(s.book.ran("end").is_empty());
    assert!(s.barks.entry(s.owner).is_some());
    assert_eq!(s.bark_events().0, [12]);
    assert!(!s.world.is_frozen(s.owner));
}

/// Property 10 (`Arm` 0x006FF190): a bark's line is not shown where its speaker is beyond 35.0 of the controlled creature;
/// the bark stands all the same.
#[test]
fn a_bark_line_far_from_the_controlled_creature_is_not_shown() {
    let mut s = Stage::new(bark_lines());
    let far = s.creature("far", Vec3::new(100.0, 0.0, 0.0));
    s.ask_of(far, "talk");
    s.take();
    assert!(s.barks.entry(far).is_some());
    assert!(s.bark_events().0.is_empty());
}

/// Property 10 (`PlayLine` 0x006FE4A0, `Update` 0x006FF570): a bark's line lasts 7.0 seconds without a voice, or 2.0 and then
/// its voice; the walk then takes the first reply by itself and plays its NPC child; at a line with nothing below, the bark
/// ends and its end action runs, DialogIsAmbient true.
#[test]
fn a_bark_lasts_its_time_then_walks_on_by_itself_and_ends() {
    let mut s = Stage::new(bark_lines());
    s.ask();
    s.take();
    s.bark_events();
    s.barks(6.9, &|_| None);
    assert!(s.bark_events().0.is_empty(), "7 seconds without a voice");
    s.barks(0.2, &|_| None);
    assert_eq!(s.bark_events().0, [12]);
    s.barks.voice_started(s.owner);
    s.barks(2.1, &|_| Some(false));
    assert!(s.bark_events().1.is_empty(), "the voice still sounds");
    s.barks(0.0, &|_| Some(true));
    assert_eq!(s.bark_events().1, [s.owner], "nothing below: the bark ends");
    let end = s.book.ran("end");
    assert_eq!(end.len(), 1);
    assert!(end[0].ambient);
}

/// Property 10 (`Arm` 0x006FF190): a newer bark whose speaker an older bark involves ends the older one, its end action run.
#[test]
fn a_newer_bark_of_the_same_speaker_ends_the_older() {
    let mut lines = bark_lines();
    lines.lines[0].as_mut().unwrap().speaker = "crier".into();
    let mut s = Stage::new(lines);
    let crier = s.creature("crier", Vec3::new(2.0, 0.0, 0.0));
    let second = s.creature("second", Vec3::new(3.0, 0.0, 0.0));
    s.ask();
    s.take();
    s.world.now += 1.0;
    s.ask_of(second, "talk");
    s.take();
    assert!(s.barks.entry(s.owner).is_none());
    assert!(s.barks.entry(second).is_some());
    assert_eq!(s.book.ran("end").len(), 1);
    let _ = crier;
}

/// Property 10 (`Update` 0x006FF570, its gate): barks stand still in any mode but explore and combat, their timers zeroed
/// once, and go on when the game is back.
#[test]
fn barks_stand_still_outside_explore_and_combat() {
    let mut s = Stage::new(bark_lines());
    s.ask();
    s.take();
    s.bark_events();
    s.world.game_mode_controller.set_mode_for_test(GameMode::Gui);
    s.barks(10.0, &|_| None);
    assert!(s.bark_events().0.is_empty());
    s.world.game_mode_controller.set_mode_for_test(GameMode::Explore);
    s.barks(0.0, &|_| None);
    assert_eq!(s.bark_events().0, [12], "the zeroed timer runs out at once");
}

// ---- 11. Saves.

/// Property 11 (`WriteToSave` 0x006FE900, `ReadFromSave` 0x006FED90, `Update` 0x006FF570): a bark is saved as owner,
/// speaker, conversation name and current line's text strref, and after a load starts again at the line with that text.
#[test]
fn a_saved_bark_starts_again_at_the_line_of_its_text() {
    let mut s = Stage::new(bark_lines());
    s.ask();
    s.take();
    s.barks(7.1, &|_| None);
    let saved = s.barks.write_to_save();
    assert_eq!(
        saved,
        [BarkSave {
            owner: s.owner,
            speaker: s.owner,
            conversation: "talk".into(),
            line_text: 12,
        }]
    );
    s.barks = AmbientDialogs::default();
    s.barks.read_from_save(&saved);
    s.bark_events();
    s.barks(0.0, &|_| None);
    assert_eq!(s.bark_events().0, [12]);
}

/// Property 11 (the mode's disables-saving byte, constructor 0x00690E70): a dialogue is not saved: saving is off in mode 4.
#[test]
fn saving_is_off_while_a_dialogue_runs() {
    let mut s = Stage::new(line_reply_line());
    s.ask();
    s.take();
    assert!(!s.world.interface.saving_flag);
}
