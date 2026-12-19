// The area's EXIT and ENTER on the controlled creature's leaving and arriving, the party taken out of its area and the
// plot action's event, left here for the world's areas, the party and the plot actions; the queue's and the delivery's
// requirements are scripting/contract_tests.

use super::*;
use crate::game::commands::{CommandData, WAIT};
use crate::game::party::membership::{self, ACTIVE, AVAILABLE};
use crate::game::party::selection;
use crate::math::Vec3;
use crate::scripting::contract_tests::Book;
use crate::scripting::machine::Op;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::area_objects::{ENTER, EXIT, Entry};
use crate::world::state::object::ObjectType;

/// Fixture: an AI level the update would not leave on a creature of the area (the controlled creature's level).
const STALE_LEVEL: i32 = 4;

/// The scripts of these tests: `rec`, which runs and does nothing.
fn rec() -> Book {
    Book::default().with("rec", vec![Op::Retn])
}

/// A world with an area and the hero in it: the world, the area, the hero.
fn hero_in_area() -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let hero = world.hero();
    world.put_in_area(hero, area);
    (world, area, hero)
}

/// An area holding the controlled creature (the hero) and another creature whose AI level is stale, so that
/// `SetCurrent` (0x006880E0), which asks each of the area's objects its level, is seen. Answers the world, the
/// area, the hero, the other creature and the level the update gives it.
fn area_with_a_stale_level() -> (World, u32, u32, u32, i32) {
    let (mut world, area, hero) = hero_in_area();
    let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    crate::ai::ai_level::update_ai_level(&mut world, other);
    let fresh = crate::ai::ai_level::ai_level(&world, other);
    assert_ne!(fresh, STALE_LEVEL);
    world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
    (world, area, hero, other, fresh)
}

/// An order under way of `kind`, not static.
fn order(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// `CCArea::RemoveObject` (0x0068B050): the controlled creature's removal also makes the area not current
/// (`SetCurrent(false)`, CALL 0x006880E0), which asks each of its objects its AI level again: a stale level of one
/// is put right.
#[test]
fn the_controlled_creature_leaving_asks_the_areas_objects_their_ai_level() {
    let (mut world, area, hero, other, fresh) = area_with_a_stale_level();
    assert!(world.area_hears_exit(hero, area));
    assert_eq!(crate::ai::ai_level::ai_level(&world, other), fresh);
    // EXIT switched off on the area: none is queued, but the area is still made not current (both ways reach
    // 0x006880E0).
    world.script_state_mut(area).unwrap().disabled_events.insert(EXIT);
    world.activity_mut(other).unwrap().ai_level.level = STALE_LEVEL;
    assert!(!world.area_hears_exit(hero, area));
    assert_eq!(crate::ai::ai_level::ai_level(&world, other), fresh);
}

/// RemoveObject: another object's removal, a creature not controlled or a placeable, queues no EXIT and leaves the
/// area current, its objects not asked their AI level (the id compared at 0x0068B115, JNZ to the return
/// 0x0068B195).
#[test]
fn another_object_leaving_tells_the_area_nothing() {
    let (mut world, area, _, other, _) = area_with_a_stale_level();
    let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert!(!world.area_hears_exit(other, area));
    assert!(!world.area_hears_exit(placeable, area));
    assert!(!world.has_queued(EXIT));
    assert_eq!(
        crate::ai::ai_level::ai_level(&world, other),
        STALE_LEVEL,
        "SetCurrent(false) not reached"
    );
}

/// RemoveObject: the controlled creature dead (slot 0x1D0 answering nonzero, JNZ at 0x0068B0DC) queues no EXIT and
/// the area is not made not current: its objects keep their AI level.
#[test]
fn a_dead_controlled_creature_leaving_tells_the_area_nothing() {
    let (mut world, area, hero, other, _) = area_with_a_stale_level();
    world.set_dead_for_test(hero, true);
    assert!(!world.area_hears_exit(hero, area));
    assert!(!world.has_queued(EXIT));
    assert_eq!(
        crate::ai::ai_level::ai_level(&world, other),
        STALE_LEVEL,
        "SetCurrent(false) not reached"
    );
}

/// `CCArea::RemoveObject` 0x0068B050: the controlled creature leaving sends EXIT to the area, unless it is dead
/// (0x0068B0DC jumps over it when `IsDead` answers nonzero).
#[test]
fn remove_object_0x0068b050_sends_no_exit_for_a_dead_controlled_creature() {
    let (mut w, area) = crate::test_support::world();
    w.script_state_mut(area).unwrap().script = "rec".into();
    let hero = w.hero();
    let mut scripts = rec();
    let alive = controlled_exits_area(&mut w, &mut scripts, &crate::game::NO_TABLES);
    assert_eq!(
        alive.ran.len(),
        1,
        "a living controlled creature's leaving runs the area's EXIT"
    );
    crate::test_support::set_health(&mut w, hero, 0.0);
    let dead = controlled_exits_area(&mut w, &mut scripts, &crate::game::NO_TABLES);
    assert!(dead.ran.is_empty(), "a dead one sends none");
}

/// RemoveObject takes the object off the area's lists before any test (`RemoveFromObjectLists` at 0x0068B07B): the
/// script's SetLocation of any creature into another area leaves it in the area it left no longer, EXIT or not.
///
/// AddObject puts any object in the area's lists, before any test (AddToObjectLists at 0x0068C00E): a creature not
/// controlled moved by SetLocation is listed in the area it is added to.
#[test]
fn any_object_moving_leaves_the_one_area_for_the_other() {
    let (mut world, a, _) = hero_in_area();
    let b = world.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO);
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
    assert!(!world.has_queued(EXIT));
    assert!(!world.has_queued(ENTER));
}

/// The controlled creature leaving its area (0x0068B050) is the one removal that tells the area: EXIT (9) run on
/// the area's script now, and not at all where the area has switched the type off.
#[test]
fn the_controlled_creature_leaving_its_area_exits_the_area() {
    let (mut world, area, hero) = hero_in_area();
    world.script_state_mut(area).unwrap().script = "rec".into();
    assert_eq!(selection::controlled(world.party_state()), hero);
    let done = controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert_eq!(
        done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(),
        [(area, EXIT)],
        "the area's script is run with EXIT"
    );
    assert_eq!(world.queue_len(), 0);
    world.script_state_mut(area).unwrap().disabled_events.insert(EXIT);
    assert!(
        controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES)
            .ran
            .is_empty()
    );
    // A hero in no area, as a new game's before its first transition, tells none.
    world.put_in_area(hero, OBJECT_INVALID);
    assert!(
        controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES)
            .ran
            .is_empty()
    );
}

/// UpdateAreaListSwap calls AIMaster::Update(0) at 0x006C8B06 before the old area is saved and unloaded,
/// even when removing the idle party queued nothing.
#[test]
fn list_swap_drains_due_events_even_when_exit_is_disabled() {
    let (mut world, area, _) = hero_in_area();
    world.script_state_mut(area).unwrap().script = "rec".into();
    world.set_event_enabled(area, EXIT, false);
    world.set_clocks(0, 0, 0.0);
    world.add_event_delta_time(area, 0, 100, EventData::new(50001), None);
    world.add_event_delta_time(area, 0, 200, EventData::new(50002), None);
    world.set_clocks(0, 100, 0.1);

    let done = controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert_eq!(done.ran.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>(), [(area, 50001)]);
    assert_eq!(world.queue_len(), 1);
    assert!(world.has_queued(50002));
}

/// `CCArea::AddObject` (0x0068BF90): the controlled creature added with the flag 1 and ENTER enabled queues ENTER
/// due now, from the creature to the area (0x0068C0A4, 0x0068C0AB, the call at 0x0068C0C5), and the area is made
/// current after it (SetCurrent(true) at 0x0068C0CE): its objects are asked their AI level. The event's own creator
/// is the creature; its own target is left unset (the area is the queue entry's, and an area's delivery fills no
/// target: only `CCObject::DeliverEventScript` does, for a `CCObject`).
#[test]
fn the_controlled_creature_entering_queues_enter_and_makes_the_area_current() {
    let (mut world, area, hero, other, fresh) = area_with_a_stale_level();
    assert!(world.add_object(hero, area, Entry::Arrival));
    let queued = world.take_due_for_test();
    let enter = queued.iter().find(|(_, e)| e.kind == ENTER).expect("ENTER queued");
    assert_eq!((enter.0, enter.1.creator, enter.1.target), (area, hero, OBJECT_INVALID));
    assert_eq!(
        crate::ai::ai_level::ai_level(&world, other),
        fresh,
        "SetCurrent(true) reached"
    );
}

/// AddObject (0x0068C061, 0x0068C06F) skips ENTER on re-add or when disabled. Both reach SetCurrent (0x0068C0CA).
#[test]
fn making_an_area_current_without_queuing_enter() {
    for (entry, enabled) in [(Entry::Arrival, false), (Entry::ReAdd, true)] {
        let (mut world, area, hero, other, fresh) = area_with_a_stale_level();
        world.set_event_enabled(area, ENTER, enabled);
        assert!(!world.add_object(hero, area, entry));
        assert!(!world.has_queued(ENTER));
        assert_eq!(
            crate::ai::ai_level::ai_level(&world, other),
            fresh,
            "SetCurrent(true) reached"
        );
    }
}

/// AddObject: another object's add, a creature not controlled or a placeable (slot 0x10 at 0x0068C020, the id at
/// 0x0068C05A, both to 0x0068C0D3), queues no ENTER and leaves the area's objects' levels alone.
#[test]
fn another_object_entering_tells_the_area_nothing() {
    let (mut world, area, _, other, fresh) = area_with_a_stale_level();
    let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert!(!world.add_object(other, area, Entry::Arrival));
    assert!(!world.add_object(placeable, area, Entry::Arrival));
    assert!(!world.has_queued(ENTER));
    assert_ne!(
        crate::ai::ai_level::ai_level(&world, other),
        fresh,
        "SetCurrent(true) not reached"
    );
}

/// SetLocation with mode 1 (`SET_LOCATION_MODE_READD`) reaches AddObject with the flag 0 (`param_3 != 1`): the
/// controlled creature, in no area before (so no RemoveObject and its SetCurrent(false) run first), is added with
/// no ENTER and the area made current, its objects asked their level.
#[test]
fn a_readd_makes_the_area_current_without_enter() {
    let (mut world, area, hero, other, fresh) = area_with_a_stale_level();
    world.put_in_area(hero, OBJECT_INVALID);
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

/// `CCArea::IsEventTypeEnabled` (0x006800F0): a type not in the area's disabled set counts 0 and answers enabled
/// (SETZ at 0x00680139), so AddObject queues ENTER to the area from the controlled creature, the event naming the
/// creature as its creator and no target.
#[test]
fn an_areas_event_type_never_switched_off_is_enabled() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let hero = world.hero();
    assert!(world.add_object(hero, area, Entry::Arrival));
    let queued = world.take_due_for_test();
    assert_eq!(
        queued
            .iter()
            .map(|(to, e)| (*to, e.kind, e.creator, e.target))
            .collect::<Vec<_>>(),
        [(area, ENTER, hero, OBJECT_INVALID)]
    );
}

/// IsEventTypeEnabled looks up the one type asked (equal_range on it, 0x00680103): EXIT disabled leaves ENTER
/// enabled, and ENTER disabled leaves EXIT enabled.
#[test]
fn an_areas_event_switch_is_for_its_own_type_alone() {
    let (mut world, area, hero) = hero_in_area();
    world.set_event_enabled(area, EXIT, false);
    assert!(world.add_object(hero, area, Entry::Arrival));
    assert!(world.has_queued(ENTER));
    world.take_due_for_test();
    world.set_event_enabled(area, EXIT, true);
    world.set_event_enabled(area, ENTER, false);
    assert!(world.area_hears_exit(hero, area));
    assert!(world.has_queued(EXIT));
}

/// #299: a party creature taken out of its area has its commands cleared hard (0x006B6E60's ClearAllCommands(1,
/// 0)): the use of a transition under way ends, the queue goes, a static command stays.
#[test]
fn the_party_leaving_an_area_drops_its_orders() {
    let (mut world, _, hero) = hero_in_area();
    let orders = world.orders_mut(hero).unwrap();
    orders.current = Some(order(crate::game::commands::USE_OBJECT));
    orders.commands.push_back(order(WAIT));
    orders.commands.push_back(CommandData {
        is_static: true,
        ..order(WAIT)
    });
    controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    let o = world.orders(hero).unwrap();
    assert!(o.current.is_none(), "the use under way ended");
    assert_eq!(o.commands.len(), 1);
    assert!(o.commands[0].is_static, "a static command stays");
}

/// A creature in `area` with one order under way (a WAIT, not static), for the RemovePartyFromArea tests.
fn ordered(world: &mut World, tag: &str, area: u32) -> u32 {
    let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
    world.orders_mut(o).unwrap().current = Some(order(WAIT));
    o
}

/// `GameModeLoading::RemovePartyFromArea` (0x006C8720): with no party (`GetParty` 0x005D57C0 answering 0, the JZ at
/// 0x006C8752) no creature is taken out of its area: the hero's and a pool member's orders stay.
#[test]
fn taking_the_party_out_does_nothing_with_no_party() {
    let (mut world, area, hero) = hero_in_area();
    let f = ordered(&mut world, "f", area);
    membership::set_follower_state(&mut world, f, ACTIVE);
    world.orders_mut(hero).unwrap().current = Some(order(WAIT));
    let party = world.party();
    world.destroy(party);
    assert_eq!(membership::get_party(&world), None);
    controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert!(world.orders(hero).unwrap().current.is_some());
    assert!(world.orders(f).unwrap().current.is_some());
}

/// RemovePartyFromArea walks the party pool (party+0x244), not the active party: a follower AVAILABLE in the pool
/// but not in the party is taken out of its area (slot 0xFC at 0x006C87CD) as an active one is, its orders cleared
/// hard.
#[test]
fn taking_the_party_out_takes_every_pool_member_out_of_its_area() {
    let (mut world, area, hero) = hero_in_area();
    let active = ordered(&mut world, "active", area);
    let parked = ordered(&mut world, "parked", area);
    membership::set_follower_state(&mut world, active, ACTIVE);
    membership::set_follower_state(&mut world, parked, AVAILABLE);
    assert!(membership::pool(&world).contains(&parked));
    assert!(
        !membership::members(&world).contains(&parked),
        "in the pool, not the party"
    );
    world.orders_mut(hero).unwrap().current = Some(order(WAIT));
    controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert!(world.orders(hero).unwrap().current.is_none(), "the hero is in the pool");
    assert!(world.orders(active).unwrap().current.is_none());
    assert!(
        world.orders(parked).unwrap().current.is_none(),
        "a pool member out of the party too"
    );
}

/// Only the pool's ids are looked up (`GetCreatureById` at 0x006C87BA on each entry of party+0x244): a creature of
/// the same area that is not in the pool is not walked, and keeps its area and its order.
#[test]
fn taking_the_party_out_leaves_a_creature_not_in_the_pool() {
    let (mut world, area, _) = hero_in_area();
    let stranger = ordered(&mut world, "stranger", area);
    assert!(!membership::pool(&world).contains(&stranger));
    controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert!(world.orders(stranger).unwrap().current.is_some());
    assert_eq!(world.place(stranger).unwrap().area, area);
}

/// A pool creature in no area goes through slot 0xFC too, but `CCCreature::RemoveFromArea` clears commands only
/// where it has an area (slot 0xA0, 0x006B6EA6): its order stays.
#[test]
fn taking_the_party_out_leaves_the_orders_of_a_member_in_no_area() {
    let (mut world, _, _) = hero_in_area();
    let away = ordered(&mut world, "away", OBJECT_INVALID);
    membership::set_follower_state(&mut world, away, AVAILABLE);
    assert!(membership::pool(&world).contains(&away));
    controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert!(world.orders(away).unwrap().current.is_some());
}

/// A non-party follower (party+0x260) is never in the pool (`AddNonPartyFollower` 0x006342E0 refuses a pool
/// member), so RemovePartyFromArea does not walk it: it stays in its area with its orders.
#[test]
fn taking_the_party_out_leaves_a_follower_its_orders() {
    let (mut world, area, _) = hero_in_area();
    let dog = ordered(&mut world, "dog", area);
    assert!(membership::add_non_party_follower(
        &mut crate::scripting::delivery::functions(&mut world).game,
        dog
    ));
    assert!(!membership::pool(&world).contains(&dog));
    controlled_exits_area(&mut world, &mut rec(), &crate::game::NO_TABLES);
    assert!(world.orders(dog).unwrap().current.is_some());
    assert_eq!(world.place(dog).unwrap().area, area);
}

/// The EXIT's creator is the controlled creature (`[[app+0xD0]+0x5C]`, 0x0069D2E0 at 0x0068B0F7), not the hero:
/// with a follower controlled the hero's leaving tells the area nothing, the follower's does. Nobody controlled, no
/// EXIT. The event's own target is left unset (`CCArea::RemoveObject` writes its type and creator alone).
#[test]
fn the_exit_is_the_controlled_creatures_not_the_heros() {
    let (mut world, area, hero) = hero_in_area();
    let follower = world.add(ObjectType::Creature, "f", "f", 0, Vec3::ZERO);
    world.put_in_area(follower, area);
    selection::set_selection(&mut world, follower, false);
    assert!(!world.remove_object(hero), "the hero's leaving tells the area nothing");
    assert!(world.remove_object(follower));
    let queued = world.next_due().expect("an EXIT");
    assert_eq!(
        (queued.event.kind, queued.event.creator, queued.event.target),
        (EXIT, follower, OBJECT_INVALID)
    );
    world.put_in_area(follower, area);
    world.party_state_mut().selection.put(&[]);
    assert!(!world.remove_object(follower));
    assert_eq!(world.queue_len(), 0);
}

/// `ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480: the event (type 0x44) is made by the controlled
/// creature (the attribute at creature+4, 0x006FC535), carries the action's id as int 0 and leaves its target
/// (+0x28) invalid.
#[test]
fn use_plot_action_message_0x006fc480_is_made_by_the_controlled_creature_with_no_target() {
    let (w, _) = crate::test_support::world();
    let hero = w.hero();
    let e = crate::scripting::event_types::plot_action::use_action(hero, 9);
    assert_eq!(e.kind, 0x44);
    assert_eq!(e.creator, hero, "0x006FC535");
    assert_eq!(e.target, OBJECT_INVALID);
    assert_eq!(e.data.ints(), [9]);
}

/// `CCObject::DeliverEventScript` (`0x006985F0`): `target.current_event` remains set across both the target's
/// own script and the listener notification loop (even when the target's script is missing), restoring the prior
/// event only after all listeners finish.
#[test]
fn deliver_keeps_current_event_alive_during_listener_notification() {
    use crate::scripting::commands::names::{
        DEPRECATED_EXECUTE_SCRIPT, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::contract_tests::{action, i, s};

    for (case, has_target_script) in [("target script runs", true), ("target script missing", false)] {
        let (mut w, area, _) = hero_in_area();
        let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
        let listener = w.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        w.script_state_mut(target).unwrap().script = "target_script".into();
        w.script_state_mut(listener).unwrap().script = "listener_script".into();
        w.script_state_mut(target)
            .unwrap()
            .replace_current_event(EventData::new(999));
        w.listen(target, listener, 1001);

        // Listener runs `inspect` on the event's creator (`target`).
        let listener_ops = vec![
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_CREATOR, 1),
            s("inspect"),
            action(DEPRECATED_EXECUTE_SCRIPT, 2),
            Op::Retn,
        ];
        // `inspect` prints `GetEventType(GetCurrentEvent())` on `target`.
        let inspect_ops = vec![
            i(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ];
        let mut book = Book::default()
            .with("listener_script", listener_ops)
            .with("inspect", inspect_ops);
        if has_target_script {
            book = book.with("target_script", vec![Op::Retn]);
        }

        let mut done = Dispatched::default();
        deliver(
            &mut w,
            &mut book,
            &crate::game::NO_TABLES,
            &mut done,
            target,
            Queued {
                at: 0,
                event: EventData::new(1001),
                script: None,
            },
        );
        assert!(
            done.log.iter().any(|line| line == "1001"),
            "{case}: listener must observe target's current_event 1001, log={:?}",
            done.log
        );
        assert_eq!(
            w.script_state(target)
                .and_then(|o| o.current_event_ref())
                .map(|e| e.kind),
            Some(999),
            "{case}: prior current_event restored after listeners"
        );
    }
}

/// `CCModule::EventHandler` (`0x005FF850`) and `CCArea::HandleEvent` (`0x0067F180`) do not special-case
/// `NAMED_SCRIPT_EVENT` (`0x1D`): they run their own module/area scripts, whereas `CCObject::EventHandler`
/// (`0x00698A50`) dispatches `0x1D` to string 0.
#[test]
fn named_script_event_runs_own_script_on_module_and_area_and_string_zero_on_object() {
    use crate::world::state::ai_master::NAMED_SCRIPT_EVENT;

    let (mut w, area, hero) = hero_in_area();
    let module = w.module();
    w.script_state_mut(module).unwrap().script = "mod_own".into();
    w.script_state_mut(area).unwrap().script = "area_own".into();
    w.script_state_mut(hero).unwrap().script = "hero_own".into();

    let mut book = Book::default()
        .with("mod_own", vec![Op::Retn])
        .with("area_own", vec![Op::Retn])
        .with("hero_own", vec![Op::Retn])
        .with("override_named", vec![Op::Retn]);

    for (target, expected_script) in [(module, "mod_own"), (area, "area_own"), (hero, "override_named")] {
        let mut e = EventData::new(1066);
        e.data.set_strings(vec!["override_named".to_owned()]);
        e.plain = Some(NAMED_SCRIPT_EVENT);
        let mut done = Dispatched::default();
        deliver(
            &mut w,
            &mut book,
            &crate::game::NO_TABLES,
            &mut done,
            target,
            Queued {
                at: 0,
                event: e,
                script: None,
            },
        );
        let ran: Vec<&str> = done.ran.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(ran, [expected_script], "target {target}");
    }
}
