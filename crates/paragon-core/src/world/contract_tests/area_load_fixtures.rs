//! Module events, area loading, and instance placement.

use super::area_object_fixtures::two_areas;
use super::{bare_world, due, object};
use crate::math::Vec3;
use crate::scripting::events::Scripts;
use crate::scripting::machine::Script;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// The module's load (`CCModule::Load` 0x00605430), a saved game's or a new one's: the event it answers to run at once.
pub(super) fn module_loads(w: &mut World, from_save: bool) -> crate::scripting::events::EventData {
    crate::world::area::send_module_events(w, from_save)
}

/// The module's stage names as `CCModule::Load` (0x00605430) leaves them after its GETCHARSTAGE, from the stage area
/// and party picker table `given` (as SetPartyPickerStage gives them): (area, table).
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
    w.begin_area_load_steps();
    crate::world::area::area_load_steps(w, saved, &mut crate::world::World::add_event_now);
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
    w.add_event_now(area, event);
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
    crate::scripting::events::dispatch(w, scripts, data.unwrap_or(&crate::game::NO_TABLES))
        .ran
        .iter()
        .map(|r| (r.1, r.2))
        .collect()
}

/// The data of a test whose add-ins give one area-list script, `list_script`, for event 0x50.
pub(super) struct OneListScript;

impl crate::world::game::Data for OneListScript {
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

/// What one area's read makes, in `CCArea::ReadFromSave`'s order (0x006882C0): a waypoint and a trigger entering as
/// they are read (the trigger's SetLocation with its SPAWN), a placeable and a creature made to wait; the restored ones
/// marked spawned. Answers the area and its (waypoint, trigger, placeable, creature).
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

/// The objects of `areas` made and waiting for their models entering their areas (`CCArea::AddWaitingObjects`
/// 0x0067F420).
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

/// An object of `kind` made in no area with its events all switched on, restored from a save (`restored`) or made
/// fresh.
pub(super) fn unplaced(w: &mut World, kind: ObjectType, restored: bool) -> u32 {
    let id = object(w, crate::scripting::value::OBJECT_INVALID, kind, "p", Vec3::ZERO);
    w.script_state_mut(id).expect("the object").disabled_events.clear();
    if restored {
        w.mark_spawned(id);
    }
    id
}
