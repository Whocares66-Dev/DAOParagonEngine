use super::store;
use crate::game::commands::script_commands::location_value;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_CURRENT_COMMAND, COMMAND_DEATH_BLOW, COMMAND_MOVE_TO_LOCATION, COMMAND_WAIT,
    DISPLAY_PORTRAIT_MESSAGE, EFFECT_AREA_OF_EFFECT, GET_ATTACK_TARGET, GET_COMMAND_OBJECT, GET_ITEMS_IN_INVENTORY,
    GET_NEAREST_OBJECT_TO_LOCATION, GET_OBJECT_ACTIVE, LOCATION as LOCATION_COMMAND, READ_INI_ENTRY,
    SAVE_GAME_POST_CAMPAIGN, SET_COMBAT_STATE, SET_COMMAND_OBJECT, SET_DEATH_HINT, SET_LOAD_HINT, SET_OBJECT_ACTIVE,
    VECTOR,
};
use crate::scripting::contract_tests::{Book, Given, action, calling, run, run_given, st};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::test_support::{TableRows, call, creature};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// FindOrCreateVariable (0x00703BF0): a record FindVariable (0x00702D50) finds is the one written (`JNZ` at
/// 0x00703C06 skips the create), whether or not the table may create.
#[test]
fn find_or_create_variable_0x00703bf0_writes_a_found_record() {
    let mut l = crate::world::state::script_variables::Locals::default();
    l.ints.declare("N".into(), 1);
    store(&mut l.ints, "N".into(), 7);
    assert_eq!(l.ints.get("N"), Some(&7));
    assert_eq!(l.ints.len(), 1);
}

/// FindOrCreateVariable (0x00703BF0) with create 0 (the setters' `PUSH 0x0`, e.g. 0x0066E520): a name the table
/// lacks is not made (`JZ` at 0x00703C0C), and the value is dropped.
#[test]
fn find_or_create_variable_0x00703bf0_makes_nothing_with_create_0() {
    let mut l = crate::world::state::script_variables::Locals::default();
    store(&mut l.ints, "MISSING".into(), 7);
    store(
        &mut l.commands,
        "MISSING".into(),
        crate::game::commands::CommandData::default(),
    );
    assert!(!l.ints.contains_key("MISSING"));
    assert!(l.commands.is_empty());
}

/// FindOrCreateVariable (0x00703BF0) with create set, as the readers of a template's, an area's, a campaign's or a
/// save's table call the setters (`Vars::set_local`): a name the table lacks is made (CreateVariable 0x00703A00 at
/// 0x00703C12) and holds the value.
#[test]
fn find_or_create_variable_0x00703bf0_makes_a_missing_name_with_create() {
    let mut l = crate::world::state::script_variables::Locals::default();
    l.floats.set_local("NEW".into(), 2.5, true);
    assert_eq!(l.floats.get("NEW"), Some(&2.5));
}

/// FindOrCreateVariable (0x00703BF0) looks in the table of its type alone (FindVariable 0x00702D50 indexes
/// this + type * 0x10 at 0x00702D5C): a name declared only as an int is missing for a float, so with create 0 the
/// float set writes nothing and the int is untouched.
#[test]
fn find_or_create_variable_0x00703bf0_finds_by_type_alone() {
    let mut l = crate::world::state::script_variables::Locals::default();
    l.ints.declare("N".into(), 3);
    store(&mut l.floats, "N".into(), 1.5);
    assert!(!l.floats.contains_key("N"));
    assert_eq!(l.ints.get("N"), Some(&3));
}

/// GetAttackTarget (0x00655000): the combat data's +4, written when an attack command begins and put back to none
/// on leaving combat (SetCombatState to 0); it outlasts the attack's end.
#[test]
fn get_attack_target_follows_the_attack_command() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hurlock = world.add(ObjectType::Creature, "h", "", area, Vec3::ZERO);
    let archer = world.add(ObjectType::Creature, "a", "", area, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(
        call(&mut world, area, GET_ATTACK_TARGET, &[O(hurlock)]),
        [O(OBJECT_INVALID)]
    );
    let attack = |target| crate::game::commands::CommandData {
        kind: crate::game::commands::ATTACK,
        objects: vec![target],
        ..Default::default()
    };
    // A target that is not there is not kept.
    world.add_command(hurlock, attack(OBJECT_INVALID));
    world.start_next(hurlock, &crate::game::NoTables);
    assert_eq!(
        call(&mut world, area, GET_ATTACK_TARGET, &[O(hurlock)]),
        [O(OBJECT_INVALID)]
    );
    world.complete(&crate::game::NoTables, hurlock, 1);
    world.advance_step(&crate::game::NoTables);
    world.add_command(hurlock, attack(archer));
    world.start_next(hurlock, &crate::game::NoTables);
    assert_eq!(call(&mut world, area, GET_ATTACK_TARGET, &[O(hurlock)]), [O(archer)]);
    // The attack's end leaves it.
    world.complete(&crate::game::NoTables, hurlock, 1);
    world.advance_step(&crate::game::NoTables);
    assert_eq!(call(&mut world, area, GET_ATTACK_TARGET, &[O(hurlock)]), [O(archer)]);
    // Leaving combat clears it (SetCombatState returns at once for a state held, so it was in combat).
    call(&mut world, area, SET_COMBAT_STATE, &[O(hurlock), I(1)]);
    call(&mut world, area, SET_COMBAT_STATE, &[O(hurlock), I(0)]);
    assert_eq!(
        call(&mut world, area, GET_ATTACK_TARGET, &[O(hurlock)]),
        [O(OBJECT_INVALID)]
    );
}

/// GetAttackTarget (0x00655000): a creature's combat target (`[[creature+0xC60]+4]`, 0x00655063), none when it has
/// none.
#[test]
fn get_attack_target_0x00655000_answers_a_creatures_target() {
    let mut world = World::default();
    let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
    let foe = world.add(ObjectType::Creature, "f", "", a, Vec3::ZERO);
    assert_eq!(call(&mut world, a, GET_ATTACK_TARGET, &[O(c)]), [O(OBJECT_INVALID)]);
    world.creature_data_mut(c).combat.set_attack_target(Some(foe));
    assert_eq!(call(&mut world, a, GET_ATTACK_TARGET, &[O(c)]), [O(foe)]);
    // The target is read as it is kept: the area's id is not asked of it (0x0065506D).
    assert_eq!(call(&mut world, foe, GET_ATTACK_TARGET, &[O(c)]), [O(foe)]);
}

/// GetAttackTarget (0x00655000): anything not a creature answers the -1 default, the slot +0x10 cast answering
/// null (0x00655059), whatever data the object carries; so does an id not found.
#[test]
fn get_attack_target_0x00655000_answers_none_for_a_non_creature() {
    let mut world = World::default();
    let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let chest = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
    let item = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
    for o in [chest, item, a, 0xDEAD, OBJECT_INVALID] {
        assert_eq!(
            call(&mut world, a, GET_ATTACK_TARGET, &[O(o)]),
            [O(OBJECT_INVALID)],
            "{o:x}"
        );
    }
}

/// The other writers of the attack target (DAOLib's note, read in the exe): the ability step (0x00744204), the
/// validation (0x007C3490), the ability's end (0x00746D32), and the party's attack order (0x00712C05).
#[test]
fn the_attack_target_has_its_other_writers() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let mage = world.add(ObjectType::Creature, "m", "", area, Vec3::ZERO);
    let foe = world.add(ObjectType::Creature, "f", "", area, Vec3::new(1.0, 0.0, 0.0));
    let ally = world.add(ObjectType::Creature, "y", "", area, Vec3::new(2.0, 0.0, 0.0));
    for c in [mage, foe, ally] {
        world.set_dead_for_test(c, false);
    }
    // The hero in the area: the mage's update runs (an AI level), where the validation and the party byte are made.
    let hero = world.hero();
    world.put_in_area(hero, area);
    crate::ai::ai_level::update_all_ai_levels(&mut world);
    let target = |w: &mut World| call(w, area, GET_ATTACK_TARGET, &[O(mage)]);
    let chosen = |w: &mut World, t: u32| {
        let t = Some(t).filter(|&t| w.get(t).is_some());
        w.creature_data_mut(mage).combat.ability_target_chosen(mage, t);
    };
    let ended = |w: &mut World| {
        let in_party = crate::game::creature_update::party_byte(w, mage);
        w.creature_data_mut(mage).combat.ability_ended(in_party);
    };
    // A cast on another object replaces the target; a self-cast or ground-target cast keeps the previous target.
    chosen(&mut world, foe);
    assert_eq!(target(&mut world), [O(foe)]);
    chosen(&mut world, mage);
    assert_eq!(target(&mut world), [O(foe)]);
    chosen(&mut world, ally);
    assert_eq!(target(&mut world), [O(ally)]);
    chosen(&mut world, OBJECT_INVALID);
    assert_eq!(target(&mut world), [O(ally)]);
    // A target gone or dead is cleared at the next update, not before.
    chosen(&mut world, foe);
    crate::game::combat::combat_data::clear_targets_if_gone(&mut world);
    assert_eq!(target(&mut world), [O(foe)]);
    world.set_dead_for_test(foe, true);
    crate::game::combat::combat_data::clear_targets_if_gone(&mut world);
    assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
    // The cast's end clears it for a party member out of combat, not in combat, not for a creature outside the
    // party.
    chosen(&mut world, ally);
    ended(&mut world);
    assert_eq!(target(&mut world), [O(ally)], "not in the party");
    crate::game::party::membership::set_follower_state(&mut world, mage, 1);
    // The party byte (+0xC95) the end reads is the update's: made at the mage's next update.
    crate::game::creature_update::raise_update_events(&mut world, 0.0);
    call(&mut world, area, SET_COMBAT_STATE, &[O(mage), I(1)]);
    ended(&mut world);
    assert_eq!(target(&mut world), [O(ally)], "in combat");
    call(&mut world, area, SET_COMBAT_STATE, &[O(mage), I(0)]);
    chosen(&mut world, ally);
    ended(&mut world);
    assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
    // The party's attack order's write is gui/explore_actions.rs's test.
}

/// A CommandMoveToLocation made by the script function, with bDeactivateAtEnd or not.
fn move_to(world: &mut World, deactivate: bool) -> crate::game::commands::CommandData {
    let at = location_value(crate::game::commands::Location::default());
    let made = call(
        world,
        OBJECT_INVALID,
        COMMAND_MOVE_TO_LOCATION,
        &[at, I(1), I(deactivate.into())],
    );
    let Some(Value::Engine(Engine { data, .. })) = made.last() else {
        panic!("no command made");
    };
    match data.as_deref() {
        Some(EngineData::Command(c)) => c.clone(),
        _ => panic!("no command kept"),
    }
}

/// GetObjectActive of an object.
fn active(world: &mut World, o: u32) -> bool {
    call(world, o, GET_OBJECT_ACTIVE, &[O(o)]) == [I(1)]
}

/// CommandMoveToLocation's bDeactivateAtEnd as lib-agent-2 read it (0x0066F080, 0x00745630,
/// 0x00746D60): the mover answers inactive from the move's start, and the move's end, by
/// arrival, failure or a clear, deactivates it and drops its queue; a move without the flag
/// leaves it be.
#[test]
fn a_move_that_deactivates_at_its_end() {
    use crate::game::commands::{CLEARED, FLAG_DEACTIVATE, FLAG_RUN, SUCCESSFUL};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let plain = move_to(&mut world, false);
    let leaving = move_to(&mut world, true);
    assert!(leaving.flag(FLAG_DEACTIVATE) && leaving.flag(FLAG_RUN) && !plain.flag(FLAG_DEACTIVATE));
    // Without the flag: nothing happens at its end.
    let walker = world.add(ObjectType::Creature, "walker", "", area, Vec3::ZERO);
    world.add_command(walker, plain.clone());
    world.start_next(walker, &crate::game::NoTables);
    assert!(active(&mut world, walker));
    world.complete(&crate::game::NoTables, walker, SUCCESSFUL);
    world.advance_step(&crate::game::NoTables);
    assert!(world.activity(walker).unwrap().active);
    // Arrival, a failure (-4, no path) and a clear each deactivate.
    for end in [SUCCESSFUL, -4, CLEARED] {
        let c = world.add(ObjectType::Creature, "gossip", "", area, Vec3::ZERO);
        world.add_command(c, leaving.clone());
        world.add_command(c, plain.clone());
        world.start_next(c, &crate::game::NoTables);
        // Inactive to the scripts while it walks, though still in the world.
        assert!(!active(&mut world, c), "{end}");
        assert!(world.activity(c).unwrap().active);
        if end == CLEARED {
            call(&mut world, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        } else {
            world.complete(&crate::game::NoTables, c, end);
            world.advance_step(&crate::game::NoTables);
        }
        let a = world.activity(c).unwrap();
        assert!(!a.active && !a.deactivating, "{end}");
        let orders = world.orders(c).unwrap();
        assert!(orders.commands.is_empty() && orders.current.is_none(), "{end}");
        assert_eq!(
            orders.previous.as_ref().map(|p| p.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
    }
}

/// A member of the active party is not deactivated by its move's end, only its mark cleared
/// (CCCreature's SetActive 0x006B5D90); a placeable's move completes at once with success, the
/// flag never read (0x00745630).
#[test]
fn a_move_that_deactivates_spares_the_party_and_other_objects() {
    use crate::game::commands::SUCCESSFUL;
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let leaving = move_to(&mut world, true);
    let member = world.add(ObjectType::Creature, "gen00fl_alistair", "", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut world, member, 1);
    world.add_command(member, leaving.clone());
    world.start_next(member, &crate::game::NoTables);
    assert!(!active(&mut world, member));
    world.complete(&crate::game::NoTables, member, SUCCESSFUL);
    world.advance_step(&crate::game::NoTables);
    assert!(active(&mut world, member));
    let chest = world.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    world.add_command(chest, leaving);
    assert!(world.start_next(chest, &crate::game::NoTables).is_none());
    world.advance_step(&crate::game::NoTables);
    let a = world.activity(chest).unwrap();
    assert!(a.active && !a.deactivating);
    assert_eq!(
        world.orders(chest).unwrap().previous.as_ref().map(|p| p.kind),
        Some(crate::game::commands::MOVE_TO_LOCATION)
    );
    let completions: Vec<Vec<i32>> = std::iter::from_fn(|| world.next_given())
        .filter(|q| q.event.kind == crate::game::commands::COMMAND_COMPLETE && q.event.target == chest)
        .map(|q| q.event.data.ints().to_vec())
        .collect();
    assert_eq!(
        completions,
        [vec![crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL, 0]]
    );
}

/// The commands a deactivated mover's COMPLETE handler gives it are dropped after it runs (the
/// exe runs the handler before the deactivation, whose clear drops them); those another script
/// gives it are kept.
#[test]
fn commands_from_the_complete_handler_of_a_deactivated_mover_are_dropped() {
    use crate::game::commands::SUCCESSFUL;
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let leaving = move_to(&mut world, true);
    let gossip = world.add(ObjectType::Creature, "gossip", "", area, Vec3::ZERO);
    world.script_state_mut(gossip).unwrap().script = "wait_more".into();
    // wait_more: AddCommand(OBJECT_SELF, CommandWait(1.0), FALSE, FALSE, 0).
    let mut wait_more = vec![Op::Const(I(0)), Op::Const(I(0)), Op::Const(I(0))];
    wait_more.extend(calling(COMMAND_WAIT, 1, &[F(1.0)]));
    wait_more.extend([Op::SelfObject, action(ADD_COMMAND, 5), Op::Retn]);
    crate::test_support::install_scripts(&mut world, Book::default().with("wait_more", wait_more), None);
    world.add_command(gossip, leaving);
    world.start_next(gossip, &crate::game::NoTables);
    world.complete(&crate::game::NoTables, gossip, SUCCESSFUL);
    crate::scripting::events::end_finished_commands(&mut world, &crate::game::NoTables);
    assert!(world.idle(gossip));
    // Once only: its next COMPLETE's handler keeps what it queues (made active again, as only an active object
    // steps: StepCommands' head tests its byte +0x2C5).
    world.activity_mut(gossip).unwrap().active = true;
    let plain = move_to(&mut world, false);
    world.add_command(gossip, plain);
    world.start_next(gossip, &crate::game::NoTables);
    world.complete(&crate::game::NoTables, gossip, SUCCESSFUL);
    crate::scripting::events::end_finished_commands(&mut world, &crate::game::NoTables);
    assert_eq!(world.orders(gossip).unwrap().commands.len(), 1);
}

/// The object ids of the one object array a command left.
fn ids(v: &[Value]) -> Vec<u32> {
    match v {
        [Value::Array(_, items)] => items
            .to_vec()
            .iter()
            .map(|i| match i {
                O(o) => *o,
                other => panic!("not an object: {other:?}"),
            })
            .collect(),
        other => panic!("not one array: {other:?}"),
    }
}

/// CommandDeathBlow 0x0066E860: a third argument is an object that replaces the target (0x0066E8DF).
#[test]
fn command_death_blow_0x0066e860_pops_the_optional_replacing_target() {
    let (mut w, area) = crate::test_support::world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    let hero = w.hero();
    let got = call(&mut w, hero, COMMAND_DEATH_BLOW, &[O(a), I(1), O(b)]);
    assert_eq!(got.len(), 1, "the command alone is left");
    let target = call(&mut w, hero, GET_COMMAND_OBJECT, &[got[0].clone(), I(0)]);
    assert_eq!(target, [O(b)]);
}

/// SetCommandObject 0x0066EFC0: a negative index clears the objects and returns the command (the call at
/// 0x0066F03D: `CDataArrays::SetObject` 0x00A5B950 takes the index as unsigned, so its `resize(index + 1)` is
/// `resize(0)`).
#[test]
fn set_command_object_0x0066efc0_negative_index_clears_and_returns_the_command() {
    let (mut w, area) = crate::test_support::world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let hero = w.hero();
    let cmd = call(&mut w, hero, COMMAND_DEATH_BLOW, &[O(a), I(0)]).remove(0);
    let back = call(&mut w, hero, SET_COMMAND_OBJECT, &[cmd, O(a), I(-1)]).remove(0);
    assert!(matches!(back, Value::Engine(_)), "the command is returned");
    assert_eq!(
        call(&mut w, hero, GET_COMMAND_OBJECT, &[back, I(0)]),
        [O(OBJECT_INVALID)]
    );
}

/// GetItemsInInventory 0x00672410: bIgnorePlotItems is popped for more than 4 arguments alone (0x006724F7).
#[test]
fn get_items_in_inventory_0x00672410_plot_flag_is_optional() {
    let (mut w, area) = crate::test_support::world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let got = call(&mut w, a, GET_ITEMS_IN_INVENTORY, &[O(a), I(0), I(0), st("")]);
    assert!(matches!(got.as_slice(), [Value::Array(_, _)]));
}

/// GetNearestObjectToLocation 0x00671510: a count of 0 is 1, and the ids are cut to the count (0x006716AB,
/// 0x00671845).
#[test]
fn get_nearest_object_to_location_0x00671510_count_is_at_least_one_and_cuts() {
    /// OBJECT_TYPE_CREATURE, the type mask asked for.
    const OBJECT_TYPE_CREATURE: i32 = 32;
    let (mut w, area) = crate::test_support::world();
    for x in [1.0, 2.0, 3.0] {
        creature(&mut w, area, 0, Vec3::new(x, 0.0, 0.0));
    }
    let hero = w.hero();
    for count in [0, 1] {
        // Vector, then Location(area, vector, 0.0), then the command, in one script: the handles live in its stack.
        let mut ops: Vec<Op> = [I(count), I(OBJECT_TYPE_CREATURE), F(0.0)].map(Op::Const).into();
        ops.extend(calling(VECTOR, 3, &[F(0.0), F(0.0), F(0.0)]));
        ops.extend([
            Op::Const(O(area)),
            action(LOCATION_COMMAND, 3),
            action(GET_NEAREST_OBJECT_TO_LOCATION, 3),
            Op::Retn,
        ]);
        let ran = run(&mut w, hero, ops);
        assert!(ran.ok(), "{:?}", ran.result);
        assert_eq!(ids(&ran.stack).len(), 1, "count {count}");
    }
}

/// `command` called over the hint rows SetDeathHint and SetLoadHint read: StrRef cells read by their column's hash
/// (0x00660E82, 0x00660FA2), 1000 + the row at rows 7 of 205, 2 of 272, and 3 and 5 of 206.
fn call_over_hints(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    let strref = crate::gui::script_commands::STRREF_HASH as i32;
    let hints = [(205, 7), (272, 2), (206, 3), (206, 5)]
        .into_iter()
        .fold(TableRows::default(), |t, (table, row)| {
            t.int_hashed(table, strref, row, 1000 + row)
        });
    let mut ops = calling(command, args.len() as u8, args);
    ops.push(Op::Retn);
    let given = Given {
        tables: Some(&hints),
        ..Given::default()
    };
    let ran = run_given(w, OBJECT_INVALID, ops, given);
    assert!(ran.ok(), "{:?}", ran.result);
    ran.stack
}

/// ScriptBackend::ForScript_SetLoadHint 0x00652730: the hint lives on in the Loading scene's attribute (+0xC0)
/// after the call; nothing but another SetLoadHint changes it, not the death hint's own command beside it.
#[test]
fn for_script_set_load_hint_0x00652730_keeps_the_hint_after_the_call() {
    let (mut w, _) = crate::test_support::world();
    call_over_hints(&mut w, SET_LOAD_HINT, &[I(5), I(206)]);
    call_over_hints(&mut w, SET_DEATH_HINT, &[I(7)]);
    assert_eq!(w.interface().load_hint, Some(1005));
    assert_eq!(w.interface().death_hint, Some(1007));
}

/// ScriptCommand::SAVEGAMEPOSTCAMPAIGN 0x00660BE0: pops nothing and sends the save proxy a SaveGameMessage of kind
/// 3, which the host takes once.
#[test]
fn save_game_post_campaign_0x00660be0_asks_the_host_for_the_kind_3_save_once() {
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    assert!(call(&mut w, hero, SAVE_GAME_POST_CAMPAIGN, &[]).is_empty());
    assert!(crate::gui::interface_queues::take_post_campaign_save(&mut w));
    assert!(!crate::gui::interface_queues::take_post_campaign_save(&mut w));
}

/// ScriptCommand::DISPLAYPORTRAITMESSAGE 0x00661F40: an InvokeCallbackMessage for the Portraits movie, its argument
/// "<object id> <colour> <text>" (0x00662050).
#[test]
fn display_portrait_message_0x00661f40_calls_the_portraits_movie() {
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    call(&mut w, hero, DISPLAY_PORTRAIT_MESSAGE, &[O(hero), st("Hello"), I(5)]);
    let calls = w.told::<crate::gui::views::Invoke>();
    let call = &calls[0];
    assert_eq!(
        (call.movie.as_str(), call.object.as_str(), call.method.as_str()),
        ("portraits", "SharedLibrary.Portrait", "DisplayPortraitMessage")
    );
    assert_eq!(call.argument, Some(format!("{hero} 5 Hello")));
}

/// ScriptCommand::SETACTIVE 0x006618B0: deactivating an active creature with an animation queues a PlayAnimation
/// command and marks the deactivation pending and the creature non-interactive (0x00661AA8); it is inactive only
/// when that command ends. A plain deactivation goes at once.
#[test]
fn set_active_0x006618b0_queues_the_animated_deactivation() {
    let (mut w, area) = crate::test_support::world();
    let hero = w.hero();
    let c = creature(&mut w, area, 1, Vec3::ZERO);
    w.activity_mut(c).unwrap().active = true;
    call(&mut w, hero, SET_OBJECT_ACTIVE, &[O(c), I(0), I(5), I(0)]);
    let a = w.activity(c).unwrap();
    assert!(a.deactivating && a.active);
    assert!(!w.standing(c).unwrap().interaction.interactive);
    assert_eq!(
        w.orders(c).unwrap().commands.front().map(|x| x.kind),
        Some(crate::game::commands::PLAY_ANIMATION)
    );
    assert!(!a.is_active());
    let d = creature(&mut w, area, 1, Vec3::ZERO);
    w.activity_mut(d).unwrap().active = true;
    call(&mut w, hero, SET_OBJECT_ACTIVE, &[O(d), I(0), I(0), I(0)]);
    assert!(!w.activity(d).unwrap().active);
}

/// ScriptCommand::EFFECTAREAOFEFFECT 0x00662610: the script's name is lower-cased before its ".ncs" is cut
/// (0x0066271C); the third argument is popped for more than two arguments alone (0x006626CC); the creator is the
/// caller where it is an object (0x006627B9).
#[test]
fn effect_area_of_effect_0x00662610_lowercases_the_script_and_takes_two_arguments() {
    let (mut w, _) = crate::test_support::world();
    let hero = w.hero();
    let stack = call(
        &mut w,
        hero,
        EFFECT_AREA_OF_EFFECT,
        &[I(3), Value::Resource("My_Script.NCS".into())],
    );
    let Some(Value::Engine(e)) = stack.first() else {
        panic!("{stack:?}")
    };
    let Some(EngineData::Effect(effect)) = e.data.as_deref() else {
        panic!("no effect")
    };
    assert_eq!(effect.script.strings(), ["my_script"]);
    assert_eq!(effect.creator, hero);
}

/// A host whose DragonAge.ini holds a few entries of every kind ReadIniEntry meets.
struct Ini;

impl Data for Ini {
    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        match (section, key) {
            ("GameOptions", "Locale") => Some("en".into()),
            ("GameOptions", "Edge254") => Some("x".repeat(254)),
            ("GameOptions", "Edge255") => Some("x".repeat(255)),
            ("GameOptions", "Edge253") => Some("x".repeat(253)),
            ("GameOptions", "Unset") => Some("(UNASSIGNED)".into()),
            ("OnlineOptions", _) => Some("secret".into()),
            _ => None,
        }
    }
}

/// `ReadIniEntry` (0x00674E90): the "OnlineOptions" heading answers "Access Denied" whatever the file holds
/// (0x00674FAB); a value of 0xFE or 0xFF units (0x004E1C66, 0x004E1C6E) or "(UNASSIGNED)" (0x004E1C8B) answers "";
/// any other entry, a missing one excepted (also ""), answers the file's value.
#[test]
fn read_ini_entry_0x00674e90_hides_online_options_and_blanks_unusable_values() {
    let cases = [
        (("OnlineOptions", "Anything"), "Access Denied".to_owned()),
        (("GameOptions", "Edge254"), String::new()),
        (("GameOptions", "Edge255"), String::new()),
        (("GameOptions", "Unset"), String::new()),
        (("GameOptions", "Edge253"), "x".repeat(253)),
        (("GameOptions", "Locale"), "en".to_owned()),
        (("GameOptions", "Missing"), String::new()),
    ];
    let mut ops: Vec<Op> = cases
        .iter()
        .flat_map(|((heading, label), _)| calling(READ_INI_ENTRY, 2, &[st(heading), st(label)]))
        .collect();
    ops.push(Op::Retn);
    let given = Given {
        tables: Some(&Ini),
        ..Given::default()
    };
    let ran = run_given(&mut World::default(), OBJECT_INVALID, ops, given);
    assert!(ran.ok(), "{:?}", ran.result);
    let want: Vec<Value> = cases.iter().map(|(_, answer)| st(answer)).collect();
    assert_eq!(ran.stack, want);
}
