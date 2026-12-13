//! Events (dev/plan.md, workstream 5): what wakes a script. An event is one of the engine's
//! structures (script.ldf's ENGINE_STRUCTURE_0): its type (script.ldf's `EVENT_TYPE_*` under
//! 1000, the scripts' own in `events_h` from 1000), its creator and target, and its arguments by
//! index, of each kind. `SignalEvent` queues one to an object, `DelayEvent` after a time and
//! perhaps to another script, and the dispatcher hands each due event to its target's script,
//! which handles it or passes it on (`HandleEvent`, usually to `rules_core`).

mod data;
mod delivery;
mod dispatch;
mod lifecycle;

pub use data::{Dispatched, EffectValidity, EventData, Queued, Scripts};
pub(crate) use data::{LISTENER, SPAWN};
pub use delivery::run_event;
pub(crate) use delivery::{deliver, event_script, gated, next_listener, run_event_now};
pub use dispatch::dispatch;
pub(crate) use dispatch::dispatch_budgeted;
#[cfg(test)]
pub(crate) use lifecycle::end_finished_commands;
pub use lifecycle::{controlled_exits_area, end_finished_command};

use crate::gui::GameMode;
use crate::world::World;
use crate::world::game::Data;

/// Whether a frame in `mode` drains the AI events, by who calls `AIMaster::Update` (0x0064AF00) in the exe's frame:
/// - a mode that runs the world (its slot +0x48 true, [`GameMode::runs_world`]):
///   `GameModeController::Update` (0x00641F90, the slot asked at 0x00641FA8) calls `World_Update` (0x0064B010), which
///   returns at once while the app's stopped byte (+0x100) is set (0x0064B01C, `JNZ` 0x0064B027) and else drains
///   (0x0064B047). `stopped` is that byte (`CClientExoApp::SetWorldClocksStopped` 0x005D5540, set by the game's pause
///   and by a cutscene's enter alike);
/// - character creation: its slot is false, and `GameModeCharGen::Update` (0x007193C0) calls `AIMaster::Update(0)`
///   itself every frame, with no test of the byte;
/// - the loading mode: its slot is false, and the area load steps call the drain themselves
///   (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, steps 4, 5 and 8), which the host's frame stands for here while the
///   mode is at those steps (`area_steps`), a cutscene's hold (`held`) alone stopping it. Before them a load's routine
///   drains only where it says so itself (the list swap's EXIT, [`controlled_exits_area`]), so a load taken this frame
///   delivers nothing of the world it leaves;
/// - any other mode (a cutscene, a movie, the party picker, the fixed camera: slot +0x48 `Stub::ReturnFalse`
///   0x005C5E80), and no mode at all (`JZ` 0x00641FA4): nothing calls it, and the events wait for a mode that does.
pub(crate) fn frame_drains(mode: GameMode, stopped: bool, held: bool, area_steps: bool) -> bool {
    match mode {
        GameMode::CharGen => true,
        GameMode::Loading => area_steps && !held,
        mode => mode.runs_world() && !stopped,
    }
}

/// `CCObject::EventHandler` (0x00698A50), its case 0x1D ([`crate::world::state::ai_master::NAMED_SCRIPT_EVENT`], `CMP
/// EAX, 0x1d` at 0x00698B2D): the event becomes the object's current one (`MOV [ESI+0x2A8], EDI` at 0x00698B36) and the
/// script its string 0 names (`CDataArrays::GetString(0)`, 0x00698BDD) is run on the object at once
/// (`CVirtualMachine::RunScript` 0x00A31E70 at 0x00698BE9).
pub(crate) fn event_handler_runs_named_script(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: &dyn Data,
    done: &mut Dispatched,
    object: u32,
    event: EventData,
) {
    delivery::run_named_script(world, scripts, data, done, object, event);
}

#[cfg(test)]
mod tests;
