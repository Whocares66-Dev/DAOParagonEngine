//! The creature's requirements: what a script reads of its perceived set, IsPerceivingHostiles (164) and
//! GetPerceivedCreatureList (169) (`CCCreature::IsPerceivingHostiles` 0x006AC230, `ForScript_GetPerceivedCreatureList`
//! 0x006B3330).

use super::*;
use crate::scripting::commands::names::{GET_PERCEIVED_CREATURE_LIST, IS_PERCEIVING_HOSTILES, SET_REACTION_OVERRIDE};

/// The perceiver's group, a group hostile to it and one that is not.
const MINE: i32 = 3;
const HOSTILE: i32 = 5;
const NEUTRAL: i32 = 4;

/// GetPerceivedCreatureList(c, filter).
fn list(w: &mut World, c: u32, filter: i32) -> Vec<Value> {
    match &call(w, c, GET_PERCEIVED_CREATURE_LIST, &[O(c), I(filter)])[..] {
        [Value::Array(crate::scripting::value::OBJECTS, ids)] => ids.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// What a row adds to the set it fills: nothing, a hostile standing past the range, an override on the first taken in
/// or on the perceiver, the first killed before the question.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    HostileBeyond,
    FirstOverride(i32),
    OwnOverride(i32),
    FirstKilled,
}

/// When a script asks IsPerceivingHostiles, perception shall immediately answer 1 if the set holds one hostile to the
/// creature, dead or not, else 0, changing nothing. [IsPerceivingHostiles 0x006AC230: the empty set 0x006AC258, the
/// hostile 0x006AC268; IsObjectHostile 0x006A2B80 to 0x0064BB40]
#[test]
fn is_perceiving_hostiles_answers_whether_the_set_holds_a_hostile() {
    use Then::*;
    // (case, the groups taken in, in the order made, what the row adds, the answer)
    const CASES: [(&str, &[i32], Then, i32); 9] = [
        ("an empty set", &[], Nothing, 0),
        ("friends, a hostile beyond", &[MINE, NEUTRAL], HostileBeyond, 0),
        ("a hostile first", &[HOSTILE, MINE, NEUTRAL], Nothing, 1),
        ("a hostile among friends", &[MINE, HOSTILE, NEUTRAL], Nothing, 1),
        ("a hostile last", &[MINE, NEUTRAL, HOSTILE], Nothing, 1),
        ("a neutral, its override of 1", &[NEUTRAL], FirstOverride(1), 1),
        ("a neutral, my override of 1", &[NEUTRAL], OwnOverride(1), 1),
        ("a hostile, its override of 0", &[HOSTILE], FirstOverride(0), 0),
        ("a hostile killed, in the set", &[HOSTILE], FirstKilled, 1),
    ];
    for (name, groups, then, answer) in CASES {
        let (mut w, area) = world();
        let hero = w.hero();
        call(&mut w, hero, SET_GROUP_HOSTILITY, &[I(MINE), I(HOSTILE), I(1)]);
        call(&mut w, hero, SET_GROUP_HOSTILITY, &[I(MINE), I(NEUTRAL), I(0)]);
        let me = creature(&mut w, area, MINE, Vec3::ZERO);
        perception_range(&mut w, me, 10.0);
        let taken: Vec<u32> = (0..groups.len())
            .map(|i| creature(&mut w, area, groups[i], Vec3::new(2.0 + i as f32, 0.0, 0.0)))
            .collect();
        if then == HostileBeyond {
            creature(&mut w, area, HOSTILE, Vec3::new(50.0, 0.0, 0.0));
        }
        frames(&mut w, &Sight::default(), &[16.0]);
        match then {
            FirstOverride(v) => _ = call(&mut w, me, SET_REACTION_OVERRIDE, &[O(taken[0]), I(v)]),
            OwnOverride(v) => _ = call(&mut w, me, SET_REACTION_OVERRIDE, &[O(me), I(v)]),
            FirstKilled => set(&mut w, taken[0], HEALTH, CURRENT, 0.0),
            Nothing | HostileBeyond => {}
        }
        let before: Vec<_> = taken.into_iter().map(O).collect();
        assert_eq!(list(&mut w, me, 0), before, "{name}: perceived before asking");
        assert_eq!(int(&mut w, me, IS_PERCEIVING_HOSTILES, &[O(me)]), answer, "{name}");
        assert_eq!(list(&mut w, me, 0), before, "{name}: asking changes nothing");
    }
}

/// When a script asks GetPerceivedCreatureList with filter 0, perception shall immediately answer the whole set in
/// ascending id, including a destroyed creature until UpdatePerception drops it at 0x006B8C40.
/// [ForScript_GetPerceivedCreatureList 0x006B3330, push_back with no lookup 0x006B33CD]
#[test]
fn the_perceived_list_is_the_whole_set_for_filter_0() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    perception_range(&mut w, me, 10.0);
    let seen = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
    let gone = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    w.destroy(gone);
    for (filter, want) in [(0, vec![O(seen), O(gone)]), (2, vec![]), (-1, vec![])] {
        assert_eq!(list(&mut w, me, filter), want, "filter {filter}");
    }
    frames(&mut w, &Sight::default(), &[16.0]);
    assert_eq!(list(&mut w, me, 0), [O(seen)]);
}
