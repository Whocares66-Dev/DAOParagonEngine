//! The melee ring's slope contract (`CCCreature::RefreshMeleeRing` 0x006AC510): which places of a target's ring an
//! attacker from outside the stand radius may take on sloped ground.

mod common;

use common::{creature, world};
use paragon_core::{
    Functions, RingWalls, World, melee_ring_spot, place_covered_by_circle, refresh_melee_rings, width_in_places,
};

/// The ring is refreshed through the whole ring clear (0x006AC659 taken), then the slope pass over its places (0x006AC7C1
/// the count, 0x006AC7E0 not disabled, 0x006AC7FC not yet near-only, 0x006AC8BD the next place); the bounds checks
/// (0x006AC7CC, 0x006AC7E8, 0x006AC804, 0x006AC8A2) pick a place by index, always in range here.
///
/// The place a second attacker from the east, 5 m off, is given on the ring of a target standing at `target_z` at the
/// origin, once a first has claimed and the target's update has refreshed its rings over ground whose cells stand where
/// `cell_height` says (a wall nowhere); none where no place is left it.
fn second_from_the_east(target_z: f32, cell_height: &dyn Fn([f32; 2]) -> f32) -> Option<[f32; 2]> {
    let (mut w, area) = world();
    let target = creature(&mut w, area, 0, [0.0, 0.0, target_z]);
    let first = creature(&mut w, area, 0, [5.0, 0.0, target_z]);
    let fits = |_: [f32; 2]| Some(0.0);
    melee_ring_spot(&mut Functions::new(&mut w), first, target, true, &fits).unwrap();
    let ring_clear = |_: [f32; 2], _: f32| true;
    let wedge_clear = |_: [[f32; 2]; 3]| true;
    let walls = RingWalls {
        ring_clear: &ring_clear,
        wedge_clear: &wedge_clear,
        cell_height,
    };
    refresh(&mut w, target, &walls);
    let second = creature(&mut w, area, 0, [5.0, 0.5, target_z]);
    melee_ring_spot(&mut Functions::new(&mut w), second, target, true, &fits)
}

fn refresh(w: &mut World, target: u32, walls: &RingWalls<'_>) {
    refresh_melee_rings(&mut Functions::new(w), target, walls);
}

/// `RefreshMeleeRing` 0x006AC8B2 (the slope pass 0x006AC89D, `Vector3::Elevation` 0x004EE5A0 over the place's middle at its
/// cell height, `GetCellHeight` 0x00A473A0): a place more than 60 degrees above the ring's centre is near-only, so an
/// attacker from outside the stand radius is sent round to the level side, where on level ground it would stand on the
/// near side.
#[test]
fn refresh_melee_ring_refuses_places_up_a_steep_slope() {
    let ledge = |height: f32| move |at: [f32; 2]| if at[0] > 0.2 { height } else { 0.0 };
    let level = second_from_the_east(0.0, &ledge(0.0)).unwrap();
    assert!(level[0] > 0.0, "level ground: the near, east side");
    let steep = second_from_the_east(0.0, &ledge(4.0)).unwrap();
    assert!(steep[0] < 0.0, "a 4 m ledge 1.8 m off: steeper than 60 degrees");
}

/// `RefreshMeleeRing` 0x006AC846 over `GetCellHeight` 0x00A473A0, which answers 0 where the area has no walk grid
/// (0x00A473EA `FLDZ`): the slope pass reads such ground as z 0, so a target standing 4 m above it has no place an attacker
/// from outside the stand radius may take on its near side, as over a real drop.
#[test]
fn refresh_melee_ring_reads_no_walk_grid_as_ground_at_zero() {
    let no_grid = |_: [f32; 2]| 0.0;
    let at_zero = second_from_the_east(0.0, &no_grid).unwrap();
    assert!(at_zero[0] > 0.0, "a target at z 0: level");
    let raised = second_from_the_east(4.0, &no_grid);
    assert!(raised.is_none_or(|p| p[0] <= 0.0), "{raised:?}");
}

/// The bearing of a point from the origin, in degrees clockwise from +Y.
fn bearing(p: [f32; 2]) -> f32 {
    p[0].atan2(p[1]).to_degrees().rem_euclid(360.0)
}

/// A target at the origin whose ring a first attacker from the south has claimed (so the ring is kept and refreshed), and
/// the bodies it perceives, each where given.
fn target_with_bodies(bodies: &[[f32; 3]]) -> (World, u32, Vec<u32>) {
    let (mut w, area) = world();
    let target = creature(&mut w, area, 0, [0.0; 3]);
    common::set_health(&mut w, target, 10.0);
    let first = creature(&mut w, area, 0, [0.0, -5.0, 0.0]);
    melee_ring_spot(&mut Functions::new(&mut w), first, target, true, &|_| Some(0.0)).unwrap();
    let ids: Vec<u32> = bodies
        .iter()
        .map(|&at| {
            let body = creature(&mut w, area, 0, at);
            common::set_health(&mut w, body, 10.0);
            body
        })
        .collect();
    w.get_mut(target).unwrap().creature.perceived = ids.clone();
    (w, target, ids)
}

/// `RefreshMeleeRing` walks the owner's perceived set in ascending id (0x006AC8F8 the first, 0x006AC90A not the owner,
/// 0x006AC91E a creature, 0x006AC971 the next), whatever order they were perceived in: of two bodies on the same spot the
/// lower id keeps the places (`MarkPerceivedBody` 0x007CCA64, 0x007CCA70: an equal distance does not take a place) and the
/// guard marks, so the higher, claiming a place itself, is turned away from the one under its own bearing. The ring is kept
/// (0x006AC579, 0x006AC583) and its walls asked (0x006AC659, every place in range: 0x006AC67F, 0x006AC68A, 0x006AC69E,
/// 0x006AC6A8, 0x006AC6CA, 0x006AC6F3, 0x006AC716, 0x006AC749, 0x006AC787; 0x006AC592 the static +Y) before the bodies.
#[test]
fn refresh_melee_ring_0x006ac510_marks_bodies_in_ascending_id() {
    let (mut w, target, ids) = target_with_bodies(&[[1.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    let (low, high) = (ids[0], ids[1]);
    w.get_mut(target).unwrap().creature.perceived = vec![high, low];
    refresh(&mut w, target, &RingWalls::open());
    let spot = melee_ring_spot(&mut Functions::new(&mut w), high, target, true, &|_| Some(0.0)).unwrap();
    assert!(
        (bearing(spot) - 90.0).abs() > 9.0,
        "the lower id holds the places east: {spot:?}"
    );
}

/// A perceived body keeps its places from one refresh to the next until the owner's perception loses it: `MeleeRing::ClearBody`
/// (0x007CBC19) is called for that id alone, at `MarkPerceivedBody`'s head and by `UpdatePerception`'s loss
/// (`MeleeRings::ClearBody` 0x007CBC50). One that dies still blocks its places (the refresh asks no death), and is let go once
/// perception drops it. `ClearBody` walks every place of the ring (0x007CBBFA its count, 0x007CBC05, 0x007CBC1E and
/// 0x007CBC41 the index in range).
#[test]
fn melee_ring_clear_body_0x007cbbf0_frees_a_body_only_when_perception_loses_it() {
    let (mut w, target, ids) = target_with_bodies(&[[1.0, 0.0, 0.0]]);
    let body = ids[0];
    w.get_mut(target).unwrap().active = true;
    refresh(&mut w, target, &RingWalls::open());
    common::set_health(&mut w, body, 0.0);
    refresh(&mut w, target, &RingWalls::open());
    let area = w.get(target).unwrap().area;
    let second = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
    let fits = |_: [f32; 2]| Some(0.0);
    let spot = melee_ring_spot(&mut Functions::new(&mut w), second, target, true, &fits).unwrap();
    assert!(
        (bearing(spot) - 90.0).abs() > 9.0,
        "the dead body still holds the east: {spot:?}"
    );
    let see = |_: &World, _: u32, _: u32| true;
    let rooms = |_: &World, _: u32| paragon_core::RoomMask::ALL;
    let frame = paragon_core::begin_perception(&mut w, &see, &rooms).unwrap();
    paragon_core::perceive_one(&mut w, &frame, target, &see, &rooms, &see);
    assert!(!w.get(target).unwrap().creature.perceived.contains(&body));
    refresh(&mut w, target, &RingWalls::open());
    let spot = melee_ring_spot(&mut Functions::new(&mut w), second, target, true, &fits).unwrap();
    assert!((bearing(spot) - 90.0).abs() < 9.0, "let go, the east is free: {spot:?}");
}

/// `MarkPerceivedBody` puts a body inside the radius on it (0x007CC934) only when its squared distance from the centre is
/// above 1e-6 (0x007CC969): one within a millimetre of the centre stays there, and covers every place it faces, half the
/// ring, so an attacker from the north is sent to the far side. The marking (0x007CCA10, 0x007CCA1F, 0x007CCA35, 0x007CCA41,
/// 0x007CCA4D, 0x007CCA89, 0x007CCA8F) walks the places listed.
#[test]
fn mark_perceived_body_0x007cc870_leaves_a_body_at_the_centre_unclamped() {
    let (mut w, target, _) = target_with_bodies(&[[0.0005, 0.0, 0.0]]);
    refresh(&mut w, target, &RingWalls::open());
    let area = w.get(target).unwrap().area;
    let north = creature(&mut w, area, 0, [0.3, 5.0, 0.0]);
    let spot = melee_ring_spot(&mut Functions::new(&mut w), north, target, true, &|_| Some(0.0)).unwrap();
    assert!(spot[0] < 0.0, "the eastern half is covered: {spot:?}");
}

/// Where the area has no walk grid the grid's tests are not clear: `CircleClear` answers 0 (0x00A46FE0 no entry in the area's
/// grid map, 0x00A46FEA no grid) and so does `TriangleClear` (0x00A4720E, 0x00A47218), so `RefreshMeleeRing` makes every
/// place its arc leaves open near-only, and an attacker from outside the stand radius is given no place.
#[test]
fn refresh_melee_ring_without_a_walk_grid_leaves_no_place_from_afar() {
    let (mut w, target, _) = target_with_bodies(&[]);
    let not_clear = |_: [f32; 2], _: f32| false;
    let no_wedge = |_: [[f32; 2]; 3]| false;
    let no_height = |_: [f32; 2]| 0.0;
    let walls = RingWalls {
        ring_clear: &not_clear,
        wedge_clear: &no_wedge,
        cell_height: &no_height,
    };
    refresh(&mut w, target, &walls);
    let area = w.get(target).unwrap().area;
    let far = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
    assert_eq!(
        melee_ring_spot(&mut Functions::new(&mut w), far, target, true, &|_| Some(0.0)),
        None
    );
}

/// `MeleeRing::WidthInPlaces` (0x007CB9E0): 1 for place 0 and 2 more for each place after it that the circle about the ring's point on
/// place 0's middle covers, up to the first it does not (0x007CBA6C). On a ring of radius 3 the places' near edges are 3 sin(9k - 4.5)
/// degrees from that point: 0.235 m, 0.70 m, 1.15 m.
#[test]
fn melee_ring_width_in_places_counts_the_places_the_circle_reaches() {
    assert_eq!(width_in_places(3.0, 0.2), 1);
    assert_eq!(width_in_places(3.0, 0.24), 3);
    assert_eq!(width_in_places(3.0, 1.0), 5);
    // Every place of the 40 covered (0x007CBA77's end): 1 + 2 * 39.
    assert_eq!(width_in_places(3.0, 100.0), 79);
}

/// `MeleeRing::PlaceCoveredByCircle` (0x007CB790): a point inside the place's triangle is covered with no width; one outside it is
/// covered only by a circle that reaches one of its edges.
#[test]
fn melee_ring_place_covered_by_circle_needs_an_edge_in_reach_or_the_point_inside() {
    let on = |deg: f32| [deg.to_radians().sin() * 3.0, deg.to_radians().cos() * 3.0];
    // The ring's arc bulges past the triangle's chord, so a point inside it is taken a little in from the radius.
    let inside = [on(4.5)[0] * 0.9, on(4.5)[1] * 0.9];
    assert!(place_covered_by_circle([0.0, 0.0], 3.0, 0, inside, 0.0));
    assert!(!place_covered_by_circle([0.0, 0.0], 3.0, 2, on(4.5), 0.5));
    assert!(place_covered_by_circle([0.0, 0.0], 3.0, 2, on(4.5), 0.8));
}

/// Fixture: The apr_base table (`TABLE_APPEARANCE`) and the appearance row given `MeleeRingUpdateAlways` 1 below (an ogre's, a dragon's).
const APPEARANCES: i32 = 2;
/// Fixture: always row.
const ALWAYS_ROW: i32 = 5;

/// apr_base with `MeleeRingUpdateAlways` 1 on [`ALWAYS_ROW`] and nothing else.
struct Always;

impl paragon_core::Data for Always {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (table == APPEARANCES && column == "MeleeRingUpdateAlways" && row == ALWAYS_ROW).then_some(1.0)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `RefreshMeleeRing` 0x006AC510 walks every creature's rings and refreshes one that is UpdateAlways (0x006AC583) with no claimant
/// (`MeleeRing::Clear` 0x007CBDD0 empties only the others): a body standing east of such a target is on its ring before anyone has
/// claimed it, so the first attacker from the east is turned away from the place under it; a target of another appearance has no ring
/// yet and gives the attacker that place.
#[test]
fn refresh_melee_ring_0x006ac510_refreshes_an_update_always_ring_before_any_claim() {
    /// Fixture: target health.
    const TARGET_HEALTH: f32 = 10.0;
    const EAST_OF_TARGET: [f32; 3] = [1.0, 0.0, 0.0];
    /// Fixture: attacker at.
    const ATTACKER_AT: [f32; 3] = [5.0, 0.0, 0.0];
    /// Fixture: The bearing of the east, in degrees clockwise from +Y, and how far an attacker may stand from it to be "under the body".
    const EAST: f32 = 90.0;
    /// Fixture: under the body.
    const UNDER_THE_BODY: f32 = 9.0;
    let run = |appearance: i32| {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, [0.0; 3]);
        w.get_mut(target).unwrap().appearance = appearance;
        common::set_health(&mut w, target, TARGET_HEALTH);
        let body = creature(&mut w, area, 0, EAST_OF_TARGET);
        common::set_health(&mut w, body, TARGET_HEALTH);
        w.get_mut(target).unwrap().creature.perceived = vec![body];
        let attacker = creature(&mut w, area, 0, ATTACKER_AT);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Always);
        refresh_melee_rings(&mut f, target, &RingWalls::open());
        melee_ring_spot(&mut f, attacker, target, true, &|_| Some(0.0)).unwrap()
    };
    assert!(
        (bearing(run(0)) - EAST).abs() < UNDER_THE_BODY,
        "no ring yet: the place under the body"
    );
    assert!(
        (bearing(run(ALWAYS_ROW)) - EAST).abs() > UNDER_THE_BODY,
        "the body's places are held"
    );
}
