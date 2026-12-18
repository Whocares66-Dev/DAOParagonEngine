//! An area's lists of the objects in it: the x list every spatial search walks, the creature list the areas of effect
//! walk, and the teams GetTeam reads; and the search for the objects nearest a place.

use super::*;

/// A row of objects entering an area at the xs given, in that order, and the x list they make.
struct Entering {
    name: &'static str,
    entered: &'static [(ObjectType, f32)],
    /// Indices into `entered`, in the list's order.
    listed: &'static [usize],
}

/// When an object enters an area, the area shall immediately put it in the area's x list before the first object whose
/// x is not below its own, whatever its kind. [`CCArea::AddToObjectLists` 0x00682450, `FindObjectIndexByX` 0x0067CD00,
/// `InsertAt` 0x006824C4, `push_back` 0x006824DB]
#[test]
fn an_object_entering_goes_before_the_first_whose_x_is_not_below_its_own() {
    use ObjectType::{Creature as C, Placeable as P, Waypoint as W};
    #[rustfmt::skip]
    let rows = [
        Entering { name: "between two", entered: &[(P, 1.0), (P, 3.0), (P, 2.0)], listed: &[0, 2, 1] },
        Entering { name: "of equal x the latest first", entered: &[(P, 2.0), (C, 2.0), (P, 2.0)], listed: &[2, 1, 0] },
        Entering { name: "above every other at the end", entered: &[(P, 1.0), (P, 5.0), (P, 50.0)], listed: &[0, 1, 2] },
        Entering { name: "every kind is listed", entered: &[(W, 3.0), (P, 1.0), (C, 2.0)], listed: &[1, 2, 0] },
        Entering { name: "below every other first", entered: &[(P, 1.0), (P, -5.0)], listed: &[1, 0] },
    ];
    for row in rows {
        let (mut w, a) = empty_area();
        let ids: Vec<u32> = row
            .entered
            .iter()
            .map(|&(kind, x)| joined(&mut w, a, kind, x))
            .collect();
        let want: Vec<u32> = row.listed.iter().map(|&i| ids[i]).collect();
        assert_eq!(by_x(&w, a, &ids), want, "{}", row.name);
        assert!(ids.iter().all(|&id| area_of(&w, id) == a), "{}", row.name);
    }
}

/// When an object in an area moves along x, the area shall immediately carry it in the x list past each neighbour
/// strictly beyond its x and never past an equal one. [`CCObject::OnPositionChanged` 0x00697AE0,
/// `CCArea::ResortObjectByX` 0x0067F660]
#[test]
fn an_object_moved_onto_anothers_x_stays_on_the_side_it_came_from() {
    let (mut w, a) = empty_area();
    let left = joined(&mut w, a, ObjectType::Placeable, 1.0);
    let right = joined(&mut w, a, ObjectType::Placeable, 2.0);
    moved_to_x(&mut w, left, 2.0);
    assert_eq!(
        by_x(&w, a, &[left, right]),
        [left, right],
        "from the left, it stays left"
    );
    moved_to_x(&mut w, left, 3.0);
    x_lists_kept(&mut w);
    assert_eq!(
        by_x(&w, a, &[left, right]),
        [right, left],
        "past a neighbour strictly below it"
    );
    moved_to_x(&mut w, left, 2.0);
    assert_eq!(
        by_x(&w, a, &[left, right]),
        [right, left],
        "from the right, it stays right"
    );
}

/// A row of creatures entering, leaving and entering an area, and the creature list it leaves.
struct Comings {
    name: &'static str,
    /// The creatures' xs as they first enter `a` (index 0 may start in `b` instead, with `first_elsewhere`).
    xs: &'static [f32],
    first_elsewhere: bool,
    /// What happens after: (creature, enters again `true` / leaves `false`), in order.
    then: &'static [(usize, bool)],
    listed: &'static [usize],
}

/// When a creature enters an area, the area shall immediately append it to the area's creature list, whatever its x,
/// unless the list already holds it. [`CCArea::AddToMobileObjectList` 0x00682420: the find at 0x0068242E, `JNZ`
/// 0x00682436, the push at 0x0068243F; `RemoveFromObjectLists` 0x0067FC10]
#[test]
fn a_creature_entering_is_appended_to_the_areas_creatures_unless_listed() {
    #[rustfmt::skip]
    let rows = [
        Comings { name: "whatever its x", xs: &[9.0, 1.0], first_elsewhere: false, then: &[], listed: &[0, 1] },
        Comings { name: "put again, it keeps its place", xs: &[0.0, 0.0], first_elsewhere: false, then: &[(0, true)], listed: &[0, 1] },
        Comings { name: "left and back, behind those that stayed", xs: &[0.0, 0.0], first_elsewhere: false, then: &[(0, false), (0, true)], listed: &[1, 0] },
        Comings { name: "from another area, at the end though older", xs: &[0.0, 0.0], first_elsewhere: true, then: &[(0, true)], listed: &[1, 0] },
    ];
    for row in rows {
        let (mut w, a) = empty_area();
        let b = area(&mut w, "b");
        let cs: Vec<u32> = row
            .xs
            .iter()
            .enumerate()
            .map(|(i, &x)| {
                joined(
                    &mut w,
                    if i == 0 && row.first_elsewhere { b } else { a },
                    ObjectType::Creature,
                    x,
                )
            })
            .collect();
        for &(i, enters) in row.then {
            enter(
                &mut w,
                cs[i],
                if enters {
                    a
                } else {
                    crate::scripting::value::OBJECT_INVALID
                },
            );
        }
        let want: Vec<u32> = row.listed.iter().map(|&i| cs[i]).collect();
        assert_eq!(creatures_listed(&mut w, a, &cs), want, "{}", row.name);
    }
}

/// When an object leaves its area, the area shall immediately hold it in none of its lists and in none of its teams.
/// [`CCObject::RemoveFromArea` 0x00697060, `CCArea::RemoveFromObjectLists` 0x0067FC10, `RemoveObjectFromTeam`
/// 0x00687A50]
#[test]
fn an_object_that_leaves_is_in_none_of_the_areas_lists_nor_its_team() {
    let (mut w, _, a, _) = two_areas();
    let c = joined(&mut w, a, ObjectType::Creature, 1.0);
    set_team(&mut w, c, 4);
    assert_eq!(team(&mut w, 4, ObjectType::Creature), [c]);
    leave(&mut w, c);
    assert!(!by_x(&w, a, &[]).contains(&c));
    assert!(!mobiles(&w, a).contains(&c));
    assert!(team(&mut w, 4, ObjectType::Creature).is_empty());
}

/// A row of team joins: (object index, team) in order, and GetTeam(7)'s answer for creatures.
struct Joins {
    name: &'static str,
    joins: &'static [(usize, i32)],
    /// Objects 0 to 2 are creatures of the current area, 3 a creature of the other area, 4 a placeable of the current
    /// one.
    team_7: &'static [usize],
    placeables: &'static [usize],
}

/// When GetTeam(team, type) is asked, the area shall immediately answer the current area's objects of that type in the
/// team, in the order they joined it. [`CCArea::GetTeam` 0x0066E3D0, `AddObjectToTeam` 0x00687980,
/// `RemoveObjectFromTeam` 0x00687A50: 0x00687A55, 0x00687A63, 0x00687A8F; `GetTeamMapForType` 0x006863C0]
#[test]
fn get_team_answers_the_current_areas_members_of_the_type_in_join_order() {
    #[rustfmt::skip]
    let rows = [
        Joins { name: "the join order, the other area's left out", joins: &[(2, 7), (3, 7), (0, 7), (1, 7)], team_7: &[2, 0, 1], placeables: &[] },
        Joins { name: "one that joined team -1 leaves the team", joins: &[(2, 7), (0, 7), (1, 7), (0, -1)], team_7: &[2, 1], placeables: &[] },
        Joins { name: "one moved to another team leaves this one", joins: &[(0, 7), (1, 7), (0, 8)], team_7: &[1], placeables: &[] },
        Joins { name: "a placeable of the team is not a creature", joins: &[(4, 7), (0, 7)], team_7: &[0], placeables: &[4] },
        Joins { name: "a team left empty answers none", joins: &[(0, 7), (0, 8)], team_7: &[], placeables: &[] },
        Joins { name: "one that left and came back is last", joins: &[(0, 7), (1, 7), (2, 7), (0, -1), (0, 7)], team_7: &[1, 2, 0], placeables: &[] },
    ];
    for row in rows {
        let (mut w, _, a, b) = two_areas();
        let mut os: Vec<u32> = (0..3)
            .map(|_| object(&mut w, a, ObjectType::Creature, "c", Vec3::ZERO))
            .collect();
        os.push(object(&mut w, b, ObjectType::Creature, "c", Vec3::ZERO));
        os.push(object(&mut w, a, ObjectType::Placeable, "p", Vec3::ZERO));
        for &(i, t) in row.joins {
            set_team(&mut w, os[i], t);
        }
        let want: Vec<u32> = row.team_7.iter().map(|&i| os[i]).collect();
        assert_eq!(team(&mut w, 7, ObjectType::Creature), want, "{}", row.name);
        assert!(team(&mut w, -1, ObjectType::Creature).is_empty(), "{}", row.name);
        let placeables: Vec<u32> = row.placeables.iter().map(|&i| os[i]).collect();
        assert_eq!(
            team(&mut w, 7, ObjectType::Placeable),
            placeables,
            "{}: the placeables' own team",
            row.name
        );
    }
}

/// When `CCObject::SetLocation` sets an object into the area it is in, the area shall immediately append it to its team
/// again, so GetTeam answers it twice; a script's move within the area, never. [`CCObject::SetLocation` 0x00696F90
/// calling `AddObjectToTeam` at 0x0069703B whether or not the object moved; 0x00687980 pushes with no test of the id
/// already listed; SetLocation 0x0065B3B0, 0x0065B41F]
#[test]
fn an_object_placed_again_in_its_own_area_is_listed_twice_in_its_team() {
    let (mut w, _, a, _) = two_areas();
    let [x, y] = [0, 1].map(|_| object(&mut w, a, ObjectType::Creature, "c", Vec3::ZERO));
    set_team(&mut w, x, 7);
    set_team(&mut w, y, 7);
    script_moves(&mut w, x, a, Vec3::new(1.0, 1.0, 0.0));
    assert_eq!(
        team(&mut w, 7, ObjectType::Creature),
        [x, y],
        "the script's move within the area calls no SetLocation"
    );
    set_location_in_mode(
        &mut w,
        x,
        a,
        Vec3::ZERO,
        crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(team(&mut w, 7, ObjectType::Creature), [x, y, x]);
}

/// Entries sharing X cannot be discarded by the X-distance test. The walk
/// should keep only the requested number, with equal distances in visit order.
#[test]
fn the_nearest_walk_keeps_only_the_requested_hits_in_a_line() {
    let sorted: Vec<_> = (0..128).collect();
    let hits = crate::world::area_index::walk_nearest(&sorted, 64, Vec3::ZERO, 3, Vec::with_capacity(3), |id| {
        Some(Vec3::new(0.0, id as f32 - 64.0, 0.0))
    });
    assert_eq!(hits.len(), 3);
    assert_eq!(hits, [(1.0, 65), (1.0, 63), (4.0, 62)]);
}

/// A row of the nearest search: placeables at the points given, the place searched from, the count asked, the found
/// (indices into the points, in the answer's order).
struct Near {
    name: &'static str,
    points: &'static [(f32, f32, f32)],
    from: (f32, f32, f32),
    count: usize,
    found: &'static [usize],
}

/// When the objects nearest a place are searched for, the area shall answer them nearest first in 3-D, sweeping its x
/// list outward, including the split point after equal-distance candidates.
/// [`CCArea::GetNearestObjectsToLocation` 0x00684DD0, the stopper's insert 0x00684CAD, `FindObjectIndexByX` 0x0067CD00]
#[test]
fn the_nearest_objects_come_by_distance_in_three_axes_across_the_whole_area() {
    const LINE: &[(f32, f32, f32)] = &[
        (0.0, 0.0, 0.0),
        (1.0, 0.0, 0.0),
        (2.0, 0.0, 0.0),
        (3.0, 0.0, 0.0),
        (4.0, 0.0, 0.0),
        (5.0, 0.0, 0.0),
        (6.0, 0.0, 0.0),
        (7.0, 0.0, 0.0),
        (8.0, 0.0, 0.0),
        (9.0, 0.0, 0.0),
    ];
    #[rustfmt::skip]
    let rows = [
        Near { name: "one asked, existing tie order retained", points: LINE, from: (4.5, 0.0, 0.0), count: 1, found: &[4] },
        Near {
            name: "a circle's points by distance",
            points: &[(-5.0, 0.0, 0.0), (-4.0, 3.0, 0.0), (-3.0, 4.0, 0.0), (0.0, 5.0, 0.0), (3.0, 4.0, 0.0), (4.0, 3.0, 0.0), (5.0, 0.0, 0.0)],
            from: (0.0, 0.0, 0.0),
            count: 100,
            found: &[4, 2, 1, 5, 6, 0, 3],
        },
        Near { name: "height counts", points: &[(-2.0, 0.0, 0.0), (0.0, 0.0, 0.0), (1.0, 0.0, 10.0), (3.0, 0.0, 0.0)], from: (0.0, 0.0, 0.0), count: 100, found: &[1, 0, 3, 2] },
        Near { name: "on past the left end", points: &LINE[..6], from: (0.5, 0.0, 0.0), count: 100, found: &[0, 1, 2, 3, 4, 5] },
        Near { name: "on past the right end", points: &LINE[..6], from: (4.5, 0.0, 0.0), count: 100, found: &[4, 5, 3, 2, 1, 0] },
        Near { name: "split point closer than either side", points: &[(-2.0, 0.0, 0.0), (-1.0, 0.0, 0.0), (0.5, 0.0, 0.0), (1.0, 0.0, 0.0), (3.0, 0.0, 0.0)], from: (0.0, 0.0, 0.0), count: 1, found: &[2] },
        Near { name: "exact match", points: &LINE[..3], from: (1.0, 0.0, 0.0), count: 100, found: &[1, 2, 0] },
        Near { name: "every x below", points: &LINE[..3], from: (2.5, 0.0, 0.0), count: 5, found: &[2, 1, 0] },
        Near { name: "no object: none", points: &[], from: (0.0, 0.0, 0.0), count: 5, found: &[] },
        Near {
            name: "exact match followed by 2 m left and 2 m right",
            points: &[(10.0, 0.0, 0.0), (11.0, 0.0, 3.0), (12.0, 0.0, 0.0), (8.0, 0.0, 0.0), (0.0, 0.0, 0.0)],
            from: (10.0, 0.0, 0.0),
            count: 3,
            found: &[0, 3, 2],
        },
    ];
    for row in rows {
        let (mut w, a) = empty_area();
        let ids: Vec<u32> = row
            .points
            .iter()
            .map(|&(x, y, z)| object(&mut w, a, ObjectType::Placeable, "p", Vec3::new(x, y, z)))
            .collect();
        let want: Vec<u32> = row.found.iter().map(|&i| ids[i]).collect();
        let from = Vec3::new(row.from.0, row.from.1, row.from.2);
        assert_eq!(
            nearest(&w, a, from, &[ObjectType::Placeable], row.count),
            want,
            "{}",
            row.name
        );
    }
}

/// When the objects nearest a place are searched for, the area shall immediately pass over every object of a kind not
/// asked for, without its x distance ending a side. [`CCArea::GetNearestObjectsToLocation` 0x00684DD0, the mask test
/// before the stop rule]
#[test]
fn the_nearest_search_passes_over_the_kinds_not_asked_for() {
    struct Kinds {
        name: &'static str,
        asked: &'static [ObjectType],
        found: &'static [usize],
    }
    use ObjectType::{Creature as C, Placeable as P, Waypoint as W};
    let made = [(W, 0.0), (C, 1.0), (P, 2.0), (W, 3.0)];
    #[rustfmt::skip]
    let rows = [
        Kinds { name: "waypoints", asked: &[W], found: &[0] },
        Kinds { name: "creatures", asked: &[C], found: &[1] },
        Kinds { name: "placeables", asked: &[P], found: &[2] },
        Kinds { name: "a kind none is of", asked: &[ObjectType::Store], found: &[] },
    ];
    for row in rows {
        let (mut w, a) = empty_area();
        let ids: Vec<u32> = made
            .iter()
            .map(|&(k, x)| object(&mut w, a, k, "o", Vec3::new(x, 0.0, 0.0)))
            .collect();
        let want: Vec<u32> = row.found.iter().map(|&i| ids[i]).collect();
        assert_eq!(
            nearest(&w, a, Vec3::new(-0.5, 0.0, 0.0), row.asked, 1),
            want,
            "{}",
            row.name
        );
    }
}

/// When a script asks GetObjectsInArea(area, tag), the area shall answer its objects in its x list's order, or, given a
/// tag, the index's objects of exactly that tag there, the latest registered first. [`GetObjectsInAreaOrAOE`
/// 0x00672CC0's branch at 0x00672D1E, `CCModule::GetObjectsInAreaByTag` 0x00601860, `FindTagIndex` 0x005FF370]
#[test]
fn get_objects_in_area_answers_the_x_list_or_the_tags_objects_in_it() {
    let (mut w, hero, area, other) = two_areas();
    let a = object(&mut w, area, ObjectType::Placeable, "tag", Vec3::new(0.5, 0.0, 0.0));
    let b = object(&mut w, area, ObjectType::Placeable, "x", Vec3::new(1.0, 0.0, 0.0));
    let c = object(&mut w, area, ObjectType::Placeable, "tag", Vec3::new(1.0, 0.0, 0.0));
    object(&mut w, other, ObjectType::Placeable, "tag", Vec3::ZERO);
    let listed = [hero, a, c, b];
    assert_eq!(objects_in_area(&mut w, a, area, None), listed);
    assert_eq!(objects_in_area(&mut w, a, area, Some("")), listed, "an empty tag: all");
    assert_eq!(objects_in_area(&mut w, a, area, Some("tag")), [c, a]);
    assert!(
        objects_in_area(&mut w, a, area, Some("TAG")).is_empty(),
        "another case is another tag"
    );
}
