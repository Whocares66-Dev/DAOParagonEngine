//! GetClusterCenter (0x00671980) selects a cluster from the area creature tree for an ability.

use super::{location_of, run};
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::commands::names::GET_CLUSTER_CENTER;
use crate::scripting::machine::Op;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::area::creature_tree::rebuild_creature_trees;
use crate::world::state::object::ObjectType;

/// Fixture: the creator's perception range, its template's load's (ranges.gda's PrimaryRange at class 9 as the game
/// ships it), which the cluster's candidates are met within.
const CREATOR_RANGE: f32 = 30.0;

/// abi_base's area for one ability (10), a circle of radius 3 (AOE_Param1).
const AREAS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(1, "AOE_Idx", 10, 0), (1, "AOE_Type", 10, 0)],
    floats: &[(1, "AOE_Param1", 10, 3.0)],
    ..crate::test_support::Tables::NONE
};

/// Crowd Control preset row 4 targets two enemies with Mass Paralysis.
/// rules_core checks for a creature within five metres of the proposed centre.
#[test]
fn mass_paralysis_targets_the_enemies_even_with_an_ally_between_them() {
    use super::{int, object, run_with};
    use crate::scripting::commands::names::GET_NEAREST_OBJECT_TO_LOCATION;
    use crate::test_support::call;

    const MASS_PARALYSIS: i32 = 11110;
    let tables = crate::test_support::TableRows::default()
        .int(1, "AOE_Idx", MASS_PARALYSIS, 0)
        .int(1, "AOE_Type", MASS_PARALYSIS, 1)
        .float(1, "AOE_Param1", MASS_PARALYSIS, 8.0);
    let places = [
        (Vec3::new(18.0, 0.0, 0.0), 1),
        (Vec3::new(19.0, 1.0, 0.0), 0),
        (Vec3::new(20.0, 0.0, 0.0), 1),
        (Vec3::new(50.0, 0.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let result = run_with(
        &mut world,
        Some(&tables),
        me,
        vec![
            int(0),
            int(0),
            int(2),
            int(MASS_PARALYSIS),
            object(me),
            Op::Action {
                command: GET_CLUSTER_CENTER,
                args: 5,
            },
        ],
    );
    let at = location_of(&result[0]);
    assert_eq!(at.area, area);
    let nearest = call(
        &mut world,
        me,
        GET_NEAREST_OBJECT_TO_LOCATION,
        &[result[0].clone(), Value::Int(ObjectType::Creature.bit()), Value::Int(1)],
    );
    let [Value::Array(_, ids)] = &nearest[..] else {
        panic!("{nearest:?}")
    };
    let Some(Value::Object(id)) = ids.get(0) else {
        panic!("{ids:?}")
    };
    let distance = at.position.distance(world.place(id).unwrap().position);
    assert!(distance <= 5.0, "target {:?} misses by {distance} m", at.position);
    assert_eq!(at.position, Vec3::new(19.0, 0.0, 0.0));
}

/// Four creatures lined up on X. A split choosing different IDs on the two
/// axes used to report the only hostile twice and omit one of the allies.
#[test]
fn a_single_enemy_in_a_line_does_not_qualify_as_two_targets() {
    let places = [
        (Vec3::new(0.0, -6.0, 0.0), 1),
        (Vec3::new(0.0, -2.0, 0.0), 0),
        (Vec3::new(0.0, -4.0, 0.0), 0),
    ];
    let (mut world, _, me, _) = cluster_world(&places, true);
    assert_no_cluster(cluster_with(&mut world, &AREAS, me, 2, 0));
}

/// The enemies share a tree branch, but only the first is in a room the caster sees.
/// SpatialQueryNode (0x00685B50) tests each leaf against the query mask.
#[test]
fn a_hostile_in_an_unseen_room_cannot_complete_a_cluster() {
    use crate::world::game::Data;
    use crate::world::rooms::RoomMask;

    struct Rooms {
        hidden: u32,
    }
    impl Data for Rooms {
        fn room_masks(&self, _: &World, id: u32) -> crate::world::rooms::RoomMasks {
            let own = RoomMask(if id == self.hidden { 2 } else { 1 });
            crate::world::rooms::RoomMasks { own, seen: own }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            AREAS.m2da_float(table, column, row, file)
        }
    }

    let places = [(Vec3::new(18.0, 0.0, 0.0), 1), (Vec3::new(20.0, 0.0, 0.0), 1)];
    let (mut world, area, me, ids) = cluster_world(&places, true);
    let rooms = Rooms { hidden: ids[1] };
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|w, id| rooms.room_masks(w, id).seen);
    assert_no_cluster(cluster_with(&mut world, &rooms, me, 2, 0));
    let one = cluster_with(&mut world, &rooms, me, 1, 0);
    assert_eq!((one.area, one.position), (area, places[0].0));
}

/// The first leaf can be a hostile even when the caster is in the tree.
/// Only that hostile is within the clustering radius of both other enemies.
#[test]
fn the_first_creature_can_seed_the_best_cluster() {
    let places = [
        (Vec3::new(-4.0, 0.0, 0.0), 1),
        (Vec3::new(6.0, 4.0, 0.0), 1),
        (Vec3::new(5.0, -13.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &aoe(0, 1, 8.0, 0.0), me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(7.0 / 3.0, -3.0, 0.0)));
}

#[test]
fn the_cluster_of_enemies_an_area_takes() {
    let places = [
        (Vec3::new(10.0, 0.0, 0.0), 1),
        (Vec3::new(10.5, 1.0, 0.0), 0),
        (Vec3::new(11.0, 0.0, 0.0), 1),
        (Vec3::new(50.0, 0.0, 0.0), 1), // outside the perception range
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let cluster = |world: &mut World, size, fail| cluster_with(world, &AREAS, me, size, fail);
    // The ally counts toward the refusal chance but contributes no position.
    let l = cluster(&mut world, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(10.5, 0.0, 0.0)));
    // Three enemies wanted: none.
    assert_eq!(cluster(&mut world, 3, 0).area, OBJECT_INVALID);
    // An ally with a fail chance of 100: always refused.
    assert_eq!(cluster(&mut world, 2, 100).area, OBJECT_INVALID);
}

/// The cluster centre is where the most enemies stand within the ability's radius, however far or near it is, and
/// the creator's own spot (the first the area's tree meets) is never the answer (`GetClusterCenter` 0x00671980).
#[test]
fn the_cluster_centre_is_where_the_most_enemies_stand() {
    let places = [
        (Vec3::new(5.0, 0.0, 0.0), 1),
        (Vec3::new(5.0, 20.0, 0.0), 1),
        (Vec3::new(5.0, 21.0, 0.0), 1),
        (Vec3::new(6.0, 20.5, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    // The nearby enemy also qualifies for a minimum of one, but scores lower.
    for minimum in [1, 2] {
        let l = cluster_with(&mut world, &AREAS, me, minimum, 0);
        assert_eq!((l.area, l.position), (area, Vec3::new(5.333_333_5, 20.5, 0.0)));
    }
    assert_no_cluster(cluster_with(&mut world, &AREAS, me, 4, 0));
}

/// The candidates are the area's creature tree as the frame's rebuild left it (`GetClusterCenter` 0x00671980 asks
/// `CCArea::SpatialQuerySphere` 0x00686F70): a creature in no room is not in it, one made since the rebuild is not
/// met until the next, and a stealthed enemy counts only within its StealthRadius of the creator.
#[test]
fn the_cluster_asks_the_trees_of_the_frame_not_the_creatures_as_they_stand() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.creature_data_mut(me).perception.set_range(CREATOR_RANGE);
    world.standing_mut(me).unwrap().allegiance.group = 0;
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state_mut().selection.put(&[me]);
    let enemy = |world: &mut World, at: Vec3| {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.standing_mut(o).unwrap().allegiance.group = 1;
        o
    };
    let cluster = |world: &mut World| cluster_with(world, &AREAS, me, 2, 0).area != OBJECT_INVALID;
    let a = enemy(&mut world, Vec3::new(10.0, 0.0, 0.0));
    let b = enemy(&mut world, Vec3::new(10.5, 0.5, 0.0));
    // Before any rebuild there is no tree to ask; after one the pair is a cluster.
    assert!(!cluster(&mut world));
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    assert!(cluster(&mut world));
    // One made since is not in the tree, so a third enemy changes nothing. One killed since is met as
    // it was but joins no cluster.
    let c = enemy(&mut world, Vec3::new(11.0, 0.0, 0.0));
    assert_eq!(
        cluster_with(&mut world, &AREAS, me, 3, 0).area,
        OBJECT_INVALID,
        "c was added after the rebuild"
    );
    world.set_dead_for_test(c, true);
    assert!(cluster(&mut world));
    world.set_dead_for_test(a, true);
    assert!(!cluster(&mut world), "with a dead the pair is one");
    // A creature in no room (the host's view of itself false) is built into no tree.
    world.set_dead_for_test(a, false);
    rebuild_creature_trees(&mut world, &|_, id, _| id != b, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
    assert!(!cluster(&mut world), "b is in no room");
    // A stealthed enemy counts only within its StealthRadius of the creator.
    for (x, visible) in [(2.0, true), (8.0, false)] {
        let pair = [(Vec3::new(x, 0.0, 0.0), 1), (Vec3::new(x + 0.5, 0.0, 0.0), 1)];
        let (mut world, area, me, ids) = cluster_world(&pair, true);
        for id in ids {
            world.creature_data_mut(id).concealment.stealth_mode = 1;
        }
        assert_eq!(
            cluster_with(&mut world, &AREAS, me, 2, 0).area == area,
            visible,
            "x {x}"
        );
    }
}

/// abi_base's row 10 (AOE_Idx, AOE_Type, AOE_Param1) as given, and persistent.gda's (96) Radius at the row AOE_Idx
/// names.
fn aoe(index: i32, kind: i32, param1: f32, radius: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .int(1, "AOE_Idx", 10, index)
        .int(1, "AOE_Type", 10, kind)
        .float(1, "AOE_Param1", 10, param1)
        .float(96, "Radius", index, radius)
}

/// An ability of AOE_Param1 `r`, no AOE_Idx, AOE_Type 0.
fn param1(r: f32) -> crate::test_support::TableRows {
    aoe(0, 0, r, 0.0)
}

/// An area with the creator (group 0, the controlled creature) at its origin and a creature at each of `places`
/// (position, group), the area's tree rebuilt with the creator in it or not.
/// Returns the world, the area, the creator and the creatures in insertion order.
fn cluster_world(places: &[(Vec3, i32)], creator_in_tree: bool) -> (World, u32, u32, Vec<u32>) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.creature_data_mut(me).perception.set_range(CREATOR_RANGE);
    world.standing_mut(me).unwrap().allegiance.group = 0;
    world.party_state_mut().selection.put(&[me]);
    let ids: Vec<u32> = places
        .iter()
        .map(|&(at, group)| {
            let o = world.add(ObjectType::Creature, "c", "c", area, at);
            world.standing_mut(o).unwrap().allegiance.group = group;
            o
        })
        .collect();
    rebuild_creature_trees(&mut world, &move |_, id, _| creator_in_tree || id != me, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
    (world, area, me, ids)
}

/// `GetClusterCenter` for the creator, ability 10 with `data`'s area, `size` enemies at least and `fail` per ally.
fn cluster_with(world: &mut World, data: &dyn crate::world::game::Data, me: u32, size: i32, fail: i32) -> Location {
    crate::world::objects::shapes::cluster_center(world, data, me, 10, size, fail)
}

/// CScriptLocation (0x007ABD00) starts with an invalid area and zero position.
/// Its orientation is checked separately for both success and failure.
fn assert_no_cluster(l: Location) {
    assert_eq!((l.area, l.position), (OBJECT_INVALID, Vec3::ZERO));
}

/// GetClusterCenter (0x00671980) writes only the area and position of its result.
/// GetOrientationFromLocation (0x0065B7B0) must still read the zero vector from 0x007ABD00.
#[test]
fn get_cluster_center_preserves_the_default_zero_orientation() {
    use crate::scripting::commands::names::{GET_FACING_FROM_LOCATION, GET_ORIENTATION_FROM_LOCATION};
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::test_support::call;

    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    for (minimum, expected_area) in [(1, area), (2, OBJECT_INVALID)] {
        let result = call(
            &mut world,
            me,
            GET_CLUSTER_CENTER,
            &[O(me), I(10), I(minimum), I(0), I(0)],
        );
        assert_eq!(location_of(&result[0]).area, expected_area);
        // GetFacingFromLocation (0x0065B630) normalizes the zero vector to +X.
        let orientation = call(&mut world, me, GET_ORIENTATION_FROM_LOCATION, &result);
        let facing = call(&mut world, me, GET_FACING_FROM_LOCATION, &result);
        assert_eq!(
            (orientation, facing),
            (vec![F(0.0); 3], vec![F(-90.000_08)]),
            "minimum {minimum}"
        );
    }
}

/// `GetClusterCenter` (0x00671980) pops the creator, the ability, the size, the ally fail and a fifth int it never
/// reads, and pushes one location: the value under the five stays.
#[test]
fn get_cluster_center_pops_five_and_pushes_one_location() {
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    // No tables: the radius is 0, so the enemy is a cluster of one.
    let args = [
        Value::Object(me),
        Value::Int(10),
        Value::Int(1),
        Value::Int(0),
        Value::Int(1),
    ];
    let mut ops = vec![Op::Const(Value::Int(7))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: GET_CLUSTER_CENTER,
        args: 5,
    });
    let stack = run(&mut world, me, ops);
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0], Value::Int(7));
    let l = location_of(&stack[1]);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
}

/// A creator that is no creature (0x005D58C0 finds creatures only) or that has no area (0x00695180) gets the default
/// location, area invalid.
#[test]
fn no_creature_or_no_area_gets_the_default_location() {
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_no_cluster(cluster_with(&mut world, &AREAS, p, 1, 0));
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0).area, area);
    world.put_in_area(me, 9_999);
    assert_no_cluster(cluster_with(&mut world, &AREAS, me, 1, 0));
}

/// The candidates are those the tree's walk meets within the creator's perception range (the boundary in), and a
/// stealthed one only within its StealthRadius of the creator (0x00671C30: kept when the distance is not above it).
#[test]
fn the_candidates_are_within_the_perception_range_and_a_stealthed_one_within_its_stealth_radius() {
    // (15, 20) and (18, 24): 25 and 30 m from the creator, 5 m apart.
    let pair = [(Vec3::new(15.0, 20.0, 0.0), 1), (Vec3::new(18.0, 24.0, 0.0), 1)];
    let (mut world, area, me, _) = cluster_world(&pair, true);
    assert_eq!(cluster_with(&mut world, &param1(5.0), me, 2, 0).area, area);
    world.creature_data_mut(me).perception.set_range(29.0);
    assert_no_cluster(cluster_with(&mut world, &param1(5.0), me, 2, 0));

    // A stealthed enemy at its StealthRadius exactly, and a plain one beside it.
    let stealthed_at = |x: f32| {
        let (mut world, area, me, ids) =
            cluster_world(&[(Vec3::new(x, 0.0, 0.0), 1), (Vec3::new(3.5, 0.5, 0.0), 1)], true);
        world.creature_data_mut(ids[0]).concealment.stealth_mode = 1;
        (cluster_with(&mut world, &param1(1.0), me, 2, 0).area, area)
    };
    // CCCreature::InitMembers (0x006B4070) sets the stealth radius to 3 m.
    let (found, area) = stealthed_at(3.0);
    assert_eq!(found, area);
    let (found, _) = stealthed_at(3.01);
    assert_eq!(found, OBJECT_INVALID);
}

/// The radius is abi_base's AOE_Param1 where AOE_Idx is 0, else persistent.gda's Radius at AOE_Idx (0x00671B0E),
/// doubled for an AOE_Type of 1 (0x00671B6F); a pair 5 m apart is one cluster only within a radius of 5 or more.
#[test]
fn the_radius_is_the_abilitys_area() {
    let pair = [(Vec3::new(6.0, 8.0, 0.0), 1), (Vec3::new(9.0, 12.0, 0.0), 1)];
    let found = |data: &crate::test_support::TableRows| {
        let (mut world, area, me, _) = cluster_world(&pair, true);
        cluster_with(&mut world, data, me, 2, 0).area == area
    };
    assert!(!found(&param1(4.0)));
    assert!(found(&param1(5.0)));
    assert!(found(&aoe(0, 1, 2.5, 0.0)));
    assert!(found(&aoe(7, 0, 1.0, 5.0)));
    assert!(!found(&aoe(7, 0, 5.0, 4.0)));
}

/// Only a living hostile candidate seeds a cluster (0x00671D64, slot 0x1D0 at 0x00671D76), and one dead now joins none
/// (0x00671DF8), though the tree met it alive.
#[test]
fn only_a_living_hostile_seeds_and_the_dead_join_none() {
    // Two allies: no seed, so not even a size of 0 finds a cluster.
    let (mut world, _, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 0), (Vec3::new(6.0, 6.0, 0.0), 0)], true);
    assert_no_cluster(cluster_with(&mut world, &AREAS, me, 0, 0));
    // Two enemies; the second killed after the rebuild.
    let (mut world, area, me, ids) =
        cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0).area, area);
    world.set_dead_for_test(ids[1], true);
    assert_no_cluster(cluster_with(&mut world, &AREAS, me, 2, 0));
    let l = cluster_with(&mut world, &AREAS, me, 1, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
}

/// A candidate joins at a distance not above the radius (5 m apart joins at a radius of 5, in
/// `the_radius_is_the_abilitys_area`); with a NaN radius nothing joins, the seed itself not (0x00671E95 is out on
/// unordered), so a cluster has no member: none for a size of 1, and for a size of 0 one of no enemies, whose centre is
/// 0/0 (0x006720C2).
#[test]
fn a_nan_radius_takes_no_member_not_even_the_seed() {
    let (mut world, _, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    assert_no_cluster(cluster_with(&mut world, &param1(f32::NAN), me, 1, 0));
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    let l = cluster_with(&mut world, &param1(f32::NAN), me, 0, 0);
    assert_eq!(l.area, area);
    assert!(l.position.to_array().iter().all(|c| c.is_nan()), "{:?}", l.position);
}

/// The hold test (0x00671EAD-0x00671F64): a member after the seed is held to the new candidate by its distance from the
/// seed, not from the candidate. S, then B and A within 5 m of S but 6.08 m from each other: S's cluster takes all
/// three.
#[test]
fn a_member_after_the_seed_holds_by_its_distance_from_the_seed() {
    let places = [
        (Vec3::new(10.0, 10.0, 0.0), 1),
        (Vec3::new(14.8, 10.5, 0.0), 1),
        (Vec3::new(10.5, 14.8, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &param1(5.0), me, 3, 0);
    assert_eq!(l.area, area);
    assert_eq!(l.position, Vec3::new(11.766_666, 11.766_666, 0.0));
}

/// The score is enemies less allies (0x00671FF5), the best the highest, a tie to the later cluster (`JL` at
/// 0x00671FFD).
#[test]
fn the_score_is_enemies_less_allies_and_a_tie_goes_to_the_later() {
    // Three enemies and two allies together (score 1), then a pair of enemies (score 2): the pair, though it has fewer.
    let mut places: Vec<(Vec3, i32)> = [5.0f32, 5.4, 5.8, 6.2, 6.6]
        .iter()
        .zip([1, 0, 1, 0, 1])
        .map(|(&x, g)| (Vec3::new(x, x, 0.0), g))
        .collect();
    places.extend([(Vec3::new(12.0, 12.0, 0.0), 1), (Vec3::new(13.0, 13.0, 0.0), 1)]);
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(12.5, 12.5, 0.0)));
    // Two pairs of enemies, each of score 2: the later.
    let pairs = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(6.0, 6.0, 0.0), 1),
        (Vec3::new(12.0, 12.0, 0.0), 1),
        (Vec3::new(13.0, 13.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&pairs, true);
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(12.5, 12.5, 0.0)));
}

/// A cluster that would be best draws `Random(100)` (0x00671FFF) and is refused when the draw is below allies * ally
/// fail, the product wrapping (`IMUL` 0x0067200B).
#[test]
fn an_ally_refuses_a_cluster_when_the_draw_is_below_allies_times_the_fail() {
    // One enemy and one ally beside it: one cluster, one draw.
    let one = [(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 0)];
    let (world, ..) = cluster_world(&one, true);
    let mut random = *world.random();
    let draw = random.below(100);
    let found = |fail: i32| {
        let (mut world, area, me, _) = cluster_world(&one, true);
        cluster_with(&mut world, &AREAS, me, 1, fail).area == area
    };
    assert!(found(draw));
    assert!(!found(draw + 1));
    // Two allies: 2 * 2^30 wraps to i32::MIN, below every draw; one less is above every draw.
    let two = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(5.5, 5.5, 0.0), 0),
        (Vec3::new(6.0, 6.0, 0.0), 0),
    ];
    let found = |fail: i32| {
        let (mut world, area, me, _) = cluster_world(&two, true);
        cluster_with(&mut world, &AREAS, me, 1, fail).area == area
    };
    assert!(found(1 << 30));
    assert!(!found((1 << 30) - 1));
}

/// A valid winning seed is kept even when the creator is absent from the tree.
#[test]
fn only_a_missing_cluster_gives_the_default() {
    // E1 alone (score 1), then E2 with an ally (score 0): E1's is best.
    let places = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(9.0, 9.0, 0.0), 0),
        (Vec3::new(10.0, 10.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &AREAS, me, 1, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
    // Two enemies wanted: none.
    assert_no_cluster(cluster_with(&mut world, &AREAS, me, 2, 0));
    // The creator in no room is not in the tree, so E1 is the first candidate met.
    let (mut world, area, me, _) = cluster_world(&places, false);
    let l = cluster_with(&mut world, &AREAS, me, 1, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
}

/// Skipping the caster shifts the ally's member index. The enemies still set the centre.
#[test]
fn an_ally_between_enemies_does_not_replace_an_enemy_in_the_average() {
    let places = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(5.5, 5.5, 0.0), 0),
        (Vec3::new(6.0, 6.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.5, 5.5, 0.0)));
}

/// The only state it changes is the random stream: one draw for each cluster that reaches the ally test, an ally fail
/// of 0 too, and none where no cluster has the size.
#[test]
fn it_draws_once_for_each_cluster_that_reaches_the_ally_test() {
    let pair = [(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)];
    for (minimum, draws) in [(3, 0), (2, 2)] {
        let (mut world, _, me, ids) = cluster_world(&pair, true);
        let mut expected = *world.random();
        for _ in 0..draws {
            expected.below(100);
        }
        let location = cluster_with(&mut world, &AREAS, me, minimum, 0);
        if minimum == 3 {
            assert_no_cluster(location);
        }
        assert_eq!(world.random(), &expected, "minimum {minimum}");
        for (id, (position, _)) in ids.into_iter().zip(pair) {
            assert_eq!(world.place(id).unwrap().position, position);
        }
    }
}
