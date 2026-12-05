//! The game modes' requirements (the game mode controller and the modes as the exe has them, GOG 1.05), each the
//! description of the one test that checks it, a file a mechanism under `contract_tests/`. A test files a request as
//! `SetGameMode` does (a script command, a message, the engine), reports a fact a mode's finished answer reads (a
//! movie stopped, a panel closed, a cut's player done), runs the controller's update (`World::tick`, or
//! `World::update_game_mode` with a [`FrameHost`] that records the frame), sends a screen its message, or calls a
//! mode's own rule the host calls, and reads what a script, the player, the interface or a save is given: the mode
//! GetGameMode answers, the events the module hears, the pause, the saving flag, the screens' state and what the host
//! is told to show.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table, its rows' fields named. Timings over updates are asserted with [`crate::test_support::trace`].
//!
//! # Components
//!
//! A sentence's subject is one of these, each the exe's class that holds the rule:
//! - the game mode controller (`GameModeController`): requests, the take, the switch, the frame's order;
//! - a mode: the explore mode (`GameModeExplore`, whose enter the combat mode's runs), the dialogue mode
//!   (`GameModeDialog`), the cutscene mode (`GameModeCutscene`), the loading mode (`GameModeLoading`), the movie mode
//!   (`GameModeMovie`), the GUI mode (`GameModeGUI`), the character creation mode (`GameModeCharGen`), the party picker
//!   (`GameModePartyPicker`), the front end (`GameModePregame`), and any mode's base (`GameMode`);
//! - a screen: the character creation screen (`GUICharGen`), the level-up screen (`GUILevelUp`), the paperdoll
//!   (`GUIPaperdoll`), the death screen (`GUIDeath`), the popup layer (`GUIPopupLayer`), and the GUI system
//!   (`DragonAgeGUISystem`);
//! - the player (`CCPlayer`), the save proxy (`SaveLoadProxy`), the script commands.
//!
//! This file is the area's one set of fixtures: every test builds its world through [`world`] (or [`enter`] from it)
//! and runs the controller's update through [`update`]; a file keeps only the named situations its own cases use.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled. Items 1 to 6 are the game modes page's part 7.
//!
//! 1. Settled (faa33ac8, 88094ee7): the app's bridge that switched in the caller's stack is gone; every switch is
//!    the controller's update's (0x00641F9A), and the host's sites file a request or report a fact. The number is
//!    kept so the later items keep theirs.
//! 2. Settled: a conversation's `Playing::close` marks the mode finished (`GameModeDialog::MarkFinished` 0x0068D810)
//!    and the next update's switch leaves it; nothing switches inside the call.
//! 3. The world's gate (slot +0x48, asked once at 0x00641FA8) is asked in several places (`runs_world` in the AI
//!    slice, the world's update, the app's rooms); the requirements ask it through the objects' and the client pass's
//!    holds.
//! 4. The frame's order is the app's schedule (`frame.rs`'s sets and the `.after`/`.before` constraints); the mode's
//!    common tail (`GameMode::Update` 0x00694640) is a `replaced` ledger row. Whether the camera, the level of detail,
//!    the ambient dialog and the area's update keep the tail's order is no core requirement.
//! 5. `base_pending`, `dialog_left` and `dialog_leaving` are Paragon's own guards with no exe counterpart; no
//!    requirement reads them.
//! 6. The pause over a full-screen panel is the host's (`ui/gui/scene_host.rs`), the GUI mode keeping only whether the
//!    game was paused at its enter; `a_panel_unpauses_on_leaving_only_if_the_game_was_not_paused_before` puts the
//!    host's pause in its rows.
//! 7. Character creation's Save message with no save-game object on the client: the exe skips the folder's making and
//!    reads the folder's name through the null pointer (0x0073723A, 0x00737305);
//!    `handle_message_char_gen_save_info_message` is always given a folder. The client always has its save-game
//!    object, so no requirement states the case.
//! 8. Character creation's reset or an import leaving no hero creature: the handlers read the hero's id through the
//!    pointer before their null tests (0x007384AE, 0x0073860B, 0x00738763); Paragon carries the world's hero id. No
//!    install lacks the default player's template, so no requirement states the case.
//! 9. An import's online telemetry ('GAME' 'PIMP' with the hero's name, 0x0073880E) and the hero's model allowed to be
//!    built in mode 0xB (hero +0x7B4, 0x00738836) have no counterpart; neither is a state a script, a player or a save
//!    reads.
//! 10. A made character (`Chargen`, the app's new game made without the screen, `PARAGON_NEW_GAME`): the order it sends
//!     its choices in and its exit point (1 where nothing was spent, else 2) are DAOLib's reading of the movie
//!     (dev/CHARGEN.md, CharGenEnd's int 1), not an exe function's; the tests `open_10_*` state Paragon's side until the
//!     movie's script (CharGen.as's CompleteChargen) is read against them.
//! 11. A fifth pick at the party picker's opening: `BuildEntries` (0x0076C5CE) counts an ACTIVE or locked entry past the
//!     four slots (+0xA2) without a slot, so its entry stays chosen and the count above four; `picker_start` gives it
//!     no choice. No requirement states a pool with more than four to choose until the case is played in the running
//!     game.
//! 12. The mouse-over tint the party picker redraws after a click (`RedrawMouseOverTint` 0x007658E0 at 0x00768B57,
//!     0x00768B6D) is the host's stage's; it differs only for an unavailable entry's tint, which the host's stage does
//!     not draw.

use crate::game::party::membership::{ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE};
use crate::game_modes::chargen::gui_char_gen_base::{CharGenEnd, CharGenEndStep, handle_message_char_gen_end_message};
use crate::game_modes::chargen::gui_paperdoll::{CharData, CharFields, handle_message_load_seeded_characters};
use crate::game_modes::game_mode_controller::GAMEMODE_CHANGE;
use crate::game_modes::screens::PICKER_FREE;
use crate::gui::ConversationRequest;
use crate::gui::GameMode;
use crate::math::Vec3;
use crate::math::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE};
use crate::scripting::events::EventData;
use crate::scripting::events::Scripts;
use crate::scripting::machine::Script;
use crate::test_support::trace::Trace;
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::tests_support::ask_conversation;
use std::sync::Arc;

pub(super) use crate::game_modes::game_mode_controller::{FrameHost, NoHost};

/// A new game's world: the module and the hero, Explore current, the events its making queued taken off.
pub(super) fn world() -> World {
    let mut w = World::default();
    due_events(&mut w);
    w
}

/// The controller's update of a frame whose host clock reads `now` seconds (`GameModeController::Update`
/// 0x00641F90 inside `CClientExoApp::FrameUpdate` 0x005D7560).
pub(super) fn update(w: &mut World, now: f64) {
    w.tick(now);
}

/// `entered` made current as the game enters it, by its request and the controller's update: a conversation asked
/// for (accepted), a cut loaded, a movie played, a full-screen panel opened, a saved game's load; any other mode by a
/// forced request.
pub(super) fn enter(w: &mut World, entered: GameMode) {
    match entered {
        GameMode::Dialog => ask_conversation(w),
        GameMode::Cutscene => w.load_cutscene("cut".to_owned(), Vec::new()),
        GameMode::Movie => w.play_movie(),
        GameMode::Gui => w.ask_gui_mode(),
        GameMode::Loading => w.ask_game_load(),
        other => w.set_game_mode(other, true),
    }
    w.update_game_mode(&mut NoHost);
    assert_eq!(mode(w), entered, "fixture: {entered:?} entered");
}

/// The modes of the requests waiting on the controller's queue, oldest first.
pub(super) fn waiting(w: &World) -> Vec<GameMode> {
    w.game_mode_controller.requests().iter().map(|r| r.mode).collect()
}

/// The mode GetGameMode's controller holds as current.
pub(super) fn mode(w: &World) -> GameMode {
    w.game_mode_controller.mode()
}

/// The events due, each as its kind and ints, taken off the queue.
pub(super) fn due_events(w: &mut World) -> Vec<(i32, Vec<i32>)> {
    let mut due = Vec::new();
    while let Some((_, q)) = w.next_given_to() {
        due.push((q.event.kind, q.event.data.ints().to_vec()));
    }
    due
}

/// The mode-change events among `events`, each as (mode entered, mode left).
pub(super) fn mode_changes(events: &[(i32, Vec<i32>)]) -> Vec<(i32, i32)> {
    events
        .iter()
        .filter(|(kind, _)| *kind == GAMEMODE_CHANGE)
        .map(|(_, ints)| (ints[0], ints[1]))
        .collect()
}

/// The modes the controller's switches entered since the last ask, in order: each switch tells the module with event 60
/// (0x00641F72), and is the transition the host publishes as the game mode's state
/// ([`crate::game_modes::game_mode_controller::publish_switch`]), which the host's rig, idle cursor and area slots follow.
/// The due events are taken off the queue.
fn modes_switched_to(w: &mut World) -> Vec<GameMode> {
    mode_changes(&due_events(w))
        .into_iter()
        .map(|(entered, _)| GameMode::try_from(entered).expect("event 60's mode entered is a mode"))
        .collect()
}

/// Whether a switch since the last ask cleared the camera rig's behaviours (`SwitchMode` 0x00641D30: `ClearBehaviours`
/// 0x006C4410 at 0x00641E7E): a switch into a mode ([`GameMode::has_enter`]), as the host clears its rig on the switch
/// published. The answer taken.
pub(super) fn rig_cleared(w: &mut World) -> bool {
    modes_switched_to(w).into_iter().any(GameMode::has_enter)
}

/// How many modes have been entered since the last ask, each enter seeding the mode's idle cursor (`GameMode::Enter`
/// 0x00694AE0: 0x00694BD6 to 0x00694C08), as the host seeds its cursor on each switch into a mode published
/// ([`GameMode::has_enter`]). The count taken.
pub(super) fn modes_entered(w: &mut World) -> u32 {
    let entered = modes_switched_to(w).into_iter().filter(|m| m.has_enter()).count();
    u32::try_from(entered).expect("a test's few switches")
}

/// Whether a mode entered since the last ask let the party's area slots go (`CCParty::RemoveMembersAreaEntries`
/// 0x006300B0), as the host lets them go on the switch published ([`GameMode::releases_party_area_slots`]). The answer
/// taken.
pub(super) fn area_slots_released(w: &mut World) -> bool {
    modes_switched_to(w)
        .into_iter()
        .any(GameMode::releases_party_area_slots)
}

/// No script by any name: a drain over it runs none and still takes each due event off the queue.
pub(super) struct NoScripts;

impl Scripts for NoScripts {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        None
    }
}

/// A world in the loading mode, its load of `kind` begun by the request that carries it (the kinds 4, 5 and 6 set by a
/// transition's routine after its own kind began the state).
pub(super) fn loading(kind: i32) -> World {
    let mut w = world();
    w.begin_loading(kind);
    assert_eq!(mode(&w), GameMode::Loading, "fixture: the loading mode");
    w
}

/// What a step of a switch shows: the mode current, and each event 60 given (mode entered, mode left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shown {
    Mode(GameMode),
    Changed(i32, i32),
}

fn shown(w: &mut World) -> Vec<Shown> {
    let mut out = vec![Shown::Mode(mode(w))];
    out.extend(
        mode_changes(&due_events(w))
            .into_iter()
            .map(|(a, b)| Shown::Changed(a, b)),
    );
    out
}

/// A timeline of `updates` controller updates after `call`, one host second apart.
pub(super) fn timeline(w: &mut World, call: impl FnOnce(&mut World), updates: usize) -> Trace<Shown> {
    let mut now = w.clock().now;
    Trace::run(w, shown, call, updates, move |w| {
        now += 1.0;
        update(w, now);
    })
}

/// A world in `start`, as the game enters it ([`enter`]); Explore is the new game's own.
pub(super) fn world_in(start: GameMode) -> World {
    let mut w = world();
    if start != GameMode::Explore {
        enter(&mut w, start);
    }
    due_events(&mut w);
    w
}

/// A host whose dialogue mode's leave runs `during` where it deletes the conversation (`GameModeDialog::Leave`
/// 0x006910D0), whose cut's end script loads `end_loads`, and that records those calls with the mode current at each.
#[derive(Default)]
pub(super) struct Recorder {
    pub(super) during: Option<fn(&mut World)>,
    pub(super) end_loads: Option<&'static str>,
    pub(super) calls: Vec<(&'static str, GameMode)>,
}

impl FrameHost for Recorder {
    fn accept_conversation(&mut self, w: &mut World, _: ConversationRequest) -> bool {
        self.calls.push(("accept", mode(w)));
        true
    }
    fn enter_dialogue(&mut self, w: &mut World) {
        self.calls.push(("start line", mode(w)));
    }
    fn delete_conversation(&mut self, w: &mut World) {
        self.calls.push(("delete conversation", mode(w)));
        if let Some(during) = self.during.take() {
            during(w);
        }
    }
    fn end_cutscene(&mut self, w: &mut World) {
        self.calls.push(("end cutscene", mode(w)));
        if let Some(cut) = self.end_loads.take() {
            w.load_cutscene(cut.to_owned(), Vec::new());
        }
    }
}

/// A conversation that ends: its mode marked finished and left by the controller's update with `host`.
pub(super) fn end_conversation(w: &mut World, host: &mut Recorder) {
    assert!(w.mark_dialogue_finished(), "fixture: a conversation runs");
    w.update_game_mode(host);
}

// The shared rows' words.

/// A yes or no a case expects, or an answer of the exe's in a row, named so a row reads without its table's comment.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Is {
    Yes,
    No,
}

impl Is {
    fn of(answer: bool) -> Self {
        if answer { Is::Yes } else { Is::No }
    }

    fn yes(self) -> bool {
        self == Is::Yes
    }
}

/// Whether the screen has its paperdoll (`GUICharGen` +0x110), as a handler is told.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doll {
    With,
    Without,
}

impl Doll {
    fn is_there(self) -> bool {
        self == Doll::With
    }
}

// Character creation's.

/// script.ldf's `EVENT_TYPE_ENTER`, which a hero's entry queues to the module (`RaiseEntryEvents` 0x0069DA70).
const ENTER: i32 = 8;

/// A new game whose hero stands at an appearance row, filed as a party member, its sound set not its default.
fn hero_at_row(row: i32) -> (World, u32) {
    let mut w = world();
    let hero = w.create_hero();
    let m = w.model_state_mut(hero).unwrap();
    m.appearance = row;
    m.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    let h = w.get_mut(hero).unwrap();
    crate::test_support::creature_data_mut(h).voice.sound_set = "ss_other".into();
    crate::test_support::creature_data_mut(h).voice.default_sound_set = "ss_default".into();
    (w, hero)
}

/// A seeded character's file as the reader gives it: its name, race and file name, with two attributes, two abilities
/// and two portrait floats.
fn seeded_file(name: &str, race: u32) -> CharFields {
    CharFields {
        gender: 1,
        race,
        class: 2,
        background: 3,
        name: name.into(),
        attributes: vec![(1, 4), (2, 5)],
        abilities: vec![10, 11],
        portrait: vec![0.5, 1.0],
        filename: format!("{name}.chr"),
    }
}

/// The seeded characters' load, each listed file's read giving the entry of `files` in the list's order.
fn load_seeded(seeded: &mut Vec<CharData>, screen_paperdoll: bool, files: Vec<Option<CharFields>>) -> bool {
    let names: Vec<String> = (0..files.len()).map(|i| i.to_string()).collect();
    handle_message_load_seeded_characters(seeded, screen_paperdoll, &names, |name| {
        files[name.parse::<usize>().unwrap()].clone()
    })
}

/// The CHARGEN_END event an end message delivers on `w`, with the save-game object and the paperdoll there.
fn end_event(w: &World, message: &CharGenEnd) -> EventData {
    let steps = handle_message_char_gen_end_message(w, message, true, true);
    let events: Vec<&EventData> = steps
        .iter()
        .filter_map(|s| match s {
            CharGenEndStep::DeliverNow(e) => Some(e.as_ref()),
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 1, "{steps:?}");
    events[0].clone()
}

// The screens'.

/// Fixture: the pool every picker and death test starts from, by tag and follower state, after the hero.
const POOL: [(&str, i32); 6] = [
    ("alistair", LOCKED_ACTIVE),
    ("morrigan", ACTIVE),
    ("leliana", AVAILABLE),
    ("sten", AVAILABLE),
    ("jowan", UNAVAILABLE),
    ("zevran", SUSPENDED),
];

/// Fixture: the tag that names the hero in a case's lists, and the one that names a free slot.
const HERO: &str = "hero";
const FREE: &str = "-";

/// A creature of `tag` made a follower in `state`, as a script makes it.
fn follower(w: &mut World, tag: &str, state: i32) -> u32 {
    let module = w.module();
    let o = w.add(ObjectType::Creature, tag, tag, module, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(w, o, state);
    o
}

/// A new game's world with the hero and `pool`'s followers, in that order.
fn picker_world(pool: &[(&str, i32)]) -> World {
    let mut w = world();
    for &(tag, state) in pool {
        follower(&mut w, tag, state);
    }
    w
}

/// The creature a case names: the hero by [`HERO`], a free slot by [`FREE`], else the follower of that tag.
fn id(w: &World, tag: &str) -> u32 {
    match tag {
        HERO => w.hero(),
        FREE => PICKER_FREE,
        _ => w.by_tag(tag, 0).unwrap_or_else(|| panic!("fixture: no creature {tag}")),
    }
}

/// The creatures a case names, in order.
fn ids(w: &World, tags: &[&str]) -> Vec<u32> {
    tags.iter().map(|t| id(w, t)).collect()
}

/// The table's tags as the picker's list is given them.
fn table(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|t| (*t).to_owned()).collect()
}

/// The party in camp: the hero controlled, in an area whose AREA_PARTY_CAMP is 1 (`CCParty::IsInCamp` 0x0062F250).
fn camp(w: &mut World) {
    let module = w.module();
    let area = w.add(ObjectType::Area, "camp", "camp", module, Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    crate::game::party::selection::set_selection(w, hero, false);
    w.script_state_mut(area)
        .unwrap()
        .locals
        .ints
        .insert("AREA_PARTY_CAMP".into(), 1);
    assert!(crate::game::party::membership::in_camp(w), "fixture: in camp");
}

// The dialogue mode's staging: the exe's own arithmetic a case is compared with.

/// The turn the exe makes of a bearing atan2(-x, y): `ToAngle`'s float radians times the double at 0x00AF0E50, a
/// float; times the double at 0x00AF14C0, a float; `FromAxisAngle` about z of it, as (x, y, z, w).
fn exe_turn(minus_x: f32, y: f32) -> [f32; 4] {
    let degrees = (f64::from(f64::from(minus_x).atan2(f64::from(y)) as f32) * DEGREES_PER_RADIAN) as f32;
    let radians = (f64::from(degrees) * RADIANS_PER_DEGREE) as f32;
    let (s, c) = (f64::from(radians) * 0.5).sin_cos();
    [0.0, 0.0, s as f32, c as f32]
}

/// No turn about z, as (x, y, z, w).
const NO_TURN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Whether two places agree within `tolerance` metres on every axis.
fn within(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    let d = a - b;
    d.x.abs() < tolerance && d.y.abs() < tolerance && d.z.abs() < tolerance
}

/// A swing about z by the close-up's turn (0x0068D6BF..0x0068D6F0), each lane one double sum rounded to a float, z kept.
fn swung(v: Vec3) -> Vec3 {
    use crate::game_modes::staging::{SHOT_SWING_COS, SHOT_SWING_SIN};
    let (vx, vy) = (f64::from(v.x), f64::from(v.y));
    Vec3::new(
        (vx * SHOT_SWING_COS - vy * SHOT_SWING_SIN) as f32,
        (vx * SHOT_SWING_SIN + vy * SHOT_SWING_COS) as f32,
        v.z,
    )
}

mod chargen;
mod controller;
mod frame;
mod loading;
mod modes;
mod roof_fade;
mod screens;
mod staging;
