use super::events_of;
use crate::save::savegame;
use crate::save::test_support::{PARTY_AREA, add_area, area_in, captured, through_das};
use paragon_core::math::Vec3;
use paragon_core::scripting::events::{EventData, Queued};
use paragon_core::world::World;
use paragon_core::world::state::ai_master::{LOCATION_EVENT, SCRIPT_EVENT};
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedEvent, SavedScriptEvent};

fn world_at(day: i32, ms: i32, played: f64, now: f64) -> World {
    let mut world = World::default();
    world.clock_mut().now = now;
    world.set_clocks(day, ms, played);
    world
}

/// A world with a hero in an area, its world timer set to (`day`, `ms`) at `now` 10 and then run to `now` 10 +
/// `run`.
fn timer_world(day: i32, ms: i32, run: f64) -> World {
    let mut world = world_at(day, ms, 0.0, 10.0);
    let area = add_area(&mut world);
    world.hero();
    crate::save::test_support::put_party(&mut world, area);
    world.clock_mut().now = 10.0 + run;
    world
}

/// The world timer a capture saves (`WorldTimer::Save` 0x00A35FD0's 16701 and 16702).
fn saved_timer(world: &World) -> (i32, i32) {
    captured(world).world_timer
}

/// `WorldTimer::Save` (0x00A35FD0) writes the day `WorldTime` reads at the save (16701): the day the timer has run
/// into, not the one it was set at.
#[test]
fn save_0x00a35fd0_writes_the_timers_day() {
    let day_ms = paragon_core::world::state::timer::DAY_MS as i32;
    assert_eq!(saved_timer(&timer_world(450_280, 1_000, 2.0)).0, 450_280);
    assert_eq!(saved_timer(&timer_world(450_280, day_ms - 1_000, 2.0)).0, 450_281);
    assert_eq!(saved_timer(&timer_world(7, 0, 3.0 * 7_200.0)).0, 10);
}

/// `WorldTimer::Save` (0x00A35FD0) writes the milliseconds into the day `WorldTime` reads at the save (16702),
/// below a day.
#[test]
fn save_0x00a35fd0_writes_the_timers_milliseconds_into_the_day() {
    let day_ms = paragon_core::world::state::timer::DAY_MS as i32;
    assert_eq!(saved_timer(&timer_world(450_280, 1_000, 2.5)).1, 3_500);
    assert_eq!(saved_timer(&timer_world(450_280, day_ms - 1_000, 2.0)).1, 1_000);
    assert_eq!(saved_timer(&timer_world(450_280, 0, 0.0)).1, 0);
}

/// `WorldTimer::Save` (0x00A35FD0) writes what `WorldTime` reads, so a held (frozen) timer saves the reading it was
/// frozen at, however long the world has been held.
#[test]
fn save_0x00a35fd0_writes_a_frozen_timers_kept_reading() {
    let mut world = timer_world(450_280, 1_000, 2.0);
    world.set_held(true);
    world.tick(world.clock().now + 50.0);
    assert_eq!(saved_timer(&world), (450_280, 3_000));
}

/// The pair `WorldTimer::Save` (0x00A35FD0) writes is what `WorldTimer::Load` (0x00A36010) sets: a world loaded
/// from it at any clock saves the same pair, and goes on from it.
#[test]
fn save_0x00a35fd0_writes_the_pair_a_load_goes_on_from() {
    let saved = saved_timer(&timer_world(450_280, 5_610_030, 2.0));
    assert_eq!(saved, (450_280, 5_612_030));
    let mut loaded = timer_world(saved.0, saved.1, 0.0);
    loaded.clock_mut().now = 900.0;
    loaded.set_clocks(saved.0, saved.1, 0.0);
    assert_eq!(saved_timer(&loaded), saved);
    loaded.clock_mut().now = 905.0;
    assert_eq!(saved_timer(&loaded), (450_280, 5_617_030));
}

/// Commands, tactics, queued events and the clocks go into a save of Paragon's own and come back: a world restored
/// from what another captured captures the same (save, load, save).
#[test]
fn commands_tactics_events_and_clocks_round_trip() {
    use paragon_core::game::commands::{CommandData, WAIT};
    let mut world = World::default();
    world.clock_mut().now = 40.0;
    world.set_clocks(450_280, 5_610_030, 4_241.0);
    world.clock_mut().now = 50.0;
    let hero = world.hero();
    let area = add_area(&mut world);
    crate::save::test_support::put_party(&mut world, area);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::new(1.0, 2.0, 0.0));
    for (o, seconds) in [(hero, 1.5), (hero, 2.0), (door, 0.5)] {
        world.add_command(
            o,
            CommandData {
                kind: WAIT,
                ints: vec![(seconds * 1000.0) as i32],
                ..CommandData::default()
            },
        );
    }
    let walking = CommandData {
        kind: paragon_core::game::commands::MOVE_TO_LOCATION,
        ints: vec![1],
        flags: vec![false, true],
        location: Some(paragon_core::game::commands::Location {
            area,
            position: Vec3::new(3.0, 4.0, 0.0),
            facing: 90.0,
            orientation: None,
        }),
        ..CommandData::default()
    };
    world.add_command(hero, walking);
    world.start_next(hero, &paragon_core::game::NoTables);
    // The hero joins the pool at a new game, which gives it its tactics (`EnsurePartyTactics` 0x006A9030).
    paragon_core::ai::tactics::party_tactics::PartyTactics::ensure(&mut world, hero);
    let tactics = crate::save::savecommand::tactics_of(&world, hero).expect("the hero has tactics");
    let tactics = paragon_formats::save::SavedTactics {
        enabled: false,
        preset_type: 2,
        preset_list: vec![4],
        entries: vec![paragon_formats::save::SavedTacticEntry {
            enabled: true,
            target: 1,
            condition: 2,
            command: 3,
            command_param: 4,
            target_object: 99,
            condition_object: 0,
            item_tag: "tag".into(),
            item_resref: "resref".into(),
        }],
        ..tactics
    };
    crate::save::savecommand::restore_tactics(&mut world, hero, &tactics);
    let mut event = EventData::new(1001);
    event.creator = hero;
    event.target = hero;
    event.data.set_ints(vec![5]);
    world.queue(Queued {
        at: world.world_ms() + 3_500,
        event,
        script: Some("gen00pt_test".into()),
    });
    let first = captured(&world);
    let first_hero = first.hero.as_ref().expect("first hero");
    assert_eq!(first.world_timer, (450_280, 5_620_030));
    assert_eq!(first.seconds_played, 4_251);
    // The move under way is saved under way with its list (`CCObject::SaveToStruct` 0x00697EE0 writes the action
    // queue whole), the queue behind it.
    assert_eq!(first_hero.commands.len(), 2, "the queue behind the move");
    assert!(first_hero.current_command.is_some());
    assert!(first_hero.current_subactions.as_ref().is_some_and(|l| !l.is_empty()));
    assert_eq!(first_hero.tactics.as_ref(), Some(&tactics));
    assert_eq!(first.events.len(), 1);
    assert_eq!((first.events[0].day, first.events[0].time), (450_280, 5_623_530));
    let placed = area_in(&first, PARTY_AREA);
    assert_eq!(placed.placeables[0].commands.len(), 1);

    // Through `.das`, then into a world with another clock: the same save again.
    let read = through_das(&first);
    let read_hero = read.hero.as_ref().expect("read hero");
    assert_eq!(read_hero.commands, first_hero.commands);
    let mut again = World::default();
    again.clock_mut().now = 900.0;
    again.set_clocks(read.world_timer.0, read.world_timer.1, f64::from(read.seconds_played));
    let hero2 = again.hero();
    let area2 = add_area(&mut again);
    crate::save::test_support::put_party(&mut again, area2);
    crate::save::savecommand::restore_commands(
        &mut again,
        hero2,
        read_hero.current_command.as_ref(),
        &read_hero.commands,
        read_hero.current_subactions.as_deref(),
    );
    crate::save::savecommand::restore_tactics(&mut again, hero2, read_hero.tactics.as_ref().unwrap());
    savegame::world_restore::restore_events(&mut again, &read);
    again.clock_mut().now = 905.0;
    let second = captured(&again);
    let second_hero = second.hero.as_ref().expect("second hero");
    assert_eq!(
        second.world_timer,
        (450_280, 5_625_030),
        "the clock goes on from the save's"
    );
    assert_eq!(second.seconds_played, 4_256);
    // The command under way came back under way; nothing else changed.
    let kinds = |c: &paragon_formats::save::SavedCreature| {
        c.current_command
            .iter()
            .chain(&c.commands)
            .map(|c| (c.kind, c.data.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(second_hero), kinds(first_hero));
    assert_eq!(second_hero.tactics, first_hero.tactics);
    assert_eq!(second.events.len(), 1);
    assert_eq!(second.events[0].script, first.events[0].script);
    // Due 3.5 s after the first capture; 5 s on in the second world it is overdue and not yet delivered, and keeps
    // its own due time: `AIMaster::WriteEventQueue` (0x0064A9D0) writes each node's day (+4) and milliseconds (+8)
    // as they stand (`CAIEvent::WriteBaseToSave` 0x0079BE40, fields 0x40F7 and 0x40F8 at 0x0079BE44 and
    // 0x0079BE61), and `AIMaster::Load` (0x0064AAD0) queues what it reads with that time unchanged.
    assert_eq!(
        (second.events[0].day, second.events[0].time),
        (first.events[0].day, first.events[0].time)
    );
}

/// An event queued to object 9 a second on, of handler type `kind`, plain (an engine event) where `plain` is given.
fn queue_event(world: &mut World, kind: i32, plain: Option<i32>) {
    let mut event = EventData::new(kind);
    event.creator = 7;
    event.target = 9;
    event.plain = plain;
    assert!(world.add_event_delta_time(9, 0, 1000, event, None));
}

fn saved_kinds(world: &World) -> Vec<(i32, String)> {
    events_of(world).into_iter().map(|e| (e.id, e.kind)).collect()
}

/// `CAIEvent::GetSaveStructType` (0x0079BDF0): type 10, the script event, takes the script template, ESCR
/// (0x0079BE09), whether queued by a script or as a plain event of that type.
#[test]
fn a_type_10_event_is_saved_as_escr() {
    let mut world = World::default();
    queue_event(&mut world, 81, None);
    queue_event(&mut world, SCRIPT_EVENT, Some(SCRIPT_EVENT));
    let escr = (SCRIPT_EVENT, "ESCR".to_owned());
    assert_eq!(saved_kinds(&world), [escr.clone(), escr]);
}

/// Every other type takes the base template, EBAS (0x0079BE0F): one in the jump table's range (11, a destroy) and
/// ones below and above it (3, 30: the JA at 0x0079BDF9).
#[test]
fn every_other_event_type_is_saved_as_ebas() {
    let mut world = World::default();
    for id in [11, 3, 30] {
        queue_event(&mut world, id, Some(id));
    }
    // The queue's order is not this function's: the ids are compared sorted.
    let mut got = saved_kinds(&world);
    got.sort();
    assert_eq!(
        got,
        [3, 11, 30].map(|id| (id, "EBAS".to_owned())),
        "all base, whatever the range"
    );
}

/// The location event (24) carries data yet takes EBAS: only type 10 is ESCR.
#[test]
fn the_location_event_is_saved_as_ebas_with_its_data() {
    let mut world = World::default();
    queue_event(&mut world, 1001, Some(LOCATION_EVENT));
    let written = events_of(&world);
    assert_eq!((written[0].id, written[0].kind.as_str()), (LOCATION_EVENT, "EBAS"));
    assert!(written[0].script.is_some(), "its data kept");
}

/// Fixture: how long after the world's time the door's destroy is due (milliseconds).
const DESTROY_AFTER_MS: i32 = 1_500;

/// A pending destroy (`DestroyObject`'s plain event 0xB) is in the save's event queue and comes back: on its
/// object, or, for an object placed only after the load (an area's, under its saved id), on that object once it is
/// added, and it stays in a save made before then.
#[test]
fn a_pending_destroy_survives_a_save() {
    let mut world = World::default();
    world.set_clocks(450_280, 5_610_030, 10.0);
    world.clock_mut().now = 50.0;
    let area = add_area(&mut world);
    crate::save::test_support::put_party(&mut world, area);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::new(1.0, 2.0, 0.0));
    paragon_core::world::destroy::queue(&mut world, door, DESTROY_AFTER_MS);
    let first = captured(&world);
    let destroy = first
        .events
        .iter()
        .find(|e| e.target == door)
        .expect("the door's destroy");
    assert_eq!(
        (destroy.id, destroy.script.is_none()),
        (paragon_core::world::destroy::DESTROY_EVENT, true)
    );

    // A world without the door yet, as a load is before its area's objects are placed.
    let mut again = world_at(first.world_timer.0, first.world_timer.1, 10.0, 900.0);
    let area = add_area(&mut again);
    crate::save::test_support::put_party(&mut again, area);
    savegame::world_restore::restore_events(&mut again, &first);
    let kept = captured(&again);
    assert!(
        kept.events
            .iter()
            .any(|e| e.target == door && e.id == paragon_core::world::destroy::DESTROY_EVENT)
    );
    let placed = again.add_as(
        Some(door),
        ObjectType::Placeable,
        "door",
        "door",
        area,
        Vec3::new(1.0, 2.0, 0.0),
    );
    assert_eq!(
        paragon_core::world::destroy::due_at(&again, placed),
        Some(again.world_ms() + i64::from(DESTROY_AFTER_MS)),
        "due as far on as it was"
    );
    again.clock_mut().now = 902.0;
    assert!(again.next_due().is_none(), "the destroy runs no script");
    assert!(again.get(door).is_none());
}

/// A world at a timer with nothing queued.
fn event_world() -> World {
    world_at(450_162, 2_000_000, 0.0, 50.0)
}

/// An event with data a save would hold: `kind` from `creator` to `to`, due in 2 s, one of each array.
fn data_event(w: &World, kind: i32, creator: u32, to: u32) -> Queued {
    let mut event = EventData::new(kind);
    event.creator = creator;
    event.target = to;
    event.data.set_ints(vec![3]);
    event.data.set_floats(vec![1.0, 2.0, 3.0]);
    event.data.set_objects(vec![42]);
    event.data.set_strings(vec!["s".into()]);
    Queued {
        at: w.world_ms() + 2_000,
        event,
        script: Some("gen00pt_test".into()),
    }
}

/// A script event (type 10) is written with its data (`CAIEvent::WriteToSave` 0x0079BF10: case 10 jumps to
/// `WriteToSaveWithData` 0x0079BED0): its script record carries the event's kind, creator, target, script and
/// arrays.
#[test]
fn write_to_save_0x0079bf10_a_script_event_is_written_with_its_data() {
    let mut w = event_world();
    let q = data_event(&w, 81, 7, 9);
    w.queue_restored(9, q);
    let written = events_of(&w);
    assert_eq!(written.len(), 1);
    let e = &written[0];
    assert_eq!((e.id, e.target), (SCRIPT_EVENT, 9));
    let s = e.script.as_ref().expect("written with its data");
    assert_eq!(
        (s.kind, s.creator, s.target, s.script.as_str()),
        (81, 7, 9, "gen00pt_test")
    );
    assert_eq!(s.data.arrays.ints, vec![3]);
    assert_eq!(s.data.arrays.floats, vec![1.0, 2.0, 3.0]);
    assert_eq!(s.data.arrays.objects, vec![42]);
    assert_eq!(s.data.arrays.strings, vec!["s".to_owned()]);
}

/// An engine event 24 (0x18) takes the same case as 10 (0x0079BF22 -> 0x0079BF2E): written with its data, its
/// floats and objects included.
#[test]
fn write_to_save_0x0079bf10_event_24_is_written_with_its_data() {
    let mut w = event_world();
    let q = data_event(&w, 1001, 7, 9);
    w.restore_location_event(9, q);
    let written = events_of(&w);
    assert_eq!(written.len(), 1);
    let s = written[0].script.as_ref().expect("written with its data");
    assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
    assert_eq!(s.data.arrays.floats, vec![1.0, 2.0, 3.0]);
    assert_eq!(s.data.arrays.objects, vec![42]);
}

/// Every other type takes the default case (0x0079BF19 / 0x0079BF29, `WriteBaseToSave` 0x0079BE40): its base fields
/// alone, no data record. The pending destroy (0xB) and the item's use (0x10) among them.
#[test]
fn write_to_save_0x0079bf10_any_other_type_is_written_without_data() {
    let mut w = event_world();
    let at = w.world_ms() + 2_000;
    assert!(w.restore_plain_event(paragon_core::world::destroy::DESTROY_EVENT, 7, 9, at));
    // 0x10: the item's use of its stack (`CCItem::EventHandler` 0x00753B10).
    assert!(w.restore_plain_event(0x10, 11, 12, at));
    let written = events_of(&w);
    assert_eq!(written.len(), 2);
    assert_eq!(
        (written[0].id, written[0].caller, written[0].target),
        (paragon_core::world::destroy::DESTROY_EVENT, 7, 9)
    );
    assert_eq!((written[1].id, written[1].caller, written[1].target), (0x10, 11, 12));
    assert!(written.iter().all(|e| e.script.is_none()), "base fields only");
}

/// Event 24 is written under its own id (the type at +0x14 is not changed before the write), not as a script
/// event's 10, beside a script event that keeps 10.
#[test]
fn write_to_save_0x0079bf10_event_24_keeps_its_own_id() {
    let mut w = event_world();
    let script = data_event(&w, 81, 7, 9);
    w.queue_restored(9, script);
    let location = data_event(&w, 1001, 7, 9);
    w.restore_location_event(9, location);
    let ids: Vec<i32> = events_of(&w).iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![SCRIPT_EVENT, LOCATION_EVENT]);
}

/// `AIMaster::WriteEventQueue` (0x0064A9D0) writes every queued plain event, whatever its type, in the list's
/// order: those of a loaded save that this world does not run are written again by the next save with their caller,
/// target and due moment, among a script event. One of a type `CAIEvent::ReadFromSave` (0x0079C0C0) has no case for
/// was deleted on load (0x0064ABBF), so the next save does not write it.
#[test]
fn plain_events_of_every_type_survive_a_save() {
    const TIMER: (i32, i32) = (450_280, 5_610_030);
    const NOW: f64 = 50.0;
    const LATER: f64 = 900.0;
    const SECOND_MS: i32 = 1000;
    const SCRIPT_KIND: i32 = 7;
    const SCRIPT_EVENT: i32 = 10;
    // The ids a save of the original keeps (6, 7, 12, 13, 27), the item's use (0x10), and one ReadFromSave has no
    // case for.
    const IDS: [i32; 4] = [6, 0x10, 27, 99];
    const UNUSED_ID: u32 = 70;
    let fixture = |now: f64| {
        let mut w = world_at(TIMER.0, TIMER.1, 10.0, now);
        let area = add_area(&mut w);
        crate::save::test_support::put_party(&mut w, area);
        w
    };
    let mut save = captured(&fixture(NOW));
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
    // The load puts the world timer to the save's first (`World::set_clocks`), then reads the queue
    // (`World::load`).
    again.set_clocks(save.world_timer.0, save.world_timer.1, 10.0);
    savegame::world_restore::restore_events(&mut again, &save);
    let kept = captured(&again);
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
    // Once due they are delivered and freed in queue order.
    again.clock_mut().now = LATER + f64::from(loaded.len() as i32 + 1);
    let mut script_events = 0;
    while let Some(due) = again.next_due_event() {
        if matches!(due, paragon_core::world::state::ai_master::Due::Script(..)) {
            script_events += 1;
        }
    }
    assert_eq!(script_events, 1);
    assert!(captured(&again).events.is_empty());
}

#[test]
fn delayed_event_resources_survive_das_round_trip() {
    use paragon_core::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_RESOURCE, SET_LOCAL_INT, SET_LOCAL_RESOURCE,
    };
    use paragon_core::scripting::events::{Scripts, dispatch};
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;
    use std::sync::Arc;

    struct Probe;
    impl Scripts for Probe {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            if name != "probe" {
                return None;
            }
            let mut ops = Vec::new();
            for (index, getter, setter, local) in [
                (0, GET_EVENT_INTEGER, SET_LOCAL_INT, "number"),
                (0, GET_EVENT_RESOURCE, SET_LOCAL_RESOURCE, "first"),
                (2, GET_EVENT_RESOURCE, SET_LOCAL_RESOURCE, "last"),
            ] {
                ops.extend([
                    Op::Const(Value::Int(index)),
                    Op::Action {
                        command: GET_CURRENT_EVENT,
                        args: 0,
                    },
                    Op::Action {
                        command: getter,
                        args: 2,
                    },
                    Op::Const(Value::String(local.into())),
                    Op::SelfObject,
                    Op::Action {
                        command: setter,
                        args: 3,
                    },
                ]);
            }
            ops.push(Op::Retn);
            Some(Arc::new(Script::assemble(name, ops)))
        }
    }

    let mut world = timer_world(1, 0, 0.0);
    let hero = world.hero();
    let mut event = EventData::new(1001);
    event.creator = hero;
    event.data.set_ints(vec![12345]);
    event.resources = vec!["probe.utc".into(), String::new(), "last.uti".into()];
    assert!(world.add_event_delta_time_by(hero, hero, 0, 60_000, event, Some("probe".into())));
    let read = through_das(&captured(&world));
    let mut loaded = timer_world(1, 0, 0.0);
    let locals = &mut loaded.script_state_mut(hero).unwrap().locals;
    locals.ints.declare("number".into(), 0);
    for name in ["first", "last"] {
        locals.resources.declare(name.into(), String::new());
    }
    savegame::world_restore::restore_events(&mut loaded, &read);
    loaded.clock_mut().now += 60.0;
    let handled = dispatch(&mut loaded, &mut Probe, &paragon_core::game::NO_TABLES);
    assert!(
        handled
            .ran
            .iter()
            .any(|(_, id, kind, result)| *id == hero && *kind == 1001 && result.is_ok()),
        "{:?}",
        handled.ran
    );
    let locals = &loaded.script_state(hero).unwrap().locals;
    assert_eq!(locals.ints.get("number"), Some(&12345));
    assert_eq!(locals.resources.get("first").map(String::as_str), Some("probe.utc"));
    assert_eq!(locals.resources.get("last").map(String::as_str), Some("last.uti"));
}

#[test]
fn resave_preserves_close_duplicate_event_deadlines() {
    let mut world = timer_world(1, 0, 0.0);
    let hero = world.hero();
    for ms in [60_000, 60_004] {
        assert!(world.add_event_delta_time_by(hero, hero, 0, ms, EventData::new(1001), Some("probe".into())));
    }
    let first = through_das(&captured(&world));
    let mut loaded = timer_world(1, 0, 0.0);
    savegame::world_restore::restore_events(&mut loaded, &first);
    let second = super::capture(
        &loaded,
        Some(&first),
        &Default::default(),
        &Default::default(),
        &|_, _| None,
    )
    .unwrap();
    let read = through_das(&second);
    assert_eq!(read.events.iter().map(|e| e.time).collect::<Vec<_>>(), [60_000, 60_004]);
    let mut again = timer_world(1, 0, 0.0);
    savegame::world_restore::restore_events(&mut again, &read);
    for ms in [60_000, 60_004] {
        again.set_clocks(1, ms, 0.0);
        assert_eq!(again.next_due().unwrap().event.kind, 1001);
        assert!(again.next_due().is_none());
    }
}
