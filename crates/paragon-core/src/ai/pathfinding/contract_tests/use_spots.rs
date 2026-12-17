//! A placeable on its area's walk grid: the spot a user comes to by its patch (`CCPlaceable::GetPatchUseSpot`
//! 0x0074DFB0, `MeleeRingSpot` 0x0074F240, over `Geometry::SegmentIntersection2D` 0x0074BBC0) and a detected trap's
//! counters under its patch (`StampTrapPatch` 0x0074E5E0, `UnstampTrapPatch` 0x0074E640, `Pathfinding::World::
//! StampPlaceablePatch` 0x00A46E60).

use crate::ai::pathfinding::contract_support::*;
use crate::ai::pathfinding::grid::OFF_GRID;
use crate::ai::pathfinding::placeable_patch::segment_intersection_2d;

/// When two segments are crossed, the placeable shall immediately answer their crossing, t rounded to a float, where t
/// and u are within 0..=1; none when parallel. [internal; SegmentIntersection2D 0x0074BBC0: 0x0074BBF3-0x0074BCA2]
#[test]
fn two_segments_meet_at_their_crossing_ends_included() {
    struct Case {
        name: &'static str,
        p: [Vec2; 2],
        q: [Vec2; 2],
        hit: Option<Vec2>,
    }
    let v = Vec2::new;
    let end = v(1.0, 0.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "an X", p: [v(0.0, 0.0), v(2.0, 2.0)], q: [v(0.0, 2.0), v(2.0, 0.0)], hit: Some(v(1.0, 1.0)) },
        Case { name: "a T", p: [v(-1.0, 3.0), v(3.0, 3.0)], q: [v(2.0, 1.0), v(2.0, 5.0)], hit: Some(v(2.0, 3.0)) },
        Case { name: "parallel", p: [v(0.0, 0.0), v(1.0, 0.0)], q: [v(0.0, 1.0), v(1.0, 1.0)], hit: None },
        Case { name: "collinear, overlapping", p: [v(0.0, 0.0), v(2.0, 0.0)], q: [v(1.0, 0.0), v(3.0, 0.0)], hit: None },
        Case { name: "before p0", p: [v(0.0, 0.0), v(1.0, 0.0)], q: [v(-1.0, -1.0), v(-1.0, 1.0)], hit: None },
        Case { name: "past p1", p: [v(0.0, 0.0), v(1.0, 0.0)], q: [v(2.0, -1.0), v(2.0, 1.0)], hit: None },
        Case { name: "before q0", p: [v(0.0, 0.0), v(2.0, 0.0)], q: [v(1.0, 1.0), v(1.0, 2.0)], hit: None },
        Case { name: "past q1", p: [v(0.0, 0.0), v(2.0, 0.0)], q: [v(1.0, -2.0), v(1.0, -1.0)], hit: None },
        Case { name: "t = 1, at p1", p: [v(0.0, 0.0), end], q: [v(1.0, -1.0), v(1.0, 1.0)], hit: Some(end) },
        Case { name: "t = 0, at p0", p: [end, v(2.0, 0.0)], q: [v(1.0, -1.0), v(1.0, 1.0)], hit: Some(end) },
        Case { name: "u = 0, at q0", p: [v(0.0, 0.0), v(2.0, 0.0)], q: [end, v(1.0, 1.0)], hit: Some(end) },
        Case { name: "u = 1, at q1", p: [v(0.0, 0.0), v(2.0, 0.0)], q: [v(1.0, 1.0), end], hit: Some(end) },
        Case { name: "t = 15/29 rounded: 29 t one bit under 15", p: [v(0.0, 0.0), v(29.0, 0.0)], q: [v(15.0, -1.0), v(15.0, 1.0)], hit: Some(v(14.999999, 0.0)) },
    ];
    for case in cases {
        assert_eq!(
            segment_intersection_2d(case.p[0], case.p[1], case.q[0], case.q[1]),
            case.hit,
            "{}",
            case.name
        );
    }
}

/// When a user's spot by a patch is asked, the placeable shall answer where the line from the turned rectangle's centre
/// meets its edge, pushed on by PersonalSpace and a door's extra. [GetPatchUseSpot 0x0074DFB0: 0x0074E286-0x0074E308,
/// in the plane; HasLosMask 0x0074D250; the extras 0x00AFF3E8, 0x00AF0C38, 0x00AE7FE8, 0x00B03B08]
#[test]
fn the_line_spot_is_the_edge_facing_the_user_pushed_out() {
    struct Case {
        name: &'static str,
        columns: i32,
        facing: Vec2,
        user: Vec2,
        dz: f32,
        door: Option<bool>,
        spot: Vec2,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "east of a one-cell patch", columns: 1, facing: Vec2::Y, user: Vec2::new(8.25, 5.25), dz: 0.0, door: None, spot: Vec2::new(6.25, 5.25) },
        Case { name: "a user 2 m above", columns: 1, facing: Vec2::Y, user: Vec2::new(8.25, 5.25), dz: 2.0, door: None, spot: Vec2::new(6.25, 5.25) },
        Case { name: "a user 2 m below", columns: 1, facing: Vec2::Y, user: Vec2::new(8.25, 5.25), dz: -2.0, door: None, spot: Vec2::new(6.25, 5.25) },
        Case { name: "a 2 by 1 patch faced +x runs along -y", columns: 2, facing: Vec2::X, user: Vec2::new(9.0, 4.5), dz: 0.0, door: None, spot: Vec2::new(6.25, 4.5) },
        Case { name: "through a corner: the corner pushed on", columns: 1, facing: Vec2::Y, user: Vec2::new(8.25, 8.25), dz: 0.0, door: None, spot: Vec2::new(5.75 + 0.5 * std::f32::consts::FRAC_1_SQRT_2, 5.75 + 0.5 * std::f32::consts::FRAC_1_SQRT_2) },
        Case { name: "an area transition's door: 0.25 more", columns: 1, facing: Vec2::Y, user: Vec2::new(9.5, 5.25), dz: 0.0, door: Some(true), spot: Vec2::new(6.5, 5.25) },
        Case { name: "a door: 0.75 of its long side more", columns: 1, facing: Vec2::Y, user: Vec2::new(9.5, 5.25), dz: 0.0, door: Some(false), spot: Vec2::new(6.625, 5.25) },
    ];
    let g = open_of(20);
    for case in cases {
        let patch = WalkPatch {
            columns: case.columns,
            ..one_cell_patch()
        };
        let ring = match case.door {
            Some(area_transition) => UseRing {
                door: true,
                area_transition,
                ..plain_ring()
            },
            None => plain_ring(),
        };
        let spot = spot_of(&g, &patch, case.facing, case.user, case.dz, ring, &|_| true);
        assert!(near(spot, case.spot), "{}: {spot:?}", case.name);
    }
    // A 0.6 horizontal component projects the north edge to y = 5 + 0.75 * 0.6.
    // The user's 0.5 m of clearance is then added in world space, giving 5.95 instead of 6.25.
    let tilted = g.melee_ring_spot(
        Some(&one_cell_patch()),
        PLACE.extend(0.0),
        Vec3::new(0.0, 0.6, 0.8),
        Vec3::new(5.25, 9.0, 0.0),
        plain_ring(),
        &|_| true,
        None,
        &SafeProbe::default(),
    );
    assert!(near(tilted.map(Vec3::xy), Vec2::new(5.25, 5.95)), "{tilted:?}");
    // Eight cells long, 4 m: 0.75 of it is 3, held to 2.5; at (1, 5) the east edge is 5.25.
    let long = WalkPatch {
        columns: 8,
        ..one_cell_patch()
    };
    let door = UseRing {
        door: true,
        ..plain_ring()
    };
    let spot = g.melee_ring_spot(
        Some(&long),
        Vec3::new(1.0, 5.0, 0.0),
        Vec3::Y,
        Vec3::new(9.5, 5.25, 0.0),
        door,
        &|_| true,
        None,
        &SafeProbe::default(),
    );
    assert!(near(spot.map(Vec3::xy), Vec2::new(8.25, 5.25)), "{spot:?}");
    // A user inside the rectangle meets no edge and stays, above or below the placeable alike.
    for dz in [0.0, 3.0, -3.0] {
        let inside = Vec2::new(5.4, 5.3);
        assert_eq!(
            spot_of(&g, &one_cell_patch(), Vec2::Y, inside, dz, plain_ring(), &|_| true),
            Some(inside),
            "dz {dz}"
        );
    }
    // Strictly nearer the centre than the spot: the user stays.
    let user = Vec2::new(5.9, 5.25);
    assert_eq!(
        spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, plain_ring(), &|_| true),
        Some(user)
    );
}

/// When the line spot is refused, the placeable shall offer side spots along the facing, turned to the line's side,
/// then the other way. [GetPatchUseSpot 0x0074DFB0: 0x0074E473-0x0074E57B, FCHS: InteractRadius + PersonalSpace + 0.5 +
/// |facing . direction| from the centre]
#[test]
fn the_side_spots_lie_along_the_facing_turned_to_the_lines_side() {
    // A user three metres east and one south of the centre gives a side
    // offset of 1 + 1/sqrt(10) m. The line spot (6.224, 4.925) is blocked.
    let mut g = open_of(20);
    g.set_kind(9, 12, BLOCKED_KIND);
    let user = Vec2::new(8.25, 4.25);
    for (retry, y) in [(false, 3.933_772), (true, 6.566_228)] {
        let ring = UseRing { retry, ..plain_ring() };
        let spot = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, ring, &|_| true);
        assert!(near(spot, Vec2::new(5.25, y)), "retry {retry}, {spot:?}");
    }
}

/// `MeleeRingSpot` for a placeable at [`PLACE`] facing +y, a user on its floor.
fn ring_spot(
    g: &WalkGrid,
    patch: Option<&WalkPatch>,
    user: Vec2,
    ring: UseRing,
    sees: &dyn Fn(Vec2) -> bool,
    probe: &SafeProbe,
) -> Option<Vec2> {
    g.melee_ring_spot(
        patch,
        PLACE.extend(0.0),
        Vec3::Y,
        user.extend(0.0),
        ring,
        sees,
        None,
        probe,
    )
    .map(Vec3::xy)
}

/// The door sight test uses the grid height, but the successful GetSafeLocation returns the actual
/// floor. A patch that says to stay returns the user's full position. [MeleeRingSpot 0x0074F240]
#[test]
fn door_spot_retains_the_floor_or_the_users_height() {
    let grid = open_of(20);
    let spot = |user| {
        grid.melee_ring_spot(
            Some(&one_cell_patch()),
            PLACE.extend(2.0),
            Vec3::Y,
            user,
            door_ring(),
            &|_| true,
            Some(&Ground::flat(2.75)),
            &SafeProbe::default(),
        )
    };
    assert_eq!(spot(Vec3::new(9.5, 5.25, 2.0)), Some(Vec3::new(6.5, 5.25, 2.75)));
    let inside = Vec3::new(5.4, 5.3, 3.0);
    assert_eq!(spot(inside), Some(inside));
}

/// A door that is an area transition (its extra 0.25), for [`plain_ring`]'s user.
fn door_ring() -> UseRing {
    UseRing {
        door: true,
        area_transition: true,
        ..plain_ring()
    }
}

/// When a user's melee spot is asked, the placeable shall try in this order the line spot, the near side, the far side,
/// taking the first free for the user and, for a door, seen. [MeleeRingSpot 0x0074F240: 0x0074F3BD,
/// 0x0074F407-0x0074F4D3, 0x0074F62B: retry skips the first two; a user the patch leaves is the answer untested; IsFree
/// 0x00A62A90]
#[test]
fn the_melee_spot_tries_the_line_spot_then_the_sides() {
    // The order a door that sees none asks them.
    let g = open_of(20);
    let seen = std::cell::RefCell::new(Vec::new());
    ring_spot(
        &g,
        Some(&one_cell_patch()),
        Vec2::new(8.25, 5.25),
        door_ring(),
        &|p| {
            seen.borrow_mut().push(p);
            false
        },
        &SafeProbe::default(),
    );
    let want = [Vec2::new(6.5, 5.25), Vec2::new(5.25, 6.25), Vec2::new(5.25, 4.25)];
    let seen = seen.into_inner();
    assert!(
        seen.len() == 3 && seen.iter().zip(want).all(|(p, w)| near(Some(*p), w)),
        "{seen:?}"
    );
    // A user of PersonalSpace 2 finds the line spot shut by a wall 0.56 m off; the near side unseen, the far side
    // taken.
    let mut g = open_of(20);
    g.set_kind(11, 16, BLOCKED_KIND);
    let ring = UseRing {
        personal_space: 2.0,
        circle: crate::world::doors::no_patch_radius(2.0),
        ..door_ring()
    };
    let seen = std::cell::RefCell::new(Vec::new());
    let found = ring_spot(
        &g,
        Some(&one_cell_patch()),
        Vec2::new(8.25, 5.25),
        ring,
        &|p| {
            seen.borrow_mut().push(p);
            seen.borrow().len() >= 2
        },
        &SafeProbe::default(),
    );
    let (near_side, far_side) = (Vec2::new(5.25, 7.75), Vec2::new(5.25, 2.75));
    let seen = seen.into_inner();
    assert!(
        seen.len() == 2 && near(Some(seen[0]), near_side) && near(Some(seen[1]), far_side),
        "{seen:?}"
    );
    assert!(near(found, far_side), "{found:?}");
    // A user left where it is: no spot tested, even on a grid of walls with nothing seen.
    let walls = make(vec![BLOCKED_KIND; 400], 20);
    let asked = std::cell::Cell::new(0);
    for user in [Vec2::new(5.4, 5.3), Vec2::new(5.9, 5.25)] {
        let got = ring_spot(
            &walls,
            Some(&one_cell_patch()),
            user,
            door_ring(),
            &|_| {
                asked.set(asked.get() + 1);
                false
            },
            &SafeProbe::default(),
        );
        assert_eq!(got, Some(user));
    }
    assert_eq!(asked.get(), 0);
}

/// When a placeable with no patch is used, the placeable shall make the one spot the user within the circle about it,
/// else the circle's rim toward the user. [MeleeRingSpot 0x0074F240: 0x0074F31B-0x0074F3B8, the rim included; retry
/// skips it, 0x0074F47D]
#[test]
fn with_no_patch_the_spot_is_on_the_circle_about_the_placeable() {
    struct Case {
        name: &'static str,
        user: Vec2,
        retry: bool,
        spot: Vec2,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "within the circle (2 m)", user: Vec2::new(6.0, 5.0), retry: false, spot: Vec2::new(6.0, 5.0) },
        Case { name: "on the circle", user: Vec2::new(7.0, 5.0), retry: false, spot: Vec2::new(7.0, 5.0) },
        Case { name: "past it east: the rim", user: Vec2::new(9.0, 5.0), retry: false, spot: Vec2::new(7.0, 5.0) },
        Case { name: "past it south: the rim", user: Vec2::new(5.0, 2.0), retry: false, spot: Vec2::new(5.0, 3.0) },
        Case { name: "retry: the search about the placeable", user: Vec2::new(9.0, 5.0), retry: true, spot: PLACE },
    ];
    let g = open_of(20);
    for case in cases {
        let ring = UseRing {
            retry: case.retry,
            ..plain_ring()
        };
        assert!(
            near(
                ring_spot(&g, None, case.user, ring, &|_| true, &SafeProbe::default()),
                case.spot
            ),
            "{}",
            case.name
        );
    }
}

/// When a spot is accepted, the placeable shall make it safe within 3 m (a door's 1.5 m), and failing that search about
/// the placeable's own place. [MeleeRingSpot 0x0074F240: 0x0074F54C, 0x0074F554, 0x0074F591, 0x0074F5A3-0x0074F611:
/// within max(half diagonal, 1) + 0.5 + R + InteractRadius; IsLocationSafe 0x0073DE70 for the user]
#[test]
fn an_accepted_spot_is_made_safe_within_its_reach_else_about_the_placeable() {
    // A wall of cell middles down x = 7.25 and IsFree at 2.5 m: safe at x 4.75 between two rows' middles.
    let mut g = open_of(20);
    for row in 0..20 {
        g.set_kind(row, 14, BLOCKED_KIND);
    }
    let probe = SafeProbe {
        half: 5.0,
        ..Default::default()
    };
    let user = Vec2::new(8.25, 5.25);
    let plain = ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &probe);
    assert!(near(plain, Vec2::new(4.75, 4.0)), "1.5 m from the line spot: {plain:?}");
    let door = ring_spot(&g, Some(&one_cell_patch()), user, door_ring(), &|_| true, &probe);
    assert!(
        near(door, Vec2::new(4.75, 5.0)),
        "none within 1.5 m: about the placeable: {door:?}"
    );
    // Nothing seen: the placeable's place, not the rectangle's centre (5.25, 5.25).
    let open = open_of(20);
    assert_eq!(
        ring_spot(
            &open,
            Some(&one_cell_patch()),
            user,
            door_ring(),
            &|_| false,
            &SafeProbe::default()
        ),
        Some(PLACE)
    );
    // Walled in to 2 m about it: reached on the ring at 2.25 m, within 1 + 0.5 + R (2). The user's probe has its path
    // radius (the parameters' radius, max(0.6 PerSpace, 0.1)), the one radius GetSafeLocation's IsLocationSafe tests.
    let mut walled = open_of(20);
    for row in 6..=13 {
        for column in 6..=13 {
            walled.set_kind(row, column, BLOCKED_KIND);
        }
    }
    let user_probe = SafeProbe {
        half: crate::ai::movement::path_search::Mover {
            size: plain_ring().personal_space,
            ..Default::default()
        }
        .stamp_radius(),
        ..Default::default()
    };
    let found = ring_spot(&walled, None, Vec2::new(9.0, 5.0), plain_ring(), &|_| true, &user_probe)
        .expect("the ring at 2.25 m");
    let off = found - PLACE;
    assert_eq!(off.x.abs().max(off.y.abs()), 2.25, "{found:?}");
    // MeleeRingSpot passes creatureCheck=0 to GetSafeLocation (0x0074F240).
    // The footprint ray still collides with a creature's controller (0x0073DE70).
    let line = Vec2::new(6.25, 5.25);
    let mut probe = SafeProbe {
        half: 0.3,
        ..Default::default()
    };
    let spot = |probe: &SafeProbe| {
        open.melee_ring_spot(
            Some(&one_cell_patch()),
            PLACE.extend(0.0),
            Vec3::Y,
            user.extend(0.0),
            plain_ring(),
            &|_| true,
            Some(&Ground::flat(0.0)),
            probe,
        )
        .expect("a safe spot")
        .xy()
    };
    assert_eq!(spot(&probe), line);
    probe.others.push(Placed {
        controller: Controller::new(1.7, 0.5),
        feet: line.extend(0.0),
    });
    let found = spot(&probe);
    let off = found - line;
    assert!(
        found.distance(line) > 1e-3 && off.x.abs().max(off.y.abs()) <= 3.0,
        "{found:?}"
    );
}

/// A 2 by 1 patch at (2, 2) turned toward +x covers rows 3 and 2 in column 4.
/// Its second cell before turning was in row 4, column 5.
const TURNED: [(i32, i32); 2] = [(3, 4), (2, 4)];
const UNTURNED: (i32, i32) = (4, 5);

/// Two quarter-metre patch cells in one half-metre grid cell.
fn fine_pair() -> WalkPatch {
    WalkPatch {
        columns: 2,
        rows: 1,
        cell: 0.25,
        base: Vec2::ZERO,
        padding: 0.125,
        cells: vec![1, 1],
    }
}

/// When a trap is detected, the placeable shall immediately add one, at most 3, to the counter under each of its turned
/// patch's cells, the kinds kept. [StampTrapPatch 0x0074E5E0: PUSH 0 at 0x0074E604; StampPlaceablePatch 0x00A46E60;
/// AddPlaceableCounter 0x00A490B0]
#[test]
fn a_detected_traps_patch_counts_every_cell_under_it() {
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let patch = WalkPatch {
        columns: 2,
        rows: 2,
        cells: vec![0],
        ..one_cell_patch()
    };
    let cells = [(4, 4), (4, 5), (5, 4), (5, 5)];
    let kinds = [0u8, 6, 8, OFF_GRID];
    for ((r, c), kind) in cells.into_iter().zip(kinds) {
        g.set_kind(r, c, kind);
    }
    g.count_patch(&patch, TRAP_AT, Vec3::Y);
    for ((r, c), kind) in cells.into_iter().zip(kinds) {
        assert_eq!((g.placeable_count(r, c), g.kind(r, c)), (1, kind), "({r}, {c})");
    }
    // Turned to its facing: a 2 by 1 patch faced +x counts along -y, and where it now stands.
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let (turned, unturned) = (TURNED, UNTURNED);
    let pair = WalkPatch {
        columns: 2,
        ..one_cell_patch()
    };
    g.count_patch(&pair, TRAP_AT, Vec3::X);
    assert!(
        turned.iter().all(|&(r, c)| g.placeable_count(r, c) == 1) && g.placeable_count(unturned.0, unturned.1) == 0
    );
    let elsewhere = Vec2::new(3.5, 3.5);
    g.count_patch(&pair, elsewhere, Vec3::X);
    assert_eq!(g.placeable_count(6, 7), 1);
    // Each patch cell adds one, and the count stops at 3.
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let cell = TRAP_CELL;
    g.count_patch(&fine_pair(), TRAP_AT, Vec3::Y);
    assert_eq!(g.placeable_count(cell.0, cell.1), 2);
    let mut g = open_of(TRAP_GRID_COLUMNS);
    g.count_patch(
        &WalkPatch {
            rows: 2,
            cells: vec![1; 4],
            ..fine_pair()
        },
        TRAP_AT,
        Vec3::Y,
    );
    assert_eq!(g.placeable_count(cell.0, cell.1), 3, "four patch cells: 3, not 4");
    // A cell past the grid changes nothing; the others are counted.
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let at = Vec2::new(4.5, 4.5);
    g.count_patch(&pair, at, Vec3::Y);
    let counted = (0..TRAP_GRID_COLUMNS)
        .flat_map(|r| (0..TRAP_GRID_COLUMNS).map(move |c| (r, c)))
        .filter(|&(r, c)| g.placeable_count(r, c) > 0)
        .count();
    assert_eq!((g.placeable_count(9, 9), counted), (1, 1));
    // A grid of no cells is left alone either way.
    let mut empty = make(Vec::new(), 0);
    empty.count_patch(&one_cell_patch(), TRAP_AT, Vec3::Y);
    empty.uncount_patch(&one_cell_patch(), TRAP_AT, Vec3::Y);
    assert!(empty.same_bytes(&make(Vec::new(), 0)));
}

/// When a trap's patch is taken off, the placeable shall immediately take one off, to a floor of 0, the counter of the
/// grid cell under each of its patch's cells, turned to its facing, the kinds kept. [UnstampTrapPatch 0x0074E640;
/// StampPlaceablePatch 0x00A46E60 mode 1 at 0x00A46F7D; RemovePlaceableCounter 0x00A49110]
#[test]
fn a_traps_patch_taken_off_uncounts_every_cell_under_it() {
    let (r, c) = TRAP_CELL;
    let mut g = open_of(TRAP_GRID_COLUMNS);
    g.set_kind(r, c, 6);
    g.count_patch(&one_cell_patch(), TRAP_AT, Vec3::Y);
    g.uncount_patch(&one_cell_patch(), TRAP_AT, Vec3::Y);
    assert_eq!((g.placeable_count(r, c), g.kind(r, c)), (0, 6));
    g.uncount_patch(&one_cell_patch(), TRAP_AT, Vec3::Y);
    assert_eq!((g.placeable_count(r, c), g.kind(r, c)), (0, 6), "no lower than 0");
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let patch = WalkPatch {
        columns: 2,
        rows: 2,
        cells: Vec::new(),
        ..one_cell_patch()
    };
    let cells = [(4, 4), (4, 5), (5, 4), (5, 5)];
    let kinds = [0u8, 6, 8, OFF_GRID];
    for ((r, c), kind) in cells.into_iter().zip(kinds) {
        g.set_kind(r, c, kind);
        g.add_counter(r, c);
        g.add_counter(r, c);
    }
    g.uncount_patch(&patch, TRAP_AT, Vec3::Y);
    for ((r, c), kind) in cells.into_iter().zip(kinds) {
        assert_eq!((g.placeable_count(r, c), g.kind(r, c)), (1, kind), "({r}, {c})");
    }
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let (turned, unturned) = (TURNED, UNTURNED);
    for (r, c) in turned.into_iter().chain([unturned]) {
        g.add_counter(r, c);
    }
    g.uncount_patch(
        &WalkPatch {
            columns: 2,
            ..one_cell_patch()
        },
        TRAP_AT,
        Vec3::X,
    );
    assert!(turned.iter().all(|&(r, c)| g.placeable_count(r, c) == 0));
    assert_eq!(
        g.placeable_count(unturned.0, unturned.1),
        1,
        "the unturned cell keeps its count"
    );
    let mut g = open_of(TRAP_GRID_COLUMNS);
    let cell = TRAP_CELL;
    g.count_patch(&fine_pair(), TRAP_AT, Vec3::Y);
    g.add_counter(cell.0, cell.1);
    g.uncount_patch(&fine_pair(), TRAP_AT, Vec3::Y);
    assert_eq!(g.placeable_count(cell.0, cell.1), 1, "two off, the third count left");
}
