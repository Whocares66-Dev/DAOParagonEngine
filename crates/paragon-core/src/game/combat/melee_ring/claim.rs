use super::{Attacker, rings_of, rings_of_mut};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::combat::attack::reach;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

#[cfg(test)]
use super::build_if_never_built;

/// `MeleeRingSpot` (`0x006A8EE0`, then the choice `0x007CC5B0`): the place on one of `target`'s rings for `attacker`,
/// in x and y, claimed when `claim` is set (letting go of its other places on this target first) or only found. `fits`
/// is the host's half of `MeleeRing::PointFits` (0x007CB0E0): the height of the walk grid's cell under a point
/// (`GetCellHeight` 0x00A473A0) where the grid's circle of the radius given about it is clear (`CircleClear`
/// 0x00A46FC0), none where it is not; the slope between the ring's centre and the point is tested here
/// (`MeleeRing::PointFits`). The radius is always the attacker's own personal space. None where no ring has a run of places
/// free that fits: the approach's -5, `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`. The tests' seam: play fits on the walk
/// grid ([`melee_place`]).
#[cfg(test)]
pub fn melee_ring_spot(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: &dyn Fn(Vec2, f32) -> Option<f32>,
) -> Option<Vec2> {
    melee_ring_place(world, tables, attacker, target, claim, RingFit::By(fits)).map(Vec3::xy)
}

/// Where a ring's place is fitted (`MeleeRing::PointFits` 0x007CB0E0's grid half): on the walk grid of the attacker's
/// area as it stands when the place is tried ([`ring_fits`]), or by the caller's own answer.
#[derive(Clone, Copy)]
pub enum RingFit<'a> {
    /// The world's walk grid of the attacker's area.
    WalkGrid,
    /// A given answer: the height under a point whose circle of the radius is clear, none where it is not.
    By(&'a dyn Fn(Vec2, f32) -> Option<f32>),
}

impl RingFit<'_> {
    fn fits(self, grid: Option<&WalkGrid>, at: Vec2, space: f32) -> Option<f32> {
        match self {
            RingFit::WalkGrid => ring_fits(grid, at, space),
            RingFit::By(fits) => fits(at, space),
        }
    }
}

/// The place on one of `target`'s rings for `attacker`, with its height: `MeleeRing::StandPoint` (0x007CBA90) answers
/// the point `PointFits` passed, whose z it set to the ground cell's height (0x007CB10E), so the place stands on the
/// ground under it.
///
/// In order: `CCCreature::MeleeRingSpot` (0x006A8EE0) finds the attacker by `GetCreatureById` (0x005D58C0, the object's
/// type 6 only: an id naming no creature claims nothing, 0x006A8EFC) and takes its own personal space (slot 39, at
/// 0x006A8F47) and its own ring 0's offset; `MeleeRings::ClaimNearest` (0x007CC5B0) asked to claim first lets go of the
/// attacker's places on this target's rings (`MeleeRings::ReleaseClaim` 0x007CC060 at 0x007CC5E5; its places on another
/// target's rings stay until that command ends; a find alone ignores its own); the rings are tried nearest edge first
/// ([`super::MeleeRings::nearest_first`]), each by [`super::Ring::find_place`], and the first that gives a place is marked when
/// claiming ([`super::Ring::take`]).
pub fn melee_ring_place(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: RingFit<'_>,
) -> Option<Vec3> {
    world.get(attacker).filter(|a| a.kind == ObjectType::Creature)?;
    let at = world.place(attacker)?.position;
    #[cfg(test)]
    build_if_never_built(world, tables, target);
    #[cfg(test)]
    build_if_never_built(world, tables, attacker);
    let me = Attacker {
        id: attacker,
        at,
        space: reach::per_space(world, tables, attacker),
        offset: rings_of(world, attacker)
            .and_then(|r| r.rings.first())
            .map_or(0.0, |r| r.row.offset),
    };
    if claim && let Some(rings) = rings_of_mut(world, target) {
        rings.release(attacker);
    }
    let rings = rings_of(world, target)?;
    let grid = match fits {
        RingFit::WalkGrid => world.walk_grid_of(attacker),
        RingFit::By(_) => None,
    };
    let fit = |p| fits.fits(grid, p, me.space);
    let (ring, found) = rings
        .nearest_first(at)
        .find_map(|i| rings.rings[i].find_place(&me, &fit).map(|found| (i, found)))?;
    if claim && let Some(rings) = rings_of_mut(world, target) {
        rings.rings[ring].take(&found, attacker);
    }
    Some(found.point)
}

/// `CCCreature::ReleaseMeleeRingClaim` (0x006A3610), from the shared end of every command (`Commands::EndShared`
/// 0x00746900 at 0x00746A65) with the command's object 0: `attacker`'s claims on `target`'s rings let go
/// (`MeleeRings::ReleaseClaim` 0x007CC060 on the target's +0xB44). A target that finds no creature (0x006A3628,
/// `GetCreatureById`) releases nothing. The only release a claim has: otherwise it ends by the same attacker's next
/// claim on the same target, by a body marked over it, or by the target's rebuild or destruction.
pub fn release_melee_ring_claim(world: &mut World, attacker: u32, target: u32) {
    if let Some(rings) = rings_of_mut(world, target) {
        rings.release(attacker);
    }
}

/// The attackers holding a claim on `target`'s ring `ring`, in the order they claimed (the list at +0x30); none for a
/// ring that does not exist.
pub fn claimants(world: &World, target: u32, ring: usize) -> Vec<u32> {
    rings_of(world, target)
        .and_then(|r| r.rings.get(ring))
        .map_or_else(Vec::new, |r| r.claimants.clone())
}

/// 0x00A46FC0 from `MeleeRing::StandPoint` 0x007CBA90), the height the cell's. None where the area has no walk grid:
/// the circle test answers 0 for an area with none (0x00A46FE0).
fn ring_fits(grid: Option<&WalkGrid>, at: Vec2, space: f32) -> Option<f32> {
    let g = grid?;
    g.is_free_with(at, space, true, false).then(|| g.cell_height(at))
}

/// `CCCreature::MeleeRingSpot`'s (0x006A8EE0) way with the walk grid: `claim` run with the attacker's own creature
/// stamp lifted from its area's grid where it has one (0x006A8F25, `MovementPath::LiftObstacle` 0x00A627D0 at
/// 0x006A8F30) and put back after it (0x006A8F7D, `PlaceObstacle` 0x006A3BC0), so the attacker's own body does not make
/// the places about it unfit; as it is where the area has no grid.
pub fn with_own_stamp_lifted<T>(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    soft: bool,
    claim: impl FnOnce(&mut World) -> T,
) -> T {
    let lifted = world
        .walk_grid_of_mut(attacker)
        .is_some_and(|g| g.lift_creature(attacker));
    let out = claim(world);
    // The branch at 0x006A8F7D skips PlaceObstacle if the attacker had no stamp.
    if lifted {
        let space = reach::per_space(world, tables, attacker);
        crate::ai::movement::creature_stamps::place_obstacle(world, attacker, space, soft);
    }
    out
}

/// The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0, its own stamp
/// lifted), each place fitted to its area's walk grid with the attacker's own personal space: the space the melee
/// approach hands the query (its float 3, read at 0x007AA5FD) is never read. None where the ring has no room.
pub fn melee_place(world: &mut World, tables: &dyn Data, attacker: u32, target: u32, soft: bool) -> Option<Vec3> {
    with_own_stamp_lifted(world, tables, attacker, soft, |world| {
        melee_ring_place(world, tables, attacker, target, true, RingFit::WalkGrid)
    })
}
