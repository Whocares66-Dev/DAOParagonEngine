//! The save's event queue: what `AIMaster::WriteEventQueue` (0x0064A9D0) writes of a loaded save's plain events.

use super::*;
#[cfg(test)]
use crate::save::capture::game_record::capture;
use crate::save::savegame;
use daolib_sys::save::SavedEvent;
use daolib_sys::save::SavedScriptEvent;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

/// `AIMaster::WriteEventQueue` (0x0064A9D0) writes every queued plain event, whatever its type, in the list's order: those of a
/// loaded save that this world does not run are written again by the next save with their caller, target and due moment,
/// among a script event. One of a type `CAIEvent::ReadFromSave` (0x0079C0C0) has no case for was deleted on load
/// (0x0064ABBF), so the next save does not write it.
#[test]
fn plain_events_of_every_type_survive_a_save() {
    const TIMER: (i32, i32) = (450_280, 5_610_030);
    const NOW: f64 = 50.0;
    const LATER: f64 = 900.0;
    const SECOND_MS: i32 = 1000;
    const SCRIPT_KIND: i32 = 7;
    const SCRIPT_EVENT: i32 = 10;
    // The ids a save of the original keeps (6, 7, 12, 13, 27), the item's use (0x10), and one ReadFromSave has no case for.
    const IDS: [i32; 4] = [6, 0x10, 27, 99];
    const UNUSED_ID: u32 = 70;
    let fixture = |now: f64| {
        let mut w = World::default();
        w.set_clocks(TIMER.0, TIMER.1, 10.0);
        w.clock_mut().now = now;
        let area = w.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut w, area);
        w
    };
    let tree = savegame::SaveTree::default();
    let capture_of = |w: &World| capture(w, None, &tree, &Default::default(), &|_, _| None).expect("capture");
    let mut save = capture_of(&fixture(NOW));
    let due = |seconds: i32| (save.world_timer.0, save.world_timer.1 + seconds * SECOND_MS);
    let plain = |i: usize, id: i32| {
        let at = due(i as i32 + 1);
        SavedEvent {
            kind: "EBAS".into(),
            day: at.0,
            time: at.1,
            caller: UNUSED_ID + 2 * i as u32,
            target: UNUSED_ID + 2 * i as u32 + 1,
            id,
            script: None,
        }
    };
    let mut loaded: Vec<SavedEvent> = IDS.iter().enumerate().map(|(i, &id)| plain(i, id)).collect();
    // A script event due between the second and the third plain event keeps its place among them.
    let at = due(loaded.len() as i32 / 2).1 + SECOND_MS / 2;
    loaded.insert(
        2,
        SavedEvent {
            kind: "ESCR".into(),
            day: save.world_timer.0,
            time: at,
            caller: UNUSED_ID,
            target: UNUSED_ID,
            id: SCRIPT_EVENT,
            script: Some(SavedScriptEvent {
                kind: SCRIPT_KIND,
                creator: UNUSED_ID,
                target: UNUSED_ID,
                ..Default::default()
            }),
        },
    );
    save.events = loaded.clone();
    let mut again = fixture(LATER);
    // The load puts the world timer to the save's first (`World::set_clocks`), then reads the queue (`World::load`).
    again.set_clocks(save.world_timer.0, save.world_timer.1, 10.0);
    savegame::world_restore::restore_events(&mut again, &save);
    let kept = capture_of(&again);
    // Each list's due moments are taken from its own save's world timer.
    let ids = |events: &[SavedEvent], timer: (i32, i32)| {
        events
            .iter()
            .map(|e| (e.id, e.caller, e.target, e.day - timer.0, e.time - timer.1))
            .collect::<Vec<_>>()
    };
    let read: Vec<SavedEvent> = loaded
        .iter()
        .filter(|e| e.script.is_some() || paragon_core::world::state::ai_master::SAVED_PLAIN_EVENTS.contains(&e.id))
        .cloned()
        .collect();
    assert_eq!(read.len(), loaded.len() - 1, "the type with no case is deleted on load");
    assert_eq!(
        ids(&kept.events, kept.world_timer),
        ids(&read, save.world_timer),
        "every kept type, in the list's order, due as far on as it was"
    );
    // Once due they are delivered and freed.
    again.clock_mut().now = LATER + f64::from(loaded.len() as i32 + 1);
    again.stack_uses_due();
    assert!(capture_of(&again).events.iter().all(|e| e.script.is_some()));
}
