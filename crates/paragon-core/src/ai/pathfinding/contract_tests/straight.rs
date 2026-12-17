//! The straight walk: whether a mover may walk the line between two points (`Pathfinder::CanWalkStraight` 0x00A4BB80),
//! as `World::CanWalkStraight` (0x00A46710) and `CanWalkStraightInArea` (0x00A46760) ask it of an area's grid and its
//! callers' flags ask it (`MovementPath::Direct` 0x00A626F0).

use super::*;

/// A class 0 mover one cell (0.5 m) wide: not wide.
const NARROW: Mover = Mover {
    size: 0.5,
    class: 0,
    budget: None,
};
/// A class 1 (ghost) mover of the same size.
const NARROW_GHOST: Mover = Mover {
    size: 0.5,
    class: 1,
    budget: None,
};
/// A class 0 mover wider than the cell.
const WIDE: Mover = Mover {
    size: 0.8,
    class: 0,
    budget: None,
};
/// A class 0 mover of size 1.0.
const BIG: Mover = Mover {
    size: 1.0,
    class: 0,
    budget: None,
};

/// The flag pairs a caller may give (flag A: a creature's stamp passes; flag B: the placeable counter is not asked).
#[derive(Clone, Copy, Debug)]
struct Flags {
    stamps_pass: bool,
    counter_unasked: bool,
}
const MIND_ALL: Flags = Flags {
    stamps_pass: false,
    counter_unasked: false,
};
const COUNTER_UNASKED: Flags = Flags {
    stamps_pass: false,
    counter_unasked: true,
};
const STAMPS_PASS: Flags = Flags {
    stamps_pass: true,
    counter_unasked: false,
};
const MIND_WALLS: Flags = Flags {
    stamps_pass: true,
    counter_unasked: true,
};
const EVERY_FLAG_PAIR: [Flags; 4] = [MIND_ALL, COUNTER_UNASKED, STAMPS_PASS, MIND_WALLS];

/// The line along row 5 from column 1 to column 8 of the open grid.
fn row_5_line(g: &WalkGrid) -> (Vec3, Vec3) {
    (g.centre(5, 1), g.centre(5, 8))
}

fn walks(g: &WalkGrid, (a, b): (Vec3, Vec3), m: Mover, f: Flags) -> bool {
    g.straight_walk(a, b, m.size, m.class, f.stamps_pass, f.counter_unasked)
}

/// When a straight walk is asked, the pathfinder shall immediately refuse it if a sample's cell is kind 7 or more, or,
/// with flag A clear, its mover's class's stamp kind (6 for class 0, else 5). [CanWalkStraight 0x00A4BB80:
/// 0x00A4BD5B-0x00A4BD91]
#[test]
fn a_straight_walk_is_refused_by_a_wall_or_the_movers_own_stamp_kind_on_the_line() {
    struct OnLine {
        name: &'static str,
        kind: u8,
        mover: Mover,
        flags: Flags,
        walks: bool,
    }
    #[rustfmt::skip]
    let rows = [
        OnLine { name: "open ground", kind: 0, mover: NARROW, flags: MIND_ALL, walks: true },
        OnLine { name: "kind 7, class 0", kind: DOOR, mover: NARROW, flags: MIND_WALLS, walks: false },
        OnLine { name: "kind 8, a ghost", kind: WALL, mover: NARROW_GHOST, flags: STAMPS_PASS, walks: false },
        OnLine { name: "kind 9, a big mover", kind: OUTSIDE, mover: BIG, flags: COUNTER_UNASKED, walks: false },
        OnLine { name: "kind 15", kind: 15, mover: NARROW, flags: MIND_ALL, walks: false },
        OnLine { name: "kind 6 refuses class 0", kind: STANDING, mover: NARROW, flags: COUNTER_UNASKED, walks: false },
        OnLine { name: "kind 6 with flag A passes class 0", kind: STANDING, mover: NARROW, flags: MIND_WALLS, walks: true },
        OnLine { name: "kind 6 never refuses a ghost", kind: STANDING, mover: NARROW_GHOST, flags: MIND_ALL, walks: true },
        OnLine { name: "kind 5 refuses a ghost", kind: GHOST, mover: NARROW_GHOST, flags: COUNTER_UNASKED, walks: false },
        OnLine { name: "kind 5 with flag A passes a ghost", kind: GHOST, mover: NARROW_GHOST, flags: MIND_WALLS, walks: true },
        OnLine { name: "kind 5 never refuses class 0", kind: GHOST, mover: NARROW, flags: MIND_ALL, walks: true },
    ];
    for row in rows {
        for at in [(5, 3), (5, 4)] {
            let mut g = open();
            g.set_kind(at.0, at.1, row.kind);
            assert_eq!(
                walks(&g, row_5_line(&g), row.mover, row.flags),
                row.walks,
                "{} at {at:?}",
                row.name
            );
        }
    }
    for flags in EVERY_FLAG_PAIR {
        for kind in [DOOR, WALL, OUTSIDE, 15] {
            for mover in [NARROW, NARROW_GHOST, BIG] {
                let mut g = open();
                g.set_kind(5, 4, kind);
                assert!(
                    !walks(&g, row_5_line(&g), mover, flags),
                    "kind {kind}, {mover:?}, {flags:?}"
                );
            }
        }
    }
}

/// When a straight walk is asked with the counter asked, the pathfinder shall immediately refuse it if a sample's own
/// cell has a placeable counter; a counter in a cell beside the line never refuses it. [CanWalkStraight 0x00A4BB80:
/// 0x00A4BD28-0x00A4BD39]
#[test]
fn a_straight_walk_is_refused_by_a_placeable_counter_on_its_own_cells_alone() {
    let mut g = open();
    for c in 0..10 {
        g.add_counter(4, c);
        g.add_counter(6, c);
    }
    assert!(
        walks(&g, row_5_line(&g), NARROW, MIND_ALL),
        "counters all along the rows beside the line"
    );
    g.add_counter(5, 4);
    assert!(!walks(&g, row_5_line(&g), NARROW, MIND_ALL), "a counter on the line");
    assert!(
        !walks(&g, row_5_line(&g), NARROW, STAMPS_PASS),
        "flag A does not change it"
    );
    assert!(
        walks(&g, row_5_line(&g), NARROW, COUNTER_UNASKED),
        "the counter unasked"
    );
    let mut g = open();
    g.bytes[5 * 10 + 4] |= 0x10;
    assert!(
        !g.direct(centre(&g, 5, 1), centre(&g, 5, 8), NARROW),
        "a counter of 1 by its bits"
    );
}

/// When a straight walk is asked, the pathfinder shall immediately refuse it if a sample's cell differs in height from
/// the last sample's by more than 0.5 m, off the grid or with no heights infinitely. [CanWalkStraight 0x00A4BB80:
/// 0x00A4BDF1-0x00A4BE01; CellHeightDifference 0x00A49320]
#[test]
fn a_straight_walk_is_refused_by_a_step_over_half_a_metre_between_samples() {
    struct Rise {
        name: &'static str,
        sixteenths: i16,
        forward: bool,
        walks: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Rise { name: "up 0.5 m", sixteenths: 8, forward: true, walks: true },
        Rise { name: "down 0.5 m", sixteenths: 8, forward: false, walks: true },
        Rise { name: "up 9/16 m", sixteenths: 9, forward: true, walks: false },
        Rise { name: "down 9/16 m", sixteenths: 9, forward: false, walks: false },
    ];
    for row in rows {
        let mut g = heighted(10, 10, vec![0; 100]);
        for c in 5..10 {
            set_height(&mut g, (5, c), row.sixteenths);
        }
        let (a, b) = row_5_line(&g);
        let line = if row.forward { (a, b) } else { (b, a) };
        assert_eq!(walks(&g, line, NARROW, MIND_ALL), row.walks, "{}", row.name);
    }
    let mut g = heighted(10, 10, vec![0; 100]);
    let (a, b) = row_5_line(&g);
    assert!(walks(&g, (a, a), NARROW, MIND_ALL), "a walk in one cell");
    g.heights = Arc::new(Vec::new());
    assert!(!walks(&g, (a, b), NARROW, MIND_ALL), "no heights: no straight walk");
    assert!(
        !walks(&g, (a, a), NARROW, MIND_ALL),
        "not even within one cell: the first sample against itself"
    );
    assert!(!walks(&g, (a, b), NARROW, MIND_WALLS), "whatever the flags");
    let mut h = open();
    h.height_unit = 1.0;
    Arc::make_mut(&mut h.heights)[5 * 10 + 4] = 1;
    assert!(
        !h.direct(centre(&h, 5, 1), centre(&h, 5, 8), NARROW),
        "a metre's step on the line"
    );
    let g = open();
    assert!(
        walks(&g, (g.centre(5, 5), g.centre(5, 8)), NARROW, MIND_WALLS),
        "inside the grid"
    );
    assert!(
        !walks(&g, (g.centre(5, 5), g.centre(5, 12)), NARROW, MIND_WALLS),
        "a sample off the grid"
    );
}

/// When a straight walk is asked for a mover larger than the cell, the pathfinder shall immediately refuse it if any of
/// the nine cells about a sample is blocked; one cell's size or NaN is narrow. [CanWalkStraight 0x00A4BB80:
/// 0x00A4BC3B-0x00A4BC44; MovementPath::Direct 0x00A626F0: 0x00A626FE-0x00A6270B]
#[test]
fn a_wide_movers_straight_walk_is_refused_by_any_blocked_cell_about_a_sample() {
    struct Size {
        name: &'static str,
        size: f32,
        walks: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Size { name: "a cell's size is narrow", size: 0.5, walks: true },
        Size { name: "not a number is narrow", size: f32::NAN, walks: true },
        Size { name: "one float step over the cell is wide", size: f32::from_bits(0.5f32.to_bits() + 1), walks: false },
        Size { name: "0.8 is wide", size: 0.8, walks: false },
    ];
    // A pocket: blocked cells about (5, 5) that leave no four ring places in a row empty.
    let mut g = open();
    g.set_kind(4, 4, DOOR);
    g.set_kind(5, 6, DOOR);
    g.set_kind(6, 4, DOOR);
    let spot = g.centre(5, 5);
    let near = spot + Vec3::new(0.1, 0.0, 0.0);
    for row in rows {
        let m = Mover {
            size: row.size,
            ..NARROW
        };
        assert_eq!(walks(&g, (spot, near), m, COUNTER_UNASKED), row.walks, "{}", row.name);
    }
    assert!(
        g.direct(spot.xy(), near.xy(), NARROW),
        "the narrow mover's own straight walk"
    );
    assert!(!g.direct(spot.xy(), near.xy(), WIDE), "the wide mover's");
}

/// When a straight walk is asked, the walk grid shall take a mover as wide for RequestPath's own walk when its personal
/// space is over the cell, and for a search slice's walks when 0.6 of it is. [RequestPath 0x0073EA80; StepPath
/// 0x00A467A0: 0x00A467DB; CanWalkStraight 0x00A4BB80]
#[test]
fn wide_is_the_personal_space_for_the_request_and_the_stamp_radius_inside_a_search() {
    let mut corridor = open();
    for c in 3..=6 {
        corridor.set_kind(4, c, WALL);
        corridor.set_kind(6, c, WALL);
    }
    let between = Mover {
        size: 1.2 * corridor.cell,
        ..Mover::default()
    };
    let (a, b) = (centre(&corridor, 5, 1), centre(&corridor, 5, 8));
    assert!(!corridor.direct(a, b, between), "wide by personal space");
    assert!(
        corridor.straight_walk(
            a.extend(0.0),
            b.extend(0.0),
            between.stamp_radius(),
            between.class,
            false,
            false
        ),
        "narrow by stamp radius"
    );
}

/// When a narrow mover's straight walk is asked, the pathfinder shall immediately refuse it if the blocked neighbours
/// over the whole line leave four places in a row of the eight empty and some blocked. [CanWalkStraight 0x00A4BB80:
/// 0x00A4BCD8-0x00A4BD10, 0x00A4BDAF]
#[test]
fn a_narrow_movers_straight_walk_is_refused_by_walls_on_one_side_alone() {
    struct Sides {
        name: &'static str,
        walls: &'static [((i32, i32), (i32, i32))],
        walks: bool,
    }
    // Each wall a row from one column to another, inclusive.
    #[rustfmt::skip]
    let rows = [
        Sides { name: "in the open", walls: &[], walks: true },
        Sides { name: "a wall along one side", walls: &[((4, 0), (4, 9))], walks: false },
        Sides { name: "walls along both sides", walls: &[((4, 0), (4, 9)), ((6, 0), (6, 9))], walks: true },
        Sides { name: "walls on one side of a stretch", walls: &[((4, 3), (4, 6))], walks: false },
        Sides { name: "walls on both sides of a stretch", walls: &[((4, 4), (4, 5)), ((6, 4), (6, 5))], walks: true },
        Sides { name: "the first half's wall alone", walls: &[((4, 0), (4, 4))], walks: false },
        Sides { name: "one side for the first half, the other for the second", walls: &[((4, 0), (4, 4)), ((6, 5), (6, 9))], walks: true },
        Sides { name: "a line whose own cell is blocked", walls: &[((4, 0), (4, 9)), ((6, 0), (6, 9)), ((5, 3), (5, 3))], walks: false },
    ];
    for row in rows {
        let mut g = open();
        for &((r, from), (_, to)) in row.walls {
            for c in from..=to {
                g.set_kind(r, c, WALL);
            }
        }
        assert_eq!(walks(&g, row_5_line(&g), NARROW, MIND_ALL), row.walks, "{}", row.name);
    }
    let mut g = open();
    let spot = centre(&g, 5, 5);
    let near = spot + Vec2::new(0.1, 0.0);
    g.set_kind(4, 4, DOOR);
    assert!(!g.direct(spot, near, NARROW), "a lone blocked neighbour is one side");
}

/// When a straight walk is asked, the pathfinder shall immediately sample it every half cell over its 3-D length along
/// its ground unit (+x for a vertical line), each in cell trunc(offset / cell + 0.5). [internal; CanWalkStraight
/// 0x00A4BB80: 0x00A4BBDA-0x00A4BC08, 0x00A4BC76; Vector3::Normalized 0x00451A30]
#[test]
fn a_straight_walk_is_sampled_by_its_3d_length_along_the_ground() {
    struct Samples {
        name: &'static str,
        wall: (i32, i32),
        from: Vec3,
        to: Vec3,
        walks: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Samples { name: "a level 2 m line does not reach a wall 1 m past its end", wall: (5, 7), from: Vec3::new(0.75, 2.75, 0.0), to: Vec3::new(2.75, 2.75, 0.0), walks: true },
        Samples { name: "climbing 3 m it is sampled about 3.6 m along", wall: (5, 7), from: Vec3::new(0.75, 2.75, 0.0), to: Vec3::new(2.75, 2.75, 3.0), walks: false },
        Samples { name: "a drop as a climb", wall: (5, 7), from: Vec3::new(0.75, 2.75, 3.0), to: Vec3::new(2.75, 2.75, 0.0), walks: false },
        Samples { name: "a vertical line walks 2 m along +x", wall: (5, 6), from: Vec3::new(1.75, 2.75, 0.0), to: Vec3::new(1.75, 2.75, 2.0), walks: false },
        Samples { name: "the same ends level: one sample", wall: (5, 6), from: Vec3::new(1.75, 2.75, 0.0), to: Vec3::new(1.75, 2.75, 0.0), walks: true },
        Samples { name: "nothing toward -x", wall: (5, 0), from: Vec3::new(1.75, 2.75, 0.0), to: Vec3::new(1.75, 2.75, 2.0), walks: true },
        Samples { name: "no length: a wall two cells off is not reached", wall: (5, 7), from: Vec3::new(2.75, 2.75, 0.0), to: Vec3::new(2.75, 2.75, 0.0), walks: true },
        Samples { name: "no length: its own cell blocked", wall: (5, 5), from: Vec3::new(2.75, 2.75, 0.0), to: Vec3::new(2.75, 2.75, 0.0), walks: false },
        Samples { name: "local (-0.2, -0.2) truncates to cell (0, 0), not (-1, -1)", wall: (0, 0), from: Vec3::new(-0.2, -0.2, 0.0), to: Vec3::new(-0.2, -0.2, 0.0), walks: false },
    ];
    for row in rows {
        let mut g = open();
        g.set_kind(row.wall.0, row.wall.1, WALL);
        assert_eq!(
            walks(&g, (row.from, row.to), NARROW, MIND_ALL),
            row.walks,
            "{}",
            row.name
        );
    }
    let g = open();
    let p = Vec3::new(-0.2, -0.2, 0.0);
    assert!(
        walks(&g, (p, p), NARROW, MIND_ALL),
        "the same point with the cell clear"
    );
}

/// When a straight walk is asked of an area, the pathfinding world shall immediately answer false where the area has no
/// grid, whatever the flags, else the grid's walk under the caller's flags for the pathfinder's mover as the last
/// search left it, whoever asks. [World::CanWalkStraight 0x00A46710: 0x00A46728-0x00A4674E; CanWalkStraightInArea
/// 0x00A46760: 0x00A46771-0x00A46799; the pathfinder's +0xC4 and +0xC0, set by RequestPath 0x0073EA80 and StepPath
/// 0x00A467A0]
#[test]
fn an_areas_straight_walk_is_its_grids_for_the_pathfinders_mover_and_false_with_no_grid() {
    use crate::ai::pathfinding::area_grids::PathfinderMover;
    let (a, b) = (Vec3::new(1.0, 1.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
    let (mut w, area) = crate::test_support::world();
    let asker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    for f in EVERY_FLAG_PAIR {
        assert!(
            !w.can_walk_straight(area, a, b, f.stamps_pass, f.counter_unasked),
            "no grid, {f:?}"
        );
    }
    // CanWalkStraight (0x00A4BB80) with the four flag pairs in EVERY_FLAG_PAIR
    // order. Entries give class 0 then ghost, independent of the grid implementation.
    let any = [true; 4];
    let none = [false; 4];
    let stamp = [false, false, true, true];
    let counter = [false, true, false, true];
    for (kind, counted, normal, ghost) in [
        (0, false, any, any),
        (STANDING, false, stamp, any),
        (GHOST, false, any, stamp),
        (0, true, counter, counter),
        (DOOR, false, none, none),
        (WALL, false, none, none),
    ] {
        let mut g = open();
        g.set_kind(4, 4, kind);
        if counted {
            g.add_counter(4, 4);
        }
        let line = (g.centre(4, 1), g.centre(4, 8));
        crate::test_support::give_walk_grid(&mut w, asker, g);
        for (m, expected) in [(NARROW, normal), (NARROW_GHOST, ghost)] {
            w.set_pathfinder_mover(PathfinderMover {
                size: m.size,
                class: m.class,
            });
            for (f, walks) in EVERY_FLAG_PAIR.into_iter().zip(expected) {
                assert_eq!(
                    w.can_walk_straight(area, line.0, line.1, f.stamps_pass, f.counter_unasked),
                    walks,
                    "kind {kind}, counted {counted}, {m:?}, {f:?}"
                );
            }
        }
    }
    // An area with no grid gives LookAheadApproach no clear waypoint: the path is left as it was.
    let (bare, bare_area) = crate::test_support::world();
    let original = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
    let mut path = original.clone();
    let cut = crate::game::approach::look_ahead_approach(
        &mut path,
        1,
        Vec3::ZERO,
        Vec3::new(3.0, 0.0, 0.0),
        crate::game::approach::LOOK_AHEAD_BUDGET,
        |p, q| bare.can_walk_straight(bare_area, p, q, true, true),
        || 0.0,
    );
    assert!(!cut);
    assert_eq!(path, original);
}

/// When a caller asks the straight walk, the pathfinder shall immediately answer under its flags: RequestPath minds
/// stamps and counters, ChooseAwayGoal stamps, SlotLocation and LookAheadApproach walls. [MovementPath::Direct
/// 0x00A626F0; RequestPath 0x0073ED8C; ChooseAwayGoal 0x007A5788, 0x007A58D4; SlotLocation 0x00760766;
/// LookAheadApproach 0x00A62C90]
#[test]
fn each_caller_of_the_straight_walk_minds_what_its_flags_say() {
    struct Caller {
        name: &'static str,
        flags: Flags,
        stamp_blocks: bool,
        counter_blocks: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Caller { name: "RequestPath's Direct(0, 0)", flags: MIND_ALL, stamp_blocks: true, counter_blocks: true },
        Caller { name: "ChooseAwayGoal's Direct(0, 1)", flags: COUNTER_UNASKED, stamp_blocks: true, counter_blocks: false },
        Caller { name: "Direct(1, 0)", flags: STAMPS_PASS, stamp_blocks: false, counter_blocks: true },
        Caller { name: "SlotLocation's and LookAheadApproach's (1, 1)", flags: MIND_WALLS, stamp_blocks: false, counter_blocks: false },
    ];
    for row in rows {
        let mut stamped = open();
        stamped.set_kind(5, 4, STANDING);
        assert_eq!(
            !walks(&stamped, row_5_line(&stamped), NARROW, row.flags),
            row.stamp_blocks,
            "{}: a stamp",
            row.name
        );
        let mut counted = open();
        counted.add_counter(5, 4);
        assert_eq!(
            !walks(&counted, row_5_line(&counted), NARROW, row.flags),
            row.counter_blocks,
            "{}: a counter",
            row.name
        );
        let mut both = open();
        both.add_counter(5, 4);
        both.set_kind(5, 5, STANDING);
        let blocked = row.stamp_blocks || row.counter_blocks;
        assert_eq!(
            !walks(&both, row_5_line(&both), NARROW, row.flags),
            blocked,
            "{}: both",
            row.name
        );
    }
    let mut g = open();
    g.set_kind(5, 4, STANDING);
    assert!(
        !g.direct(centre(&g, 5, 1), centre(&g, 5, 8), NARROW),
        "WalkGrid::direct is RequestPath's (0, 0)"
    );
    g.set_kind(5, 4, 0);
    assert!(g.direct(centre(&g, 5, 1), centre(&g, 5, 8), NARROW), "cleared: open");
}
