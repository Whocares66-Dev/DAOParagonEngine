#[cfg(test)]
use paragon_core::world::World;
use paragon_formats::save::Save;

/// The AI master's queue as the save keeps it (SavegameEventQueue), as core's [`World::load`] (`AIMaster::Load`
/// 0x0064AAD0), which keeps or deletes each record and queues it at its own due moment. An
/// event whose target isn't in the world (in an area not entered) stays queued, and is dropped when it
/// comes due with its target still absent, as the engine's ProcessEvent drops it (0x0064A9B5;
/// DAOLib dev/LOAD_EVENTS.md).
///
/// A plain entry (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27 are the ones seen, read by 0x0079BF60 from its five fields,
/// whatever the id) is an engine event with no data, delivered to its target's `EventHandler` (`AIMaster::ProcessEvent`
/// 0x0064A8C0, slot 0xC8): [`paragon_core::world::World::restore_plain_event`] says what each comes to (27 the
/// creature's handler takes to the net layer at 0x006A25D6 and nothing more; the placeable's handler 0x0074D030 and the
/// item's 0x00753B10 pass 6, 7, 12 and 13 by too, the item's using one of its stack up on 16
/// ([`paragon_core::world::World::stack_uses_due`]); the area's 0x0067F180 and the module's 0x005FF850 run a script
/// only for an event with data).
///
/// A script event's record (`SCE1`) comes with id 10 or 24 (0x0079C0C0). Id 10 is the script event, queued again for
/// its target; id 24 is the creature handler's own (0x006A25C0 at 0x006A2633), which places the creature of its data's
/// object 0 (its SetLocation slot called at 0x006A26AF)
/// at its floats 0 to 2 in the receiver's area and runs no script
/// ([`paragon_core::world::World::restore_location_event`]).
pub fn saved_events(save: &Save) -> Vec<paragon_core::world::state::ai_master::ReadEvent> {
    save.events
        .iter()
        .map(|e| paragon_core::world::state::ai_master::ReadEvent {
            day: e.day,
            time: e.time,
            caller: e.caller,
            target: e.target,
            id: e.id,
            data: e.script.as_ref().map(|s| {
                let mut event = paragon_core::scripting::events::EventData::new(s.kind);
                event.creator = s.creator;
                // The event's own target, apart from the object it is delivered to (a perception event names another).
                event.target = s.target;
                // Every list of the event's base, as `CScriptEvent::ReadFromSave` (0x0069CDC0) reads them.
                event.data = crate::saved_effects::core_arrays(&s.data.arrays);
                event.resources.clone_from(&s.data.resources);
                paragon_core::world::state::ai_master::ReadScriptEvent {
                    event,
                    script: (!s.script.is_empty()).then(|| s.script.clone()),
                }
            }),
        })
        .collect()
}

/// The save's events put back in the queue at once, as the load's step 0x12 does (core's
/// `World::place_party_after_load`): for the tests that read a world made from a save without placing its party.
#[cfg(test)]
pub fn restore_events(world: &mut World, save: &Save) -> usize {
    world.load(saved_events(save))
}
