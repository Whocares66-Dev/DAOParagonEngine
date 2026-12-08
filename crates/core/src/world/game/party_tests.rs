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

fn party_pool_list(w: &mut World, below: &[Value]) -> Vec<Value> {
    let hero = w.hero();
    crate::test_support::call_counted(w, hero, GET_PARTY_POOL_LIST, below, 0)
}

/// `ScriptCommand::GETPARTYPOOLLIST` (0x00672AC0): nothing is popped, and one object array is pushed (0x00672B3F);
/// a value beneath is left under it.
#[test]
fn get_party_pool_list_0x00672ac0_pops_nothing_and_pushes_one_object_array() {
    let (mut w, [hero, ..]) = world_with_pool();
    let stack = party_pool_list(&mut w, &[Value::Int(7)]);
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0], Value::Int(7));
    assert!(matches!(&stack[1], Value::Array(OBJECTS, list) if list.to_vec().first() == Some(&Value::Object(hero))));
}

/// 0x00672AC0: with a party, the party's pool vector (+0x244, copied at 0x00672B1C), the hero first, each follower
/// in the pool whatever its pooled state; a creature with no follower state is not in it.
#[test]
fn get_party_pool_list_0x00672ac0_answers_the_pool_with_every_pooled_state() {
    let (mut w, pool) = world_with_pool();
    let objects = pool.iter().map(|&o| Value::Object(o)).collect();
    assert_eq!(party_pool_list(&mut w, &[]), [Value::array(OBJECTS, objects)]);
}

/// 0x00672AC0: with no party (the `JZ`s at 0x00672B03 and 0x00672B0A), the empty vector made at 0x00672AE9 is
/// pushed, pooled followers or not.
#[test]
fn get_party_pool_list_0x00672ac0_answers_an_empty_array_with_no_party() {
    let (mut w, _) = world_with_pool();
    let party = w.party();
    w.destroy(party);
    assert_eq!(crate::game::party::membership::get_party(&w), None);
    assert_eq!(party_pool_list(&mut w, &[]), [Value::array(OBJECTS, Vec::new())]);
}

fn party_list(w: &mut World, cells: &[Value]) -> Vec<Value> {
    let hero = w.hero();
    crate::test_support::call_counted(w, hero, GET_PARTY_LIST, cells, 1)
}

/// `ScriptCommand::GETPARTYLIST` (0x00672BA0): one object popped (0x00672BCF) and one object array pushed
/// (0x00672C5E); a value beneath the argument is left under the answer. With a party, the array is its member
/// vector (+0x234, copied at 0x00672C24): the active members, the hero first; the pooled followers UNAVAILABLE and
/// SUSPENDED are not in it.
#[test]
fn get_party_list_0x00672ba0_pops_one_object_and_pushes_the_active_members() {
    let (mut w, [hero, a, ..]) = world_with_pool();
    let stack = party_list(&mut w, &[Value::Object(hero), Value::Int(7)]);
    let members = vec![Value::Object(hero), Value::Object(a)];
    assert_eq!(stack, [Value::Int(7), Value::array(OBJECTS, members)]);
}

/// 0x00672BA0: the popped object is never read; the hero, a follower out of the party and no object answer the
/// same.
#[test]
fn get_party_list_0x00672ba0_ignores_the_object_it_pops() {
    let (mut w, [hero, a, b, _]) = world_with_pool();
    let members = vec![Value::Object(hero), Value::Object(a)];
    for o in [hero, b, OBJECT_INVALID] {
        assert_eq!(
            party_list(&mut w, &[Value::Object(o)]),
            [Value::array(OBJECTS, members.clone())],
            "{o}"
        );
    }
}

/// 0x00672BA0: with no party (the `JZ`s at 0x00672C11 and 0x00672C18), the empty vector made at 0x00672BF6 is
/// pushed.
#[test]
fn get_party_list_0x00672ba0_answers_an_empty_array_with_no_party() {
    let (mut w, [hero, ..]) = world_with_pool();
    let party = w.party();
    w.destroy(party);
    assert_eq!(crate::game::party::membership::get_party(&w), None);
    assert_eq!(
        party_list(&mut w, &[Value::Object(hero)]),
        [Value::array(OBJECTS, Vec::new())]
    );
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
    assert!(!stack.contains(&Value::Object(OBJECT_INVALID)), "{stack:?}");
}

/// `command`, which takes no argument, run over the int 7 in `world`: the stack it leaves.
fn no_argument(world: &mut World, command: u16) -> Vec<Value> {
    let (run, stack) = script_run(world, None, command, &[Value::Int(7)], 0);
    assert!(run, "{command}");
    stack
}

/// GetHero 0x00660AA0: 0x00660AC3: no argument is popped; one object is pushed over the cell beneath.
#[test]
fn get_hero_0x00660aa0_pops_nothing_and_pushes_one_object() {
    let mut world = World::default();
    let hero = world.hero();
    assert_ne!(hero, OBJECT_INVALID);
    assert_eq!(no_argument(&mut world, GET_HERO), [Value::Int(7), Value::Object(hero)]);
}

/// `CCParty::GetHero` 0x0062F390 reads the hero slot (+0x1F8), not the leader (+0x1E8): with a follower made the
/// leader, the hero is still the creature CreateHero made, the one IsHero answers TRUE for.
#[test]
fn get_hero_0x00660aa0_answers_the_hero_not_the_leader() {
    let mut world = World::default();
    let hero = world.hero();
    let follower = world.add(
        ObjectType::Creature,
        "alistair",
        "gen00fl_alistair",
        world.module(),
        Vec3::ZERO,
    );
    crate::game::party::membership::set_leader(&mut world, follower);
    assert_eq!(crate::game::party::membership::leader(world.party_state()), follower);
    assert_eq!(no_argument(&mut world, GET_HERO)[1], Value::Object(hero));
    assert!(world.is_hero(hero));
    assert!(!world.is_hero(follower));
}

/// GetPartyLeader 0x0066AC20: 0x0066AC47: nothing is popped; one object is pushed over the cell beneath.
/// 0x0066AC33: with a party, its leader (+0x1E8): the hero, the first member to join, until SetPartyLeader makes
/// another creature the leader.
#[test]
fn get_party_leader_0x0066ac20_answers_the_partys_leader() {
    let mut world = World::default();
    let hero = world.hero();
    assert_eq!(
        no_argument(&mut world, GET_PARTY_LEADER),
        [Value::Int(7), Value::Object(hero)]
    );
    let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Vec3::ZERO);
    crate::game::party::membership::set_leader(&mut world, follower);
    assert_eq!(no_argument(&mut world, GET_PARTY_LEADER)[1], Value::Object(follower));
}

/// +0x1E8 is the leader, not the controlled creature: a switch of control (0x006368F0 only compares it) leaves the
/// answer as it was.
#[test]
fn get_party_leader_0x0066ac20_answers_the_leader_not_the_controlled_creature() {
    let mut world = World::default();
    let hero = world.hero();
    let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Vec3::ZERO);
    crate::game::party::selection::set_selection(&mut world, follower, false);
    assert_eq!(no_argument(&mut world, GET_PARTY_LEADER)[1], Value::Object(hero));
}

/// 0x0066AC27 then the JZ at 0x0066AC31: with no party (`CClientExoApp::GetParty` 0x005D57C0 answering 0), the
/// answer is OBJECT_INVALID, not the hero.
#[test]
fn get_party_leader_0x0066ac20_answers_object_invalid_without_a_party() {
    let mut world = World::default();
    let party = world.party();
    world.destroy(party);
    assert!(crate::game::party::membership::get_party(&world).is_none());
    assert_ne!(world.hero(), OBJECT_INVALID);
    assert_eq!(
        no_argument(&mut world, GET_PARTY_LEADER),
        [Value::Int(7), Value::Object(OBJECT_INVALID)]
    );
}
