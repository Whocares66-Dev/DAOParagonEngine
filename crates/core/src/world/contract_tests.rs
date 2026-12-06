//! The world's requirements (the world's state and the areas as the exe has them, GOG 1.05: the world timer, the object
//! table, the AI master's queue and passes, the client master's shown list, the base object, its variables; the module,
//! the area list, the area and its lists, teams, rooms, creature tree and pools, an area's load and a transition), each
//! the description of the one test that checks it, a file a mechanism under `contract_tests/`. A test changes the world
//! as a script does (the script commands, through [`call`]), as the frame does (the clock's advance and the controller's
//! switch, [`frame`]; the AI master's drain, [`drain`]), as an area's load or a transition does, or as a save's load
//! does, and reads what a script reads, an event a script hears, what the host is told or what a save writes.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table. Timings over updates are asserted with [`crate::test_support::trace`]. Every test is set up and reads the
//! world through this file (its set-ups, its calls and its readers), so a change to what a rule is given or how the
//! world is held is made here.
//!
//! # Components
//!
//! A sentence's subject is one of these, each the module that holds the rule:
//!
//! - `the world timer`: `world/state/timer.rs` (`EC::WorldTimer`, `ObjectTimer`, the pause and the stopped clocks).
//! - `the AI master`: `world/state/ai_master.rs`, `world/destroy.rs` and the level pass of `ai/ai_slice.rs`
//!   (`AIMaster`: the event queue, its inserts, its drain and its save; the update lists and their turns).
//! - `the client master`: `world/state/client_master.rs` and the shown list of `world/objects/scene.rs`
//!   (`ClientAIMaster`: the shown objects and its walk).
//! - `the object table`: `world/state/object_table.rs` and IsObjectValid in
//!   `scripting/commands/machine/object_identity.rs` (`WorldDatabase`, `IdPool`, `CGameObjectArray`: ids, lookups).
//! - `the object`: `world/state/object.rs`, `world/objects/` (`scene.rs`'s fade and visibility, `script_commands.rs`,
//!   `create.rs`), the location commands of `game/commands/script_commands.rs` and the identity commands of
//!   `scripting/commands/machine/object_identity.rs` (`CCObject`: its place, facing, activity, visibility, destruction,
//!   type, resource, tag and area, and its own steps of `SetLocation` and `RemoveFromArea`).
//! - `the variable table`: `world/state/script_variables.rs` and the local variable commands of
//!   `scripting/commands/machine/local_variables.rs` (`ScriptVariableTable`).
//! - `the module`: `world/module.rs` and GetModule and GetObjectByTag in `scripting/commands/machine/object_identity.rs`
//!   (`CCModule`: the tag index, the module's own events).
//! - `the area list`: `world/area_list.rs` (`CSAreaList`: the lists, the current one, the per-frame step).
//! - `the area`: `world/area.rs`, `world/area_objects.rs`, `world/area_index.rs`, `world/area/creature_tree.rs`,
//!   `world/pool.rs`, `world/rooms.rs` (`CCArea`: its load, its object lists, teams, searches, creature tree, pools,
//!   rooms).
//! - `the area transition`: `world/transition.rs` (a transition's request, arrival and the party's placement).
//!
//! # Lodged elsewhere
//!
//! - The events' own script commands (an event's locations, resources and script; the event listeners and
//!   EnableEvent) stay in the command chain's game/commands/contract_tests/places.rs for scripting's events rollout.
//! - `CCCreature::SetLocation` and `RemoveFromArea`'s own steps are the creature's
//!   (world/creature/contract_tests/set_location.rs).
//! - The world map and the explored map (`WorldMap`, `ExploredAreaMap`) are the world map's page's.
//! - Left in place in this area's files, as other areas' tests, each for that area's rollout: the placeables' and plots'
//!   (world/objects/tests.rs, placeables.rs, plot_actions.rs; the codex's in world/codex.rs), the conversations', the
//!   effects', combat's, the commands' and the creature's (named in each group's mapping); movement's (the physics
//!   controllers, capsules and the creature contact test of world/placement.rs) and pathfinding's (its
//!   `is_segment_clear_of_creatures` there); scripting events' (an object's SPAWN at its read and a trigger's first entry,
//!   world/area.rs) and the script commands' (world/game.rs, world/objects/script_commands.rs); items' (an item's
//!   destructor, world/state/object_table.rs); animation's (the anim controller's release, world/objects/scene.rs); the
//!   input's (hover and use, world/interact.rs).
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! The clock, the queue and the passes:
//! 1. Due times are seconds, not the exe's (day, whole millisecond). The exe files an event at `WorldTime` plus the
//!    delay, a (day, ms) pair compared by `CompareTimes` 0x00A35BE0; `Queued::at` is an `f64` of `WorldClock::now`, which is
//!    not quantised (world/state/ai_master.rs `add_event_delta_time_by`, `insert_now`, `insert_later`). Two events
//!    queued in different frames for the same millisecond tie in the exe and are decided by the insert rule; here they
//!    need not tie. queue.rs puts every event at whole milliseconds, where both agree; a sub-millisecond pair's order
//!    is not asked.
//! 2. The update lists are rebuilt each frame in id order: `ai_slice::sync_lists` appends the objects that joined a
//!    level in id order; the exe changes a level's list only in `AIMaster::SetAILevel` 0x0064B400 and `ClearAILevel`,
//!    in call order. object_pass.rs's round robin asks two objects listed in id order, where both agree.
//! 3. An object's told time in the level pass is not its `ObjectTimer`: the exe's class `Update` steps the object's own
//!    timer (`ObjectTimer::Update` 0x006FA1D0); the pass here keeps its own `last_ms` and `dt_ms` by id (ai/ai_slice.rs
//!    `SliceState`) beside the object's timer that the effects' ageing and `SetActive` step. object_pass.rs asserts the
//!    time told and clock.rs the object timer's step; that the two are one value is not asked.
//! 4. The client master's own timer and queue: `ClientAIMaster` +0x58 is stepped at 0x0064A2D9 and its step is the
//!    client pass's dt; here the host's frame step is handed in (`World::client_secs`, `projectile_update_secs`), and
//!    the client master's queue (`AddEventDeltaTime` 0x0064A230, drained at 0x0064A31C..0x0064A413; only WaitFor and
//!    WaitUntil queue to it) is not ported. The client step is asserted as handed on.
//! 5. Not ported: saved script states as events (kinds 1 and 0x1C, run by `CCObject::EventHandler` 0x00698A50 at
//!    0x00698A63 and 0x00698A8F) and a module unload's `ClearEvents` delivering pending destroys (0x0064AC80); a load
//!    drops kinds 1 and 0x1C as the exe's `ReadFromSave` does, which queue.rs asserts.
//! 6. A loaded event 0x18's placing (`CCCreature::EventHandler` 0x006A25C0 places the creature of the event's object 0
//!    at its floats, `World::handle_location_event`): nothing in the shipped game queues one, and no requirement asks
//!    it until a save holding one is found.
//! 7. A refused unpause's popup: `SetPaused` 0x005D6740 refreshes the tutorial popup where a training mode refuses the
//!    unpause (0x005D68F1); clock.rs asserts the refusal, not the refresh, which is the interface's.
//!
//! The objects:
//! 8. A hidden object whose fade brings its alpha to 0 is off the client master's shown list and out of the scene by
//!    that same client update here (`step_fade`, `Scene::relist`, world/objects/scene.rs); in the exe the step that
//!    brings it to 0 leaves it registered, and the next update's end branch unregisters it (`CCObject::UpdateFade`
//!    0x00695A90: 0x00695B52-0x00695B85): one frame sooner here. Paragon's side:
//!    visibility::open_8_a_faded_out_object_leaves_the_shown_list_after_the_walk.
//! 9. Every object `World::add` makes is shown and on the shown list from its making (world/state/object_table.rs
//!    `add_as`); the exe's constructor leaves it unshown and unregistered (`CCObject::CCObject` 0x00699670: +0x1AC
//!    cleared at 0x00699841, +0x431 at 0x006999CE) and lists it at its first `SetVisible(1)` (0x0069A950 ->
//!    `ClientAIMaster::AddObject` 0x00649BE0 at 0x0069A9A6). The script's CreateObject keeps the exe's order
//!    (visibility.rs); an area's load does not.
//! 10. A fade moves every frame for every object here (`tick_scene`); in the exe a creature's applied fade moves only
//!     on the frames of its full client update, `ThrottleUpdate` 0x006A5200 cutting slot 0x160 short
//!     (`CCCreature::AIUpdate` 0x006BD4D0, `ApplyFade` 0x00695080 at 0x006BD6EC). No requirement asks a throttled
//!     creature's fade.
//! 11. The fade's settled state (`CCObject` +0x18C against +0x18D) is private to world/objects/scene.rs; with item 8
//!     what it decides comes a frame before it, so no requirement reads it. Settled with item 8.
//!
//! The areas and their loads:
//! 12. The module's load events are sent by the app with the first area shown and not while the start menu holds the
//!     module (`world::area::module_events_due`, the app's gate); the exe sends them from `CCModule::Load` 0x00605430
//!     when New Game's `LoadModule` runs. Paragon's side:
//!     module::open_12_the_module_events_are_sent_with_the_first_area_alone.
//! 13. Settled at family 1's visit: with nobody controlled, or the controlled creature in no area, the area load's steps
//!     raise neither AREALOAD_SPECIAL, PRELOADEXIT nor POSTLOADEXIT, as `GameModeLoading::AreaLoadSteps` 0x006C8EF0 asks
//!     at steps 3, 4 and 8 (area_load.rs).
//! 14. The arrival's read (`GameModeLoading::UpdateAreaTransition` 0x006C7380 running `ReadArrivalPoint` 0x006C7080)
//!     has no one core function: transition.rs states the rule over the pieces the app's host joins
//!     (world/transition.rs `is_current_area`, `same_list`, `arrival_load_kind`, `World::update_area_transition`)
//!     through a closure. Settled when the read is one core function the loading mode calls.
//! 15. A post-campaign save's move of the hero (`GameModeLoading::Worker` 0x006C6520 state 5) leaves the trigger's EXIT
//!     and ENTER queued for the save's queue write (state 7, 0x006C6943). save_entry.rs asserts that they are queued, in
//!     that order; their delivery after the save is left to the loading mode's requirements (game modes).
//! 16. Two creatures on one spot: the tree's build keeps the join order for a tie (0x00686D3D) and the walk order over
//!     the tie follows from the private build (world/area/creature_tree.rs `CreatureTree::build`); no requirement pins
//!     which of the two a query meets first until it is measured in the running game or the build is reachable.
//! 17. The rooms ever seen are restored by `World::restore_rooms_ever_seen` (world/rooms.rs), which the save's load
//!     calls; the save's write and load of field 0x3E92 (`CCArea::WriteToSave` 0x00683C80, `CCArea::Load` 0x0068B1B0)
//!     are asked through that call, not through a save written and read.
//!
//! Where a requirement acts below the boundary:
//! 18. ids.rs's pool rows act on `area_index::WorldIds` and `IdPool` directly, each ending with a block through the
//!     world's object making where one exists; a pool's wrap and full circle cannot be reached through the world in a
//!     test (four billion objects); they stay at the type until the object table is a type of its own.
//! 19. variables.rs's VarTable requirements act on `Locals` directly (`read_vartable`, `area_locals`, `saved_locals`);
//!     the boundary would be an area's load from its .are, which core reads through the host.

use crate::game::effects::visuals::VisualOrder;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::{Dispatched, Scripts, dispatch_budgeted};
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

use crate::game::commands::{LOCATION, Location};
use crate::math::angle::DEGREES_PER_RADIAN;
use crate::scripting::commands::names::{GET_FACING, LOCATION as LOCATION_COMMAND, SET_FACING};
use crate::scripting::machine::{Machine, Op};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{Engine, OBJECT_INVALID};
use crate::world::state::engine_structures::EngineData;

mod activity;
mod area_list;
mod area_load;
mod clock;
mod create;
mod creature_list;
mod creature_tree;
mod destroy;
mod facing;
mod fields;
mod identity;
mod ids;
mod instance_read;
mod module;
mod object_lists;
mod object_pass;
mod placed;
mod placement;
mod places;
mod pools;
mod position;
mod queue;
mod rooms;
mod save_entry;
mod shapes;
mod tags;
mod transition;
mod variables;
mod visibility;

// ---- The world ----

/// A world, its area, and the hero standing in it, inactive (it perceives and is perceived by none, and takes no turn of
/// its own), the time slice's real clock still: what most tests start from.
pub(super) fn world() -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    w.slice_mut().set_clock(|| 0);
    (w, area)
}

/// A world as a new game's module makes it before any area: the module, the party and the hero, in no area.
pub(super) fn bare_world() -> World {
    World::default()
}

/// An area of the module, tagged `tag`, as an area's load makes it.
pub(super) fn area(w: &mut World, tag: &str) -> u32 {
    let module = w.module();
    w.add(ObjectType::Area, tag, tag, module, Vec3::ZERO)
}

/// An object of `kind` tagged `tag` at `at` in `area`, as an area's load makes it (a creature inactive, as its
/// template's load leaves it).
pub(super) fn object(w: &mut World, area: u32, kind: ObjectType, tag: &str, at: Vec3) -> u32 {
    w.add(kind, tag, tag, area, at)
}

/// An active creature tagged `tag` at `at` in `area`.
pub(super) fn creature(w: &mut World, area: u32, tag: &str, at: Vec3) -> u32 {
    let c = object(w, area, ObjectType::Creature, tag, at);
    w.activity_mut(c).expect("the creature just made").active = true;
    c
}

/// An id that names no object: a placeable made in `area` and destroyed, as a script holding its id after the
/// destruction meets it.
pub(super) fn gone(w: &mut World, area: u32) -> u32 {
    let p = object(w, area, ObjectType::Placeable, "gone", Vec3::ZERO);
    w.destroy(p);
    p
}

// ---- Calls ----

/// A script command run by `caller` with `args`, as a script's ACTION runs it; what it leaves on the stack.
pub(super) fn call(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    crate::test_support::call(w, caller, command, args)
}

/// [`call`] with the argument count given apart from the cells (a vector is three cells and one argument).
pub(super) fn call_counted(w: &mut World, caller: u32, command: u16, cells: &[Value], args: u8) -> Vec<Value> {
    crate::test_support::call_counted(w, caller, command, cells, args)
}

/// The world's script functions, for a rule the engine (not a script command) calls on the world.
pub(super) fn functions(w: &mut World) -> Functions<'_> {
    crate::scripting::delivery::functions(w)
}

/// A string cell as a script holds one.
pub(super) fn text(t: &str) -> Value {
    Value::String(Arc::from(t))
}

// ---- The frame ----

/// One frame of the app's: the clock advanced to the host's reading `elapsed` (seconds since the start) and the game
/// mode controller's switch (`CClientExoApp::FrameUpdate` 0x005D7560 -> `EC::WorldTimer::Advance` 0x00A35A10, then
/// `GameModeController::Update` 0x00641F90).
pub(super) fn frame(w: &mut World, elapsed: f64) {
    w.tick(elapsed);
}

/// No script by any name: a drain over it runs none and still takes each due event off the queue.
pub(super) struct NoScripts;

impl Scripts for NoScripts {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        None
    }
}

/// The AI master's drain as the frame makes it (`AIMaster::Update` 0x0064AF00 -> `UpdateState` 0x0064AE30), with no
/// scripts: what was delivered.
pub(super) fn drain(w: &mut World) -> Dispatched {
    dispatch_budgeted(w, &mut NoScripts, None)
}

// ---- Readers ----

/// The events waiting on the AI master's queue, front first, as (to whom, kind); none taken.
pub(super) fn waiting(w: &World) -> Vec<(u32, i32)> {
    w.pending_events().iter().map(|(to, q)| (*to, q.event.kind)).collect()
}

/// The events due now, taken off the queue in the order the drain would deliver them, as (to whom, kind, creator).
pub(super) fn due(w: &mut World) -> Vec<(u32, i32, u32)> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| (to, q.event.kind, q.event.creator))
        .collect()
}

/// Whether `id` names an object of the world.
pub(super) fn exists(w: &World, id: u32) -> bool {
    w.get(id).is_some()
}

/// The area `id` is in.
pub(super) fn area_of(w: &World, id: u32) -> u32 {
    w.place(id).expect("the object").area
}

/// Where `id` stands.
pub(super) fn position_of(w: &World, id: u32) -> Vec3 {
    w.place(id).expect("the object").position
}

// ---- The time and the queue's set-ups ----

/// The world timer's reading, as a save writes it (`EC::WorldTimer::Save` 0x00A35FD0 writes `WorldTime` 0x00A35AF0): the day
/// and the milliseconds into it.
pub(super) fn clock(w: &World) -> (i32, i32) {
    w.world_timer()
}

/// The world timer as the app makes it at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30), the machine's clock
/// reading `clock_us` microseconds at that moment.
pub(super) fn made_timer(w: &mut World, clock_us: i64) {
    crate::world::state::timer::world_timer(w, clock_us);
}

/// The world timer and the time played set as a save's load sets them (`EC::WorldTimer::Load` 0x00A36010,
/// `CCPlayer::ResetPlayTime` 0x0069D2B0).
pub(super) fn loaded_clock(w: &mut World, day: i32, ms: i32, played: f64) {
    w.set_clocks(day, ms, played);
}

/// The seconds played, as GetPlayTime reads them (0x0069D340).
pub(super) fn played(w: &World) -> f64 {
    w.play_time()
}

/// A cutscene's hold of the world taken or let go (`GameModeCutscene::Enter` 0x00692980 at 0x00692B17, `Leave`
/// 0x00692450 at 0x006925F5).
pub(super) fn hold(w: &mut World, on: bool) {
    w.set_held(on);
}

/// The game paused or not (`CClientExoApp::SetPaused` 0x005D6740); whether it is now as asked.
pub(super) fn pause(w: &mut World, on: bool) -> bool {
    w.set_paused(on)
}

/// Whether the game is paused.
pub(super) fn paused(w: &World) -> bool {
    w.paused()
}

/// `CClientExoApp::SetWorldClocksStopped` (0x005D5540) asked directly.
pub(super) fn stop_clocks(w: &mut World, on: bool) {
    w.set_world_clocks_stopped(on);
}

/// Whether the animation manager is paused, as the stop of the clocks tells it (slot 0x14 at 0x005D55AD).
pub(super) fn animation_paused(w: &World) -> bool {
    w.clock().animation_pause.paused()
}

/// The animation manager paused or unpaused by a direct call, as a cutscene's enter unpauses it (0x00692B29).
pub(super) fn set_animation_paused(w: &mut World, on: bool) {
    w.clock_mut().animation_pause.set_paused(on);
}

/// The tutorial control's training mode (+0x88), as a tutorial's script sets it.
pub(super) fn training(w: &mut World, mode: i32) {
    w.interface_mut().training_mode = mode;
}

/// The tutorial control's pause byte (+0x84), set as a tutorial's popup sets it, or read.
pub(super) fn set_tutorial_paused(w: &mut World, on: bool) {
    w.interface_mut().tutorials.paused = on;
}

/// The tutorial control's pause byte (+0x84).
pub(super) fn tutorial_paused(w: &World) -> bool {
    w.interface().tutorials.paused
}

/// `mode` asked for and entered by the controller's update (`SetGameMode` 0x006414A0, `TakeRequest` 0x00640C60, `SwitchMode`
/// 0x00641D30). A base mode asked for ends the mode under way first (a conversation's or a cut's `MarkFinished`, the picker's
/// closing step): none of those gives way to a request before it is finished.
pub(super) fn switch_mode(w: &mut World, mode: crate::gui::GameMode) {
    if mode.is_base() {
        w.mark_dialogue_finished();
        w.mark_cutscene_finished();
        w.finish_party_picker();
    }
    w.ask_and_take(mode, true);
}

/// The game mode as the controller holds it, with no switch made (a test's starting mode).
pub(super) fn in_mode(w: &mut World, mode: crate::gui::GameMode) {
    w.game_mode_controller_mut().set_mode_for_test(mode);
}

/// The game mode now.
pub(super) fn mode(w: &World) -> crate::gui::GameMode {
    w.game_mode_controller().mode()
}

/// Whether the world is held by a cutscene.
pub(super) fn world_held(w: &World) -> bool {
    w.world_held()
}

/// The cutscene's end as the host gives it (`GameModeCutscene::Leave` 0x00692450).
pub(super) fn end_cutscene(w: &mut World) {
    w.leave_cutscene();
}

/// A conversation asked for, waiting for the controller's next update (`SetGameMode(4, ..)` 0x006414A0).
pub(super) fn ask_conversation(w: &mut World) {
    crate::world::state::tests_support::ask_conversation(w);
}

/// `id`'s own timer stepped as its update steps it (`ObjectTimer::Update` 0x006FA1D0 at the world timer's reading); the
/// milliseconds the step gave.
pub(super) fn step_timer(w: &mut World, id: u32) -> u32 {
    w.update_object_timer(id);
    w.activity(id).expect("the object").timer.step_ms()
}

/// An event of `kind` from the hero to the hero, as an engine caller makes one.
pub(super) fn event_of(w: &World, kind: i32) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(kind);
    event.creator = w.hero();
    event.target = w.hero();
    event
}

/// `AIMaster::AddEventDeltaTime` (0x0064ACE0) as an engine caller calls it: `event` (to run `script`) queued to `to`, due
/// `days` and `ms` from now; whether it was queued.
pub(super) fn queue_event(
    w: &mut World,
    to: u32,
    delay: (i32, i32),
    event: crate::scripting::events::EventData,
    script: Option<&str>,
) -> bool {
    w.add_event_delta_time(to, delay.0, delay.1, event, script.map(str::to_owned))
}

/// [`queue_event`] of an event of `kind` to the hero, from the hero, with no script.
pub(super) fn queue_kind(w: &mut World, delay: (i32, i32), kind: i32) -> bool {
    let (to, event) = (w.hero(), event_of(w, kind));
    queue_event(w, to, delay, event, None)
}

/// `AIMaster::DeliverNow` (0x0064AD80): an event of `kind` delivered to the hero inside the call.
pub(super) fn deliver_now(w: &mut World, kind: i32) {
    let (to, event) = (w.hero(), event_of(w, kind));
    w.deliver_now(to, event, None);
}

/// A record of a save's AI event list (field 0x40F6), as `CAIEvent::ReadFromSave` (0x0079C0C0) reads it.
pub(super) fn saved_event(
    due: (i32, i32),
    caller: u32,
    target: u32,
    id: i32,
    data: Option<crate::world::state::ai_master::ReadScriptEvent>,
) -> crate::world::state::ai_master::ReadEvent {
    crate::world::state::ai_master::ReadEvent {
        day: due.0,
        time: due.1,
        caller,
        target,
        id,
        data,
    }
}

/// A save's script event struct (field 0x410A): an event of `kind` from `creator` to `target`, `script` its script, one
/// float of data.
pub(super) fn saved_data(
    kind: i32,
    creator: u32,
    target: u32,
    script: &str,
) -> crate::world::state::ai_master::ReadScriptEvent {
    let mut event = crate::scripting::events::EventData::new(kind);
    event.creator = creator;
    event.target = target;
    event.data.set_floats(vec![1.5]);
    crate::world::state::ai_master::ReadScriptEvent {
        event,
        script: Some(script.to_owned()),
    }
}

/// `AIMaster::Load` (0x0064AAD0) over a save's records; how many were kept.
pub(super) fn load_queue(w: &mut World, records: Vec<crate::world::state::ai_master::ReadEvent>) -> usize {
    w.load(records)
}

/// One record as a save writes it (`CAIEvent::WriteToSave` 0x0079BF10): the engine's id, whether the script template,
/// the due day and milliseconds, the caller, the object it goes to, and its data's type where it is written with data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Written {
    pub(super) id: i32,
    pub(super) script_template: bool,
    pub(super) due: (i32, i32),
    pub(super) caller: u32,
    pub(super) target: u32,
    pub(super) data: Option<i32>,
}

/// The AI event list a save writes (`AIMaster::WriteEventQueue` 0x0064A9D0), front first.
pub(super) fn written(w: &World) -> Vec<Written> {
    w.write_event_queue()
        .iter()
        .map(|e| Written {
            id: e.id,
            script_template: e.script_template,
            due: (e.day, e.time),
            caller: e.caller,
            target: e.target,
            data: e.data.map(|q| q.event.kind),
        })
        .collect()
}

/// The next event the drain hands to a script, with the object it is delivered to, taken off the queue.
pub(super) fn next_due(w: &mut World) -> Option<(u32, crate::scripting::events::Queued)> {
    w.next_due_to()
}

/// How many events wait on the AI master's queue.
pub(super) fn queued(w: &World) -> usize {
    w.queue_len()
}

/// The kinds of the events waiting, front first.
pub(super) fn waiting_kinds(w: &World) -> Vec<i32> {
    waiting(w).into_iter().map(|(_, kind)| kind).collect()
}

/// A world whose drain is out of time at its first reading of the real clock (the clock moves a second at every
/// reading), with `count` events of `kind` queued to the hero for now.
pub(super) fn out_of_time(count: usize, kind: i32) -> World {
    /// A second of real time in microseconds, past any budget of the drain below 500 events.
    const PAST_ANY_BUDGET_US: i64 = 1_000_000;
    let mut w = bare_world();
    crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
    for _ in 0..count {
        assert!(queue_kind(&mut w, (0, 0), kind));
    }
    let now = std::sync::atomic::AtomicI64::new(0);
    w.slice_mut()
        .set_clock(move || now.fetch_add(PAST_ANY_BUDGET_US, std::sync::atomic::Ordering::Relaxed));
    w
}

/// The loading mode's area steps begun (`GameModeLoading`), whose drain has no budget.
pub(super) fn loading(w: &mut World) {
    w.begin_loading(crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32);
}

/// The world's time slice given a real clock the test moves (microseconds).
pub(super) fn slice_clock(w: &mut World) -> Arc<std::sync::atomic::AtomicI64> {
    let clock = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let read = clock.clone();
    w.slice_mut()
        .set_clock(move || read.load(std::sync::atomic::Ordering::Relaxed));
    clock
}

/// A creature in the hero's area (none: the module) on the update list of `level`.
pub(super) fn listed(w: &mut World, level: i32) -> u32 {
    let area = w.place(w.hero()).expect("the hero").area;
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    crate::ai::ai_level::store_ai_level(w, c, level);
    c
}

/// A creature given the id `id` (`WorldDatabase::AddObjectWithId` 0x004D6610) in the hero's area (none: the module), on
/// the update list of `level`.
pub(super) fn listed_as(w: &mut World, id: u32, level: i32) -> u32 {
    let area = w.place(w.hero()).expect("the hero").area;
    let c = w.add_as(Some(id), ObjectType::Creature, "c", "", area, Vec3::ZERO);
    crate::ai::ai_level::store_ai_level(w, c, level);
    c
}

/// Whether `o` is on the AI master's update list of `level` (`AIMaster::levelLists`).
pub(super) fn on_update_list(w: &World, level: usize, o: u32) -> bool {
    w.slice().list(level).contains(&o)
}

/// One frame's level pass in which each object updated but the hero draws `Random(bound)` (0x0064EAB0) from the world's
/// stream: the objects and their draws, in order.
pub(super) fn level_pass_drawing(w: &mut World, bound: i32) -> Vec<(u32, i32)> {
    let mut drawn = Vec::new();
    crate::ai::ai_slice::run_pass(w, FRAME_MS_UNCOUNTED, false, &mut |w, id| {
        if id != w.hero() {
            drawn.push((id, w.random_below(bound)));
        }
    });
    drawn
}

/// The next `n` values `Random(bound)` would answer from the world's stream, the stream itself left where it stands.
pub(super) fn draws_ahead(w: &World, bound: i32, n: usize) -> Vec<i32> {
    let mut stream = *w.random();
    (0..n).map(|_| stream.below(bound)).collect()
}

/// A frame's milliseconds where a set-up does not count them.
const FRAME_MS_UNCOUNTED: f32 = 16.0;

/// One frame's level pass of `ms` milliseconds of world time (`AIMaster::UpdateObjects` 0x0064B010), each object's update
/// costing `cost_us` of real time: the objects updated but the hero, in order, each with the milliseconds it was told.
pub(super) fn level_pass(
    w: &mut World,
    clock: &std::sync::atomic::AtomicI64,
    ms: f32,
    loading: bool,
    cost_us: i64,
) -> Vec<(u32, f32)> {
    let mut ran = Vec::new();
    crate::ai::ai_slice::run_pass(w, ms, loading, &mut |w, id| {
        if id != w.hero() {
            ran.push((id, w.update_ms(id, ms)));
            clock.fetch_add(cost_us, std::sync::atomic::Ordering::Relaxed);
        }
    });
    ran
}

/// Whether `id`'s update (slot +0x15C, the level pass) is held this frame.
pub(super) fn update_held(w: &World, id: u32) -> bool {
    w.update_held(id)
}

/// Whether the client master's walk (slot +0x160) is held this frame.
pub(super) fn client_held(w: &World) -> bool {
    w.client_update_held()
}

/// The seconds `id`'s client update (slot +0x160) is told this frame of `step` seconds; none where it gets none.
pub(super) fn client_step(w: &World, id: u32, step: f32) -> Option<f32> {
    w.client_secs(id, step)
}

/// The seconds the client master updates the projectile manager with this frame of `step` seconds; none where it does not.
pub(super) fn projectile_step(w: &World, step: f32) -> Option<f32> {
    w.projectile_update_secs(step)
}

/// `id` shown or hidden at once (`CCObject::SetVisibilityImmediate` 0x00695C20).
pub(super) fn shown_at_once(w: &mut World, id: u32, shown: bool) {
    crate::world::objects::scene::set_visibility_immediate(w, id, shown);
}

/// A conversation's participant frozen by the dialogue, or let go.
pub(super) fn talking(w: &mut World, id: u32, on: bool) {
    if on {
        w.insert_frozen(id);
    } else {
        w.remove_frozen(id);
    }
}

/// A script's IsObjectValid(o).
pub(super) fn is_valid(w: &mut World, o: u32) -> bool {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::IS_OBJECT_VALID,
        &[Value::Object(o)],
    ) == [Value::Int(1)]
}

/// A script's DestroyObject(o, ms).
pub(super) fn destroy_object(w: &mut World, o: u32, ms: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::DESTROY_OBJECT,
        &[Value::Object(o), Value::Int(ms)],
    );
}

/// A script's SetDestroyable(o, yes).
pub(super) fn set_destroyable(w: &mut World, o: u32, yes: bool) {
    let hero = w.hero();
    let args = [Value::Object(o), Value::Int(yes.into())];
    call(w, hero, crate::scripting::commands::names::SET_DESTROYABLE, &args);
}

/// A script's SetObjectActive(o, on) with no animation.
pub(super) fn set_active(w: &mut World, o: u32, on: bool) {
    let hero = w.hero();
    let args = [Value::Object(o), Value::Int(on.into()), Value::Int(0), Value::Int(0)];
    call(w, hero, crate::scripting::commands::names::SET_OBJECT_ACTIVE, &args);
}

/// A waypoint made in the module with the id `asked`, or with none asked (`WorldDatabase::AddObjectWithId` 0x004D6610).
pub(super) fn waypoint(w: &mut World, asked: Option<u32>) -> u32 {
    let module = w.module();
    w.add_as(asked, ObjectType::Waypoint, "w", "w", module, Vec3::ZERO)
}

/// The world's id counters saved and read into a new game's world (`WorldDatabase` 0x004D5AD0, 0x004D5D00).
pub(super) fn ids_saved_and_loaded(w: &World) -> World {
    let mut loaded = bare_world();
    for (pool, counter) in w.world_database_write_to_save() {
        loaded.load_id_pool(pool, counter);
    }
    loaded
}

/// Whether the app's lookup for "an object" by id (`CClientExoApp::GetObjectById` 0x005D5BE0) answers `id`.
pub(super) fn found_as_object(w: &World, id: u32) -> bool {
    w.object(id).is_some()
}

/// A host whose objects' variables are declared by their templates before any script runs, as the game's are.
pub(super) struct Declared;

impl crate::world::game::Data for Declared {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn locals_declared_first(&self) -> bool {
        true
    }
}

/// A script command run by the module against [`Declared`]'s data; what it leaves on the stack.
pub(super) fn call_declared(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    use crate::scripting::machine::{Machine, Op};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.module();
    let mut f = functions(w);
    f.game.tables = Some(&Declared);
    machine.run(&script, &mut f).expect("the command runs");
    machine.stack().to_vec()
}

/// A script command run by `caller` over an install whose every template loads ([`crate::test_support::EveryTemplate`]),
/// as CreateObject needs one; what it leaves on the stack.
pub(super) fn call_made(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    use crate::scripting::machine::{Machine, Op};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = functions(w);
    f.game.tables = Some(&crate::test_support::EveryTemplate);
    machine.run(&script, &mut f).expect("the command runs");
    machine.stack().to_vec()
}

/// `c`'s template declaring its local int `name` as `value`, as the template's load leaves it.
pub(super) fn declared_int(w: &mut World, c: u32, name: &str, value: i32) {
    w.script_state_mut(c)
        .expect("the object")
        .locals
        .ints
        .declare(name.to_owned(), value);
}

/// `c`'s template declaring its local float `name` as `value`.
pub(super) fn declared_float(w: &mut World, c: u32, name: &str, value: f32) {
    w.script_state_mut(c)
        .expect("the object")
        .locals
        .floats
        .declare(name.to_owned(), value);
}

/// `o`'s template declaring its local `name` as `value`, under the value's type, as the template's load leaves it.
pub(super) fn declared_local(
    w: &mut World,
    o: u32,
    name: &str,
    value: crate::world::state::script_variables::SavedVar,
) {
    use crate::world::state::script_variables::SavedVar;
    let l = &mut w.script_state_mut(o).expect("the object").locals;
    let name = name.to_owned();
    match value {
        SavedVar::Int(v) => l.ints.declare(name, v).map(drop),
        SavedVar::Float(v) => l.floats.declare(name, v).map(drop),
        SavedVar::Text(v) => l.strings.declare(name, v).map(drop),
        SavedVar::Object(v) => l.objects.declare(name, v).map(drop),
        SavedVar::Resource(v) => l.resources.declare(name, v).map(drop),
    };
}

/// `o`'s template declaring its local event `name`, holding the default event, as the template's load leaves it.
pub(super) fn declared_event(w: &mut World, o: u32, name: &str) {
    let events = &mut w.script_state_mut(o).expect("the object").locals.events;
    events.insert(name.to_owned(), crate::scripting::events::EventData::new(0));
}

/// The event `cell` stands for with `n` in its first int, as a script's SetEventInteger(e, 0, n) answers it.
pub(super) fn event_set_int(w: &mut World, cell: Value, n: i32) -> Value {
    let hero = w.hero();
    let args = [cell, Value::Int(0), Value::Int(n)];
    let set = call(w, hero, crate::scripting::commands::names::SET_EVENT_INTEGER, &args);
    set.into_iter().next().expect("SetEventInteger leaves its event")
}

/// An event cell of `kind` holding `n` as its first int, as a script's Event(kind) then SetEventInteger(e, 0, n) make it.
pub(super) fn event_holding(w: &mut World, kind: i32, n: i32) -> Value {
    let made = event_cell(w, kind);
    event_set_int(w, made, n)
}

/// The event an event cell stands for, `None` for the null event (the handle 0).
pub(super) fn event_held(cell: &Value) -> Option<crate::scripting::events::EventData> {
    match cell {
        Value::Engine(Engine { data: id, .. }) => match id.as_deref() {
            Some(EngineData::Event(e)) => Some(e.clone()),
            _ => None,
        },
        v => panic!("a cell that is no engine structure: {v:?}"),
    }
}

/// The first int of the event a cell stands for, as a script's GetEventInteger(e, 0) answers it.
pub(super) fn event_int(w: &mut World, cell: Value) -> Value {
    let hero = w.hero();
    let args = [cell, Value::Int(0)];
    call(w, hero, crate::scripting::commands::names::GET_EVENT_INTEGER, &args)[0].clone()
}

/// A creature, a placeable and an item in `area`, the area and the module: objects of each kind of variable table (the
/// object's own, slot 0x18's +0x2E0; an area's, type byte 4; the module's, 3).
pub(super) fn variable_holders(w: &mut World, area: u32) -> [(&'static str, u32); 5] {
    let c = creature(w, area, "c", Vec3::ZERO);
    let p = object(w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    let i = object(w, area, ObjectType::Item, "i", Vec3::ZERO);
    let module = w.module();
    [
        ("a creature", c),
        ("a placeable", p),
        ("an item", i),
        ("an area", area),
        ("the module", module),
    ]
}

/// The party, a world map and a pin in the module: the objects with no variable table (the object's slot 0x18 null).
pub(super) fn tableless(w: &mut World) -> [(&'static str, u32); 3] {
    let module = w.module();
    let map = object(w, module, ObjectType::Map, "a_map", Vec3::ZERO);
    let pin = object(w, module, ObjectType::MapPatch, "a_pin", Vec3::ZERO);
    [("the party", w.party()), ("a world map", map), ("a pin", pin)]
}

/// An object of `kind` tagged `tag` made from the resource `resref`, at the origin of `area`.
pub(super) fn object_from(w: &mut World, area: u32, kind: ObjectType, tag: &str, resref: &str) -> u32 {
    w.add(kind, tag, resref, area, Vec3::ZERO)
}

/// The module tagged `tag` and made from `resref`, as its file's load leaves it.
pub(super) fn module_named(w: &mut World, tag: &str, resref: &str) -> u32 {
    let module = w.module();
    w.retag(module, tag);
    w.get_mut(module).expect("the module").resref = resref.into();
    module
}

/// `c` made by the pool of the resource `pool`, as `CCArea::CreatePoolCreatures` makes a pool's creature.
pub(super) fn made_by_pool(w: &mut World, c: u32, pool: &str) {
    w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
        name: pool.into(),
        available: false,
    });
}

/// The variables a save writes of `c` (`ScriptVariableTable::WriteToSave` 0x00705A70).
pub(super) fn saved_vars(w: &World, c: u32) -> Vec<(String, crate::world::state::script_variables::SavedVar)> {
    w.script_state(c).expect("the object").locals.write_to_save()
}

/// The script of `c`'s events, as its template names it.
pub(super) fn with_script(w: &mut World, c: u32, script: &str) {
    w.script_state_mut(c).expect("the object").script = script.into();
}

/// `c`'s modal list (the stats' modes in force), as a save's load leaves it.
pub(super) fn in_modes(w: &mut World, c: u32, modes: &[i32]) {
    w.creature_data_mut(c).modal = modes.to_vec();
}

/// A use of `ability` queued at the back of `c`'s list, as `CCObject::QueueCommand` (0x0073CD10) queues it.
pub(super) fn queue_use_ability(w: &mut World, c: u32, ability: i32) -> bool {
    let order = crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![ability],
        ..Default::default()
    };
    w.add_command(c, order)
}

/// An event of `kind` from `creator` with `target` in its target field, as an engine caller makes one.
pub(super) fn script_event(kind: i32, creator: u32, target: u32) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(kind);
    event.creator = creator;
    event.target = target;
    event
}

/// An event cell of `kind` as a script's Event(kind) makes one, run by the hero.
pub(super) fn event_cell(w: &mut World, kind: i32) -> Value {
    let hero = w.hero();
    let made = call(w, hero, crate::scripting::commands::names::EVENT, &[Value::Int(kind)]);
    made.into_iter().next().expect("Event leaves its event")
}

/// The `i`-th event waiting on the queue, front first: the object it is delivered to, the event and its script.
pub(super) fn waiting_event(w: &World, i: usize) -> (u32, crate::scripting::events::EventData, Option<String>) {
    let pending = w.pending_events();
    let (to, q) = pending[i];
    (to, q.event.clone(), q.script.clone())
}

/// Scripts asked for by name, none of them there: the names asked, in order.
#[derive(Default)]
pub(super) struct Asked(pub(super) Vec<String>);

impl Scripts for Asked {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.push(name.to_owned());
        None
    }
}

/// [`Asked`] installed as `w`'s script machine, with `data` its tables.
pub(super) fn install_asked(
    w: &mut World,
    data: Option<&'static (dyn crate::world::game::Data + Sync)>,
) -> Arc<crate::test_support::Installed<Asked>> {
    crate::test_support::install_scripts(w, Asked::default(), data)
}

/// The tutorial control (the module's +0x498), as the interface reads it.
pub(super) fn tutorial_control(w: &World) -> &crate::gui::tutorials::TutorialControl {
    &w.interface().tutorials
}

/// The tutorial control switched off and its tutorials not shown (`Enabled` +0x74, the `ShowTutorials` option), as the
/// options leave it.
pub(super) fn tutorials_off(w: &mut World) {
    w.interface_mut().tutorials.enabled = false;
    w.interface_mut().tutorials.show = false;
}

/// A creature whose template declares the local int COUNT (1) and UNTOUCHED (2) and the float RATE (1.5), in [`world`]'s
/// area.
pub(super) fn declared_creature() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    declared_int(&mut w, c, "COUNT", 1);
    declared_int(&mut w, c, "UNTOUCHED", 2);
    declared_float(&mut w, c, "RATE", 1.5);
    (w, c)
}

/// `id` destroyed at once, as its destructor runs (`CCObject::~CCObject` 0x0069A140).
pub(super) fn destroyed(w: &mut World, id: u32) {
    assert!(w.destroy(id).is_some(), "the object to destroy");
}

/// The objects `ids` let go with their area, as a list swap drops them with no event.
pub(super) fn unloaded(w: &mut World, ids: &[u32]) {
    w.unload(ids);
}

/// A game mode asked for, made at the controller's next update (`GameModeController::SetGameMode` 0x006414A0).
pub(super) fn ask_mode(w: &mut World, mode: crate::gui::GameMode) {
    w.set_game_mode(mode, false);
}

/// The party picker's end as its screen gives it, the mode left at the controller's next update.
pub(super) fn finish_party_picker(w: &mut World) {
    w.finish_party_picker();
}

// ---- The objects' set-ups ----

/// The length of a fade, 500 ms (`CCObject::UpdateFade` 0x00695A90 divides the frame's whole milliseconds by the double
/// 500 at 0x00695B8B).
pub(super) const FADE_MS: f64 = 500.0;

/// A world in explore (a hide fades there, `CCObject::SetVisible` 0x0069A950) with one placeable of the hero's area,
/// shown and whole.
pub(super) fn fading_world() -> (World, u32) {
    let mut w = bare_world();
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
    let here = area_of(&w, w.hero());
    let p = object(&mut w, here, ObjectType::Placeable, "p", Vec3::ZERO);
    (w, p)
}

/// A world in explore with `n` placeables of the hero's area, each shown and on the client master's list, in order.
pub(super) fn shown_placeables(n: usize) -> (World, Vec<u32>) {
    let (mut w, first) = fading_world();
    let here = area_of(&w, w.hero());
    let mut ids = vec![first];
    for i in 1..n {
        ids.push(object(
            &mut w,
            here,
            ObjectType::Placeable,
            &format!("p{i}"),
            Vec3::ZERO,
        ));
    }
    ids.truncate(n);
    for &p in &ids {
        shown_at_once(&mut w, p, true);
        show(&mut w, p, true);
    }
    (w, ids)
}

/// A world in explore whose area has a controlled creature, as CreateObject needs one for its area (`CREATEOBJECT`
/// 0x00669550 makes nothing without): the world and that area.
pub(super) fn creating_world() -> (World, u32) {
    let mut w = bare_world();
    let here = area(&mut w, "area");
    let hero = object(&mut w, here, ObjectType::Creature, "hero", Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut functions(&mut w).game, hero, false);
    w.enter_mode(crate::gui::GameMode::Explore);
    (w, here)
}

/// The engine's `SetVisible(o, shown)` (`CCObject::SetVisible` 0x0069A950, a creature's own first), in a frame of no
/// millisecond.
pub(super) fn show(w: &mut World, o: u32, shown: bool) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, o, shown, 0.0, 0.0);
}

/// The band pass's `SetVisible(o, shown)` made in a frame of `seconds` (`LodManager::PutInBand` 0x006184E0).
pub(super) fn show_in_frame(w: &mut World, o: u32, shown: bool, seconds: f32) {
    crate::world::objects::scene::set_visible(
        &mut crate::scripting::delivery::functions(w).game,
        o,
        shown,
        seconds,
        seconds,
    );
}

/// The engine's `SetVisibilityTarget(o, shown)` (`CCObject::SetVisibilityTarget` 0x00695C00).
pub(super) fn fade_toward(w: &mut World, o: u32, shown: bool) {
    crate::world::objects::scene::set_visibility_target(w, o, shown);
}

/// A seconds' delta the render timer reads as `ms` whole milliseconds (`EC::ITimer::GetDeltaMilliseconds` 0x004CB240):
/// half a millisecond over, so a float's rounding cannot take it below.
pub(super) fn frame_of(ms: u32) -> f32 {
    ((f64::from(ms) + 0.5) / 1000.0) as f32
}

/// One client update of the fades in a frame of `ms` whole milliseconds, each a millisecond of game time too.
pub(super) fn fade_frame(w: &mut World, ms: u32) {
    fade_frame_of(w, frame_of(ms), frame_of(ms));
}

/// One client update of the fades in a frame of `seconds` of render time and `game_seconds` of game time
/// (`ClientAIMaster::Update` 0x0064A2D0 runs each listed object's `UpdateFade` 0x00695A90).
pub(super) fn fade_frame_of(w: &mut World, seconds: f32, game_seconds: f32) {
    crate::world::objects::scene::tick_scene(w, seconds, game_seconds);
}

/// Nobody controlled: the selection emptied, as before the hero joins (`CClientExoApp::GetControlledCreature` 0x005D5CC0
/// null).
pub(super) fn nobody_controlled(w: &mut World) {
    w.party_state_mut().selection.put(&[]);
}

/// `c`'s corpse fade as the decay last left it (`CCCreature::UpdateCorpseDecay` 0x006BC670), or none.
pub(super) fn corpse_faded_to(w: &mut World, c: u32, fade: Option<f32>) {
    w.creature_data_mut(c).decay.fade = fade;
}

/// The graphics detail level set in the options (`SetGraphicsDetailLevel` 0x00458EB0).
pub(super) fn graphics_detail(w: &mut World, level: i32) {
    w.interface_mut().creature_show_distance = crate::world::objects::scene::creature_show_distance(level);
}

/// `c` fighting `target` (its combat data's attack target), or no one.
pub(super) fn fighting(w: &mut World, c: u32, target: Option<u32>) {
    w.creature_data_mut(c).combat.set_attack_target(target);
}

/// The band pass's taking of the request `SetActive` made, as its frame does.
pub(super) fn band_pass_taken(w: &mut World) {
    w.forget_band_pass();
}

/// An object loaded inactive from its area's file (`CCObject::ReadFields` 0x0069AAD0's Active field).
pub(super) fn loaded_inactive(w: &mut World, o: u32) {
    w.set_loaded_active(o, false);
}

/// `o` held by the conversation running in the dialogue mode (`Conversation::HasParticipant`), or by a cutscene.
pub(super) fn held_by_scene(w: &mut World, o: u32, mode: crate::gui::GameMode) {
    w.game_mode_controller_mut().set_mode_for_test(mode);
    w.insert_scene_bound(o);
}

/// `o`'s alpha effects' scale (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94), as an alpha effect's apply leaves it.
pub(super) fn alpha_effects_scale(w: &mut World, o: u32, scale: f32) {
    w.model_state_mut(o).expect("the object").fade_scale = scale;
}

/// The controlled creature (`CClientExoApp::GetControlledCreature` 0x005D5CC0).
pub(super) fn controlled_creature(w: &World) -> u32 {
    crate::game::party::selection::controlled(w.party_state())
}

/// `o`'s alpha as the camera reads it (`CCObject::GetAppliedFade` 0x00695140, `CameraRig::GetObjectFade` 0x006C2550).
pub(super) fn alpha(w: &World, o: u32) -> f32 {
    crate::world::objects::scene::scene_alpha(w, o)
}

/// The alpha `o`'s fade goes toward (`CCObject::GetFadeTargetAlpha` 0x00695A60).
pub(super) fn fade_target(w: &World, o: u32) -> f32 {
    crate::world::objects::scene::get_fade_target_alpha(w, o)
}

/// Whether `o`'s model is in the host's scene.
pub(super) fn in_scene(w: &World, o: u32) -> bool {
    crate::world::objects::scene::in_scene(w, o)
}

/// Whether `o` is on the client master's shown list.
pub(super) fn client_listed(w: &World, o: u32) -> bool {
    crate::world::objects::scene::client_listed(w, o)
}

/// The client master's shown list, in its order, of `among` alone.
pub(super) fn shown_list(w: &World, among: &[u32]) -> Vec<u32> {
    w.visible_order()
        .iter()
        .copied()
        .filter(|o| among.contains(o))
        .collect()
}

/// Whether `o` is asked shown (its visible byte, `CCObject` +0x1AC).
pub(super) fn shown(w: &World, o: u32) -> bool {
    w.model_state(o).expect("the object").scene.shown()
}

/// Whether the host draws `o`'s model.
pub(super) fn drawn(w: &World, o: u32) -> bool {
    crate::world::objects::scene::drawn(w, o)
}

/// The game seconds `o` has spent out of the scene.
pub(super) fn time_away(w: &World, o: u32) -> f64 {
    crate::world::objects::scene::away(w, o)
}

/// `c`'s corpse fade, none for a creature drawn whole.
pub(super) fn corpse_fade(w: &World, c: u32) -> Option<f32> {
    crate::game::combat::decay::corpse_fade(w, c)
}

/// The scene-controlled list, the placeables of `loaded` having their models loaded (`CCObject::SetSceneControlled`
/// 0x00698E50).
pub(super) fn scene_controlled(w: &World, loaded: &[u32]) -> Vec<u32> {
    crate::world::objects::scene::scene_controlled_list(w, |id| loaded.contains(&id))
}

/// Whether the band pass placing `o` at `distance` from the camera shows it (`LodManager::PutInBand` 0x006184E0).
pub(super) fn shown_at(w: &World, o: u32, distance: f32) -> bool {
    crate::world::objects::scene::shown_at(w, o, distance)
}

/// Whether a band pass has been asked for and not yet taken.
pub(super) fn band_pass_asked(w: &World) -> bool {
    w.band_pass_asked()
}

/// The band the host is handed for `o`, none where none was.
pub(super) fn band(w: &World, o: u32) -> Option<i32> {
    crate::rendering::lod_band::band(w, o)
}

/// Whether the creature `o`'s effects were applied again or taken off since the last look, the mark cleared: the holder's
/// slot 0x34 (`CCCreature::MarkEffectsDirty` 0x0069EB30), which `ApplyAllEffects` (0x007A17D0) runs once whatever the
/// holder lists (0x007A16C5).
pub(super) fn effects_marked(w: &mut World, o: u32) -> bool {
    w.creature_mut(o)
        .is_some_and(|c| std::mem::replace(&mut c.timers.effects_dirty, false))
}

/// The changes of activity the host's pictures were told since the last look, taken from the pictures' stream: (object,
/// active).
pub(super) fn activity_told(w: &mut World) -> Vec<(u32, bool)> {
    w.visuals_mut()
        .take(|o| matches!(o, VisualOrder::Activity(_)))
        .into_iter()
        .filter_map(|o| match o {
            VisualOrder::Activity(a) => Some((a.object, a.active)),
            _ => None,
        })
        .collect()
}

/// The objects whose visual effects the host was asked to stop since the last look, taken: (object, gracefully).
pub(super) fn visuals_stopped(w: &mut World) -> Vec<(u32, bool)> {
    w.visuals_mut()
        .take(|o| matches!(o, VisualOrder::Removal(_)))
        .into_iter()
        .filter_map(|o| match o {
            VisualOrder::Removal(r) => Some((r.object, r.gracefully)),
            _ => None,
        })
        .collect()
}

/// The objects the host was told are destroyed since the last look, taken, in the order destroyed: their entities'
/// despawns.
pub(super) fn destroyed_told(w: &mut World) -> Vec<u32> {
    let despawned = w.despawned();
    w.forget_despawned();
    despawned
}

/// The clips the host was handed to play for an activation, since the last look, taken: (object, animation).
pub(super) fn activation_clips(w: &mut World) -> Vec<(u32, i32)> {
    w.take_told::<crate::animation::play::AppearClip>()
        .into_iter()
        .map(|c| (c.creature, c.row))
        .collect()
}

/// Whether `o` is active, its deactivation pending, and interactive (+0x420, +0x421, the interactive byte).
pub(super) fn activity(w: &World, o: u32) -> (bool, bool, bool) {
    let a = w.activity(o).expect("the object");
    (
        a.active,
        a.deactivating,
        w.standing(o).expect("the object").interaction.interactive,
    )
}

/// `o`'s commands, front first, as (kind, static).
pub(super) fn commands(w: &World, o: u32) -> Vec<(i32, bool)> {
    let x = w.orders(o).expect("the object");
    x.commands.iter().map(|c| (c.kind, c.is_static)).collect()
}

/// The front command of `o`'s queue, whole.
pub(super) fn front_command(w: &World, o: u32) -> crate::game::commands::CommandData {
    w.orders(o)
        .expect("the object")
        .commands
        .front()
        .cloned()
        .expect("a command")
}

/// A command of `kind` queued at the back of `o`'s list, static or not, as a script's AddCommand queues it.
pub(super) fn queued_command(w: &mut World, o: u32, kind: i32, is_static: bool) {
    let command = crate::game::commands::CommandData {
        kind,
        floats: vec![1.0],
        is_static,
        ..Default::default()
    };
    w.orders_mut(o).expect("the object").commands.push_back(command);
}

/// `o`'s effects, as (type, creator, duration type, its script ints, duration ms, elapsed ms), the invalidated left out.
pub(super) fn effects_of(w: &World, o: u32) -> Vec<(i32, u32, i32, Vec<i32>, i32, i32)> {
    w.effects(o)
        .expect("the object")
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| {
            (
                e.kind,
                e.creator,
                e.duration_type,
                e.script.ints().to_vec(),
                e.duration_ms,
                e.elapsed_ms,
            )
        })
        .collect()
}

/// `o`'s effect ids, the invalidated left out.
pub(super) fn effect_ids(w: &World, o: u32) -> Vec<i32> {
    w.effects(o)
        .expect("the object")
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect()
}

/// An effect `o` holds as an apply leaves it.
pub(super) fn holding_effect(w: &mut World, o: u32, effect: crate::game::effects::EffectData) {
    w.effects_mut(o).expect("the object").push(effect);
}

/// An effect whose animation (priority 998, a paralysis's) is the top one (`GetTopEffectAnimationPriority` 0x0079F270).
pub(super) fn animated_effect() -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        kind: 2,
        priority: 998,
        ..Default::default()
    }
}

/// A temporary grab of `ability` with an animation and a priority, effect `id` (`TYPE_GRABBED`): sync where the ability
/// has a row in the sync table.
pub(super) fn grab(id: i32, ability: i32) -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        id,
        kind: crate::game::sync::TYPE_GRABBED,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        ability,
        animation: 148,
        priority: 981,
        ..Default::default()
    }
}

/// The clips' lengths an activation's tests read: appearance any, row 648 4.1667 s (c_ragedemon.appr.ani), row 1 3.3 s.
pub(super) fn activation_clip_lengths() -> crate::test_support::Clips {
    crate::test_support::Clips::default()
        .length(crate::test_support::ANY, 648, 4.1667)
        .length(crate::test_support::ANY, 1, 3.3)
}

/// A script's SetObjectActive(o, active, animation, vfx), with [`activation_clip_lengths`] at hand, over an int 9 the test
/// left beneath: what the stack holds after.
pub(super) fn set_object_active(w: &mut World, o: u32, active: bool, animation: i32, vfx: i32) -> Vec<Value> {
    use crate::scripting::machine::{Machine, Op};
    let ops = vec![
        Op::Const(Value::Int(9)),
        Op::Const(Value::Int(vfx)),
        Op::Const(Value::Int(animation)),
        Op::Const(Value::Int(active.into())),
        Op::Const(Value::Object(o)),
        Op::Action {
            command: crate::scripting::commands::names::SET_OBJECT_ACTIVE,
            args: 4,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let data = activation_clip_lengths();
    let mut f = functions(w);
    f.game.tables = Some(&data);
    let mut machine = Machine::default();
    machine.run(&script, &mut f).expect("SetObjectActive runs");
    machine.stack().to_vec()
}

/// The object's own `SetActive(o, on)` (`CCObject::SetActive` 0x00698CD0) as the engine calls it, with `rows` as the
/// effects' tables where given.
pub(super) fn engine_set_active(w: &mut World, o: u32, on: bool, rows: Option<&crate::test_support::Tables>) {
    match rows {
        Some(rows) => {
            let mut f = functions(w);
            f.game.tables = Some(rows);
            crate::world::objects::script_commands::set_active(&mut f.game, o, on);
        }
        None => w.set_active(o, on),
    }
}

/// `o` with a deactivation pending (+0x421), as an animated SetObjectActive leaves it.
pub(super) fn deactivation_pending(w: &mut World, o: u32) {
    w.activity_mut(o).expect("the object").deactivating = true;
}

/// `o`'s AI level as stored, and the level `UpdateAILevel` would choose now.
pub(super) fn ai_levels(w: &World, o: u32) -> (i32, i32) {
    (
        crate::ai::ai_level::ai_level(w, o),
        crate::ai::ai_level::chosen_ai_level(w, o),
    )
}

/// `o`'s AI level stored as `level` by a script (`SetAILevel`), stale against what `UpdateAILevel` chooses.
pub(super) fn stale_ai_level(w: &mut World, o: u32, level: i32) {
    w.activity_mut(o).expect("the object").ai_level.level = level;
}

/// The deaths under way the effects manager holds, as (creature, killer, due).
pub(super) fn deaths_under_way(w: &World) -> Vec<(u32, u32, Option<f64>)> {
    w.deaths().dying.iter().map(|d| (d.creature, d.killer, d.due)).collect()
}

/// `creature`'s death by `killer` under way, due now, as a death effect's apply leaves it.
pub(super) fn dying(w: &mut World, creature: u32, killer: u32) {
    w.deaths_mut().dying.push(crate::world::state::death_effect::Dying {
        creature,
        killer,
        due: Some(0.0),
    });
}

/// `c` made an active member of the party (SetFollowerState(ACTIVE)).
pub(super) fn joins_party(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
}

/// A host for CreateObject: ground at 7 m everywhere, and the templates `wolf.utc` (tagged grey_wolf, script wolf_core),
/// `chest.utp` (all defaults) and `lever.utp` (tagged the_lever, script lever_script, plot 1, appearance 12).
pub(super) struct Templates;

impl crate::world::game::Data for Templates {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(GROUND_Z)
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        match resref {
            "wolf.utc" => Some(crate::world::game::ObjectTemplate {
                tag: "grey_wolf".into(),
                script: "wolf_core".into(),
                ..Default::default()
            }),
            "chest.utp" => Some(Default::default()),
            "lever.utp" => Some(crate::world::game::ObjectTemplate {
                tag: "the_lever".into(),
                script: "lever_script".into(),
                state: vec![("protection.plot", 1)],
                appearance: 12,
                ..Default::default()
            }),
            _ => None,
        }
    }
}

/// The ground's height [`Templates`] and [`Ground`] answer everywhere.
pub(super) const GROUND_Z: f32 = 7.0;

/// The script's object type bits CreateObject takes (script.ldf's `OBJECT_TYPE_CREATURE` 32, `OBJECT_TYPE_PLACEABLE`
/// 512, [`ObjectType::bit`]).
pub(super) const CREATURE_BIT: i32 = 32;
pub(super) const PLACEABLE_BIT: i32 = 512;

/// A location in `area` at (3, 4, 0) facing 90.
pub(super) fn spot(area: u32) -> crate::game::commands::Location {
    crate::game::commands::Location {
        area,
        position: Vec3::new(3.0, 4.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

/// The engine's CreateObject (`CREATEOBJECT` 0x00669550 through `CCArea::CreateObject` 0x00687830) of the type bits
/// `kind` from `template` at `at`, with `script` as its event script, active or not, and `no_perm_death`, `data` the host
/// (none: every template loads with defaults); the id made, or OBJECT_INVALID.
pub(super) fn create(
    w: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    made: Made<'_>,
    at: crate::game::commands::Location,
) -> u32 {
    let mut f = functions(w);
    f.game.tables = data;
    crate::world::objects::create::create_object(
        &mut f.game,
        made.kind,
        made.template,
        at,
        made.script,
        made.active,
        made.no_perm_death,
    )
}

/// What CreateObject is asked to make: the type bits, the template, the event script, active or not, and bNoPermDeath.
#[derive(Clone, Copy, Debug)]
pub(super) struct Made<'a> {
    pub(super) kind: i32,
    pub(super) template: &'a str,
    pub(super) script: &'a str,
    pub(super) active: bool,
    pub(super) no_perm_death: i32,
}

impl<'a> Made<'a> {
    /// `template` of the type bits `kind`, active, with no script given and bNoPermDeath clear.
    pub(super) fn of(kind: i32, template: &'a str) -> Self {
        Self {
            kind,
            template,
            script: "",
            active: true,
            no_perm_death: crate::scripting::commands::NO_PERM_DEATH_CLEAR,
        }
    }
}

/// `o`'s kind, tag, event script and appearance.
pub(super) fn made_as(w: &World, o: u32) -> (ObjectType, String, String, i32) {
    let x = w.get(o).expect("the object");
    let script = w.script_state(o).expect("the object").script.clone();
    let appearance = w.model_state(o).expect("the object").appearance;
    (x.kind, x.tag.clone(), script, appearance)
}

/// The number of objects the world holds.
pub(super) fn object_count(w: &World) -> usize {
    w.ids().len()
}

/// A host whose ground is at [`GROUND_Z`] everywhere and whose safe search for SetPosition finds (1, 1) on it within its
/// reach, or nothing; `asked` keeps where it was asked.
pub(super) struct Ground {
    pub(super) finds: bool,
    pub(super) asked: std::cell::RefCell<Vec<Vec3>>,
}

/// Where [`Ground`]'s safe search puts a creature.
pub(super) const SAFE_SPOT: Vec3 = Vec3::new(1.0, 1.0, GROUND_Z);

impl Ground {
    pub(super) fn finding(finds: bool) -> Self {
        Self {
            finds,
            asked: Default::default(),
        }
    }
}

impl crate::world::game::Data for Ground {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(GROUND_Z)
    }
    fn safe_location(&self, at: Vec3, reach: f32, _: &crate::world::placement::SafeProbe) -> Option<Option<Vec3>> {
        assert_eq!(reach, crate::world::objects::script_commands::SAFE_POSITION_REACH);
        self.asked.borrow_mut().push(at);
        Some(self.finds.then_some(SAFE_SPOT))
    }
}

/// A script's SetPosition(o, to, safe) (`SETPOSITION` 0x006554B0) with `host` as the host, over the cells `under` the
/// test left beneath: the run's result and the stack it leaves.
pub(super) fn set_position(w: &mut World, host: &Ground, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::machine::{Machine, Op};
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: crate::scripting::commands::names::SET_POSITION,
        args: 3,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut f = functions(w);
    f.game.tables = Some(host);
    let mut machine = Machine::default();
    let result = machine.run(&script, &mut f).map(|_| ()).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// The cells of SetPosition(o, to, safe), as a script pushes them (the safe flag first, the object on top).
pub(super) fn position_cells(o: u32, to: Vec3, safe: bool) -> Vec<Value> {
    vec![
        Value::Int(safe.into()),
        Value::Float(to.x),
        Value::Float(to.y),
        Value::Float(to.z),
        Value::Object(o),
    ]
}

/// `c` holding a root-motion clip, as a clip's play leaves it.
pub(super) fn holding_root_motion(w: &mut World, c: u32) {
    w.creature_data_mut(c).root_motion = crate::ai::movement::root_motion::holding_a_clip();
}

/// Whether `c` still holds its root-motion clip.
pub(super) fn holds_root_motion(w: &World, c: u32) -> bool {
    w.creature_data(c).root_motion.is_root_motion_clip_held()
}

/// `a` and `b` bound to each other by a sync, both rates running, `a`'s link naming `b`.
pub(super) fn synced(w: &mut World, a: u32, b: u32) {
    for (owner, other) in [(a, b), (b, a)] {
        let record = w.sync_align_mut(owner).unwrap().record_mut();
        record.creature = Some(other);
        record.rate = 1.0;
    }
    w.sync_align_mut(a).unwrap().partner = Some(b);
}

/// Whether `c`'s sync-align rate runs.
pub(super) fn sync_runs(w: &World, c: u32) -> bool {
    w.sync_rate_runs(c)
}

/// `c` with the party byte set (`CCCreature::InPartyByte` 0x0069F140), as joining a party leaves it.
pub(super) fn party_byte(w: &mut World, c: u32) {
    w.creature_data_mut(c).timers.party_byte = true;
}

/// The script's GetArea(o) (223), run by the hero.
pub(super) fn get_area(w: &mut World, o: u32) -> Value {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::GET_AREA,
        &[Value::Object(o)],
    )
    .pop()
    .expect("GetArea pushes one")
}

/// `o`'s area id (`CCObject` +0x254) set to `id`, as a load or a move writes it.
pub(super) fn area_id_names(w: &mut World, o: u32, id: u32) {
    w.put_in_area(o, id);
}

/// The script's IsDestroyable(o) (215) and SetDestroyable(o, value) (216), run by the hero.
pub(super) fn is_destroyable(w: &mut World, o: u32) -> Value {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::IS_DESTROYABLE,
        &[Value::Object(o)],
    )
    .pop()
    .expect("IsDestroyable pushes one")
}

pub(super) fn set_destroyable_to(w: &mut World, o: u32, value: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_DESTROYABLE,
        &[Value::Object(o), Value::Int(value)],
    );
}

/// Whether `o`'s destroy is pending (`CCObject` +0x2BD).
pub(super) fn destroy_pending(w: &World, o: u32) -> bool {
    w.activity(o).is_some_and(|x| x.destroy_pending)
}

/// An area of effect in `area`, attached to `owner` (its owner link, +0x118).
pub(super) fn attached_aoe(w: &mut World, area: u32, owner: u32) -> u32 {
    let a = object(w, area, ObjectType::AreaOfEffect, "aoe", Vec3::ZERO);
    w.aoe_mut(a).expect("its record").owner = owner;
    a
}

/// The owner an area of effect is attached to.
pub(super) fn owner_of(w: &World, a: u32) -> u32 {
    w.aoe(a).expect("its record").owner
}

/// The script's GetNameStrRef over `cell` (838), run by the hero above a 5 the test left beneath: the stack, or the
/// failure.
pub(super) fn get_name_strref(w: &mut World, cell: Value) -> Result<Vec<Value>, String> {
    use crate::scripting::machine::{Machine, Op};
    let ops = vec![
        Op::Const(Value::Int(5)),
        Op::Const(cell),
        Op::Action {
            command: crate::scripting::commands::names::GET_NAME_STRREF,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    let ran = machine.run(&script, &mut functions(w));
    ran.map(|_| machine.stack().to_vec()).map_err(|e| format!("{e:?}"))
}

/// The script's SetLocName(o, strref) (307), run by the hero.
pub(super) fn set_loc_name(w: &mut World, o: u32, strref: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_LOC_NAME,
        &[Value::Object(o), Value::Int(strref)],
    );
}

/// A script command run by `caller` over `cells` pushed as they are (the last on top) with `args` arguments: whether the
/// script went on, and the stack it leaves.
pub(super) fn run_cells(w: &mut World, caller: u32, command: u16, cells: &[Value], args: u8) -> (bool, Vec<Value>) {
    use crate::scripting::machine::Host;
    let mut machine = crate::scripting::machine::Machine::default();
    machine.caller = caller;
    for cell in cells {
        machine.push(cell.clone());
    }
    let ran = functions(w).call(&mut machine, command, args).is_ok();
    (ran, machine.stack().to_vec())
}

/// `o`'s group as perception reads it.
pub(super) fn group_of(w: &World, o: u32) -> i32 {
    crate::game::combat::perception::group(w, o)
}

/// `o` of `group` (its GroupId).
pub(super) fn in_group(w: &mut World, o: u32, group: i32) {
    w.standing_mut(o).expect("the object").allegiance.group = group;
}

/// Whether `a` is hostile to `b`, and to the group `group`.
pub(super) fn hostile(w: &World, a: u32, b: u32) -> bool {
    crate::game::combat::hostile_to(w, a, b)
}

pub(super) fn hostile_to_group(w: &World, group: i32, o: u32) -> bool {
    crate::game::combat::hostile_to_group(w, group, o)
}

/// A load's reading of `o`'s placement struct (`CCObject::LoadPlacementFromStruct` 0x00697B50): field 5's quaternion, or
/// none where the struct lacks it (the object's own rotation its default).
pub(super) fn placement_loaded(w: &mut World, o: u32, rotation: Option<crate::math::Quat>) {
    let x = w.place_mut(o).expect("the object");
    let q = rotation.unwrap_or(x.rotation);
    x.load_rotation(q);
}

/// A waypoint an area's load reads at `at` with the quaternion `rotation` (`CCArea::ReadFromSave`'s waypoints).
pub(super) fn loaded_waypoint(w: &mut World, area: u32, at: Vec3, rotation: crate::math::Quat) -> u32 {
    crate::world::area::add_waypoint(w, area, None, "wp", "wp", at, true, rotation)
}

/// `o`'s rotation as held (`CCObject` +0x140) and the rotation a save writes of it (`CCObject::SaveToStruct` 0x00697EE0).
pub(super) fn rotations(w: &World, o: u32) -> (crate::math::Quat, crate::math::Quat) {
    let x = w.get(o).expect("the object");
    let x_place = w.place(o).expect("the object");
    (x_place.rotation, x_place.saved_rotation(x, w.placeable(o)))
}

/// A placeable whose model never loaded (the no-model mark).
pub(super) fn modelless(w: &mut World, p: u32) {
    if let Some(h) = w.placeable_mut(p) {
        h.no_model = true;
    }
}

/// The facing a creature loaded with `rotation` takes (`CCObject` +0x130 from the quaternion's Y axis, 0x00698F7C).
pub(super) fn loaded_facing(rotation: crate::math::Quat) -> f32 {
    crate::world::state::object::place::Place::loaded_facing(rotation)
}

/// A local of `o` set by the engine: the ambient pattern a conversation's end restores (`restore_ambient`).
pub(super) fn ambient_restored(w: &mut World, o: u32) {
    assert!(crate::conversation::scene_objects::restore_ambient(w, o, 4));
}

/// `o`'s locals as a load reads `name` from its save (`ScriptVariableTable::ReadFromSave` 0x00705E90).
pub(super) fn local_loaded(w: &mut World, o: u32, name: &str, value: crate::world::state::script_variables::SavedVar) {
    w.script_state_mut(o)
        .expect("the object")
        .locals
        .read_from_save(name, value);
}

/// The world's id pools' last ids, pool 0 to 2.
pub(super) fn id_cursors(w: &World) -> [u32; 3] {
    w.id_cursors()
}

/// A load's reading of a pool's saved last id (`WorldDatabase::ReadFromSave` 0x004D5D00).
pub(super) fn pool_loaded(w: &mut World, pool: u32, last: u32) {
    w.load_id_pool(pool, last);
}

/// The pools a save writes, in order, as (pool, last id) (`WorldDatabase::WriteToSave` 0x004D5AD0).
pub(super) fn pools_written(w: &World) -> Vec<(u32, u32)> {
    w.world_database_write_to_save().into_iter().collect()
}

/// A waypoint made with the id `asked`, which may be OBJECT_INVALID.
pub(super) fn waypoint_asked(w: &mut World, asked: u32, tag: &str) -> u32 {
    let module = w.module();
    w.add_as(Some(asked), ObjectType::Waypoint, tag, tag, module, Vec3::ZERO)
}

/// The engine's GetGameObjectById (`CClientExoApp::GetGameObjectById` 0x005D5840): (id, kind) of what it finds.
pub(super) fn game_object(w: &World, id: u32) -> Option<(u32, ObjectType)> {
    w.get(id).map(|o| (o.id, o.kind))
}

// ---- The areas' set-ups ----

/// A module with two areas, "a" and "b", and the hero, alive and controlled, standing in "a": (world, hero, a, b), the
/// queue emptied.
pub(super) fn two_areas() -> (World, u32, u32, u32) {
    let (mut w, a) = world();
    let b = area(&mut w, "b");
    let hero = w.hero();
    w.set_dead_for_test(hero, false);
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
    w.take_due_for_test();
    (w, hero, a, b)
}

/// A module with one area and nobody in it (the hero in no area): (world, area).
pub(super) fn empty_area() -> (World, u32) {
    let mut w = bare_world();
    let a = area(&mut w, "a");
    (w, a)
}

/// An object of `kind` at `x` made in no area and then entering `area` (`CCArea::AddObject` 0x0068BF90's lists).
pub(super) fn joined(w: &mut World, area: u32, kind: ObjectType, x: f32) -> u32 {
    let id = object(
        w,
        crate::scripting::value::OBJECT_INVALID,
        kind,
        "o",
        Vec3::new(x, 0.0, 0.0),
    );
    w.put_in_area(id, area);
    id
}

/// `id` entering `area` (or leaving its own for `OBJECT_INVALID`), the area's lists following it.
pub(super) fn enter(w: &mut World, id: u32, area: u32) {
    w.put_in_area(id, area);
}

/// `id` leaving its area (`CCObject::RemoveFromArea` 0x00697060's lists).
pub(super) fn leave(w: &mut World, id: u32) {
    w.remove_object(id);
}

/// `id` moved along x to `x` (`CCObject::OnPositionChanged` 0x00697AE0).
pub(super) fn moved_to_x(w: &mut World, id: u32, x: f32) {
    w.place_mut(id).expect("the object").position.x = x;
}

/// The frame's keeping of every area's x list as it stands.
pub(super) fn x_lists_kept(w: &mut World) {
    w.carry_areas_by_x();
}

/// The script's SetLocation of `object` into `area` at `at` (`ScriptCommand::SETLOCATION` 0x0065B3B0 through the class's
/// SetLocation).
pub(super) fn script_moves(w: &mut World, object: u32, area: u32, at: Vec3) {
    crate::game::commands::script_commands::set_location(&mut functions(w).game, object, area, at, None);
}

/// `CCObject::SetLocation(area, at, mode)` (0x00696F90) called by the engine: mode 0 a move, 1 a forced re-add.
pub(super) fn set_location_in_mode(w: &mut World, object: u32, area: u32, at: Vec3, mode: i32) {
    crate::game::commands::script_commands::class_set_location(&mut functions(w).game, object, area, at, mode);
}

/// The area's x-sorted list (+0x690), of `among` alone where it is given.
pub(super) fn by_x(w: &World, area: u32, among: &[u32]) -> Vec<u32> {
    w.objects_by_x(area)
        .into_iter()
        .filter(|id| among.is_empty() || among.contains(id))
        .collect()
}

/// The area's static list (+0x660) in its order.
pub(super) fn statics(w: &World, area: u32) -> Vec<u32> {
    w.area_lists(area).map(|a| a.statics().to_vec()).unwrap_or_default()
}

/// The area's mobile list (+0x680) in its order.
pub(super) fn mobiles(w: &World, area: u32) -> Vec<u32> {
    w.mobile_objects(area).to_vec()
}

/// The area's creature list as GetCreaturesInAOE walks it (`CCAreaOfEffectObject::GetCreaturesInAOE`): an area of effect
/// made in `area` that each of `creatures` stands in, and the creatures it answers, in the list's order.
pub(super) fn creatures_listed(w: &mut World, area: u32, creatures: &[u32]) -> Vec<u32> {
    let aoe = object(w, area, ObjectType::AreaOfEffect, "aoe", Vec3::ZERO);
    w.insert_part(aoe, crate::game::combat::aoe::AoeData::default());
    for &c in creatures {
        w.creature_data_mut(c).regions.push(aoe);
    }
    crate::game::combat::aoe::creatures_in(w, aoe)
}

/// The script's SetTeamId(o, team) (command 806), run by the hero.
pub(super) fn set_team(w: &mut World, o: u32, team: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_TEAM_ID,
        &[Value::Object(o), Value::Int(team)],
    );
}

/// The script's GetTeam(team, kind) (command 808), run by the hero: the members it answers.
pub(super) fn team(w: &mut World, team: i32, kind: ObjectType) -> Vec<u32> {
    let hero = w.hero();
    let args = [Value::Int(team), Value::Int(kind.bit())];
    match call(w, hero, crate::scripting::commands::names::GET_TEAM, &args).as_slice() {
        [Value::Array(_, members)] => members.to_vec().iter().map(object_of).collect(),
        other => panic!("GetTeam answers one array, not {other:?}"),
    }
}

/// The object a cell holds.
pub(super) fn object_of(v: &Value) -> u32 {
    match v {
        Value::Object(o) => *o,
        v => panic!("a cell that is no object: {v:?}"),
    }
}

/// The objects of `area` nearest `at` of the kinds given, `count` asked, as the outward sweep over the area's x list finds
/// them (`CCArea::GetNearestObjectsToLocation` 0x00684DD0).
pub(super) fn nearest(w: &World, area: u32, at: Vec3, kinds: &[ObjectType], count: usize) -> Vec<u32> {
    let mask = kinds.iter().fold(0u32, |m, &k| m | k.bit() as u32);
    let info = |id: u32| {
        w.get(id)
            .zip(w.place(id))
            .map(|(o, place)| crate::world::area_index::Spatial {
                kind: o.kind.type_byte(),
                pos: place.position,
            })
    };
    crate::world::area_index::nearest_objects(&w.objects_by_x(area), at, mask, count, info, |id| {
        w.place(id).map(|o| o.position.x)
    })
}

/// The script's GetObjectByTag(tag, nth) (command 211), run by the hero.
pub(super) fn by_tag(w: &mut World, tag: &str, nth: i32) -> u32 {
    let hero = w.hero();
    object_of(
        &call(
            w,
            hero,
            crate::scripting::commands::names::GET_OBJECT_BY_TAG,
            &[text(tag), Value::Int(nth)],
        )[0],
    )
}

/// The script's SetTag(o, tag) (command 210), run by the hero.
pub(super) fn set_tag(w: &mut World, o: u32, tag: &str) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_TAG,
        &[Value::Object(o), text(tag)],
    );
}

/// `o`'s tag, as GetTag answers it.
pub(super) fn tag_of(w: &World, o: u32) -> String {
    w.get(o).expect("the object").tag.to_string()
}

/// `o` of the character type `t` (`CCCreature` +0x7C4: 1 the hero's); an object of another class has none.
pub(super) fn of_char_type(w: &mut World, o: u32, t: i32) {
    if let Some(c) = w.creature_mut(o) {
        c.profile.char_type = t;
    }
}

/// A script command of one object argument run by `caller`: the one cell it answers.
pub(super) fn ask_of(w: &mut World, caller: u32, command: u16, o: u32) -> Value {
    call(w, caller, command, &[Value::Object(o)])[0].clone()
}

/// The engine's `CCModule::GetObjectIdByTag(tag, type, skip)` (0x005FF580).
pub(super) fn id_by_tag(w: &World, tag: &str, kind: ObjectType, skip: usize) -> Option<u32> {
    w.get_object_id_by_tag(tag, kind, skip)
}

/// The engine's `CCModule::GetWaypointIdByTag(tag)` (0x005FF890).
pub(super) fn waypoint_by_tag(w: &World, tag: &str) -> Option<u32> {
    w.get_waypoint_id_by_tag(tag)
}

/// The script's DoAreaTransition(area, waypoint) (command 745), run by the hero: its answer.
pub(super) fn do_area_transition(w: &mut World, area_tag: &str, waypoint: &str) -> Value {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::DO_AREA_TRANSITION,
        &[text(area_tag), text(waypoint)],
    )[0]
    .clone()
}

/// The module's area lists, each area tag with the list `list` holding it, as the campaign's lists give them.
pub(super) fn area_lists(w: &mut World, tags: &[&str], list: &str) {
    w.set_area_lists(tags.iter().map(|t| (t.to_string(), list.to_string())));
}

/// The transition the loading mode was asked for, as (area tag, waypoint tag).
pub(super) fn transition_asked(w: &World) -> Option<(String, String)> {
    w.transition_asked()
}

/// The module's load (`CCModule::Load` 0x00605430), a saved game's or a new one's: the event it answers to run at once.
pub(super) fn module_loads(w: &mut World, from_save: bool) -> crate::scripting::events::EventData {
    crate::world::area::send_module_events(w, from_save)
}

/// The module's stage names as `CCModule::Load` (0x00605430) leaves them after its GETCHARSTAGE, from the stage area and
/// party picker table `given` (as SetPartyPickerStage gives them): (area, table).
pub(super) fn stage_names(given: (&str, &str)) -> (String, String) {
    let mut w = bare_world();
    w.interface_mut().party_picker_area = given.0.into();
    w.interface_mut().party_picker_table = given.1.into();
    crate::world::area::default_char_stage_names(&mut w);
    (
        w.interface().party_picker_area.clone(),
        w.interface().party_picker_table.clone(),
    )
}

/// The events due now, taken, as (to whom, kind, creator, target).
pub(super) fn due_with_targets(w: &mut World) -> Vec<(u32, i32, u32, u32)> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| (to, q.event.kind, q.event.creator, q.event.target))
        .collect()
}

/// The controlled creature's area's load come to its steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0), the events
/// each step raises queued to the area as the queue hands them on, the world map's POSTTRANSITION delivered at once.
pub(super) fn area_load_steps(w: &mut World, saved: bool) {
    crate::world::area::area_load_steps(w, saved, &mut crate::world::area::queue_handed_on);
}

/// An area transition's load come to its steps: the loading mode entered for a transition's request (kind 7), what that
/// queued taken off, the hero controlled in the area and one more creature beside it: (world, hero, other, area).
pub(super) fn at_the_load_steps() -> (World, u32, u32, u32) {
    /// `GameModeLoadingData`'s request kind for an area transition (`ForScript_DoAreaTransition` 0x00600A40).
    const TRANSITION_REQUEST: i32 = 7;
    let (mut w, hero, area, _) = two_areas();
    let other = object(&mut w, area, ObjectType::Creature, "a", Vec3::ZERO);
    w.begin_loading(TRANSITION_REQUEST);
    due(&mut w);
    (w, hero, other, area)
}

/// The area's AREALOAD_SPECIAL as `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0) makes it, handed to the area.
pub(super) fn area_load_special(w: &mut World, area: u32, saved: bool) {
    let event = crate::world::area::area_load_special_event(w, saved);
    crate::world::area::queue_handed_on(w, area, event);
}

/// A script named `name` that only returns, for a test that asks which scripts ran.
pub(super) fn returning(name: &str) -> Arc<Script> {
    Arc::new(Script::assemble(name, vec![crate::scripting::machine::Op::Retn]))
}

/// Scripts that answer `script` for every name.
pub(super) struct Every(pub(super) Arc<Script>);

impl Scripts for Every {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        Some(self.0.clone())
    }
}

/// The AI master's drain over `scripts` and `data`: the (object, event) of every script run, in order.
pub(super) fn ran(
    w: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<(u32, i32)> {
    crate::scripting::events::dispatch(w, scripts, data)
        .ran
        .iter()
        .map(|r| (r.1, r.2))
        .collect()
}

/// The data of a test whose add-ins give one area-list script, `list_script`, for event 0x50.
pub(super) struct OneListScript;

impl crate::world::game::Data for OneListScript {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        vec![(LIST_SCRIPT_EVENT, "any".into(), "list_script".into())]
    }
}

/// The event an area list's add-in script is run with.
pub(super) const LIST_SCRIPT_EVENT: i32 = 0x50;

/// A module whose list "l" holds the areas "a" and "b", in that order, nothing of it built.
pub(super) fn list_of_two() -> World {
    let mut w = bare_world();
    let entries = [("a", "l"), ("b", "l")];
    w.module_lists_mut().list_order = crate::world::transition::ListOrder(
        entries
            .iter()
            .map(|(a, l)| crate::world::transition::ListEntry::read(a, l, None))
            .collect(),
    );
    w.set_area_lists(entries.iter().map(|(a, l)| (a.to_string(), l.to_string())));
    w.take_due_for_test();
    w
}

/// What one area's read makes, in `CCArea::ReadFromSave`'s order (0x006882C0): a waypoint and a trigger entering as they
/// are read (the trigger's SetLocation with its SPAWN), a placeable and a creature made to wait; the restored ones marked
/// spawned. Answers the area and its (waypoint, trigger, placeable, creature).
pub(super) fn read_area(w: &mut World, tag: &str, restored: bool) -> (u32, [u32; 4]) {
    let area = crate::world::area::add_area_object(w, None, tag, "", Default::default(), None);
    let waypoint = object(w, area, ObjectType::Waypoint, "wp", Vec3::new(4.0, 0.0, 0.0));
    let trigger = object(w, area, ObjectType::Trigger, "t", Vec3::new(3.0, 0.0, 0.0));
    let placeable = w.add_waiting(None, ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
    let creature = w.add_waiting(None, ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
    for id in [trigger, placeable, creature] {
        w.script_state_mut(id).expect("the object").disabled_events.clear();
        if restored {
            w.mark_spawned(id);
        }
    }
    w.add_to_area(trigger);
    (area, [waypoint, trigger, placeable, creature])
}

/// The objects of `areas` made and waiting for their models entering their areas (`CCArea::AddWaitingObjects` 0x0067F420).
pub(super) fn waiting_enter(w: &mut World, areas: &[u32]) {
    w.enter_waiting_objects(areas, &crate::game::NoTables);
}

/// The ids the SPAWN events due now go to, in the queue's order.
pub(super) fn spawns(w: &mut World) -> Vec<u32> {
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == crate::scripting::events::SPAWN)
        .map(|(to, _)| to)
        .collect()
}

/// An object of `kind` made in no area with its events all switched on, restored from a save (`restored`) or made fresh.
pub(super) fn unplaced(w: &mut World, kind: ObjectType, restored: bool) -> u32 {
    let id = object(w, crate::scripting::value::OBJECT_INVALID, kind, "p", Vec3::ZERO);
    w.script_state_mut(id).expect("the object").disabled_events.clear();
    if restored {
        w.mark_spawned(id);
    }
    id
}

/// A creature at `at` in `area` whose orientation vector (`CCObject` +0x130) is `facing`.
pub(super) fn facer(w: &mut World, area: u32, at: Vec3, facing: Vec3) -> u32 {
    let c = creature(w, area, "c", at);
    w.place_mut(c).expect("the creature").orientation = facing;
    c
}

/// `o`'s orientation vector set behind any script's back, as a load leaves it.
pub(super) fn orient(w: &mut World, o: u32, v: Vec3) {
    w.place_mut(o).expect("the object").orientation = v;
}

/// `o`'s orientation vector as it is held (`CCObject` +0x130).
pub(super) fn orientation_of(w: &World, o: u32) -> Vec3 {
    w.place(o).expect("the object").orientation
}

/// The engine facing `o` holds, in degrees.
pub(super) fn facing_of(w: &World, o: u32) -> f32 {
    w.place(o).expect("the object").facing()
}

/// The script's GetAngleBetweenObjects(a, b), run by `a`.
pub(super) fn angle_between(w: &mut World, a: u32, b: u32) -> f32 {
    let args = [Value::Object(a), Value::Object(b)];
    match call(
        w,
        a,
        crate::scripting::commands::names::GET_ANGLE_BETWEEN_OBJECTS,
        &args,
    )[..]
    {
        [Value::Float(f)] => f,
        ref other => panic!("{other:?}"),
    }
}

/// The script's GetOrientation(o), run by `caller`: the vector it pushes.
pub(super) fn get_orientation(w: &mut World, caller: u32, o: u32) -> Vec<Value> {
    call(
        w,
        caller,
        crate::scripting::commands::names::GET_ORIENTATION,
        &[Value::Object(o)],
    )
}

/// A command of (object, vector) run by `o` as a script's ACTION runs it: the vector one argument of three floats, x pushed
/// first, the object on top.
pub(super) fn with_vector(w: &mut World, o: u32, command: u16, v: Vec3) {
    let mut ops: Vec<Op> = v.to_array().iter().map(|&c| Op::Const(Value::Float(c))).collect();
    ops.push(Op::Const(Value::Object(o)));
    ops.push(Op::Action { command, args: 2 });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = o;
    machine.run(&script, &mut functions(w)).expect("the command runs");
}

/// Whether two vectors agree within [`NEAR`] in each axis.
pub(super) fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() < NEAR && d.y.abs() < NEAR && d.z.abs() < NEAR
}

/// The tolerance of a unit vector's float arithmetic: a few units in the last place.
pub(super) const NEAR: f32 = 1e-5;

/// The script's SetFacingObject(facer, target[, invert]) (command 24), run by the facer.
pub(super) fn set_facing_object(w: &mut World, facer: u32, target: u32, invert: Option<i32>) {
    let mut cells = vec![Value::Object(facer), Value::Object(target)];
    cells.extend(invert.map(Value::Int));
    call(w, facer, crate::scripting::commands::names::SET_FACING_OBJECT, &cells);
}

/// The script's GetObjectsInArea(area[, tag]) (command 707), run by `caller`: the objects of the array it answers.
pub(super) fn objects_in_area(w: &mut World, caller: u32, area: u32, tag: Option<&str>) -> Vec<u32> {
    let mut cells = vec![Value::Object(area)];
    cells.extend(tag.map(text));
    match call(
        w,
        caller,
        crate::scripting::commands::names::GET_OBJECTS_IN_AREA,
        &cells,
    )
    .as_slice()
    {
        [Value::Array(_, members)] => members.to_vec().iter().map(object_of).collect(),
        other => panic!("GetObjectsInArea answers one array, not {other:?}"),
    }
}

/// A location command of (location, value) run by `caller`: the location it pushes, read back.
pub(super) fn location_with(w: &mut World, caller: u32, command: u16, l: Location, value: &[Value]) -> Location {
    let cell = crate::game::commands::script_commands::location_value(l);
    let mut cells = vec![cell];
    cells.extend(value.iter().cloned());
    let args = 2;
    let made = call_counted(w, caller, command, &cells, args);
    location_of(&made[0])
}

/// The object table's id pools as a new world's database makes them (`WorldDatabase::CreateIdPools` 0x004D59A0).
pub(super) fn fresh_ids() -> crate::world::area_index::WorldIds {
    crate::world::area_index::WorldIds::default()
}

/// The id pools with each pool's cursor read from a save as `cursors` gives it.
pub(super) fn ids_at(cursors: [u32; 3]) -> crate::world::area_index::WorldIds {
    let mut ids = fresh_ids();
    for (pool, cursor) in (0u32..).zip(cursors) {
        ids.load(pool, cursor);
    }
    ids
}

/// One pool of ids from `base` below `limit`, its cursor at `cursor` (a save's), not wrapped.
pub(super) fn pool(base: u32, limit: u32, cursor: u32) -> crate::world::area_index::IdPool {
    let mut p = crate::world::area_index::IdPool::new(base, limit);
    p.load(cursor);
    p
}

/// A pool from `base` below `limit` that has given its last id and wrapped to base - 1 (handing that one out).
pub(super) fn wrapped_pool(base: u32, limit: u32) -> crate::world::area_index::IdPool {
    let mut p = pool(base, limit, limit - 1);
    assert_eq!(p.take_next(|_| false), Some(base - 1));
    p
}

/// A VarTable entry's `Type` for a string (`ScriptVariableTable::ReadFromGff3` 0x00704240's case 3, 0x0070448A).
pub(super) const STRING_TEXT: u8 = 3;
/// A VarTable entry's `Type` for a resource (case 12).
pub(super) const RESOURCE_TEXT: u8 = crate::world::area::RESOURCE_TEXT;

/// A VarTable's entries: ints, floats, and texts with their type.
pub(super) type VarTable<'a> = (&'a [(&'a str, i64)], &'a [(&'a str, f32)], &'a [(&'a str, u8, &'a str)]);

/// `locals` with `table` read over them (`ScriptVariableTable::ReadFromGff3` 0x00704240), the changed byte set as `changed`
/// asks (an instance's 1, an area's own 0).
pub(super) fn read_vartable(
    locals: &mut crate::world::state::script_variables::Locals,
    table: VarTable<'_>,
    changed: bool,
) {
    let ints: Vec<(String, i64)> = table.0.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let floats: Vec<(String, f32)> = table.1.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let texts: Vec<(String, u8, String)> = table
        .2
        .iter()
        .map(|&(n, t, v)| (n.to_owned(), t, v.to_owned()))
        .collect();
    crate::world::area::set_vars(locals, &ints, &floats, &texts, changed);
}

/// An area's variables as its object is made with them: its file's VarTable and its AREA_ID.
pub(super) fn area_locals(table: VarTable<'_>, area_id: Option<i32>) -> crate::world::state::script_variables::Locals {
    let ints: Vec<(String, i64)> = table.0.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let floats: Vec<(String, f32)> = table.1.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let texts: Vec<(String, u8, String)> = table
        .2
        .iter()
        .map(|&(n, t, v)| (n.to_owned(), t, v.to_owned()))
        .collect();
    crate::world::area::declared_locals(&ints, &floats, &texts, area_id)
}

/// What a save writes of `locals` (`ScriptVariableTable::WriteToSave` 0x00705A70).
pub(super) fn saved_locals(
    locals: &crate::world::state::script_variables::Locals,
) -> Vec<(String, crate::world::state::script_variables::SavedVar)> {
    locals.write_to_save()
}

/// An instance's own values in an `.are` as the engine reads them over its template's: the state they give.
pub(super) fn instance_values(
    values: &crate::world::area::InstanceValues,
    kind: ObjectType,
) -> Vec<(&'static str, i32)> {
    crate::world::area::instance_state(values, kind)
}

/// Of an instance's object block (`CCObject::ReadFields` 0x0069AAD0), the fields it has.
pub(super) fn instance() -> crate::world::area::InstanceReactions {
    crate::world::area::InstanceReactions::default()
}

/// `o` read from its area instance's object block (`CCObject::ReadFields` 0x0069AAD0) over what it holds.
pub(super) fn read_instance(w: &mut World, o: u32, block: &crate::world::area::InstanceReactions) {
    w.read_instance_reactions(o, block);
}

/// `o` as its template's load leaves it: its script, plot flag, group, a switched-off event and its dialog.
pub(super) fn from_template(w: &mut World, o: u32, script: &str, group: i32, off: i32, dialog: &str) {
    let state = w.script_state_mut(o).expect("the object");
    state.script = script.into();
    state.disabled_events.insert(off);
    let standing = w.standing_mut(o).expect("the object");
    standing.protection.plot = true;
    standing.allegiance.group = group;
    w.get_mut(o).expect("the object").dialog.conversation = dialog.into();
}

/// An object's state value under `key` (its records', else its activity's), as the script command that reads it
/// answers.
pub(super) fn state_of(w: &World, o: u32, key: &str) -> Option<i32> {
    assert!(w.get(o).is_some(), "the object");
    let activity = || w.activity(o).and_then(|a| a.field(key));
    w.object_field(o, key).or_else(activity).and_then(|v| v.word())
}

/// An object's event script.
pub(super) fn script_of(w: &World, o: u32) -> String {
    w.script_state(o).expect("the object").script.to_string()
}

/// The ids listening to `o`'s events of `kind`, in their order.
pub(super) fn listeners(w: &World, o: u32, kind: i32) -> Vec<u32> {
    w.listeners_of(o, kind).to_vec()
}

/// `o`'s events of `kind` switched off or on behind any script's back, as its template or a save leaves them.
pub(super) fn switch_event(w: &mut World, o: u32, kind: i32, off: bool) {
    let events = &mut w.script_state_mut(o).expect("the object").disabled_events;
    if off {
        events.insert(kind);
    } else {
        events.remove(&kind);
    }
}

/// The event types `o` has switched off, in ascending order.
pub(super) fn events_switched_off(w: &World, o: u32) -> Vec<i32> {
    let mut off: Vec<i32> = w
        .script_state(o)
        .expect("the object")
        .disabled_events
        .iter()
        .copied()
        .collect();
    off.sort_unstable();
    off
}

/// `area` made part of the area list `list`, as the list's read leaves it.
pub(super) fn in_list_named(w: &mut World, area: u32, list: &str) {
    w.get_mut(area).expect("the area").list = list.into();
}

/// `o`'s dialog (its conversation's name), if it has one.
pub(super) fn dialog_of(w: &World, o: u32) -> Option<String> {
    Some(w.get(o).expect("the object").dialog.conversation.clone())
}

/// Whether `o` may be destroyed (its destroyable byte).
pub(super) fn destroyable(w: &World, o: u32) -> bool {
    assert!(w.get(o).is_some(), "the object");
    w.destroyable(o)
}

/// `o`'s AI level held at `level`, locked or not, as its template or an earlier read left it.
pub(super) fn ai_level_held(w: &mut World, o: u32, level: i32, locked: bool) {
    let held = &mut w.activity_mut(o).expect("the object").ai_level;
    held.level = level;
    if locked {
        held.lock = true;
    }
}

/// `o`'s template, the resource GetResRef answers.
pub(super) fn resref_of(w: &World, o: u32) -> String {
    w.get(o).expect("the object").resref.to_string()
}

/// Whether `o` has events of `kind` switched off.
pub(super) fn switched_off(w: &World, o: u32, kind: i32) -> bool {
    w.script_state(o).expect("the object").disabled_events.contains(&kind)
}

/// `o`'s AI level, and whether it is locked.
pub(super) fn ai_level(w: &World, o: u32) -> (i32, bool) {
    (
        crate::ai::ai_level::ai_level(w, o),
        w.activity(o).expect("the object").ai_level.lock,
    )
}

// The places' set-ups and readers, moved with the command chain's places requirements.

/// Fixture: an id no object has.
pub(super) const MISSING: u32 = 0x0012_3456;
/// Fixture: the place a test's move puts its object.
pub(super) const GIVEN: Vec3 = Vec3::new(1.0, 2.0, 0.0);

/// The objects of a test of places: a creature `c` in `area`, a second area `there`, a placeable, a world map and a pin
/// in `area`, three creatures `l` that listen, and a party object.
pub(super) struct Places {
    pub(super) w: World,
    pub(super) c: u32,
    pub(super) area: u32,
    pub(super) there: u32,
    pub(super) placeable: u32,
    pub(super) l: [u32; 3],
}

/// Who a case row names, made an id by [`Places::id`].
#[derive(Clone, Copy, Debug)]
pub(super) enum Who {
    C,
    Area,
    There,
    Module,
    Party,
    Placeable,
    L0,
    Missing,
    Invalid,
}

pub(super) fn places() -> Places {
    let mut w = bare_world();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    w.add(ObjectType::MapPatch, "pin", "pin", area, Vec3::ZERO);
    let l = [0, 1, 2].map(|i| w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO));
    w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    Places {
        w,
        c,
        area,
        there,
        placeable,
        l,
    }
}

impl Places {
    pub(super) fn id(&self, who: Who) -> u32 {
        match who {
            Who::C => self.c,
            Who::Area => self.area,
            Who::There => self.there,
            Who::Module => self.w.module(),
            Who::Party => self.w.party(),
            Who::Placeable => self.placeable,
            Who::L0 => self.l[0],
            Who::Missing => MISSING,
            Who::Invalid => OBJECT_INVALID,
        }
    }

    /// One script command run by `c`: what it left on the stack.
    pub(super) fn cmd(&mut self, command: u16, args: &[Value]) -> Vec<Value> {
        call(&mut self.w, self.c, command, args)
    }

    /// A location kept for a script.
    pub(super) fn keep(&mut self, l: Location) -> Value {
        crate::game::commands::script_commands::location_value(l)
    }
}

/// The location a script value holds.
pub(super) fn location_of(v: &Value) -> Location {
    match v {
        Value::Engine(Engine {
            kind: LOCATION,
            data: id,
        }) => match id.as_deref() {
            Some(EngineData::Location(l)) => *l,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// A script that pushes `cells` (the last pushed on top) and calls `command` with `args` arguments, run by `caller`:
/// whether it ran without an error, and the stack it left.
pub(super) fn run(w: &mut World, caller: u32, command: u16, args: u8, cells: &[Value]) -> (bool, Vec<Value>) {
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("places", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let ok = machine.run(&script, &mut functions(w)).is_ok();
    (ok, machine.stack().to_vec())
}

/// `Location(area, position, facing)` run by a script for `caller`: the stack it leaves.
pub(super) fn location_command(w: &mut World, caller: u32, area: u32, position: Vec3, facing: f32) -> Vec<Value> {
    let cells = [F(facing), F(position.x), F(position.y), F(position.z), O(area)];
    let (ok, stack) = run(w, caller, LOCATION_COMMAND, 3, &cells);
    assert!(ok, "{stack:?}");
    stack
}

/// The degrees `Vector3::ToAngle` (0x004EE570) gives for an arctangent of `radians`: the float times the exe's degrees
/// per radian (the double at 0x00AF0E50), rounded to a float; a quarter turn is 90.00008.
pub(super) fn exe_degrees(radians: f32) -> f32 {
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// The degrees ToAngle gives for an arctangent of `turns_of_pi` times pi.
pub(super) fn bearing(turns_of_pi: f64) -> f32 {
    exe_degrees((turns_of_pi * std::f64::consts::PI) as f32)
}

/// The orientation the script command Location makes from a script facing (`FromAngle` with its y negated, 0x0065ADBA).
pub(super) fn script_vector(facing: f32) -> Vec3 {
    let v = Vec3::from_angle(facing);
    Vec3::new(v.x, -v.y, v.z)
}

/// A location in no area at the origin whose orientation vector is `v`, kept as it is.
pub(super) fn oriented(v: Vec3) -> Location {
    Location {
        area: OBJECT_INVALID,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: Some(v),
    }
}

/// A location in `area` at `position` held by its engine facing alone.
pub(super) fn faced(area: u32, position: Vec3, facing: f32) -> Location {
    Location {
        area,
        position,
        facing,
        orientation: None,
    }
}

/// The one float a script command pushed.
pub(super) fn float(stack: &[Value]) -> f32 {
    match stack {
        [F(f)] => *f,
        other => panic!("{other:?}"),
    }
}

/// `(x, y, z)` as a script command pushes a vector.
pub(super) fn floats(v: Vec3) -> Vec<Value> {
    vec![F(v.x), F(v.y), F(v.z)]
}

/// The hero, controlled, put in an area of its own `here`, with a second area `there`: (world, hero, here, there).
pub(super) fn controlled_in_area() -> (World, u32, u32, u32) {
    let mut w = bare_world();
    let c = w.hero();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(c, here);
    (w, c, here, there)
}

/// The class's SetLocation of `object` (`CCObject::SetLocation` 0x00696F90 and the class's own) with the mode given.
pub(super) fn class_set_location(w: &mut World, object: u32, area: u32, at: Vec3, mode: i32) {
    set_location_in_mode(w, object, area, at, mode);
}

/// What GetFacing(c, mirror) pushes for a creature whose orientation is `v`.
pub(super) fn get_facing_of(v: Vec3, mirror: i32) -> f32 {
    let mut p = places();
    let c = p.c;
    p.w.place_mut(c).unwrap().orientation = v;
    float(&p.cmd(GET_FACING, &[O(c), I(mirror)]))
}

/// What an inactive creature's orientation is after SetFacing(c, facing, mirror), which stores the direction as it is.
pub(super) fn set_facing_stored(facing: f32, mirror: i32) -> Vec3 {
    let mut p = places();
    let c = p.c;
    p.w.activity_mut(c).unwrap().active = false;
    assert_eq!(p.cmd(SET_FACING, &[O(c), F(facing), I(mirror)]), [], "nothing pushed");
    p.w.place(c).unwrap().orientation
}

/// Who a row of `CCObject::SetLocation` moves.
#[derive(Clone, Copy, Debug)]
pub(super) enum Mover {
    /// The controlled creature.
    Hero,
    /// Another creature of the area.
    Creature,
    /// A placeable of the area.
    Placeable,
}

/// Where a row of `CCObject::SetLocation` sends its object: its own area, the other, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum To {
    Here,
    There,
    Nowhere,
}

/// The object a row's [`Mover`] names in [`controlled_in_area`]'s world: the hero, or one made in `here` for the row.
pub(super) fn mover(w: &mut World, mover: Mover, hero: u32, here: u32) -> u32 {
    match mover {
        Mover::Hero => hero,
        Mover::Creature => object(w, here, ObjectType::Creature, "d", Vec3::ZERO),
        Mover::Placeable => object(w, here, ObjectType::Placeable, "p", Vec3::ZERO),
    }
}

/// The area a row's [`To`] names.
pub(super) fn to_area(to: To, here: u32, there: u32) -> u32 {
    match to {
        To::Here => here,
        To::There => there,
        To::Nowhere => OBJECT_INVALID,
    }
}

/// `o` put at `at` behind any script's back, as a load leaves it.
pub(super) fn stand_at(w: &mut World, o: u32, at: Vec3) {
    w.place_mut(o).expect("the object").position = at;
}

/// `id`'s area, position and orientation vector, if it is an object of the world.
pub(super) fn place_of(w: &World, id: u32) -> Option<(u32, Vec3, Vec3)> {
    w.place(id).map(|o| (o.area, o.position, o.orientation))
}

/// `id`'s orientation vector, if it is an object of the world.
pub(super) fn held_vector(w: &World, id: u32) -> Option<Vec3> {
    w.place(id).map(|o| o.orientation)
}

/// Whether `o` is in `area`'s scene (the creatures the area's scene holds).
pub(super) fn in_area_scene(w: &World, area: u32, o: u32) -> bool {
    w.scene_creatures.of(area).contains(&o)
}

/// The objects the host has been told were placed since the last look, in the order of their ids, taken.
pub(super) fn told_placed(w: &mut World) -> Vec<u32> {
    w.take_placed()
}

// ---- The transitions', rooms', pools' and creature tree's set-ups ----

/// The layout of rooms 1, 2 and 3, each seeing the others; 1 and 2 joined, 2 and 3 joined, and with `round`, 1 and 3 joined
/// too.
pub(super) fn three_rooms(round: bool) -> crate::world::rooms::RoomVisibility {
    use std::collections::HashMap;
    let sees = HashMap::from([(1, vec![2, 3]), (2, vec![1, 3]), (3, vec![1, 2])]);
    let connects = if round {
        HashMap::from([(1, vec![2, 3]), (2, vec![1, 3]), (3, vec![2, 1])])
    } else {
        HashMap::from([(1, vec![2]), (2, vec![1, 3]), (3, vec![2])])
    };
    crate::world::rooms::RoomVisibility::for_level("level".into(), sees, connects)
}

/// A door's state table (`placeable_states`): state [`OPEN`], and state [`SHUT`], which blocks sight (BlockVis, the row's
/// last cell).
pub(super) struct Doors;

impl crate::world::game::Data for Doors {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
        match state {
            OPEN => Some([0; 7]),
            SHUT => Some([0, 0, 0, 0, 0, 0, 1]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(2)
    }
}

/// The door's open state and its shut one.
pub(super) const OPEN: i32 = 0;
pub(super) const SHUT: i32 = 1;

/// A door between rooms 2 and 3 of `area`, standing in `state`, made by the area's read and entered with its placeables.
pub(super) fn door(w: &mut World, area: u32, state: i32) -> u32 {
    let id = w.add_waiting(None, ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.model_state_mut(id).unwrap().appearance = 1;
    w.get_mut(id).expect("the door");
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_1 = 2;
    }
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_2 = 3;
    }
    w.placeable_mut(id).expect("a placeable's").load(state);
    w.enter_waiting_objects(&[area], &Doors);
    id
}

/// One frame of the area's rooms (`CCArea::Update` 0x0068AF30): the seen states worked out where due, then each room's fade
/// stepped by `dt` (`CRoom::UpdateDarkness` 0x005D2DF0). Whether the states were worked out.
pub(super) fn rooms_frame(
    w: &mut World,
    area: u32,
    rooms: &mut crate::world::rooms::RoomVisibility,
    party: &[i32],
    dt: f32,
) -> bool {
    let worked = w.update_area_rooms(area, rooms, party, false, &Doors).is_some();
    rooms.advance_fades(dt);
    worked
}

/// The seen state of rooms 1, 2 and 3.
pub(super) fn seen_states(rooms: &crate::world::rooms::RoomVisibility) -> [Option<crate::world::rooms::RoomSeen>; 3] {
    [1, 2, 3].map(|room| rooms.state_of(room))
}

/// `door`'s state set by the script command SetPlaceableState (`CCPlaceable::ForScript_SetPlaceableState`).
pub(super) fn set_door_state(w: &mut World, door: u32, state: i32) {
    let mut f = functions(w);
    f.game.tables = Some(&Doors);
    f.for_script_set_placeable_state(door, state, false);
}

/// `id` active or not, set behind its area's back (no script command, no event).
pub(super) fn active_byte(w: &mut World, id: u32, active: bool) {
    w.activity_mut(id).expect("the object").active = active;
}

/// The campaign's area lists as the module reads them (`CSAreaList::ReadAreas` 0x006FBFF0): each entry (area tag, list,
/// Area_ID) in the read order, none of their areas built.
pub(super) fn lists(w: &mut World, entries: &[(&str, &str, Option<u32>)]) {
    w.module_lists_mut().list_order = crate::world::transition::ListOrder(
        entries
            .iter()
            .map(|&(a, l, id)| crate::world::transition::ListEntry::read(a, l, id))
            .collect(),
    );
    w.set_area_lists(entries.iter().map(|&(a, l, _)| (a.to_string(), l.to_string())));
}

/// `area` entered by the party (`CCModule::SetCurrentArea`, its list made the current one).
pub(super) fn entered(w: &mut World, area: u32) {
    w.enter(area);
}

/// Lists "l" (a, b) and "m" (d), the party in a, so "l" is the list in memory: (world, a).
pub(super) fn in_list_l() -> (World, u32) {
    let mut w = bare_world();
    lists(&mut w, &[("a", "l", None), ("b", "l", None), ("d", "m", None)]);
    let a = area(&mut w, "a");
    entered(&mut w, a);
    (w, a)
}

/// A campaign of two lists, "l" holding a, b and c in that order and "m" holding d, the party in a, which alone is built:
/// (world, a).
pub(super) fn campaign() -> (World, u32) {
    let mut w = bare_world();
    lists(
        &mut w,
        &[("a", "l", None), ("b", "l", None), ("c", "l", None), ("d", "m", None)],
    );
    let a = area(&mut w, "a");
    crate::world::area::enter_area(&mut w, a);
    (w, a)
}

/// The loading mode's arrival read for `target` (`GameModeLoading::UpdateAreaTransition` 0x006C7380 over
/// `ReadArrivalPoint` 0x006C7080): the area the party is in, or one the module has no row for (`row` false), answers
/// false; any other sets the light loading or the swap by its list. Whether the load failed, and its kind after.
pub(super) fn arrival_read(w: &mut World, target: &str, row: bool) -> (bool, i32) {
    use crate::world::transition::{arrival_load_kind, is_current_area, same_list};
    let same = same_list(w.current_list(), w.list_of(target).as_deref());
    let here = w
        .place(w.hero())
        .and_then(|h| w.get(h.area))
        .is_some_and(|a| is_current_area(Some(&a.tag), target));
    w.begin_loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
    let failed = w.update_area_transition(target, |w| {
        if !row || here {
            return false;
        }
        w.set_load_kind(arrival_load_kind(same) as i32);
        true
    });
    (failed.is_some(), w.interface().loading_kind)
}

/// Whether the load is under way, whether it shows the world map as its screen, and its error.
pub(super) fn load_state(w: &World) -> (bool, bool, i32) {
    let i = w.interface();
    (i.loading.active, i.loading_world_map_asked, i.loading_error)
}

/// The loading mode entered with a load of `kind`.
pub(super) fn loading_kind(w: &mut World, kind: i32) {
    w.begin_loading(kind);
}

/// The load's kind.
pub(super) fn load_kind(w: &World) -> i32 {
    w.interface().loading_kind
}

/// The waypoint the arrival names, found as `ReadArrivalPoint` finds it (`GetWaypointIdByTag` 0x005FF890): its place and
/// its turn.
pub(super) fn arrival_waypoint(w: &World, tag: &str) -> Option<(Vec3, crate::math::Quat)> {
    crate::world::transition::find_waypoint(w, tag)
}

/// `id`'s placed turn (a waypoint's quaternion), as its template gives it.
pub(super) fn turned(w: &mut World, id: u32, turn: crate::math::Quat) {
    w.place_mut(id).expect("the object").rotation = turn;
}

/// A transition's arrival point at `at`, its right +x, its ahead +y, facing `facing` degrees.
pub(super) fn arrival_at(at: Vec3, facing: f32) -> crate::world::transition::Arrival {
    crate::world::transition::Arrival {
        at,
        right: Vec3::new(1.0, 0.0, 0.0),
        ahead: Vec3::new(0.0, 1.0, 0.0),
        facing,
    }
}

/// The arrival point the party's tests use: (10, 20, 0), facing 0.
pub(super) fn arrival() -> crate::world::transition::Arrival {
    arrival_at(Vec3::new(10.0, 20.0, 0.0), 0.0)
}

/// `c`'s follower state set as a script's SetFollowerState sets it (1 active, 3 in the pool and out of the party).
pub(super) fn follower_state(w: &mut World, c: u32, state: i32) {
    crate::game::party::membership::set_follower_state(w, c, state);
}

/// `c` made a follower outside the party (`CCParty` +0x260), in no pool.
pub(super) fn non_party_follower(w: &mut World, c: u32) {
    crate::game::party::membership::add_non_party_follower(&mut crate::scripting::delivery::functions(w).game, c);
}

/// `c` made the controlled creature.
pub(super) fn controlled(w: &mut World, c: u32) {
    crate::game::party::selection::set_selection(w, c, false);
}

/// The party's members.
pub(super) fn party_members(w: &World) -> Vec<u32> {
    crate::game::party::membership::members(w)
}

/// A party crossing from "old" to "new": the hero and an active ally, the ally still in "old" at (5, 5, 0), the hero
/// already put into "new" by the transition: (world, hero, ally, new).
pub(super) fn party_crossing() -> (World, u32, u32, u32) {
    let mut w = bare_world();
    let hero = w.hero();
    let old = area(&mut w, "old");
    let new = area(&mut w, "new");
    enter(&mut w, hero, old);
    let ally = object(&mut w, old, ObjectType::Creature, "ally", Vec3::new(5.0, 5.0, 0.0));
    follower_state(&mut w, ally, 1);
    enter(&mut w, hero, new);
    (w, hero, ally, new)
}

/// `GameModeLoading::PlaceParty` (0x006C73C0) at `arrival`, `safe` standing for `CCArea::GetSafeLocation` (asked with the
/// member and its spot): the creatures the pause row was played on, and the members asked of `safe` with their spots.
pub(super) fn place_party(
    w: &mut World,
    arrival: crate::world::transition::Arrival,
    mut safe: impl FnMut(u32, Vec3) -> Option<Vec3>,
) -> (Vec<u32>, Vec<(u32, Vec3)>) {
    let mut asked = Vec::new();
    let played = crate::world::transition::place_party(w, arrival, |_, member, spot| {
        asked.push((member, spot));
        safe(member, spot)
    });
    (played, asked)
}

/// The spot of `member`'s arrival slot behind `leader` about [`arrival`] (the arrival table, the sides not swapped).
pub(super) fn slot_spot(w: &World, member: u32, leader: u32) -> Vec3 {
    use crate::game::party::follow::{SLOTS, slot_of, slot_offset};
    let a = arrival();
    let (x, y) = slot_offset(slot_of(w, member, leader).unwrap_or(SLOTS), true, false);
    a.at + a.right * x + a.ahead * y
}

/// `id`'s facing in the game's degrees.
pub(super) fn facing_degrees(w: &World, id: u32) -> f32 {
    w.place(id).expect("the object").facing()
}

/// `id` turned to `facing` degrees.
pub(super) fn faces(w: &mut World, id: u32, facing: f32) {
    w.place_mut(id).expect("the object").set_facing(facing);
}

/// Whether `id` is active.
pub(super) fn is_active(w: &World, id: u32) -> bool {
    w.activity(id).expect("the object").is_active()
}

/// `c`'s state flag `key` (immortal, plot) set to 1 and its local int `name` to `value`, as its template leaves them.
pub(super) fn flagged(w: &mut World, c: u32, keys: &[&'static str], name: &str, value: i32) {
    assert!(w.get(c).is_some(), "the creature");
    for &key in keys {
        w.set_object_field(c, key, crate::world::state::record::Value::Int(1));
    }
    w.script_state_mut(c)
        .expect("the creature")
        .locals
        .ints
        .insert(name.into(), value);
}

/// `c`'s state flag `key` and local int `name`.
pub(super) fn flag_and_local(w: &World, c: u32, key: &str, name: &str) -> (Option<i32>, Option<i32>) {
    let local = w.script_state(c).expect("the creature").locals.ints.get(name).copied();
    (w.object_field(c, key).and_then(|v| v.word()), local)
}

/// Whether the host was told to move `id`'s drawn body to its new place.
pub(super) fn placed_told(w: &World, id: u32) -> bool {
    w.is_placed(id)
}

/// What the host was told of creatures stopped hard (`MovementController::HardStop` 0x00A63AF0) and paths cleared
/// (`MovementPath::Clear` 0x00A62F30), let go.
pub(super) fn forget_stops(w: &mut World) {
    w.forget_told::<crate::world::state::movement_controller::HardStopped>();
    w.forget_told::<crate::world::state::movement_controller::PathCleared>();
}

/// Whether `id` was stopped hard, and whether its path was cleared.
pub(super) fn stopped_and_cleared(w: &World, id: u32) -> (bool, bool) {
    (
        w.told_iter::<crate::world::state::movement_controller::HardStopped>()
            .any(|s| s.creature == id),
        w.told_iter::<crate::world::state::movement_controller::PathCleared>()
            .any(|c| c.creature == id),
    )
}

/// The hero put at `at` facing `facing` by a transition (`put_hero`), the host having filed the hero as placed before.
pub(super) fn hero_put(w: &mut World, at: Vec3, facing: f32) {
    let hero = w.hero();
    w.mark_placed(hero);
    crate::world::transition::put_hero(w, at, facing);
}

/// Whether the loading mode runs the LOD update (its gate +0x14B).
pub(super) fn lod_updates(w: &World) -> bool {
    w.should_update_lod(false)
}

/// The light loading's step after `PlaceParty`: the LOD gate set (0x006C8650).
pub(super) fn lod_gate_set(w: &mut World) {
    w.set_loading_lod();
}

/// The light loading's last step (0x006C868D): the load's kind made the area load steps'; whether there was a load.
pub(super) fn to_area_load_steps(w: &mut World) -> bool {
    w.begin_area_load_steps()
}

/// A save's kind: the post-campaign save's, which writes the epilogue's entry (`SaveKind::PostCampaign`).
pub(super) const POST_CAMPAIGN: i32 = crate::save::ask::SaveKind::PostCampaign as i32;

/// The post-campaign table (post_game_save, row 1) with its list cell and its area cell, each where given.
pub(super) fn post_campaign_names(list: Option<&str>, area: Option<&str>) -> crate::test_support::TableRows {
    use crate::tables::post_game_save;
    use crate::world::transition::POST_CAMPAIGN_ENTRY_ROW;
    let mut cells = crate::test_support::TableRows::default();
    for (column, value) in [("AreaList", list), ("Area", area)] {
        if let Some(v) = value {
            cells = cells.text(post_game_save::ID, column, POST_CAMPAIGN_ENTRY_ROW, v);
        }
    }
    cells
}

/// The post-campaign table with the place `position` and the turn `orientation`, the position's cells at the indices
/// `missing` left out.
pub(super) fn post_campaign_place(
    position: [f32; 3],
    orientation: [f32; 3],
    missing: &[usize],
) -> crate::test_support::TableRows {
    use crate::tables::post_game_save;
    use crate::world::transition::POST_CAMPAIGN_ENTRY_ROW;
    let mut cells = crate::test_support::TableRows::default();
    for (k, (column, value)) in ["PositionX", "PositionY", "PositionZ"]
        .into_iter()
        .zip(position)
        .enumerate()
    {
        if !missing.contains(&k) {
            cells = cells.float(post_game_save::ID, column, POST_CAMPAIGN_ENTRY_ROW, value);
        }
    }
    for (column, value) in ["OrientationX", "OrientationY", "OrientationZ"]
        .into_iter()
        .zip(orientation)
    {
        cells = cells.float(post_game_save::ID, column, POST_CAMPAIGN_ENTRY_ROW, value);
    }
    cells
}

/// The list "l" of areas a and b, the party entered into a; a hero creature in a at (1, 2, 0), a follower in b at
/// (5, 6, 0); the follower controlled where `follower_controlled`: (world, hero, follower).
pub(super) fn entry_world(follower_controlled: bool) -> (World, u32, u32) {
    let mut w = bare_world();
    let a = area(&mut w, "a");
    let b = area(&mut w, "b");
    lists(&mut w, &[("a", "l", None), ("b", "l", None)]);
    entered(&mut w, a);
    let hero = object(&mut w, a, ObjectType::Creature, "hero", Vec3::new(1.0, 2.0, 0.0));
    let follower = object(&mut w, b, ObjectType::Creature, "follower", Vec3::new(5.0, 6.0, 0.0));
    selection_put(&mut w, &[if follower_controlled { follower } else { hero }]);
    (w, hero, follower)
}

/// The selection put to `ids` behind the party's back (as a load's read puts it), whatever they are.
pub(super) fn selection_put(w: &mut World, ids: &[u32]) {
    w.party_state_mut().selection.put(ids);
}

/// The module's save entry (`CCModule::WriteToSave` 0x005FEC20) for a save of `kind` over `cells`: (list, area,
/// creature), none for the module's own entry.
pub(super) fn save_entry(
    w: &World,
    kind: i32,
    cells: Option<&crate::test_support::TableRows>,
) -> Option<(String, String, u32)> {
    let held = cells.map(entry_table);
    let tables: &dyn crate::world::game::Data = held.as_ref().map_or(&crate::game::NoTables, |t| t);
    crate::world::transition::module_write_to_save_entry(w, kind, tables).map(|e| (e.area_list, e.area, e.creature))
}

/// The install's post-campaign entry table (post_game_save) holding `cells`: its one row, as the shipped table has it, so
/// the save's readers find the table.
fn entry_table(cells: &crate::test_support::TableRows) -> crate::test_support::TableRows {
    use crate::world::transition::POST_CAMPAIGN_ENTRY_ROW;
    let mut table = cells.clone();
    table
        .ids
        .push((crate::tables::post_game_save::ID, vec![POST_CAMPAIGN_ENTRY_ROW]));
    table
}

/// A world in the loading mode (the save worker's) whose hero stands active and alive in its area at `at`, facing +x,
/// listed in a script trigger over (-1..1, -1..1): (world, trigger).
pub(super) fn hero_on_plate(at: Vec3) -> (World, u32) {
    use crate::math::Vec2;
    let (mut w, area) = world();
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Loading);
    let hero = w.hero();
    let trigger = object(&mut w, area, ObjectType::Trigger, "t", Vec3::ZERO);
    w.script_state_mut(trigger).expect("the trigger").script = "plate".into();
    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec2::new(x, y));
    w.set_trigger_outlines(vec![(trigger, square.to_vec())]);
    crate::test_support::set_health(&mut w, hero, 10.0);
    w.activity_mut(hero).expect("the hero").active = true;
    let h = w.place_mut(hero).expect("the hero");
    h.position = at;
    h.orientation = Vec3::new(1.0, 0.0, 0.0);
    w.get_mut(hero).expect("the hero");
    w.creature_data_mut(hero).regions.push(trigger);
    (w, trigger)
}

/// `GameModeLoading::Worker` (0x006C6520) state 5 for a save of `kind` over `cells`: the hero record's place and turn,
/// none where they are the hero's own.
pub(super) fn hero_record(
    w: &mut World,
    kind: i32,
    cells: Option<&crate::test_support::TableRows>,
) -> Option<([f32; 3], [f32; 4])> {
    let held = cells.map(entry_table);
    let tables: &dyn crate::world::game::Data = held.as_ref().map_or(&crate::game::NoTables, |t| t);
    crate::world::transition::game_mode_loading_worker_hero_place(w, tables, kind)
}

/// The quaternion an object facing along `facing` is saved with.
pub(super) fn saved_turn(facing: Vec3) -> [f32; 4] {
    let mut w = bare_world();
    let hero = w.hero();
    w.place_mut(hero).expect("the hero").orientation = facing;
    w.place(hero)
        .expect("the hero")
        .saved_rotation(w.get(hero).expect("the hero"), w.placeable(hero))
        .to_array()
}

/// `id`'s orientation vector.
pub(super) fn orientation_vector(w: &World, id: u32) -> Vec3 {
    w.place(id).expect("the object").orientation
}

/// The script triggers `c` is listed in.
pub(super) fn regions(w: &World, c: u32) -> Vec<u32> {
    w.creature_data(c).regions.clone()
}

/// The kinds of the events waiting for `to`, in the queue's order.
pub(super) fn waiting_for(w: &World, to: u32) -> Vec<i32> {
    waiting(w)
        .into_iter()
        .filter(|&(t, _)| t == to)
        .map(|(_, k)| k)
        .collect()
}

/// `area` holding a timed effect that ends at its next step.
pub(super) fn due_effect(w: &mut World, area: u32) {
    w.effects_mut(area)
        .expect("the area")
        .push(crate::game::effects::EffectData {
            id: 7,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
}

/// Whether `area` still holds an effect.
pub(super) fn holds_effect(w: &World, area: u32) -> bool {
    !w.effects(area).expect("the area").is_empty()
}

/// One step of the area list (`CCModule::UpdateAreaList` 0x005FE200 -> `CSAreaList::UpdateStep` 0x006FA700): whether an
/// entry was stepped.
pub(super) fn list_step(w: &mut World) -> bool {
    crate::frame::update_step(&mut functions(w))
}

/// The area list's step cursor (`CSAreaList` +0xC4).
pub(super) fn list_cursor(w: &World) -> usize {
    w.module_lists().area_cursor
}

/// The current list made the one named `list` behind the module's back (a list of no entries).
pub(super) fn current_list_named(w: &mut World, list: &str) {
    w.module_lists_mut().current_list = Some(list.into());
}

/// The area of the list made as `CSAreaList::LoadAreas` (0x006FABB0) makes it: under the id asked for it, the save tree's
/// id `saved` where it holds one.
pub(super) fn list_area_made(w: &mut World, tag: &str, saved: Option<u32>) -> u32 {
    let asked = crate::world::transition::area_id_asked(w, tag, saved);
    crate::world::area::add_area_object(w, asked, tag, "", Default::default(), None)
}

/// The id the list's load asks for `tag`'s area, the save tree's `saved` where it holds one.
pub(super) fn area_id_asked(w: &World, tag: &str, saved: Option<u32>) -> Option<u32> {
    crate::world::transition::area_id_asked(w, tag, saved)
}

/// The areas the list's load still builds for an arrival in `arrived`, in the order built.
pub(super) fn areas_to_build(w: &World, arrived: &str) -> Vec<String> {
    crate::world::transition::areas_to_build(w, arrived)
}

/// The areas a transition to `target` lets go, in the order written to the save tree.
pub(super) fn areas_to_let_go(w: &World, target: &str) -> Vec<u32> {
    crate::world::transition::areas_to_let_go(w, target)
}

/// The built area of `tag`, if any.
pub(super) fn area_named(w: &World, tag: &str) -> Option<u32> {
    crate::world::transition::area_named(w, tag)
}

/// `areas` let go with their contents, as the swap's drop and unload let them go (`CSAreaList::~CSAreaList` 0x006FBEE0,
/// `CCArea::DestroyContents` 0x00684760).
pub(super) fn let_go(w: &mut World, areas: &[u32]) {
    let mut gone: Vec<u32> = w
        .ids()
        .into_iter()
        .filter(|id| w.place(*id).is_some_and(|o| areas.contains(&o.area)))
        .collect();
    gone.extend(areas);
    w.unload(&gone);
}

/// The current list's entries' area tags.
pub(super) fn list_entries(w: &World) -> Vec<String> {
    w.current_list_entries().into_iter().map(str::to_owned).collect()
}

/// The list `id`'s area belongs to.
pub(super) fn list_of_area(w: &World, id: u32) -> String {
    w.get(id).expect("the area").list.clone()
}

/// An Area_List element of a list's file: its Area_Name and Area_ID where it has them.
pub(super) fn element(name: Option<&str>, id: Option<u32>) -> (Option<String>, Option<u32>) {
    (name.map(str::to_owned), id)
}

/// A list's file read (`CSAreaList::ReadAreas` 0x006FBFF0) with the save tree's tags `tags` (the lowered name to the tree's
/// tag): each entry's (area, Area_ID, list).
pub(super) fn read_areas(
    elements: &[(Option<String>, Option<u32>)],
    tags: impl Fn(&str) -> Option<String>,
) -> Vec<(String, Option<u32>, String)> {
    crate::world::transition::read_areas("l", elements, tags)
        .into_iter()
        .map(|e| (e.area, e.id, e.list))
        .collect()
}

/// The list "l" read anew from `elements` (the module's read of its file), replacing what it held.
pub(super) fn list_read(w: &mut World, elements: &[(Option<String>, Option<u32>)]) {
    w.module_lists_mut().list_order =
        crate::world::transition::ListOrder(crate::world::transition::read_areas("l", elements, |_| None));
}

/// A creature parked in `area`'s pool `pool` as `CreatePoolCreatures` (0x00687570) leaves one: tagged `tag`, at the
/// parking place, inactive, its pool reference named `pool` and available, its id appended to the pool.
pub(super) fn parked(w: &mut World, area: u32, tag: &str, pool: &str) -> u32 {
    let id = object(w, area, ObjectType::Creature, tag, crate::world::pool::PARKING);
    w.activity_mut(id).expect("the creature").active = false;
    w.ensure_pool_ref(id, pool);
    w.add_pooled_object(area, id);
    id
}

/// A world whose controlled creature stands in an area, with a pool "hurlock" of two parked creatures:
/// (world, area, [first, second]).
pub(super) fn pooled() -> (World, u32, [u32; 2]) {
    let (mut w, area) = creating_world();
    let first = parked(&mut w, area, "pool_hurlock0", "hurlock");
    let second = parked(&mut w, area, "pool_hurlock1", "hurlock");
    (w, area, [first, second])
}

/// The script's CreatePool(template, size) on `area` (`CCArea::CreatePool` 0x00687410): whether a pool was opened.
pub(super) fn create_pool(w: &mut World, area: u32, template: &str, size: i32) -> bool {
    w.create_pool(area, template, size)
}

/// `area`'s pool of `template`: its slots, an empty one [`crate::world::pool::EMPTY_SLOT`].
pub(super) fn pool_slots(w: &World, area: u32, template: &str) -> Option<Vec<u32>> {
    w.pool(area, template).map(<[u32]>::to_vec)
}

/// `n` empty slots.
pub(super) fn empty_slots(n: usize) -> Vec<u32> {
    vec![crate::world::pool::EMPTY_SLOT; n]
}

/// Whether `id`'s pool reference is available (`CreaturePoolRef::GetAvailable` 0x0069E310; false with none).
pub(super) fn available(w: &World, id: u32) -> bool {
    w.get_pool_available(id)
}

/// `id`'s pool reference: its name and its available byte, as a save writes them (0x405F).
pub(super) fn pool_ref(w: &World, id: u32) -> Option<(String, bool)> {
    w.get(id).expect("the creature");
    w.creature_data(id).pool.as_ref().map(|p| (p.name.clone(), p.available))
}

/// `id` given a pool reference named `name` (`CreaturePoolRef::Ensure` 0x0069FCC0), its available byte then set where
/// `available` says, as a save's read leaves it.
pub(super) fn with_pool_ref(w: &mut World, id: u32, name: &str, available: Option<bool>) {
    w.ensure_pool_ref(id, name);
    if let Some(on) = available {
        w.set_pool_available(id, on);
    }
}

/// `id` rejoining `area`'s pool as the area's load of a saved member makes it (`CCArea::AddPooledObject` 0x00687360).
pub(super) fn rejoins_pool(w: &mut World, area: u32, id: u32) {
    w.add_pooled_object(area, id);
}

/// The load's `CCArea::CreatePoolCreatures` (0x00687570) on `area`, the templates [`Templates`] holds loading where
/// `templates`, every template loading with defaults otherwise.
pub(super) fn make_pool_creatures(w: &mut World, area: u32, templates: bool) {
    let mut f = functions(w);
    f.game.tables = Some(if templates {
        &Templates
    } else {
        &crate::test_support::EveryTemplate
    });
    crate::world::objects::create::create_pool_creatures(&mut f.game, area);
}

/// `id` deactivated by the engine (`CCCreature::SetActive(0)` 0x006B5D90).
pub(super) fn deactivated(w: &mut World, id: u32) {
    crate::world::objects::script_commands::set_active(&mut functions(w).game, id, false);
}

/// `id`'s head gone (its appearance's +0x5D), as a decapitating deathblow leaves it.
pub(super) fn decapitated(w: &mut World, id: u32) {
    w.creature_data_mut(id).decapitated = true;
}

/// `c`'s corpse decayed to its end: dead for 59 s of a 60 s decay with its death effect raised, then 2 s of decay and the
/// destroys due run (`UpdateCorpseDecay` 0x006BC670, `DecayCorpse` 0x006B98E0).
pub(super) fn decayed(w: &mut World, c: u32) {
    w.set_dead_for_test(c, true);
    w.creature_data_mut(c).decay.dead_ms = 59_000.0;
    w.effects_mut(c)
        .expect("the creature")
        .push(crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                flags: vec![0, 0, 0, 1],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..Default::default()
        });
    w.clock_mut().now += 2.0;
    crate::game::combat::decay::decay_corpses(&mut functions(w), 2.0);
    w.destroy_due();
}

/// `c` dead (its death's flags), as a death leaves it.
pub(super) fn dead(w: &mut World, c: u32) {
    w.set_dead_for_test(c, true);
}

/// Whether `c` is dead.
pub(super) fn is_dead(w: &World, c: u32) -> bool {
    w.creature_dead(c)
}

/// `c`'s property `p` with its base and its current value, as its template's load leaves them.
pub(super) fn with_property(w: &mut World, c: u32, p: i32, base: f32, current: f32) {
    use crate::world::properties::{BASE, CURRENT};
    let o = w.properties_mut(c).expect("the creature");
    o.store(p, BASE, base);
    o.store(p, CURRENT, current);
}

/// `c`'s property `p`'s current value, none where it has no such property.
pub(super) fn current_of(w: &World, c: u32, p: i32) -> Option<f32> {
    let o = w.properties(c).expect("the creature");
    o.property(p)
        .map(|_| w.property(c, p, crate::world::properties::CURRENT))
}

/// properties.gda read with a health row (depletable, 0..1000) and no row for property 8.
pub(super) fn health_row_only(w: &mut World) {
    let health = crate::world::properties::definitions::Row {
        kind: crate::world::properties::property::Kind::Depletable,
        min: 0.0,
        max: 1000.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    w.set_property_rows([(crate::game::combat::HEALTH, health)].into_iter().collect());
}

/// `c`'s current team and the team it began with (`CCObject` +0x3C4, +0x3C8), as a team change leaves them.
pub(super) fn teams(w: &mut World, c: u32, current: i32, original: i32) {
    let side = &mut w.standing_mut(c).expect("the creature").allegiance;
    side.team = current;
    side.original_team = original;
}

/// `c`'s current team.
pub(super) fn team_now(w: &World, c: u32) -> i32 {
    w.team_of(c)
}

/// `area`'s list of `team`'s creatures, in the order they joined it.
pub(super) fn team_list(w: &World, area: u32, team: i32) -> Vec<u32> {
    w.area_lists(area)
        .map(|l| l.team(ObjectType::Creature.type_byte(), team).to_vec())
        .unwrap_or_default()
}

/// The pooled creature `id` taken by CreateObject reset (`CCCreature::ResetPooledCreature` 0x006AB900), one run.
pub(super) fn reset_taken(w: &mut World, id: u32) {
    w.set_pool_available(id, false);
    crate::world::objects::create::reset_pooled_creature(&mut functions(w).game, id);
}

/// The pooled creature `id`, still available, run through the reset (`CCCreature::ResetPooledCreature` 0x006AB900).
pub(super) fn reset_untaken(w: &mut World, id: u32) {
    crate::world::objects::create::reset_pooled_creature(&mut functions(w).game, id);
}

/// The creatures the host was asked to play the idle row on (slot 0xB0, `Play(1, 1.0, -1.0, 1)`), in order.
pub(super) fn idle_plays(w: &World) -> Vec<u32> {
    w.told::<crate::animation::play::IdlePlay>()
        .into_iter()
        .map(|p| p.creature)
        .collect()
}

/// The script's GetResRef(o) (command 208), run by `caller`: its answer.
pub(super) fn get_resref(w: &mut World, caller: u32, o: u32) -> Value {
    call(
        w,
        caller,
        crate::scripting::commands::names::GET_RES_REF,
        &[Value::Object(o)],
    )[0]
    .clone()
}

/// `id`'s pool reference made available or not (`CreaturePoolRef::SetAvailable` 0x0069E300), as a deactivation or a take
/// leaves it.
pub(super) fn pool_available(w: &mut World, id: u32, on: bool) {
    w.set_pool_available(id, on);
}

/// `c` moved into `team` by the area (`CCArea::RemoveObjectFromTeam` then `AddObjectToTeam`), as SetTeamId moves it.
pub(super) fn team_changed(w: &mut World, c: u32, team: i32) {
    w.change_team(c, team);
}

/// `c`'s health total (property 7's), as its template's load leaves it.
pub(super) fn health_total(w: &mut World, c: u32, total: f32) {
    let o = w.properties_mut(c).expect("the creature");
    o.store(crate::game::combat::HEALTH, crate::world::properties::TOTAL, total);
}

/// `c` made from the template `resref`, as its template's load records it.
pub(super) fn of_template(w: &mut World, c: u32, resref: &str) {
    w.get_mut(c).expect("the creature").resref = resref.into();
}

/// A level's rooms as its layout gives them: each room's visibility list and its connections.
pub(super) fn layout(sees: &[(i32, &[i32])], connects: &[(i32, &[i32])]) -> crate::world::rooms::RoomVisibility {
    let list = |pairs: &[(i32, &[i32])]| pairs.iter().map(|&(r, l)| (r, l.to_vec())).collect();
    crate::world::rooms::RoomVisibility::for_level("level".into(), list(sees), list(connects))
}

/// The rooms' part of `area`'s update with the party in `party` and a cut under way or not (`CCArea::Update`
/// 0x0068AF30), the doors' states answered by [`Doors`]: the rooms in view, where they were worked out.
pub(super) fn rooms_update(
    w: &mut World,
    area: u32,
    rooms: &mut crate::world::rooms::RoomVisibility,
    party: &[i32],
    cut: bool,
) -> Option<Vec<i32>> {
    w.update_area_rooms(area, rooms, party, cut, &Doors)
}

/// The rooms' fades stepped by `seconds` (`CRoom::UpdateDarkness` 0x005D2DF0 over each room).
pub(super) fn fades(rooms: &mut crate::world::rooms::RoomVisibility, seconds: f32) {
    rooms.advance_fades(seconds);
}

/// `room`'s fade as it stands: (from, to, elapsed, level).
pub(super) fn fade_of(rooms: &crate::world::rooms::RoomVisibility, room: i32) -> (f32, f32, f32, f32) {
    let f = rooms.dark[&room];
    (f.from, f.to, f.elapsed, f.level)
}

/// `room`'s darkness as the host shows it.
pub(super) fn darkness(rooms: &crate::world::rooms::RoomVisibility, room: i32) -> f32 {
    rooms.dark_of(room)
}

/// Whether the host shows a room at `darkness` (`CRoom::Show` 0x005D2360).
pub(super) fn room_shown(darkness: f32) -> bool {
    crate::world::rooms::room_shown(darkness)
}

/// The objects the host hides as standing in a room never seen.
pub(super) fn hidden_objects(rooms: &crate::world::rooms::RoomVisibility) -> usize {
    rooms.hidden.len()
}

/// An object hidden by the rooms (its room never seen), as the client update leaves it.
pub(super) fn hide_object(rooms: &mut crate::world::rooms::RoomVisibility, object: u32) {
    rooms.hidden.insert(object);
}

/// A placeable of `area` standing between `pair`'s rooms in `state`, made by the area's read and entered with its
/// placeables (`CCPlaceable::SetLocation` 0x00750B10's registration over [`Doors`]: state [`SHUT`] blocks sight).
pub(super) fn door_in(w: &mut World, area: u32, pair: (i32, i32), state: i32) -> u32 {
    let id = w.add_waiting(None, ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.model_state_mut(id).unwrap().appearance = 1;
    w.get_mut(id).expect("the door");
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_1 = pair.0;
    }
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_2 = pair.1;
    }
    w.placeable_mut(id).expect("a placeable's").load(state);
    w.enter_waiting_objects(&[area], &Doors);
    id
}

/// The doors `area` has registered, each its pair of rooms (the lower first) and whether it blocks sight now
/// (`CCArea::GetDoorsBetweenRooms` 0x00685100, `CCPlaceable::DoorBlocks` 0x0074BCC0).
pub(super) fn doors_of(w: &World, area: u32) -> Vec<((i32, i32), bool)> {
    w.area_doors(area, &Doors)
        .into_iter()
        .map(|d| (d.pair, d.blocks))
        .collect()
}

/// Whether the step between rooms `a` and `b` is blocked by `area`'s doors (every door of the pair blocking).
pub(super) fn step_blocked(w: &World, area: u32, a: i32, b: i32) -> bool {
    crate::world::rooms::pair_blocked(&w.area_doors(area, &Doors), a, b)
}

/// Whether sight reaches room `to` from room `from` over `rooms`' layout, the steps blocked where `blocked` says
/// (`CCArea::RoomsConnectedForSight` 0x00687EC0 over `WalkRoomsForSight` 0x00686A70), as perception asks it.
pub(super) fn sight_reaches(
    rooms: &crate::world::rooms::RoomVisibility,
    blocked: &dyn Fn(i32, i32) -> bool,
    from: i32,
    to: i32,
) -> bool {
    struct Graph<'a>(&'a crate::world::rooms::RoomVisibility);
    impl crate::world::rooms::RoomGraph for Graph<'_> {
        fn sees(&self, room: i32) -> Option<&[i32]> {
            self.0.sees.get(&room).map(Vec::as_slice)
        }
        fn connects(&self, room: i32) -> Option<&[i32]> {
            self.0.connects.get(&room).map(Vec::as_slice)
        }
    }
    crate::world::rooms::room_test(&Graph(rooms), blocked, from, to)
}

/// The party's rooms as the area gathers them (`CCParty::GatherMemberRooms` 0x00635FD0) from the members' rooms in the
/// party's order, none for a member in no room.
pub(super) fn members_rooms(rooms: &[Option<i32>]) -> Vec<i32> {
    let members: Vec<u32> = (0..rooms.len() as u32).collect();
    crate::world::rooms::gather_member_rooms(&members, |m| rooms[m as usize])
}

/// The seen state the area last gave each of `rooms` (`CRoom` +0x278 through `SetSeen` 0x005D2210), shown or not yet.
pub(super) fn seen_of(
    vis: &crate::world::rooms::RoomVisibility,
    rooms: &[i32],
) -> Vec<Option<crate::world::rooms::RoomSeen>> {
    rooms.iter().map(|&r| vis.state.get(&r).copied()).collect()
}

/// The hero in an area of its own, the area's creature tree to be built without it (it stands in no room): (world, hero,
/// area).
pub(super) fn tree_area() -> (World, u32, u32) {
    let mut w = bare_world();
    let hero = w.hero();
    let here = area(&mut w, "here");
    enter(&mut w, hero, here);
    (w, hero, here)
}

/// A creature alive and active at `at` in `area`.
pub(super) fn alive_in(w: &mut World, area: u32, at: Vec3) -> u32 {
    let c = object(w, area, ObjectType::Creature, "c", at);
    w.activity_mut(c).expect("the creature").active = true;
    w.set_dead_for_test(c, false);
    c
}

/// The creature trees built for the frame (`CCArea::RebuildCreatureTree` 0x00686C10), each creature in the room `rooms`
/// gives it (the rooms seen from it) unless `roomless` names it, the hero in no room.
pub(super) fn trees_built_with(w: &mut World, rooms: &dyn Fn(u32) -> crate::world::rooms::RoomMask, roomless: &[u32]) {
    let hero = w.hero();
    let out: Vec<u32> = roomless.iter().copied().chain([hero]).collect();
    crate::world::area::creature_tree::rebuild_creature_trees(w, &move |_, id, _| !out.contains(&id), &|_, id| {
        rooms(id)
    });
}

/// The creatures of `area`'s tree a sphere of `radius` about `centre` meets, asked with the rooms `query`, in the order
/// the walk meets them (`CCArea::SpatialQuerySphere` 0x00686F70).
pub(super) fn met_by(
    w: &World,
    area: u32,
    query: crate::world::rooms::RoomMask,
    centre: Vec3,
    radius: f32,
) -> Vec<u32> {
    crate::world::area::creature_tree::creatures_near(w, area, query, centre, radius)
}

/// The room mask of room `n` (`RoomMask::FromIndex` 0x0067A440).
pub(super) fn room_bit(n: i32) -> crate::world::rooms::RoomMask {
    crate::world::rooms::RoomMask::from_index(n)
}

/// `c` dead or alive, as a death or a revival leaves it.
pub(super) fn dead_or_alive(w: &mut World, c: u32, is_dead: bool) {
    w.set_dead_for_test(c, is_dead);
}

// ---- The shapes' set-ups ----

/// script.ldf's `SHAPE_SPHERE` and `SHAPE_CONE`, the shapes `FilterOrGetObjectsInShape` (0x00670EB0) measures.
pub(super) const SHAPE_SPHERE: i32 = 1;
pub(super) const SHAPE_CONE: i32 = 2;
/// script.ldf's `OBJECT_TYPE_ITEM` bit ([`ObjectType::bit`]).
pub(super) const ITEM_BIT: i32 = 64;

/// The arguments of GetObjectsInShape (and of FilterObjectsInShape after its array): the type mask (`OBJECT_TYPE_*`
/// bits), the shape (`SHAPE_*`), the location, fA, fB, fC and bExcludeDead.
pub(super) struct Shape {
    pub(super) mask: i32,
    pub(super) shape: i32,
    pub(super) at: Location,
    pub(super) a: f32,
    pub(super) b: f32,
    pub(super) c: f32,
    pub(super) exclude_dead: bool,
}

/// Which way a location's cone bears: along the vector of a location made from a facing (`Vector3::FromAngle`
/// 0x004EAE30), or along an orientation vector it holds as given.
#[derive(Clone, Copy, Debug)]
pub(super) enum Along {
    Facing(f32),
    Vector(Vec3),
}

/// A sphere of radius `radius` about `centre` in `area`, of placeables, creatures and items, fC 0, the dead kept.
pub(super) fn sphere(area: u32, centre: Vec3, radius: f32) -> Shape {
    Shape {
        mask: PLACEABLE_BIT | CREATURE_BIT | ITEM_BIT,
        shape: SHAPE_SPHERE,
        at: Location {
            area,
            position: centre,
            facing: 0.0,
            orientation: None,
        },
        a: radius,
        b: 0.0,
        c: 0.0,
        exclude_dead: false,
    }
}

/// A cone `width` degrees wide and `length` long from `apex` in `area`, bearing `along`, of placeables and creatures,
/// fC 0, the dead kept.
pub(super) fn cone(area: u32, apex: Vec3, along: Along, width: f32, length: f32) -> Shape {
    let (facing, orientation) = match along {
        Along::Facing(f) => (f, None),
        Along::Vector(v) => (0.0, Some(v)),
    };
    Shape {
        mask: PLACEABLE_BIT | CREATURE_BIT,
        shape: SHAPE_CONE,
        at: Location {
            area,
            position: apex,
            facing,
            orientation,
        },
        a: width,
        b: length,
        c: 0.0,
        exclude_dead: false,
    }
}

/// apr_base's PerSpace by appearance row, as a test's tables give it (`CCCreature::PersonalSpace` 0x006A21A0 reads it):
/// the personal spaces [`spaced`] creatures take.
pub(super) static SPACES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[],
    floats: &[
        (crate::TABLE_APPEARANCE, "PerSpace", 1, 0.1),
        (crate::TABLE_APPEARANCE, "PerSpace", 2, 0.2),
        (crate::TABLE_APPEARANCE, "PerSpace", 3, 0.35),
        (crate::TABLE_APPEARANCE, "PerSpace", 4, 0.5),
        (crate::TABLE_APPEARANCE, "PerSpace", 5, 1.0),
        (crate::TABLE_APPEARANCE, "PerSpace", 6, f32::NAN),
    ],
    strings: &[],
};

/// An active creature at `at` in `area` whose appearance's PerSpace in [`SPACES`] is `space` (a NaN for the NaN row).
pub(super) fn spaced(w: &mut World, area: u32, at: Vec3, space: f32) -> u32 {
    let row = SPACES
        .floats
        .iter()
        .find(|cell| cell.3 == space || (cell.3.is_nan() && space.is_nan()))
        .map(|cell| cell.2)
        .expect("a PerSpace row of that space");
    let c = creature(w, area, "spaced", at);
    w.model_state_mut(c).expect("the creature just made").appearance = row;
    c
}

/// A placeable's health as SetPlaceableHealth (command 234) leaves it.
pub(super) fn placeable_health(w: &mut World, p: u32, health: i32) {
    let module = w.module();
    call(
        w,
        module,
        crate::scripting::commands::names::SET_PLACEABLE_HEALTH,
        &[O(p), I(health)],
    );
}

/// GetObjectsInShape (command 673), or FilterObjectsInShape (197) over `among`, run by the module with [`SPACES`] read:
/// the ids of the object array it answers (any other answer fails the test).
pub(super) fn in_shape_asked(w: &mut World, among: Option<&[u32]>, shape: &Shape) -> Vec<u32> {
    use crate::scripting::commands::names::{FILTER_OBJECTS_IN_SHAPE, GET_OBJECTS_IN_SHAPE};
    let location = crate::game::commands::script_commands::location_value(shape.at);
    let mut cells: Vec<Value> = Vec::new();
    if let Some(ids) = among {
        cells.push(Value::array(
            crate::world::objects::script_commands::OBJECTS,
            ids.iter().map(|&i| O(i)).collect(),
        ));
    }
    cells.extend([
        I(shape.mask),
        I(shape.shape),
        location,
        F(shape.a),
        F(shape.b),
        F(shape.c),
        I(i32::from(shape.exclude_dead)),
    ]);
    let command = if among.is_some() {
        FILTER_OBJECTS_IN_SHAPE
    } else {
        GET_OBJECTS_IN_SHAPE
    };
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: cells.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("shape", ops));
    let mut machine = Machine::default();
    machine.caller = w.module();
    let mut f = functions(w);
    f.game.tables = Some(&SPACES);
    machine.run(&script, &mut f).expect("the shape's command runs");
    match machine.stack() {
        [Value::Array(kind, ids)] if *kind == crate::world::objects::script_commands::OBJECTS => {
            ids.to_vec().iter().filter_map(Value::object).collect()
        }
        other => panic!("not an object array: {other:?}"),
    }
}

/// The script's UT_GetNearestObjectByTag(reference, tag, include_self) (command 360) run by the hero, `include_self`
/// the int a script passes: the object it answers.
pub(super) fn nearest_by_tag_from(w: &mut World, reference: u32, tag: &str, include_self: i32) -> u32 {
    let hero = w.hero();
    let args = [O(reference), text(tag), I(include_self)];
    object_of(
        &call(
            w,
            hero,
            crate::scripting::commands::names::UT_GET_NEAREST_OBJECT_BY_TAG,
            &args,
        )[0],
    )
}
