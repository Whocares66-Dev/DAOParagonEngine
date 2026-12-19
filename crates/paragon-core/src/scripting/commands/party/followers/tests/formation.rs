use super::run;

use crate::game::commands::Location;
use crate::game::party::membership::{ACTIVE, members, pool};
use crate::game::party::selection::{controlled, set_selection};
use crate::math::Vec3;
use crate::scripting::commands::names::{GET_FOLLOWER_WOULD_BE_LOCATION, SET_FOLLOWER_STATE};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The controlled creature's orientation vector in the test of 0x00666650.
const LEADER_ORIENTATION: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// Whether `p` and `q` are within 1e-4 on every axis.
fn near(p: Vec3, q: Vec3) -> bool {
    (p - q).to_array().iter().all(|d| d.abs() < 1e-4)
}

#[test]
fn the_follower_would_be_location() {
    let (mut w, hero, area, a) = hero_and_follower_in_area();
    let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
    // The hero at the origin facing +y: a in slot 0, b in slot 1, behind and to each side.
    let spot = would_be_of(&mut w, a, hero, &crate::game::NoTables).unwrap();
    assert!(near(spot, Vec3::new(-1.5, -1.0, 0.0)), "{spot:?}");
    let spot = would_be_of(&mut w, b, hero, &crate::game::NoTables).unwrap();
    assert!(near(spot, Vec3::new(1.5, -1.0, 0.0)), "{spot:?}");
    // One in neither list: -1 (0x00631DE4), past the table; with no host to search, the leader's own place.
    let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
    let spot = would_be_of(&mut w, stranger, hero, &crate::game::NoTables).unwrap();
    assert!(near(spot, Vec3::new(0.0, 0.0, 0.0)), "{spot:?}");
    // The controlled creature itself: the exe answers false (0x00632640 `param_1 != param_2`).
    w.place_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
    assert_eq!(would_be_of(&mut w, hero, hero, &crate::game::NoTables), None);
    // The host's free ground replaces the slot's spot (the cleanup of `SlotLocation`, its NearestFree): the area has
    // no walk grid loaded, so the slot is not free.
    let free = w.place(hero).unwrap().position;
    assert_eq!(would_be_of(&mut w, a, hero, &FreeAt(free)), Some(free));
}

/// A host whose NearestFree finds `.0`.
struct FreeAt(Vec3);

impl crate::world::game::Data for FreeAt {
    fn nearest_free(
        &self,
        _: &World,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        _: Vec3,
        _: crate::math::Vec2,
        _: f32,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        Some(crate::world::placement::SafeSearch::Found(self.0))
    }
}

/// `get_follower_would_be_location` with `Functions` over `w` reading `tables`.
fn would_be_of(w: &mut World, o: u32, leader: u32, tables: &dyn crate::world::game::Data) -> Option<Vec3> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = tables;
    crate::game::party::follow::get_follower_would_be_location(&mut f.game, o, leader)
}

/// A hero in an area with one ACTIVE follower `a` in it, for the tests of 0x00666650.
fn hero_and_follower_in_area() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    w.put_in_area(hero, area);
    let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
    (w, hero, area, a)
}

/// The location GetFollowerWouldBeLocation of `o` pushes, the hero running it.
fn would_be_location(w: &mut World, o: u32) -> Location {
    let hero = w.hero();
    let got = call(w, hero, GET_FOLLOWER_WOULD_BE_LOCATION, &[O(o)]);
    let Value::Engine(crate::scripting::value::Engine { data, .. }) = &got[0] else {
        panic!("{got:?}")
    };
    let Some(crate::world::state::engine_structures::EngineData::Location(l)) = data.as_deref() else {
        panic!("no location")
    };
    *l
}

/// GetFollowerWouldBeLocation (0x00666650): the position is the spot 0x00632640 -> 0x00760810 gives the follower's
/// slot behind the controlled creature (MOVAPS at 0x0066671D): slot 0 behind the hero at the origin is to its left.
/// It only reads: the follower stays where it is, the party and the controlled creature are as they were, and a
/// second call answers the same location.
#[test]
fn get_follower_would_be_location_0x00666650_positions_at_the_slots_spot() {
    let (mut w, hero, _, a) = hero_and_follower_in_area();
    let l = would_be_location(&mut w, a);
    assert_eq!(Some(l.position), would_be_of(&mut w, a, hero, &crate::game::NoTables));
    assert!(near(l.position, Vec3::new(-1.5, -1.0, 0.0)), "{:?}", l.position);
    w.place_mut(a).unwrap().position = Vec3::new(7.0, 2.0, 0.0);
    let before = (members(&w), pool(&w), controlled(w.party_state()));
    assert_eq!(would_be_location(&mut w, a), l);
    assert_eq!(w.place(a).unwrap().position, Vec3::new(7.0, 2.0, 0.0));
    assert_eq!((members(&w), pool(&w), controlled(w.party_state())), before);
}

/// 0x00666650: the location holds the controlled creature's area (+0x254 at 0x00666714) and orientation vector
/// (+0x130, MOVAPS at 0x00666725), not the follower's: a follower in another area and facing elsewhere is answered
/// with the hero's.
#[test]
fn get_follower_would_be_location_0x00666650_takes_the_controlled_creatures_area_and_orientation() {
    let (mut w, hero, area, a) = hero_and_follower_in_area();
    w.place_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
    let elsewhere = w.add(ObjectType::Area, "elsewhere", "", w.module(), Vec3::ZERO);
    w.put_in_area(a, elsewhere);
    w.place_mut(a).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
    let l = would_be_location(&mut w, a);
    assert_eq!((l.area, l.orientation), (area, Some(LEADER_ORIENTATION)));
}

/// 0x00666650 for the controlled creature itself: 0x00632640 answers false (its `param_1 != param_2`, 0x00632652)
/// and the default CScriptLocation (0x007ABD00) is pushed. For a creature in neither list its slot is past the
/// table (0x00760819) and, with no host to search, the answer is the controlled creature's own place, in its area
/// and with its orientation.
#[test]
fn get_follower_would_be_location_0x00666650_of_the_controlled_creature_and_past_the_table() {
    let (mut w, hero, area, _) = hero_and_follower_in_area();
    w.place_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
    w.place_mut(hero).unwrap().orientation = LEADER_ORIENTATION;
    assert_eq!(would_be_location(&mut w, hero), Location::empty());
    let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::new(9.0, 9.0, 0.0));
    let l = would_be_location(&mut w, stranger);
    assert_eq!(
        (l.area, l.position, l.orientation),
        (area, Vec3::new(3.0, 4.0, 0.0), Some(LEADER_ORIENTATION))
    );
}

/// 0x00666650 pops one object (0x0066668E) and pushes one location (StackPushEngineStructure type 1, 0x00666739): a
/// value beneath its argument stays, under the answer.
#[test]
fn get_follower_would_be_location_0x00666650_pops_one_object_and_pushes_one_location() {
    let (mut w, _, _, a) = hero_and_follower_in_area();
    let ran = run(&mut w, GET_FOLLOWER_WOULD_BE_LOCATION, 1, &[O(a), I(5)]);
    assert!(ran.ok(), "{:?}", ran.result);
    assert!(matches!(ran.stack[..], [I(5), Value::Engine(_)]), "{:?}", ran.stack);
}

/// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): the follower's slot is taken about the
/// controlled creature, `CClientExoApp::GetControlledCreatureId` (0x00632BD6, pushed at 0x00632BE4), not the
/// leader: controlling another member moves the answer to its formation.
#[test]
fn get_follower_formation_position_for_controlled_0x00632bb0_is_about_the_controlled_creature() {
    let (mut w, hero, area, a) = hero_and_follower_in_area();
    w.place_mut(a).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
    let about_hero = would_be_of(&mut w, b, hero, &crate::game::NoTables).unwrap();
    set_selection(&mut w, a, false);
    assert_eq!(controlled(w.party_state()), a);
    let l = would_be_location(&mut w, b);
    let about_a = would_be_of(&mut w, b, a, &crate::game::NoTables).unwrap();
    assert_eq!((l.area, l.position), (area, about_a));
    assert_ne!(l.position, about_hero);
    // The controlled creature itself now answers false (0x00632640's `param_1 != param_2`), the hero does not.
    assert_eq!(would_be_location(&mut w, a), Location::empty());
    assert_ne!(would_be_location(&mut w, hero), Location::empty());
}

/// `CCParty::GetFollowerFormationPositionForControlled` (0x00632BB0): with nobody controlled the id passed is -1
/// (`GetControlledCreatureId` 0x005D5CAE, `OR EAX,-1`), so there is no leader and the answer is the default
/// location.
#[test]
fn get_follower_formation_position_for_controlled_0x00632bb0_with_nobody_controlled_has_no_leader() {
    let (mut w, _, _, a) = hero_and_follower_in_area();
    w.party_state_mut().selection.put(&[]);
    assert_eq!(controlled(w.party_state()), OBJECT_INVALID);
    assert_eq!(would_be_location(&mut w, a), Location::empty());
}
