//! The conversation's requirements (the conversation as the exe has it, GOG 1.05), each the description of the one test
//! that checks it, a file a mechanism under `contract_tests/`. A test files a request as BeginConversation does
//! (`World::ask_conversation`), takes it as the game mode controller's update does (`World::update_game_mode` with
//! [`DialogueHost`]: `AcceptData` inside the take, the start line in the enter, the deletion in the leave), voices a
//! line as the host does ([`DialogueMode::line_voiced`]), sends the two messages ([`DialogueMode::select`],
//! [`DialogueMode::skip`]), runs the mode's and the bark manager's updates, or calls the conversation's own rule a
//! script command or the cutscene calls, and reads what a script, the player, the host or a save is given: the scripts
//! run and their globals, the plot flags set, the journal, the game mode, who stands still, the events told, the lines
//! and replies shown, the barks the host is asked to play, the save's list.
//!
//! Each requirement is in the crate's form ([contract tests](crate#contract-tests)). The components are the exe's: the
//! conversation (`Conversation`), the dialogue mode (`GameModeDialog`), the bark manager (`CAmbientDialogManager`) and
//! the script commands.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. A load's barks under way: `AmbientDialogs::read_from_save` lets the running barks go with the world they ran in,
//!    their end actions not run; the exe's load runs `Clear` (`ResetWorldForLoad` 0x006C5E40), so each end action runs
//!    on the world being replaced. They differ where an end action's effect outlives the load (a plot flag in the
//!    module, a global); settled by the case played in the running game.
//! 2. A bark's resources: the exe arms a line and plays it once its face and sound resources have loaded (+0x2C,
//!    `Update` 0x006FF570); Paragon reads them at once and plays an armed line inside the request (`request_line`).
//!    They differ by the frames a load takes; no requirement states the frame a bark's line appears on.
//! 3. The frame between a bark voice's end and its next line is the host's (`voice_done`): the requirement says `until`
//!    its voice ends, not a number of updates.
//! 4. A line Paragon draws itself (a bark's floating text, the stand-ins without the interface): `text::plain_line`
//!    drops the markup the movie's htmlText styles, marked inferred in the code; the requirements state the tags'
//!    replacement (ReplaceDesignerTags 0x0051F110) and the names (0x0051D620), and what the movie shows of the markup
//!    is the interface's.
//! 5. The release's placement through SetPosition (ReleaseLookAt 0x007F2948): whether the safe spot's own z or
//!    SetPosition's ground snap gives the pool member's z; the requirement's row puts the spot on the host's ground,
//!    where both give one answer. Settled by the decompile of `CCCreature::SetPosition` for its snap argument.
//! 6. The bound object's animation (`AnimBase::StopAll` 0x00A5C900, the placeable's `RemoveAllAnimationTrees`
//!    0x0054D4A0), the hard stop, the look-at reset and the sounds at the bind (BindLookAt 0x007F2460) are the app's
//!    (participants.rs `bind_effects`); no core requirement states them until they are core's.

use super::ambient::{AmbientDialogs, BarkEvent, BarkSave};
use super::dialogue_mode::{DialogueHost, DialogueMode, Reply};
use super::file::{Check, ConversationFile, FileLine};
use super::walk::{Conversation, StartAt, Talk};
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

/// The scripts and plots of these tests: every script runs and answers what `returns` says (none by default) but those
/// in `fails`, which cannot be run; a plot flag reads as set where `flags` holds it.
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
            parameter: world.conversation_state().globals.parameter,
            ambient: world.conversation_state().globals.ambient,
            mode: world.game_mode_controller().mode(),
            owner_in_conversation: world.is_participant(self.owner),
            seen: world.conversation_state().lines_spoken.clone(),
        });
        if self.fails.contains(name) {
            return Err("no such script".into());
        }
        if name == "move_hero_away" {
            let hero = world.hero();
            world.place_mut(hero).unwrap().position = Vec3::new(100.0, 0.0, 0.0);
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
        let_go_of(world, creature)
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

/// `ReleaseLookAt` (0x007F2800) of `o` by core's rule over the world alone, no tables and no scripts.
fn let_go_of(world: &mut World, o: u32) -> Option<ReleaseShown> {
    super::scene_objects::release_look_at(&mut crate::scripting::delivery::functions(world).game, o, None)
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
fn npc(text: u32, children: &[u32]) -> FileLine {
    FileLine {
        text,
        children: children.to_vec(),
        ..FileLine::default()
    }
}

/// A reply with text (0 for none) and children.
fn reply(text: u32, children: &[u32]) -> FileLine {
    FileLine {
        player: true,
        text,
        children: children.to_vec(),
        ..FileLine::default()
    }
}

fn script(name: &str) -> Check {
    Check {
        script: name.into(),
        ..Check::default()
    }
}

/// A conversation named "talk" of `lines`, opening at the first of `starts` that is available, its end action the
/// script "end".
fn file(lines: Vec<Option<FileLine>>, starts: &[u32]) -> ConversationFile {
    ConversationFile {
        name: "talk".into(),
        lines,
        starts: starts.to_vec(),
        end: script("end"),
        ..ConversationFile::default()
    }
}

enum Answer {
    Reply(u32),
    Continue,
    ByItself,
}

/// A fresh dialogue or bark walking on from line 0.
fn walk_on(
    world: &mut World,
    scripts: &mut dyn Scripts,
    owner: u32,
    lines: &[Option<FileLine>],
    answer: Answer,
) -> (Option<u32>, super::line_rules::Spoken) {
    let mut conversation = Conversation::open(Arc::new(file(lines.to_vec(), &[])), owner, OBJECT_INVALID);
    let mut talk = Talk {
        world,
        scripts,
        files: &Library::default(),
    };
    conversation.start(&mut talk, &mut AmbientDialogs::default(), StartAt::Line(0));
    let reply = match answer {
        Answer::Reply(i) => Some(i),
        Answer::Continue => None,
        Answer::ByItself => {
            conversation.become_bark(&mut talk);
            None
        }
    };
    let next = conversation.advance(&mut talk, reply);
    (next, std::mem::take(conversation.spoken_mut()))
}

fn saved_start(lines: Vec<Option<FileLine>>, text: u32) -> Option<u32> {
    let mut stage = Stage::new(file(lines, &[]));
    let mut conversation = Conversation::open(stage.library.open("talk").unwrap(), stage.owner, OBJECT_INVALID);
    stage.with(|_, barks, talk| {
        conversation.start(talk, barks, StartAt::Text(text));
    });
    conversation.start_line()
}

/// A world with the hero (the party's leader and the controlled creature) at the origin and the conversation's owner a
/// metre away, active, in one area; the dialogue mode and the bark manager; the install holding the conversation.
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
        world.put_in_area(hero, area);
        let owner = world.add(ObjectType::Creature, "owner", "owner", area, Vec3::new(1.0, 0.0, 0.0));
        let mut library = Library::default();
        library.0.insert("talk".into(), Arc::new(conversation));
        Self {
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

    /// The owner's request filed and taken.
    fn begin(&mut self) {
        self.ask();
        self.take();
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

    /// The controller's update at a frame's head (`GameModeController::Update` 0x00641F90): a request waiting taken,
    /// its conversation offered to the dialogue mode and the mode entered; a finished mode left, its conversation
    /// deleted.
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

    /// The host voices the line shown: a voice of `seconds` where there is one, which begins at once; the line's length
    /// its voice's, or 1.0 for a NoVOIngame line.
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
        self.with(|mode, barks, talk| {
            mode.line_voiced_with_barks(talk, barks, (speaker, seconds.is_some(), Some(length), false), 0.0);
        });
        if let Some(seconds) = seconds {
            self.mode.voice_began(now, seconds);
        }
    }

    /// One frame of the dialogue mode, `dt` seconds on, then the next frame's head: the controller's update, which
    /// leaves the mode where this frame finished it.
    fn update(&mut self, dt: f32) {
        self.now += dt;
        let now = self.now;
        self.with(|mode, barks, talk| mode.update(talk, barks, dt, now, Default::default(), false));
        self.take();
    }

    fn select(&mut self, index: usize) -> bool {
        self.mode
            .select(&self.library, self.world.mode_states().dialog.finished, false, index)
            .is_ok()
    }

    fn skip(&mut self) {
        self.with(|mode, barks, talk| mode.skip(talk, barks, None));
    }

    /// The line shown voiced with none and its second gone, then reply `index` taken (it must be offered) and the next
    /// frame's head.
    fn answer(&mut self, index: usize) {
        self.voice(None);
        self.update(1.0);
        assert!(self.select(index));
        self.update(0.0);
    }

    /// The line shown voiced with none and its second gone, then its continue skipped and the next frame's head.
    fn skip_line(&mut self) {
        self.voice(None);
        self.update(1.0);
        self.skip();
        self.update(0.0);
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

    /// The lines the host was asked to play over their speakers, by text, and the barks ended, by owner, since the last
    /// call.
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
        self.world.game_mode_controller().mode()
    }

    /// The journal's newest conversation record: (speaker's name strref, text, the player's) per line.
    fn journal(&self) -> Vec<[u32; 3]> {
        self.world
            .plots()
            .journal
            .conversations
            .first()
            .cloned()
            .unwrap_or_default()
    }
}

/// Two lines with one worded reply between: line 0 (text 10) -> reply 1 (text 11) -> line 2 (text 12).
fn line_reply_line() -> ConversationFile {
    file(
        vec![Some(npc(10, &[1])), Some(reply(11, &[2])), Some(npc(12, &[]))],
        &[0],
    )
}

/// `l` with its ambient byte set.
fn ambient(mut l: Option<FileLine>) -> Option<FileLine> {
    l.as_mut().unwrap().ambient = true;
    l
}

/// An ambient line 0 (text 10) -> reply 1 -> ambient line 2 (text 12).
fn bark_lines() -> ConversationFile {
    file(
        vec![
            ambient(Some(npc(10, &[1]))),
            Some(reply(0, &[2])),
            ambient(Some(npc(12, &[]))),
        ],
        &[0],
    )
}

/// A world with an area, the conversation's owner and the creatures tagged `a` (inactive) and `b` (active), for a
/// line's switches: (world, area, owner, a, b).
fn switch_world() -> (World, u32, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::new(1.0, 0.0, 0.0));
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(2.0, 0.0, 0.0));
    world.activity_mut(a).unwrap().active = false;
    (world, area, owner, a, b)
}

mod asking;
mod availability;
mod barks;
mod journal;
mod participants;
mod replies;
mod speakers;
mod walk;

/// A creature let go of a scene has its movement controller stopped hard (`Conversation::ReleaseObjectFromScene`
/// 0x007F2800: `MovementController::HardStop` 0x00A63AF0 after the controller is turned on again), told to the host.
#[test]
fn a_release_stops_the_creatures_movement_controller_hard() {
    use crate::world::state::movement_controller::HardStopped;
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    world.take_told::<HardStopped>();
    let_go_of(&mut world, c);
    assert_eq!(world.told::<HardStopped>(), [HardStopped { creature: c }]);
}
