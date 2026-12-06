//! Events (dev/plan.md, workstream 5): what wakes a script. An event is one of the engine's
//! structures (script.ldf's ENGINE_STRUCTURE_0): its type (script.ldf's `EVENT_TYPE_*` under
//! 1000, the scripts' own in `events_h` from 1000), its creator and target, and its arguments by
//! index, of each kind. `SignalEvent` queues one to an object, `DelayEvent` after a time and
//! perhaps to another script, and the dispatcher hands each due event to its target's script,
//! which handles it or passes it on (`HandleEvent`, usually to `rules_core`).

use std::sync::Arc;

use crate::game::combat::aoe;
use crate::game::commands::script_commands;
use crate::game::effects::suspend;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::scripting::commands::Functions;
use crate::scripting::list_scripts;
use crate::scripting::machine::{Error, Machine, Script};
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::create;

/// script.ldf's `EVENT_TYPE_SPAWN`.
pub(crate) const SPAWN: i32 = 3;

/// An event's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventData {
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    /// Its arguments by index: the event's base class, the exe's `CDataArrays` (`CScriptEvent::CScriptEvent` 0x0069BAC0
    /// constructs it first). A location's place is a vector (`SetEventLocation` 0x006585F0, `SetVector`), which is all of
    /// a location `GetEventLocation` (0x00658470) reads, the area being the creator's as it asks. Its flags no script
    /// command reads or writes (two raise sites set flag 0); a save writes every list (`CScriptEvent::WriteToSave`
    /// 0x0069BF70, `CDataArrays::WriteToSave` 0x00A5AA60).
    pub data: crate::game::data_arrays::DataArrays,
    pub resources: Vec<String>,
    /// Its effects: an APPLY_EFFECT or REMOVE_EFFECT event's effect is effect 0
    /// (`GetCurrentEffect`, effects.rs).
    pub effects: Vec<crate::game::effects::EffectData>,
    /// The engine's own event id (`SavegameEventID`) where the event is one the engine's handler takes and no script runs,
    /// kept so the save writes the event back as it was read (`CAIEvent::WriteToSave` 0x0079BF10: types 10 and 24 with their
    /// data, every other type its five base fields; `AIMaster::WriteEventQueue` 0x0064A9D0 writes each queued event whatever
    /// its id). Two kinds: a plain engine event a save held (`EBAS`, no data: `kind` is its id and `creator` its caller,
    /// `CAIEvent::ReadBaseFromSave` 0x0079BF60; `World::restore_plain_event`), and 24, a save's script-event record (SCE1)
    /// that `CCCreature::EventHandler` (0x006A25C0) places a creature by (`World::restore_location_event`), which keeps its
    /// data. None for a script event (handler id 10). It runs no script, but for 0x1D
    /// ([`crate::world::state::ai_master::NAMED_SCRIPT_EVENT`]), whose `kind` is the script's event type and which runs the script its string
    /// 0 names ([`event_handler_runs_named_script`]).
    pub plain: Option<i32>,
}

impl EventData {
    pub fn new(kind: i32) -> Self {
        Self {
            kind,
            creator: crate::scripting::value::OBJECT_INVALID,
            target: crate::scripting::value::OBJECT_INVALID,
            ..Self::default()
        }
    }
}

/// An event waiting for its time.
#[derive(Clone, Debug)]
pub struct Queued {
    /// The world timer's moment it is due at, in whole milliseconds: its day times [`DAY_MS`] and its milliseconds of
    /// that day, the (day, ms) pair the exe's `CAIEvent` keeps (+4, +8) as one count ([`World::world_ms`]).
    ///
    /// [`DAY_MS`]: crate::world::state::timer::DAY_MS
    /// [`World::world_ms`]: crate::world::World::world_ms
    pub at: i64,
    pub event: EventData,
    /// The script to run in place of the target's own (`DelayEvent`'s `scriptname`).
    pub script: Option<String>,
}

/// Where the scripts come from: a compiled script by its name (no extension).
pub trait Scripts {
    fn load(&mut self, name: &str) -> Option<Arc<Script>>;

    /// A list script's (an area list's, run once; list_scripts.rs): a row of the add-ins' PRCSCR tables whose script
    /// the install has no readable copy of (an add-in's `*_ep1` script, which counts only while Awakening is the
    /// campaign) is expected, so a host may report it more quietly than `load` does. Defaults to `load`.
    fn load_list_script(&mut self, name: &str) -> Option<Arc<Script>> {
        self.load(name)
    }
}

/// What a dispatch did: each script run and how it ended, and what the scripts printed.
#[derive(Debug, Default)]
pub struct Dispatched {
    pub ran: Vec<(String, u32, i32, Result<(), Error>)>,
    pub log: Vec<String>,
}

impl Dispatched {
    /// `later`'s runs and lines put behind this one's.
    pub fn absorb(&mut self, mut later: Dispatched) {
        self.ran.append(&mut later.ran);
        self.log.append(&mut later.log);
    }
}

/// Runs a script for `target` with `event` as its current event, through `functions` (whose
/// world it changes); nested runs (`HandleEvent`) come back through here.
pub fn run_event(
    functions: &mut Functions<'_>,
    script: &Arc<Script>,
    target: u32,
    event: EventData,
) -> Result<(), Error> {
    // `DeliverEventScript` (0x006985F0) keeps the event on the object for its script (`MOV [EBP+0x2A8], ECX`, 0x00698669) and puts
    // back the one it had after (0x00698828); `GetCurrentEvent` reads the running object's own (0x0065825F).
    let held = functions
        .game
        .world
        .script_state_mut(target)
        .map(|o| o.current_event.replace(event.clone()));
    let previous = functions.event.replace(event);
    let mut machine = Machine::default();
    machine.caller = target;
    let result = machine.run(script, functions);
    functions.event = previous;
    if let (Some(held), Some(o)) = (held, functions.game.world.script_state_mut(target)) {
        o.current_event = held;
    }
    result
}

/// script.ldf's `EVENT_TYPE_LISTENER`: what a listener is sent when an event it listens for has
/// reached its target's script (`RegisterEventListener`).
pub const LISTENER: i32 = 21;

/// The table of the engine's events, engineevents.gda (m2da_base 114): a script by event type.
const ENGINE_EVENTS: i32 = 114;

/// Whether an object has switched an event type off (`EnablevEvent`: the gate 0x00698490 over its
/// disabled set, DAOLib dev/script_commands/events.md). The module's own is the same set at +0x178 (`CCModule::IsEventEnabled`
/// 0x005FFE90: enabled when the type is not in it; `SetEventEnabled` 0x00601610, whose second argument is `bEnable`, inserts the
/// type when it is 0 and erases it otherwise, as 0x00600E40 and 0x006010C0 do for the object's).
pub(crate) fn gated(world: &World, object: u32, kind: i32) -> bool {
    world
        .script_state(object)
        .is_some_and(|o| o.disabled_events.contains(&kind))
}

/// The script `RunEventScript` (0x00698960, events.md) runs an event with on an object:
/// engineevents.gda's Script at the row whose ID is the event type where it names one (the shipped
/// table sends 33 to 36 and 65, APPLY_EFFECT to COMMAND_COMPLETE and ITEM_ONHIT, to rules_core
/// whatever the object's script); else the event's own (`own`: the wstring at the event's +0x2C, which
/// `DELAYEVENT` 0x00657F30 sets from its scriptname argument at 0x00658020; used when its length, +0x40, is not 0); else the
/// object's (+0x26C). Empty for none.
pub(crate) fn event_script(
    world: &World,
    data: Option<&dyn Data>,
    object: u32,
    kind: i32,
    own: Option<&str>,
) -> String {
    data.and_then(|d| d.m2da_string(ENGINE_EVENTS, "Script", kind, ""))
        .filter(|s| !s.is_empty())
        .or_else(|| own.filter(|s| !s.is_empty()).map(str::to_owned))
        .or_else(|| world.script_state(object).map(|o| o.script.clone()))
        .unwrap_or_default()
}

/// Delivers every queued event due by the world's time, in the order they fall due (and queued),
/// each to its target's script or the one it names; events queued by those scripts and due are
/// delivered in the same call.
///
/// As the engine delivers one to an object (0x006985F0, DAOLib dev/script_commands/events.md): the
/// script chosen as `event_script` says; an event type the object has switched off
/// (`EnablevEvent`), or no script, and the event is dropped; the target set to the object where
/// it names none; then, after its script, each listener of the target's events of the type
/// (`RegisterEventListener`) in the order they registered, once per registration, is sent a new
/// `EVENT_TYPE_LISTENER` (21), its creator the target and nothing else of the original (no
/// script command reads the event the engine parks with the listener), through the listener's own
/// gate and script; none is told when the target has switched 21 off, and a listener gone is
/// skipped.
pub fn dispatch(world: &mut World, scripts: &mut dyn Scripts, data: Option<&dyn Data>) -> Dispatched {
    dispatch_within(world, scripts, data, None)
}

/// `AIMaster::UpdateState::s_unboundedQueueLength` (0x00C0137C): above this many queued events the drain takes them all.
const UNBOUNDED_QUEUE_LENGTH: usize = 500;
/// `s_eventsPerBudgetStep` (0x00C01380), the divisor at 0x0064AE65 in `AIMaster::UpdateState` (0x0064AE30): the budget
/// grows for each 10 events queued.
const EVENTS_PER_BUDGET_STEP: usize = 10;
/// `s_budgetMicrosecondsPerStep` (0x00C01384), multiplied at 0x0064AE6F in `AIMaster::UpdateState` (0x0064AE30): 100 us
/// a step.
const BUDGET_US_PER_STEP: i64 = 100;
/// The base, the immediate 0x3E8 added at 0x0064AE76 in `AIMaster::UpdateState` (0x0064AE30): 1000 us.
const BUDGET_BASE_US: i64 = 1000;
/// The most events one dispatch delivers: this port's own bound, the exe's loop having none, so that a script which
/// signals itself on every delivery cannot hold the frame.
const MOST_EVENTS_A_DISPATCH: usize = 10_000;

/// The frame's drain of the AI events, `AIMaster::Update` (0x0064AF00) -> `AIMaster::UpdateState` (0x0064AE30), as
/// `World_Update` (0x0064B010) runs it: [`dispatch`] within a time budget of `1000 + 100 x (n / 10)` microseconds, `n` the
/// events queued as it begins. The first event always runs; before each next one the slice's clock
/// (`Clock::Microseconds`, [`crate::ai::ai_slice::SliceState::now_us`]) is read and the drain stops once the time since it
/// began is strictly past the budget: the rest wait for the next frame. No budget in the loading mode (9, the area load's
/// own world update) or with more than 500 queued, nor in a world whose frame the host does not run (a test).
///
/// The drain is made only where the exe's frame makes it ([`frame_drains`]): every queued event waits while the world
/// clocks are stopped or the mode does not run the world, and such a frame delivers nothing from the queue. A delivery
/// at once (`AIMaster::DeliverNow` 0x0064AD80) is not part of the drain and never on the queue ([`World::deliver_now`]);
/// what the deliveries at once since the last call ran and printed is handed back with this call's own.
pub fn dispatch_budgeted(world: &mut World, scripts: &mut dyn Scripts, data: Option<&dyn Data>) -> Dispatched {
    let mode = world.game_mode_controller().mode();
    let stopped = world.world_clocks_stopped();
    let area_steps = world.loading_routine() == Some(crate::game_modes::game_mode_loading::LoadRoutine::AreaLoadSteps);
    if !frame_drains(mode, stopped, world.world_held(), area_steps) {
        return world.take_delivered_now();
    }
    // 0x0064AE33 `CMP byte [ESP+0x18], 0; JZ` (the mode-9 call and character creation's are unbudgeted); 0x0064AE4A
    // `CMP EAX, [0x00C0137C]; JBE` (more than 500 queued: unbudgeted); 0x0064AE65-0x0064AE76 the budget `n / 10 * 100 + 1000`.
    let n = world.queue_len();
    let budgeted = world.slice().has_pass()
        && !matches!(mode, crate::gui::GameMode::Loading | crate::gui::GameMode::CharGen)
        && n <= UNBOUNDED_QUEUE_LENGTH;
    let budget = budgeted.then(|| {
        (
            world.slice().now_us(),
            BUDGET_BASE_US + BUDGET_US_PER_STEP * (n / EVENTS_PER_BUDGET_STEP) as i64,
        )
    });
    let mut done = world.take_delivered_now();
    let drained = dispatch_within(world, scripts, data, budget);
    done.absorb(drained);
    let made_meanwhile = world.take_delivered_now();
    done.absorb(made_meanwhile);
    done
}

/// Whether a frame in `mode` drains the AI events, by who calls `AIMaster::Update` (0x0064AF00) in the exe's frame:
/// - a mode that runs the world (its slot +0x48 true, [`crate::gui::GameMode::runs_world`]): `GameModeController::Update`
///   (0x00641F90, the slot asked at 0x00641FA8) calls `World_Update` (0x0064B010), which returns at once while the app's
///   stopped byte (+0x100) is set (0x0064B01C, `JNZ` 0x0064B027) and else drains (0x0064B047). `stopped` is that byte
///   (`CClientExoApp::SetWorldClocksStopped` 0x005D5540, set by the game's pause and by a cutscene's enter alike);
/// - character creation: its slot is false, and `GameModeCharGen::Update` (0x007193C0) calls `AIMaster::Update(0)` itself
///   every frame, with no test of the byte;
/// - the loading mode: its slot is false, and the area load steps call the drain themselves (`GameModeLoading::AreaLoadSteps`
///   0x006C8EF0, steps 4, 5 and 8), which the host's frame stands for here while the mode is at those steps (`area_steps`),
///   a cutscene's hold (`held`) alone stopping it. Before them a load's routine drains only where it says so itself (the
///   list swap's EXIT, [`controlled_exits_area`]), so a load taken this frame delivers nothing of the world it leaves;
/// - any other mode (a cutscene, a movie, the party picker, the fixed camera: slot +0x48 `Stub::ReturnFalse` 0x005C5E80), and
///   no mode at all (`JZ` 0x00641FA4): nothing calls it, and the events wait for a mode that does.
pub fn frame_drains(mode: crate::gui::GameMode, stopped: bool, held: bool, area_steps: bool) -> bool {
    match mode {
        crate::gui::GameMode::CharGen => true,
        crate::gui::GameMode::Loading => area_steps && !held,
        mode => mode.runs_world() && !stopped,
    }
}

/// [`dispatch`], stopping before an event past the budget (its start and its microseconds) where one is given.
fn dispatch_within(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    budget: Option<(i64, i64)>,
) -> Dispatched {
    let mut done = Dispatched::default();
    // Bounded, so a script that signals itself each time cannot hold the frame.
    for taken in 0..MOST_EVENTS_A_DISPATCH {
        // 0x0064AEA0-0x0064AEA9: no test for the first event (BL) or an unbounded drain; 0x0064AEAB `CALL Clock::Microseconds`,
        // 0x0064AEBE `CMP EAX, EDI; JA 0x0064AEF0` (strictly past the budget: return).
        if taken > 0
            && let Some((start, us)) = budget
            && world.slice().now_us() - start > us
        {
            break;
        }
        // 0x0064AEC4 `PopEvent`, 0x0064AED4 `ProcessEvent`: the front, whatever its kind, each one a turn of the loop the
        // budget's test above stood before.
        let (target, queued) = match world.next_due_event() {
            None => break,
            Some(crate::world::state::ai_master::Due::Handled) => continue,
            Some(crate::world::state::ai_master::Due::AreaOfEffectDestroy(aoe)) => {
                let mut functions = crate::scripting::delivery::functions(world);
                functions.game.scripts = Some(&mut *scripts);
                functions.game.tables = data;
                aoe::area_of_effect_destroy_event(&mut functions.game, aoe); // CCAreaOfEffectObject::EventHandler, 0x007E4A50
                done.log.append(&mut functions.game.take_printed());
                continue;
            }
            Some(crate::world::state::ai_master::Due::Script(target, queued)) => (target, *queued),
        };
        let kind = queued.event.kind;
        // An area's load at its step 5, between PRELOADEXIT (step 4) and POSTLOADEXIT (step 8): a new list's add-in
        // scripts run there (list_scripts.rs, 0x006C915E). Armed as PRELOADEXIT is taken, run before POSTLOADEXIT or,
        // with that held (the world map's wait in step 7, which follows step 5), at the end of this dispatch. The
        // POSTLOADEXIT goes back behind what they queued: step 5's world update delivers that (0x006C9170) before
        // step 8 queues the event.
        if matches!(kind, 39 | 43) && world.module_lists().list_scripts.due() {
            list_scripts::run_due(world, scripts, data, &mut done);
            let mut queued = queued;
            queued.at = queued.at.max(world.world_ms());
            world.queue_delayed_to(target, queued); // a queued event still (AddEventDeltaTime at 0x006C9320)
            continue;
        }
        // Step 5 goes on with `CreatePoolCreatures` for the controlled creature's area (0x006C9186, after the world update
        // and the list's scripts): the pools its scripts opened (`CreatePool`, loading mode only) get their creatures.
        if matches!(kind, 39 | 43) && std::mem::take(&mut world.pools_due) {
            let area = world
                .object(selection::controlled(world.party_state()))
                .and(world.place(selection::controlled(world.party_state())))
                .map_or(crate::scripting::value::OBJECT_INVALID, |c| c.area);
            let mut functions = crate::scripting::delivery::functions(world);
            functions.game.tables = data;
            create::create_pool_creatures(&mut functions.game, area);
            done.log.append(&mut functions.game.take_printed());
        }
        if matches!(kind, 38 | 42)
            && world
                .get(target)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Area)
        {
            world.module_lists_mut().list_scripts.preload_ran();
            world.pools_due = true;
        }
        deliver(world, scripts, data, &mut done, target, queued);
    }
    list_scripts::run_due(world, scripts, data, &mut done);
    done
}

/// The head of an object's step (`CCObject::StepCommands` 0x0073D320, the last call of `CCCreature::Update` at
/// 0x006BE958; `AIMaster::UpdateObjects` 0x0064B010 runs the steps after the drain, 0x0064AF00): a current command whose
/// sub-actions a past step finished (`World::complete` with success) and that nothing has cleared since is ended with
/// `ClearCurrentCommand(1, 1, 1, 0)` (0x0073D377): COMMAND_SUCCESSFUL, and, immediate, its COMMAND_COMPLETE run on the
/// object's script inside the end (0x00743DD0: `RunEventScript` 0x00698960 where the end's +0x4C is 1;
/// [`World::deliver_now`]), so what the handler queues is started by the same step (`StartNextCommand` 0x0073C7D0
/// follows the end, 0x0073D38B; here the host's runner, later in the frame). An object of no step (inactive, a held
/// update) keeps its command (`World::take_finished`). One object's head, at its turn in the world pass (the levels 4
/// to 0): the objects after it in the pass see what its COMMAND_COMPLETE did. The end's work is over `tables`.
pub fn end_finished_command(world: &mut World, tables: &dyn Data, id: u32) {
    let Some(command) = world.take_finished(id) else {
        return;
    };
    world.command_ended(tables, id, &command, crate::game::commands::SUCCESSFUL, true);
}

/// [`end_finished_command`] for every object in the pass's order so far, then the rest by id: what a test runs in place of
/// the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn end_finished_commands(world: &mut World, tables: &dyn Data) {
    for id in world.update_order() {
        end_finished_command(world, tables, id);
    }
}

/// The party leaves its area for another: `CCArea::RemoveObject` (0x0068B050) queues `EVENT_TYPE_EXIT` (9) to the area left,
/// the creature its creator, for the controlled creature and it alone (its id against `[[app+0xD0]+0x5C]`'s, 0x0069D2E0 at
/// 0x0068B0F7..0x0068B115: the field `GetControlledCreatureId` 0x005D5CA0 reads, `party::controlled`; not the hero,
/// party+0x1F8), through the area's disabled-set gate (0x006800F0, `deliver`'s `gated`). Both kinds of transition reach it:
/// - to another area list: the swap's first step (`GameModeLoading` state 4's 0x006C8800, state 1) takes each creature of the
///   party out of its area (0x006C8720, slot 0xFC), and its `AIMaster::Update` delivers the EXIT before the area is saved;
/// - within the list (state 5's 0x006C8420, step 0xD): the arrival (0x006C73C0) adds each party creature to the new area
///   through slot 0xF8 (`CCCreature` 0x006B6BC0 -> `CCObject::SetLocation` 0x00696F90), which, the creature's area being
///   another, first takes it out of it through slot 0xFC (`CCCreature::RemoveFromArea` 0x006B6E60 ->
///   `CCObject::RemoveFromArea` 0x00697060 -> 0x0068B050), and then adds it (`CCArea::AddObject` 0x0068BF90, which queues
///   ENTER (8) to the new area the same way): EXIT then ENTER.
///
/// Paragon lets the area left go as it writes it (`savegame::leave_areas`), where the engine keeps an area of the list in
/// memory, so the EXIT is delivered here, before that, in both cases. The camp's script (`cam000ar_all_camps`) clears
/// `MAIN_PLOT_GENERIC_PARTY_AT_CAMP` on it, the flag its ENTER set; the party's other creatures are told of nothing. Read
/// 2026-10-25 in the GOG exe; the flag's clearing seen in Eluvian (camp, world map, forest).
pub fn controlled_exits_area(world: &mut World, scripts: &mut dyn Scripts, data: Option<&dyn Data>) -> Dispatched {
    let cleared = party_leaves_area(world);
    if !queue_controlled_exit(world) && !cleared {
        return Dispatched::default();
    }
    dispatch(world, scripts, data)
}

/// `GameModeLoading::RemovePartyFromArea` (0x006C8720): each creature of the party pool (party+0x244, walked in its order at
/// 0x006C8794; the hero, always in it, and the members not in the active party too: `PlaceParty` 0x006C73C0 walks the same
/// list on the other path) taken out of its area (slot 0xFC, `CCCreature::RemoveFromArea` 0x006B6E60, at 0x006C87CD): for
/// one in an area (its slot 0xA0), `ForScript_ClearAllCommands(1, 0)` before the area's remove, so a transition's use, or
/// any order under way, ends with the area left (#299: the use of the fort's stairs stood as the hero's command on the
/// floor above). Nothing where the client has no party (`GetParty` 0x005D57C0, the JZ at 0x006C8752). Whether anything was
/// cleared.
fn party_leaves_area(world: &mut World) -> bool {
    if membership::get_party(world).is_none() {
        return false;
    }
    let mut cleared = false;
    for o in membership::pool(world) {
        cleared |= world.with_installed_tables(|f| {
            // `CCCreature::RemoveFromArea` (0x006B6E60, slot 0xFC, from 0x006C8720) up to the items' effects: the barks, the
            // path, the commands, the areas of effect.
            let cleared = script_commands::remove_from_area(&mut f.game, o);
            // Then the equipped items' effects taken off inside the same call, whether or not it was in an area
            // (`SetEquippedItemsEffectsActive(false)`, the CALL at 0x006B6F44, after the physics controller's destruction).
            suspend::set_equipped_items_effects_active(&mut f.game, o, false);
            cleared
        });
    }
    cleared
}

/// `controlled_exits_area`'s EXIT: the area the controlled creature is in hears it ([`World::area_hears_exit`]); false where
/// nobody is controlled (0x0069D2E0 null) or the controlled creature is in no area (0x00697060 tests `CCObject::Area` first).
fn queue_controlled_exit(world: &mut World) -> bool {
    let controlled = selection::controlled(world.party_state());
    let Some(area) = world.place(controlled).map(|c| c.area) else {
        return false;
    };
    world.area_hears_exit(controlled, area)
}

/// An event run at once on `target`'s script, outside the queue (`CCObject::RunEventScript` 0x00698960, as
/// `CCCreature::Update` runs AMBIENT_CONTINUE at 0x006BE68E): through its gate to its script, then its listeners, as a
/// dispatched one is.
pub(crate) fn run_event_now(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    target: u32,
    event: EventData,
) {
    let at = world.world_ms();
    deliver(
        world,
        scripts,
        data,
        done,
        target,
        Queued {
            at,
            event,
            script: None,
        },
    );
}

/// `AIMaster::ProcessEvent` (0x0064A8C0) for a script event: one event delivered to `target`, through its gate to its
/// script, then to its listeners. The drain's delivery and a delivery at once ([`World::deliver_now`]) alike.
pub(crate) fn deliver(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    target: u32,
    queued: Queued,
) {
    let kind = queued.event.kind;
    // ProcessEvent (0x0064A8C0) resolves the target by id (0x005D5840) and, if no object answers, frees the event
    // silently (0x0064A9B5): an event for a destroyed object, or for one of an area let go, is dropped here. So is one for
    // an object with no handler, neither a `CCObject` (its slot 0x18 cast, 0x0064A91D, answers none) nor an area (type 4,
    // 0x0064A95F) nor the module (type 3): the party, a world map or a pin falls through to the same free (0x0064A9BF).
    if world.get(target).is_none_or(|o| !o.kind.has_script_state()) {
        return;
    }
    if queued.event.plain == Some(crate::world::state::ai_master::NAMED_SCRIPT_EVENT) {
        event_handler_runs_named_script(world, scripts, data, done, target, queued.event);
        return;
    }
    // An area's handler (`CCArea::EventHandler` 0x0067F180) runs the area's own script straight away (`RunAreaEventScript`
    // 0x0067D6D0 passes the area's +0x38C to `CCArea::RunEventScript` 0x0067BFB0), and the module's (`CCModule::EventHandler`
    // 0x005FF850) the module's own (`CCModule::RunEventScripts` 0x005FEB00 passes its +0x1F8 to `RunEventScript`
    // 0x005FE840): engineevents.gda is not asked and the event's own script is passed over, there is no switched-off test, the
    // event's target is left as it came, and no listeners are told after. Only `CCObject`'s delivery does those.
    // The add-ins' scripts the module runs after its own (0x005FEB00's loop over +0x26C) are not run: add-ins last (the
    // ledger's note for 0x005FEB00).
    let own_script_alone = world.get(target).is_some_and(|o| {
        matches!(
            o.kind,
            crate::world::state::object::ObjectType::Area | crate::world::state::object::ObjectType::Module
        )
    });
    let name = if own_script_alone {
        world.script_state(target).map(|o| o.script.clone()).unwrap_or_default()
    } else {
        event_script(world, data, target, kind, queued.script.as_deref())
    };
    let gate = !own_script_alone && gated(world, target, kind); // CALL 0x00698633 in 0x006985F0
    if gate || name.is_empty() {
        return;
    }
    let mut event = queued.event;
    if !own_script_alone && event.target == crate::scripting::value::OBJECT_INVALID {
        event.target = target;
    }
    run_logged(world, scripts, data, done, &name, target, event);
    if !own_script_alone {
        tell_listeners(world, scripts, data, done, target, kind); // CALL 0x006986B8 in 0x006985F0
    }
}

/// `CCObject::EventHandler` (0x00698A50), its case 0x1D ([`crate::world::state::ai_master::NAMED_SCRIPT_EVENT`], `CMP EAX, 0x1d` at
/// 0x00698B2D): the event becomes the object's current one (`MOV [ESI+0x2A8], EDI` at 0x00698B36) and the script its
/// string 0 names (`CDataArrays::GetString(0)`, 0x00698BDD) is run on the object at once (`CVirtualMachine::RunScript`
/// 0x00A31E70 at 0x00698BE9). `RunEventScript` (0x00698960) has no part in it: the object's switched-off types are not
/// asked, engineevents.gda names no script for it, the event's target is left as queued and no listener is told. With no
/// string 0, or an empty one, RunScript runs nothing (its name's length test, 0x00A31EA8).
///
/// The handler's other cases are elsewhere: the script event 10 (0x00698AFD) is the rest of [`deliver`], the destroy
/// 0xB (0x00698B41) `world::destroy::deliver`. Left, each a case nothing here queues an event for (of
/// `AIMaster::AddEventDeltaTime` 0x0064ACE0's callers, the exe's own pass 10, 0xB and 0x1D alone, but the two below):
/// - 1 and 0x1C (0x00698A54, 0x00698A84), a stored script situation run (`RunScriptSituation` 0x00A320B0): queued by
///   AssignFunction and DelayFunction (0x00653C90, 0x00653D20), commands no script of the game calls and this VM does not
///   have, and by the client implementer's WaitFor and WaitUntil (0x006D3B70, 0x006D3BD0), which this host fails;
/// - 3, 4, 5, 0xE and 2 (`Play`, `OnAnimationEvent`, `AddEffect`, `RemoveEffectById`, `RemoveFromArea`) and 8 and 0x13
///   (the script of string 0 where object 0 is the caller, 0x00698BB5): no caller queues them.
///
/// Left too: the exe does not put the object's earlier current event back (+0x2A8 keeps the pointer to an event
/// `AIMaster::ProcessEvent` 0x0064A8C0 then frees); here it is put back as after any script ([`run_event`]).
pub(crate) fn event_handler_runs_named_script(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    object: u32,
    event: EventData,
) {
    let Some(name) = event.data.strings().first().filter(|s| !s.is_empty()).cloned() else {
        return;
    };
    run_logged(world, scripts, data, done, &name, object, event);
}

/// The listeners' part of `CCObject::DeliverEventScript` (0x006985F0) once the object's own script has run: each listener
/// of its events of `kind` (`FindEventEntry` 0x00697350) is sent EVENT_TYPE_LISTENER with the object as its creator.
/// The list is read again at each pass (0x0069880E) and the object's own LISTENER gate asked before each listener
/// (0x00698724), so a listener's script that switches the type off on the object, or changes the list, is seen by the
/// listeners after it. A listener that is no object is passed over (0x00698712). An object listener gets it as its own
/// event (`RunEventScript`, so through this same delivery: its gate, its target set to it); an area or the module through
/// its own script alone (`RunAreaEventScript` 0x0067D6D0, `CCModule::RunEventScripts`, its own script first), with no gate and no target set
/// (0x006987A6, 0x006987D1).
fn tell_listeners(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    target: u32,
    kind: i32,
) {
    let mut next = 0;
    while let Some(listener) = next_listener(world, target, kind, &mut next) {
        let mut heard = EventData::new(LISTENER);
        heard.creator = target;
        match world.get(listener).map(|o| o.kind) {
            Some(crate::world::state::object::ObjectType::Area | crate::world::state::object::ObjectType::Module) => {
                let name = world
                    .script_state(listener)
                    .map(|o| o.script.clone())
                    .unwrap_or_default();
                if !name.is_empty() {
                    run_logged(world, scripts, data, done, &name, listener, heard);
                }
            }
            _ => {
                let at = world.world_ms();
                let queued = Queued {
                    at,
                    event: heard,
                    script: None,
                };
                deliver(world, scripts, data, done, listener, queued);
            }
        }
    }
}

/// The next listener of `object`'s events of `kind` to tell, from index `*next` of the list as it is now, moving `*next`
/// on: none once the list is passed or the object has switched LISTENER off (0x00698724, asked before each listener). A
/// listener that is no object is passed over (0x00698712).
pub(crate) fn next_listener(world: &World, object: u32, kind: i32, next: &mut usize) -> Option<u32> {
    loop {
        let listener = *world.listeners_of(object, kind).get(*next)?;
        *next += 1;
        if gated(world, object, LISTENER) {
            continue;
        }
        if world.get(listener).is_some() {
            return Some(listener);
        }
    }
}

/// Runs one event's script on an object for `dispatch`, what it printed and how it ended kept.
fn run_logged(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    name: &str,
    runner: u32,
    event: EventData,
) {
    let kind = event.kind;
    let Some(script) = scripts.load(name) else {
        done.log.push(format!("no script {name} for event {kind} of {runner}"));
        return;
    };
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.scripts = Some(scripts);
    functions.game.tables = data;
    let result = run_event(&mut functions, &script, runner, event);
    done.log.append(&mut functions.game.take_printed());
    done.ran.push((name.to_owned(), runner, kind, result));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::machine::{Op, Script};
    use crate::world::area_objects::{ENTER, EXIT};
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    fn table() -> Table {
        Table(
            [("rec".to_owned(), Arc::new(Script::assemble("rec", vec![Op::Retn])))]
                .into_iter()
                .collect(),
        )
    }

    /// `CCArea::RemoveObject` (0x0068B050): the controlled creature's removal also makes the area not current (`SetCurrent(false)`,
    /// CALL 0x006880E0), which asks each of its objects its AI level again: a stale level of one is put right.
    #[test]
    fn the_controlled_creature_leaving_asks_the_areas_objects_their_ai_level() {
        /// Fixture: a level the update would never leave on a creature of the area (the controlled creature's level).
        const STALE_LEVEL: i32 = 4;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        crate::ai::ai_level::update_ai_level(&mut world, other);
        let fresh = crate::ai::ai_level::ai_level(&world, other);
        world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
        assert!(world.area_hears_exit(hero, area));
        assert_eq!(crate::ai::ai_level::ai_level(&world, other), fresh);
        // EXIT switched off on the area: none is queued, but the area is still made not current (both ways reach 0x006880E0).
        world.script_state_mut(area).unwrap().disabled_events.insert(EXIT);
        world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
        assert!(!world.area_hears_exit(hero, area));
        assert_eq!(crate::ai::ai_level::ai_level(&world, other), fresh);
    }

    /// RemoveObject: another object's removal, a creature not controlled or a placeable, queues no EXIT and leaves the area
    /// current, its objects not asked their AI level (the id compared at 0x0068B115, JNZ to the return 0x0068B195).
    #[test]
    fn another_object_leaving_tells_the_area_nothing() {
        /// Fixture: a level the update would not leave on the creature.
        const STALE_LEVEL: i32 = 4;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
        assert!(!world.area_hears_exit(other, area));
        assert!(!world.area_hears_exit(placeable, area));
        assert!(!world.has_queued(EXIT));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            STALE_LEVEL,
            "SetCurrent(false) not reached"
        );
    }

    /// RemoveObject: the controlled creature dead (slot 0x1D0 answering nonzero, JNZ at 0x0068B0DC) queues no EXIT and the area
    /// is not made not current: its objects keep their AI level.
    #[test]
    fn a_dead_controlled_creature_leaving_tells_the_area_nothing() {
        /// Fixture: a level the update would not leave on the creature.
        const STALE_LEVEL: i32 = 4;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
        world.set_dead_for_test(hero, true);
        assert!(!world.area_hears_exit(hero, area));
        assert!(!world.has_queued(EXIT));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            STALE_LEVEL,
            "SetCurrent(false) not reached"
        );
    }

    /// RemoveObject takes the object off the area's lists before any test (`RemoveFromObjectLists` at 0x0068B07B): the
    /// script's SetLocation of any creature into another area leaves it in the area it left no longer, EXIT or not.
    #[test]
    fn any_object_leaving_is_in_no_area_after() {
        let mut world = World::default();
        let (a, b) = (
            world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = world.hero();
        world.put_in_area(hero, a);
        let other = world.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
        crate::game::commands::script_commands::set_location(
            &mut crate::scripting::delivery::functions(&mut world).game,
            other,
            b,
            Vec3::ZERO,
            None,
        );
        assert_eq!(world.place(other).unwrap().area, b);
        assert!(!world.has_queued(EXIT));
    }

    /// The controlled creature leaving its area (0x0068B050) is the one removal that tells the area: EXIT (9) run on the
    /// area's script now, and not at all where the area has switched the type off.
    #[test]
    fn the_controlled_creature_leaving_its_area_exits_the_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        world.script_state_mut(area).unwrap().script = "rec".into();
        let hero = world.hero();
        world.put_in_area(hero, area);
        assert_eq!(crate::game::party::selection::controlled(world.party_state()), hero);
        let done = controlled_exits_area(&mut world, &mut table(), None);
        assert_eq!(
            done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
            [(area, 9)],
            "the area's script is run with EXIT"
        );
        assert_eq!(world.queue_len(), 0);
        world.script_state_mut(area).unwrap().disabled_events.insert(9);
        assert!(controlled_exits_area(&mut world, &mut table(), None).ran.is_empty());
        // A hero in no area, as a new game's before its first transition, tells none.
        world.put_in_area(hero, crate::scripting::value::OBJECT_INVALID);
        assert!(controlled_exits_area(&mut world, &mut table(), None).ran.is_empty());
    }

    /// Fixture of the AddObject tests: an area holding the controlled creature (the hero) and another creature whose AI level
    /// is stale, so that `SetCurrent(true)` (0x006880E0), which asks each of the area's objects its level, is seen. Answers
    /// the area, the hero, the other creature and the level the update gives it.
    fn area_with_a_stale_level(world: &mut World) -> (u32, u32, u32, i32) {
        /// Fixture: a level the update would not leave on the creature.
        const STALE_LEVEL: i32 = 4;
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        crate::ai::ai_level::update_ai_level(world, other);
        let fresh = crate::ai::ai_level::ai_level(world, other);
        assert_ne!(fresh, STALE_LEVEL);
        world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
        (area, hero, other, fresh)
    }

    /// `CCArea::AddObject` (0x0068BF90): the controlled creature added with the flag 1 and ENTER enabled queues ENTER due now,
    /// from the creature to the area (0x0068C0A4, 0x0068C0AB, the call at 0x0068C0C5), and the area is made current after it
    /// (SetCurrent(true) at 0x0068C0CE): its objects are asked their AI level. The event's own creator is the creature; its
    /// own target is left unset (the area is the queue entry's, and an area's delivery fills no target: only
    /// `CCObject::DeliverEventScript` does, for a `CCObject`).
    #[test]
    fn the_controlled_creature_entering_queues_enter_and_makes_the_area_current() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        assert!(world.add_object(hero, area, crate::world::area_objects::Entry::Arrival));
        let queued = world.take_due_for_test();
        let enter = queued.iter().find(|(_, e)| e.kind == ENTER).expect("ENTER queued");
        assert_eq!(
            (enter.0, enter.1.creator, enter.1.target),
            (area, hero, crate::scripting::value::OBJECT_INVALID)
        );
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) reached"
        );
    }

    /// AddObject: ENTER disabled in the area (0x0068C06F JNZ to 0x0068C0CA) queues no ENTER, but the area is made current.
    #[test]
    fn an_area_with_enter_switched_off_is_still_made_current() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        world.set_event_enabled(area, ENTER, false);
        assert!(!world.add_object(hero, area, crate::world::area_objects::Entry::Arrival));
        assert!(!world.has_queued(ENTER));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) reached"
        );
    }

    /// AddObject: the flag not 1 (SetLocation's re-add, 0x0068C061 JNZ to 0x0068C0CA) queues no ENTER, the area enabling it,
    /// but the area is made current.
    #[test]
    fn an_entry_without_the_arrival_flag_queues_no_enter() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        assert!(!world.add_object(hero, area, crate::world::area_objects::Entry::ReAdd));
        assert!(!world.has_queued(ENTER));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) reached"
        );
    }

    /// AddObject: another object's add, a creature not controlled or a placeable (slot 0x10 at 0x0068C020, the id at
    /// 0x0068C05A, both to 0x0068C0D3), queues no ENTER and leaves the area's objects' levels alone.
    #[test]
    fn another_object_entering_tells_the_area_nothing() {
        let mut world = World::default();
        let (area, _, other, fresh) = area_with_a_stale_level(&mut world);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(!world.add_object(other, area, crate::world::area_objects::Entry::Arrival));
        assert!(!world.add_object(placeable, area, crate::world::area_objects::Entry::Arrival));
        assert!(!world.has_queued(ENTER));
        assert_ne!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) not reached"
        );
    }

    /// SetLocation with mode 1 (`SET_LOCATION_MODE_READD`) reaches AddObject with the flag 0 (`param_3 != 1`): the controlled
    /// creature, in no area before (so no RemoveObject and its SetCurrent(false) run first), is added with no ENTER and the
    /// area made current, its objects asked their level.
    #[test]
    fn a_readd_makes_the_area_current_without_enter() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        world.put_in_area(hero, crate::scripting::value::OBJECT_INVALID);
        crate::game::commands::script_commands::class_set_location(
            &mut crate::scripting::delivery::functions(&mut world).game,
            hero,
            area,
            Vec3::ZERO,
            crate::game::commands::script_commands::SET_LOCATION_MODE_READD,
        );
        assert!(!world.has_queued(ENTER));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) reached"
        );
    }

    /// AddObject puts any object in the area's lists, before any test (AddToObjectLists at 0x0068C00E): a creature not
    /// controlled moved by SetLocation is listed in the area it is added to.
    #[test]
    fn any_object_entering_is_listed_in_the_area() {
        let mut world = World::default();
        let (a, b) = (
            world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = world.hero();
        world.put_in_area(hero, a);
        let other = world.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
        crate::game::commands::script_commands::set_location(
            &mut crate::scripting::delivery::functions(&mut world).game,
            other,
            b,
            Vec3::ZERO,
            None,
        );
        assert_eq!(world.place(other).unwrap().area, b);
        assert!(world.objects_by_x(b).contains(&other));
        assert!(!world.objects_by_x(a).contains(&other));
        assert!(!world.has_queued(ENTER));
    }

    /// `CCArea::IsEventTypeEnabled` (0x006800F0): a type not in the area's disabled set counts 0 and answers enabled
    /// (SETZ at 0x00680139), so AddObject queues ENTER to the area from the controlled creature, the event naming the
    /// creature as its creator and no target.
    #[test]
    fn an_areas_event_type_never_switched_off_is_enabled() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        assert!(world.add_object(hero, area, crate::world::area_objects::Entry::Arrival));
        let queued = world.take_due_for_test();
        assert_eq!(
            queued
                .iter()
                .map(|(to, e)| (*to, e.kind, e.creator, e.target))
                .collect::<Vec<_>>(),
            [(area, ENTER, hero, crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// IsEventTypeEnabled looks up the one type asked (equal_range on it, 0x00680103): EXIT disabled leaves ENTER enabled,
    /// and ENTER disabled leaves EXIT enabled.
    #[test]
    fn an_areas_event_switch_is_for_its_own_type_alone() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        world.set_event_enabled(area, EXIT, false);
        assert!(world.add_object(hero, area, crate::world::area_objects::Entry::Arrival));
        assert!(world.has_queued(ENTER));
        world.take_due_for_test();
        world.set_event_enabled(area, EXIT, true);
        world.set_event_enabled(area, ENTER, false);
        assert!(world.area_hears_exit(hero, area));
        assert!(world.has_queued(EXIT));
    }

    /// #299: a party creature taken out of its area has its commands cleared hard (0x006B6E60's ClearAllCommands(1, 0)):
    /// the use of a transition under way ends, the queue goes, a static command stays.
    #[test]
    fn the_party_leaving_an_area_drops_its_orders() {
        use crate::game::commands::{CommandData, USE_OBJECT, WAIT};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        world.orders_mut(hero).unwrap().current = Some(CommandData {
            kind: USE_OBJECT,
            ..CommandData::default()
        });
        world.orders_mut(hero).unwrap().commands.push_back(CommandData {
            kind: WAIT,
            ..CommandData::default()
        });
        world.orders_mut(hero).unwrap().commands.push_back(CommandData {
            kind: WAIT,
            is_static: true,
            ..CommandData::default()
        });
        controlled_exits_area(&mut world, &mut table(), None);
        let o = world.orders(hero).unwrap();
        assert!(o.current.is_none(), "the use under way ended");
        assert_eq!(o.commands.len(), 1);
        assert!(o.commands[0].is_static, "a static command stays");
    }

    /// A creature in `area` with one order under way (a WAIT, not static), for the RemovePartyFromArea tests.
    fn ordered(world: &mut World, tag: &str, area: u32) -> u32 {
        let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        world.orders_mut(o).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..crate::game::commands::CommandData::default()
        });
        o
    }

    /// `GameModeLoading::RemovePartyFromArea` (0x006C8720): with no party (`GetParty` 0x005D57C0 answering 0, the JZ at
    /// 0x006C8752) no creature is taken out of its area: the hero's and a pool member's orders stay.
    #[test]
    fn taking_the_party_out_does_nothing_with_no_party() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let f = ordered(&mut world, "f", area);
        crate::game::party::membership::set_follower_state(&mut world, f, crate::game::party::membership::ACTIVE);
        world.orders_mut(hero).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..crate::game::commands::CommandData::default()
        });
        let party = world.party();
        world.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&world), None);
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.orders(hero).unwrap().current.is_some());
        assert!(world.orders(f).unwrap().current.is_some());
    }

    /// RemovePartyFromArea walks the party pool (party+0x244), not the active party: a follower AVAILABLE in the pool but not
    /// in the party is taken out of its area (slot 0xFC at 0x006C87CD) as an active one is, its orders cleared hard.
    #[test]
    fn taking_the_party_out_takes_every_pool_member_out_of_its_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let active = ordered(&mut world, "active", area);
        let parked = ordered(&mut world, "parked", area);
        crate::game::party::membership::set_follower_state(&mut world, active, crate::game::party::membership::ACTIVE);
        crate::game::party::membership::set_follower_state(
            &mut world,
            parked,
            crate::game::party::membership::AVAILABLE,
        );
        assert!(crate::game::party::membership::pool(&world).contains(&parked));
        assert!(
            !crate::game::party::membership::members(&world).contains(&parked),
            "in the pool, not the party"
        );
        world.orders_mut(hero).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..crate::game::commands::CommandData::default()
        });
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.orders(hero).unwrap().current.is_none(), "the hero is in the pool");
        assert!(world.orders(active).unwrap().current.is_none());
        assert!(
            world.orders(parked).unwrap().current.is_none(),
            "a pool member out of the party too"
        );
    }

    /// Only the pool's ids are looked up (`GetCreatureById` at 0x006C87BA on each entry of party+0x244): a creature of the
    /// same area that is not in the pool is not walked, and keeps its area and its order.
    #[test]
    fn taking_the_party_out_leaves_a_creature_not_in_the_pool() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let stranger = ordered(&mut world, "stranger", area);
        assert!(!crate::game::party::membership::pool(&world).contains(&stranger));
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.orders(stranger).unwrap().current.is_some());
        assert_eq!(world.place(stranger).unwrap().area, area);
    }

    /// A pool creature in no area goes through slot 0xFC too, but `CCCreature::RemoveFromArea` clears commands only where it has
    /// an area (slot 0xA0, 0x006B6EA6): its order stays.
    #[test]
    fn taking_the_party_out_leaves_the_orders_of_a_member_in_no_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let away = ordered(&mut world, "away", crate::scripting::value::OBJECT_INVALID);
        crate::game::party::membership::set_follower_state(&mut world, away, crate::game::party::membership::AVAILABLE);
        assert!(crate::game::party::membership::pool(&world).contains(&away));
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.orders(away).unwrap().current.is_some());
    }

    /// A non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool member), so
    /// RemovePartyFromArea does not walk it: it stays in its area with its orders.
    #[test]
    fn taking_the_party_out_leaves_a_follower_its_orders() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let dog = ordered(&mut world, "dog", area);
        assert!(crate::game::party::membership::add_non_party_follower(
            &mut crate::scripting::delivery::functions(&mut world).game,
            dog
        ));
        assert!(!crate::game::party::membership::pool(&world).contains(&dog));
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.orders(dog).unwrap().current.is_some());
        assert_eq!(world.place(dog).unwrap().area, area);
    }

    /// An area load's step 5 (0x006C9186, `GameModeLoading::AreaLoadSteps`): the pools a script opened in the loading mode get their
    /// creatures after the area's PRELOADEXIT and before its POSTLOADEXIT is delivered, in the controlled creature's area.
    #[test]
    fn a_pools_creatures_are_made_between_preloadexit_and_postloadexit() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        crate::game::party::selection::set_selection(&mut world, hero, false);
        world
            .game_mode_controller_mut()
            .set_mode_for_test(crate::gui::GameMode::Loading);
        assert!(world.create_pool(area, "arl101cr_undead.utc", 4));
        for kind in [38, 39] {
            let mut e = EventData::new(kind);
            e.target = area;
            let at = world.world_ms();
            world.queue(Queued {
                at,
                event: e,
                script: None,
            });
        }
        dispatch(&mut world, &mut table(), Some(&crate::test_support::EveryTemplate));
        let slots = world.pool(area, "arl101cr_undead.utc").unwrap().to_vec();
        assert_eq!(slots.len(), 4);
        assert!(slots.iter().all(|&s| world.activity(s).is_some_and(|o| !o.active)));
        assert!(world.first_available_pooled(area, "arl101cr_undead.utc").is_some());
    }

    /// The EXIT's creator is the controlled creature (`[[app+0xD0]+0x5C]`, 0x0069D2E0 at 0x0068B0F7), not the hero: with a
    /// follower controlled the hero's leaving tells the area nothing, the follower's does. Nobody controlled, no EXIT. The
    /// event's own target is left unset (`CCArea::RemoveObject` writes its type and creator alone).
    #[test]
    fn the_exit_is_the_controlled_creatures_not_the_heros() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        let follower = world.add(ObjectType::Creature, "f", "f", 0, Vec3::ZERO);
        for o in [hero, follower] {
            world.put_in_area(o, area);
        }
        crate::game::party::selection::set_selection(&mut world, follower, false);
        assert!(queue_controlled_exit(&mut world));
        let queued = world.next_due().expect("an EXIT");
        assert_eq!(
            (queued.event.kind, queued.event.creator, queued.event.target),
            (9, follower, crate::scripting::value::OBJECT_INVALID)
        );
        world.party_state_mut().selection.put(&[]);
        assert!(!queue_controlled_exit(&mut world));
        assert_eq!(world.queue_len(), 0);
    }
}

#[cfg(test)]
// The area's EXIT on the controlled creature's leaving and the plot action's event, left here for the world's areas and
// the plot actions; the queue's and the delivery's requirements are scripting/contract_tests.
mod events_tests {
    use crate::test_support::world;
    use std::collections::HashMap;
    use std::sync::Arc;

    use crate::scripting::events::Scripts;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;

    /// Scripts by name.
    #[derive(Default)]
    struct Table(HashMap<String, Arc<Script>>);

    impl Table {
        fn with(mut self, name: &str, ops: Vec<Op>) -> Self {
            let mut ops = ops;
            ops.push(Op::Retn);
            self.0.insert(name.into(), Arc::new(Script::assemble(name, ops)));
            self
        }
    }

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// `CCArea::RemoveObject` 0x0068B050: the controlled creature leaving sends EXIT to the area, unless it is dead
    /// (0x0068B0DC jumps over it when `IsDead` answers nonzero).
    #[test]
    fn remove_object_0x0068b050_sends_no_exit_for_a_dead_controlled_creature() {
        let (mut w, area) = world();
        w.script_state_mut(area).unwrap().script = "rec".into();
        let hero = w.hero();
        let mut scripts = Table::default().with("rec", Vec::new());
        let alive = crate::scripting::events::controlled_exits_area(&mut w, &mut scripts, None);
        assert_eq!(
            alive.ran.len(),
            1,
            "a living controlled creature's leaving runs the area's EXIT"
        );
        crate::test_support::set_health(&mut w, hero, 0.0);
        let dead = crate::scripting::events::controlled_exits_area(&mut w, &mut scripts, None);
        assert!(dead.ran.is_empty(), "a dead one sends none");
    }

    /// `ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480: the event (type 0x44) is made by the controlled creature (the
    /// attribute at creature+4, 0x006FC535), carries the action's id as int 0 and leaves its target (+0x28) invalid.
    #[test]
    fn use_plot_action_message_0x006fc480_is_made_by_the_controlled_creature_with_no_target() {
        let (w, _) = world();
        let hero = w.hero();
        let e = crate::world::objects::plot_actions::use_plot_action_event(hero, 9);
        assert_eq!(e.kind, 0x44);
        assert_eq!(e.creator, hero, "0x006FC535");
        assert_eq!(e.target, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(e.data.ints(), [9]);
    }
}
