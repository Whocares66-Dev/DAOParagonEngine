//! A creature's stamp on its area's walk grid: when it is placed (`CCCreature::PlaceObstacle` 0x006A3BC0), how it is
//! written and taken back (`MovementPath::SetObstacle` 0x00A629F0, `LiftObstacle` 0x00A627D0, the stamper
//! `Pathfinding::World::StampCreature` 0x00A469C0, the ring counter 0x00A491A0), its record's size (`SetRadius`
//! 0x00A62730, `SetupMovementPath` 0x006A2A40), and what the grid's readers make of it.

use super::*;
use crate::ai::movement::Motion;
use crate::ai::movement::creature_stamps::StampSync;
use crate::ai::pathfinding::CreatureStamp;

/// An ordinary creature's core kind.
const STANDING: u8 = 6;
/// A ghost's core kind.
const GHOST: u8 = 5;
/// The kind a lifted core is given.
const LIFTED: u8 = 1;
/// A ring counter's most (two bits).
const RING_MOST: u8 = 3;
/// The ring counter's shift in a cell's byte (bits 6 and 7).
const RING_SHIFT: u8 = 6;
/// A human's PersonalSpace.
const HUMAN: f32 = 0.35;
/// An ogre's, much bigger.
const OGRE: f32 = 1.5;

/// A 20 by 20 open grid of half-metre cells, every cell kind 1.
fn ones() -> WalkGrid {
    ones_of(20)
}

/// An open grid of `side` square, every cell kind 1.
fn ones_of(side: i32) -> WalkGrid {
    WalkGrid::test_grid(vec![1u8; (side * side) as usize], side)
}

/// A hard, ordinary stamp at (x, y) of PersonalSpace `ps`.
fn at(x: f32, y: f32, ps: f32) -> CreatureStamp {
    CreatureStamp {
        position: Vec2::new(x, y),
        personal_space: ps,
        ghost: false,
        soft: false,
    }
}

/// `stamp` made soft.
fn soft(stamp: CreatureStamp) -> CreatureStamp {
    CreatureStamp { soft: true, ..stamp }
}

/// `stamp` made a ghost's.
fn ghost(stamp: CreatureStamp) -> CreatureStamp {
    CreatureStamp { ghost: true, ..stamp }
}

/// A mover of PersonalSpace `size` and class byte `class`, unbounded in time.
fn mover(size: f32, class: u8) -> Mover {
    Mover {
        size,
        class,
        budget: None,
    }
}

/// The cells whose byte meets `f`.
fn count(g: &WalkGrid, f: impl Fn(u8) -> bool) -> usize {
    cell_bytes(g).iter().filter(|b| f(**b)).count()
}

/// The cells of kind `kind`.
fn of_kind(g: &WalkGrid, kind: u8) -> usize {
    count(g, |b| b & 0x0F == kind)
}

/// The cells with a ring counter.
fn ringed(g: &WalkGrid) -> usize {
    count(g, |b| b >> RING_SHIFT != 0)
}

/// What a caller of `PlaceObstacle` does with its answer: the stamp placed, or nothing done at all.
fn place_obstacle(g: &mut WalkGrid, id: u32, dead: bool, active: bool, stamp: CreatureStamp) {
    if let Some(stamp) = CreatureStamp::place_obstacle(dead, active, stamp) {
        g.place_creature(id, stamp);
    }
}

/// When a creature's stamp is placed, the creature's movement shall immediately write it at its position if it is alive
/// and its active byte is set, else place nothing. [CCCreature::PlaceObstacle 0x006A3BC0: 0x006A3BCC, 0x006A3BD2
/// (+0x2C5 alone, a pending deactivation still places), 0x006A3C09; the old stamp kept]
#[test]
fn only_a_living_active_creature_places_its_stamp() {
    struct Case {
        name: &'static str,
        dead: bool,
        active: bool,
        placed: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "living and active", dead: false, active: true, placed: true },
        Case { name: "dead", dead: true, active: true, placed: false },
        Case { name: "inactive", dead: false, active: false, placed: false },
    ];
    for case in cases {
        let mut g = ones();
        g.place_creature(1, at(3.0, 3.0, HUMAN));
        let before = cell_bytes(&g);
        place_obstacle(&mut g, 1, case.dead, case.active, at(5.0, 5.0, HUMAN));
        let want = if case.placed {
            at(5.0, 5.0, HUMAN)
        } else {
            at(3.0, 3.0, HUMAN)
        };
        assert_eq!(g.creature_stamp(1), Some(&want), "{}", case.name);
        if case.placed {
            assert_eq!(
                (g.kind(9, 9), g.kind(6, 6), of_kind(&g, STANDING)),
                (STANDING, LIFTED, 4),
                "{}",
                case.name
            );
        } else {
            assert_eq!(cell_bytes(&g), before, "{}: the old stamp not lifted", case.name);
        }
    }
    // The active byte alone, not IsActive: a pending deactivation places.
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 0, Vec3::new(5.0, 5.0, 0.0));
    let o = w.activity_mut(c).unwrap();
    (o.active, o.deactivating) = (true, true);
    assert!(!o.is_active(), "IsActive answers false with the deactivation pending");
    let mut g = ones();
    place_obstacle(&mut g, c, false, o.active, at(5.0, 5.0, HUMAN));
    assert_eq!(
        (g.creature_stamp(c), of_kind(&g, STANDING)),
        (Some(&at(5.0, 5.0, HUMAN)), 4)
    );
}

/// When a creature's stamp is placed, the creature's movement shall make it soft in movement states 1 and 2, hard (kind
/// 6) in 0, 3 and 4, and a ghost's (kind 5) for the ghost flag. [CCCreature::PlaceObstacle 0x006A3BC0:
/// 0x006A3BDA-0x006A3C05; a soft stamp counters only, a ghost's no ring]
#[test]
fn a_stamp_is_soft_only_while_walking_or_running() {
    struct Case {
        name: &'static str,
        motion: Motion,
        running: bool,
        soft: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "standing", motion: Motion::Idle, running: false, soft: false },
        Case { name: "walking", motion: Motion::Moving, running: false, soft: true },
        Case { name: "running", motion: Motion::Moving, running: true, soft: true },
        Case { name: "stopping", motion: Motion::Stopping, running: false, soft: false },
        Case { name: "turning", motion: Motion::Turning, running: false, soft: false },
    ];
    for case in cases {
        let c = MovementController::<()> {
            motion: case.motion,
            running: case.running,
            ..Default::default()
        };
        assert_eq!(c.stamps_soft(), case.soft, "{}", case.name);
        let mut g = ones();
        place_obstacle(
            &mut g,
            1,
            false,
            true,
            CreatureStamp {
                soft: c.stamps_soft(),
                ..at(5.0, 5.0, HUMAN)
            },
        );
        assert_eq!(of_kind(&g, STANDING), if case.soft { 0 } else { 4 }, "{}", case.name);
        assert!(ringed(&g) > 0, "{}: a ring either way", case.name);
    }
    let mut g = ones();
    place_obstacle(&mut g, 1, false, true, ghost(at(5.0, 5.0, HUMAN)));
    assert_eq!(g.creature_stamp(1).map(|s| s.ghost), Some(true));
    assert_eq!((of_kind(&g, GHOST), of_kind(&g, STANDING), ringed(&g)), (4, 0, 0));
}

/// When a living, active creature stops, moves, changes its ghost flag or has no stamp, the creature's movement shall
/// place its stamp again; a new movement state or PersonalSpace alone shall not. [PlaceObstacle 0x006A3BC0 from
/// StopMovement 0x006A9455, OnPositionChanged 0x006B60A3, SetGhost 0x006BBFC0, AddToArea 0x006B3070]
#[test]
fn a_stamp_is_placed_again_at_a_stop_a_move_a_ghost_flag_or_a_first_placing() {
    struct Case {
        name: &'static str,
        placed: Option<CreatureStamp>,
        now: CreatureStamp,
        stopped: bool,
        again: bool,
    }
    let here = at(5.0, 5.0, HUMAN);
    let walking = soft(here);
    #[rustfmt::skip]
    let cases = [
        Case { name: "a stop where nothing else changed", placed: Some(walking), now: here, stopped: true, again: true },
        Case { name: "a walk cancelled where it stands: kept soft", placed: Some(walking), now: here, stopped: false, again: false },
        Case { name: "setting off: kept hard until a step", placed: Some(here), now: walking, stopped: false, again: false },
        Case { name: "a move", placed: Some(here), now: at(5.25, 5.0, HUMAN), stopped: false, again: true },
        Case { name: "the ghost flag", placed: Some(here), now: ghost(here), stopped: false, again: true },
        Case { name: "no stamp yet", placed: None, now: here, stopped: false, again: true },
        Case { name: "a new PersonalSpace alone", placed: Some(here), now: at(5.0, 5.0, HUMAN * 2.0), stopped: false, again: false },
    ];
    for case in cases {
        assert_eq!(
            CreatureStamp::placed_again(case.placed.as_ref(), &case.now, case.stopped),
            case.again,
            "{}",
            case.name
        );
    }
}

/// When a stamp is placed again, the walk grid shall in this order lift the old stamp, start a fresh record, write the
/// new one with the flags given and mark it placed. [SetObstacle 0x00A629F0: LiftObstacle at 0x00A629FC, the memset at
/// 0x00A62A4E, +0x40 at 0x00A62A56, StampCreature at 0x00A62A7C]
#[test]
fn placing_again_lifts_the_old_stamp_first_and_starts_a_fresh_record() {
    let mut g = ones();
    let before = cell_bytes(&g);
    g.place_creature(1, at(3.25, 3.25, HUMAN));
    g.place_creature(1, at(7.25, 7.25, HUMAN));
    assert_eq!(
        (g.kind(6, 6), g.ring_of(6, 7), g.kind(14, 14)),
        (LIFTED, 0, STANDING),
        "nothing left at the old place"
    );
    assert_eq!(of_kind(&g, STANDING), 1, "no second core");
    assert_eq!(
        (g.creature_stamp(1), g.stamped_creatures().collect::<Vec<_>>()),
        (Some(&at(7.25, 7.25, HUMAN)), vec![1])
    );
    g.lift_creature(1);
    assert_eq!(cell_bytes(&g), before);
    assert!(g.creature_stamp(1).is_none());
    // The flags given: a ghost, then soft, then hard, each over the last.
    let middle = at(7.25, 7.25, HUMAN);
    let mut g = ones();
    g.place_creature(1, ghost(middle));
    assert_eq!((g.kind(14, 14), g.ring_of(14, 15)), (GHOST, 0));
    g.place_creature(1, soft(middle));
    assert_eq!((g.kind(14, 14), g.ring_of(14, 14), g.ring_of(14, 15)), (LIFTED, 1, 1));
    g.place_creature(1, middle);
    assert_eq!((g.kind(14, 14), g.ring_of(14, 14)), (STANDING, 0));
    // Resizing via SetRadius before moving onto another creature's cell does not corrupt its core on the next lift.
    let mut g = ones();
    let shared = at(5.25, 5.25, HUMAN);
    g.place_creature(2, shared);
    g.place_creature(1, at(8.25, 8.25, HUMAN));
    assert!(g.set_radius(1, OGRE));
    g.place_creature(1, shared);
    g.lift_creature(1);
    assert_eq!(g.kind(10, 10), STANDING, "creature 2's core");
}

/// When a stamp is written, the walk grid shall make core the point's own cell whatever its distance, and each cell
/// whose middle is within the radius or whose d² - r² is under half a cell squared. [StampCreature 0x00A469C0:
/// 0x00A46B15, 0x00A46B6C, 0x00A46B7B; RowOfPoint 0x00A49410, ColumnOfPoint 0x00A4942F]
#[test]
fn a_stamps_core_is_its_own_cell_and_those_within_the_radius_or_half_a_cell_squared_past() {
    struct Case {
        name: &'static str,
        stamp: CreatureStamp,
        cores: &'static [(i32, i32)],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "west of the grid: column 0, 3 m off, alone", stamp: at(-3.0, 5.25, HUMAN), cores: &[(10, 0)] },
        Case { name: "radius 0.1, the east middle 0.35 off: 0.1125 < 0.125", stamp: at(5.4, 5.25, 0.0), cores: &[(10, 10), (10, 11)] },
        Case { name: "0.38 off: 0.1344, past", stamp: at(5.37, 5.25, 0.0), cores: &[(10, 10)] },
        Case { name: "radius 0.6 at a middle: the four neighbours", stamp: at(5.25, 5.25, 1.0), cores: &[(10, 10), (9, 10), (11, 10), (10, 9), (10, 11)] },
        Case { name: "a human at a middle: that cell", stamp: at(5.25, 5.25, HUMAN), cores: &[(10, 10)] },
        Case { name: "a human at a corner: the four about it", stamp: at(5.0, 5.0, HUMAN), cores: &[(9, 9), (9, 10), (10, 9), (10, 10)] },
    ];
    for case in cases {
        let mut g = ones();
        g.place_creature(1, case.stamp);
        for &(r, c) in case.cores {
            assert_eq!(g.kind(r, c), STANDING, "{}: ({r}, {c})", case.name);
        }
        assert_eq!(of_kind(&g, STANDING), case.cores.len(), "{}", case.name);
    }
    let mut g = ones();
    g.place_creature(1, at(5.25, 5.25, HUMAN));
    assert!(
        ringed(&g) > 8 && count(&g, |b| b & 0x0F == STANDING && b >> RING_SHIFT != 0) == 0,
        "a ring outside the core"
    );
    assert_eq!(g.creature_stamp(1).map(|s| s.soft), Some(false));
}

/// When a stamp is written, the walk grid shall step the ring counter of each cell past the core within the radius plus
/// 1.0 m (hard) or 0.5 m (soft), a soft core a counter step too, a ghost no ring. [StampCreature 0x00A469C0:
/// 0x00A46B85, 0x00A46B8E; the band 0x00AE7104]
#[test]
fn a_stamps_ring_reaches_its_band_past_the_radius() {
    struct Case {
        name: &'static str,
        ghost: bool,
        soft: bool,
        rings: &'static [((i32, i32), u8)],
        core: u8,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "hard: reach 1.1", ghost: false, soft: false, rings: &[((10, 10), 0), ((10, 11), 1), ((10, 12), 1), ((11, 12), 0), ((10, 13), 0)], core: STANDING },
        Case { name: "soft: reach 0.6", ghost: false, soft: true, rings: &[((10, 10), 1), ((10, 11), 1), ((11, 11), 0), ((10, 12), 0)], core: LIFTED },
        Case { name: "a ghost: no ring", ghost: true, soft: false, rings: &[((10, 10), 0), ((10, 11), 0), ((10, 12), 0)], core: GHOST },
        Case { name: "a soft ghost: its core a counter step", ghost: true, soft: true, rings: &[((10, 10), 1), ((10, 11), 0)], core: LIFTED },
    ];
    for case in cases {
        let mut g = ones();
        g.place_creature(
            1,
            CreatureStamp {
                ghost: case.ghost,
                soft: case.soft,
                ..at(5.25, 5.25, 0.0)
            },
        );
        assert_eq!(g.kind(10, 10), case.core, "{}", case.name);
        for &((r, c), ring) in case.rings {
            assert_eq!(g.ring_of(r, c), ring, "{}: ({r}, {c})", case.name);
        }
    }
    // The hard band is wider than the soft.
    let mut g = ones();
    g.place_creature(1, soft(at(5.0, 5.0, HUMAN)));
    let soft_ring = ringed(&g);
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    assert!(ringed(&g) > soft_ring);
}

/// When a stamp's core is written, the walk grid shall give each cell below kind 6 kind 6 (5 for a ghost), keeping its
/// top bits, and neither write nor record a cell of kind 6 or more. [StampCreature 0x00A469C0: 0x00A46BD6, 0x00A46BDF,
/// SETZ at 0x00A46C2C; SetCellKind 0x00A49550]
#[test]
fn a_core_takes_kind_6_or_5_and_skips_a_cell_already_6_or_more() {
    for (ghost, kind) in [(false, STANDING), (true, GHOST)] {
        let mut g = ones();
        set_byte(&mut g, 10 * 20 + 10, (2 << RING_SHIFT) | 3);
        g.place_creature(
            1,
            CreatureStamp {
                ghost,
                ..at(5.25, 5.25, 0.0)
            },
        );
        assert_eq!(
            (g.kind(10, 10), g.ring_of(10, 10)),
            (kind, 2),
            "ghost {ghost}: the top bits kept"
        );
    }
    let mut g = ones();
    g.set_kind(10, 10, 8);
    g.set_kind(9, 10, 7);
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    assert_eq!((g.kind(10, 10), g.kind(9, 10)), (8, 7), "kinds 7 and up are skipped");
    // A ghost over a standing creature leaves its 6, and the ghost's lift too.
    let mut g = ones();
    let middle = at(5.25, 5.25, 0.0);
    g.place_creature(1, middle);
    g.place_creature(2, ghost(middle));
    assert_eq!(g.kind(10, 10), STANDING);
    g.lift_creature(2);
    assert_eq!(g.kind(10, 10), STANDING);
    g.lift_creature(1);
    assert_eq!(g.kind(10, 10), LIFTED);
    // A second stamper on the same cells records nothing there: lifting the first clears the core it still stands on.
    let mut g = ones();
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    g.place_creature(2, at(5.0, 5.0, HUMAN));
    g.lift_creature(1);
    assert_eq!(
        g.kind(9, 9),
        LIFTED,
        "the engine's own: the second still stands there and its core is gone"
    );
}

/// When a ring cell is stepped, the walk grid shall add one to its counter while under 3, keeping the byte's low six
/// bits. [AddRingCounter 0x00A491A0: CMP EAX,3; JGE at 0x00A491D3, AND DL,0x3f at 0x00A491E1]
#[test]
fn a_ring_step_adds_one_under_3_and_keeps_the_low_six_bits() {
    struct Stamped {
        name: &'static str,
        id: u32,
        counter: u8,
    }

    let mut g = ones();
    let i = 10 * 20 + 11;
    let low = (2 << 4) | 3;
    set_byte(&mut g, i, low);
    let ringing = soft(at(5.25, 5.25, 0.0));
    #[rustfmt::skip]
    let stamps = [
        Stamped { name: "the first counts 1", id: 1, counter: 1 },
        Stamped { name: "the second 2", id: 2, counter: 2 },
        Stamped { name: "the third reaches the most", id: 3, counter: RING_MOST },
        Stamped { name: "the fourth stays at the most", id: 4, counter: RING_MOST },
        Stamped { name: "the fifth likewise", id: 5, counter: RING_MOST },
    ];
    for case in stamps {
        g.place_creature(case.id, ringing);
        let read = (g.ring_of(10, 11), byte(&g, i) & 0x3F);
        assert_eq!(read, (case.counter, low), "{}", case.name);
    }
    let mut g = ones();
    for id in 1..=5 {
        g.place_creature(id, at(5.0, 5.0, HUMAN));
    }
    assert!(cell_bytes(&g).iter().all(|b| b >> RING_SHIFT <= RING_MOST));
    for id in 1..=5 {
        g.lift_creature(id);
    }
    assert_eq!(ringed(&g), 0, "lifted in steps to a floor at 0");
}

/// `Pathfinding::World::StampCreature` (0x00A469C0): when a cell's 2-bit ring counter is already saturated at `3`
/// (`CellRingCounter < 3` at 0x00A46BF3..0x00A46BFB), a 4th+ overlapping stamp neither modifies the counter nor
/// records the cell, so lifting it leaves the first 3 creatures' crowd-avoidance rings intact.
#[test]
fn lifting_a_fourth_overlapping_stamp_keeps_saturated_ring_counters_intact() {
    for (name, stamp) in [
        ("hard ring", at(5.25, 5.25, 0.0)),
        ("soft footprint", soft(at(5.25, 5.25, 0.0))),
    ] {
        let mut g = ones();
        for id in 1..=5 {
            g.place_creature(id, stamp);
        }
        assert_eq!(g.ring_of(10, 11), RING_MOST, "{name}: saturated at 3");
        // Lifting the 4th and 5th creatures (which never incremented the saturated cell) must leave counter at 3.
        g.lift_creature(5);
        g.lift_creature(4);
        assert_eq!(
            g.ring_of(10, 11),
            RING_MOST,
            "{name}: lifting saturated stamps must not wipe overlapping rings"
        );
        // Lifting creatures 3, 2, 1 steps down 2 -> 1 -> 0.
        g.lift_creature(3);
        assert_eq!(g.ring_of(10, 11), 2, "{name}");
        g.lift_creature(2);
        assert_eq!(g.ring_of(10, 11), 1, "{name}");
        g.lift_creature(1);
        assert_eq!(g.ring_of(10, 11), 0, "{name}");
    }
}

/// When a stamp is lifted, the walk grid shall take it back as placed, at the radius then: cores still 5 or 6 to kind
/// 1, counters down one to 0. [LiftObstacle 0x00A627D0: 0x00A627DD, 0x00A627E5, PUSH 1 at 0x00A62808; StampCreature
/// 0x00A46C74; RemoveRingCounter 0x00A491F0; a creature with no stamp lifts nothing]
#[test]
fn a_lift_takes_the_stamp_back_as_it_was_placed() {
    let middle = at(5.25, 5.25, HUMAN);
    for stamp in [
        middle,
        soft(middle),
        ghost(middle),
        soft(ghost(middle)),
        at(5.0, 5.0, 0.45),
    ] {
        let mut g = ones();
        let before = cell_bytes(&g);
        g.place_creature(1, stamp);
        assert_ne!(cell_bytes(&g), before, "{stamp:?}");
        g.lift_creature(1);
        assert_eq!(cell_bytes(&g), before, "{stamp:?}");
        assert!(g.creature_stamp(1).is_none());
    }
    // A second lift, or one with no stamp placed, touches nobody's stamp.
    let mut g = ones();
    g.place_creature(1, middle);
    g.lift_creature(1);
    g.place_creature(2, middle);
    let placed = cell_bytes(&g);
    g.lift_creature(1);
    assert_eq!((cell_bytes(&g), g.creature_stamp(2)), (placed, Some(&middle)));
    // Growing into a standing mark 1.5 m east (past a human's reach and within an ogre's) skips that kind-6 cell and
    // leaves it untouched on lift.
    let mut g = ones();
    let far = 10 * 20 + 13;
    set_byte(&mut g, far, (1 << RING_SHIFT) | STANDING);
    let before = cell_bytes(&g);
    g.place_creature(1, middle);
    assert!(g.set_radius(1, OGRE));
    g.lift_creature(1);
    assert_eq!(cell_bytes(&g), before);
    // A core made a wall since is not taken back; a counter cleared since does not wrap; a kind 3 core comes back 1.
    let mut g = ones();
    g.place_creature(1, at(5.25, 5.25, 0.0));
    g.set_kind(10, 10, 8);
    let old = byte(&g, 10 * 20 + 12);
    set_byte(&mut g, 10 * 20 + 12, old & !(3 << RING_SHIFT));
    g.lift_creature(1);
    assert_eq!((g.kind(10, 10), g.ring_of(10, 12), g.ring_of(10, 11)), (8, 0, 0));
    let mut g = ones();
    g.set_kind(10, 10, 3);
    g.place_creature(1, middle);
    g.lift_creature(1);
    assert_eq!(g.kind(10, 10), LIFTED, "kind 1 whatever the cell was");
}

/// Shipped apr_base PerSpace of a Poisonous/Corrupted Spider (rows 59/57, shapechange 17008).
const SPIDER: f32 = 0.7;
/// Shipped apr_base PerSpace of a Black Bear (row 9, shapechange 17010).
const BEAR: f32 = 1.0;

/// When a placed creature's `PersonalSpace` grows or shrinks, `set_radius` shall cleanly lift its old footprint and
/// re-stamp at the new radius without corrupting any overlapping or adjacent creature's core or ring cells; an
/// unplaced creature or an unchanged `PersonalSpace` shall be a no-op. [Fixes vanilla `MovementPath::SetRadius`
/// 0x00A62730 bug (#458), which freed the old bit-record without lifting and filled the new buffer with 0xFF.]
#[test]
fn set_radius_lifts_and_restamps_cleanly_without_corrupting_neighbors() {
    // Overlapping neighbor at the exact same cell: no sequence of grows or shrinks ever wipes creature 2's kind-6 core
    // or ring counters, neither on set_radius nor on the subsequent lift.
    let middle = at(5.25, 5.25, HUMAN);
    let mut neighbor_only = ones();
    neighbor_only.place_creature(2, middle);
    let neighbor_bytes = cell_bytes(&neighbor_only);

    let sequences: &[(&str, &[f32], &[f32])] = &[
        ("no change", &[], &[]),
        ("human to spider to bear to ogre", &[], &[SPIDER, BEAR, OGRE]),
        ("record-size boundary 0.4 then 0.5", &[], &[0.4, 0.5]),
        ("grow then shrink back to human", &[], &[BEAR, HUMAN]),
        ("ogre shrunk to human then grown back", &[OGRE], &[HUMAN, OGRE]),
        (
            "multiple grows before and after placing",
            &[0.5, BEAR],
            &[OGRE, HUMAN, SPIDER],
        ),
    ];
    for &(name, before, after) in sequences {
        let mut g = ones();
        g.place_creature(2, middle);
        for &ps in before {
            assert!(!g.set_radius(1, ps), "{name}: unplaced set_radius must be a no-op");
        }
        g.place_creature(1, middle);
        let mut current = HUMAN;
        for &ps in after {
            let changed = g.set_radius(1, ps);
            assert_eq!(changed, ps != current, "{name}: set_radius({ps})");
            current = ps;
            assert_eq!(
                g.creature_stamp(1),
                Some(&at(5.25, 5.25, ps)),
                "{name}: stamp updated to {ps}"
            );
            assert_eq!(g.kind(10, 10), STANDING, "{name}: creature 2's core intact after {ps}");
        }
        g.lift_creature(1);
        assert_eq!(
            cell_bytes(&g),
            neighbor_bytes,
            "{name}: lifting creature 1 restores grid to creature 2 alone"
        );
    }

    // Adjacent neighbor whose core (10, 11) lies outside creature 1's human core (10, 10) but inside its grown bear/ogre
    // core, with overlapping rings: growing expands creature 1's footprint while skipping creature 2's core, shrinking
    // removes the extra cells cleanly (no stale footprint), and lifting restores creature 2's exact bytes.
    let neighbor_pos = at(5.75, 5.25, HUMAN);
    let mut expected_neighbor = ones();
    expected_neighbor.place_creature(2, neighbor_pos);
    let expected_neighbor_bytes = cell_bytes(&expected_neighbor);

    let mut g = ones();
    g.place_creature(2, neighbor_pos);
    g.place_creature(1, at(5.25, 5.25, HUMAN));
    let human_pair_bytes = cell_bytes(&g);
    assert_eq!(g.kind(10, 11), STANDING, "neighbor core stamped");
    assert_eq!(g.kind(10, 9), LIFTED, "west cell is not in human core");

    // Grow Human -> Ogre: west cell (10, 9) becomes kind-6 core, neighbor core (10, 11) stays kind-6.
    assert!(g.set_radius(1, OGRE));
    assert_eq!(g.creature_stamp(1), Some(&at(5.25, 5.25, OGRE)));
    assert_eq!(g.kind(10, 9), STANDING, "ogre core expands west");
    assert_eq!(g.kind(10, 11), STANDING, "neighbor core preserved on growth");
    assert!(of_kind(&g, STANDING) > 2, "ogre stamps more core cells");

    // Shrink Ogre -> Human: extra ogre cells are cleared, grid matches original human pair byte-for-byte.
    assert!(g.set_radius(1, HUMAN));
    assert_eq!(g.creature_stamp(1), Some(&at(5.25, 5.25, HUMAN)));
    assert_eq!(g.kind(10, 9), LIFTED, "stale ogre core cell cleared on shrink");
    assert_eq!(
        cell_bytes(&g),
        human_pair_bytes,
        "shrinking back matches original two-human grid byte-for-byte"
    );

    // Grow again to Bear then lift creature 1: neighbor's cells are completely intact.
    assert!(g.set_radius(1, BEAR));
    g.lift_creature(1);
    assert_eq!(
        cell_bytes(&g),
        expected_neighbor_bytes,
        "lifting after growth leaves adjacent neighbor untouched"
    );

    // Unplaced creature: set_radius places nothing; unchanged PersonalSpace on a placed creature is a no-op.
    let mut g = ones();
    let empty = cell_bytes(&g);
    assert!(!g.set_radius(1, OGRE));
    assert_eq!((cell_bytes(&g), g.creature_stamp(1)), (empty, None));
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    let placed = cell_bytes(&g);
    assert!(!g.set_radius(1, HUMAN));
    assert_eq!(
        (cell_bytes(&g), g.creature_stamp(1)),
        (placed, Some(&at(5.0, 5.0, HUMAN)))
    );

    // Growing and shrinking preserve soft and ghost flags and match a fresh placement at the new PersonalSpace.
    for base in [soft(at(5.25, 5.25, HUMAN)), ghost(at(5.25, 5.25, HUMAN))] {
        let mut g = ones();
        g.place_creature(1, base);
        assert!(g.set_radius(1, BEAR));
        let want = CreatureStamp {
            personal_space: BEAR,
            ..base
        };
        let mut fresh = ones();
        fresh.place_creature(1, want);
        assert_eq!(g.creature_stamp(1), Some(&want));
        assert_eq!(cell_bytes(&g), cell_bytes(&fresh));
        assert!(g.set_radius(1, HUMAN));
        let mut fresh_back = ones();
        fresh_back.place_creature(1, base);
        assert_eq!(g.creature_stamp(1), Some(&base));
        assert_eq!(cell_bytes(&g), cell_bytes(&fresh_back));
    }
}

/// When a creature's movement path is set up, the creature's movement shall make its stamp radius 0.6 x PersonalSpace,
/// at least 0.1, the same as the pathfinder's mover's. [SetupMovementPath 0x006A2A40: 0x00B0F500, 0x00AE7D70;
/// MovementPath 0x00A62730; MovementParameters 0x00A62830]
#[test]
fn the_stamp_radius_is_six_tenths_of_the_personal_space_and_at_least_a_tenth() {
    struct Case {
        name: &'static str,
        ps: f32,
        radius: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a human", ps: HUMAN, radius: 0.21 },
        Case { name: "0.5", ps: 0.5, radius: 0.3 },
        Case { name: "1.0", ps: 1.0, radius: 0.6 },
        Case { name: "0: the least", ps: 0.0, radius: 0.1 },
        Case { name: "0.1: the least", ps: 0.1, radius: 0.1 },
        Case { name: "an ogre", ps: OGRE, radius: 0.9 },
    ];
    for case in cases {
        let r = at(0.0, 0.0, case.ps).radius();
        assert!((r - case.radius).abs() < 1e-6, "{}: {r}", case.name);
        assert_eq!(mover(case.ps, 0).stamp_radius(), r, "{}", case.name);
    }
}

/// Whenever an ordinary creature's hard stamp stands across a line, the walk grid shall refuse an ordinary mover's
/// straight walk over it and pass a ghost's and one over a soft stamp. [CanWalkStraight 0x00A4BB80; StampCreature
/// 0x00A469C0]
#[test]
fn a_hard_stamp_bars_an_ordinary_movers_straight_walk_and_not_a_ghosts() {
    let (human, ghostly) = (mover(HUMAN, 0), mover(HUMAN, 1));
    let (a, b) = (Vec2::new(1.0, 5.0), Vec2::new(9.0, 5.0));
    let mut g = ones();
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    assert!(!g.direct(a, b, human) && g.direct(a, b, ghostly));
    let route = g.find_route(a, b, human).expect("a route");
    assert!(route.points.len() > 2, "the search goes round: {:?}", route.points);
    // Lifted in place for its own search the line is clear; the stamp is back after; one with no stamp lifts nothing.
    let before = g.clone();
    assert!(g.with_lifted(1, |lifted| lifted.direct(a, b, human)));
    assert!(g.same_bytes(&before) && g.creature_stamp(1).is_some());
    assert!(!g.with_lifted(2, |same| same.direct(a, b, human)));
    let mut g = ones();
    g.place_creature(1, soft(at(5.0, 5.0, HUMAN)));
    assert!(g.direct(a, b, Mover::default()), "a soft stamp bars no straight walk");
}

/// If a mover's start lies in another creature's stamp and ring, then the pathfinder shall answer the whole route, not
/// moving it. [CircleClear 0x00A46FC0; StepOk 0x00A455C0; RunLeg 0x00A4D1F0: 0x00A4D3C0, a wide mover's failed first
/// leg followed by one that reaches; #429]
#[test]
fn a_start_inside_another_creatures_stamp_still_finds_the_whole_route() {
    // Two wolves 0.15 m apart as the Wilds pair at x about 912, shifted by (-900, -970).
    let (start, goal) = (Vec2::new(12.0, 8.3), Vec2::new(29.1, 18.4));
    let wolf = mover(0.8, 0);
    let mut g = ones_of(120);
    g.place_creature(2, at(12.1, 8.2, 0.8));
    g.place_creature(1, at(12.0, 8.3, 0.8));
    let (r, c) = g.cell_of(start);
    assert!(g.kind(r, c) >= GHOST, "the start cell is stamped");
    for lift in [false, true] {
        let route = if lift {
            g.with_lifted(1, |l| l.find_route(start, goal, wolf))
        } else {
            g.find_route(start, goal, wolf)
        };
        let route = route.expect("a route");
        assert!(
            route.barred.is_none() && route.moved_start.is_none(),
            "lift {lift}: not moved, not barred"
        );
        assert!(
            route.points.last().unwrap().xy().distance(goal) < 0.6,
            "lift {lift}: the whole route"
        );
    }
    let bear = mover(1.2, 0);
    assert!(bear.is_wide(g.cell));
    let mut g = ones_of(120);
    g.place_creature(2, at(12.1, 8.2, 0.8));
    g.place_creature(1, at(12.0, 8.3, 1.2));
    let (route, direct) = g.with_lifted(1, |l| {
        (
            l.find_route(start, goal, bear).expect("a route"),
            l.direct(start, goal, bear),
        )
    });
    assert!(
        route.points.last().unwrap().xy().distance(goal) < 0.6,
        "the whole route reaches the goal"
    );
    assert!(route.points.len() > 2 || direct, "{:?}", route.points);
}

// The stamps' sync: Paragon's once-a-frame pass in place of the life events (the open list's W3), whose rule is
// `crate::ai::movement::creature_stamps`.

/// A living creature's health.
const ALIVE: f32 = 10.0;
/// The DecayBehaviour whose corpse keeps its stamp (the death hook's test at 0x006B3647).
const DECAY_KEPT: i32 = 2;
/// Any other DecayBehaviour.
const DECAYS: i32 = 0;

/// apr_base's DecayBehaviour, the same for every appearance.
struct Decay(i32);

impl Data for Decay {
    fn decay_behaviour(&self, _: i32) -> Option<i32> {
        Some(self.0)
    }
}

/// A creature alive and active at (5, 5) in an area of its own whose walk grid is [`ones`], and the area.
pub(super) fn alive_in_its_area() -> (World, u32, u32) {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::new(5.0, 5.0, 0.0));
    crate::test_support::set_health(&mut w, c, ALIVE);
    let area = w.place(c).unwrap().area;
    w.set_walk_grid(
        area,
        ones(),
        Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
    );
    (w, c, area)
}

/// One sync over the creatures `drawn`, none with a movement controller; how many stamps it placed.
fn sync_drawn(sync: &mut StampSync, w: &mut World, area: u32, data: &dyn Data, drawn: &[u32]) -> u64 {
    sync.sync(
        w,
        area,
        data,
        drawn.iter().map(|&id| (id, None::<&mut MovementController>)),
    )
}

/// The stamp `area`'s grid holds for `c`.
fn stamp_of(w: &World, area: u32, c: u32) -> Option<CreatureStamp> {
    w.walk_grid(area).unwrap().creature_stamp(c).copied()
}

/// An object that leaves a loaded area cannot block that area's next route.
#[test]
fn an_area_transfer_moves_the_obstacle_and_destruction_removes_it() {
    use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, class_set_location};
    let (mut world, id, old) = alive_in_its_area();
    let mut sync = StampSync::default();
    sync_drawn(&mut sync, &mut world, old, &Decay(DECAYS), &[id]);
    assert!(stamp_of(&world, old, id).is_some());
    let next = world.add(
        crate::world::state::object::ObjectType::Area,
        "new",
        "new",
        world.module(),
        Vec3::ZERO,
    );
    let to = Vec3::new(6.0, 4.0, 0.0);
    class_set_location(
        &mut crate::game::Game::bare(&mut world),
        id,
        next,
        to,
        SET_LOCATION_MODE_MOVE,
    );
    assert!(stamp_of(&world, old, id).is_none(), "the old area is clear immediately");
    // The drawing can outlive the area change. Syncing the previous area must not put it back.
    sync_drawn(&mut sync, &mut world, old, &Decay(DECAYS), &[id]);
    assert!(stamp_of(&world, old, id).is_none());
    class_set_location(
        &mut crate::game::Game::bare(&mut world),
        id,
        old,
        to,
        SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(stamp_of(&world, old, id).map(|s| s.position), Some(to.xy()));
    world.destroy(id).unwrap();
    assert!(stamp_of(&world, old, id).is_none());
}

/// SetActive (0x006B5E27, 0x006B5E30) updates the grid while processing a script.
#[test]
fn activity_changes_block_and_open_a_route_before_frame_sync() {
    let (mut world, id, area) = alive_in_its_area();
    let crosses = |world: &World| {
        world
            .walk_grid(area)
            .unwrap()
            .direct(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), Mover::default())
    };
    assert!(crosses(&world));
    world.set_active(id, true);
    assert!(!crosses(&world), "even an already active creature is placed");
    world.set_active(id, false);
    assert!(crosses(&world), "a deactivated creature is lifted");
    world.set_active(id, true);
    assert!(!crosses(&world), "reactivation blocks the route again");
}

/// SetGhost changes the obstruction before the next grid read (0x006BBFEE, 0x006BC010, 0x006BC03B).
#[test]
fn ghost_changes_replace_the_live_footprint_before_frame_sync() {
    let (mut world, id, area) = alive_in_its_area();
    sync_drawn(&mut StampSync::default(), &mut world, area, &Decay(DECAYS), &[id]);
    for ghost in [true, false] {
        crate::game::effects::hand_items::set_ghost(&mut crate::game::Game::bare(&mut world), id, i32::from(ghost));
        assert_eq!(stamp_of(&world, area, id).unwrap().ghost, ghost);
    }
}

/// Open item W3: at the host's sync after client movement, the creature's movement shall stamp a drawn creature that
/// is alive and active, hard where it stands, and lift the stamp of one that has died, been made inactive or is no
/// longer drawn. [PlaceObstacle 0x006A3BC0: 0x006A3BCC, 0x006A3BD2; the death hook 0x006B3620; SetActive 0x006B5D90; a
/// creature gone lifted, where the engine's Destroy never lifts (DAOLib dev/PATHFINDING.md section 12, :265)]
#[test]
fn open_item_w3_the_sync_stamps_a_drawn_living_active_creature_and_lifts_the_others() {
    struct Case {
        name: &'static str,
        dead: bool,
        active: bool,
        drawn: bool,
        stamped: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "alive, active and drawn", dead: false, active: true, drawn: true, stamped: true },
        Case { name: "dead", dead: true, active: true, drawn: true, stamped: false },
        Case { name: "made inactive", dead: false, active: false, drawn: true, stamped: false },
        Case { name: "no longer drawn", dead: false, active: true, drawn: false, stamped: false },
    ];
    for case in cases {
        let (mut w, c, area) = alive_in_its_area();
        let mut sync = StampSync::default();
        assert_eq!(
            sync_drawn(&mut sync, &mut w, area, &Decay(DECAYS), &[c]),
            1,
            "{}",
            case.name
        );
        assert_eq!(
            stamp_of(&w, area, c).map(|s| (s.position, s.soft)),
            Some((Vec2::new(5.0, 5.0), false)),
            "{}: hard, where it stands",
            case.name
        );
        if case.dead {
            crate::test_support::set_health(&mut w, c, 0.0);
        }
        w.activity_mut(c).unwrap().active = case.active;
        let drawn: &[u32] = if case.drawn { std::slice::from_ref(&c) } else { &[] };
        sync_drawn(&mut sync, &mut w, area, &Decay(DECAYS), drawn);
        assert_eq!(stamp_of(&w, area, c).is_some(), case.stamped, "{}", case.name);
    }
}

/// Open item W3: at the host's sync, the creature's movement shall place a drawn creature's stamp again where a stop
/// was asked since the last sync, soft while its controller walks or runs and hard otherwise, and take the ask; with no
/// ask and no move it shall leave the stamp as it was placed. [PlaceObstacle 0x006A3BC0 from StopMovement 0x006A9430 at
/// 0x006A9455; the soft flag 0x006A3BDA; a change of the movement state alone places nothing]
#[test]
fn open_item_w3_the_sync_places_again_at_a_stop_asked_and_takes_the_ask() {
    let (mut w, c, area) = alive_in_its_area();
    let mut sync = StampSync::default();
    let mut walking = MovementController::<()> {
        motion: Motion::Moving,
        ..Default::default()
    };
    sync.sync(&mut w, area, &Decay(DECAYS), [(c, Some(&mut walking))]);
    assert_eq!(
        stamp_of(&w, area, c).map(|s| s.soft),
        Some(true),
        "first placed while walking: soft"
    );
    let mut stood = MovementController::<()>::default();
    assert_eq!(sync.sync(&mut w, area, &Decay(DECAYS), [(c, Some(&mut stood))]), 0);
    assert_eq!(
        stamp_of(&w, area, c).map(|s| s.soft),
        Some(true),
        "a walk ended with no stop asked: kept soft"
    );
    stood.obstacle_due = true;
    assert_eq!(sync.sync(&mut w, area, &Decay(DECAYS), [(c, Some(&mut stood))]), 1);
    assert_eq!(
        stamp_of(&w, area, c).map(|s| s.soft),
        Some(false),
        "the stop's stamp: hard"
    );
    assert!(!stood.obstacle_due, "the ask is taken");
}

/// Open item W3: when a drawn creature has died, the creature's movement shall keep its stamp at the sync where its
/// appearance's DecayBehaviour is 2 and it has not moved, and lift it otherwise. [the death hook 0x006B3620:
/// DecayBehaviour 2 at 0x006B3647 skips LiftObstacle; a later move lifts, the IsDead gate 0x006A3BCC refusing the new
/// stamp]
#[test]
fn open_item_w3_a_corpse_of_decay_behaviour_2_keeps_its_stamp_until_it_moves() {
    struct Case {
        name: &'static str,
        decay: i32,
        moved: bool,
        kept: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "DecayBehaviour 2, where it fell", decay: DECAY_KEPT, moved: false, kept: true },
        Case { name: "another DecayBehaviour", decay: DECAYS, moved: false, kept: false },
        Case { name: "DecayBehaviour 2, moved", decay: DECAY_KEPT, moved: true, kept: false },
    ];
    for case in cases {
        let (mut w, c, area) = alive_in_its_area();
        let data = Decay(case.decay);
        let mut sync = StampSync::default();
        sync_drawn(&mut sync, &mut w, area, &data, &[c]);
        crate::test_support::set_health(&mut w, c, 0.0);
        if case.moved {
            w.place_mut(c).unwrap().position = Vec3::new(6.0, 5.0, 0.0);
        }
        sync_drawn(&mut sync, &mut w, area, &data, &[c]);
        assert_eq!(stamp_of(&w, area, c).is_some(), case.kept, "{}", case.name);
    }
}

/// Open item W3 / #458: when a standing creature shapeshifts (e.g. Human -> Black Bear -> Human) next to another
/// stamped creature, `StampSync` shall cleanly lift its old footprint and re-stamp at the new `PersonalSpace` without
/// corrupting the neighboring creature's kind-6 core or ring cells.
#[test]
fn open_item_w3_the_sync_updates_a_shapeshifted_creatures_stamp_without_corrupting_neighbors() {
    const HUMAN_APR: i32 = 15;
    const BEAR_APR: i32 = 9;
    struct ShapeshiftData;
    impl Data for ShapeshiftData {
        fn m2da_float(&self, _table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
            (column == "PerSpace").then_some(match row {
                BEAR_APR => BEAR,
                _ => HUMAN,
            })
        }
    }

    let (mut w, area) = crate::test_support::world();
    w.set_walk_grid(
        area,
        ones(),
        Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
    );
    let neighbor = crate::test_support::creature(&mut w, area, 0, Vec3::new(5.25, 5.25, 0.0));
    let shifter = crate::test_support::creature(&mut w, area, 0, Vec3::new(5.25, 5.25, 0.0));
    for c in [neighbor, shifter] {
        crate::test_support::set_health(&mut w, c, ALIVE);
        w.model_state_mut(c).unwrap().appearance = HUMAN_APR;
    }

    let mut sync = StampSync::default();
    assert_eq!(sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor]), 1);
    let neighbor_only = cell_bytes(w.walk_grid(area).unwrap());

    assert_eq!(
        sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor, shifter]),
        1,
        "shifter placed alongside neighbor"
    );
    let both_human = cell_bytes(w.walk_grid(area).unwrap());

    // No change on steady frame: zero placements.
    assert_eq!(
        sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor, shifter]),
        0
    );

    // Shapeshift Human -> Black Bear without moving: cleanly updates stamp to Bear radius.
    w.model_state_mut(shifter).unwrap().appearance = BEAR_APR;
    assert_eq!(
        sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor, shifter]),
        1,
        "bear shapeshift re-stamps"
    );
    assert_eq!(stamp_of(&w, area, shifter), Some(at(5.25, 5.25, BEAR)));
    assert_eq!(w.walk_grid(area).unwrap().kind(10, 10), STANDING);
    assert_eq!(w.walk_grid(area).unwrap().kind(10, 9), STANDING, "bear core widens");

    // Shapeshift Black Bear -> Human without moving: cleanly shrinks back to Human radius.
    w.model_state_mut(shifter).unwrap().appearance = HUMAN_APR;
    assert_eq!(
        sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor, shifter]),
        1,
        "reverting to human re-stamps"
    );
    assert_eq!(stamp_of(&w, area, shifter), Some(at(5.25, 5.25, HUMAN)));
    assert_eq!(cell_bytes(w.walk_grid(area).unwrap()), both_human);

    // Grow to Bear again and lift shifter (no longer drawn): neighbor's stamp survives byte-for-byte.
    w.model_state_mut(shifter).unwrap().appearance = BEAR_APR;
    assert_eq!(
        sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor, shifter]),
        1
    );
    sync_drawn(&mut sync, &mut w, area, &ShapeshiftData, &[neighbor]);
    assert!(stamp_of(&w, area, shifter).is_none());
    assert_eq!(
        cell_bytes(w.walk_grid(area).unwrap()),
        neighbor_only,
        "lifting shapeshifted creature preserves neighbor's grid cells byte-for-byte"
    );
}

/// `SEffectsHolder::OnDeath` (0x006B3620) lifts the obstacle once when `SimulateDeath` is applied (unless
/// `DecayBehaviour == 2`), while `CCCreature::PlaceObstacle` (0x006A3BC0) gates only on `!IsDead() && active`
/// (`CCCreature::IsDead` 0x006A3660 checks `health <= 0` alone).
#[test]
fn simulate_death_lifts_once_and_allows_subsequent_place_obstacle_while_alive() {
    use crate::ai::movement::creature_stamps::place_current_obstacle;
    use crate::game::effects::EffectData;
    use crate::game::effects::death::{TYPE_SIMULATE_DEATH, on_death};

    let (mut w, c, area) = alive_in_its_area();
    let mut sync = StampSync::default();
    let decays = Decay(DECAYS);
    assert_eq!(sync_drawn(&mut sync, &mut w, area, &decays, &[c]), 1);
    assert!(stamp_of(&w, area, c).is_some());

    // Applying SimulateDeath fires the death hook and lifts the obstacle once.
    w.effects_mut(c).unwrap().push(EffectData {
        id: 900,
        kind: TYPE_SIMULATE_DEATH,
        ..Default::default()
    });
    on_death(&mut w, &decays, c);
    assert!(
        stamp_of(&w, area, c).is_none(),
        "death hook lifts SimulateDeath obstacle"
    );

    // Steady frame sync while the creature stays put keeps it unstamped.
    assert_eq!(sync_drawn(&mut sync, &mut w, area, &decays, &[c]), 0);
    assert!(stamp_of(&w, area, c).is_none());
    assert_eq!(sync_drawn(&mut sync, &mut w, area, &decays, &[c]), 0);
    assert!(stamp_of(&w, area, c).is_none());

    // A subsequent PlaceObstacle event (moving while still alive with health > 0) re-places the stamp!
    let moved = Vec3::new(6.0, 5.0, 0.0);
    w.place_mut(c).unwrap().position = moved;
    assert_eq!(sync_drawn(&mut sync, &mut w, area, &decays, &[c]), 1);
    assert_eq!(stamp_of(&w, area, c).map(|s| s.position), Some(moved.xy()));

    // Direct world-pass PlaceObstacle (e.g. SetActive(true) / SetPosition / SetGhost) also succeeds while alive.
    w.walk_grid_of_mut(c).unwrap().lift_creature(c);
    place_current_obstacle(&mut w, &decays, c, None);
    assert_eq!(stamp_of(&w, area, c).map(|s| s.position), Some(moved.xy()));

    // Once truly dead (health <= 0), PlaceObstacle refuses to place and sync lifts it.
    crate::test_support::set_health(&mut w, c, 0.0);
    assert_eq!(sync_drawn(&mut sync, &mut w, area, &decays, &[c]), 0);
    assert!(stamp_of(&w, area, c).is_none());
    place_current_obstacle(&mut w, &decays, c, None);
    assert!(stamp_of(&w, area, c).is_none());

    // DecayBehaviour 2 keeps its stamp when SimulateDeath triggers on_death, and moves it on a later move.
    let (mut w2, c2, area2) = alive_in_its_area();
    let mut sync2 = StampSync::default();
    let kept = Decay(DECAY_KEPT);
    sync_drawn(&mut sync2, &mut w2, area2, &kept, &[c2]);
    w2.effects_mut(c2).unwrap().push(EffectData {
        id: 901,
        kind: TYPE_SIMULATE_DEATH,
        ..Default::default()
    });
    on_death(&mut w2, &kept, c2);
    assert!(stamp_of(&w2, area2, c2).is_some(), "DecayBehaviour 2 keeps stamp");
    assert_eq!(sync_drawn(&mut sync2, &mut w2, area2, &kept, &[c2]), 0);
    assert!(stamp_of(&w2, area2, c2).is_some());
}
