//! Tests of what a creature perceives: its hostiles, the party's hold, and the perceived list.

use super::*;

/// IsPerceivingHostiles counts a dead hostile still in the list; IsPartyPerceivingHostiles
/// answers the active party's for any creature, nothing for anything else (get_nearest.md).
#[test]
fn perceiving_hostiles_alone_and_as_a_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let hero = w.hero();
    w.put_in_area(hero, area);
    let foe = w.add(ObjectType::Creature, "foe", "foe", area, Vec3::new(5.0, 0.0, 0.0));
    let thing = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.set_dead_for_test(foe, true);
    w.creature_data_mut(hero).perception.insert(foe);
    assert_eq!(call(&mut w, c, IS_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING_HOSTILES, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(thing)]), [I(0)]);
    assert_eq!(
        call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(OBJECT_INVALID)]),
        [I(0)]
    );
}

/// A creature of `group` in `c`'s area, for the party's perception tests.
fn of_group(w: &mut World, c: u32, group: i32, at: f32) -> u32 {
    let area = w.place(c).unwrap().area;
    let o = w.add(ObjectType::Creature, "g", "g", area, Vec3::new(at, 0.0, 0.0));
    w.standing_mut(o).unwrap().allegiance.group = group;
    o
}

/// `CCParty::IsPerceivingHostiles` (0x0062F9F0) answers FALSE when no active member's perceived list holds a hostile
/// (0x0062FA60: `MOV AL, BL`, BL 0): an empty list, or one of friends only, counts for nothing.
#[test]
fn the_party_perceives_no_hostile_when_no_member_lists_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    let hero = w.hero();
    let friend = of_group(&mut w, c, 0, 3.0);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
    w.creature_data_mut(hero).perception.insert(friend);
    w.creature_data_mut(c).perception.insert(friend);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
}

/// Every active member is asked in turn (0x0062FA00 to 0x0062FA58), not only the leader nor the creature asking: one
/// member's hostile makes the party's answer TRUE (0x0062FA5C), for whichever creature asks.
#[test]
fn any_active_member_perceiving_a_hostile_holds_the_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    let hero = w.hero();
    let foe = of_group(&mut w, c, 1, 5.0);
    w.creature_data_mut(c).perception.insert(foe);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(c)]), [I(1)]);
    let stranger = of_group(&mut w, c, 0, 8.0);
    assert_eq!(
        call(&mut w, stranger, IS_PARTY_PERCEIVING_HOSTILES, &[O(stranger)]),
        [I(1)]
    );
}

/// Only the active list (+0x238) is walked: a follower waiting in the pool, or a creature outside the party, perceiving
/// a hostile does not make the party's answer TRUE; the same follower made active does.
#[test]
fn only_the_active_party_s_perception_counts() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::AVAILABLE);
    let hero = w.hero();
    let foe = of_group(&mut w, c, 1, 5.0);
    let outsider = of_group(&mut w, c, 0, 2.0);
    w.creature_data_mut(c).perception.insert(foe);
    w.creature_data_mut(outsider).perception.insert(foe);
    assert_eq!(call(&mut w, hero, IS_PERCEIVING_HOSTILES, &[O(outsider)]), [I(1)]);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
}

/// A member counts by its perceived list (+0xC18, `CCCreature::IsPerceivingHostiles` 0x006AC230), not by who stands
/// near: a hostile beside the hero but not in its list leaves the party's answer FALSE until it is perceived.
#[test]
fn a_hostile_near_but_unperceived_does_not_hold_the_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    let hero = w.hero();
    let friend = of_group(&mut w, c, 0, 3.0);
    let foe = of_group(&mut w, c, 1, 1.0);
    w.creature_data_mut(hero).perception.insert(friend);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
    w.creature_data_mut(hero).perception.insert(foe);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
}

/// TriggerPerception measures the flat distance (59 m away and 100 m up is seen, 61 m is not) and sees no inactive
/// creature; a reaction override of 0 drops a hostile from the hostile list; SwitchWeaponSet -1 flips the set;
/// SetCreatureGender is read back.
#[test]
fn perception_and_appearance() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(10.0, 0.0, 0.0));
    let far = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(100.0, 0.0, 0.0));
    w.standing_mut(near).unwrap().allegiance.group = 1;
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(far)]), [I(0)]);
    let high = w.add(ObjectType::Creature, "h", "h", area, Vec3::new(59.0, 0.0, 100.0));
    let edge = w.add(ObjectType::Creature, "e", "e", area, Vec3::new(61.0, 0.0, 0.0));
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(edge)]), [I(0)]);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(high)]), [I(1)]);
    w.activity_mut(high).unwrap().active = false;
    call(&mut w, c, CLEAR_PERCEPTION_LIST, &[O(c)]);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(high)]), [I(0)]);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(near)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING, &[O(c), O(near)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING_HOSTILES, &[O(c)]), [I(1)]);
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(near), I(0)]);
    assert_eq!(
        call(&mut w, c, GET_PERCEIVED_CREATURE_LIST, &[O(c), I(1)]),
        [Value::array(OBJECTS, vec![])]
    );
    call(&mut w, c, CLEAR_PERCEPTION_LIST, &[O(c)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING, &[O(c), O(near)]), [I(0)]);
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
    assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
    call(&mut w, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GENDER, &[O(c)]), [I(2)]);
}

#[test]
fn print_integer_is_not_a_state() {
    // STATES' 0 ("no getter") once took PrintInteger (0) for a setter.
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, PRINT_INTEGER, &[I(7), I(0)]);
}

/// GetPerceivedCreatureList's answer: the object array it pushed. GetPerceivedCreatureList (0x00670D40) pops the object
/// (0x00670D6F), then the filter (0x00670D9B), and pushes one object array (0x00670E46), which every test through this
/// asserts (a stack of anything else panics); no object's answer is an array too
/// (`get_perceived_creature_list_0x00670d40_is_empty_for_anything_not_a_creature`).
fn perceived_list(w: &mut World, caller: u32, o: u32, filter: i32) -> Vec<Value> {
    match &call(w, caller, GET_PERCEIVED_CREATURE_LIST, &[O(o), I(filter)])[..] {
        [Value::Array(OBJECTS, ids)] => ids.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// The object is asked for its creature (slot +0x10, the `JZ` at 0x00670DD8): a placeable, whatever its data holds, and
/// no object at all (GetObjectById null, 0x00670DCB) answer the empty vector made at 0x00670DAA.
#[test]
fn get_perceived_creature_list_0x00670d40_is_empty_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(perceived_list(&mut w, c, p, 0), []);
    assert_eq!(perceived_list(&mut w, c, OBJECT_INVALID, 0), []);
    assert_eq!(perceived_list(&mut w, c, 0x7777, 0), []);
}

/// Filter 0: every id of the creature's perceived set (+0xC18), in the std::set's ascending order (0x006B3330),
/// whatever order they were perceived in, hostile or not.
#[test]
fn get_perceived_creature_list_0x00670d40_filter_0_answers_the_whole_set_ascending() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::new(2.0, 0.0, 0.0));
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(3.0, 0.0, 0.0));
    let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::new(4.0, 0.0, 0.0));
    w.standing_mut(b).unwrap().allegiance.group = 1;
    let mut ids = [a, b, d];
    ids.sort_unstable();
    w.creature_data_mut(c).perception.replace([ids[2], ids[0], ids[1]]);
    assert_eq!(perceived_list(&mut w, c, c, 0), ids.map(O));
}

/// Filter 1: only the ids the popped creature is hostile to (`CCCreature::IsHostileTo` 0x006B33AC), ascending; the
/// hostility is the popped creature's, not the calling script's owner's.
#[test]
fn get_perceived_creature_list_0x00670d40_filter_1_answers_the_hostile_of_the_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let friend = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(2.0, 0.0, 0.0));
    w.standing_mut(friend).unwrap().allegiance.group = 0;
    let foe1 = w.add(ObjectType::Creature, "x", "x", area, Vec3::new(3.0, 0.0, 0.0));
    let foe2 = w.add(ObjectType::Creature, "y", "y", area, Vec3::new(4.0, 0.0, 0.0));
    for f in [foe1, foe2] {
        w.standing_mut(f).unwrap().allegiance.group = 1;
    }
    w.creature_data_mut(c).perception.replace([foe2, friend, foe1]);
    let mut foes = [foe1, foe2];
    foes.sort_unstable();
    // The caller is a foe itself: hostile to `c` and to the friend, not to the other foe.
    assert_eq!(perceived_list(&mut w, foe1, c, 1), foes.map(O));
    // A foe made not hostile by its override drops out.
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(foe2), I(0)]);
    assert_eq!(perceived_list(&mut w, c, c, 1), [O(foe1)]);
}

/// Any filter other than 0 or 1 pushes nothing (the test at 0x006B33C4): an empty array, though the set has a hostile.
#[test]
fn get_perceived_creature_list_0x00670d40_other_filters_answer_an_empty_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let foe = w.add(ObjectType::Creature, "x", "x", area, Vec3::new(3.0, 0.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.creature_data_mut(c).perception.replace([foe]);
    for filter in [2, -1, 100] {
        assert_eq!(perceived_list(&mut w, c, c, filter), [], "filter {filter}");
    }
}

/// Each id of the set is pushed with no lookup of its object (push_back at 0x006B33CD): an id the world does not have
/// is answered with filter 0, in its ascending place.
#[test]
fn get_perceived_creature_list_0x00670d40_answers_an_id_the_world_no_longer_has() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let seen = w.add(ObjectType::Creature, "s", "s", area, Vec3::new(2.0, 0.0, 0.0));
    let gone = 0x7777;
    assert!(w.get(gone).is_none() && seen < gone, "fixture");
    w.creature_data_mut(c).perception.replace([gone, seen]);
    assert_eq!(perceived_list(&mut w, c, c, 0), [O(seen), O(gone)]);
}

/// A creature whose perceived set is empty answers an empty array whatever the filter: the walk's first test
/// (0x006B33A3) leaves the loop before anything is pushed.
#[test]
fn get_perceived_creature_list_0x006b3330_an_empty_set_answers_an_empty_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let foe = w.add(ObjectType::Creature, "x", "x", area, Vec3::new(3.0, 0.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    assert!(w.creature_data(c).perception.is_empty(), "fixture");
    for filter in [0, 1] {
        assert_eq!(perceived_list(&mut w, c, c, filter), [], "filter {filter}");
    }
}
