//! Fixtures the party's tests share.

use crate::game::party::approval::{ApprovalRecord, approval_records, restore_approval};
use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::members;
use crate::game::party::membership::set_follower_state;
use crate::game::party::selection::controlled;
use crate::math::Vec3;
use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
use crate::scripting::commands::names::ADJUST_FOLLOWER_APPROVAL;
use crate::scripting::commands::names::GET_FOLLOWER_APPROVAL;
use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_ENABLED;
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::Value::Object as O;
use crate::test_support::call;
use crate::test_support::creature;
use crate::test_support::world;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// A creature of the default world given a follower state.
pub(crate) fn tagged_follower(w: &mut World, tag: &str, state: i32) -> u32 {
    let f = w.add(ObjectType::Creature, tag, "", w.module(), Vec3::ZERO);
    set_follower_state(w, f, state);
    f
}

/// A world whose active party is the hero and one follower `f`, made ACTIVE by `SetFollowerState` (0x0063B9A0).
pub(crate) fn hero_and_follower() -> (World, u32, u32) {
    let mut w = World::default();
    let f = tagged_follower(&mut w, "f", ACTIVE);
    let hero = w.hero();
    (w, hero, f)
}

/// A world whose active party is the hero, `a` and `b` in that order, the two in the hero's area and alive; the
/// hero controlled.
pub(crate) fn hero_a_b() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
    for o in [a, b] {
        w.set_dead_for_test(o, false);
        set_follower_state(&mut w, o, ACTIVE);
    }
    assert_eq!(members(&w), [hero, a, b]);
    assert_eq!(controlled(w.party_state()), hero);
    (w, hero, a, b)
}

/// A world with `n` creatures AddNonPartyFollower (0x006342E0) put in the list +0x260, in that order.
pub(crate) fn non_party_followers(n: usize) -> (World, u32, Vec<u32>) {
    let mut w = World::default();
    let hero = w.hero();
    let dogs: Vec<u32> = (0..n)
        .map(|_| w.add(ObjectType::Creature, "dog", "", w.module(), Vec3::ZERO))
        .collect();
    for &d in &dogs {
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(d)]), [I(1)]);
    }
    (w, hero, dogs)
}

/// Fixture: an area id other than the default world's own (whose area is OBJECT_INVALID, 0xFFFFFFFF, so `here + 1`
/// overflows).
pub(crate) const OTHER_AREA: u32 = 1000;

/// Fixture: a creature in the hero's area, so its AI level is 1 and the band's bonus (0x007C49B0).
pub(crate) fn banded_creature(w: &mut World) -> u32 {
    let here = w.place(w.hero()).unwrap().area;
    w.add(ObjectType::Creature, "banded", "", here, Vec3::ZERO)
}

/// A world with a follower whose approval record SetFollowerApprovalEnabled made, its approval then set to `start`.
pub(crate) fn approving(start: i32) -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(start), I(0)]);
    (w, hero, f)
}

pub(crate) fn approval_of(w: &mut World, hero: u32, f: u32) -> Vec<Value> {
    call(w, hero, GET_FOLLOWER_APPROVAL, &[O(f)])
}

/// A creature in the module, given `state` where one is given.
pub(crate) fn follower(w: &mut World, state: Option<i32>) -> u32 {
    let c = w.add(ObjectType::Creature, "f", "f", w.module(), Vec3::ZERO);
    if let Some(s) = state {
        set_follower_state(w, c, s);
    }
    c
}

/// A hero, active and in the party, at the origin facing +y, and `n` active members at `at`, each perceived by it.
pub(crate) fn party_of(n: usize, at: Vec3) -> (crate::world::World, Vec<u32>) {
    let (mut w, area) = world();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    w.place_mut(hero).unwrap().set_facing(0.0);
    set_follower_state(&mut w, hero, 1);
    let members = (0..n)
        .map(|_| {
            let m = creature(&mut w, area, 0, at);
            set_follower_state(&mut w, m, 1);
            w.creature_data_mut(hero).perception.insert(m);
            m
        })
        .collect();
    (w, members)
}

pub(crate) fn party_of_three() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let here = w.place(hero).unwrap().area;
    let [a, b] = ["a", "b"].map(|tag| w.add(ObjectType::Creature, tag, "", here, Vec3::ZERO));
    for o in [a, b] {
        set_follower_state(&mut w, o, ACTIVE);
    }
    (w, hero, a, b)
}

/// The party's approval records as (id, approval, description) rows, in the list's order.
pub(crate) fn approval_rows(w: &World) -> Vec<(i32, i32, Option<u32>)> {
    approval_records(w)
        .iter()
        .map(|r| (r.follower as i32, r.approval, r.description))
        .collect()
}

/// A load's approval records given as (id, approval, description) rows (`CCParty::Load` 0x00637D50).
pub(crate) fn restore_rows(w: &mut World, rows: &[(i32, i32, Option<u32>)]) {
    let records: Vec<ApprovalRecord> = rows
        .iter()
        .map(|&(id, approval, description)| ApprovalRecord {
            follower: id as u32,
            approval,
            description,
        })
        .collect();
    restore_approval(w, &records);
}

/// A script command run on a machine holding `stack` (its last cell on top) with `args` arguments, as the exe's handler
/// is entered: what it answered and what the stack holds after.
pub(crate) fn run_on(w: &mut World, command: u16, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
    run_with(w, None, command, stack, args)
}

/// [`run_on`] with `tables` the host's.
pub(crate) fn run_with(
    w: &mut World,
    tables: Option<&dyn Data>,
    command: u16,
    stack: &[Value],
    args: u8,
) -> (Result<(), String>, Vec<Value>) {
    let mut m = crate::scripting::machine::Machine::default();
    for v in stack {
        m.push(v.clone());
    }
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = tables.unwrap_or(&crate::game::NO_TABLES);
    let r = crate::scripting::machine::Host::call(&mut f, &mut m, command, args);
    (r, m.stack().to_vec())
}
