//! Creature-tree candidates and cluster selection for area abilities.

use super::{location_of, run};
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::commands::names::GET_CLUSTER_CENTER;
use crate::scripting::machine::Op;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::area::creature_tree::rebuild_creature_trees;
use crate::world::objects::shapes::STEALTH_RADIUS;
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

#[test]
fn the_cluster_of_enemies_an_area_takes() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.creature_data_mut(me).perception.set_range(CREATOR_RANGE);
    world.standing_mut(me).unwrap().allegiance.group = 0;
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state_mut().selection.put(&[me]);
    let mut add = |at: Vec3, group: i32| {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.standing_mut(o).unwrap().allegiance.group = group;
        o
    };
    add(Vec3::new(10.0, 0.0, 0.0), 1);
    add(Vec3::new(10.5, 1.0, 0.0), 0);
    add(Vec3::new(11.0, 0.0, 0.0), 1);
    // Far off and out of the perception range: no cluster of its own counts.
    add(Vec3::new(50.0, 0.0, 0.0), 1);
    let cluster = |world: &mut World, size: i32, fail: i32| {
        rebuild_creature_trees(world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&AREAS);
        crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), me, 10, size, fail)
    };
    // Two enemies and an ally between them; no ally fails it. The tree's walk meets me, (10, 0), (11, 0), then the ally
    // (10.5, 1): the best cluster (the later seed's, a tie) has the three in that order, its ally flag set at candidate
    // index 3, so its three slots are all summed (0x00672085) and divided by its two enemies (0x006720C2).
    let l = cluster(&mut world, 2, 0);
    assert_eq!((l.area, l.position, l.facing), (area, Vec3::new(15.75, 0.5, 0.0), 0.0));
    // Three enemies wanted: none.
    assert_eq!(cluster(&mut world, 3, 0).area, OBJECT_INVALID);
    // An ally with a fail chance of 100: always refused.
    assert_eq!(cluster(&mut world, 2, 100).area, OBJECT_INVALID);
    // A placeable asks for none.
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&AREAS);
    assert_eq!(
        crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), p, 10, 1, 0).area,
        OBJECT_INVALID
    );
}

/// The cluster centre is where the most enemies stand within the ability's radius, however far or near it is, and
/// the creator's own spot (the first the area's tree meets) is never the answer (`GetClusterCenter` 0x00671980).
#[test]
fn the_cluster_centre_is_where_the_most_enemies_stand() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.creature_data_mut(me).perception.set_range(CREATOR_RANGE);
    world.standing_mut(me).unwrap().allegiance.group = 0;
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state_mut().selection.put(&[me]);
    for at in [
        Vec3::new(5.0, 0.0, 0.0),
        Vec3::new(5.0, 20.0, 0.0),
        Vec3::new(5.0, 21.0, 0.0),
        Vec3::new(6.0, 20.5, 0.0),
    ] {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.standing_mut(o).unwrap().allegiance.group = 1;
    }
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&AREAS);
    let l = crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), me, 10, 2, 0);
    assert_eq!(l.area, area);
    assert!(
        l.position.y > 19.0,
        "the three together, not the lone one near: {:?}",
        l.position
    );
    // Four wanted: the lone one is no cluster and the three are too few.
    assert_eq!(
        crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), me, 10, 4, 0).area,
        OBJECT_INVALID
    );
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
    let cluster = |world: &mut World| {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&AREAS);
        crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), me, 10, 2, 0).area
            != OBJECT_INVALID
    };
    let a = enemy(&mut world, Vec3::new(10.0, 0.0, 0.0));
    let b = enemy(&mut world, Vec3::new(10.5, 0.5, 0.0));
    // Before any rebuild there is no tree to ask; after one the pair is a cluster.
    assert!(!cluster(&mut world));
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    assert!(cluster(&mut world));
    // One made since is not in the tree, so a third enemy (made dead too) changes nothing; one killed since is met as
    // it was but joins no cluster.
    let c = enemy(&mut world, Vec3::new(11.0, 0.0, 0.0));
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
    let stealthy = |at: Vec3| {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        world.creature_data_mut(me).perception.set_range(CREATOR_RANGE);
        world.standing_mut(me).unwrap().allegiance.group = 0;
        world.party_state_mut().selection.put(&[me]);
        for at in [at, Vec3::new(at.x + 0.5, at.y, at.z)] {
            let o = world.add(ObjectType::Creature, "c", "c", area, at);
            world.standing_mut(o).unwrap().allegiance.group = 1;
            world.creature_data_mut(o).concealment.stealth_mode = 1;
        }
        rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&AREAS);
        crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), me, 10, 2, 0).area
            != OBJECT_INVALID
    };
    assert!(stealthy(Vec3::new(2.0, 0.0, 0.0)), "a pair within the radius is seen");
    assert!(!stealthy(Vec3::new(8.0, 0.0, 0.0)), "beyond the radius they are not");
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
/// (position, group), the area's tree rebuilt with the creator in it or not. Each test's places rise on x and y from
/// the origin, so the walk from the creator meets them in `places`' order after the creator (checked here). Returns the
/// world, the area, the creator and the creatures in `places`' order.
fn cluster_world(places: &[(Vec3, i32)], creator_in_tree: bool) -> (World, u32, u32, Vec<u32>) {
    use crate::world::area::creature_tree::creatures_near;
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
    let within = |&&o: &&u32| {
        let p = world.place(o).unwrap().position;
        p.x * p.x + p.y * p.y + p.z * p.z <= CREATOR_RANGE * CREATOR_RANGE
    };
    let walk: Vec<u32> = creator_in_tree
        .then_some(me)
        .iter()
        .chain(ids.iter().filter(within))
        .copied()
        .collect();
    assert_eq!(
        creatures_near(
            &world,
            area,
            crate::world::rooms::RoomMask::ALL,
            Vec3::ZERO,
            CREATOR_RANGE
        ),
        walk
    );
    (world, area, me, ids)
}

/// `GetClusterCenter` for the creator, ability 10 with `data`'s area, `size` enemies at least and `fail` per ally.
fn cluster_with(world: &mut World, data: &dyn crate::world::game::Data, me: u32, size: i32, fail: i32) -> Location {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(data);
    crate::world::objects::shapes::cluster_center(f.game.world, f.game.tables(), me, 10, size, fail)
}

/// The default location the exe pushes when it finds no cluster (the CScriptLocation constructor 0x007ABD00: area -1).
fn no_cluster() -> Location {
    Location {
        area: OBJECT_INVALID,
        ..Location::default()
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
    assert_eq!((l.area, l.position, l.facing), (area, Vec3::new(5.0, 5.0, 0.0), 0.0));
}

/// A creator that is no creature (0x005D58C0 finds creatures only) or that has no area (0x00695180) gets the default
/// location, area invalid.
#[test]
fn no_creature_or_no_area_gets_the_default_location() {
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(cluster_with(&mut world, &AREAS, p, 1, 0), no_cluster());
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0).area, area);
    world.put_in_area(me, 9_999);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0), no_cluster());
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
    assert_eq!(cluster_with(&mut world, &param1(5.0), me, 2, 0), no_cluster());

    // A stealthed enemy at its StealthRadius exactly, and a plain one beside it.
    let stealthed_at = |x: f32| {
        let (mut world, area, me, ids) =
            cluster_world(&[(Vec3::new(x, 0.0, 0.0), 1), (Vec3::new(3.5, 0.5, 0.0), 1)], true);
        world.creature_data_mut(ids[0]).concealment.stealth_mode = 1;
        (cluster_with(&mut world, &param1(1.0), me, 2, 0).area, area)
    };
    let (found, area) = stealthed_at(STEALTH_RADIUS);
    assert_eq!(found, area);
    let (found, _) = stealthed_at(3.01);
    assert_eq!(found, OBJECT_INVALID);
}

/// `CCCreature::InitMembers` (0x006B4070): a creature's StealthRadius (+0x7F4) is the float at 0x00AE7130 (0x006B4532),
/// 3.0.
#[test]
fn init_members_0x006b4070_gives_a_stealth_radius_of_3() {
    assert_eq!(STEALTH_RADIUS, 3.0);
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
    assert_eq!(cluster_with(&mut world, &AREAS, me, 0, 0), no_cluster());
    // Two enemies; the second killed after the rebuild.
    let (mut world, area, me, ids) =
        cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0).area, area);
    world.set_dead_for_test(ids[1], true);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0), no_cluster());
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
    assert_eq!(cluster_with(&mut world, &param1(f32::NAN), me, 1, 0), no_cluster());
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
    assert_eq!(
        l.position,
        Vec3::new((10.0f32 + 14.8 + 10.5) / 3.0, (10.0f32 + 10.5 + 14.8) / 3.0, 0.0)
    );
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
    let (mut twin, ..) = cluster_world(&one, true);
    let draw = twin.random_below(100);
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

/// No best cluster, or a best seeded by the first candidate the walk met (`JLE` at 0x00672048), gives the default
/// location.
#[test]
fn no_best_or_a_best_seeded_by_the_first_candidate_gives_the_default() {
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
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0), no_cluster());
    // The creator in no room is not in the tree, so E1 is the first candidate met.
    let (mut world, _, me, _) = cluster_world(&places, false);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0), no_cluster());
}

/// The centre sums the best cluster's members by slot, leaving out the slot whose index is an ally member's candidate
/// index (the flags set at 0x00671FC8, read at 0x00672085), and divides by its enemies (0x006720C2): E1, the ally A and
/// E2 (candidates 1 to 3) sum slots 0 and 1, E1 and A, over 2.
#[test]
fn the_centre_sums_by_slot_leaving_out_ally_candidate_indices_over_the_enemies() {
    let places = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(5.5, 5.5, 0.0), 0),
        (Vec3::new(6.0, 6.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
    assert_eq!((l.area, l.position, l.facing), (area, Vec3::new(5.25, 5.25, 0.0), 0.0));
}

/// The only state it changes is the random stream: one draw for each cluster that reaches the ally test, an ally fail
/// of 0 too, and none where no cluster has the size.
#[test]
fn it_draws_once_for_each_cluster_that_reaches_the_ally_test() {
    let pair = [(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)];
    let (mut twin, ..) = cluster_world(&pair, true);
    let draws: Vec<i32> = (0..3).map(|_| twin.random_below(100)).collect();
    let (mut world, _, me, ids) = cluster_world(&pair, true);
    let before: Vec<_> = ids.iter().map(|&o| world.place(o).unwrap().position).collect();
    assert_eq!(cluster_with(&mut world, &AREAS, me, 3, 0), no_cluster());
    assert_eq!(world.random_below(100), draws[0]);
    let (mut world, _, me, ids) = cluster_world(&pair, true);
    cluster_with(&mut world, &AREAS, me, 2, 0);
    assert_eq!(world.random_below(100), draws[2]);
    let after: Vec<_> = ids.iter().map(|&o| world.place(o).unwrap().position).collect();
    assert_eq!(before, after);
}
