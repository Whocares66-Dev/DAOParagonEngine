//! `CCPlaceable`'s patch and use-spot methods on the grid, its traps' counters among them.

use crate::ai::movement::path_search::Mover;
use crate::ai::movement::path_search::UseRing;
use crate::ai::pathfinding::grid::OFF_GRID;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::ai::pathfinding::placement::Scene;
use crate::math::Quat;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::placement::SafeProbe;
use crate::world::placement::SafeSearch;

/// What `CCPlaceable::GetPatchUseSpot` (0x0074DFB0) answers its caller, `MeleeRingSpot` (0x0074F240).
#[derive(Clone, Copy, Debug, PartialEq)]
enum PatchUseSpot {
    /// 0: no spot from the patch (none for the state, or a user inside the rectangle far from its centre); the caller
    /// makes the circle about the placeable.
    Ring,
    /// -1: the user stays where it is (`out` the user).
    Stay,
    /// 1: the line spot (`out`), the near side (`d`) and the far side (`e`).
    Spots([Vec2; 3]),
}

/// How far a melee ring's spot is searched for safe ground about it (`MeleeRingSpot` 0x0074F240 pushes the radius at
/// its `GetSafeLocation` call, 0x0074F591): for a door the float at 0x00AE7538 (0x0074F54A takes it).
const DOOR_SPOT_REACH: f32 = 1.5;
/// How far any other melee ring's spot is searched (the float at 0x00AE7130, 0x0074F54C).
pub(crate) const SPOT_REACH: f32 = 3.0;

/// One state's walk-grid patch of a placeable (DAOLib's `navigation::PatchesOf`, a `.pwk`; the host reads the file):
/// its cells (row by row, a byte each, the kind the low four bits) in the placeable's own space, a cell's point base +
/// index * cell + padding.
#[derive(Clone, Debug, Default)]
pub struct WalkPatch {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    pub base: Vec2,
    pub padding: f32,
    pub cells: Vec<u8>,
}

impl WalkGrid {
    /// `CCPlaceable::GetPatchUseSpot` (0x0074DFB0, DAOLib dev/PLACEABLES.md (a)): the spots of a placeable's melee ring
    /// from its patch, for [`WalkGrid::melee_ring_spot`], and the half diagonal squared it writes (`f`, (long side² +
    /// short side²) / 4, written whatever it answers once the patch is there).
    ///
    /// The rectangle (0x0074DFB0) is the state's patch turned by the facing as the stamp is: from its first cell's
    /// point less 0.5 m to its last cell's point plus 0.5 m on each axis (`columns - 1` and `rows - 1` cells on, via
    /// 0x00A49B70). The line from the user to its centre enters it at an edge (0x0074BBC0). A user it meets no edge of
    /// stays where it is when nearer the centre than the first corner is (the engine answers -1 and 0x0074F240 returns
    /// at once, no free test); that test is in space: the centre takes the user's z (0x0074E301) and the corner the
    /// placeable's, the patch's cell height 0 (`WalkPatch` has none), so `dz`, the user's z less the placeable's, adds
    /// its square to the corner's distance. Else the spot is that edge point pushed away from the centre, along the
    /// unit vector from the centre in the plane (the edge point and the centre both at the user's z, 0x0074E301 and
    /// 0x0074E308), by the user's PersonalSpace, the template's InteractRadius and the door's extra: 0.75 of the
    /// patch's long side up to 2.5 m, or 0.25 where the door's local string 12 is set and not "none" (0x0074D250, an
    /// area transition: [`UseRing::area_transition`]). A user nearer the centre than the spot would be stays at the
    /// user. The two other spots are the centre moved along the facing, turned to the line's side, by InteractRadius +
    /// PersonalSpace + 0.5 + its alignment with the line (`|facing . line|`) and back the other way, no door extra.
    fn get_patch_use_spot(
        patch: &WalkPatch,
        at: Vec2,
        facing: Vec2,
        user: Vec2,
        dz: f32,
        ring: UseRing,
    ) -> (PatchUseSpot, f32) {
        const MARGIN: f32 = 0.5;
        // The patch's long and short sides: the larger and smaller of its columns and rows times its cell
        // (0x0074E338..0x0074E36B), and the half diagonal squared written through `f` (0x0074E36F).
        let (long, short) = {
            let (c, r) = (patch.columns as f32, patch.rows as f32);
            (c.max(r) * patch.cell, c.min(r) * patch.cell)
        };
        let half_diagonal_squared = long * long * 0.25 + short * short * 0.25;
        let length = facing.length();
        let (cos, sin) = if length > 0.0 {
            (facing.y / length, -facing.x / length)
        } else {
            (1.0, 0.0)
        };
        let to_world = |l: Vec2| Vec2::new(cos * l.x - sin * l.y + at.x, sin * l.x + cos * l.y + at.y);
        let d = user - at;
        let local_user = Vec2::new(cos * d.x + sin * d.y, -sin * d.x + cos * d.y);
        let first = Vec2::new(patch.base.x + patch.padding, patch.base.y + patch.padding);
        let lo = first - Vec2::new(MARGIN, MARGIN);
        let hi = first
            + Vec2::new(
                patch.columns.saturating_sub(1) as f32 * patch.cell,
                patch.rows.saturating_sub(1) as f32 * patch.cell,
            )
            + Vec2::new(MARGIN, MARGIN);
        let centre = (lo + hi) * 0.5;
        // The segment from the centre to the user against the rectangle's edges, from its first corner through (lo.x,
        // hi.y), the last corner and (hi.x, lo.y) back to the first (0x0074E286, 0x0074E2AA, 0x0074E2CE, 0x0074E2F2):
        // the first edge it meets.
        let corners = [lo, Vec2::new(lo.x, hi.y), hi, Vec2::new(hi.x, lo.y)];
        let hit = corners
            .iter()
            .zip(corners.iter().cycle().skip(1))
            .find_map(|(&q0, &q1)| segment_intersection_2d(centre, local_user, q0, q1));
        let Some(edge) = hit else {
            // A user it meets no edge of is inside: it stays where it is (-1) when nearer the centre than the first
            // corner, in space (`DistanceSquared` 0x0045B080 at 0x0074E598 and 0x0074E5AB): the centre at the user's z
            // (0x0074E301), the corner at the placeable's. Else it answers 0: the circle 0x0074F240 makes about the
            // placeable.
            let centre = centre.extend(dz);
            let inside = local_user.extend(dz).distance_squared(centre) < lo.extend(0.0).distance_squared(centre);
            let answer = if inside { PatchUseSpot::Stay } else { PatchUseSpot::Ring };
            return (answer, half_diagonal_squared);
        };
        // `Vector3::Normalized` (0x00451A30 at 0x0074E38C) of the edge point less the centre, both at the user's z
        // (0x0074E301, 0x0074E308): a way in the plane.
        let out = (edge - centre).extend(0.0).normalized();
        // `GetPatchUseSpot` 0x0074DFB0: 0x0074E39A the door, 0x0074E3AC `HasLosMask`'s answer; an area transition's the
        // float 0.25 at 0x00AFF3E8 (0x0074E3DD), another door's the long side x the doubles 3.0 (0x00AF0C38) and 0.25
        // (0x00AE7FE8), at most the float 2.5 (0x00B03B08, past the double at 0x00B1BD60).
        let extra = match (ring.door, ring.area_transition) {
            // 0x0074DFB0: the float at 0x00AFF3E8.
            (true, true) => 0.25,
            // 0x0074DFB0: the doubles at 0x00AF0C38 and 0x00AE7FE8, the float at 0x00B03B08.
            (true, false) => (long * 3.0 * 0.25).min(2.5),
            (false, _) => 0.0,
        };
        let push = extra + ring.personal_space + ring.interact;
        let line = edge + out.xy() * push;
        if line.distance_squared(centre) > local_user.distance_squared(centre) {
            return (PatchUseSpot::Stay, half_diagonal_squared);
        }
        // The facing is turned to the line's side (negated where its dot with the line is negative) before the two
        // spots are made, so the first is on the side the line comes from.
        let beyond = Vec2::new(0.0, ring.interact + ring.personal_space + out.y.abs() + MARGIN);
        let beyond = if out.y < 0.0 { -beyond } else { beyond };
        (
            PatchUseSpot::Spots([to_world(line), to_world(centre + beyond), to_world(centre - beyond)]),
            half_diagonal_squared,
        )
    }

    /// `CCPlaceable::MeleeRingSpot` (0x0074F240, slot 0x98, DAOLib dev/PLACEABLES.md (a)): where a user at `user` walks
    /// to to use a placeable at `at` (+0x120) facing `facing`, `patch` its state's walk patch.
    ///
    /// GetPatchUseSpot (0x0074DFB0, `get_patch_use_spot`) gives the spots: a user it leaves where it is (-1, a user
    /// inside the rectangle near its centre, or nearer than the line spot) is the answer at once (0x0074F62B); its
    /// three spots (1) are the line spot, the near side and the far side, the user's z theirs. Where it gives none (0,
    /// no patch or a user inside the rectangle far from its centre) the one spot is on the circle of
    /// [`UseRing::circle`] about the placeable (0x0074F2F9..0x0074F3B8): the user, at the placeable's z, within it
    /// (`DistanceSquared` 0x0045B080 against the radius squared, `<=`), else the placeable moved toward the user by the
    /// radius (`Vector3::Normalized` 0x00451A30); that circle's radius then stands for the PersonalSpace in the last
    /// reach.
    ///
    /// The first spot tried that is free (`MovementPath::IsFree` 0x00A62A90, the user's own stamp radius:
    /// [`Mover::stamp_radius`] of its PersonalSpace) and, for a door, seen (`sees`, `Combat::LineOfSight` 0x0067C750
    /// with the spot at its grid height, 0x0074F430) is asked GetSafeLocation (0x0073E370 at 0x0074F591) within 1.5 m
    /// for a door, 3 m else, snap 1, reachable 0, no creature check, minimum radius 0: the answer where it finds one.
    /// `retry` (the 5th argument) skips the line spot and the near side (0x0074F407, 0x0074F47D): only the far side is
    /// tried, and a placeable with no three spots tries none. Else GetSafeLocation about the placeable's place, its own
    /// z, within max(the half diagonal, 1) + 0.5 + that PersonalSpace (or circle) + InteractRadius
    /// (0x0074F5A3..0x0074F618), snap 0, reachable 0: its answer, none being `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
    /// Each GetSafeLocation's candidate is IsLocationSafe's (0x0073DE70, [`WalkGrid::is_location_safe_in`] over `scene`
    /// and the user's `probe`): the point asked at its z (put on the ground where snapped), a ring point at its grid
    /// height.
    pub fn melee_ring_spot(
        &self,
        patch: Option<&WalkPatch>,
        at: Vec3,
        facing: Vec2,
        user: Vec3,
        ring: UseRing,
        sees: &dyn Fn(Vec2) -> bool,
        scene: Option<&dyn Scene>,
        probe: &SafeProbe,
    ) -> Option<Vec2> {
        let (answer, half_diagonal_squared) = match patch {
            Some(patch) => Self::get_patch_use_spot(patch, at.xy(), facing, user.xy(), user.z - at.z, ring),
            // No patch: GetPatchUseSpot answers 0 before it writes the half diagonal (0x0074DFB0), which stays 0.
            None => (PatchUseSpot::Ring, 0.0),
        };
        let (spots, z, space) = match answer {
            PatchUseSpot::Stay => return Some(user.xy()),
            PatchUseSpot::Spots(spots) => (spots.to_vec(), user.z, ring.personal_space),
            PatchUseSpot::Ring => {
                let user_on = user.xy().extend(at.z);
                let r = ring.circle;
                let spot = if f64::from(user_on.distance_squared(at)) <= f64::from(r) * f64::from(r) {
                    user.xy()
                } else {
                    (at + (user_on - at).normalized() * r).xy()
                };
                (vec![spot], at.z, r)
            }
        };
        let m = Mover {
            size: ring.personal_space,
            ..Mover::default()
        };
        // GetSafeLocation with reachable 0 and snap 0 about `p`, given at `z`: IsLocationSafe at the point (its z) and
        // the rings' (their grid heights).
        let safe_about = |p: Vec2, z: f32, reach: f32| {
            let ask = SafeLocationAsk {
                min_radius: 0.0,
                max_radius: reach,
                reachable: false,
                snap: false,
            };
            match self.get_safe_location(scene, p.extend(z), ask, probe) {
                SafeSearch::Found(found) => Some(found.xy()),
                SafeSearch::Stopped(_) | SafeSearch::Nothing => None,
            }
        };
        let accepted = spots
            .iter()
            .copied()
            .skip(if ring.retry { 2 } else { 0 })
            .find(|p| self.is_free(*p, m.stamp_radius()) && (!ring.door || sees(*p)));
        accepted
            .and_then(|p| {
                // A door's spot was given its grid height for the sight test (0x0074F430); snap 1 puts it on the ground
                // (`GetGroundHeight` 0x0073D520).
                let z = if ring.door { self.cell_height(p) } else { z };
                let z = scene.map_or(z, |s| s.ground_height(p.extend(z)));
                safe_about(p, z, if ring.door { DOOR_SPOT_REACH } else { SPOT_REACH })
            })
            .or_else(|| {
                // `_CIsqrt` of the half diagonal squared (0x0074F5A7), at least 1 (0x0074F5B4), then 0.5 (0x00AE70F8),
                // the PersonalSpace (or circle) and InteractRadius summed on the x87 stack (0x0074F5D4..0x0074F5E8).
                let half_diagonal = half_diagonal_squared.sqrt().max(1.0);
                let reach = (f64::from(half_diagonal) + 0.5 + f64::from(space) + f64::from(ring.interact)) as f32;
                safe_about(at.xy(), at.z, reach)
            })
    }

    /// The level's cell under each of a placeable's patch's cells, with the patch cell's kind, as
    /// `Pathfinding::World::StampPatch` (0x00A46CC0) and `StampPlaceablePatch` (0x00A46E60) visit them: column by
    /// column (+0x20, the outer loop), row by row within (+0x24), each cell's point (`Grid::CellPosition` 0x00A49B70 on
    /// the patch: the index times the cell plus the padding plus the base, rounded once to a float; its height the
    /// patch's, which `WalkPatch` has none of, so 0) turned by `Quaternion::FromTo` (0x004EDF80) from `UnitY`
    /// (0x004EDE20) to the facing (`RotateVector` 0x004CB6D0) and moved to the place (`ADDPS` at 0x00A46DB3). A facing
    /// of no length is turned as +x is (`FromTo` makes it unit by [`Vec3::normalized_or_x_axis`]), one opposite +y a
    /// half turn about +z. The patch cell's kind is its `CellKind` (0x00A49070 at 0x00A46E18): 9 where the patch holds
    /// no byte for it.
    pub(super) fn footprint(&self, patch: &WalkPatch, at: Vec2, facing: Vec2) -> Vec<(i32, i32, u8)> {
        let turn = Quat::from_to(Vec3::Y, facing.extend(0.0));
        // `CellPosition` (0x00A49BA9-0x00A49BC2): on the x87 stack, one rounding to a float.
        let cell_point = |i: i32, base: f32| {
            (f64::from(i) * f64::from(patch.cell) + f64::from(patch.padding) + f64::from(base)) as f32
        };
        let mut out = Vec::new();
        for column in 0..patch.columns {
            for row in 0..patch.rows {
                let local = Vec3::new(cell_point(column, patch.base.x), cell_point(row, patch.base.y), 0.0);
                let turned = turn.rotate(local);
                let point = Vec2::new(at.x + turned.x, at.y + turned.y);
                let kind = patch
                    .cells
                    .get((row * patch.columns + column) as usize)
                    .map_or(OFF_GRID, |b| b & 0x0F);
                // The level's cell by RowOfPoint and ColumnOfPoint (0x00A49410, 0x00A49440 at 0x00A46DBD): a point
                // below the base reads row or column 0.
                let (r, c) = self.point_cell(point);
                out.push((r, c, kind));
            }
        }
        out
    }

    /// A patch counted on the grid (`StampPlaceablePatch` 0x00A46E60, mode 0, as a detected trap's `StampTrapPatch`
    /// 0x0074E5E0 calls it): one added to the placeable counter of the grid cell under every cell of the patch's
    /// rectangle, whatever the patch holds there and whatever kind the level's cell is, the patch turned to the facing;
    /// patch cells falling into one grid cell count each (to 3). The kind is not touched.
    pub fn count_patch(&mut self, patch: &WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.add_counter(row, column);
        }
    }

    /// A patch's count taken off (`StampPlaceablePatch` 0x00A46E60, mode 1, as `UnstampTrapPatch` 0x0074E640 calls it,
    /// the PUSH 1 at 0x0074E664): one off the counter under every cell of the patch, to the floor of 0. No record says
    /// whether the count is on: a trap that sprang and is then undetected takes it off a second time.
    pub fn uncount_patch(&mut self, patch: &WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.remove_counter(row, column);
        }
    }
}

/// `Geometry::PointWithinRadius2D` (0x004EB010): whether `a` is within `r` of `b` in x and y. The squared distance,
/// y*y + x*x + 0*0 on the x87 stack, is stored as a float (0x004EB04C) and compared with r * r unrounded (0x004EB058):
/// at most r * r is within (0x004EB05F, the JP taking greater and not a number to false).
pub(super) fn point_within_radius_2d(a: Vec2, b: Vec2, r: f32) -> bool {
    let d = a - b;
    let squared = (f64::from(d.y) * f64::from(d.y) + f64::from(d.x) * f64::from(d.x)) as f32;
    f64::from(squared) <= f64::from(r) * f64::from(r)
}

/// `Geometry::SegmentIntersection2D` (0x0074BBC0): where the segment `p0`-`p1` meets the segment `q0`-`q1` in x and y.
/// The cross product of the two directions is rounded to a float (0x0074BBEF) and a zero one (parallel segments) meets
/// nothing. The two parameters, `t` along p and `u` along q, are each a numerator rounded to a float over that cross
/// product, rounded to a float (0x0074BC34, 0x0074BC4E); either outside 0 to 1 meets nothing (not a number passes, as
/// the x87 compares do). The point is `p0 + t (p1 - p0)`, each axis rounded to a float. The x87's extended
/// intermediates are f64 here.
pub fn segment_intersection_2d(p0: Vec2, p1: Vec2, q0: Vec2, q1: Vec2) -> Option<Vec2> {
    let f = |v: f32| f64::from(v);
    let (dpx, dpy) = (f(p1.x) - f(p0.x), f(p1.y) - f(p0.y));
    let (dqx, dqy) = (f(q1.x) - f(q0.x), f(q1.y) - f(q0.y));
    let cross = (dpx * dqy - dqx * dpy) as f32;
    if cross == 0.0 {
        return None;
    }
    let (e, g) = (f(p0.y) - f(q0.y), f(p0.x) - f(q0.x));
    let t = (f((e * dqx - g * dqy) as f32) / f(cross)) as f32;
    let u = (f((e * dpx - g * dpy) as f32) / f(cross)) as f32;
    if t < 0.0 || t > 1.0 || u < 0.0 || u > 1.0 {
        return None;
    }
    let t = f(t);
    Some(Vec2::new((f(p0.x) + dpx * t) as f32, (dpy * t + f(p0.y)) as f32))
}
