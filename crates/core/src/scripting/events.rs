//! Events (dev/plan.md, workstream 5): what wakes a script. An event is one of the engine's
//! structures (script.ldf's ENGINE_STRUCTURE_0): its type (script.ldf's `EVENT_TYPE_*` under
//! 1000, the scripts' own in `events_h` from 1000), its creator and target, and its arguments by
//! index, of each kind. `SignalEvent` queues one to an object, `DelayEvent` after a time and
//! perhaps to another script, and the dispatcher hands each due event to its target's script,
//! which handles it or passes it on (`HandleEvent`, usually to `rules_core`).

use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::scripting::machine::{Error, Machine, Script};
use crate::world::World;

/// script.ldf's `EVENT_TYPE_SPAWN`.
pub(crate) const SPAWN: i32 = 3;

/// An event's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventData {
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub locations: Vec<crate::game::commands::Location>,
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
    /// The world's time it is due at, in seconds.
    pub at: f64,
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
        .world
        .get_mut(target)
        .map(|o| o.current_event.replace(event.clone()));
    let previous = functions.event.replace(event);
    let mut machine = Machine::default();
    machine.caller = target;
    let result = machine.run(script, functions);
    functions.event = previous;
    if let (Some(held), Some(o)) = (held, functions.world.get_mut(target)) {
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
    world.get(object).is_some_and(|o| o.disabled_events.contains(&kind))
}

/// The script `RunEventScript` (0x00698960, events.md) runs an event with on an object:
/// engineevents.gda's Script at the row whose ID is the event type where it names one (the shipped
/// table sends 33 to 36 and 65, APPLY_EFFECT to COMMAND_COMPLETE and ITEM_ONHIT, to rules_core
/// whatever the object's script); else the event's own (`own`: the wstring at the event's +0x2C, which
/// `DELAYEVENT` 0x00657F30 sets from its scriptname argument at 0x00658020; used when its length, +0x40, is not 0); else the
/// object's (+0x26C). Empty for none.
pub(crate) fn event_script(
    world: &World,
    data: Option<&dyn crate::world::game::Data>,
    object: u32,
    kind: i32,
    own: Option<&str>,
) -> String {
    data.and_then(|d| d.m2da_string(ENGINE_EVENTS, "Script", kind, ""))
        .filter(|s| !s.is_empty())
        .or_else(|| own.filter(|s| !s.is_empty()).map(str::to_owned))
        .or_else(|| world.get(object).map(|o| o.script.clone()))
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
pub fn dispatch(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
) -> Dispatched {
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
/// clocks are stopped or the mode does not run the world. A delivery at once (`AIMaster::DeliverNow` 0x0064AD80) is
/// not part of the drain in the exe and asks neither: one left on the queue by a caller with no script runner is
/// made in such a frame all the same ([`deliveries_at_once`]).
pub fn dispatch_budgeted(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
) -> Dispatched {
    let mode = world.interface.game_mode;
    let stopped = world.interface.animation_pause.clocks_are_stopped();
    if !frame_drains(mode, stopped, world.world_held()) {
        return deliveries_at_once(world, scripts, data);
    }
    // 0x0064AE33 `CMP byte [ESP+0x18], 0; JZ` (the mode-9 call and character creation's are unbudgeted); 0x0064AE4A
    // `CMP EAX, [0x00C0137C]; JBE` (more than 500 queued: unbudgeted); 0x0064AE65-0x0064AE76 the budget `n / 10 * 100 + 1000`.
    let n = world.queue_len();
    let budgeted = world.slice.has_pass()
        && !matches!(mode, crate::gui::GameMode::Loading | crate::gui::GameMode::CharGen)
        && n <= UNBOUNDED_QUEUE_LENGTH;
    let budget = budgeted.then(|| {
        (
            world.slice.now_us(),
            BUDGET_BASE_US + BUDGET_US_PER_STEP * (n / EVENTS_PER_BUDGET_STEP) as i64,
        )
    });
    dispatch_within(world, scripts, data, budget)
}

/// The deliveries at once a frame that does not drain still makes: `AIMaster::DeliverNow` (0x0064AD80) runs its event
/// through `ProcessEvent` (0x0064A8C0) inside the call that raised it (the tutorial control's `SendEvent` 0x00693290,
/// `QueueCommand`'s PLAYER_COMMAND_ADDED at 0x0073CDD1), paused or not. Here such an event is on the queue where its
/// caller had no script runner ([`World::take_delivery_at_once`]), and this runs each one, and what it raises at
/// once in turn; an event queued through `AddEventDeltaTime` stays for a frame that drains. A bridge until the
/// frame's spine gives the delivery at once its one owner (#350).
fn deliveries_at_once(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
) -> Dispatched {
    let mut done = Dispatched::default();
    // Bounded as the drain is, so a script that signals itself at once each time cannot hold the frame.
    for _ in 0..MOST_EVENTS_A_DISPATCH {
        let Some((target, queued)) = world.take_delivery_at_once() else {
            break;
        };
        deliver(world, scripts, data, &mut done, target, queued);
    }
    done
}

/// Whether a frame in `mode` drains the AI events, by who calls `AIMaster::Update` (0x0064AF00) in the exe's frame:
/// - a mode that runs the world (its slot +0x48 true, [`crate::gui::GameMode::runs_world`]): `GameModeController::Update`
///   (0x00641F90, the slot asked at 0x00641FA8) calls `World_Update` (0x0064B010), which returns at once while the app's
///   stopped byte (+0x100) is set (0x0064B01C, `JNZ` 0x0064B027) and else drains (0x0064B047). `stopped` is that byte
///   (`CClientExoApp::SetWorldClocksStopped` 0x005D5540, set by the game's pause and by a cutscene's enter alike);
/// - character creation: its slot is false, and `GameModeCharGen::Update` (0x007193C0) calls `AIMaster::Update(0)` itself
///   every frame, with no test of the byte;
/// - the loading mode: its slot is false, and its own steps call the drain (`GameModeLoading::AreaLoadSteps` 0x006C8EF0,
///   `UpdateGameLoad` 0x006C76F0, `UpdateAreaListSwap` 0x006C8800), which the host's frame stands for here while the mode
///   lasts, a cutscene's hold (`held`) alone stopping it;
/// - any other mode (a cutscene, a movie, the party picker, the fixed camera: slot +0x48 `Stub::ReturnFalse` 0x005C5E80), and
///   no mode at all (`JZ` 0x00641FA4): nothing calls it, and the events wait for a mode that does.
pub fn frame_drains(mode: crate::gui::GameMode, stopped: bool, held: bool) -> bool {
    match mode {
        crate::gui::GameMode::CharGen => true,
        crate::gui::GameMode::Loading => !held,
        mode => mode.runs_world() && !stopped,
    }
}

/// [`dispatch`], stopping before an event past the budget (its start and its microseconds) where one is given.
fn dispatch_within(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
    budget: Option<(i64, i64)>,
) -> Dispatched {
    let mut done = Dispatched::default();
    // QueueCommand's modal check for the use-ability commands the host queued (modal.rs).
    done.log.extend(crate::game::combat::modal::run_queued_ability_checks(
        world, scripts, data,
    ));
    // Bounded, so a script that signals itself each time cannot hold the frame.
    for taken in 0..MOST_EVENTS_A_DISPATCH {
        // 0x0064AEA0-0x0064AEA9: no test for the first event (BL) or an unbounded drain; 0x0064AEAB `CALL Clock::Microseconds`,
        // 0x0064AEBE `CMP EAX, EDI; JA 0x0064AEF0` (strictly past the budget: return).
        if taken > 0
            && let Some((start, us)) = budget
            && world.slice.now_us() - start > us
        {
            break;
        }
        // 0x0064AEC4 `PopEvent`, 0x0064AED4 `ProcessEvent`: the front, whatever its kind, each one a turn of the loop the
        // budget's test above stood before.
        let (target, queued) = match world.next_due_event() {
            None => break,
            Some(crate::world::state::ai_master::Due::Handled) => continue,
            Some(crate::world::state::ai_master::Due::AreaOfEffectDestroy(aoe)) => {
                let mut functions = Functions::new(world);
                functions.scripts = Some(&mut *scripts);
                functions.data = data;
                functions.area_of_effect_destroy_event(aoe); // CCAreaOfEffectObject::EventHandler, 0x007E4A50
                done.log.append(&mut functions.log);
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
        if matches!(kind, 39 | 43) && world.list_scripts.due() {
            crate::scripting::list_scripts::run_due(world, scripts, data, &mut done);
            let mut queued = queued;
            queued.at = queued.at.max(world.now);
            world.queue_delayed_to(target, queued); // a queued event still (AddEventDeltaTime at 0x006C9320)
            continue;
        }
        // Step 5 goes on with `CreatePoolCreatures` for the controlled creature's area (0x006C9186, after the world update
        // and the list's scripts): the pools its scripts opened (`CreatePool`, loading mode only) get their creatures.
        if matches!(kind, 39 | 43) && std::mem::take(&mut world.pools_due) {
            let area = world
                .object(crate::game::party::selection::controlled(world))
                .map_or(crate::scripting::value::OBJECT_INVALID, |c| c.area);
            let mut functions = Functions::new(world);
            functions.data = data;
            functions.create_pool_creatures(area);
            done.log.append(&mut functions.log);
        }
        if matches!(kind, 38 | 42)
            && world
                .get(target)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Area)
        {
            world.list_scripts.preload_ran();
            world.pools_due = true;
        }
        deliver(world, scripts, data, &mut done, target, queued);
    }
    crate::scripting::list_scripts::run_due(world, scripts, data, &mut done);
    done
}

/// The heads of the objects' steps (`CCObject::StepCommands` 0x0073D320, the last call of `CCCreature::Update` at
/// 0x006BE958; World_Update 0x0064B010 runs them after AIMaster::Update's drain, 0x0064AF00): each current command whose
/// sub-actions a past step finished (`World::complete` with success) and that nothing has cleared since is ended with
/// `ClearCurrentCommand(1, 1, 1, 0)` (0x0073D377): COMMAND_SUCCESSFUL, and, immediate, its COMMAND_COMPLETE run at once on
/// the object's script inside the end (0x00743DD0: `RunEventScript` 0x00698960 where the end's +0x4C is 1), so what the
/// handler queues is started by the same step (StartNextCommand 0x0073C7D0 follows the end, 0x0073D38B; here the host's
/// runner, later in the frame). Objects of no step (inactive, a held update) keep theirs (`World::take_finished`).
/// One object's head, at its turn in the world pass (World_Update's levels 4 to 0): the objects after it in the pass see
/// what its COMMAND_COMPLETE did. With no `scripts` (a host without them, a test) the COMMAND_COMPLETE is left on the queue
/// for the next dispatch.
pub fn end_finished_command(
    world: &mut World,
    scripts: Option<&mut (dyn Scripts + '_)>,
    data: Option<&dyn crate::world::game::Data>,
    id: u32,
    done: &mut Dispatched,
) {
    let Some(command) = world.take_finished(id) else {
        return;
    };
    world.command_ended(id, &command, crate::game::commands::SUCCESSFUL, true);
    // A silent command sent none (`EndShared` 0x007469EE): an earlier end's still waiting is not this one's.
    if !command.silent
        && let Some(scripts) = scripts
        && let Some(complete) = world.take_last_queued(id, crate::game::commands::COMMAND_COMPLETE)
    {
        deliver(world, scripts, data, done, id, complete);
    } else {
        // No handler to wait for (a host without scripts, a test).
        world.finish_ends(id);
    }
}

/// [`end_finished_command`] for every object in the pass's order so far, then the rest by id: what a test runs in place of
/// the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn end_finished_commands(
    world: &mut World,
    mut scripts: Option<&mut dyn Scripts>,
    data: Option<&dyn crate::world::game::Data>,
) -> Dispatched {
    let mut done = Dispatched::default();
    for id in world.update_order() {
        end_finished_command(world, scripts.as_deref_mut(), data, id, &mut done);
    }
    done
}

/// script.ldf's `EVENT_TYPE_EXIT`: the type `CCArea::RemoveObject` writes at +0x20 of its event (0x0068B14C).
pub(crate) const EXIT: i32 = 9;
/// script.ldf's `EVENT_TYPE_ENTER`: the type `CCArea::AddObject` writes at +0x20 of its event (0x0068C0A4).
pub(crate) const ENTER: i32 = 8;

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
pub fn controlled_exits_area(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
) -> Dispatched {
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
    if crate::game::party::membership::get_party(world).is_none() {
        return false;
    }
    let mut cleared = false;
    for o in crate::game::party::membership::pool(world) {
        // `CCCreature::RemoveFromArea` (0x006B6E60) up to the items' effects: the barks, the path, the commands, the areas of effect.
        cleared |= crate::game::commands::script_commands::remove_from_area(
            &mut crate::scripting::commands::Functions::new(world),
            o,
        ); // slot 0xFC, from 0x006C8720
        // Then the equipped items' effects taken off, whether or not it was in an area (`SetEquippedItemsEffectsActive(false)`, the
        // CALL at 0x006B6F44, after the physics controller's destruction), the host to run ([`crate::game::effects::apply_requested_effects`]).
        crate::game::effects::request_equipped_items_effects_active(world, o, false);
    }
    cleared
}

/// `controlled_exits_area`'s EXIT queued, due now: false where nobody is controlled (0x0069D2E0 null) or the controlled
/// creature is in no area (0x00697060 tests `CCObject::Area` first).
fn queue_controlled_exit(world: &mut World) -> bool {
    let controlled = crate::game::party::selection::controlled(world);
    let Some(area) = world.get(controlled).map(|c| c.area) else {
        return false;
    };
    queue_exit_of(world, controlled, area)
}

/// Part of `CCArea::RemoveObject` (0x0068B050): its EXIT for any removal of an object from `area`, not the transitions' alone: the script's
/// `SetLocation` takes a creature out of the area it is in (`CCObject::SetLocation` 0x00696F90 -> `RemoveFromArea` 0x00697060), so
/// the controlled creature's leaving by it queues the same EXIT (the id compared at 0x0068B115). Whether one was queued.
pub(crate) fn queue_exit_of_removed(world: &mut World, object: u32, area: u32) -> bool {
    object == crate::game::party::selection::controlled(world) && queue_exit_of(world, object, area)
}

/// The other half of `CCArea::AddObject` (0x0068BF90), reached from `CCObject::SetLocation` (0x00696F90 at 0x00697001) as the
/// object is added to `area`, after its lists (`add_to_object_lists`). It goes on only for a creature (slot 0x10, 0x0068C01C)
/// that is the controlled one (its id against `[[app+0xD0]+0x5C]`'s, 0x0068C05A, as the exit's, `party::controlled`).
/// With `enter` (the flag argument 1, 0x0068C061: SetLocation's `param_3 != 1`, so false for a re-add,
/// `SET_LOCATION_MODE_READD`, and true for the script's command and the LOCATION event, which pass 0 at 0x0065B448 and
/// 0x006A26AF) and ENTER enabled in the area (`IsEventTypeEnabled` 0x006800F0 with 8, called at 0x0068C067, tested at
/// 0x0068C06F), `EVENT_TYPE_ENTER` is queued to the area from the creature, due now (`AIMaster::AddEventDeltaTime(0, 0, ..)`,
/// the call at 0x0068C0C5). Then, ENTER queued or not, the area is made current (`CCArea::SetCurrent(true)`, CALL 0x006880E0
/// at 0x0068C0CE): its objects asked their AI level ([`crate::ai::ai_level::set_current`]). Whether ENTER was queued.
pub(crate) fn area_add_object(world: &mut World, object: u32, area: u32, enter: bool) -> bool {
    if object != crate::game::party::selection::controlled(world)
        || !world
            .get(object)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        || !world
            .get(area)
            .is_some_and(|a| a.kind == crate::world::state::object::ObjectType::Area)
    {
        return false;
    }
    let queued = enter && !gated(world, area, ENTER);
    if queued {
        let mut event = EventData::new(ENTER);
        (event.creator, event.target) = (object, area);
        let at = world.now;
        world.queue_delayed(Queued {
            at,
            event,
            script: None,
        }); // CALL 0x0064ACE0 at 0x0068C0C5
    }
    crate::ai::ai_level::set_current(world, area); // CALL 0x006880E0 at 0x0068C0CE
    queued
}

/// The EXIT queued to `area`, from `controlled`, due now. False where `area` is no area, or the creature is dead.
fn queue_exit_of(world: &mut World, controlled: u32, area: u32) -> bool {
    // A dead controlled creature leaving the area sends no EXIT (0x0068B0DC: the jump over it when slot 0x1D0,
    // `CCCreature::IsDead` 0x006A3660, answers nonzero).
    // The area's EXIT switched off sends none: the area handler (0x0067F180) asks no gate, so `RemoveObject` asks it here,
    // `IsEventTypeEnabled(9)` at 0x0068B11B, before the event is made.
    if world.creature_dead(controlled)
        || !world
            .get(area)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Area)
    {
        return false;
    }
    let queued = !world.get(area).is_some_and(|o| o.disabled_events.contains(&EXIT));
    if queued {
        let mut event = EventData::new(EXIT);
        (event.creator, event.target) = (controlled, area);
        let exit = Queued {
            at: world.now,
            event,
            script: None,
        };
        world.queue_delayed(exit); // CALL 0x0064ACE0 at 0x0068B187
    }
    // Then the area is no longer the current one: `CCArea::SetCurrent(false)` (CALL 0x006880E0 after 0x0068B123), on the same
    // branch as the EXIT, the controlled creature alive, whether EXIT was queued or not; its objects are asked their AI level.
    crate::ai::ai_level::set_current(world, area); // CALL 0x006880E0 at 0x0068B190
    queued
}

/// An event run at once on `target`'s script, outside the queue (`CCObject::RunEventScript` 0x00698960, as
/// `CCCreature::Update` runs AMBIENT_CONTINUE at 0x006BE68E): through its gate to its script, then its listeners, as a
/// dispatched one is.
pub(crate) fn run_event_now(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
    done: &mut Dispatched,
    target: u32,
    event: EventData,
) {
    let at = world.now;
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

/// One event delivered to `target` for `dispatch`: through its gate to its script, then to its listeners.
fn deliver(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
    done: &mut Dispatched,
    target: u32,
    queued: Queued,
) {
    // A command's end that waits for its event: the creature's records are reset after the handler has run (or the event
    // was dropped), as the exe's end does once SendCommandComplete returns.
    let ended = (queued.event.kind == crate::game::commands::COMMAND_COMPLETE)
        .then(|| queued.event.ints.first().copied())
        .flatten();
    deliver_event(world, scripts, data, done, target, queued);
    if let Some(kind) = ended {
        world.finish_end(target, kind);
    }
}

/// [`deliver`] without the end's tail.
fn deliver_event(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn crate::world::game::Data>,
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
    // A spawning creature's template abilities give their passives first, as the engine's
    // template load does before the spawn (properties.rs, `sync_passives`).
    if kind == SPAWN {
        let mut functions = Functions::new(world);
        functions.data = data;
        functions.sync_passives(target);
    }
    // The COMMAND_COMPLETE of a move whose end deactivated its mover (World::command_ended): the
    // commands its handler gives the mover are dropped after it, as the exe's deactivation,
    // which follows the handler there, clears them; those it held before are kept.
    let kept = (kind == crate::game::commands::COMMAND_COMPLETE
        && world
            .deactivated_at_end
            .get(&target)
            .is_some_and(|&(k, s)| queued.event.ints.get(..2) == Some(&[k, s][..])))
    .then(|| {
        world.deactivated_at_end.remove(&target);
        world
            .get(target)
            .map(|o| o.commands.iter().map(|c| c.id).collect::<Vec<u64>>())
            .unwrap_or_default()
    });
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
        world.get(target).map(|o| o.script.clone()).unwrap_or_default()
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
    if let Some(kept) = kept
        && let Some(o) = world.get_mut(target)
    {
        o.commands.retain(|c| kept.contains(&c.id));
    }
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
/// The handler's other cases are elsewhere: the script event 10 (0x00698AFD) is the rest of [`deliver_event`], the destroy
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
    data: Option<&dyn crate::world::game::Data>,
    done: &mut Dispatched,
    object: u32,
    event: EventData,
) {
    let Some(name) = event.strings.first().filter(|s| !s.is_empty()).cloned() else {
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
    data: Option<&dyn crate::world::game::Data>,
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
                let name = world.get(listener).map(|o| o.script.clone()).unwrap_or_default();
                if !name.is_empty() {
                    run_logged(world, scripts, data, done, &name, listener, heard);
                }
            }
            _ => {
                let at = world.now;
                let queued = Queued {
                    at,
                    event: heard,
                    script: None,
                };
                deliver_event(world, scripts, data, done, listener, queued);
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
    data: Option<&dyn crate::world::game::Data>,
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
    let mut functions = Functions::new(world);
    functions.scripts = Some(scripts);
    functions.data = data;
    let result = run_event(&mut functions, &script, runner, event);
    done.log.append(&mut functions.log);
    done.ran.push((name.to_owned(), runner, kind, result));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::machine::{Op, Script};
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

    fn delayed(target: u32, at: f64) -> Queued {
        let mut event = EventData::new(100);
        event.target = target;
        Queued {
            at,
            event,
            script: None,
        }
    }

    /// `CScriptEvent::CScriptEvent` (0x0069BAC0): a new event's creator (+0x24) is -1 (0x0069BB03).
    #[test]
    fn cscript_event_0x0069bac0_has_no_creator() {
        assert_eq!(EventData::new(7).creator, crate::scripting::value::OBJECT_INVALID);
    }

    /// 0x0069BB06: a new event's target (+0x28) is -1, left for the dispatcher to make the receiver.
    #[test]
    fn cscript_event_0x0069bac0_has_no_target() {
        assert_eq!(EventData::new(7).target, crate::scripting::value::OBJECT_INVALID);
    }

    /// 0x0069BAE9 (`CDataArrays::CDataArrays` 0x00A59E10): every data array of a new event is empty.
    #[test]
    fn cscript_event_0x0069bac0_carries_no_data() {
        let e = EventData::new(7);
        assert_eq!(e.kind, 7);
        assert!(e.ints.is_empty());
        assert!(e.floats.is_empty());
        assert!(e.objects.is_empty());
        assert!(e.locations.is_empty());
        assert!(e.effects.is_empty());
        assert_eq!(e.plain, None);
    }

    /// 0x0069BB09: the event's string (+0x2C) is constructed empty, so a new event has no string or resource.
    #[test]
    fn cscript_event_0x0069bac0_has_no_string() {
        let e = EventData::new(7);
        assert!(e.strings.is_empty());
        assert!(e.resources.is_empty());
    }

    /// `CCObject::IsEventEnabled` (0x00698490): the disabled set (+0x28C) starts empty, so a type never switched off is
    /// enabled (the count 0, 0x006984D5).
    #[test]
    fn is_event_enabled_0x00698490_a_type_never_switched_off_is_enabled() {
        let mut world = World::default();
        let o = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        for kind in [0, 14, 25, 100] {
            assert!(!gated(&world, o, kind), "type {kind}");
        }
    }

    /// IsEventEnabled: EnablevEvent with bEnable 0 inserts the type into +0x28C and the gate answers not enabled; with
    /// bEnable 1 it is erased and enabled again. Switching it off twice holds it once: one switch on enables it.
    #[test]
    fn is_event_enabled_0x00698490_follows_the_type_switched_off_and_on() {
        let mut world = World::default();
        let o = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        world.set_event_enabled(o, 14, false);
        assert!(gated(&world, o, 14));
        world.set_event_enabled(o, 14, false);
        world.set_event_enabled(o, 14, true);
        assert!(!gated(&world, o, 14));
    }

    /// IsEventEnabled asks the one type in the object's own set: another type, or the same type on another object, is
    /// still enabled.
    #[test]
    fn is_event_enabled_0x00698490_is_for_that_type_on_that_object_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
        let b = world.add(ObjectType::Placeable, "b", "b", 0, Vec3::ZERO);
        world.set_event_enabled(a, 25, false);
        assert!(gated(&world, a, 25));
        assert!(!gated(&world, a, 26));
        assert!(!gated(&world, a, 24));
        assert!(!gated(&world, b, 25));
    }

    /// `CCArea::EventHandler` (0x0067F180): an event delivered to an area runs the area's script (`RunAreaEventScript`, the CALL
    /// at 0x0067F1B4) with no switched-off test and no listeners told after it, where an object's delivery has both.
    #[test]
    fn area_event_handler_0x0067f180_runs_the_areas_script_ungated_and_tells_no_listener() {
        /// Fixture: an event type the scripts do not otherwise send.
        const KIND: i32 = 100;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        world.get_mut(area).unwrap().script = "rec".into();
        world.get_mut(area).unwrap().disabled_events.insert(KIND);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "rec".into();
        world.listen(area, listener, KIND);
        world.queue_delayed(delayed(area, world.now));
        let done = dispatch(&mut world, &mut table(), None);
        assert_eq!(
            done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
            [(area, KIND)],
            "the area's script, though the type is switched off on it, and no listener"
        );
    }

    /// An event delivered to an area or to the module runs the receiver's own script and nothing else decides it:
    /// `CCArea::EventHandler` (0x0067F180) calls `RunAreaEventScript` (0x0067D6D0), which passes the area's own script
    /// (+0x38C) to `CCArea::RunEventScript` (0x0067BFB0); `CCModule::EventHandler` (0x005FF850) calls `RunEventScripts`
    /// (0x005FEB00), which passes the module's (+0x1F8) to `CCModule::RunEventScript` (0x005FE840). Neither asks
    /// engineevents.gda, reads the event's own script, tests the receiver's switched-off types, fills in the event's
    /// target or tells a listener: the script sees `GetEventTarget` as the event was made, OBJECT_INVALID here.
    #[test]
    fn an_area_and_the_module_run_their_own_script_alone_and_see_the_event_as_queued() {
        use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TARGET, PRINT_OBJECT};
        /// Fixture: an event type the scripts do not otherwise send.
        const KIND: i32 = 100;
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "heard".into();
        for receiver in [area, module] {
            world.get_mut(receiver).unwrap().script = "own".into();
            world.get_mut(receiver).unwrap().disabled_events.insert(KIND);
            world.listen(receiver, listener, KIND);
        }
        let mut scripts = scripts_named(&["rules", "named", "heard"]);
        // The receiver's own script prints its current event's target.
        let own = Script::assemble(
            "own",
            vec![
                Op::Const(crate::scripting::value::Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        scripts.0.insert("own".to_owned(), Arc::new(own));
        let table: &dyn crate::world::game::Data = &EngineEvents(KIND, "rules");
        let as_queued = format!("{:x}", crate::scripting::value::OBJECT_INVALID);
        for receiver in [area, module] {
            // From the queue, the event carrying a script of its own (DelayEvent's scriptname).
            assert!(world.add_event_delta_time(receiver, 0, 0, EventData::new(KIND), Some("named".to_owned())));
            let done = dispatch(&mut world, &mut scripts, Some(table));
            let ran: Vec<(&str, u32, i32)> = done.ran.iter().map(|r| (r.0.as_str(), r.1, r.2)).collect();
            assert_eq!(ran, [("own", receiver, KIND)], "queued");
            assert_eq!(
                done.log,
                std::slice::from_ref(&as_queued),
                "the target is not filled in"
            );
            // And run at once.
            let mut done = Dispatched::default();
            run_event_now(
                &mut world,
                &mut scripts,
                Some(table),
                &mut done,
                receiver,
                EventData::new(KIND),
            );
            let ran: Vec<(&str, u32, i32)> = done.ran.iter().map(|r| (r.0.as_str(), r.1, r.2)).collect();
            assert_eq!(ran, [("own", receiver, KIND)], "at once");
            assert_eq!(done.log, std::slice::from_ref(&as_queued));
        }
    }

    /// `CCArea::RemoveObject` (0x0068B050): the controlled creature's removal also makes the area not current (`SetCurrent(false)`,
    /// CALL 0x006880E0), which asks each of its objects its AI level again: a stale level of one is put right.
    #[test]
    fn remove_object_0x0068b050_asks_the_areas_objects_their_ai_level() {
        /// Fixture: a level the update would never leave on a creature of the area (the controlled creature's level).
        const STALE_LEVEL: i32 = 4;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        crate::ai::ai_level::update_ai_level(&mut world, other);
        let fresh = crate::ai::ai_level::ai_level(&world, other);
        world.get_mut(other).unwrap().state.insert("ai_level", STALE_LEVEL);
        assert!(queue_exit_of_removed(&mut world, hero, area));
        assert_eq!(crate::ai::ai_level::ai_level(&world, other), fresh);
        // EXIT switched off on the area: none is queued, but the area is still made not current (both ways reach 0x006880E0).
        world.get_mut(area).unwrap().disabled_events.insert(EXIT);
        world.get_mut(other).unwrap().state.insert("ai_level", STALE_LEVEL);
        assert!(!queue_exit_of_removed(&mut world, hero, area));
        assert_eq!(crate::ai::ai_level::ai_level(&world, other), fresh);
    }

    /// `CCArea::RemoveObject` (0x0068B050): the controlled creature's removal queues EXIT (9, written at 0x0068B14C) due now,
    /// the creature its creator (0x0068B16D) and the area its target (AddEventDeltaTime(0, 0, object, area, ..) at 0x0068B187).
    #[test]
    fn remove_object_0x0068b050_queues_exit_from_the_controlled_creature_due_now() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        assert!(queue_exit_of_removed(&mut world, hero, area));
        let queued = world.take_due_for_test();
        let exit = queued.iter().find(|(_, e)| e.kind == EXIT).expect("EXIT queued");
        assert_eq!((exit.0, exit.1.creator, exit.1.target), (area, hero, area));
        assert_eq!(queued.iter().filter(|(_, e)| e.kind == EXIT).count(), 1);
    }

    /// RemoveObject: another object's removal, a creature not controlled or a placeable, queues no EXIT and leaves the area
    /// current, its objects not asked their AI level (the id compared at 0x0068B115, JNZ to the return 0x0068B195).
    #[test]
    fn remove_object_0x0068b050_tells_the_area_nothing_for_another_object() {
        /// Fixture: a level the update would not leave on the creature.
        const STALE_LEVEL: i32 = 4;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.get_mut(other).unwrap().state.insert("ai_level", STALE_LEVEL);
        assert!(!queue_exit_of_removed(&mut world, other, area));
        assert!(!queue_exit_of_removed(&mut world, placeable, area));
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
    fn remove_object_0x0068b050_a_dead_controlled_creature_tells_the_area_nothing() {
        /// Fixture: a level the update would not leave on the creature.
        const STALE_LEVEL: i32 = 4;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        world.get_mut(other).unwrap().state.insert("ai_level", STALE_LEVEL);
        world.set_dead_for_test(hero, true);
        assert!(!queue_exit_of_removed(&mut world, hero, area));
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
    fn remove_object_0x0068b050_takes_any_object_out_of_the_area() {
        let mut world = World::default();
        let (a, b) = (
            world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = a;
        let other = world.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
        crate::scripting::commands::Functions::new(&mut world).set_location(other, b, Vec3::ZERO, None);
        assert_eq!(world.get(other).unwrap().area, b);
        assert!(!world.has_queued(EXIT));
    }

    /// The controlled creature leaving its area (0x0068B050) is the one removal that tells the area: EXIT (9) run on the
    /// area's script now, and not at all where the area has switched the type off.
    #[test]
    fn the_controlled_creature_leaving_its_area_exits_the_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        world.get_mut(area).unwrap().script = "rec".into();
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        assert_eq!(crate::game::party::selection::controlled(&world), hero);
        let done = controlled_exits_area(&mut world, &mut table(), None);
        assert_eq!(
            done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
            [(area, 9)],
            "the area's script is run with EXIT"
        );
        assert_eq!(world.waiting(), 0);
        world.get_mut(area).unwrap().disabled_events.insert(9);
        assert!(controlled_exits_area(&mut world, &mut table(), None).ran.is_empty());
        // A hero in no area, as a new game's before its first transition, tells none.
        world.get_mut(hero).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        assert!(controlled_exits_area(&mut world, &mut table(), None).ran.is_empty());
    }

    /// `CCArea::RemoveObject` (0x0068B050, the id compared at 0x0068B115): the script's `SetLocation` of the controlled creature
    /// into another area takes it out of the one it is in, which queues EXIT there; another creature's move queues none.
    #[test]
    fn the_controlled_creature_moved_by_script_exits_the_area_it_leaves() {
        let mut world = World::default();
        let (a, b) = (
            world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = a;
        let other = world.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
        crate::scripting::commands::Functions::new(&mut world).set_location(other, b, Vec3::ZERO, None);
        assert!(!world.has_queued(EXIT));
        crate::scripting::commands::Functions::new(&mut world).set_location(hero, a, Vec3::new(1.0, 1.0, 1.0), None);
        assert!(!world.has_queued(EXIT), "not leaving");
        crate::scripting::commands::Functions::new(&mut world).set_location(hero, b, Vec3::ZERO, None);
        assert!(world.has_queued(EXIT));
    }

    /// `CCArea::AddObject` (0x0068BF90, 0x0068C05A to 0x0068C06F): the script's `SetLocation` of the controlled creature into
    /// an area queues ENTER to it from the creature, unless the area has ENTER disabled; another creature's add queues none.
    #[test]
    fn area_add_object_0x0068bf90_queues_enter_for_the_controlled_creature_alone() {
        let mut world = World::default();
        let (a, b) = (
            world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = a;
        let other = world.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
        crate::scripting::commands::Functions::new(&mut world).set_location(other, b, Vec3::ZERO, None);
        assert!(!world.has_queued(ENTER));
        world.get_mut(b).unwrap().disabled_events.insert(ENTER);
        crate::scripting::commands::Functions::new(&mut world).set_location(hero, b, Vec3::ZERO, None);
        assert!(!world.has_queued(ENTER), "ENTER disabled in the area");
        world.get_mut(a).unwrap().disabled_events.remove(&ENTER);
        crate::scripting::commands::Functions::new(&mut world).set_location(hero, a, Vec3::ZERO, None);
        let queued = world.take_due_for_test();
        let enter = queued.iter().find(|(_, e)| e.kind == ENTER).expect("ENTER queued");
        assert_eq!((enter.0, enter.1.creator, enter.1.target), (a, hero, a));
    }

    /// Fixture of the AddObject tests: an area holding the controlled creature (the hero) and another creature whose AI level
    /// is stale, so that `SetCurrent(true)` (0x006880E0), which asks each of the area's objects its level, is seen. Answers
    /// the area, the hero, the other creature and the level the update gives it.
    fn area_with_a_stale_level(world: &mut World) -> (u32, u32, u32, i32) {
        /// Fixture: a level the update would not leave on the creature.
        const STALE_LEVEL: i32 = 4;
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        crate::ai::ai_level::update_ai_level(world, other);
        let fresh = crate::ai::ai_level::ai_level(world, other);
        assert_ne!(fresh, STALE_LEVEL);
        world.get_mut(other).unwrap().state.insert("ai_level", STALE_LEVEL);
        (area, hero, other, fresh)
    }

    /// `CCArea::AddObject` (0x0068BF90): the controlled creature added with the flag 1 and ENTER enabled queues ENTER due now,
    /// from the creature to the area (0x0068C0A4, 0x0068C0AB, the call at 0x0068C0C5), and the area is made current after it
    /// (SetCurrent(true) at 0x0068C0CE): its objects are asked their AI level.
    #[test]
    fn area_add_object_0x0068bf90_queues_enter_then_makes_the_area_current() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        assert!(area_add_object(&mut world, hero, area, true));
        let queued = world.take_due_for_test();
        let enter = queued.iter().find(|(_, e)| e.kind == ENTER).expect("ENTER queued");
        assert_eq!((enter.0, enter.1.creator, enter.1.target), (area, hero, area));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) reached"
        );
    }

    /// AddObject: ENTER disabled in the area (0x0068C06F JNZ to 0x0068C0CA) queues no ENTER, but the area is made current.
    #[test]
    fn area_add_object_0x0068bf90_enter_disabled_still_makes_the_area_current() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        world.set_event_enabled(area, ENTER, false);
        assert!(!area_add_object(&mut world, hero, area, true));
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
    fn area_add_object_0x0068bf90_without_the_flag_makes_the_area_current_and_queues_no_enter() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        assert!(!area_add_object(&mut world, hero, area, false));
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
    fn area_add_object_0x0068bf90_another_object_tells_the_area_nothing() {
        let mut world = World::default();
        let (area, _, other, fresh) = area_with_a_stale_level(&mut world);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(!area_add_object(&mut world, other, area, true));
        assert!(!area_add_object(&mut world, placeable, area, true));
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
    fn area_add_object_0x0068bf90_set_location_mode_readd_makes_the_area_current_without_enter() {
        let mut world = World::default();
        let (area, hero, other, fresh) = area_with_a_stale_level(&mut world);
        world.get_mut(hero).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        crate::game::commands::script_commands::set_location(
            &mut crate::scripting::commands::Functions::new(&mut world),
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
    fn area_add_object_0x0068bf90_lists_any_object_in_the_area() {
        let mut world = World::default();
        let (a, b) = (
            world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = a;
        let other = world.add(ObjectType::Creature, "o", "o", a, Vec3::ZERO);
        crate::scripting::commands::Functions::new(&mut world).set_location(other, b, Vec3::ZERO, None);
        assert_eq!(world.get(other).unwrap().area, b);
        assert!(crate::world::creature::nearest::area_by_x(&world, b).contains(&other));
        assert!(!crate::world::creature::nearest::area_by_x(&world, a).contains(&other));
        assert!(!world.has_queued(ENTER));
    }

    /// `CCArea::IsEventTypeEnabled` (0x006800F0): a type not in the area's disabled set counts 0 and answers enabled
    /// (SETZ at 0x00680139), so AddObject queues ENTER to the area from the controlled creature.
    #[test]
    fn is_event_type_enabled_0x006800f0_a_type_not_disabled_is_enabled() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        assert!(area_add_object(&mut world, hero, area, true));
        let queued = world.take_due_for_test();
        assert_eq!(
            queued
                .iter()
                .map(|(to, e)| (*to, e.kind, e.creator, e.target))
                .collect::<Vec<_>>(),
            [(area, ENTER, hero, area)]
        );
    }

    /// IsEventTypeEnabled: ENTER in the area's disabled set counts 1 and answers not enabled; AddObject queues no ENTER
    /// (the jump at 0x0068C06F).
    #[test]
    fn is_event_type_enabled_0x006800f0_enter_disabled_queues_no_enter() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.set_event_enabled(area, ENTER, false);
        assert!(!area_add_object(&mut world, hero, area, true));
        assert!(!world.has_queued(ENTER));
    }

    /// IsEventTypeEnabled(9) from RemoveObject (0x0068B11B): EXIT in the area's disabled set queues no EXIT for the
    /// controlled creature's leaving; enabled again, it queues one from the creature.
    #[test]
    fn is_event_type_enabled_0x006800f0_exit_disabled_queues_no_exit() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        world.set_event_enabled(area, EXIT, false);
        queue_exit_of_removed(&mut world, hero, area);
        assert!(!world.has_queued(EXIT));
        world.set_event_enabled(area, EXIT, true);
        assert!(queue_exit_of_removed(&mut world, hero, area));
        let queued = world.take_due_for_test();
        let exit = queued.iter().find(|(_, e)| e.kind == EXIT).expect("EXIT queued");
        assert_eq!((exit.0, exit.1.creator, exit.1.target), (area, hero, area));
    }

    /// IsEventTypeEnabled looks up the one type asked (equal_range on it, 0x00680103): EXIT disabled leaves ENTER enabled,
    /// and ENTER disabled leaves EXIT enabled.
    #[test]
    fn is_event_type_enabled_0x006800f0_answers_for_the_type_asked_alone() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        world.set_event_enabled(area, EXIT, false);
        assert!(area_add_object(&mut world, hero, area, true));
        assert!(world.has_queued(ENTER));
        world.take_due_for_test();
        world.set_event_enabled(area, EXIT, true);
        world.set_event_enabled(area, ENTER, false);
        assert!(queue_exit_of_removed(&mut world, hero, area));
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
        world.get_mut(hero).unwrap().area = area;
        let o = world.get_mut(hero).unwrap();
        o.current = Some(CommandData {
            kind: USE_OBJECT,
            ..CommandData::default()
        });
        o.commands.push_back(CommandData {
            kind: WAIT,
            ..CommandData::default()
        });
        o.commands.push_back(CommandData {
            kind: WAIT,
            is_static: true,
            ..CommandData::default()
        });
        controlled_exits_area(&mut world, &mut table(), None);
        let o = world.get(hero).unwrap();
        assert!(o.current.is_none(), "the use under way ended");
        assert_eq!(o.commands.len(), 1);
        assert!(o.commands[0].is_static, "a static command stays");
    }

    /// A creature in `area` with one order under way (a WAIT, not static), for the RemovePartyFromArea tests.
    fn ordered(world: &mut World, tag: &str, area: u32) -> u32 {
        let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        world.get_mut(o).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..crate::game::commands::CommandData::default()
        });
        o
    }

    /// `GameModeLoading::RemovePartyFromArea` (0x006C8720): with no party (`GetParty` 0x005D57C0 answering 0, the JZ at
    /// 0x006C8752) no creature is taken out of its area: the hero's and a pool member's orders stay.
    #[test]
    fn remove_party_from_area_0x006c8720_does_nothing_with_no_party() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let f = ordered(&mut world, "f", area);
        crate::game::party::membership::set_follower_state(&mut world, f, crate::game::party::membership::ACTIVE);
        world.get_mut(hero).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..crate::game::commands::CommandData::default()
        });
        let party = world.party();
        world.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&world), None);
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.get(hero).unwrap().current.is_some());
        assert!(world.get(f).unwrap().current.is_some());
    }

    /// RemovePartyFromArea walks the party pool (party+0x244), not the active party: a follower AVAILABLE in the pool but not
    /// in the party is taken out of its area (slot 0xFC at 0x006C87CD) as an active one is, its orders cleared hard.
    #[test]
    fn remove_party_from_area_0x006c8720_takes_every_pool_member_out_of_its_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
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
        world.get_mut(hero).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..crate::game::commands::CommandData::default()
        });
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.get(hero).unwrap().current.is_none(), "the hero is in the pool");
        assert!(world.get(active).unwrap().current.is_none());
        assert!(
            world.get(parked).unwrap().current.is_none(),
            "a pool member out of the party too"
        );
    }

    /// Only the pool's ids are looked up (`GetCreatureById` at 0x006C87BA on each entry of party+0x244): a creature of the
    /// same area that is not in the pool is not walked, and keeps its area and its order.
    #[test]
    fn remove_party_from_area_0x006c8720_leaves_a_creature_not_in_the_pool() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let stranger = ordered(&mut world, "stranger", area);
        assert!(!crate::game::party::membership::pool(&world).contains(&stranger));
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.get(stranger).unwrap().current.is_some());
        assert_eq!(world.get(stranger).unwrap().area, area);
    }

    /// A pool creature in no area goes through slot 0xFC too, but `CCCreature::RemoveFromArea` clears commands only where it has
    /// an area (slot 0xA0, 0x006B6EA6): its order stays.
    #[test]
    fn remove_party_from_area_0x006c8720_leaves_the_orders_of_a_pool_member_in_no_area() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let away = ordered(&mut world, "away", crate::scripting::value::OBJECT_INVALID);
        crate::game::party::membership::set_follower_state(&mut world, away, crate::game::party::membership::AVAILABLE);
        assert!(crate::game::party::membership::pool(&world).contains(&away));
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.get(away).unwrap().current.is_some());
    }

    /// A non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool member), so
    /// RemovePartyFromArea does not walk it: it stays in its area with its orders.
    #[test]
    fn remove_party_from_area_0x006c8720_leaves_a_non_party_follower_its_orders() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let dog = ordered(&mut world, "dog", area);
        assert!(crate::game::party::membership::add_non_party_follower(&mut world, dog));
        assert!(!crate::game::party::membership::pool(&world).contains(&dog));
        controlled_exits_area(&mut world, &mut table(), None);
        assert!(world.get(dog).unwrap().current.is_some());
        assert_eq!(world.get(dog).unwrap().area, area);
    }

    /// An area load's step 5 (0x006C9186, `GameModeLoading::AreaLoadSteps`): the pools a script opened in the loading mode get their
    /// creatures after the area's PRELOADEXIT and before its POSTLOADEXIT is delivered, in the controlled creature's area.
    #[test]
    fn a_pools_creatures_are_made_between_preloadexit_and_postloadexit() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        crate::game::party::selection::set_selection(&mut world, hero, false);
        world.interface.game_mode = crate::gui::GameMode::Loading;
        assert!(world.create_pool(area, "arl101cr_undead.utc", 4));
        for kind in [38, 39] {
            let mut e = EventData::new(kind);
            e.target = area;
            let at = world.now;
            world.queue(Queued {
                at,
                event: e,
                script: None,
            });
        }
        dispatch(&mut world, &mut table(), None);
        let slots = world.pool(area, "arl101cr_undead.utc").unwrap().to_vec();
        assert_eq!(slots.len(), 4);
        assert!(slots.iter().all(|&s| world.get(s).is_some_and(|o| !o.active)));
        assert!(world.first_available_pooled(area, "arl101cr_undead.utc").is_some());
    }

    /// The EXIT's creator is the controlled creature (`[[app+0xD0]+0x5C]`, 0x0069D2E0 at 0x0068B0F7), not the hero: with a
    /// follower controlled the hero's leaving tells the area nothing, the follower's does. Nobody controlled, no EXIT.
    #[test]
    fn the_exit_is_the_controlled_creatures_not_the_heros() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = world.hero();
        let follower = world.add(ObjectType::Creature, "f", "f", 0, Vec3::ZERO);
        for o in [hero, follower] {
            world.get_mut(o).unwrap().area = area;
        }
        crate::game::party::selection::set_selection(&mut world, follower, false);
        assert!(queue_controlled_exit(&mut world));
        let queued = world.next_due().expect("an EXIT");
        assert_eq!(
            (queued.event.kind, queued.event.creator, queued.event.target),
            (9, follower, area)
        );
        world.party_state.selection.clear();
        assert!(!queue_controlled_exit(&mut world));
        assert_eq!(world.waiting(), 0);
    }

    /// The fate of events queued for a creature of an area the party leaves and comes back to, as the engine's queue
    /// treats them (0x0064A8C0, 0x0064A9B5): neither purged nor saved by the swap. One that falls due while the
    /// creature is absent is dropped at delivery, with nothing run on the missing object; one not yet due when the
    /// creature is rebuilt under its saved id reaches the rebuilt creature. Nothing panics.
    #[test]
    fn an_event_for_an_unloaded_creature_reaches_the_rebuilt_one_unless_due_while_absent() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(c).unwrap().script = "rec".into();
        // One falls due at 5 s, while the creature is away; one at 20 s, after it is back.
        world.queue(delayed(c, 5.0));
        world.queue(delayed(c, 20.0));
        world.unload(&[c, area]);
        assert_eq!(world.waiting(), 2, "the area swap does not touch the queue");
        world.now = 10.0;
        assert!(dispatch(&mut world, &mut table(), None).ran.is_empty());
        assert_eq!(
            world.waiting(),
            1,
            "the one due while absent is dropped, the later kept"
        );
        // Back: the same ids, built from the save tree.
        let area = world.add_as(Some(area), ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let again = world.add_as(Some(c), ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(again, c);
        world.get_mut(again).unwrap().script = "rec".into();
        world.now = 25.0;
        let done = dispatch(&mut world, &mut table(), None);
        assert_eq!(done.ran.len(), 1, "the later event reaches the rebuilt creature");
        assert_eq!((done.ran[0].1, done.ran[0].2), (c, 100));
        assert_eq!(world.waiting(), 0);
    }

    /// `AIMaster::UpdateState` (0x0064AE30): the frame's drain stops once it is past `1000 + 100 x (n / 10)` microseconds,
    /// the first event always running, and leaves the rest for the next frame; the loading mode drains them all. Branches:
    /// 0x0064AEBE (past the budget), 0x0064AEA9 (the first event), 0x0064AE33 (the mode-9 drain).
    #[test]
    fn a_long_event_queue_is_spread_over_frames_within_the_budget() {
        let mut world = World::default();
        let hero = world.hero();
        // Each reading of the clock is 300 us after the last: the drain's time is its readings.
        let t = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let c = t.clone();
        world
            .slice
            .set_clock(move || c.fetch_add(300, std::sync::atomic::Ordering::Relaxed) + 300);
        crate::ai::ai_slice::begin_frame(&mut world, 16.0, false);
        for _ in 0..20 {
            world.queue(delayed(hero, 0.0));
        }
        // 20 queued: 1200 us. Read at 300 (the start), then before each event after the first: 600, 900, 1200, 1500 (1200
        // since the start, not past it), 1800 (past): five run.
        let first = 20 - {
            dispatch_budgeted(&mut world, &mut table(), None);
            world.queue_len()
        };
        assert_eq!(first, 5);
        assert!(world.queue_len() > 0, "the rest wait for the next frame");
        world.slice.set_clock(|| 0);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0, "a stopped clock never passes the budget");
        for _ in 0..20 {
            world.queue(delayed(hero, 0.0));
        }
        let c = t.clone();
        world
            .slice
            .set_clock(move || c.fetch_add(100_000, std::sync::atomic::Ordering::Relaxed) + 100_000);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 19, "the first runs whatever the clock");
        world.switch_mode(crate::gui::GameMode::Loading, true);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0, "the loading mode drains them all");
    }

    /// A world whose frame the host runs (`begin_frame`), `count` events due now on the hero, and a clock giving `readings`
    /// in order, the last one repeated: the drain's start is the first reading, each test before a later event the next.
    fn budgeted_world(count: usize, readings: Vec<i64>) -> World {
        let mut world = World::default();
        crate::ai::ai_slice::begin_frame(&mut world, 16.0, false);
        let hero = world.hero();
        for _ in 0..count {
            world.queue(delayed(hero, 0.0));
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        world.slice.set_clock(move || {
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            readings[i.min(readings.len() - 1)]
        });
        world
    }

    /// `AIMaster::UpdateState` (0x0064AE30): the first event runs with no reading of the clock (BL set at 0x0064AE3E, tested
    /// at 0x0064AEA7, cleared only after its `ProcessEvent` at 0x0064AEE5), however far past the budget the clock already is.
    #[test]
    fn update_state_0x0064ae30_runs_the_first_event_whatever_the_clock() {
        let mut world = budgeted_world(20, vec![0, 1_000_000]);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 19);
    }

    /// `AIMaster::UpdateState` (0x0064AE30): before each event after the first the time since the start is compared with the
    /// budget, `CMP EAX, EDI; JA 0x0064AEF0` (0x0064AEBE): exactly the budget still runs the event, one microsecond past it
    /// stops the drain and the rest stay queued.
    #[test]
    fn update_state_0x0064ae30_stops_only_strictly_past_the_budget() {
        // 20 queued: 1000 + 100 x 2 = 1200 us.
        let budget = BUDGET_BASE_US + BUDGET_US_PER_STEP * 2;
        let mut world = budgeted_world(20, vec![500, 500 + budget, 500 + budget + 1]);
        dispatch_budgeted(&mut world, &mut table(), None);
        // The first runs untested, the second at exactly the budget, the third finds the clock past it.
        assert_eq!(world.queue_len(), 18);
    }

    /// `AIMaster::UpdateState` (0x0064AE30): the budget is `1000 + 100 x (n / 10)` us with `n` the count queued as the drain
    /// begins, the division an integer one (`DIV [0x00C01380]` at 0x0064AE65, `IMUL [0x00C01384]` at 0x0064AE6F, `ADD 0x3E8`
    /// at 0x0064AE76): 9 queued give 1000 us, 10 give 1100.
    #[test]
    fn update_state_0x0064ae30_grows_the_budget_for_each_ten_events_queued() {
        let at = BUDGET_BASE_US + BUDGET_US_PER_STEP / 2;
        let mut nine = budgeted_world(EVENTS_PER_BUDGET_STEP - 1, vec![0, at]);
        dispatch_budgeted(&mut nine, &mut table(), None);
        assert_eq!(
            nine.queue_len(),
            EVENTS_PER_BUDGET_STEP - 2,
            "9 queued: 1050 us is past 1000"
        );
        let mut ten = budgeted_world(EVENTS_PER_BUDGET_STEP, vec![0, at]);
        dispatch_budgeted(&mut ten, &mut table(), None);
        assert_eq!(ten.queue_len(), 0, "10 queued: 1050 us is within 1100");
    }

    /// `AIMaster::UpdateState` (0x0064AE30) called with its flag clear (`CMP byte [ESP+0x18], 0; JZ 0x0064AE57`), the loading
    /// mode's world update: the drain is unbounded and every due event runs, however far past the budget the clock is.
    #[test]
    fn update_state_0x0064ae30_drains_every_event_in_the_loading_mode() {
        let mut world = budgeted_world(20, vec![0, 1_000_000]);
        world.switch_mode(crate::gui::GameMode::Loading, true);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0);
    }

    /// `AIMaster::UpdateState` (0x0064AE30): more than `s_unboundedQueueLength` (0x00C0137C, 500) queued makes the drain
    /// unbounded (`CMP EAX, [0x00C0137C]; JBE` at 0x0064AE4A); exactly 500 is still budgeted.
    #[test]
    fn update_state_0x0064ae30_drains_every_event_past_the_unbounded_queue_length() {
        let mut over = budgeted_world(UNBOUNDED_QUEUE_LENGTH + 1, vec![0, 1_000_000]);
        dispatch_budgeted(&mut over, &mut table(), None);
        assert_eq!(over.queue_len(), 0, "501 queued: all run");
        let mut at = budgeted_world(UNBOUNDED_QUEUE_LENGTH, vec![0, 1_000_000]);
        dispatch_budgeted(&mut at, &mut table(), None);
        assert_eq!(
            at.queue_len(),
            UNBOUNDED_QUEUE_LENGTH - 1,
            "500 queued: budgeted, only the first runs"
        );
    }

    /// `AIMaster::UpdateState` (0x0064AE30) takes events while `EventPending` (0x0064A850) finds one due (0x0064AE95,
    /// 0x0064AEE7): it returns once none is (0x0064AE9C, 0x0064AEEE), and an event queued for later stays queued, though the
    /// budget is far from spent.
    #[test]
    fn update_state_0x0064ae30_leaves_events_not_yet_due() {
        let mut world = budgeted_world(3, vec![0]);
        let hero = world.hero();
        let later = world.now + 1000.0;
        world.queue(delayed(hero, later));
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 1);
        assert_eq!(
            world.next_due_to().map(|(_, q)| q.at),
            None,
            "the one left is the later one"
        );
    }

    /// engineevents.gda (table 0x72, [`ENGINE_EVENTS`]) with a Script for one event type.
    struct EngineEvents(i32, &'static str);

    impl crate::world::game::Data for EngineEvents {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == ENGINE_EVENTS && column == "Script" && row == self.0).then(|| self.1.to_owned())
        }
    }

    /// Scripts by name, each a bare return.
    fn scripts_named(names: &[&str]) -> Table {
        Table(
            names
                .iter()
                .map(|n| ((*n).to_owned(), Arc::new(Script::assemble(*n, vec![Op::Retn]))))
                .collect(),
        )
    }

    /// A creature whose own script is `obj`.
    fn object_with_script(world: &mut World) -> u32 {
        let o = world.add(ObjectType::Creature, "o", "o", world.module(), Vec3::ZERO);
        world.get_mut(o).unwrap().script = "obj".into();
        o
    }

    /// `CCObject::RunEventScript` (0x00698960): engineevents.gda's Script at the event type's row (`FindTable(0x72)` at
    /// 0x006989BF, the column hash 0xF333FE09 read at 0x006989DF) is the script where it names one (0x006989E6 `JNZ` past the
    /// fallbacks), over the event's own and the object's.
    #[test]
    fn run_event_script_0x00698960_takes_the_tables_script_first() {
        let mut world = World::default();
        let o = object_with_script(&mut world);
        let table: &dyn crate::world::game::Data = &EngineEvents(100, "rules");
        assert_eq!(event_script(&world, Some(table), o, 100, Some("own")), "rules");
        assert_eq!(
            event_script(&world, Some(table), o, 101, Some("own")),
            "own",
            "another type's row names none"
        );
        let mut done = Dispatched::default();
        let mut scripts = scripts_named(&["rules", "own", "obj"]);
        run_event_now(&mut world, &mut scripts, Some(table), &mut done, o, EventData::new(100));
        assert_eq!(done.ran.len(), 1);
        assert_eq!((done.ran[0].0.as_str(), done.ran[0].1), ("rules", o));
    }

    /// `CCObject::RunEventScript` (0x00698960): with no script from the table, the event's own (the wstring at +0x2C) where its
    /// length (+0x40) is not 0 (`CMP [EAX+0x40], 0; JNZ` at 0x006989EE, `ADD EAX, 0x2C` at 0x006989F9); an empty one is none.
    #[test]
    fn run_event_script_0x00698960_takes_the_events_own_script_next() {
        let mut world = World::default();
        let o = object_with_script(&mut world);
        let table: &dyn crate::world::game::Data = &EngineEvents(100, "");
        assert_eq!(event_script(&world, Some(table), o, 100, Some("own")), "own");
        assert_eq!(event_script(&world, Some(table), o, 100, Some("")), "obj");
    }

    /// `CCObject::RunEventScript` (0x00698960): with no script from the table nor the event, the object's own (+0x26C,
    /// `LEA ECX, [EDI+0x26C]` at 0x006989F0).
    #[test]
    fn run_event_script_0x00698960_falls_back_to_the_objects_script() {
        let mut world = World::default();
        let o = object_with_script(&mut world);
        let table: &dyn crate::world::game::Data = &EngineEvents(100, "rules");
        assert_eq!(event_script(&world, Some(table), o, 7, None), "obj");
    }

    /// `CCObject::RunEventScript` (0x00698960) with no rules (`g_rules` null, `JZ` at 0x006989B8) or no table (`FindTable` null,
    /// 0x006989C6): the choice is the event's own script, then the object's.
    #[test]
    fn run_event_script_0x00698960_with_no_table_takes_the_events_then_the_objects() {
        let mut world = World::default();
        let o = object_with_script(&mut world);
        assert_eq!(event_script(&world, None, o, 100, Some("own")), "own");
        assert_eq!(event_script(&world, None, o, 100, None), "obj");
    }

    /// `CCObject::RunEventScript` (0x00698960) hands the event to `DeliverEventScript` (0x006985F0, CALL at 0x00698A0E): run at
    /// once, nothing queued; a type the object has switched off runs nothing (0x00698633); after the script, the object's
    /// listeners are told (EVENT_TYPE_LISTENER, 0x006986B8).
    #[test]
    fn run_event_script_0x00698960_delivers_at_once_through_the_gate_and_to_the_listeners() {
        let mut world = World::default();
        let o = object_with_script(&mut world);
        let listener = world.add(ObjectType::Creature, "l", "l", world.module(), Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "heard".into();
        world.listen(o, listener, 100);
        let mut scripts = scripts_named(&["obj", "heard"]);
        let queued = world.queue_len();
        let mut done = Dispatched::default();
        run_event_now(&mut world, &mut scripts, None, &mut done, o, EventData::new(100));
        let ran: Vec<(&str, u32, i32)> = done.ran.iter().map(|r| (r.0.as_str(), r.1, r.2)).collect();
        assert_eq!(ran, [("obj", o, 100), ("heard", listener, LISTENER)]);
        assert_eq!(world.queue_len(), queued, "nothing queued");
        world.get_mut(o).unwrap().disabled_events.insert(100);
        let mut done = Dispatched::default();
        run_event_now(&mut world, &mut scripts, None, &mut done, o, EventData::new(100));
        assert!(done.ran.is_empty(), "a switched-off type runs nothing");
    }

    /// What [`dispatch`] ran, as (object, kind) pairs.
    fn ran(done: &Dispatched) -> Vec<(u32, i32)> {
        done.ran.iter().map(|r| (r.1, r.2)).collect()
    }

    /// `AIMaster::ProcessEvent` (0x0064A8C0): an event whose id no object answers (`GetGameObjectById` 0x005D5840 gives 0,
    /// `JZ` 0x0064A9B5) runs nothing and is freed; it is off the queue all the same, the drain having taken it first.
    #[test]
    fn process_event_0x0064a8c0_drops_an_event_for_no_object() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        world.get_mut(c).unwrap().script = "rec".into();
        world.queue(delayed(c, 0.0));
        world.destroy(c);
        assert!(dispatch(&mut world, &mut table(), None).ran.is_empty());
        assert_eq!(world.queue_len(), 0);
    }

    /// An object neither a `CCObject` (slot 0x18 answers 0, 0x0064A926) nor an area (type 4, 0x0064A95F) nor the module (type
    /// 3, 0x0064A98A), a world map or a pin, runs nothing for its event, which is freed (0x0064A9B5).
    #[test]
    fn process_event_0x0064a8c0_drops_an_event_for_an_object_with_no_handler() {
        let mut world = World::default();
        for kind in [ObjectType::Map, ObjectType::MapPatch] {
            let o = world.add(kind, "m", "m", 0, Vec3::ZERO);
            world.get_mut(o).unwrap().script = "rec".into();
            world.queue(delayed(o, 0.0));
        }
        assert!(dispatch(&mut world, &mut table(), None).ran.is_empty());
        assert_eq!(world.queue_len(), 0);
    }

    /// A `CCObject` (slot 0x18 answers itself, 0x0064A92F) has the event through its own handler (slot 0xC8, CALL at
    /// 0x0064A950), which runs its script with it.
    #[test]
    fn process_event_0x0064a8c0_runs_a_ccobjects_handler() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            world.get_mut(o).unwrap().script = "rec".into();
            world.queue(delayed(o, 0.0));
        }
        assert_eq!(ran(&dispatch(&mut world, &mut table(), None)), [(c, 100), (p, 100)]);
    }

    /// An area (type 4) has the event through `CCArea::EventHandler` (0x0067F180, CALL at 0x0064A97B): its script runs.
    #[test]
    fn process_event_0x0064a8c0_runs_an_areas_handler() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        world.get_mut(area).unwrap().script = "rec".into();
        world.queue(delayed(area, 0.0));
        assert_eq!(ran(&dispatch(&mut world, &mut table(), None)), [(area, 100)]);
    }

    /// The module (type 3) has the event through `CCModule::EventHandler` (0x005FF850, CALL at 0x0064A9A6): its script runs.
    #[test]
    fn process_event_0x0064a8c0_runs_the_modules_handler() {
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().script = "rec".into();
        world.queue(delayed(module, 0.0));
        assert_eq!(ran(&dispatch(&mut world, &mut table(), None)), [(module, 100)]);
    }

    /// The event goes to the object its addressee (+0x10, read at 0x0064A8E4, looked up at 0x0064A90C) names, not to its
    /// creator (+0xC) nor whatever its target field holds; the handler has the event's kind and creator as queued.
    #[test]
    fn process_event_0x0064a8c0_delivers_to_the_addressee() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let creator = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let to = world.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        for o in [creator, to, other] {
            world.get_mut(o).unwrap().script = "rec".into();
        }
        let mut e = EventData::new(101);
        e.creator = creator;
        e.target = other;
        assert!(world.add_event_delta_time(to, 0, 0, e, None));
        assert_eq!(ran(&dispatch(&mut world, &mut table(), None)), [(to, 101)]);
    }

    /// `World_Update` (0x0064B010) returns at its first test when the app's hold byte is set (0x0064B027): the frame's drain
    /// of the AI events is not reached, so the queued events wait for the hold's end.
    #[test]
    fn world_update_drains_no_events_while_the_world_is_held() {
        let mut world = World::default();
        let hero = world.hero();
        world.queue_delayed(delayed(hero, 0.0)); // AddEventDeltaTime's: an event of the drain
        world.set_held(true);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 1);
        world.set_held(false);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0);
    }

    /// `World_Update` (0x0064B010) does nothing at all while the app's stopped byte (+0x100) is set (`CMP byte [ECX+0x100], 0`
    /// at 0x0064B01C, `JNZ` to the return at 0x0064B027), and `CClientExoApp::SetPaused` (0x005D6740) sets that byte as a
    /// cutscene's enter does (`SetWorldClocksStopped` 0x005D5540): an event due when the player pauses is not delivered
    /// while the pause lasts, and is by the first frame after it.
    #[test]
    fn world_update_0x0064b010_drains_no_events_while_the_game_is_paused() {
        let mut world = World::default();
        let hero = world.hero();
        world.queue_delayed(delayed(hero, 0.0));
        assert!(world.set_paused(true));
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 1, "paused: the event waits");
        assert!(world.set_paused(false));
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0, "unpaused: the frame delivers it");
    }

    /// `GameModeController::Update` (0x00641F90) calls `World_Update` only where the current mode's slot +0x48 answers true
    /// (`CALL EDX` at 0x00641FAB, `JZ` 0x00641FAF past both masters' updates), and with no current mode not at all (`JZ`
    /// 0x00641FA4). The slot is `Stub::ReturnFalse` (0x005C5E80) in the vftables of the cutscene, fixed-camera, loading,
    /// movie, character-creation and party-picker modes and `Stub::ReturnTrue` (0x004137C0) in every other: in a movie, the
    /// party picker or the fixed camera a due event waits for a mode that runs the world.
    #[test]
    fn game_mode_controller_update_0x00641f90_drains_no_events_in_a_mode_that_does_not_run_the_world() {
        use crate::gui::GameMode;
        for mode in [
            GameMode::Movie,
            GameMode::PartyPicker,
            GameMode::Fixed,
            GameMode::Invalid,
        ] {
            let mut world = World::default();
            let hero = world.hero();
            world.queue_delayed(delayed(hero, 0.0));
            world.interface.game_mode = mode;
            dispatch_budgeted(&mut world, &mut table(), None);
            assert_eq!(world.queue_len(), 1, "{mode:?}: the event waits");
            world.interface.game_mode = GameMode::Explore;
            dispatch_budgeted(&mut world, &mut table(), None);
            assert_eq!(world.queue_len(), 0, "explore after {mode:?}: the frame delivers it");
        }
    }

    /// `GameModeCharGen::Update` (0x007193C0) calls `AIMaster::Update(0)` itself, first thing, every frame: character
    /// creation does not run the world (its slot +0x48 is false) yet drains the queue, with no test of the stopped byte and
    /// no budget (the flag 0 makes `UpdateState` 0x0064AE30 unbounded, `JZ` 0x0064AE40).
    #[test]
    fn game_mode_char_gen_update_0x007193c0_drains_every_due_event_each_frame() {
        let mut world = budgeted_world(20, vec![0, 1_000_000]);
        world.interface.game_mode = crate::gui::GameMode::CharGen;
        assert!(world.set_paused(true));
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0);
    }

    /// A SPAWN is `AIMaster::AddEventDeltaTime(0, 0, self, self, 10, event)` in each class's add-to-area (a creature's
    /// 0x006B6BC0 at 0x006B6C7F, a placeable's 0x00750B10 at 0x00750BB1, a trigger's 0x0079B6B0 at 0x0079B78D): a queued
    /// event, which only `AIMaster::Update` (0x0064AF00) delivers. Queued while a cutscene holds the world, it waits for
    /// the hold's end, where a delivery made at once (`AIMaster::DeliverNow` 0x0064AD80) still runs.
    #[test]
    fn add_event_delta_time_0x0064ace0_queues_a_spawn_that_waits_while_the_world_is_held() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.get_mut(p).unwrap().script = "rec".into();
        world.set_held(true);
        world.add_to_area(p);
        assert!(
            dispatch(&mut world, &mut table(), None).ran.is_empty(),
            "held: the SPAWN waits"
        );
        world.set_held(false);
        let done = dispatch(&mut world, &mut table(), None);
        assert_eq!(done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(), [(p, 3)]);
    }

    /// The swing's ATTACK_IMPACT is `AIMaster::AddEventDeltaTime(0, 0, attacker, attacker, 10, event)` (0x006A6080, the call
    /// at 0x006A615F): a queued event, which waits while a cutscene holds the world.
    #[test]
    fn add_event_delta_time_0x0064ace0_queues_an_attack_impact_that_waits_while_the_world_is_held() {
        use crate::game::combat::attack::combat_data::Hand;
        use crate::game::combat::attack::combat_data::Swing;
        use crate::game::combat::attack::swing::attack_impact;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let attacker = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let target = world.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
        world.get_mut(attacker).unwrap().script = "rec".into();
        while world.next_due().is_some() {}
        world.set_held(true);
        let hit = Hand {
            result: 1,
            target,
            effect: -1,
        };
        let swing = Swing {
            hands: [hit, Hand::RESET],
            duration: None,
            aim_loop: None,
            left: false,
        };
        attack_impact(&mut world, attacker, target, &swing);
        assert!(
            dispatch(&mut world, &mut table(), None).ran.is_empty(),
            "held: the impact waits"
        );
        world.set_held(false);
        let done = dispatch(&mut world, &mut table(), None);
        assert_eq!(done.ran.iter().map(|r| r.1).collect::<Vec<_>>(), [attacker]);
    }

    /// A delivery at once does not ask whether the clocks are stopped (`AIMaster::DeliverNow` 0x0064AD80; the tutorial
    /// control's `SendEvent` 0x00693290, which runs `genev_tutorial` through `CCObject::DeliverEventScript` 0x006985F0;
    /// `QueueCommand`'s PLAYER_COMMAND_ADDED, `RunEventScript` 0x00698960 at 0x0073CDD1): made with the game paused it is
    /// handled before the pause ends. A host path with no script runner leaves such an event on the queue due now
    /// (`World::queue`), so the paused frame is to deliver it, and only it: an event queued through `AddEventDeltaTime`
    /// beside it waits for the game to run.
    #[test]
    fn deliver_now_0x0064ad80_is_made_in_a_paused_frame() {
        let mut world = World::default();
        let hero = world.hero();
        assert!(world.set_paused(true));
        world.queue(delayed(hero, 0.0));
        world.queue_delayed(delayed(hero, 0.0));
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(
            world.queue_len(),
            1,
            "the delivery at once is made, the queued event waits"
        );
        assert!(world.set_paused(false));
        dispatch_budgeted(&mut world, &mut table(), None);
        assert_eq!(world.queue_len(), 0);
    }

    /// The screens' events to the module are `AIMaster::AddEventDeltaTime(0, 0, module, module, 10, event)`: the money
    /// event of `CCParty::UpdateMemberGuiStats` (0x0062FD60, the call at 0x0062FF57) and the party picker's accept
    /// (`GameModePartyPicker::ApplyPartyChanges` 0x00766C10, PARTYPICKER_CLOSED at 0x00767033). Queued events: raised
    /// while the world stands they are not run by a delivery made then, and run once it goes on.
    #[test]
    fn add_event_delta_time_0x0064ace0_queues_the_screens_events_to_the_module() {
        use crate::game_modes::screens::{PARTYPICKER_CLOSED, picker_submit};
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().script = "rec".into();
        let hero = world.hero();
        world.set_held(true);
        crate::game::party::member_gui_stats::announce_money(&mut world, hero);
        picker_submit(&mut world, &[], &[]);
        assert!(
            dispatch(&mut world, &mut table(), None).ran.is_empty(),
            "held: both wait"
        );
        world.set_held(false);
        let done = dispatch(&mut world, &mut table(), None);
        assert_eq!(
            done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
            [
                (module, crate::game::party::member_gui_stats::PARTY_MONEY_CHANGED),
                (module, PARTYPICKER_CLOSED)
            ]
        );
    }

    /// The area load's steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0): AREALOAD_SPECIAL is handed to the area's handler
    /// at once (`CCArea::RaiseAreaLoadSpecialEvent` 0x0067F1C0, the CALL of `CCArea::EventHandler` at 0x0067F275), where
    /// PRELOADEXIT and POSTLOADEXIT are `AddEventDeltaTime(0, 0, ...)` (the CALLs at 0x006C9110 and 0x006C9320), queued
    /// events: with the world held a delivery made then runs the first and leaves the two.
    #[test]
    fn area_load_steps_0x006c8ef0_queues_its_exit_events_and_hands_the_special_at_once() {
        use crate::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, AREALOAD_SPECIAL, area_load_steps};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        world.get_mut(area).unwrap().script = "rec".into();
        world.set_held(true);
        area_load_steps(&mut world, area, false);
        let kinds = |done: &Dispatched| done.ran.iter().map(|r| r.2).collect::<Vec<_>>();
        assert_eq!(kinds(&dispatch(&mut world, &mut table(), None)), [AREALOAD_SPECIAL]);
        world.set_held(false);
        assert_eq!(
            kinds(&dispatch(&mut world, &mut table(), None)),
            [AREALOAD_PRELOADEXIT, AREALOAD_POSTLOADEXIT]
        );
    }

    /// `AIMaster::UpdateState` (0x0064AE30) pops the queue's front (`PopEvent`, the call at 0x0064AEC4) and hands it to
    /// `AIMaster::ProcessEvent` (0x0064A8C0, the call at 0x0064AED4), a destroy (kind 0xB, `CCObject::EventHandler`
    /// 0x00698A50) as any other: a script that signals an event to an object and then destroys it with no delay has both
    /// queued through `AddEventNow` in that order (`CCObject::ForScript_DestroyObject` 0x00696A60 queues
    /// `AddEventDeltaTime(0, ms, ...)`), so the object's script runs the event and the object is destroyed after it.
    #[test]
    fn update_state_0x0064ae30_delivers_a_destroy_at_its_place_in_the_queue() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.get_mut(p).unwrap().script = "rec".into();
        world.queue_delayed(delayed(p, 0.0));
        crate::world::destroy::queue(&mut world, p, 0.0);
        let done = dispatch(&mut world, &mut table(), None);
        assert_eq!(
            done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
            [(p, 100)],
            "the event queued before the destroy runs on the object"
        );
        assert!(
            world.get(p).is_none(),
            "and the destroy behind it is delivered in the same drain"
        );
    }

    /// `AIMaster::UpdateState` (0x0064AE30): the budget's test stands before every event after the first, whatever its
    /// kind (0x0064AEA0-0x0064AEC0, ahead of `PopEvent`): a due destroy behind an event the budget stops at stays queued
    /// and its object stays until a later frame.
    #[test]
    fn update_state_0x0064ae30_counts_a_destroy_against_the_budget() {
        let mut world = budgeted_world(1, vec![0, 1_000_000]);
        let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        crate::world::destroy::queue(&mut world, p, 0.0);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert!(
            world.get(p).is_some(),
            "the clock is past the budget after the first event"
        );
        assert_eq!(world.queue_len(), 1);
        dispatch_budgeted(&mut world, &mut table(), None);
        assert!(world.get(p).is_none(), "the next frame's first event is the destroy");
    }
}

#[cfg(test)]
// The event queue's and the event delivery's contracts: where `AIMaster::AddEventDeltaTime` (0x0064ACE0) puts an event
// among those due with it, `AIMaster::DeliverNow` (0x0064AD80) running one inside the call, and how
// `CCObject::DeliverEventScript` (0x006985F0) tells an object's listeners.
mod events_tests {
    use crate::math::Vec3;
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    use crate::test_support::{creature, world};
    use std::collections::HashMap;
    use std::sync::Arc;

    use crate::scripting::commands::names::{
        ADD_TACTIC_PRESET_ID, DELAY_EVENT, DEPRECATED_EXECUTE_SCRIPT, ENABLEV_EVENT, EVENT as EVENT_COMMAND,
        GET_CURRENT_EVENT, GET_EVENT_TARGET, IS_EVENT_VALID, SET_LOCAL_INT, SET_LOCAL_OBJECT, SET_TACTIC_PRESET_ID,
        SIGNAL_EVENT,
    };

    use crate::scripting::commands::Functions;
    use crate::scripting::events::EventData;
    use crate::scripting::events::Scripts;
    use crate::scripting::events::dispatch;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use crate::world::state::timer::DAY_SECONDS;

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

    fn text(t: &str) -> Value {
        S(Arc::from(t))
    }

    /// `SetLocalInt(object, name, value)` (64) as a script's ops.
    fn set_int(object: u32, name: &str, value: i32) -> Vec<Op> {
        vec![
            Op::Const(I(value)),
            Op::Const(text(name)),
            Op::Const(O(object)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]
    }

    /// `SetLocalObject(object, name, GetEventTarget(GetCurrentEvent()))` (108, 126, 73).
    fn keep_target(object: u32, name: &str) -> Vec<Op> {
        vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TARGET,
                args: 1,
            },
            Op::Const(text(name)),
            Op::Const(O(object)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
        ]
    }

    /// `EnablevEvent(object, FALSE, kind)` (123): the object switches `kind` off.
    fn switch_off(object: u32, kind: i32) -> Vec<Op> {
        vec![
            Op::Const(I(kind)),
            Op::Const(I(0)),
            Op::Const(O(object)),
            Op::Action {
                command: ENABLEV_EVENT,
                args: 3,
            },
        ]
    }

    fn local(w: &World, o: u32, name: &str) -> i32 {
        w.get(o).unwrap().locals.ints.get(name).copied().unwrap_or(0)
    }

    /// Runs `ops` as a script of `caller`'s with `scripts` to run the events it delivers at once.
    fn run(w: &mut World, scripts: &mut Table, caller: u32, mut ops: Vec<Op>) {
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("caller", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut f = Functions::new(w);
        f.scripts = Some(scripts);
        machine.run(&script, &mut f).unwrap();
    }

    /// `SIGNALEVENT` (0x00657E40) and `DELAYEVENT` (0x00657F30) pass the running script's object as the queued entry's caller
    /// (`MOV EDX, [ESI+8]` at 0x00657ED3, `MOV ECX, [EBP+8]` at 0x00658064, the third argument of `AddEventDeltaTime`
    /// 0x0064ACE0, kept in the node's +0xC), whatever creator the event carries: a script that hands on the event it is
    /// handling queues it with itself as the caller, which a save writes (`CAIEvent::WriteBaseToSave` 0x0079BE40, field
    /// 0x40F9), the event's own creator (+0x24, what `GETEVENTCREATOR` 0x006582A0 reads) left as it was.
    #[test]
    fn add_event_delta_time_0x0064ace0_keeps_the_running_scripts_object_as_the_caller() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let to = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let maker = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        let hand_on = |w: &mut World, mut ops: Vec<Op>| {
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("caller", ops));
            let mut machine = Machine::default();
            machine.caller = me;
            let mut current = EventData::new(1001);
            current.creator = maker;
            w.get_mut(me).unwrap().current_event = Some(current);
            machine.run(&script, &mut Functions::new(w)).unwrap();
        };
        let current_event = Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        };
        // SignalEvent(to, GetCurrentEvent(), FALSE)
        hand_on(
            &mut w,
            vec![
                Op::Const(I(0)),
                current_event.clone(),
                Op::Const(O(to)),
                Op::Action {
                    command: SIGNAL_EVENT,
                    args: 3,
                },
            ],
        );
        // DelayEvent(60.0, to, GetCurrentEvent(), "")
        hand_on(
            &mut w,
            vec![
                Op::Const(text("")),
                current_event,
                Op::Const(O(to)),
                Op::Const(Value::Float(60.0)),
                Op::Action {
                    command: DELAY_EVENT,
                    args: 4,
                },
            ],
        );
        let written: Vec<(u32, u32, u32)> = w
            .write_event_queue()
            .iter()
            .map(|e| (e.caller, e.target, e.data.unwrap().event.creator))
            .collect();
        assert_eq!(written, [(me, to, maker), (me, to, maker)]);
    }

    /// The kinds of the events waiting, front first.
    fn queued_kinds(w: &World) -> Vec<i32> {
        w.pending_events().iter().map(|(_, q)| q.event.kind).collect()
    }

    /// `AddEventDeltaTime` 0x0064AD56 (`TEST EDI, EDI; JBE`): the milliseconds alone choose the end of its time an event goes
    /// to. None goes behind the events due with it (`AddEventNow` 0x0064A630) whatever the days, so two queued a whole day on
    /// come out in the order queued; a negative count is due in the past and, not none, goes in front (`AddEventLater`
    /// 0x0064A740), before an event due now. A count of a day's milliseconds or more queues nothing (0x0064AD32).
    #[test]
    fn add_event_delta_time_0x0064ace0_chooses_the_end_by_the_milliseconds_alone() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.add_event_delta_time(me, 1, 0, EventData::new(1), None));
        assert!(w.add_event_delta_time(me, 1, 0, EventData::new(2), None));
        assert!(w.add_event_delta_time(me, 0, 0, EventData::new(3), None));
        assert!(w.add_event_delta_time(me, 0, -100, EventData::new(4), None));
        assert!(!w.add_event_delta_time(me, 0, (DAY_SECONDS * 1000.0) as i32, EventData::new(5), None));
        assert_eq!(queued_kinds(&w), [4, 3, 1, 2]);
    }

    /// `DELAYEVENT` (0x00657F30) passes `SecondsToDays` (0x00A35D80) and `SecondsToDayMilliseconds` (0x00A35CF0) of its seconds:
    /// exactly one day's seconds is one day and no milliseconds (both let an equal count into their loops, 0x00A35D1A and
    /// 0x00A35D95), queued a day on; two days are two days and none, queued behind an event due then (0x0064AD56).
    #[test]
    fn delay_event_0x00657f30_splits_its_seconds_as_the_timer_does() {
        let delay = |w: &mut World, me: u32, kind: i32, seconds: f32| {
            let ops = vec![
                Op::Const(text("")),
                Op::Const(I(kind)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Const(O(me)),
                Op::Const(Value::Float(seconds)),
                Op::Action {
                    command: DELAY_EVENT,
                    args: 4,
                },
            ];
            run(w, &mut Table::default(), me, ops);
        };
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let now = w.now;
        delay(&mut w, me, 1, DAY_SECONDS);
        let due: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at - now).collect();
        assert_eq!(
            due,
            [f64::from(DAY_SECONDS)],
            "one day's seconds queue the event a day on"
        );
        w.add_event_delta_time(me, 2, 0, EventData::new(2), None);
        delay(&mut w, me, 3, 2.0 * DAY_SECONDS);
        assert_eq!(queued_kinds(&w), [1, 2, 3]);
    }

    /// `SignalEvent` with bProcessImmediate goes through `AIMaster::DeliverNow` (0x0064AD80), which processes the event before
    /// it returns (0x0064ADD0): the target's script has run when the calling script goes on, and nothing waits on the queue.
    /// Without it the event waits for the next drain (AddEventDeltaTime(0, 0), 0x00657EDE). (The record's allocation, 0x0064ADBC, has
    /// no failure to take in Rust.)
    #[test]
    fn deliver_now_0x0064ad80_runs_a_signalled_event_inside_the_call() {
        for immediate in [1, 0] {
            let (mut w, area) = world();
            let caller = creature(&mut w, area, 0, Vec3::ZERO);
            let target = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            w.get_mut(target).unwrap().script = "t".into();
            let mut scripts = Table::default().with("t", set_int(target, "heard", 1));
            let ops = vec![
                Op::Const(I(immediate)),
                Op::Const(I(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Const(O(target)),
                Op::Action {
                    command: SIGNAL_EVENT,
                    args: 3,
                },
            ];
            run(&mut w, &mut scripts, caller, ops);
            assert_eq!(local(&w, target, "heard"), immediate, "bProcessImmediate {immediate}");
            assert_eq!(queued_kinds(&w).len(), 1 - immediate as usize);
        }
    }

    /// `CCObject::EventHandler` (0x00698A50): the script event (10, `CMP EAX, 0xa` at 0x00698AFD) runs the target's event
    /// script with the event (`RunEventScript` 0x00698960 at 0x00698B11).
    #[test]
    fn event_handler_0x00698a50_runs_the_objects_script_for_a_script_event() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(target).unwrap().script = "own".into();
        let mut scripts = Table::default().with("own", set_int(target, "ran", 1));
        let mut e = EventData::new(1001);
        e.target = target;
        let at = w.now;
        w.queue_to(
            target,
            crate::scripting::events::Queued {
                at,
                event: e,
                script: None,
            },
        );
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, target, "ran"), 1);
    }

    /// An event of the engine's type 0x1D for `to`, due now, as `SetIndividualImpactAOEEvent` queues one (`PUSH 0x1d` at
    /// 0x0065C71C): a script's event type 1066 naming `script` in its string 0.
    fn queue_named(w: &mut World, to: u32, target: u32, script: Option<&str>) {
        let mut e = EventData::new(1066);
        e.target = target;
        e.strings = script.map(str::to_owned).into_iter().collect();
        e.plain = Some(crate::world::state::ai_master::NAMED_SCRIPT_EVENT);
        let at = w.now;
        w.queue_to(
            to,
            crate::scripting::events::Queued {
                at,
                event: e,
                script: None,
            },
        );
    }

    /// `CCObject::EventHandler` (0x00698A50): the event 0x1D (`CMP EAX, 0x1d` at 0x00698B2D) runs the script its string 0
    /// names (`CDataArrays::GetString(0)` at 0x00698BDD into `RunScript` 0x00A31E70 at 0x00698BE9), not the object's.
    #[test]
    fn event_handler_0x00698a50_runs_the_script_a_named_script_event_names() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(target).unwrap().script = "own".into();
        let mut scripts = Table::default()
            .with("own", set_int(target, "own_ran", 1))
            .with("named", set_int(target, "named_ran", 1));
        queue_named(&mut w, target, target, Some("named"));
        let done = dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, target, "named_ran"), 1);
        assert_eq!(local(&w, target, "own_ran"), 0);
        assert_eq!(done.ran.len(), 1);
        assert_eq!((done.ran[0].0.as_str(), done.ran[0].1), ("named", target));
        assert!(w.pending_events().is_empty(), "the event is spent");
    }

    /// `CCObject::EventHandler` (0x00698A50): the event 0x1D is the object's current event for its script (`MOV [ESI+0x2A8],
    /// EDI` at 0x00698B36), as it was queued: the script reads back the event's own target, another object's id here, which
    /// the handler does not set to the object (it does not pass through `DeliverEventScript`'s 0x0069867B).
    #[test]
    fn event_handler_0x00698a50_makes_the_named_script_event_the_current_event() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let mut scripts = Table::default().with("named", keep_target(target, "event_target"));
        queue_named(&mut w, target, other, Some("named"));
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(w.get(target).unwrap().locals.objects.get("event_target"), Some(&other));
    }

    /// `CCObject::EventHandler` (0x00698A50): the case 0x1D jumps to `RunScript` (`JMP 0x00698BCC`), past `RunEventScript`
    /// (0x00698960) and its gate: an object that has switched the event's type off still runs the named script, where a
    /// script event (10) of the same type is dropped.
    #[test]
    fn event_handler_0x00698a50_runs_a_named_script_event_of_a_type_switched_off() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(target).unwrap().script = "own".into();
        w.get_mut(target).unwrap().disabled_events.insert(1066);
        let mut scripts = Table::default()
            .with("own", set_int(target, "own_ran", 1))
            .with("named", set_int(target, "named_ran", 1));
        queue_named(&mut w, target, target, Some("named"));
        let mut plain = EventData::new(1066);
        plain.target = target;
        let at = w.now;
        w.queue_to(
            target,
            crate::scripting::events::Queued {
                at,
                event: plain,
                script: None,
            },
        );
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, target, "named_ran"), 1);
        assert_eq!(local(&w, target, "own_ran"), 0, "the script event of the type is gated");
    }

    /// `CCObject::EventHandler` (0x00698A50): after `RunScript` the case 0x1D returns (0x00698BEE); the listeners are
    /// `DeliverEventScript`'s (0x006985F0), so one registered for the event's type on the object is told nothing.
    #[test]
    fn event_handler_0x00698a50_tells_no_listener_of_a_named_script_event() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        let listener = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(listener).unwrap().script = "l".into();
        let mut scripts = Table::default()
            .with("named", set_int(target, "named_ran", 1))
            .with("l", set_int(listener, "heard", 1));
        w.listen(target, listener, 1066);
        queue_named(&mut w, target, target, Some("named"));
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, target, "named_ran"), 1);
        assert_eq!(local(&w, listener, "heard"), 0);
    }

    /// `CCObject::EventHandler` (0x00698A50): an event 0x1D with no string 0, or an empty one, runs nothing (`RunScript`
    /// 0x00A31E70 returns on a name of no length, 0x00A31EA8): not the object's own script either, and the event is spent.
    #[test]
    fn event_handler_0x00698a50_runs_nothing_for_a_named_script_event_without_a_name() {
        for name in [None, Some("")] {
            let (mut w, area) = world();
            let target = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(target).unwrap().script = "own".into();
            let mut scripts = Table::default().with("own", set_int(target, "own_ran", 1));
            queue_named(&mut w, target, target, name);
            let done = dispatch(&mut w, &mut scripts, None);
            assert!(done.ran.is_empty(), "{name:?}");
            assert_eq!(local(&w, target, "own_ran"), 0, "{name:?}");
            assert!(w.pending_events().is_empty(), "{name:?}");
        }
    }

    /// `CCObject::EventHandler` (0x00698A50): a plain event of a type it has no case for (16 on a creature, past `!= 2` at
    /// 0x00698BA4) does nothing: no script runs and the object stays.
    #[test]
    fn event_handler_0x00698a50_does_nothing_for_a_type_without_a_case() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(target).unwrap().script = "own".into();
        let mut scripts = Table::default().with("own", set_int(target, "ran", 1));
        let now = w.now;
        assert!(w.restore_plain_event(0x10, target, target, now));
        w.stack_uses_due();
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, target, "ran"), 0);
        assert!(w.get(target).is_some());
    }

    /// `DeliverEventScript` asks the object's LISTENER gate before each listener (0x00698724) and reads the list again at each
    /// pass (0x0069880E): a listener whose script switches EVENT_TYPE_LISTENER off on the object stops the listeners after it.
    /// A listener that is no object is passed over (0x00698712). The listeners are told only once the object's own script has
    /// run (0x0069863C the type on, 0x00698661 a script, 0x0069867B its target set to the object, 0x006986C1 and 0x006986D0 its
    /// listener record, 0x006986E3 one there), each through a new event (0x0069873E), an object's as its own event (0x00698778).
    /// The event is the caller's own value, so the null-pointer tests (0x00698621, 0x00698640, 0x00698818) have no case in Rust.
    #[test]
    fn deliver_event_script_0x006985f0_asks_the_listener_gate_before_each_listener() {
        let (mut w, area) = world();
        let source = creature(&mut w, area, 0, Vec3::ZERO);
        let first = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let second = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(source).unwrap().script = "s".into();
        w.get_mut(first).unwrap().script = "a".into();
        w.get_mut(second).unwrap().script = "b".into();
        let mut a = set_int(first, "heard", 1);
        a.extend(switch_off(source, 21));
        let mut scripts = Table::default()
            .with("s", set_int(source, "ran", 1))
            .with("a", a)
            .with("b", set_int(second, "heard", 1));
        w.listen(source, 9999, 1001);
        w.listen(source, first, 1001);
        w.listen(source, second, 1001);
        let mut e = EventData::new(1001);
        e.target = source;
        let at = w.now;
        w.queue_to(
            source,
            crate::scripting::events::Queued {
                at,
                event: e,
                script: None,
            },
        );
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, source, "ran"), 1);
        assert_eq!(local(&w, first, "heard"), 1);
        assert_eq!(
            local(&w, second, "heard"),
            0,
            "the gate was switched off by the listener before it"
        );
    }

    /// A listener that is an area or the module is told through its own script with no gate and no target (0x006987A6 an area:
    /// `RunAreaEventScript` 0x0067D6D0; 0x006987D1 the module: `RunEventScripts` 0x005FEB00), as an object's own delivery would
    /// not: the area hears it with EVENT_TYPE_LISTENER switched off on it, and its event's target stays OBJECT_INVALID; an object
    /// listener's event names it as the target (its own delivery, 0x0069867B). The event leaves the object's own script
    /// whatever the listeners do (0x00698818).
    #[test]
    fn deliver_event_script_0x006985f0_tells_an_area_through_its_own_script() {
        let (mut w, area) = world();
        let source = creature(&mut w, area, 0, Vec3::ZERO);
        let watcher = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let keeper = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(source).unwrap().script = "s".into();
        w.get_mut(area).unwrap().script = "ar".into();
        w.get_mut(watcher).unwrap().script = "w".into();
        w.get_mut(area).unwrap().disabled_events.insert(21);
        let mut scripts = Table::default()
            .with("s", Vec::new())
            .with("ar", keep_target(keeper, "area_target"))
            .with("w", keep_target(keeper, "watcher_target"));
        w.listen(source, area, 1001);
        w.listen(source, watcher, 1001);
        let mut e = EventData::new(1001);
        e.target = source;
        let at = w.now;
        w.queue_to(
            source,
            crate::scripting::events::Queued {
                at,
                event: e,
                script: None,
            },
        );
        dispatch(&mut w, &mut scripts, None);
        let kept = &w.get(keeper).unwrap().locals.objects;
        assert_eq!(kept.get("area_target"), Some(&crate::scripting::value::OBJECT_INVALID));
        assert_eq!(kept.get("watcher_target"), Some(&watcher));
        assert_eq!(w.get(area).unwrap().kind, ObjectType::Area);
    }

    /// `AIMaster::Update` (0x0064AF00) reads the world timer (`WorldTime` 0x00A35AF0, CALL at 0x0064AF26) and drains each
    /// event due by it (`EventPending` 0x0064A850, `CompareTimes` <= 0): one past, one due at that very time; one due later
    /// stays queued.
    #[test]
    fn update_0x0064af00_delivers_the_events_the_world_timer_has_reached() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.add_event_delta_time(me, 0, 1000, EventData::new(3), None));
        assert!(w.add_event_delta_time(me, 0, 0, EventData::new(2), None));
        assert!(w.add_event_delta_time(me, 0, -1000, EventData::new(1), None));
        dispatch(&mut w, &mut Table::default(), None);
        assert_eq!(queued_kinds(&w), [3]);
        w.now += 1.0;
        dispatch(&mut w, &mut Table::default(), None);
        assert!(queued_kinds(&w).is_empty(), "due once the timer reaches it");
    }

    /// The time is read once, before the drain (0x0064AF26), and `EventPending` is asked again with it after each event
    /// (0x0064AEE7): an event a handler queues for that same time (`SignalEvent` without bProcessImmediate, AddEventDeltaTime(0,
    /// 0) at 0x00657EDE) is delivered by the same drain.
    #[test]
    fn update_0x0064af00_delivers_an_event_queued_for_now_in_the_same_drain() {
        let (mut w, area) = world();
        let first = creature(&mut w, area, 0, Vec3::ZERO);
        let second = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(first).unwrap().script = "a".into();
        w.get_mut(second).unwrap().script = "b".into();
        let signal = vec![
            Op::Const(I(0)),
            Op::Const(I(1002)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(second)),
            Op::Action {
                command: SIGNAL_EVENT,
                args: 3,
            },
        ];
        let mut scripts = Table::default()
            .with("a", signal)
            .with("b", set_int(second, "heard", 1));
        assert!(w.add_event_delta_time(first, 0, 0, EventData::new(1001), None));
        dispatch(&mut w, &mut scripts, None);
        assert_eq!(local(&w, second, "heard"), 1);
        assert!(queued_kinds(&w).is_empty());
    }

    /// Only the front is looked at (`EventPending` 0x0064A850): a due event behind one not yet due waits for it, as in a
    /// queue a save left out of time order (`AIMaster::Load` 0x0064AAD0 appends as read).
    #[test]
    fn update_0x0064af00_stops_at_a_front_event_not_yet_due() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let now = w.now;
        let queued = |kind: i32, at: f64| {
            let mut event = EventData::new(kind);
            event.target = me;
            crate::scripting::events::Queued {
                at,
                event,
                script: None,
            }
        };
        w.queue_restored(me, queued(1, now + 1.0));
        w.queue_restored(me, queued(2, now));
        dispatch(&mut w, &mut Table::default(), None);
        assert_eq!(queued_kinds(&w), [1, 2], "the due one waits behind the front");
        w.now = now + 1.0;
        dispatch(&mut w, &mut Table::default(), None);
        assert!(queued_kinds(&w).is_empty());
    }

    /// While the world is held the world timer is frozen (`WorldTimer::Freeze` 0x00A35DE0) and `WorldTime` gives the frozen
    /// reading (+0x58, 0x00A35AFF): an event due after the moment it froze stays queued however long the hold, and falls
    /// due as far on from the thaw as it was from the freeze.
    #[test]
    fn update_0x0064af00_reads_the_frozen_timer_while_the_world_is_held() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        w.tick(10.0);
        assert!(w.add_event_delta_time(me, 0, 1000, EventData::new(1), None));
        w.set_held(true);
        let frozen = w.world_timer();
        w.tick(20.0);
        assert_eq!(w.world_timer(), frozen);
        dispatch(&mut w, &mut Table::default(), None);
        assert_eq!(queued_kinds(&w), [1], "the timer stood at the freeze");
        w.set_held(false);
        w.tick(20.5);
        dispatch(&mut w, &mut Table::default(), None);
        assert_eq!(queued_kinds(&w), [1], "half a second after the thaw");
        w.tick(21.0);
        dispatch(&mut w, &mut Table::default(), None);
        assert!(queued_kinds(&w).is_empty(), "a second after the thaw");
    }

    /// `Update(0)` (the chargen end at 0x007FCD26, the loading mode) is unbudgeted (0x0064AE33 `JZ` 0x0064AE57): every due
    /// event runs, however long the clock says the drain took.
    #[test]
    fn update_0x0064af00_with_the_flag_clear_drains_every_due_event() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let t = Arc::new(std::sync::atomic::AtomicI64::new(0));
        let c = t.clone();
        w.slice
            .set_clock(move || c.fetch_add(100_000, std::sync::atomic::Ordering::Relaxed) + 100_000);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        for kind in 0..20 {
            assert!(w.add_event_delta_time(me, 0, 0, EventData::new(kind), None));
        }
        dispatch(&mut w, &mut Table::default(), None);
        assert!(queued_kinds(&w).is_empty());
    }

    /// `CCArea::RemoveObject` 0x0068B050: the controlled creature leaving sends EXIT to the area, unless it is dead
    /// (0x0068B0DC jumps over it when `IsDead` answers nonzero).
    #[test]
    fn remove_object_0x0068b050_sends_no_exit_for_a_dead_controlled_creature() {
        let (mut w, area) = world();
        w.get_mut(area).unwrap().script = "rec".into();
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

    /// `GetCurrentEvent` (0x00658210) answers the event on the object running the script (the object by command +8, its slot
    /// +0x2A8, set around its delivery by `DeliverEventScript` 0x00698669 and put back at 0x00698828), not the latest event
    /// anywhere: a script `ExecuteScript` runs on the object handling an event sees that event, one run on another object that has
    /// none sees the null event.
    #[test]
    fn get_current_event_0x00658210_reads_the_running_objects_own_event() {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(me).unwrap().script = "handler".into();
        // IsEventValid(GetCurrentEvent()) kept on `me` as `name`.
        let keep_valid = |name: &str| {
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: IS_EVENT_VALID,
                    args: 1,
                },
                Op::Const(text(name)),
                Op::Const(O(me)),
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
            ]
        };
        // ExecuteScript(script, target) (8): the target is pushed first, the name on top.
        let execute = |script: &str, target: u32| {
            vec![
                Op::Const(O(target)),
                Op::Const(text(script)),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
            ]
        };
        let mut handler = execute("on_me", me);
        handler.extend(execute("on_other", other));
        let mut scripts = Table::default()
            .with("handler", handler)
            .with("on_me", keep_valid("own"))
            .with("on_other", keep_valid("other"));
        let ops = vec![
            Op::Const(I(1)),
            Op::Const(I(1001)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(me)),
            Op::Action {
                command: SIGNAL_EVENT,
                args: 3,
            },
        ];
        run(&mut w, &mut scripts, other, ops);
        assert_eq!(local(&w, me, "own"), 1, "the object handling the event reads it");
        assert_eq!(local(&w, me, "other"), 0, "an object with none reads the null event");
        assert!(
            w.get(me).unwrap().current_event.is_none(),
            "the slot is put back after the delivery"
        );
    }

    /// `ForScript_SetTacticPresetID` (0x007ADB40, from `SETTACTICPRESETID` 0x006516FC) delivers the LOAD_TACTICS_PRESET event
    /// through `AIMaster::DeliverNow` (call 0x007ADC8F) and `DeliverEventScript`, which names the creature the event's target
    /// (0x00698685): the creature's script reads GetEventTarget() as itself.
    #[test]
    fn set_tactic_preset_id_0x006516b0_load_event_names_the_creature_its_target() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::membership::restore_follower_state(&mut w, c, 1);
        w.get_mut(c).unwrap().script = "t".into();
        let mut scripts = Table::default().with("t", keep_target(c, "target"));
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(O(c)),
            Op::Action {
                command: ADD_TACTIC_PRESET_ID,
                args: 2,
            },
            Op::Const(I(7)),
            Op::Const(O(c)),
            Op::Action {
                command: SET_TACTIC_PRESET_ID,
                args: 2,
            },
        ];
        run(&mut w, &mut scripts, c, ops);
        assert_eq!(w.get(c).unwrap().locals.objects.get("target"), Some(&c));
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
        assert_eq!(e.ints, [9]);
    }

    /// `EnablevEvent(object, bEnable, kind)` (123) as a script's ops.
    fn enable(object: u32, on: i32, kind: i32) -> Vec<Op> {
        vec![
            Op::Const(I(kind)),
            Op::Const(I(on)),
            Op::Const(O(object)),
            Op::Action {
                command: ENABLEV_EVENT,
                args: 3,
            },
        ]
    }

    /// `CCModule::SetEventEnabled` 0x00601610: bEnable 0 (the JNZ at 0x00601623 not taken) inserts the type in the
    /// module's set at +0x178 (0x00600E40), so the module has it switched off.
    #[test]
    fn set_event_enabled_0x00601610_zero_switches_the_modules_type_off() {
        let (mut w, _) = world();
        let module = w.module();
        assert!(!super::gated(&w, module, super::ENTER), "the set starts empty");
        run(&mut w, &mut Table::default(), module, enable(module, 0, super::ENTER));
        assert!(super::gated(&w, module, super::ENTER));
    }

    /// 0x00601623 `JNZ`: any bEnable not 0, not only TRUE, erases the type (0x006010C0), switching it on again.
    #[test]
    fn set_event_enabled_0x00601610_any_nonzero_switches_it_on_again() {
        let (mut w, _) = world();
        let module = w.module();
        for on in [1, 2, -1] {
            run(&mut w, &mut Table::default(), module, enable(module, 0, super::ENTER));
            assert!(super::gated(&w, module, super::ENTER));
            run(&mut w, &mut Table::default(), module, enable(module, on, super::ENTER));
            assert!(!super::gated(&w, module, super::ENTER), "bEnable {on}");
        }
    }

    /// The insert and erase are by the exact type: other types on the module keep their state.
    #[test]
    fn set_event_enabled_0x00601610_changes_only_the_given_type() {
        let (mut w, _) = world();
        let module = w.module();
        let other = super::ENTER + 1;
        run(&mut w, &mut Table::default(), module, enable(module, 0, other));
        run(&mut w, &mut Table::default(), module, enable(module, 0, super::ENTER));
        run(&mut w, &mut Table::default(), module, enable(module, 1, super::ENTER));
        assert!(!super::gated(&w, module, super::ENTER));
        assert!(super::gated(&w, module, other), "still off");
        assert!(!super::gated(&w, module, super::ENTER - 1), "never touched");
    }

    /// A set: enabling a type never disabled does nothing, disabling twice is one entry, and one enable clears it.
    #[test]
    fn set_event_enabled_0x00601610_keeps_a_set() {
        let (mut w, _) = world();
        let module = w.module();
        run(&mut w, &mut Table::default(), module, enable(module, 1, super::ENTER));
        assert!(!super::gated(&w, module, super::ENTER));
        assert!(w.get(module).unwrap().disabled_events.is_empty());
        run(&mut w, &mut Table::default(), module, enable(module, 0, super::ENTER));
        run(&mut w, &mut Table::default(), module, enable(module, 0, super::ENTER));
        assert_eq!(w.get(module).unwrap().disabled_events.len(), 1);
        run(&mut w, &mut Table::default(), module, enable(module, 1, super::ENTER));
        assert!(!super::gated(&w, module, super::ENTER));
    }

    /// No range check on the type: a negative one and a script's own (1000 up) are switched off and on alike.
    #[test]
    fn set_event_enabled_0x00601610_takes_any_type() {
        let (mut w, _) = world();
        let module = w.module();
        for kind in [-5, 1000, 0] {
            run(&mut w, &mut Table::default(), module, enable(module, 0, kind));
            assert!(super::gated(&w, module, kind), "type {kind} off");
            run(&mut w, &mut Table::default(), module, enable(module, 1, kind));
            assert!(!super::gated(&w, module, kind), "type {kind} on");
        }
    }
}
