use crate::math::Vec3;
use crate::scripting::commands::names::{GET_TEAM, SET_TEAM_ID};
use crate::scripting::commands::world::locations::tests::{BENEATH, over};
use crate::scripting::value::OBJECTS;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `o` joins `team` as a script does it (SetTeamID 0x0065BC30: `RemoveObjectFromTeam` 0x00687A50, then
/// `AddObjectToTeam` 0x00687980 at the list's back).
fn join_team(w: &mut World, o: u32, team: i32) {
    let hero = w.hero();
    call(w, hero, SET_TEAM_ID, &[O(o), I(team)]);
}

/// `CCArea::GetTeam` (0x0066E3D0) as GETTEAM (0x0066E570) reaches it, over the current area: the members of `team`
/// of the type `kind` (an `OBJECT_TYPE_*` bit), in the list's order.
fn team_members(w: &mut World, team: i32, kind: ObjectType) -> Vec<u32> {
    let hero = w.hero();
    match call(w, hero, GET_TEAM, &[I(team), I(kind.bit())]).as_slice() {
        [Value::Array(_, members)] => members
            .to_vec()
            .iter()
            .map(|v| match v {
                O(o) => *o,
                v => panic!("a member that is no object: {v:?}"),
            })
            .collect(),
        other => panic!("GetTeam answers one array, not {other:?}"),
    }
}

/// `MapFindValue` (0x005D0AB0) finds the team's vector, which `AddObjectToTeam` (0x00687980) fills at the back
/// (`push_back` at 0x00687A2A): the members in the order they joined, not their ids'; `CCArea::GetTeam`
/// (0x0066E3D0, called at 0x0066E646) answers that order, copied as it is (0x0066E66E).
#[test]
fn get_team_0x0066e3d0_lists_the_members_in_join_order() {
    let (mut w, area) = world();
    let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
    for o in [c, a, b] {
        join_team(&mut w, o, 7);
    }
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c, a, b]);
}

/// `GetTeamMapForType` (0x006863C0): one map per object type, the one for the object's type byte (+0x14, MOVZX at
/// 0x006879B4) in `AddObjectToTeam` (0x00687980), so the same team number of another type is another list.
#[test]
fn get_team_0x0066e3d0_keeps_each_types_teams_apart() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    join_team(&mut w, p, 7);
    join_team(&mut w, c, 7);
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c]);
    assert_eq!(team_members(&mut w, 7, ObjectType::Placeable), [p]);
}

/// `MapFindValue`'s miss (0x005D0B04, the map's own default slot): a team no object joined is the empty list, team
/// -1 too, which `CCArea::AddObjectToTeam` (0x00687980) never keeps: it returns at once for -1 (`CMP EBP, -1; JZ`
/// at 0x006879AB), the object on no list, -1's or another team's. Any other team with no list yet gets a new empty
/// vector (0x006879D2 to 0x00687A12) before the push, so its first member is its only one.
#[test]
fn get_team_0x0066e3d0_a_team_nobody_joined_is_empty() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    join_team(&mut w, c, 7);
    join_team(&mut w, d, -1);
    assert!(team_members(&mut w, 9, ObjectType::Creature).is_empty());
    assert!(team_members(&mut w, -1, ObjectType::Creature).is_empty());
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c]);
}

/// `RemoveObjectFromTeam` (0x00687A50): a member that leaves is out of the list; joining again puts it at the back.
#[test]
fn get_team_0x0066e3d0_a_member_that_leaves_is_out_and_rejoins_last() {
    let (mut w, area) = world();
    let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
    for o in [a, b, c] {
        join_team(&mut w, o, 7);
    }
    join_team(&mut w, a, 3);
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [b, c]);
    assert_eq!(team_members(&mut w, 3, ObjectType::Creature), [a]);
    join_team(&mut w, a, 7);
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [b, c, a]);
    assert!(team_members(&mut w, 3, ObjectType::Creature).is_empty());
}

/// The maps are the area's own (+0x218): a member of the same team and type in another area is not in this area's
/// list.
#[test]
fn get_team_0x0066e3d0_reads_only_the_area_asked() {
    let (mut w, area) = world();
    let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let here = creature(&mut w, area, 0, Vec3::ZERO);
    let there = creature(&mut w, other_area, 0, Vec3::ZERO);
    join_team(&mut w, there, 7);
    join_team(&mut w, here, 7);
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [here]);
}

/// `CCArea::AddObjectToTeam` (0x00687980) works on the area it is called on. `CCObject::SetLocation` (0x00696F90)
/// calls it on the new area (0x0069703B) after `RemoveFromArea` (0x00697060) has removed the object from the old
/// area's team (0x00697083): an object moved in joins this area's team behind the members already there.
#[test]
fn add_object_to_team_0x00687980_set_location_joins_the_new_areas_team_last() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let here = creature(&mut w, area, 0, Vec3::ZERO);
    let mover = creature(&mut w, other, 0, Vec3::ZERO);
    join_team(&mut w, mover, 4);
    join_team(&mut w, here, 4);
    assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [here]);
    crate::game::commands::script_commands::class_set_location(
        &mut crate::scripting::delivery::functions(&mut w).game,
        mover,
        area,
        Vec3::ZERO,
        crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [here, mover]);
}

/// GETTEAM (0x0066E570) run by the hero with `args` arguments over `cells` (the first on top) above [`BENEATH`]:
/// the stack it leaves, none where the run failed. One object array is pushed on every path, the empty one where
/// nothing is found (0x0066E6A3, 0x0066E6BD).
fn get_team(w: &mut World, cells: &[Value], args: u8) -> Option<Vec<Value>> {
    over(w, GET_TEAM, args, cells)
}

/// The array of `ids` as GETTEAM pushes it, above [`BENEATH`].
fn objects(ids: &[u32]) -> Vec<Value> {
    vec![I(BENEATH), Value::array(OBJECTS, ids.iter().map(|&o| O(o)).collect())]
}

/// 0x0066E5C9-0x0066E5D6: with one argument only the team is popped, the type staying the creature's (6,
/// 0x0066E5CE): the cell beneath stays and a placeable of the team is not listed.
#[test]
fn get_team_0x0066e570_one_argument_pops_the_team_alone_and_lists_creatures() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    join_team(&mut w, p, 7);
    join_team(&mut w, c, 7);
    let got = get_team(&mut w, &[I(7), I(99)], 1).unwrap();
    let mut want = objects(&[c]);
    want.insert(1, I(99));
    assert_eq!(got, want);
}

/// 0x0066E5EC-0x0066E610: a popped mask becomes the type truncate(ln(mask) / ln(2)) + 1, its highest set bit's, so
/// a mask with a lower bit added asks for the same type as its highest bit alone.
#[test]
fn get_team_0x0066e570_a_combined_mask_asks_for_its_highest_type() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    join_team(&mut w, c, 7);
    join_team(&mut w, p, 7);
    let (creature_bit, placeable_bit) = (ObjectType::Creature.bit(), ObjectType::Placeable.bit());
    let (high, low) = if placeable_bit > creature_bit { (p, c) } else { (c, p) };
    let both = creature_bit | placeable_bit;
    assert_eq!(get_team(&mut w, &[I(7), I(both)], 2), Some(objects(&[high])));
    let low_bit = creature_bit.min(placeable_bit);
    assert_eq!(get_team(&mut w, &[I(7), I(low_bit | 1)], 2), Some(objects(&[low])));
}

/// 0x0066E5F0-0x0066E608: the log of 0 or of a negative mask truncates to INT_MIN, a type nothing has: empty.
#[test]
fn get_team_0x0066e570_a_mask_of_zero_or_less_lists_nothing() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    join_team(&mut w, c, 7);
    for mask in [0, -1, i32::MIN] {
        assert_eq!(get_team(&mut w, &[I(7), I(mask)], 2), Some(objects(&[])), "{mask}");
    }
}

/// 0x0066E618: team -1 is not looked up: the empty array, though an object never given a team holds -1.
#[test]
fn get_team_0x0066e570_team_minus_one_lists_nothing() {
    let (mut w, area) = world();
    let _never_joined = creature(&mut w, area, 0, Vec3::ZERO);
    let creature_bit = ObjectType::Creature.bit();
    assert_eq!(get_team(&mut w, &[I(-1), I(creature_bit)], 2), Some(objects(&[])));
    assert_eq!(get_team(&mut w, &[I(-1)], 1), Some(objects(&[])));
}

/// 0x0066E631: the area searched is the module's current one, the controlled creature's, not the caller's: moving
/// the controlled creature moves the list with it.
#[test]
fn get_team_0x0066e570_lists_the_current_areas_team() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let here = creature(&mut w, area, 0, Vec3::ZERO);
    let there = creature(&mut w, other, 0, Vec3::ZERO);
    join_team(&mut w, here, 7);
    join_team(&mut w, there, 7);
    let controlled = crate::game::party::selection::controlled(w.party_state());
    assert_eq!(crate::game::party::selection::current_area(&w), Some(area));
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [here]);
    w.put_in_area(controlled, other);
    assert_eq!(crate::game::party::selection::current_area(&w), Some(other));
    assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [there]);
}

/// 0x0066E5AF, 0x0066E5EA: a team or a type that is not an int fails the command (-639) and pushes nothing.
#[test]
fn get_team_0x0066e570_fails_without_ints() {
    let (mut w, _) = world();
    assert!(get_team(&mut w, &[F(7.0)], 1).is_none());
    assert!(get_team(&mut w, &[I(7), F(32.0)], 2).is_none());
}
