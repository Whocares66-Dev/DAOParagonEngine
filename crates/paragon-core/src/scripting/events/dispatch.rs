use super::{Dispatched, Scripts, deliver, frame_drains};
use crate::game::combat::aoe;
use crate::gui::GameMode;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::ai_master::Due;

/// `AIMaster::UpdateState::s_unboundedQueueLength` (0x00C0137C): above this many queued events the drain takes them
/// all.
const UNBOUNDED_QUEUE_LENGTH: usize = 500;
/// `s_eventsPerBudgetStep` (0x00C01380), the divisor at 0x0064AE65 in `AIMaster::UpdateState` (0x0064AE30): the budget
/// grows for each 10 events queued.
const EVENTS_PER_BUDGET_STEP: usize = 10;
/// `s_budgetMicrosecondsPerStep` (0x00C01384), multiplied at 0x0064AE6F in `AIMaster::UpdateState` (0x0064AE30): 100 us
/// a step.
const BUDGET_US_PER_STEP: i64 = 100;
/// The base, the immediate 0x3E8 added at 0x0064AE76 in `AIMaster::UpdateState` (0x0064AE30): 1000 us.
const BUDGET_BASE_US: i64 = 1000;
/// The most events one dispatch delivers. Improvement over the exe: `AIMaster::UpdateState` (0x0064AE30) loops while
/// an event is due with no count, so above 500 queued (unbudgeted) a script that signals itself on every delivery holds
/// the frame for ever; here a dispatch stops after this many.
pub(super) const MOST_EVENTS_A_DISPATCH: usize = 10_000;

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
pub fn dispatch(world: &mut World, scripts: &mut dyn Scripts, data: &dyn Data) -> Dispatched {
    let mut done = Dispatched::default();
    dispatch_within(world, scripts, data, None, &mut done);
    done
}

/// The frame's drain of the AI events, `AIMaster::Update` (0x0064AF00) -> `AIMaster::UpdateState` (0x0064AE30), as
/// `World_Update` (0x0064B010) runs it: [`dispatch`] within a time budget of `1000 + 100 x (n / 10)` microseconds, `n`
/// the events queued as it begins. The first event always runs; before each next one the slice's clock
/// (`Clock::Microseconds`, [`crate::ai::ai_slice::SliceState::now_us`]) is read and the drain stops once the time since
/// it began is strictly past the budget: the rest wait for the next frame, the first frame's drain included. No budget
/// in the loading mode (9, the area load's own world update, `limitTime` 0 at 0x0064B03C) or character creation's
/// (`AIMaster::Update(0)`), or with more than 500 queued.
///
/// The drain is made only where the exe's frame makes it ([`frame_drains`]): every queued event waits while the world
/// clocks are stopped or the mode does not run the world, and such a frame delivers nothing from the queue. A delivery
/// at once (`AIMaster::DeliverNow` 0x0064AD80) is not part of the drain and never on the queue
/// ([`World::deliver_now`]); what the deliveries at once since the last call ran and printed is handed back with this
/// call's own.
pub(crate) fn dispatch_budgeted(world: &mut World, scripts: &mut dyn Scripts, data: &dyn Data) -> Dispatched {
    let mode = world.game_mode_controller().mode();
    let stopped = world.world_clocks_stopped();
    let area_steps = world.loading_routine() == Some(crate::game_modes::game_mode_loading::LoadRoutine::AreaLoadSteps);
    if !frame_drains(mode, stopped, world.world_held(), area_steps) {
        return world.take_delivered_now();
    }
    world.sync_held_script_timers();
    // 0x0064AE33 `CMP byte [ESP+0x18], 0; JZ` (the mode-9 call and character creation's are unbudgeted); 0x0064AE4A
    // `CMP EAX, [0x00C0137C]; JBE` (more than 500 queued: unbudgeted); 0x0064AE65-0x0064AE76 the budget `n / 10 * 100 +
    // 1000`.
    let n = world.queue_len();
    let budgeted = !matches!(mode, GameMode::Loading | GameMode::CharGen) && n <= UNBOUNDED_QUEUE_LENGTH;
    let budget = budgeted.then(|| {
        (
            world.slice().now_us(),
            BUDGET_BASE_US + BUDGET_US_PER_STEP * (n / EVENTS_PER_BUDGET_STEP) as i64,
        )
    });
    let mut done = world.take_delivered_now();
    dispatch_within(world, scripts, data, budget, &mut done);
    let made_meanwhile = world.take_delivered_now();
    done.absorb(made_meanwhile);
    done
}

/// [`dispatch`], stopping before an event past the budget (its start and its microseconds) where one is given,
/// writing directly into `done`.
fn dispatch_within(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: &dyn Data,
    budget: Option<(i64, i64)>,
    done: &mut Dispatched,
) {
    // Bounded, so a script that signals itself each time cannot hold the frame.
    for taken in 0..MOST_EVENTS_A_DISPATCH {
        // 0x0064AEA0-0x0064AEA9: no test for the first event (BL) or an unbounded drain; 0x0064AEAB `CALL
        // Clock::Microseconds`, 0x0064AEBE `CMP EAX, EDI; JA 0x0064AEF0` (strictly past the budget: return).
        if taken > 0
            && let Some((start, us)) = budget
            && world.slice().now_us() - start > us
        {
            break;
        }
        // 0x0064AEC4 `PopEvent`, 0x0064AED4 `ProcessEvent`: the front, whatever its kind, each one a turn of the loop
        // the budget's test above stood before.
        let (target, queued) = match world.next_due_event() {
            None => break,
            Some(Due::Handled) => continue,
            Some(Due::AreaOfEffectDestroy(aoe)) => {
                let mut functions = crate::scripting::delivery::functions(world);
                functions.game.scripts = Some(&mut *scripts);
                functions.game.tables = data;
                // CCAreaOfEffectObject::EventHandler, 0x007E4A50
                aoe::area_of_effect_destroy_event(&mut functions.game, aoe);
                done.log.append(&mut functions.game.take_printed());
                continue;
            }
            Some(Due::Script(target, queued)) => (target, queued),
        };
        deliver(world, scripts, data, done, target, queued);
    }
}
