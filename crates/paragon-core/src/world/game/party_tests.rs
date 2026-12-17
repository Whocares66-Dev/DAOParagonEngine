use super::script_test_support::script_run;
use crate::game::party::tests_support::run_with;
use crate::math::Vec3;
use crate::scripting::commands::names::GET_HERO;
use crate::scripting::commands::names::GET_PARTY;
use crate::scripting::commands::names::GET_PARTY_LEADER;
use crate::scripting::commands::names::GET_PARTY_LIST;
use crate::scripting::commands::names::GET_PARTY_POOL_LIST;
use crate::scripting::value::Value;
use crate::scripting::value::{OBJECT_INVALID, OBJECTS};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world with the hero and three followers set ACTIVE, UNAVAILABLE and SUSPENDED, in that order, and a creature
/// with no follower state.
fn world_with_pool() -> (World, [u32; 4]) {
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::SUSPENDED;
    use crate::game::party::membership::UNAVAILABLE;
    use crate::game::party::membership::set_follower_state;
    let (mut w, area) = world();
    let hero = w.hero();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    let s = creature(&mut w, area, 0, Vec3::ZERO);
    creature(&mut w, area, 0, Vec3::ZERO);
    set_follower_state(&mut w, a, ACTIVE);
    set_follower_state(&mut w, b, UNAVAILABLE);
    set_follower_state(&mut w, s, SUSPENDED);
    (w, [hero, a, b, s])
}

/// GetPartyPoolList 0x00672AC0 pops nothing and copies all pooled states, hero first.
/// GetPartyList 0x00672BA0 discards its one object and copies only active members.
/// Both push an empty object array when the party is absent.
#[test]
fn party_lists_distinguish_active_followers_from_the_full_pool() {
    use crate::test_support::call_counted;
    let (mut w, pool @ [hero, active, unavailable, _]) = world_with_pool();
    let members = vec![Value::Object(hero), Value::Object(active)];
    for (present, pooled, members) in [
        (true, pool.map(Value::Object).to_vec(), members),
        (false, vec![], vec![]),
    ] {
        if !present {
            w.destroy(w.party());
        }
        for below in [vec![], vec![Value::Int(7)]] {
            let result = call_counted(&mut w, hero, GET_PARTY_POOL_LIST, &below, 0);
            let mut expected = below;
            expected.push(Value::array(OBJECTS, pooled.clone()));
            assert_eq!(result, expected, "pool, party present={present}");
        }
        for target in [hero, unavailable, OBJECT_INVALID] {
            let result = call_counted(&mut w, hero, GET_PARTY_LIST, &[Value::Object(target)], 1);
            assert_eq!(
                result,
                [Value::array(OBJECTS, members.clone())],
                "target={target}, party present={present}"
            );
        }
        let cells = [Value::Object(hero), Value::Int(7)];
        let result = call_counted(&mut w, hero, GET_PARTY_LIST, &cells, 1);
        assert_eq!(result, [Value::Int(7), Value::array(OBJECTS, members)]);
    }
}

/// GetParty 0x00651610 pops its object (0x0065161B) and pushes OBJECT_INVALID (PUSH -0x1 at 0x00651633) whatever it
/// was given: a creature, OBJECT_INVALID, an id that is no object. The cell beneath stays. 0x0065163A-0x00651643:
/// once OBJECT_INVALID is pushed the command answers success.
#[test]
fn get_party_0x00651610_pushes_object_invalid_for_any_object() {
    let mut world = World::default();
    let creature = world.add(ObjectType::Creature, "dog", "dog", 0, Vec3::new(0.0, 0.0, 0.0));
    for o in [creature, OBJECT_INVALID, 12345] {
        let (answer, stack) = run_with(&mut world, None, GET_PARTY, &[Value::Int(7), Value::Object(o)], 0);
        assert_eq!(answer, Ok(()), "given {o}");
        assert_eq!(stack, vec![Value::Int(7), Value::Object(OBJECT_INVALID)], "given {o}");
    }
}

/// 0x00651620-0x00651624: a pop that fails (an empty stack, a top that is no object) fails the command, and nothing
/// is pushed.
#[test]
fn get_party_0x00651610_fails_and_pushes_nothing_where_the_pop_fails() {
    let mut world = World::default();
    let (answer, stack) = run_with(&mut world, None, GET_PARTY, &[], 0);
    assert!(answer.is_err());
    assert!(stack.is_empty(), "{stack:?}");
    let (answer, stack) = run_with(&mut world, None, GET_PARTY, &[Value::Int(7), Value::Int(3)], 0);
    assert!(answer.is_err());
    assert_eq!(stack, [Value::Int(7), Value::Int(3)]);
}

/// `command`, which takes no argument, run over the int 7 in `world`: the stack it leaves.
fn no_argument(world: &mut World, command: u16) -> Vec<Value> {
    let (run, stack) = script_run(world, None, command, &[Value::Int(7)], 0);
    assert!(run, "{command}");
    stack
}

/// GetHero 0x00660AA0 reads CCParty::GetHero (0x0062F390). GetPartyLeader 0x0066AC20
/// reads the current leader, which SetSelection 0x006368F0 leaves alone. Each pushes one
/// object and preserves the cell below.
#[test]
fn party_commands_distinguish_hero_leader_and_controlled_creature() {
    use crate::game::party::{membership, selection};
    let mut world = World::default();
    let hero = world.hero();
    let follower = world.add(
        ObjectType::Creature,
        "alistair",
        "gen00fl_alistair",
        world.module(),
        Vec3::ZERO,
    );
    let check = |world: &mut World, leader| {
        for (command, expected) in [(GET_HERO, hero), (GET_PARTY_LEADER, leader)] {
            assert_eq!(
                no_argument(world, command),
                [Value::Int(7), Value::Object(expected)],
                "{command}"
            );
        }
    };
    check(&mut world, hero);
    assert!(selection::set_selection(&mut world, follower, false));
    assert_eq!(selection::controlled(world.party_state()), follower);
    check(&mut world, hero);
    assert!(selection::set_selection(&mut world, hero, false));
    membership::set_leader(&mut world, follower);
    check(&mut world, follower);
    assert!(world.is_hero(hero));
    assert!(!world.is_hero(follower));
}

/// 0x0066AC27 then the JZ at 0x0066AC31: with no party (`CClientExoApp::GetParty` 0x005D57C0 answering 0), the
/// answer is OBJECT_INVALID, not the hero.
#[test]
fn get_party_leader_0x0066ac20_answers_object_invalid_without_a_party() {
    let mut world = World::default();
    world.destroy(world.party());
    assert_eq!(
        no_argument(&mut world, GET_PARTY_LEADER),
        [Value::Int(7), Value::Object(OBJECT_INVALID)]
    );
}

/// GetHero (0x00660AA0) leaves the answer at -1 if GetParty (0x005D57C0) finds no party.
#[test]
fn get_hero_returns_object_invalid_without_a_party() {
    let mut world = World::default();
    world.destroy(world.party());
    assert_eq!(
        no_argument(&mut world, GET_HERO),
        [Value::Int(7), Value::Object(OBJECT_INVALID)]
    );
}
