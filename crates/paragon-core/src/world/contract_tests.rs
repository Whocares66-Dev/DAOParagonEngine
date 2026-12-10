//! The world's requirements (the world's state and the areas as the exe has them, GOG 1.05: the world timer, the object
//! table, the AI master's queue and passes, the client master's shown list, the base object, its variables; the module,
//! the area list, the area and its lists, teams, rooms, creature tree and pools, an area's load and a transition), each
//! the description of the one test that checks it, a file a mechanism under `contract_tests/`. A test changes the world
//! as a script does (the script commands, through [`call`]), as the frame does (the clock's advance and the
//! controller's switch, [`frame`]; the AI master's drain, [`drain`]), as an area's load or a transition does, or as a
//! save's load does, and reads what a script reads, an event a script hears, what the host is told or what a save
//! writes.
//!
//! Each requirement is in the crate's form ([contract tests](crate#contract-tests)). Every test is set up and reads the
//! world through the shared set-ups, calls and readers in this module and its fixture modules.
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
//! - `the module`: `world/module.rs` and GetModule and GetObjectByTag in
//!   `scripting/commands/machine/object_identity.rs` (`CCModule`: the tag index, the module's own events).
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
//! - Left in place in this area's files, as other areas' tests, each for that area's rollout: the placeables' and
//!   plots' (world/objects/tests.rs, placeables.rs, plot_actions.rs; the codex's in world/codex.rs), the
//!   conversations', the effects', combat's, the commands' and the creature's (named in each group's mapping);
//!   movement's (the physics controllers, capsules and the creature contact test of world/placement.rs) and
//!   pathfinding's (its `is_segment_clear_of_creatures` there); scripting events' (an object's SPAWN at its read and a
//!   trigger's first entry, world/area.rs) and the script commands' (world/game.rs, world/objects/script_commands.rs);
//!   items' (an item's destructor, world/state/object_table.rs); animation's (the anim controller's release,
//!   world/objects/scene.rs); the input's (hover and use, world/interact.rs).
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! The clock, the queue and the passes:
//! 1. Due times are seconds, not the exe's (day, whole millisecond). The exe files an event at `WorldTime` plus the
//!    delay, a (day, ms) pair compared by `CompareTimes` 0x00A35BE0; `Queued::at` is an `f64` of `WorldClock::now`,
//!    which is not quantised (world/state/ai_master.rs `add_event_delta_time_by`, `insert_now`, `insert_later`). Two
//!    events queued in different frames for the same millisecond tie in the exe and are decided by the insert rule;
//!    here they need not tie. queue.rs puts every event at whole milliseconds, where both agree; a sub-millisecond
//!    pair's order is not asked.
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
//! 13. Settled at family 1's visit: with nobody controlled, or the controlled creature in no area, the area load's
//!     steps raise neither AREALOAD_SPECIAL, PRELOADEXIT nor POSTLOADEXIT, as `GameModeLoading::AreaLoadSteps`
//!     0x006C8EF0 asks at steps 3, 4 and 8 (area_load.rs).
//! 14. The arrival's read (`GameModeLoading::UpdateAreaTransition` 0x006C7380 running `ReadArrivalPoint` 0x006C7080)
//!     has no one core function: transition.rs states the rule over the pieces the app's host joins
//!     (world/transition.rs `is_current_area`, `same_list`, `arrival_load_kind`, `World::update_area_transition`)
//!     through a closure. Settled when the read is one core function the loading mode calls.
//! 15. A post-campaign save's move of the hero (`GameModeLoading::Worker` 0x006C6520 state 5) leaves the trigger's EXIT
//!     and ENTER queued for the save's queue write (state 7, 0x006C6943). save_entry.rs asserts that they are queued,
//!     in that order; their delivery after the save is left to the loading mode's requirements (game modes).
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

use crate::game::commands::{LOCATION, Location};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::{Dispatched, Scripts, dispatch_budgeted};
use crate::scripting::machine::Script;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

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

mod activity_fixtures;
mod area_list_fixtures;
mod area_load_fixtures;
mod area_object_fixtures;
mod clock_fixtures;
mod creation_fixtures;
mod creature_tree_fixtures;
mod event_fixtures;
mod instance_fixtures;
mod location_fixtures;
mod object_table_fixtures;
mod placement_fixtures;
mod pool_fixtures;
mod room_fixtures;
mod save_entry_fixtures;
mod scene_fixtures;
mod shape_fixtures;
mod transition_fixtures;
mod update_fixtures;
mod variable_fixtures;

use activity_fixtures::*;
pub(super) use activity_fixtures::{joins_party, talking};
use area_list_fixtures::*;
use area_load_fixtures::*;
use area_object_fixtures::*;
use clock_fixtures::*;
use creation_fixtures::*;
use creature_tree_fixtures::*;
use event_fixtures::*;
use instance_fixtures::*;
use location_fixtures::*;
pub(super) use location_fixtures::{class_set_location, controlled_in_area, faced, stand_at};
use object_table_fixtures::*;
use placement_fixtures::*;
use pool_fixtures::*;
use room_fixtures::*;
use save_entry_fixtures::*;
use scene_fixtures::*;
use shape_fixtures::*;
use transition_fixtures::*;
use update_fixtures::*;
use variable_fixtures::*;

/// A world, its area, and the hero standing in it, inactive (it perceives and is perceived by none, and takes no turn
/// of its own), the time slice's real clock still: what most tests start from.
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
    dispatch_budgeted(w, &mut NoScripts, &crate::game::NO_TABLES)
}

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

/// Nobody controlled: the selection emptied, as before the hero joins (`CClientExoApp::GetControlledCreature`
/// 0x005D5CC0 null).
pub(super) fn nobody_controlled(w: &mut World) {
    w.party_state_mut().selection.put(&[]);
}

/// A script command run by `caller` over `cells` pushed as they are (the last on top) with `args` arguments: whether
/// the script went on, and the stack it leaves.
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

/// The object a cell holds.
pub(super) fn object_of(v: &Value) -> u32 {
    match v {
        Value::Object(o) => *o,
        v => panic!("a cell that is no object: {v:?}"),
    }
}
