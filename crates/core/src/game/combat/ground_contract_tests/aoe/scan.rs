//! Who is inside: the shapes (`ContainsPoint` 0x007E4810, the corners 0x007E4730), the scan (`ScanCreatures`
//! 0x007E5950) and an area effect's own move (slot 31, `OnPositionChanged` 0x007E64A0).

use super::*;
use crate::game::combat::aoe::scan_area_of_effect;
use crate::game::combat::contract_support::Listing::*;

/// What the scan starts short of the least x by, beside the radius: the double 0.5 at 0x00AE70F8 (`FSUB` at
/// 0x007E5A18).
const SCAN_MARGIN: f32 = 0.5;

/// The ENTER and EXIT queued, taken: (kind, the creature it is about).
fn scanned(w: &mut World) -> Vec<(i32, u32)> {
    crossings(w).into_iter().map(|(_, kind, c)| (kind, c)).collect()
}

/// Whenever a point is asked, the area effect shall answer inside only within its radius in 3-D and, for a rectangle,
/// on or inside its four edges as laid; with no shape never. [ContainsPoint 0x007E4810: 0x007E486D; RectContainsPoint
/// on +0x4C8]
#[test]
fn an_area_effect_holds_what_its_shape_holds() {
    let sphere = |radius| AoeData {
        shape: b'S',
        radius,
        ..AoeData::default()
    };
    // A rectangle of width 2 along its facing 0 and length 4 across it, laid at the origin: corners (2, 1), (2, -1),
    // (-2, -1), (-2, 1), radius √5.
    let mut rect = AoeData {
        shape: b'R',
        width: 2.0,
        length: 4.0,
        ..AoeData::default()
    };
    rect.set_shape();
    rect.place_corners(Vec3::ZERO, 0.0);
    // A rectangle of width 1 and length 4 laid facing 90 (looking along -x): its length along +y.
    let mut turned = AoeData {
        shape: b'R',
        width: 1.0,
        length: 4.0,
        ..AoeData::default()
    };
    turned.set_shape();
    turned.place_corners(Vec3::ZERO, 90.0);
    let none = AoeData {
        radius: 5.0,
        ..AoeData::default()
    };
    let v = Vec3::new;
    /// Whether the shape holds the point.
    #[derive(Clone, Copy, PartialEq)]
    enum Holds {
        Inside,
        Outside,
    }
    use Holds::*;
    // (case, shape, its centre now, the point, whether it holds it)
    #[rustfmt::skip]
    let cases = [
        ("a sphere: its centre", &sphere(2.0), Vec3::ZERO, Vec3::ZERO, Inside),
        ("a sphere: within its radius", &sphere(2.0), Vec3::ZERO, v(-1.0, 1.0, -1.0), Inside),
        ("a sphere: on its radius", &sphere(5.0), v(1.0, 1.0, 1.0), v(4.0, 5.0, 1.0), Inside),
        ("a sphere: the height counts", &sphere(5.0), v(1.0, 1.0, 1.0), v(4.0, 5.0, 1.5), Outside),
        ("a sphere: past its radius", &sphere(5.0), v(1.0, 1.0, 1.0), v(6.5, 1.0, 1.0), Outside),
        ("a rectangle: its centre", &rect, Vec3::ZERO, Vec3::ZERO, Inside),
        ("a rectangle: on an edge across", &rect, Vec3::ZERO, v(2.0, 0.0, 0.0), Inside),
        ("a rectangle: on an edge along", &rect, Vec3::ZERO, v(0.0, -1.0, 0.0), Inside),
        ("a rectangle: past an edge across", &rect, Vec3::ZERO, v(-2.1, 0.0, 0.0), Outside),
        ("a rectangle: past an edge along", &rect, Vec3::ZERO, v(0.0, 1.1, 0.0), Outside),
        ("a rectangle: above, within its radius", &rect, Vec3::ZERO, v(0.0, 0.0, 2.0), Inside),
        ("a rectangle: above, past its radius", &rect, Vec3::ZERO, v(0.0, 0.0, 2.5), Outside),
        ("a rectangle turned: its length", &turned, Vec3::ZERO, v(0.0, 1.9, 0.0), Inside),
        ("a rectangle turned: its width", &turned, Vec3::ZERO, v(-0.4, 0.0, 0.0), Inside),
        ("a rectangle turned: past its width", &turned, Vec3::ZERO, v(-0.6, 0.0, 0.0), Outside),
        ("a rectangle moved: its edges stay laid", &rect, v(5.0, 0.0, 0.0), v(5.0, 0.0, 0.0), Outside),
        ("a rectangle moved: within the edges laid", &rect, v(1.0, 0.0, 0.0), v(1.5, 0.0, 0.0), Inside),
        ("no shape: not its centre", &none, Vec3::ZERO, Vec3::ZERO, Outside),
        ("no shape: nothing within its radius", &none, Vec3::ZERO, v(1.0, 0.0, 0.0), Outside),
    ];
    for (case, a, centre, at, holds) in cases {
        assert_eq!(a.contains(centre, at), holds == Inside, "{case}");
    }
}

/// When a rectangle is placed, the area effect shall immediately lay its corners, its centre plus (l/2, w/2), (l/2,
/// -w/2), (-l/2, -w/2), (-l/2, w/2) turned by its facing, to 1e-4 m. [SetLocation 0x007E60D0, CornerFromLocal
/// 0x007E4730, SetShape 0x007E4920]
#[test]
fn a_placed_rectangle_lays_its_corners_turned_by_its_facing() {
    let mut a = AoeData {
        shape: b'R',
        width: 2.0,
        length: 4.0,
        ..AoeData::default()
    };
    a.set_shape();
    assert_eq!(a.radius, 5.0f32.sqrt());
    // (case, facing, corners)
    struct Case {
        case: &'static str,
        facing: f32,
        corners: [(f32, f32); 4],
    }
    const fn row(case: &'static str, facing: f32, corners: [(f32, f32); 4]) -> Case {
        Case { case, facing, corners }
    }
    #[rustfmt::skip]
    let cases = [
        row("facing 0 looks along +y", 0.0, [(12.0, 21.0), (12.0, 19.0), (8.0, 19.0), (8.0, 21.0)]),
        row("facing 90 looks along -x", 90.0, [(9.0, 22.0), (11.0, 22.0), (11.0, 18.0), (9.0, 18.0)]),
        row("facing 180 looks along -y", 180.0, [(8.0, 19.0), (8.0, 21.0), (12.0, 21.0), (12.0, 19.0)]),
    ];
    for Case {
        case,
        facing,
        corners: want,
    } in cases
    {
        let mut laid = a.clone();
        laid.place_corners(xyz(10.0, 20.0, 5.0), facing);
        for (g, w) in laid.corners.iter().zip(want) {
            assert!(
                (g.x - w.0).abs() < 1e-4 && (g.y - w.1).abs() < 1e-4,
                "{case}: {g:?} != {w:?}"
            );
        }
    }
    let mut sphere = AoeData {
        shape: b'S',
        radius: 1.0,
        ..AoeData::default()
    };
    sphere.place_corners(xyz(1.0, 1.0, 1.0), 0.0);
    assert_eq!(sphere.corners, [Vec2::ZERO; 4], "a sphere lays none");
}

/// When the area effect scans, the area effect shall immediately list and queue ENTER for each active living creature
/// inside and not listed, and unlist and queue EXIT for each listed one outside. [ScanCreatures 0x007E5950: 0x007E5AB8,
/// 0x007E5AD4, 0x007E5ADE, 0x007E5C49, 0x007E5CBE, 0x007E5CE8, 0x007E5D04]
#[test]
fn a_scan_enters_those_inside_and_exits_those_listed_outside() {
    #[derive(Clone, Copy)]
    enum Shape {
        /// A sphere of radius 1 at the origin.
        Sphere,
        /// [`rectangle_at`] at x 10.
        Rect,
        /// A sphere of radius 5 at x 10.
        Wide,
    }
    // (case, shape, the centre given, creature at x, listed before, how it stands (0 alive, 1 inactive, 2 dead, 3 a
    // waypoint), listed after, events)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Before {
        Listed,
        Unlisted,
    }
    use Before::*;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum After {
        Stays,
        Leaves,
    }
    use After::*;
    struct Case {
        case: &'static str,
        shape: Shape,
        centre: Option<f32>,
        x: f32,
        before: Before,
        stands: u8,
        after: After,
        events: &'static [i32],
    }
    const fn row(
        case: &'static str,
        shape: Shape,
        centre: Option<f32>,
        x: f32,
        before: Before,
        stands: u8,
        after: After,
        events: &'static [i32],
    ) -> Case {
        Case {
            case,
            shape,
            centre,
            x,
            before,
            stands,
            after,
            events,
        }
    }
    use Shape::{Rect, Sphere, Wide};
    #[rustfmt::skip]
    let cases = [
        row("inside, not listed: ENTER", Sphere, None, 0.5, Unlisted, 0, Stays, &[ENTER]),
        row("outside, not listed: nothing", Sphere, None, 1.5, Unlisted, 0, Leaves, &[]),
        row("outside, listed: EXIT", Sphere, None, 1.2, Listed, 0, Leaves, &[EXIT]),
        row("inside, listed: nothing", Sphere, None, 0.5, Listed, 0, Stays, &[]),
        row("a sphere measures from the centre given", Sphere, Some(5.0), 5.0, Unlisted, 0, Stays, &[ENTER]),
        row("a rectangle asks its own place", Rect, Some(0.0), 10.0, Unlisted, 0, Stays, &[ENTER]),
        row("a sphere given another centre", Wide, Some(0.0), 10.0, Unlisted, 0, Leaves, &[]),
        row("inactive: passed over", Sphere, None, 0.5, Unlisted, 1, Leaves, &[]),
        row("dead and listed: kept", Sphere, None, 5.0, Listed, 2, Stays, &[]),
        row("a waypoint inside: nothing", Sphere, None, 0.0, Unlisted, 3, Leaves, &[]),
        row("a waypoint listed outside: kept", Sphere, None, 0.5, Listed, 3, Stays, &[]),
    ];
    for Case {
        case,
        shape,
        centre,
        x,
        before: before_is,
        stands,
        after: after_is,
        events,
    } in cases
    {
        let before = before_is == Listed;
        let after = after_is == Stays;
        let (mut w, area) = scan_world();
        let kind = if stands == 3 {
            ObjectType::Waypoint
        } else {
            ObjectType::Creature
        };
        let c = joined_at(
            &mut w,
            kind,
            area,
            xyz(x, if stands == 3 && before { 3.0 } else { 0.0 }, 0.0),
        );
        match stands {
            1 => w.get_mut(c).unwrap().active = false,
            2 => w.set_dead_for_test(c, true),
            _ => {}
        }
        let aoe = match shape {
            Sphere => sphere_at(&mut w, area, 0.0, 1.0),
            Rect => rectangle_at(&mut w, area, 10.0),
            Wide => sphere_at(&mut w, area, 10.0, 5.0),
        };
        if before {
            list_on(&mut w, c, aoe);
        }
        scan_area_of_effect(&mut w, aoe, None, centre.map(|x| xyz(x, 0.0, 0.0)));
        assert_eq!(listed(&w, c, aoe) || regions(&w, c).contains(&aoe), after, "{case}");
        let got: Vec<i32> = scanned(&mut w).into_iter().filter(|e| e.1 == c).map(|e| e.0).collect();
        assert_eq!(got, events, "{case}");
    }
    // In no area: nothing, even for a creature at its centre in no area either.
    let (mut w, _) = scan_world();
    let c = joined_at(&mut w, ObjectType::Creature, OBJECT_INVALID, Vec3::ZERO);
    let aoe = sphere_at(&mut w, OBJECT_INVALID, 0.0, 1.0);
    scan_area_of_effect(&mut w, aoe, None, None);
    assert!(!listed(&w, c, aoe) && scanned(&mut w).is_empty(), "in no area");
}

/// When the scan finds a creature of the running conversation inside, the area effect shall immediately list it and
/// queue it no ENTER, except while the dialogue mode is being left. [ScanCreatures 0x007E5950: IsInConversation
/// 0x006A2960 at 0x007E5D28; GameModeDialog::IsParticipant 0x0068CC30, +0x308]
#[test]
fn a_scan_lists_a_creature_in_conversation_without_its_enter() {
    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.5);
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    in_conversation(&mut w, &[c]);
    scan_area_of_effect(&mut w, aoe, None, None);
    assert!(listed(&w, c, aoe));
    assert!(scanned(&mut w).is_empty(), "in the conversation: no ENTER");

    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.5);
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    w.switch_mode_at_once(GameMode::Explore, true);
    w.switch_mode_at_once(GameMode::Dialog, true);
    w.frozen.insert(c);
    let mut got = Vec::new();
    w.leave_dialogue_with(|w| {
        scan_area_of_effect(w, aoe, None, None);
        got = scanned(w);
    });
    assert_eq!(got, [(ENTER, c)], "while the dialogue is left: ENTER");
}

/// When the area effect scans, the area effect shall walk its area's objects by x from the first not below the least
/// centre's x less its radius and 0.5, never reaching one below. [ScanCreatures 0x007E5950; FindObjectIndexByX
/// 0x0067CD00 at 0x007E5A34; 0x007E5A18]
#[test]
fn a_scans_walk_starts_at_its_radius_and_margin_below_the_least_x() {
    let (mut w, area) = scan_world();
    let below = creature_at(&mut w, area, -2.0);
    let edge = creature_at(&mut w, area, -(1.0 + SCAN_MARGIN));
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    list_on(&mut w, below, aoe);
    list_on(&mut w, edge, aoe);
    scan_area_of_effect(&mut w, aoe, None, None);
    assert!(listed(&w, below, aoe) && !listed(&w, edge, aoe));
    assert_eq!(scanned(&mut w), [(EXIT, edge)]);

    let (mut w, area) = scan_world();
    let far = creature_at(&mut w, area, 0.0);
    let aoe = sphere_at(&mut w, area, 100.0, 1.0);
    list_on(&mut w, far, aoe);
    scan_area_of_effect(&mut w, aoe, None, None);
    assert!(
        listed(&w, far, aoe) && scanned(&mut w).is_empty(),
        "far below: never reached"
    );
}

/// When the scan meets an object not inside whose x is more than the radius past the greatest centre's x, the area
/// effect shall stop its walk there, so a listed creature beyond keeps its listing. [ScanCreatures 0x007E5950:
/// 0x007E5C95..0x007E5CB3, 0x007E5D04..0x007E5D57]
#[test]
fn a_scans_walk_stops_past_its_radius_beyond_the_greatest_x() {
    // (case, the stopper's kind and place, the listed one's place, its EXIT)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Walk {
        WalkGoesOn,
        WalkStops,
    }
    use Walk::*;
    struct Case {
        case: &'static str,
        kind: ObjectType,
        stopper: Vec3,
        at: Vec3,
        exits: Walk,
    }
    const fn row(case: &'static str, kind: ObjectType, stopper: Vec3, at: Vec3, exits: Walk) -> Case {
        Case {
            case,
            kind,
            stopper,
            at,
            exits,
        }
    }
    use ObjectType::{Creature, Waypoint};
    const AT_5: Vec3 = xyz(5.0, 0.0, 0.0);
    const AT_6: Vec3 = xyz(6.0, 0.0, 0.0);
    #[rustfmt::skip]
    let cases = [
        row("a waypoint past the radius stops it", Waypoint, AT_5, AT_6, WalkStops),
        row("a creature outside past the radius stops it", Creature, AT_5, AT_6, WalkStops),
        row("one not past the radius goes on", Creature, xyz(2.0, 3.0, 0.0), xyz(2.5, 3.0, 0.0), WalkGoesOn),
    ];
    for Case {
        case,
        kind,
        stopper,
        at,
        exits: exits_is,
    } in cases
    {
        let exits = exits_is == WalkGoesOn;
        let (mut w, area) = scan_world();
        joined_at(&mut w, kind, area, stopper);
        let after = joined_at(&mut w, Creature, area, at);
        let aoe = sphere_at(&mut w, area, 0.0, 2.0);
        list_on(&mut w, after, aoe);
        scan_area_of_effect(&mut w, aoe, None, None);
        assert_eq!(listed(&w, after, aoe), !exits, "{case}");
        assert_eq!(
            scanned(&mut w),
            if exits { vec![(EXIT, after)] } else { Vec::new() },
            "{case}"
        );
    }
    // A creature found inside never ends the walk: a rectangle at x 10 scanned with the centre 0.
    let (mut w, area) = scan_world();
    let inside = creature_at(&mut w, area, 10.0);
    let after = joined_at(&mut w, Creature, area, xyz(10.5, 3.0, 0.0));
    let aoe = rectangle_at(&mut w, area, 10.0);
    list_on(&mut w, after, aoe);
    scan_area_of_effect(&mut w, aoe, None, Some(Vec3::ZERO));
    assert_eq!(scanned(&mut w), [(ENTER, inside), (EXIT, after)]);
}

/// When the scan finds two creatures at one x, the area effect shall queue their events in this order: the later to
/// join the area, then the earlier. [AddToObjectLists 0x00682450 at 0x006824AB; ScanCreatures 0x007E5950]
#[test]
fn a_scan_takes_the_later_joiner_first_at_one_x() {
    let (mut w, area) = scan_world();
    let first = creature_at(&mut w, area, 0.5);
    let second = creature_at(&mut w, area, 0.5);
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    scan_area_of_effect(&mut w, aoe, None, None);
    assert_eq!(scanned(&mut w), [(ENTER, second), (ENTER, first)]);
}

/// When a sphere moves, the area effect shall immediately queue ENTER then EXIT to a creature its path passed within
/// its radius, measured to the creature's place plus the centre left. [ScanCreatures 0x007E5950:
/// 0x007E5B29..0x007E5C88; NearestPointOnSegment 0x004EED50]
#[test]
fn a_moved_sphere_enters_and_exits_what_it_passed() {
    // (case, x offset of the whole scene, in a conversation, the passed one's events)
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Talk {
        InConversation,
        OutOfConversation,
    }
    use Talk::*;
    struct Case {
        case: &'static str,
        off: f32,
        talking: Talk,
        passed_events: &'static [i32],
    }
    const fn row(case: &'static str, off: f32, talking: Talk, passed_events: &'static [i32]) -> Case {
        Case {
            case,
            off,
            talking,
            passed_events,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("from the origin: ENTER then EXIT", 0.0, OutOfConversation, &[ENTER, EXIT]),
        row("in a conversation the swept ENTER is still queued", 0.0, InConversation, &[ENTER, EXIT]),
        row("far from the origin: missed", 100.0, OutOfConversation, &[]),
    ];
    for Case {
        case,
        off,
        talking: talking_is,
        passed_events,
    } in cases
    {
        let talking = talking_is == InConversation;
        let (mut w, area) = scan_world();
        let passed = creature_at(&mut w, area, off + 5.0);
        let there = creature_at(&mut w, area, off + 10.0);
        let aoe = sphere_at(&mut w, area, off + 10.0, 1.0);
        if talking {
            in_conversation(&mut w, &[passed, there]);
        }
        let left = xyz(if off == 0.0 { 0.0 } else { off + 5.0 }, 0.0, 0.0);
        scan_area_of_effect(&mut w, aoe, Some(xyz(off + 10.0, 0.0, 0.0)), Some(left));
        let got = scanned(&mut w);
        let of = |c| got.iter().filter(|e| e.1 == c).map(|e| e.0).collect::<Vec<_>>();
        assert_eq!(of(passed), passed_events, "{case}");
        assert!(!listed(&w, passed, aoe) && listed(&w, there, aoe), "{case}");
        assert_eq!(of(there), if talking { Vec::new() } else { vec![ENTER] }, "{case}");
    }
}

/// When an area effect in an area is set to another place, the area effect shall immediately queue ENTER to each
/// creature now inside and EXIT to each left behind. [CCObject::SetPosition 0x00695540; OnPositionChanged 0x007E64A0:
/// 0x007E64AE, 0x007E64BA, 0x007E64C6]
#[test]
fn a_moved_area_effect_scans_at_once() {
    /// A sphere of radius 3 at the origin, the owner-to-be at the origin inside it and another at x 11: (world, at the
    /// origin, at 11, the area effect).
    fn scene() -> (World, u32, u32, u32) {
        let (mut w, area) = scan_world();
        let origin = creature_at(&mut w, area, 0.0);
        let near = creature_at(&mut w, area, 11.0);
        let aoe = sphere_at(&mut w, area, 0.0, 3.0);
        record_mut(&mut w, aoe).heartbeat_pending = false;
        scan_area_of_effect(&mut w, aoe, None, None);
        drain(&mut w);
        (w, origin, near, aoe)
    }
    let (mut w, origin, near, aoe) = scene();
    crate::world::placement::set_position(
        &mut crate::scripting::delivery::functions(&mut w).game,
        aoe,
        xyz(10.0, 0.0, 0.0),
        false,
    );
    assert!(
        listed(&w, near, aoe) && !listed(&w, origin, aoe),
        "a member and a leaver straight after the call"
    );
    let log = drain(&mut w);
    let mut want = printed(EXIT, OBJECT_INVALID, origin, 0, aoe, WhileUnlisted);
    want.extend(printed(ENTER, OBJECT_INVALID, near, 0, aoe, WhileListed));
    let mut events: Vec<Vec<String>> = log.chunks(6).map(<[String]>::to_vec).collect();
    events.sort();
    let mut want: Vec<Vec<String>> = want.chunks(6).map(<[String]>::to_vec).collect();
    want.sort();
    assert_eq!(events, want);
    // Inside both places: no second ENTER and no EXIT.
    crate::world::placement::set_position(
        &mut crate::scripting::delivery::functions(&mut w).game,
        aoe,
        xyz(10.5, 0.0, 0.0),
        false,
    );
    assert!(listed(&w, near, aoe) && drain(&mut w).is_empty(), "inside both");
    // The area's list by x is made again before the scan walks it.
    let area = w.get(aoe).unwrap().area;
    crate::world::placement::set_position(
        &mut crate::scripting::delivery::functions(&mut w).game,
        aoe,
        xyz(12.0, 0.0, 0.0),
        false,
    );
    let order: Vec<u32> = w
        .objects_by_x(area)
        .into_iter()
        .filter(|id| [origin, near, aoe].contains(id))
        .collect();
    assert_eq!(order, [origin, near, aoe]);
    // In no area: nothing.
    let (mut w, _, near, aoe) = scene();
    w.put_in_area(aoe, OBJECT_INVALID);
    let waiting = w.waiting();
    crate::world::placement::set_position(
        &mut crate::scripting::delivery::functions(&mut w).game,
        aoe,
        xyz(10.0, 0.0, 0.0),
        false,
    );
    assert!(
        !listed(&w, near, aoe) && w.waiting() == waiting,
        "in no area: no scan, no event"
    );
}
