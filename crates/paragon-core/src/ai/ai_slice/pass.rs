//! The world's frame pass, from opening the level lists through each creature's turn.

use super::{LEVELS, Walk};
use crate::world::World;
use crate::world::state::{activity::Activity, object::Object};

/// The head of one frame of `World_Update` (0x0064B010): the pass opened over the level lists as they stand, which only
/// `AIMaster::SetAILevel` (0x0064B400) and `ClearAILevel` (0x0064B240) change ([`SliceState::move_level`](super::SliceState::move_level)): a
/// placeable, a trigger and an area of effect join level 0 as they are made (`World::add`), a creature where its
/// `UpdateAILevel` puts it, an item only where a script sets its level, and each leaves its list in its destructor
/// (`World::destroy`); `loading` the game mode 9, where every creature updates once. The host then takes the creatures one at a time ([`next_creature`]) and runs each one's
/// update whole before the next. False for a frame the world does not update (`runs`, the head's gate asked before the
/// drain, 0x0064B027): no creature is taken and the clock stands.
///
/// The ObjectTimer is the world time since the creature's own last `ObjectTimer::Update`, so it keeps counting for a
/// creature the pass does not reach (sliced out, or at level -1) and for a conversation's participant, whose update
/// returns before its timer is read (0x006BE500-0x006BE51C, then 0x006BE58D): the first update after the conversation
/// is given all of it. An inactive creature's update returns before it too, but `CCObject::SetActive` (0x00698CD0) runs
/// `ObjectTimer::Update` on each change of the byte, so the timer's next reading counts from the reactivation: its
/// inactive time is never handed out.
pub fn begin_frame(world: &mut World, loading: bool, runs: bool) -> bool {
    let state = world.scheduler_mut();
    state.dt_ms.clear();
    state.order.clear();
    state.walk = None;
    state.running = None;
    state.due.get_or_insert_with(Default::default).clear();
    if !runs {
        state.report = None;
        return false;
    }
    state.start_report();
    state.walk = Some(Walk::new(loading));
    true
}

/// `World_Update`'s head gate (0x0064B010, `JNZ` 0x0064B027), asked once before its drain: the world runs. The loading
/// mode does not run the world; its one pass is the area load's (`AIMaster::UpdateObjects` called at 0x006C915E), which
/// asks the stopped byte alone (0x0064B01C).
pub fn world_update_runs(world: &World, loading: bool) -> bool {
    if loading {
        !world.world_clocks_stopped()
    } else {
        world.world_runs()
    }
}

/// The next creature whose update runs this frame, in `World_Update`'s order, or none once the pass is over: the clock
/// is read before it, after the updates before it have run (0x0064B0C0), so the budget is measured. A creature whose
/// active byte (+0x2C5) is clear keeps its place in the round-robin and is passed by (0x0064B12F). Taking it is its
/// update's start: it is due from now on, and its `ObjectTimer` is read (0x006BE58D) unless it is a conversation's
/// participant, whose update returns before (the host's [`crate::game::creature_update`] gates then skip its parts). A
/// creature's first update finds the timer unset and only sets it: it is given 0 ms (0x006FA1D0's first branch writes
/// +0 and +4, not +8).
pub fn next_creature(world: &mut World) -> Option<u32> {
    let state = world.scheduler_mut();
    let mut walk = state.walk.take();
    let mut slice = std::mem::take(&mut state.slice);
    state.charge_running();
    let state = world.slice();
    let mut budgets = [None; LEVELS];
    let mut taken = None;
    let ecs = world.ecs();
    if let Some(walk) = &mut walk {
        // NextObject tests existence even when it wraps. Keep its entity for the active and frozen checks.
        let entity = std::cell::Cell::new(None);
        let exists = |id: u32| {
            let found = world.entity_of(id).filter(|&e| ecs.get::<Object>(e).is_some());
            entity.set(found);
            found.is_some()
        };
        while let Some(id) = walk.next(
            &mut slice,
            &state.lists,
            &mut || state.now_us(),
            &exists,
            &mut |level, budget| budgets[level] = Some(budget),
        ) {
            if let Some(e) = entity.get()
                && ecs.get::<Activity>(e).is_some_and(|a| a.active)
            {
                let frozen = ecs.get::<crate::conversation::dialog_participant::Frozen>(e).is_some();
                taken = Some((id, walk.level, frozen));
                break;
            }
        }
    }
    let state = world.scheduler_mut();
    state.slice = slice;
    if let Some(r) = state.report.as_mut() {
        for (level, budget) in budgets.into_iter().enumerate() {
            if let Some(budget) = budget {
                r.levels[level].budget_us = budget;
            }
        }
    }
    let Some((id, level, frozen)) = taken else {
        state.finish_report();
        return None;
    };
    state.walk = walk;
    state.due.get_or_insert_with(Default::default).insert(id);
    state.order.push(id);
    let dt = (!frozen).then(|| world.update_object_timer(id));
    let state = world.scheduler_mut();
    if let Some(dt) = dt {
        state.dt_ms.insert(id, dt);
    }
    if state.report.is_some() {
        state.running = Some((id, level, state.now_us()));
    }
    Some(id)
}

/// A whole frame's pass for a host that has nothing of its own between the creatures (a test, a tool): the world clock
/// advanced by `frame_ms` (`EC::WorldTimer::Advance` 0x00A35A10), [`begin_frame`], then each creature [`next_creature`]
/// gives handed to `run`.
pub fn run_pass(world: &mut World, frame_ms: f32, loading: bool, run: &mut dyn FnMut(&mut World, u32)) {
    let runs = world_update_runs(world, loading);
    if runs {
        // The world clock accumulates over the entire session.
        world.clock_mut().now += f64::from(frame_ms) * f64::from(crate::ai::ai_slice::SECONDS_PER_MS);
    }
    if !begin_frame(world, loading, runs) {
        return;
    }
    while let Some(id) = next_creature(world) {
        run(world, id);
    }
}
