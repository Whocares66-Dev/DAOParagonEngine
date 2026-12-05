//! A creature's stamp on its area's walk grid: when it is placed (`CCCreature::PlaceObstacle` 0x006A3BC0), how it is
//! written and taken back (`MovementPath::SetObstacle` 0x00A629F0, `LiftObstacle` 0x00A627D0, the stamper
//! `Pathfinding::World::StampCreature` 0x00A469C0, the ring counter 0x00A491A0), its record's size (`SetRadius`
//! 0x00A62730, `SetupMovementPath` 0x006A2A40), and what the grid's readers make of it.

use super::*;
use crate::ai::movement::Motion;
use crate::ai::movement::creature_stamps::StampSync;
use crate::ai::movement::path_search::{RECORD_MARGIN, get_stamp_record_size};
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
    place_obstacle(
        &mut g,
        1,
        false,
        true,
        CreatureStamp {
            ghost: true,
            ..at(5.0, 5.0, HUMAN)
        },
    );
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
    let soft = CreatureStamp { soft: true, ..here };
    #[rustfmt::skip]
    let cases = [
        Case { name: "a stop where nothing else changed", placed: Some(soft), now: here, stopped: true, again: true },
        Case { name: "a walk cancelled where it stands: kept soft", placed: Some(soft), now: here, stopped: false, again: false },
        Case { name: "setting off: kept hard until a step", placed: Some(here), now: soft, stopped: false, again: false },
        Case { name: "a move", placed: Some(here), now: at(5.25, 5.0, HUMAN), stopped: false, again: true },
        Case { name: "the ghost flag", placed: Some(here), now: CreatureStamp { ghost: true, ..here }, stopped: false, again: true },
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
    g.place_creature(1, CreatureStamp { ghost: true, ..middle });
    assert_eq!((g.kind(14, 14), g.ring_of(14, 15)), (GHOST, 0));
    g.place_creature(1, CreatureStamp { soft: true, ..middle });
    assert_eq!((g.kind(14, 14), g.ring_of(14, 14), g.ring_of(14, 15)), (LIFTED, 1, 1));
    g.place_creature(1, middle);
    assert_eq!((g.kind(14, 14), g.ring_of(14, 14)), (STANDING, 0));
    // A record SetRadius filled is spent by the lift before the new stamp: another creature's core under it survives.
    let mut g = ones();
    let shared = at(5.25, 5.25, HUMAN);
    g.place_creature(2, shared);
    g.place_creature(1, at(8.25, 8.25, HUMAN));
    g.set_radius(1, OGRE);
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
/// 1.0 m (hard) or 0.5 m (soft), a soft core a counter step too, a ghost no ring. [StampCreature 0x00A469C0: 0x00A46B85,
/// 0x00A46B8E; the band 0x00AE7104]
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
    g.place_creature(
        1,
        CreatureStamp {
            soft: true,
            ..at(5.0, 5.0, HUMAN)
        },
    );
    let soft = ringed(&g);
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    assert!(ringed(&g) > soft);
}

/// When a stamp's core is written, the walk grid shall give each cell below kind 6 kind 6 (5 for a ghost), keeping its top
/// bits, and neither write nor record a cell of kind 6 or more. [StampCreature 0x00A469C0: 0x00A46BD6, 0x00A46BDF, SETZ at
/// 0x00A46C2C; SetCellKind 0x00A49550]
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
    g.place_creature(2, CreatureStamp { ghost: true, ..middle });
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

/// When a ring cell is stepped, the walk grid shall add one to its counter while under 3, keeping the byte's low six bits.
/// [AddRingCounter 0x00A491A0: CMP EAX,3; JGE at 0x00A491D3, AND DL,0x3f at 0x00A491E1]
#[test]
fn a_ring_step_adds_one_under_3_and_keeps_the_low_six_bits() {
    let mut g = ones();
    let i = 10 * 20 + 11;
    let low = (2 << 4) | 3;
    set_byte(&mut g, i, low);
    let soft = CreatureStamp {
        soft: true,
        ..at(5.25, 5.25, 0.0)
    };
    struct Stamped {
        name: &'static str,
        id: u32,
        counter: u8,
    }
    #[rustfmt::skip]
    let stamps = [
        Stamped { name: "the first counts 1", id: 1, counter: 1 },
        Stamped { name: "the second 2", id: 2, counter: 2 },
        Stamped { name: "the third reaches the most", id: 3, counter: RING_MOST },
        Stamped { name: "the fourth stays at the most", id: 4, counter: RING_MOST },
        Stamped { name: "the fifth likewise", id: 5, counter: RING_MOST },
    ];
    for case in stamps {
        g.place_creature(case.id, soft);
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

/// When a stamp is lifted, the walk grid shall take it back as placed, at the radius then: cores still 5 or 6 to kind
/// 1, counters down one to 0. [LiftObstacle 0x00A627D0: 0x00A627DD, 0x00A627E5, PUSH 1 at 0x00A62808; StampCreature
/// 0x00A46C74; RemoveRingCounter 0x00A491F0; a creature with no stamp lifts nothing]
#[test]
fn a_lift_takes_the_stamp_back_as_it_was_placed() {
    let middle = at(5.25, 5.25, HUMAN);
    for stamp in [
        middle,
        CreatureStamp { soft: true, ..middle },
        CreatureStamp { ghost: true, ..middle },
        CreatureStamp {
            ghost: true,
            soft: true,
            ..middle
        },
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
    // At the radius placed: a mark 1.5 m east, past a human's reach and within an ogre's, is left after a growth.
    let mut g = ones();
    let far = 10 * 20 + 13;
    set_byte(&mut g, far, (1 << RING_SHIFT) | STANDING);
    let before = cell_bytes(&g);
    g.place_creature(1, middle);
    g.set_radius(1, OGRE);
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

/// Whether creature 1's next lift takes back the whole circle: creature 2 stands first on the cell creature 1 is placed
/// on, so creature 1's own record leaves that kind-6 cell and only a whole record takes it back. `before` SetRadius calls
/// run between the first and the placing, `after` between the placing and the lift.
fn lift_is_whole(first: f32, before: &[f32], after: &[f32]) -> bool {
    let mut g = ones();
    let middle = at(5.25, 5.25, 0.0);
    g.place_creature(2, middle);
    g.set_radius(1, first);
    for &ps in before {
        g.set_radius(1, ps);
    }
    g.place_creature(1, middle);
    for &ps in after {
        g.set_radius(1, ps);
    }
    g.lift_creature(1);
    g.kind(10, 10) == LIFTED
}

/// A PersonalSpace a little over a human's whose record is the human's 4 bytes.
const SAME_RECORD: f32 = 0.4;
/// A PersonalSpace whose record is a byte more, 5.
const ONE_BYTE_MORE: f32 = 0.5;

/// When a placed stamp's record grows, the walk grid shall make its next lift take back the whole circle, another's
/// core included. [SetRadius 0x00A62730: the record of the radius + 1.0 (FADD 0x00A62754, CALL 0x00A62766), never
/// shrunk (JLE 0x00A62776), filled 0x00A6277D-0x00A627AE; #458]
#[test]
fn a_grown_record_makes_the_next_lift_whole() {
    let record_of = |ps: f32| get_stamp_record_size(Some(&ones_of(4)), at(0.0, 0.0, ps).radius() + RECORD_MARGIN);
    assert_eq!(
        (record_of(HUMAN), record_of(SAME_RECORD), record_of(ONE_BYTE_MORE)),
        (4, 4, 5)
    );
    struct Case {
        name: &'static str,
        first: f32,
        before: &'static [f32],
        after: &'static [f32],
        whole: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "no growth", first: HUMAN, before: &[], after: &[], whole: false },
        Case { name: "an ogre after placing", first: HUMAN, before: &[], after: &[OGRE], whole: true },
        Case { name: "as many bytes: no growth", first: HUMAN, before: &[], after: &[SAME_RECORD], whole: false },
        Case { name: "a byte more: a growth", first: HUMAN, before: &[], after: &[ONE_BYTE_MORE], whole: true },
        Case { name: "smaller: never shrunk", first: OGRE, before: &[], after: &[HUMAN], whole: false },
        Case { name: "back up to the big one: no growth", first: OGRE, before: &[HUMAN], after: &[OGRE], whole: false },
        Case { name: "the grown size kept: the same again no growth", first: HUMAN, before: &[OGRE], after: &[OGRE], whole: false },
        Case { name: "grown then past it", first: HUMAN, before: &[ONE_BYTE_MORE], after: &[OGRE], whole: true },
        Case { name: "a growth with no stamp placed fills nothing", first: HUMAN, before: &[OGRE], after: &[], whole: false },
    ];
    for case in cases {
        assert_eq!(
            lift_is_whole(case.first, case.before, case.after),
            case.whole,
            "{}",
            case.name
        );
    }
    // Over a skipped core: left by a plain lift, taken back after a growth.
    for grows in [false, true] {
        let mut g = ones();
        let middle = at(5.25, 5.25, 0.0);
        g.place_creature(1, middle);
        g.place_creature(2, middle);
        if grows {
            g.set_radius(2, OGRE);
        }
        g.lift_creature(2);
        assert_eq!(g.kind(10, 10), if grows { LIFTED } else { STANDING }, "grows {grows}");
    }
    // SetRadius places nothing and moves no stamp.
    let mut g = ones();
    let before = cell_bytes(&g);
    g.set_radius(1, OGRE);
    assert_eq!((cell_bytes(&g), g.creature_stamp(1)), (before, None));
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    let placed = cell_bytes(&g);
    g.set_radius(1, HUMAN * 4.0);
    assert_eq!(
        (cell_bytes(&g), g.creature_stamp(1)),
        (placed, Some(&at(5.0, 5.0, HUMAN)))
    );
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
        assert_eq!(
            Mover {
                size: case.ps,
                ..Mover::default()
            }
            .stamp_radius(),
            r,
            "{}",
            case.name
        );
    }
}

/// Whenever an ordinary creature's hard stamp stands across a line, the walk grid shall refuse an ordinary mover's
/// straight walk over it and pass a ghost's and one over a soft stamp. [CanWalkStraight 0x00A4BB80; StampCreature
/// 0x00A469C0]
#[test]
fn a_hard_stamp_bars_an_ordinary_movers_straight_walk_and_not_a_ghosts() {
    let human = Mover {
        size: HUMAN,
        class: 0,
        budget: None,
    };
    let ghost = Mover {
        size: HUMAN,
        class: 1,
        budget: None,
    };
    let (a, b) = (Vec2::new(1.0, 5.0), Vec2::new(9.0, 5.0));
    let mut g = ones();
    g.place_creature(1, at(5.0, 5.0, HUMAN));
    assert!(!g.direct(a, b, human) && g.direct(a, b, ghost));
    let route = g.find_route(a, b, human).expect("a route");
    assert!(route.points.len() > 2, "the search goes round: {:?}", route.points);
    // Lifted in place for its own search the line is clear; the stamp is back after; one with no stamp lifts nothing.
    let before = g.clone();
    assert!(g.with_lifted(1, |lifted| lifted.direct(a, b, human)));
    assert!(g.same_bytes(&before) && g.creature_stamp(1).is_some());
    assert!(!g.with_lifted(2, |same| same.direct(a, b, human)));
    let mut g = ones();
    g.place_creature(
        1,
        CreatureStamp {
            soft: true,
            ..at(5.0, 5.0, HUMAN)
        },
    );
    assert!(g.direct(a, b, Mover::default()), "a soft stamp bars no straight walk");
}

/// If a mover's start lies in another creature's stamp and ring, then the pathfinder shall answer the whole route, not
/// moving it. [CircleClear 0x00A46FC0; StepOk 0x00A455C0; RunLeg 0x00A4D1F0: 0x00A4D3C0, a wide mover's failed first
/// leg followed by one that reaches; #429]
#[test]
fn a_start_inside_another_creatures_stamp_still_finds_the_whole_route() {
    // Two wolves 0.15 m apart as the Wilds pair at x about 912, shifted by (-900, -970).
    let (start, goal) = (Vec2::new(12.0, 8.3), Vec2::new(29.1, 18.4));
    let wolf = Mover {
        size: 0.8,
        class: 0,
        budget: None,
    };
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
    let bear = Mover {
        size: 1.2,
        class: 0,
        budget: None,
    };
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
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn decay_behaviour(&self, _: i32) -> Option<i32> {
        Some(self.0)
    }
}

/// A creature alive and active at (5, 5) in an area of its own whose walk grid is [`ones`], and the area.
fn alive_in_its_area() -> (World, u32, u32) {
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

/// Open item W3: at the host's sync after the world's pass, the creature's movement shall stamp a drawn creature that is
/// alive and active, hard where it stands, and lift the stamp of one that has died, been made inactive or is no longer
/// drawn. [PlaceObstacle 0x006A3BC0: 0x006A3BCC, 0x006A3BD2; the death hook 0x006B3620; SetActive 0x006B5D90; a creature
/// gone lifted, where the engine's Destroy never lifts (DAOLib dev/PATHFINDING.md section 12, :265)]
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

/// Open item W3: at the host's sync, the creature's movement shall place a drawn creature's stamp again where a stop was
/// asked since the last sync, soft while its controller walks or runs and hard otherwise, and take the ask; with no ask
/// and no move it shall leave the stamp as it was placed. [PlaceObstacle 0x006A3BC0 from StopMovement 0x006A9430 at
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
/// appearance's DecayBehaviour is 2 and it has not moved, and lift it otherwise. [the death hook 0x006B3620: DecayBehaviour
/// 2 at 0x006B3647 skips LiftObstacle; a later move lifts, the IsDead gate 0x006A3BCC refusing the new stamp]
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
