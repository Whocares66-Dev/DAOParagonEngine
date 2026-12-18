//! The area's creature tree, which the sphere queries answer from: which area's is built, which creatures it holds and
//! meets, in what order, within which rooms; and the rooms' masks it is built with.

use super::*;
use crate::world::rooms::RoomMask;

/// When a sphere query asks the controlled creature's area's tree, the area shall answer from the frame's tree, each
/// creature measured where it stands now, and never meet one that left the area since. [`CCArea:: RebuildCreatureTree`
/// 0x00686C10, `KDCreatureTree` 0x00685B50, `RemoveCreature` 0x0067B4F0]
#[test]
fn a_sphere_query_measures_each_creature_where_it_stands_now_and_never_meets_one_that_left() {
    let (mut w, hero, a, b) = two_areas();
    let walker = alive_in(&mut w, a, Vec3::ZERO);
    // Apart on both axes: `RemoveCreature` descends on the split, and a creature on a split's own coordinate goes left.
    let leaver = alive_in(&mut w, a, Vec3::new(1.0, 1.0, 0.0));
    stand_at(&mut w, hero, Vec3::new(100.0, 0.0, 0.0));
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    assert_eq!(met_by(&w, a, RoomMask::ALL, Vec3::ZERO, 5.0), [walker, leaver]);
    stand_at(&mut w, walker, Vec3::new(50.0, 0.0, 0.0));
    script_moves(&mut w, leaver, b, Vec3::ZERO);
    let met = met_by(&w, a, RoomMask::ALL, Vec3::ZERO, 5.0);
    assert!(met.is_empty(), "met {met:?}");
}

#[test]
fn a_creature_leaving_on_a_tied_split_is_removed_from_the_old_area() {
    let (mut w, _, here, there) = two_areas();
    alive_in(&mut w, here, Vec3::ZERO);
    let leaver = alive_in(&mut w, here, Vec3::Y);
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    assert_eq!(met_by(&w, here, RoomMask::ALL, Vec3::Y, 0.5), [leaver]);
    script_moves(&mut w, leaver, there, Vec3::Y);
    assert!(met_by(&w, here, RoomMask::ALL, Vec3::Y, 0.5).is_empty());
}

/// When the frame's creature trees are built, the area shall immediately build the controlled creature's area's alone,
/// every other area keeping the tree last built there with its flags. [`AIMaster::UpdateObjects` 0x0064B010 at
/// 0x0064B05F; `CCArea::RebuildCreatureTree` 0x00686C10, gated at 0x00686C31]
#[test]
fn only_the_controlled_creatures_area_has_its_tree_built() {
    let spot = Vec3::new(1.0, 0.0, 0.0);
    let (mut w, hero, here) = tree_area();
    let there = area(&mut w, "there");
    let near = alive_in(&mut w, here, spot);
    let far = alive_in(&mut w, there, spot);
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    assert_eq!(met_by(&w, here, RoomMask::ALL, spot, 5.0), [near]);
    assert!(
        met_by(&w, there, RoomMask::ALL, spot, 5.0).is_empty(),
        "no tree built there"
    );
    enter(&mut w, hero, there);
    active_byte(&mut w, near, false);
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    assert_eq!(met_by(&w, there, RoomMask::ALL, spot, 5.0), [far]);
    assert_eq!(
        met_by(&w, here, RoomMask::ALL, spot, 5.0),
        [near],
        "the old tree kept, its flags its build's"
    );
}

/// A row of what the tree is built from: what is done to the third creature, and whether it shapes the tree but is met.
struct BuiltIn {
    name: &'static str,
    dead: bool,
    active: bool,
    roomless: bool,
    order: [usize; 2],
}

/// When the creature tree is built, the area shall immediately build in every creature of the area in a room, dead or
/// inactive too, and leave out a creature in no room and any other object. [`CCArea::RebuildCreatureTree` 0x00686C10:
/// 0x00686CDA, 0x00686CDE, 0x00686CFC; `GetCreatureById` 0x005D58C0]
#[test]
fn the_tree_holds_every_creature_in_a_room_dead_or_inactive_too() {
    #[rustfmt::skip]
    let rows = [
        BuiltIn { name: "dead: built in", dead: true, active: true, roomless: false, order: [0, 1] },
        BuiltIn { name: "inactive: built in", dead: false, active: false, roomless: false, order: [0, 1] },
        BuiltIn { name: "in no room: left out", dead: false, active: true, roomless: true, order: [1, 0] },
    ];
    for row in rows {
        let (mut w, _, here) = tree_area();
        let at = [0.0, 2.0, 10.0].map(|x| alive_in(&mut w, here, Vec3::new(x, 0.0, 0.0)));
        dead_or_alive(&mut w, at[2], row.dead);
        active_byte(&mut w, at[2], row.active);
        let roomless: &[u32] = if row.roomless { &at[2..] } else { &[] };
        trees_built_with(&mut w, &|_| RoomMask::ALL, roomless);
        let met = met_by(&w, here, RoomMask::ALL, Vec3::new(1.5, 0.0, 0.0), 5.0);
        assert_eq!(
            met,
            row.order.map(|i| at[i]),
            "{}: the third shapes the walk or not",
            row.name
        );
    }
    let (mut w, _, here) = tree_area();
    let c = alive_in(&mut w, here, Vec3::new(1.0, 0.0, 0.0));
    let item = object(&mut w, here, ObjectType::Item, "i", Vec3::new(1.0, 0.0, 0.0));
    active_byte(&mut w, item, true);
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    assert_eq!(
        met_by(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0),
        [c],
        "an item is no creature"
    );
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[c]);
    assert!(
        met_by(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).is_empty(),
        "none in a room: no tree"
    );
}

/// A row of a creature's flags: dead and active at the build, then at the query, and whether the query meets it.
struct Flags {
    name: &'static str,
    built: (bool, bool),
    asked: (bool, bool),
    met: bool,
}

/// When a sphere query walks the tree, the area shall meet a creature only if it was alive and active at the last
/// build, whatever it is at the query. [`KDCreatureNode::SetCreature` 0x0067A2F0: +0x8 cleared 0x0067A2FA, bit 0
/// 0x0067A317, bit 2 0x0067A329; `SpatialQueryNode` 0x00685B50: 0x00685B84..0x00685B92]
#[test]
fn a_creature_is_met_only_if_alive_and_active_at_the_last_build() {
    #[rustfmt::skip]
    let rows = [
        Flags { name: "alive and active", built: (false, true), asked: (false, true), met: true },
        Flags { name: "dead at the build, revived since", built: (true, true), asked: (false, true), met: false },
        Flags { name: "inactive at the build", built: (false, false), asked: (false, true), met: false },
        Flags { name: "died since the build", built: (false, true), asked: (true, true), met: true },
        Flags { name: "deactivated since the build", built: (false, true), asked: (false, false), met: true },
    ];
    for row in rows {
        let (mut w, _, here) = tree_area();
        let c = alive_in(&mut w, here, Vec3::new(1.0, 0.0, 0.0));
        let set = |w: &mut World, (is_dead, active): (bool, bool)| {
            dead_or_alive(w, c, is_dead);
            active_byte(w, c, active);
        };
        set(&mut w, (true, false));
        trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
        set(&mut w, row.built);
        trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
        set(&mut w, row.asked);
        let expected = row.met.then_some(c).into_iter().collect::<Vec<_>>();
        assert_eq!(
            met_by(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0),
            expected,
            "{}",
            row.name
        );
    }
    let (mut w, _, here) = tree_area();
    let c = alive_in(&mut w, here, Vec3::new(1.0, 0.0, 0.0));
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    stand_at(&mut w, c, Vec3::new(40.0, 0.0, 0.0));
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    assert!(
        met_by(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).is_empty(),
        "built afresh: the old place gone"
    );
    assert_eq!(met_by(&w, here, RoomMask::ALL, Vec3::new(40.0, 0.0, 0.0), 5.0), [c]);
}

/// When a sphere query walks the tree, the area shall meet a creature at a distance at or below the radius, compared as
/// squares, and hand each query back only what it met. [`CCArea::SpatialQuerySphere` 0x00686F70: the radius squared at
/// 0x00686FBA, `_Tidy` 0x00682690; `SpatialQueryNode` 0x00685B50: 0x00685BD2]
#[test]
fn a_sphere_meets_a_creature_at_or_within_its_radius() {
    let (mut w, _, here) = tree_area();
    let c = alive_in(&mut w, here, Vec3::new(1.0, 0.0, 0.0));
    trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
    for (name, centre, radius, met) in [
        ("on the sphere", Vec3::new(3.0, 0.0, 0.0), 2.0, true),
        ("just past it", Vec3::new(3.0, 0.0, 0.0), 1.9, false),
        ("1.5 away", Vec3::new(2.5, 0.0, 0.0), 1.5, true),
        ("a second query far off", Vec3::new(50.0, 0.0, 0.0), 5.0, false),
    ] {
        let expected = met.then_some(c).into_iter().collect::<Vec<_>>();
        assert_eq!(met_by(&w, here, RoomMask::ALL, centre, radius), expected, "{name}");
    }
}

/// A row of a walk's order: the creatures' places in their join order, the sphere, and the order met.
struct Walk {
    name: &'static str,
    places: &'static [(f32, f32)],
    centre: (f32, f32),
    radius: f32,
    order: &'static [usize],
}

/// When a sphere query walks the tree, the area shall hand the creatures back in the walk's order: split on x at the
/// root and y below, the centre's side first, the far side only within the radius. [`SpatialQueryNode` 0x00685B50:
/// 0x00685C41, 0x00685C99; `BuildCreatureTreeNode` 0x00685D20; `SplitAtMiddle` 0x0067B6F0; `PartitionAt` 0x0067B580;
/// `LinkSorted` 0x0067A270; the join order kept for ties, 0x00686D3D]
#[test]
fn a_query_hands_the_creatures_back_in_the_trees_walk_order() {
    let below = (-100.0, -100.0);
    #[rustfmt::skip]
    let rows = [
        Walk { name: "past the split: right first", places: &[(0.0, 0.0), (10.0, 0.0), (4.0, 0.0)], centre: (6.0, 0.0), radius: 20.0, order: &[1, 0, 2] },
        Walk { name: "the far side beyond the radius", places: &[(0.0, 0.0), (10.0, 0.0), (4.0, 0.0)], centre: (9.0, 0.0), radius: 4.5, order: &[1] },
        Walk { name: "before the split: left first", places: &[(0.0, 0.0), (4.0, 0.0)], centre: (-1.0, 0.0), radius: 10.0, order: &[0, 1] },
        Walk { name: "the root on x", places: &[(0.0, 2.0), (2.0, 0.0)], centre: (1.5, 1.8), radius: 5.0, order: &[1, 0] },
        Walk { name: "x order at the root", places: &[(5.0, 0.0), (1.0, 9.0)], centre: below, radius: 1000.0, order: &[1, 0] },
        Walk { name: "y order below", places: &[(100.0, 5.0), (0.0, 10.0), (1.0, 0.0)], centre: below, radius: 1000.0, order: &[2, 1, 0] },
        Walk { name: "the chain to its last", places: &[(3.0, 3.0), (2.0, 2.0), (1.0, 1.0)], centre: below, radius: 1000.0, order: &[2, 1, 0] },
        Walk { name: "one creature", places: &[(1.0, 2.0)], centre: below, radius: 1000.0, order: &[0] },
    ];
    for row in rows {
        let (mut w, _, here) = tree_area();
        let ids: Vec<u32> = row
            .places
            .iter()
            .map(|&(x, y)| alive_in(&mut w, here, Vec3::new(x, y, 0.0)))
            .collect();
        trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
        let met = met_by(
            &w,
            here,
            RoomMask::ALL,
            Vec3::new(row.centre.0, row.centre.1, 0.0),
            row.radius,
        );
        let want: Vec<u32> = row.order.iter().map(|&i| ids[i]).collect();
        assert_eq!(met, want, "{}", row.name);
    }
}

/// With all x coordinates tied, both lists must send the same creature
/// to the left child of SplitAtMiddle (0x0067B6F0).
#[test]
fn rebuilding_a_tree_keeps_every_creature_once_on_split_ties() {
    let (mut w, _, area) = tree_area();
    let ids = [3.0, 0.0, 2.0, 1.0].map(|y| alive_in(&mut w, area, Vec3::new(0.0, y, 0.0)));
    for _ in 0..3 {
        trees_built_with(&mut w, &|_| RoomMask::ALL, &[]);
        assert_eq!(
            met_by(&w, area, RoomMask::ALL, Vec3::new(-1.0, -1.0, 0.0), 10.0),
            [ids[0], ids[1], ids[2], ids[3]],
        );
    }
}

/// A row of the rooms a query asks: each of the four creatures' rooms (0 hall, 1 cellar, 2 attic, none), the query's,
/// every room where it names none, and which it meets.
struct Rooms {
    name: &'static str,
    rooms: [Option<i32>; 4],
    query: &'static [i32],
    met: &'static [usize],
}

/// The tree prunes branches by their combined room masks. These are the candidates for
/// perception's scan.rs, where senses.view performs the separate check against each
/// creature's current room (SpatialQueryNode 0x00685B50, Intersects 0x0067A3C0).
/// [`IntersectsRoomMask` 0x0067A400 at 0x00685C10; `KDCreatureBranch::Set`
/// 0x0067F960: 0x0067F99D..0x0067F9D2; `GetNodeMasks` 0x0067E420: 0x0067E445, 0x0067E499, 0x0067E4AA]
#[test]
fn a_query_filters_branches_by_their_rooms_at_build_time() {
    #[rustfmt::skip]
    let rows = [
        Rooms { name: "the near pair in the hall", rooms: [Some(0), Some(0), Some(1), Some(1)], query: &[0], met: &[0, 1] },
        Rooms { name: "the far pair in the cellar", rooms: [Some(0), Some(0), Some(1), Some(1)], query: &[1], met: &[2, 3] },
        Rooms { name: "a room no one is in", rooms: [Some(0), Some(0), Some(1), Some(1)], query: &[2], met: &[] },
        Rooms { name: "both rooms", rooms: [Some(0), Some(0), Some(1), Some(1)], query: &[0, 1], met: &[0, 1, 2, 3] },
        Rooms { name: "the near pair split over two rooms", rooms: [Some(0), Some(1), Some(2), Some(2)], query: &[1], met: &[0, 1] },
        Rooms { name: "each its own, the last's", rooms: [Some(0), Some(1), Some(2), Some(3)], query: &[3], met: &[2, 3] },
        Rooms { name: "each its own, a room past them", rooms: [Some(0), Some(1), Some(2), Some(3)], query: &[4], met: &[] },
        Rooms { name: "the far pair in no room", rooms: [Some(0), Some(0), None, None], query: &[], met: &[0, 1] },
    ];
    for row in rows {
        let (mut w, _, here) = tree_area();
        let pairs = [(0.0, 0.0), (1.0, 1.0), (10.0, 0.0), (11.0, 1.0)];
        let ids = pairs.map(|(x, y)| alive_in(&mut w, here, Vec3::new(x, y, 0.0)));
        let room_of = |id: u32| {
            let k = ids.iter().position(|&c| c == id);
            k.and_then(|k| row.rooms[k]).map_or(RoomMask::default(), room_bit)
        };
        trees_built_with(&mut w, &room_of, &[]);
        let query = if row.query.is_empty() {
            RoomMask::ALL
        } else {
            RoomMask(row.query.iter().fold(0, |m, &r| m | room_bit(r).0))
        };
        let mut met = met_by(&w, here, query, Vec3::new(5.0, 0.0, 0.0), 100.0);
        met.sort_unstable();
        let want: Vec<u32> = row.met.iter().map(|&i| ids[i]).collect();
        assert_eq!(met, want, "{}", row.name);
    }
    let (mut w, _, here) = tree_area();
    let pairs = [(0.0, 0.0), (1.0, 1.0), (10.0, 0.0), (11.0, 1.0)];
    let ids = pairs.map(|(x, y)| alive_in(&mut w, here, Vec3::new(x, y, 0.0)));
    trees_built_with(&mut w, &|id| room_bit(if ids[..2].contains(&id) { 0 } else { 1 }), &[]);
    let mut hall = met_by(&w, here, room_bit(0), Vec3::new(5.0, 0.0, 0.0), 100.0);
    hall.sort_unstable();
    assert_eq!(hall, ids[..2]);
    trees_built_with(&mut w, &|_| room_bit(0), &[]);
    let mut rebuilt = met_by(&w, here, room_bit(0), Vec3::new(5.0, 0.0, 0.0), 100.0);
    rebuilt.sort_unstable();
    assert_eq!(rebuilt, ids);
    assert!(met_by(&w, here, room_bit(1), Vec3::new(5.0, 0.0, 0.0), 100.0).is_empty());
}

/// When a room's mask is made, the area shall immediately set exactly the room's bit of 128 for a room 0 to 127, the
/// object's own mask and the rooms it counts as in alike, and none for any other number. [`RoomMask::FromIndex`
/// 0x0067A440: 0x0067A446, 0x0067A45C, 0x0067A466, 0x0067A48C..0x0067A4AC, `__allshl` 0x008EA0B0; `RoomMask::SetOwn`
/// 0x0067B890: 0x0067B8BF, 0x0067B8C4..0x0067B8EE]
#[test]
fn a_rooms_mask_is_its_one_bit_of_128() {
    for (room, bits) in [
        (0, 1),
        (31, 0x8000_0000),
        (63, 0x8000_0000_0000_0000),
        (64, 0x0001_0000_0000_0000_0000),
        (127, 0x8000_0000_0000_0000_0000_0000_0000_0000),
        (-1, 0),
        (-2, 0),
        (-3, 0),
        (i32::MIN, 0),
        (128, 0),
        (200, 0),
        (i32::MAX, 0),
    ] {
        let expected = RoomMask(bits);
        assert_eq!(room_bit(room), expected, "room {room}");
        assert_eq!(RoomMask::set_own(room), (expected, expected), "room {room}");
    }
}

/// When two room masks are compared, the area shall answer that they meet only if they share a room in either half.
/// [`RoomMask::Intersects` 0x0067A3C0: 0x0067A3EC]
#[test]
fn two_masks_meet_only_on_a_shared_room() {
    let seen = RoomMask(room_bit(3).0 | room_bit(100).0);
    let halves = RoomMask(room_bit(0).0 | room_bit(64).0);
    for (name, a, b, meet) in [
        ("a shared low room", seen, room_bit(3), true),
        ("a shared high room", seen, room_bit(100), true),
        ("room 127 and every room", room_bit(127), RoomMask::ALL, true),
        ("none shared, low", halves, room_bit(1), false),
        ("none shared, high", halves, room_bit(65), false),
        ("63 and 64", room_bit(63), room_bit(64), false),
        ("empty and every room", RoomMask::default(), RoomMask::ALL, false),
        ("every room and empty", RoomMask::ALL, RoomMask::default(), false),
        ("empty and empty", RoomMask::default(), RoomMask::default(), false),
    ] {
        assert_eq!(a.intersects(b), meet, "{name}");
    }
}
