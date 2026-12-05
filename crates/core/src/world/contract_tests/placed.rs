//! The objects placed in an area (the areas page's part B): a placed object's first SPAWN. Lodged here from the areas'
//! contract until the placeables' rollout, which owns `CCTrigger` and `CCPlaceable`. A creature crossing triggers is
//! the creature's (`CCCreature::RefreshTriggerMembership`, world/creature/contract_tests/set_location.rs).

use super::*;
use crate::scripting::events::SPAWN;

/// A row of a placed object's entries: its kind, restored from a save or not, SPAWN switched off at its first entry,
/// and the SPAWNs queued at its first entry and at a later one into another area.
struct Entry {
    case: &'static str,
    kind: ObjectType,
    restored: bool,
    switched_off: bool,
    first: usize,
    later: usize,
}

/// When a placeable or a trigger is first set into an area, the object shall immediately queue SPAWN to itself, the
/// event naming no creator, once, and never at a later entry or when restored from a save. [the add-to-areas
/// 0x00750B10, 0x0079B6B0, which write the event's type alone; the flag set either way at 0x006B6C87; the loads
/// 0x0074FE30, 0x0079A7E0]
#[test]
fn a_placed_object_hears_spawn_at_its_first_entry_alone_and_never_when_restored() {
    #[rustfmt::skip]
    let rows = [
        Entry { case: "a placeable", kind: ObjectType::Placeable, restored: false, switched_off: false, first: 1, later: 0 },
        Entry { case: "a trigger", kind: ObjectType::Trigger, restored: false, switched_off: false, first: 1, later: 0 },
        Entry { case: "a placeable restored", kind: ObjectType::Placeable, restored: true, switched_off: false, first: 0, later: 0 },
        Entry { case: "a trigger restored", kind: ObjectType::Trigger, restored: true, switched_off: false, first: 0, later: 0 },
        Entry { case: "SPAWN switched off still sets the flag", kind: ObjectType::Placeable, restored: false, switched_off: true, first: 0, later: 0 },
        Entry { case: "an item, no kind that spawns", kind: ObjectType::Item, restored: false, switched_off: false, first: 0, later: 0 },
    ];
    for row in rows {
        let (mut w, _, a, b) = two_areas();
        let o = unplaced(&mut w, row.kind, row.restored);
        switch_event(&mut w, o, SPAWN, row.switched_off);
        script_moves(&mut w, o, a, Vec3::ZERO);
        let spawn = (o, SPAWN, crate::scripting::value::OBJECT_INVALID);
        let first: Vec<_> = due(&mut w).into_iter().filter(|e| e.1 == SPAWN).collect();
        assert_eq!(first, vec![spawn; row.first], "{}: its first entry", row.case);
        switch_event(&mut w, o, SPAWN, false);
        script_moves(&mut w, o, b, Vec3::ZERO);
        let later: Vec<_> = due(&mut w).into_iter().filter(|e| e.1 == SPAWN).collect();
        assert_eq!(later, vec![spawn; row.later], "{}: a later entry", row.case);
    }
}
