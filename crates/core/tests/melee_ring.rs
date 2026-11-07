//! The melee ring's slope contract (`CCCreature::RefreshMeleeRing` 0x006AC510): which places of a target's ring an
//! attacker from outside the stand radius may take on sloped ground.

mod common;

use common::{creature, world};
use paragon_core::{Functions, RingWalls, World, melee_ring_spot, refresh_melee_rings};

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
    let fits = |_: [f32; 2]| true;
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
