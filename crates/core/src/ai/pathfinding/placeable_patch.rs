//! `CCPlaceable`'s patch and use-spot methods on the grid, its traps' counters among them.

use crate::ai::movement::path_search::Mover;
use crate::ai::movement::path_search::UseRing;
use crate::ai::pathfinding::grid::OFF_GRID;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::Scene;
use crate::math::Quat;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::placement::SafeProbe;

/// What `CCPlaceable::GetPatchUseSpot` (0x0074DFB0) answers its caller, `MeleeRingSpot` (0x0074F240).
#[derive(Clone, Copy, Debug, PartialEq)]
enum PatchUseSpot {
    /// 0: no spot from the patch (none for the state, or a user inside the rectangle far from its centre); the caller makes
    /// the circle about the placeable.
    Ring,
    /// -1: the user stays where it is (`out` the user).
    Stay,
    /// 1: the line spot (`out`), the near side (`d`) and the far side (`e`).
    Spots([Vec2; 3]),
}

/// How far a melee ring's spot is searched for safe ground about it (`MeleeRingSpot` 0x0074F240 pushes the radius at its
/// `GetSafeLocation` call, 0x0074F591): for a door the float at 0x00AE7538 (0x0074F54A takes it).
const DOOR_SPOT_REACH: f32 = 1.5;
/// How far any other melee ring's spot is searched (the float at 0x00AE7130, 0x0074F54C).
const SPOT_REACH: f32 = 3.0;

/// One state's walk-grid patch of a placeable (DAOLib's `navigation::PatchesOf`, a `.pwk`; the host reads the file): its
/// cells (row by row, a byte each, the kind the low four bits) in the placeable's own space, a cell's point base + index *
/// cell + padding.
#[derive(Clone, Debug, Default)]
pub struct WalkPatch {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    pub base: Vec2,
    pub padding: f32,
    pub cells: Vec<u8>,
}

/// A placeable's patch as it is on a grid: the placeable's appearance (whose `.pwk` the patch is of), the state whose patch
/// it is (none stamped when the state is past the file's patches), and the place and facing it was stamped at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceableStamp {
    pub appearance: i32,
    pub state: i32,
    pub at: Vec2,
    pub facing: Vec2,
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
    /// patch's long side up to 2.5 m, or 0.25 where the door's local string 12 is set and not "none" (0x0074D250, an area
    /// transition: [`UseRing::area_transition`]). A user nearer the centre than the spot would be stays at the
    /// user. The two other spots are the centre moved along the facing, turned to the line's side, by InteractRadius +
    /// PersonalSpace + 0.5 + its alignment with the line (`|facing . line|`) and back the other way, no door extra.
    fn get_patch_use_spot(
        &self,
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
        // The segment from the centre to the user against the rectangle's edges, from its first corner through
        // (lo.x, hi.y), the last corner and (hi.x, lo.y) back to the first (0x0074E286, 0x0074E2AA, 0x0074E2CE, 0x0074E2F2): the first edge it meets.
        let corners = [lo, Vec2::new(lo.x, hi.y), hi, Vec2::new(hi.x, lo.y)];
        let hit = corners
            .iter()
            .zip(corners.iter().cycle().skip(1))
            .find_map(|(&q0, &q1)| segment_intersection_2d(centre, local_user, q0, q1));
        let Some(edge) = hit else {
            // A user it meets no edge of is inside: it stays where it is (-1) when nearer the centre than the first
            // corner, in space (`DistanceSquared` 0x0045B080 at 0x0074E598 and 0x0074E5AB): the centre at the user's z
            // (0x0074E301), the corner at the placeable's. Else it answers 0: the circle 0x0074F240 makes about the placeable.
            let centre = centre.extend(dz);
            let inside = local_user.extend(dz).distance_squared(centre) < lo.extend(0.0).distance_squared(centre);
            let answer = if inside { PatchUseSpot::Stay } else { PatchUseSpot::Ring };
            return (answer, half_diagonal_squared);
        };
        // `Vector3::Normalized` (0x00451A30 at 0x0074E38C) of the edge point less the centre, both at the user's z
        // (0x0074E301, 0x0074E308): a way in the plane.
        let out = (edge - centre).extend(0.0).normalized();
        // `GetPatchUseSpot` 0x0074DFB0: 0x0074E39A the door, 0x0074E3AC `HasLosMask`'s answer; an area transition's the float 0.25
        // at 0x00AFF3E8 (0x0074E3DD), another door's the long side x the doubles 3.0 (0x00AF0C38) and 0.25 (0x00AE7FE8), at
        // most the float 2.5 (0x00B03B08, past the double at 0x00B1BD60).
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

    /// `CCPlaceable::MeleeRingSpot` (0x0074F240, slot 0x98, DAOLib dev/PLACEABLES.md (a)): where a user at `user` walks to to
    /// use a placeable at `at` (+0x120) facing `facing`, `patch` its state's walk patch.
    ///
    /// GetPatchUseSpot (0x0074DFB0, `get_patch_use_spot`) gives the spots: a user it leaves where it is (-1, a user inside
    /// the rectangle near its centre, or nearer than the line spot) is the answer at once (0x0074F62B); its three spots
    /// (1) are the line spot, the near side and the far side, the user's z theirs. Where it gives none (0, no patch or a
    /// user inside the rectangle far from its centre) the one spot is on the circle of [`UseRing::circle`] about the
    /// placeable (0x0074F2F9..0x0074F3B8): the user, at the placeable's z, within it (`DistanceSquared` 0x0045B080 against
    /// the radius squared, `<=`), else the placeable moved toward the user by the radius (`Vector3::Normalized`
    /// 0x00451A30); that circle's radius then stands for the PersonalSpace in the last reach.
    ///
    /// The first spot tried that is free (`MovementPath::IsFree` 0x00A62A90, the user's own stamp radius:
    /// [`Mover::stamp_radius`] of its PersonalSpace) and, for a door, seen (`sees`, `Combat::LineOfSight` 0x0067C750 with the
    /// spot at its grid height, 0x0074F430) is asked GetSafeLocation (0x0073E370 at 0x0074F591) within 1.5 m for a door, 3
    /// m else, snap 1, reachable 0, no creature check, minimum radius 0: the answer where it finds one. `retry` (the 5th
    /// argument) skips the line spot and the near side (0x0074F407, 0x0074F47D): only the far side is tried, and a
    /// placeable with no three spots tries none. Else GetSafeLocation about the placeable's place, its own z, within
    /// max(the half diagonal, 1) + 0.5 + that PersonalSpace (or circle) + InteractRadius (0x0074F5A3..0x0074F618), snap 0,
    /// reachable 0: its answer, none being `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`. Each GetSafeLocation's candidate is
    /// IsLocationSafe's (0x0073DE70, [`WalkGrid::is_location_safe_in`] over `scene` and the user's `probe`): the point
    /// asked at its z (put on the ground where snapped), a ring point at its grid height.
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
            Some(patch) => self.get_patch_use_spot(patch, at.xy(), facing, user.xy(), user.z - at.z, ring),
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
        // GetSafeLocation with reachable 0 about `p`, given at `z`: IsLocationSafe at the point (its z) and the rings'
        // (their grid heights).
        let safe_about = |p: Vec2, z: f32, reach: f32| {
            let ray = |q: Vec2| {
                let qz = if q == p { z } else { self.grid_height_at(q) };
                self.is_location_safe_in(scene, q.extend(qz), probe)
            };
            self.get_safe_location_with(p, 0.0, reach, m.stamp_radius(), None, &ray)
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
                let z = if ring.door { self.grid_height_at(p) } else { z };
                let z = scene.map_or(z, |s| s.ground_height(p.extend(z)));
                safe_about(p, z, if ring.door { DOOR_SPOT_REACH } else { SPOT_REACH })
            })
            .or_else(|| {
                // `_CIsqrt` of the half diagonal squared (0x0074F5A7), at least 1 (0x0074F5B4), then 0.5 (0x00AE70F8), the
                // PersonalSpace (or circle) and InteractRadius summed on the x87 stack (0x0074F5D4..0x0074F5E8).
                let half_diagonal = half_diagonal_squared.sqrt().max(1.0);
                let reach = (f64::from(half_diagonal) + 0.5 + f64::from(space) + f64::from(ring.interact)) as f32;
                safe_about(at.xy(), at.z, reach)
            })
    }

    /// The level's cell under each of a placeable's patch's cells, with the patch cell's kind, as
    /// `Pathfinding::World::StampPatch` (0x00A46CC0) and `StampPlaceablePatch` (0x00A46E60) visit them: column by column
    /// (+0x20, the outer loop), row by row within (+0x24), each cell's point (`Grid::CellPosition` 0x00A49B70 on the patch:
    /// the index times the cell plus the padding plus the base, rounded once to a float; its height the patch's, which
    /// `WalkPatch` has none of, so 0) turned by `Quaternion::FromTo` (0x004EDF80) from `UnitY` (0x004EDE20) to the facing
    /// (`RotateVector` 0x004CB6D0) and moved to the place (`ADDPS` at 0x00A46DB3). A facing of no length is turned as +x
    /// is (`FromTo` makes it unit by [`Vec3::normalized_or_x_axis`]), one opposite +y a half turn about +z. The patch
    /// cell's kind is its `CellKind` (0x00A49070 at 0x00A46E18): 9 where the patch holds no byte for it.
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
                // The level's cell by RowOfPoint and ColumnOfPoint (0x00A49410, 0x00A49440 at 0x00A46DBD): a point below the base
                // reads row or column 0.
                let (r, c) = self.point_cell(point);
                out.push((r, c, kind));
            }
        }
        out
    }

    /// A placeable's patch for a state put on the grid and recorded (`patch` none when the state has none: recorded alone).
    pub fn stamp_placeable(&mut self, owner: u32, stamp: PlaceableStamp, patch: Option<&WalkPatch>) {
        if let Some(patch) = patch {
            self.stamp(owner, patch, stamp.at, stamp.facing);
        }
        self.placeables.insert(owner, stamp);
    }

    /// A placeable's recorded patch taken out (`patch`, the recorded state's, none when it had none), and its record.
    pub fn unstamp_placeable(&mut self, owner: u32, patch: Option<&WalkPatch>) {
        if let Some(stamp) = self.placeables.remove(&owner)
            && let Some(patch) = patch
        {
            self.unstamp(owner, patch, stamp.at, stamp.facing);
        }
    }

    /// `CCPlaceable::ForScript_SetTrapDetected` (0x0074FBD0) on this grid: nothing when the flag is the one the grid last
    /// saw and `force` is clear (0x0074FBDD, 0x0074FBE5); else the flag is kept (0x0074FBE7) and, any value but 0
    /// (0x0074FBF4), the trap counted ([`Self::count_trap`]'s stamp, 0x0074FBF8), a value of 0 lifted
    /// ([`Self::uncount_trap`]'s, 0x0074FC02). So a flag changed from one value other than 0 to another is counted again, and
    /// a forced one is applied whatever the grid saw. `UpdateGlow` (0x0074FBED) is the host's, read from the state.
    pub fn for_script_set_trap_detected(
        &mut self,
        owner: u32,
        detected: i32,
        force: bool,
        patch: Option<&WalkPatch>,
        at: Vec2,
        facing: Vec2,
    ) {
        if !force && self.trap_detected_value(owner) == detected {
            return;
        }
        if detected != 0 {
            self.trap_detected.insert(owner, detected);
            self.stamp_trap_patch(patch, at, facing);
        } else {
            self.trap_detected.remove(&owner);
            self.unstamp_trap_patch(patch, at, facing);
        }
    }

    /// `CCPlaceable::RestoreState` (0x007500D0) on this grid: `ForScript_SetTrapDetected(+0x5EC, 1)`, the placeable's own
    /// flag applied with force, whatever this grid saw: a flag other than 0 counted again, a flag of 0 lifted again (one off
    /// its current patch's cells, to the floor of 0, a count another trap or an area of effect made there too). It is the
    /// placeable's slot 0x158, which runs on every object of each area as the areas are restored
    /// (`CCArea::RestoreStateOnObjects` 0x0067C0D0, CALL at 0x0067C126, down the area's list of objects; from
    /// `CCModule::OnGameLoaded` 0x005FE900 and `GameModeLoading::UpdateAreaListSwap` 0x006C8800): that call is this one.
    /// The other, on an object made from a template (`CreateObjectFromTemplate`, CALL at 0x00686320), comes before the
    /// object's SetLocation (0x00686370): its area (+0x254) is still the constructor's none (0x006998D6), so
    /// `StampPlaceablePatch` finds no grid (0x00A46E86) and no grid is touched: that one is not made here.
    /// `UpdateGlow` (0x0074FBED) is not this grid's: the glow is drawn from the object's `trap_detected` state, which the
    /// restore leaves as it is.
    pub fn restore_state(&mut self, owner: u32, detected: i32, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.for_script_set_trap_detected(owner, detected, true, patch, at, facing);
    }

    /// A trap detected (`CCPlaceable::ForScript_SetTrapDetected` 0x0074FBD0 with a new flag of 1 -> `StampTrapPatch`
    /// 0x0074E5E0 -> `StampPlaceablePatch` 0x00A46E60, mode 0): one is added for every cell of the patch's rectangle,
    /// whatever the patch holds there and whatever kind the level's cell is, the patch turned to the facing; cells falling
    /// into one grid cell count each (to 3). The kind is not touched. `patch` is the placeable's current state's, at its
    /// current place (+0x658, +0x120, +0x130): none where the state has none (0x0074E5E0's bounds and null tests), and
    /// then the flag is applied with nothing counted. A flag already applied is not applied again (0x0074FBDC).
    pub fn count_trap(&mut self, owner: u32, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.for_script_set_trap_detected(owner, 1, false, patch, at, facing);
    }

    /// A trap undetected (0x0074FBD0 with a new flag of 0 -> `CCPlaceable::UnstampTrapPatch` 0x0074E640 -> 0x00A46E60,
    /// mode 1, the PUSH 1 at 0x0074E664): one off for every cell of the patch the placeable has now, at the place and
    /// facing it has now (0x0074E65C: the patch from the current +0x658, the position +0x120 and orientation +0x130), not
    /// what was counted; nothing where the state has none (0x0074E64D). No record says whether the count is still on: a
    /// trap that sprang (0x0074F900, its own removal) takes it off a second time, to the floor of 0.
    pub fn uncount_trap(&mut self, owner: u32, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.for_script_set_trap_detected(owner, 0, false, patch, at, facing);
    }

    /// `StampTrapPatch` (0x0074E5E0) itself: mode 0 over the patch, where there is one.
    fn stamp_trap_patch(&mut self, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        let Some(patch) = patch else { return };
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.add_counter(row, column);
        }
    }

    /// A trap sprung (`RaiseTrapTriggeredEvent` 0x0074F900, whose first act is `UnstampTrapPatch`, CALL 0x0074F925): the
    /// count taken off the placeable's current patch and place, the detected flag left as it is
    /// ([`crate::game::traps::raise_trap_triggered_event`]).
    pub fn spring_trap(&mut self, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        self.unstamp_trap_patch(patch, at, facing);
    }

    /// `UnstampTrapPatch` (0x0074E640) itself: mode 1 over the patch, unconditionally where there is one (0x0074E664).
    fn unstamp_trap_patch(&mut self, patch: Option<&WalkPatch>, at: Vec2, facing: Vec2) {
        let Some(patch) = patch else { return };
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.remove_counter(row, column);
        }
    }

    /// Whether this grid has applied a trap's detected flag.
    pub fn trap_detected(&self, owner: u32) -> bool {
        self.trap_detected.contains_key(&owner)
    }

    /// A trap's detected flag as this grid last applied it, 0 where it has applied none.
    pub fn trap_detected_value(&self, owner: u32) -> i32 {
        self.trap_detected.get(&owner).copied().unwrap_or(0)
    }

    /// What a placeable's patch on this grid was stamped with, none when it has none here.
    pub fn placeable_stamp(&self, owner: u32) -> Option<PlaceableStamp> {
        self.placeables.get(&owner).copied()
    }

    /// The placeables with a patch recorded on this grid.
    pub fn stamped_placeables(&self) -> impl Iterator<Item = u32> + '_ {
        self.placeables.keys().copied()
    }
}

/// `Geometry::PointWithinRadius2D` (0x004EB010): whether `a` is within `r` of `b` in x and y. The squared distance, y*y +
/// x*x + 0*0 on the x87 stack, is stored as a float (0x004EB04C) and compared with r * r unrounded (0x004EB058): at most
/// r * r is within (0x004EB05F, the JP taking greater and not a number to false).
pub(super) fn point_within_radius_2d(a: Vec2, b: Vec2, r: f32) -> bool {
    let d = a - b;
    let squared = (f64::from(d.y) * f64::from(d.y) + f64::from(d.x) * f64::from(d.x)) as f32;
    f64::from(squared) <= f64::from(r) * f64::from(r)
}

/// `Geometry::SegmentIntersection2D` (0x0074BBC0): where the segment `p0`-`p1` meets the segment `q0`-`q1` in x and y.
/// The cross product of the two directions is rounded to a float (0x0074BBEF) and a zero one (parallel segments) meets
/// nothing. The two parameters, `t` along p and `u` along q, are each a numerator rounded to a float over that cross
/// product, rounded to a float (0x0074BC34, 0x0074BC4E); either outside 0 to 1 meets nothing (not a number passes, as
/// the x87 compares do). The point is `p0 + t (p1 - p0)`, each axis rounded to a float. The x87's extended intermediates
/// are f64 here.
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::pathfinding::tests_support::BLOCKED_KIND;
    use crate::ai::pathfinding::tests_support::OTHER_TRAP;
    use crate::ai::pathfinding::tests_support::PLACE;
    use crate::ai::pathfinding::tests_support::TRAP;
    use crate::ai::pathfinding::tests_support::TRAP_AT;
    use crate::ai::pathfinding::tests_support::TRAP_CELL;
    use crate::ai::pathfinding::tests_support::TRAP_GRID_CELLS;
    use crate::ai::pathfinding::tests_support::TRAP_GRID_COLUMNS;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::near;
    use crate::ai::pathfinding::tests_support::one_cell_patch;
    use crate::ai::pathfinding::tests_support::plain_ring;
    use crate::ai::pathfinding::tests_support::spot_of;

    /// `Geometry::SegmentIntersection2D` (0x0074BBC0): two segments crossing inside both answer the crossing,
    /// p0 + t (p1 - p0) (0x0074BC86-0x0074BCA2).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_crossing_segments_meet_at_the_crossing() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
            Vec2::new(2.0, 0.0),
        );
        assert_eq!(hit, Some(Vec2::new(1.0, 1.0)));
        let hit = segment_intersection_2d(
            Vec2::new(-1.0, 3.0),
            Vec2::new(3.0, 3.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(2.0, 5.0),
        );
        assert_eq!(hit, Some(Vec2::new(2.0, 3.0)));
    }

    /// 0x0074BBC0: a zero cross product (parallel segments, collinear ones that overlap too) meets nothing
    /// (0x0074BBF3-0x0074BC11).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_parallel_and_collinear_segments_meet_nothing() {
        let parallel = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
        );
        assert_eq!(parallel, None);
        let overlapping = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(3.0, 0.0),
        );
        assert_eq!(overlapping, None);
    }

    /// 0x0074BBC0: q's line meeting p's before p0 (t < 0) is no hit (0x0074BC58-0x0074BC5F).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_before_p0_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(-1.0, -1.0),
            Vec2::new(-1.0, 1.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: q's line meeting p's past p1 (t > 1) is no hit (0x0074BC61-0x0074BC6A).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_past_p1_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, -1.0),
            Vec2::new(2.0, 1.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: p's line meeting q's before q0 (u < 0) is no hit (0x0074BC6C-0x0074BC79).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_before_q0_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 2.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: p's line meeting q's past q1 (u > 1) is no hit (0x0074BC7B-0x0074BC84).
    #[test]
    fn segment_intersection_2d_0x0074bbc0_a_crossing_past_q1_is_none() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(1.0, -2.0),
            Vec2::new(1.0, -1.0),
        );
        assert_eq!(hit, None);
    }

    /// 0x0074BBC0: the range tests are strict (FCOM's less-than alone fails them), so a crossing at an end of either
    /// segment, t or u 0 or 1, is a hit at that end.
    #[test]
    fn segment_intersection_2d_0x0074bbc0_the_ends_are_inclusive() {
        let end = Vec2::new(1.0, 0.0);
        // t = 1: at p1.
        assert_eq!(
            segment_intersection_2d(Vec2::new(0.0, 0.0), end, Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0)),
            Some(end)
        );
        // t = 0: at p0.
        assert_eq!(
            segment_intersection_2d(end, Vec2::new(2.0, 0.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0)),
            Some(end)
        );
        // u = 0: at q0.
        assert_eq!(
            segment_intersection_2d(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), end, Vec2::new(1.0, 1.0)),
            Some(end)
        );
        // u = 1: at q1.
        assert_eq!(
            segment_intersection_2d(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(1.0, 1.0), end),
            Some(end)
        );
    }

    /// 0x0074BBC0 reads and writes x and y alone (nothing past offset 4): points differing only in z meet at the same
    /// place.
    #[test]
    fn segment_intersection_2d_0x0074bbc0_reads_x_and_y_alone() {
        let low = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
        ];
        let high = [
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(2.0, 2.0, -3.0),
            Vec3::new(0.0, 2.0, 9.0),
            Vec3::new(2.0, 0.0, 1.0),
        ];
        let meet = |v: [Vec3; 4]| segment_intersection_2d(v[0].xy(), v[1].xy(), v[2].xy(), v[3].xy());
        assert_eq!(meet(low), Some(Vec2::new(1.0, 1.0)));
        assert_eq!(meet(high), meet(low));
    }

    /// 0x0074BBC0 stores t as a float (0x0074BC34) and makes the point from that float: from (0, 0) to (29, 0) against
    /// x = 15, t = 15/29 rounds down by a third of its last bit, and 29 t is then 15 less one of its last bit, not 15.
    #[test]
    fn segment_intersection_2d_0x0074bbc0_the_point_is_made_from_t_rounded_to_a_float() {
        let hit = segment_intersection_2d(
            Vec2::new(0.0, 0.0),
            Vec2::new(29.0, 0.0),
            Vec2::new(15.0, -1.0),
            Vec2::new(15.0, 1.0),
        )
        .expect("the segments cross");
        assert_eq!(hit, Vec2::new(14.999999, 0.0));
        assert_ne!(hit.x, 15.0);
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the rectangle runs from the first cell's point less 0.5 m to the last cell's plus
    /// 0.5 m (CellPosition 0x00A49B70 at the four corner cells) and is turned from +y to the facing (Quaternion::FromTo
    /// 0x004EDF80) about the placeable. A 2 by 1 patch faced +x has its long side along -y: its rectangle is x 4.75 to 5.75,
    /// y 3.75 to 5.25, its centre (5.25, 4.5), and a user due east of the centre comes to the east edge x = 5.75.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_turns_the_rectangle_by_the_facing() {
        let g = make(vec![0u8; 400], 20);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        let spot = spot_of(&g, &patch, Vec2::X, Vec2::new(9.0, 4.5), 0.0, plain_ring(), &|_| true);
        assert!(near(spot, Vec2::new(6.25, 4.5)), "{spot:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): a line from the centre through a corner meets the edges there (0x0074E286 to
    /// 0x0074E2F2, the first edge met in order), and the spot is the corner pushed on along the line.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_a_line_through_a_corner_takes_the_corner() {
        let g = make(vec![0u8; 400], 20);
        let spot = spot_of(
            &g,
            &one_cell_patch(),
            Vec2::Y,
            Vec2::new(8.25, 8.25),
            0.0,
            plain_ring(),
            &|_| true,
        );
        let corner = Vec2::new(5.75, 5.75);
        assert!(near(spot, corner + Vec2::new(1.0, 1.0).normalized() * 0.5), "{spot:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the edge point and the centre both take the user's z (0x0074E301, 0x0074E308), so the
    /// push is along the plane's unit direction whatever the heights: a user 2 m above or below gets the same spot.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_pushes_in_the_plane_whatever_the_heights() {
        let g = make(vec![0u8; 400], 20);
        for dz in [0.0, 2.0, -2.0] {
            let spot = spot_of(
                &g,
                &one_cell_patch(),
                Vec2::Y,
                Vec2::new(8.25, 5.25),
                dz,
                plain_ring(),
                &|_| true,
            );
            assert!(near(spot, Vec2::new(6.25, 5.25)), "dz {dz}: {spot:?}");
        }
    }

    /// `GetPatchUseSpot` (0x0074DFB0): a door's extra push is 0.25 for an area transition (HasLosMask 0x0074D250, the float
    /// at 0x00AFF3E8), else 0.75 of the patch's long side (0x00AF0C38 x 0x00AE7FE8) up to 2.5 (0x00B03B08); no door, none.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_a_doors_extra_push() {
        let g = make(vec![0u8; 400], 20);
        let user = Vec2::new(9.5, 5.25);
        let door = |area_transition| UseRing {
            door: true,
            area_transition,
            ..plain_ring()
        };
        // One cell of 0.5 m: east edge 5.75, then 0.5 and the extra.
        let one = |ring| spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, ring, &|_| true);
        assert!(near(one(plain_ring()), Vec2::new(6.25, 5.25)));
        assert!(near(one(door(true)), Vec2::new(6.5, 5.25)));
        assert!(near(one(door(false)), Vec2::new(6.25 + 0.375, 5.25)));
        // Eight cells long, 4 m: 0.75 of it is 3, held to 2.5. Placed at (1, 5), the rectangle runs x 0.75 to 5.25.
        let long = WalkPatch {
            columns: 8,
            ..one_cell_patch()
        };
        let spot = g.melee_ring_spot(
            Some(&long),
            Vec3::new(1.0, 5.0, 0.0),
            Vec2::Y,
            Vec3::new(9.5, 5.25, 0.0),
            door(false),
            &|_| true,
            None,
            &SafeProbe::default(),
        );
        // East edge x = 1 + 4.25 = 5.25, then 0.5 + 2.5.
        assert!(near(spot, Vec2::new(8.25, 5.25)), "{spot:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): a line spot strictly farther from the centre than the user (0x0074E44F, `TEST
    /// AH,0x41`) leaves the user where it is (the answer -1).
    #[test]
    fn get_patch_use_spot_0x0074dfb0_a_user_nearer_than_the_spot_stays() {
        let g = make(vec![0u8; 400], 20);
        // East edge 5.75, the spot would be 6.25.
        let user = Vec2::new(5.9, 5.25);
        let spot = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, plain_ring(), &|_| true);
        assert_eq!(spot, Some(user));
    }

    /// Fixture for the side spots: a grid whose line spot is blocked, a user whose way from the centre (3, -1) has the dot
    /// -1/sqrt(10) with the facing +y, the centre, and the side spots' distance from it for [`plain_ring`]: PersonalSpace
    /// 0.5 + InteractRadius 0 + 0.5 + |facing . direction|.
    fn side_spot_case() -> (WalkGrid, Vec2, Vec2, f32) {
        let mut g = make(vec![0u8; 400], 20);
        let centre = Vec2::new(5.25, 5.25);
        let user = Vec2::new(8.25, 4.25);
        let way = (user - centre).normalized();
        let line = Vec2::new(5.75, 5.25 + way.y / way.x * 0.5) + way * 0.5;
        let (row, column) = g.cell_of(line);
        g.set_kind(row, column, BLOCKED_KIND);
        (g, user, centre, 0.5 + 0.0 + 0.5 + way.y.abs())
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the near side spot is the centre moved along the facing by InteractRadius +
    /// PersonalSpace + 0.5 + |facing . direction| (0x0074E473-0x0074E540), the facing first negated where that dot is
    /// negative (0x0074E4B3) so the spot is on the line's side: here -y. With the line spot blocked 0x0074F240 takes it.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_the_near_side_spot_follows_the_facing_turned_to_the_line() {
        let (g, user, centre, along) = side_spot_case();
        let near_side = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, plain_ring(), &|_| true);
        assert!(near(near_side, centre - Vec2::Y * along), "{near_side:?}");
    }

    /// `GetPatchUseSpot` (0x0074DFB0): the far side spot is the centre moved the same distance the other way along the
    /// turned facing (0x0074E543-0x0074E57B, `FCHS`): here +y. 0x0074F240's retry takes the far one alone.
    #[test]
    fn get_patch_use_spot_0x0074dfb0_the_far_side_spot_is_the_near_one_mirrored_in_the_centre() {
        let (g, user, centre, along) = side_spot_case();
        let retry = UseRing {
            retry: true,
            ..plain_ring()
        };
        let far_side = spot_of(&g, &one_cell_patch(), Vec2::Y, user, 0.0, retry, &|_| true);
        assert!(near(far_side, centre + Vec2::Y * along), "{far_side:?}");
    }

    /// `MeleeRingSpot` (0x0074F240) for a placeable at [`PLACE`] facing +y, a user on its floor.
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
            Vec2::Y,
            user.extend(0.0),
            ring,
            sees,
            None,
            probe,
        )
    }

    /// Fixture: a door that is an area transition (its extra 0.25), for [`plain_ring`]'s user.
    fn door_ring() -> UseRing {
        UseRing {
            door: true,
            area_transition: true,
            ..plain_ring()
        }
    }

    /// A user GetPatchUseSpot leaves where it is (-1) is the answer at once (0x0074F3BD, 0x0074F62B): no spot is tested, so
    /// even on a grid of walls, with nothing seen, the answer is the user's place.
    #[test]
    fn melee_ring_spot_0x0074f240_a_user_the_patch_leaves_is_the_answer_untested() {
        let g = make(vec![BLOCKED_KIND; 400], 20);
        let asked = std::cell::Cell::new(0);
        let sees = |_: Vec2| {
            asked.set(asked.get() + 1);
            false
        };
        let probe = SafeProbe::default();
        // Inside the rectangle near its centre, and nearer the centre than the line spot (6.25, 5.25) would be.
        for user in [Vec2::new(5.4, 5.3), Vec2::new(5.9, 5.25)] {
            assert_eq!(
                ring_spot(&g, Some(&one_cell_patch()), user, door_ring(), &sees, &probe),
                Some(user)
            );
        }
        assert_eq!(asked.get(), 0);
    }

    /// With no spot from the patch (0) the one spot is on the circle about the placeable (0x0074F31B..0x0074F3B8): the user
    /// within the radius (its distance squared at most the radius squared, so one on the circle too), else the placeable
    /// moved toward the user by the radius. Here 4 PersonalSpaces, 2 m.
    #[test]
    fn melee_ring_spot_0x0074f240_with_no_patch_takes_the_user_within_the_circle_else_its_rim() {
        let g = make(vec![0u8; 400], 20);
        let probe = SafeProbe::default();
        let spot = |user: Vec2| ring_spot(&g, None, user, plain_ring(), &|_| true, &probe);
        assert!(near(spot(Vec2::new(6.0, 5.0)), Vec2::new(6.0, 5.0)));
        assert!(near(spot(Vec2::new(7.0, 5.0)), Vec2::new(7.0, 5.0)), "on the circle");
        assert!(near(spot(Vec2::new(9.0, 5.0)), Vec2::new(7.0, 5.0)));
        assert!(near(spot(Vec2::new(5.0, 2.0)), Vec2::new(5.0, 3.0)));
    }

    /// With three spots (1) they are tried line spot, near side, far side (0x0074F409, 0x0074F461, 0x0074F4D3): a door
    /// that sees none is asked of each in that order.
    #[test]
    fn melee_ring_spot_0x0074f240_tries_the_line_spot_then_the_near_side_then_the_far_side() {
        let g = make(vec![0u8; 400], 20);
        let seen = std::cell::RefCell::new(Vec::new());
        let sees = |p: Vec2| {
            seen.borrow_mut().push(p);
            false
        };
        ring_spot(
            &g,
            Some(&one_cell_patch()),
            Vec2::new(8.25, 5.25),
            door_ring(),
            &sees,
            &SafeProbe::default(),
        );
        let seen = seen.into_inner();
        // The east edge 5.75 and 0.25 + 0.5 on; the centre (5.25, 5.25) and 1 m along +y and back.
        let want = [Vec2::new(6.5, 5.25), Vec2::new(5.25, 6.25), Vec2::new(5.25, 4.25)];
        assert_eq!(seen.len(), want.len(), "{seen:?}");
        for (p, w) in seen.iter().zip(want) {
            assert!(near(Some(*p), w), "{seen:?}");
        }
    }

    /// A spot is accepted when it is free at the user's own movement radius (`MovementPath::IsFree` 0x00A62A90: the stamp
    /// radius of its PersonalSpace, halved) and, for a door, seen (0x0074F444): a user of PersonalSpace 2 (IsFree's radius
    /// 0.6) finds the line spot (8, 5.25) shut by a wall 0.56 m off, so the near side is the first asked to be seen; one
    /// not seen is passed over for the far side.
    #[test]
    fn melee_ring_spot_0x0074f240_takes_a_spot_free_for_the_user_and_seen_by_a_door() {
        let mut g = make(vec![0u8; 400], 20);
        // The cell whose middle is (8.25, 5.75).
        g.set_kind(11, 16, BLOCKED_KIND);
        let ring = UseRing {
            personal_space: 2.0,
            circle: crate::world::doors::no_patch_radius(2.0),
            ..door_ring()
        };
        let seen = std::cell::RefCell::new(Vec::new());
        let sees = |p: Vec2| {
            seen.borrow_mut().push(p);
            seen.borrow().len() >= 2
        };
        let found = ring_spot(
            &g,
            Some(&one_cell_patch()),
            Vec2::new(8.25, 5.25),
            ring,
            &sees,
            &SafeProbe::default(),
        );
        let seen = seen.into_inner();
        // The side spots 2 + 0.5 from the centre along the facing.
        let (near_side, far_side) = (Vec2::new(5.25, 7.75), Vec2::new(5.25, 2.75));
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(
            near(Some(seen[0]), near_side) && near(Some(seen[1]), far_side),
            "{seen:?}"
        );
        assert!(near(found, far_side), "{found:?}");
    }

    /// Retry (the 5th argument, 0x0074F407 and 0x0074F47D) skips the line spot and the near side; a placeable with no
    /// patch has the circle's one spot alone, which is then not tried: the search about the placeable answers.
    #[test]
    fn melee_ring_spot_0x0074f240_retry_skips_a_patchless_placeables_one_spot() {
        let g = make(vec![0u8; 400], 20);
        let probe = SafeProbe::default();
        let user = Vec2::new(9.0, 5.0);
        let retry = UseRing {
            retry: true,
            ..plain_ring()
        };
        assert!(near(
            ring_spot(&g, None, user, plain_ring(), &|_| true, &probe),
            Vec2::new(7.0, 5.0)
        ));
        assert!(near(ring_spot(&g, None, user, retry, &|_| true, &probe), PLACE));
    }

    /// An accepted spot is asked GetSafeLocation within 3 m, a door's within 1.5 m (0x0074F54C, 0x0074F554 at 0x0074F591):
    /// with IsLocationSafe's IsFree at 2.5 m and a wall of cell middles down x = 7.25, a point is safe at x 4.75 between
    /// two rows' middles: 1.5 m from the line spot (6.25, 5.25), found on its ring's left side; a door's line spot
    /// (6.5, 5.25) has none within 1.5 m, and the search about the placeable (5, 5) answers its first ring's left side.
    #[test]
    fn melee_ring_spot_0x0074f240_searches_about_an_accepted_spot_within_its_reach() {
        let mut g = make(vec![0u8; 400], 20);
        for row in 0..20 {
            g.set_kind(row, 14, BLOCKED_KIND);
        }
        let probe = SafeProbe {
            half: 5.0,
            ..Default::default()
        };
        let user = Vec2::new(8.25, 5.25);
        let plain = ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &probe);
        assert!(near(plain, Vec2::new(4.75, 4.0)), "{plain:?}");
        let door = ring_spot(&g, Some(&one_cell_patch()), user, door_ring(), &|_| true, &probe);
        assert!(near(door, Vec2::new(4.75, 5.0)), "{door:?}");
    }

    /// With no spot accepted, GetSafeLocation about the placeable's own place (+0x120, 0x0074F611), not the rectangle's
    /// centre, within max(half diagonal, 1) + 0.5 + R + InteractRadius (0x0074F5A3..0x0074F5E8), R the circle's radius
    /// where the spot came from the circle (0x0074F324): a placeable walled in to 2 m about it is reached on the ring at
    /// 2.25 m, within 1 + 0.5 + 2 but past 1 + 0.5 + its user's PersonalSpace.
    #[test]
    fn melee_ring_spot_0x0074f240_falls_back_about_the_placeable_within_the_circles_reach() {
        let g = make(vec![0u8; 400], 20);
        let probe = SafeProbe::default();
        let unseen = ring_spot(
            &g,
            Some(&one_cell_patch()),
            Vec2::new(8.25, 5.25),
            door_ring(),
            &|_| false,
            &probe,
        );
        assert_eq!(
            unseen,
            Some(PLACE),
            "the placeable's place, not the centre (5.25, 5.25)"
        );
        let mut walled = make(vec![0u8; 400], 20);
        for row in 6..=13 {
            for column in 6..=13 {
                walled.set_kind(row, column, BLOCKED_KIND);
            }
        }
        let found =
            ring_spot(&walled, None, Vec2::new(9.0, 5.0), plain_ring(), &|_| true, &probe).expect("the ring at 2.25 m");
        let off = found - PLACE;
        assert_eq!(off.x.abs().max(off.y.abs()), 2.25, "{found:?}");
    }

    /// Each GetSafeLocation candidate is IsLocationSafe's for the user (0x0073DE70 over the probe): a creature standing on
    /// the line spot refuses it, and a ring point about it is taken instead.
    #[test]
    fn melee_ring_spot_0x0074f240_asks_is_location_safe_for_the_user() {
        let g = make(vec![0u8; 400], 20);
        let user = Vec2::new(8.25, 5.25);
        let line = Vec2::new(6.25, 5.25);
        let clear = SafeProbe {
            half: 0.3,
            ..Default::default()
        };
        let found = ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &clear);
        assert!(near(found, line), "{found:?}");
        let crowded = SafeProbe {
            discs: vec![crate::world::placement::Disc {
                id: 1,
                centre: line,
                radius: 0.3,
            }],
            ..clear
        };
        let found =
            ring_spot(&g, Some(&one_cell_patch()), user, plain_ring(), &|_| true, &crowded).expect("a ring point");
        assert!(found.distance(line) > 1e-3, "{found:?}");
        let off = found - line;
        assert!(off.x.abs().max(off.y.abs()) <= SPOT_REACH);
    }

    /// Fixture: the counter of a cell two traps counted.
    const BOTH_COUNTED: u8 = 2;

    /// Fixture: a trap whose state has no patch.
    const PATCHLESS_TRAP: u32 = 9;

    /// Fixture: a place away from [`TRAP_AT`], over another cell.
    const AWAY: Vec2 = Vec2::new(7.0, 7.0);

    /// `UnstampTrapPatch` (0x0074E640) takes the count off where the placeable is now (0x0074E65C), not where it was
    /// counted, and unconditionally (0x0074E664): a sprung trap undetected takes a second count off a shared cell.
    #[test]
    fn unstamp_trap_patch_lifts_at_the_current_place_and_unconditionally() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.uncount_trap(TRAP, Some(&patch), AWAY, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1, "the counted cell keeps its count");
        // Counted, sprung, then undetected: two removals; another trap's count on the cell goes with the second.
        g.count_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), BOTH_COUNTED);
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert!(g.trap_detected(OTHER_TRAP), "a spring leaves the flag");
        g.uncount_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        // A state with no patch: the flag is applied, nothing counted or lifted (0x0074E64D).
        g.count_trap(PATCHLESS_TRAP, None, TRAP_AT, Vec2::Y);
        assert!(g.trap_detected(PATCHLESS_TRAP));
        g.uncount_trap(PATCHLESS_TRAP, None, TRAP_AT, Vec2::Y);
        assert!(!g.trap_detected(PATCHLESS_TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): force clear and the flag unchanged (0x0074FBDF, JZ 0x0074FC07) does
    /// nothing, for a set flag and for 0 alike.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_does_nothing_for_an_unchanged_flag() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
        assert_eq!(g.trap_detected_value(TRAP), 1);
        // 0 on a trap never set: another trap's count under it is left.
        g.for_script_set_trap_detected(OTHER_TRAP, 0, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): a flag changed to anything but 0 is kept (0x0074FBE7) and the patch
    /// stamped once (CALL 0x0074E5E0) at the placeable's place and facing.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_stamps_a_set_flag() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&one_cell_patch()), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert_eq!(g.trap_detected_value(TRAP), 1);
        assert!(g.trap_detected(TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): a flag changed to 0 is kept and the patch unstamped (CALL 0x0074E640)
    /// where the placeable is now, not where it was stamped.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_unstamps_a_cleared_flag_where_the_trap_is_now() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(OTHER_TRAP, 1, false, Some(&patch), AWAY, Vec2::Y);
        g.for_script_set_trap_detected(TRAP, 0, false, Some(&patch), AWAY, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1, "the stamped cell keeps its count");
        let away = g.cell_of(AWAY);
        assert_eq!(
            g.placeable_counter(away.0, away.1),
            0,
            "the cell under it now loses one"
        );
        assert_eq!(g.trap_detected_value(TRAP), 0);
        assert!(!g.trap_detected(TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0) compares the whole int (0x0074FBDF CMP dword): 1 then 3 stamps twice.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_stamps_again_for_another_set_value() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(TRAP, 3, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 2);
        assert_eq!(g.trap_detected_value(TRAP), 3);
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0) with force (the byte at [ESP+8], JNZ 0x0074FBE7) skips the change test: an
    /// unchanged set flag stamps again, an unchanged 0 unstamps again.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_forced_applies_an_unchanged_flag() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(TRAP, 1, true, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 2);
        g.for_script_set_trap_detected(OTHER_TRAP, 0, true, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        g.for_script_set_trap_detected(OTHER_TRAP, 0, true, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
    }

    /// `RestoreState` (0x007500D0) passes force 1: a set flag the grid already holds is counted again on its patch.
    #[test]
    fn restore_state_counts_a_set_flag_again() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.restore_state(TRAP, 1, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), BOTH_COUNTED);
        assert_eq!(g.trap_detected_value(TRAP), 1);
    }

    /// `RestoreState` with a flag of 0 lifts its current patch (0x0074FC02) though nothing changed: another trap's count
    /// on the cell goes, and a cell at 0 stays at 0.
    #[test]
    fn restore_state_lifts_an_undetected_placeables_cells() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.count_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.restore_state(TRAP, 0, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        assert!(g.trap_detected(OTHER_TRAP));
        assert!(!g.trap_detected(TRAP));
        g.restore_state(PATCHLESS_TRAP, 0, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
    }

    /// The flag applied is the placeable's own and is kept (0x0074FBE7): the unforced set of the same value after does
    /// nothing; another value acts.
    #[test]
    fn restore_state_keeps_the_flag_it_applies() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.restore_state(TRAP, 3, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.trap_detected_value(TRAP), 3);
        g.for_script_set_trap_detected(TRAP, 3, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        g.for_script_set_trap_detected(TRAP, 0, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
    }

    /// A state with no patch (0x0074E5E0, 0x0074E640): restored, the flag is applied and no cell moves.
    #[test]
    fn restore_state_with_no_patch_applies_the_flag_alone() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.count_trap(OTHER_TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.restore_state(PATCHLESS_TRAP, 1, None, TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
        assert_eq!(g.trap_detected_value(PATCHLESS_TRAP), 1);
        g.restore_state(PATCHLESS_TRAP, 0, None, TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert!(!g.trap_detected(PATCHLESS_TRAP));
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0) keeps the flag (0x0074FBE7) before the stamp, so a state with no patch
    /// (0x0074E5FC) still has it set: the same flag again with a patch now is no change and stamps nothing, and the
    /// clear takes off what the patch then covers.
    #[test]
    fn for_script_set_trap_detected_0x0074fbd0_keeps_the_flag_with_no_patch() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        g.for_script_set_trap_detected(PATCHLESS_TRAP, 1, false, None, TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        assert_eq!(g.trap_detected_value(PATCHLESS_TRAP), 1);
        g.for_script_set_trap_detected(PATCHLESS_TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 0);
        g.for_script_set_trap_detected(OTHER_TRAP, 1, false, Some(&patch), TRAP_AT, Vec2::Y);
        g.for_script_set_trap_detected(PATCHLESS_TRAP, 0, false, None, TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1, "no patch, nothing taken off");
        assert!(!g.trap_detected(PATCHLESS_TRAP));
    }

    /// `UnstampTrapPatch` (0x0074E640): a state with no patch (0x0074E64D, 0x0074E65C, 0x0074E662) changes nothing, a count
    /// another trap made under it included.
    #[test]
    fn unstamp_trap_patch_0x0074e640_with_no_patch_changes_nothing() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        g.count_trap(OTHER_TRAP, Some(&one_cell_patch()), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.spring_trap(None, TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
    }

    /// `UnstampTrapPatch` (0x0074E640) over `RemovePlaceableCounter` (0x00A49110): the count goes no lower than 0 and the
    /// cell's kind, bits 0-3, is left as it is.
    #[test]
    fn unstamp_trap_patch_0x0074e640_floors_the_count_and_keeps_the_kind() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let (r, c) = TRAP_CELL;
        let patch = one_cell_patch();
        g.set_kind(r, c, 6);
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (0, 6));
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (0, 6), "no lower than 0");
    }

    /// `StampPlaceablePatch` (0x00A46E60) mode 1, as 0x0074E640 calls it: each patch cell's point is turned from +y to the
    /// facing and moved to the place, and the grid cell RowOfPoint/ColumnOfPoint read there (0x00A49410, 0x00A49440) loses
    /// one. A 2 by 1 patch faced +x runs along -y from the place, not along +x.
    #[test]
    fn unstamp_trap_patch_0x0074e640_takes_off_the_cells_under_the_turned_patch() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        // The patch's cell points (0.25, 0.25) and (0.75, 0.25) turned to +x are (0.25, -0.25) and (0.25, -0.75).
        let turned = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.75)),
        ];
        let unturned = g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25));
        assert!(!turned.contains(&unturned));
        for (r, c) in turned.into_iter().chain([unturned]) {
            g.add_counter(r, c);
        }
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::X);
        for (r, c) in turned {
            assert_eq!(g.placeable_counter(r, c), 0, "({r}, {c})");
        }
        assert_eq!(
            g.placeable_counter(unturned.0, unturned.1),
            1,
            "the unturned cell keeps its count"
        );
    }

    /// `StampPlaceablePatch` (0x00A46E60) mode 1 takes one off for each patch cell: two patch cells over one grid cell take
    /// two off it, as the count put two on.
    #[test]
    fn unstamp_trap_patch_0x0074e640_patch_cells_sharing_a_grid_cell_each_take_one() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        // Two quarter-metre patch cells, their points (0.125, 0.125) and (0.375, 0.125), both in one half-metre grid cell.
        let fine = WalkPatch {
            columns: 2,
            rows: 1,
            cell: 0.25,
            base: Vec2::ZERO,
            padding: 0.125,
            cells: vec![1, 1],
        };
        let cell = g.point_cell(TRAP_AT + Vec2::new(0.125, 0.125));
        assert_eq!(g.point_cell(TRAP_AT + Vec2::new(0.375, 0.125)), cell);
        g.count_trap(TRAP, Some(&fine), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 2, "one a patch cell");
        g.add_counter(cell.0, cell.1);
        g.spring_trap(Some(&fine), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 1, "two off, the third count left");
    }

    /// `StampTrapPatch` (0x0074E5E0) calls `StampPlaceablePatch` (0x00A46E60) with mode 0 (PUSH 0 at 0x0074E604):
    /// `AddPlaceableCounter` (0x00A490B0) adds one to every grid cell under the patch's rectangle. What the patch holds
    /// there (a 0 byte or no byte at all) and the level cell's kind (a wall, off the grid) don't matter, and the kind is
    /// left unchanged.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_counts_every_cell_and_keeps_the_kind() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        // A 2 by 2 patch holding one byte, a 0: the other three cells have none.
        let patch = WalkPatch {
            columns: 2,
            rows: 2,
            cells: vec![0],
            ..one_cell_patch()
        };
        let cells = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.75)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.75)),
        ];
        let kinds = [0u8, 6, 8, OFF_GRID];
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            g.set_kind(r, c, kind);
        }
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (1, kind), "({r}, {c})");
        }
    }

    /// `StampTrapPatch` (0x0074E5E0) hands `StampPlaceablePatch` the placeable's position (+0x120) and orientation (+0x130).
    /// Each patch cell's point is turned from +y to the facing and moved to the position, so a 2 by 1 patch faced +x
    /// counts along -y from the position, not along +x.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_counts_the_cells_under_the_turned_patch() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        // The patch's cell points (0.25, 0.25) and (0.75, 0.25) turned to +x are (0.25, -0.25) and (0.25, -0.75).
        let turned = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, -0.75)),
        ];
        let unturned = g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25));
        assert!(!turned.contains(&unturned));
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::X);
        for (r, c) in turned {
            assert_eq!(g.placeable_counter(r, c), 1, "({r}, {c})");
        }
        assert_eq!(
            g.placeable_counter(unturned.0, unturned.1),
            0,
            "the unturned cell is not counted"
        );
        // The same patch elsewhere on the grid is counted where it now stands.
        let elsewhere = Vec2::new(3.5, 3.5);
        let away = g.point_cell(elsewhere + Vec2::new(0.25, -0.25));
        assert!(!turned.contains(&away));
        g.count_trap(OTHER_TRAP, Some(&patch), elsewhere, Vec2::X);
        assert_eq!(g.placeable_counter(away.0, away.1), 1);
    }

    /// `StampPlaceablePatch` (0x00A46E60) in mode 0 adds one for each patch cell. When several patch cells fall in one
    /// grid cell, each adds one, and `AddPlaceableCounter` (0x00A490B0) stops the count at 3.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_patch_cells_sharing_a_grid_cell_each_count_to_three() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        // Two quarter-metre patch cells, their points (0.125, 0.125) and (0.375, 0.125), both in one half-metre grid cell.
        let pair = WalkPatch {
            columns: 2,
            rows: 1,
            cell: 0.25,
            base: Vec2::ZERO,
            padding: 0.125,
            cells: vec![1, 1],
        };
        let cell = g.point_cell(TRAP_AT + Vec2::new(0.125, 0.125));
        assert_eq!(g.point_cell(TRAP_AT + Vec2::new(0.375, 0.125)), cell);
        g.count_trap(TRAP, Some(&pair), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 2);
        // Four patch cells in the one grid cell: 3, not 4.
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let four = WalkPatch {
            rows: 2,
            cells: vec![1; 4],
            ..pair
        };
        assert_eq!(g.point_cell(TRAP_AT + Vec2::new(0.375, 0.375)), cell);
        g.count_trap(TRAP, Some(&four), TRAP_AT, Vec2::Y);
        assert_eq!(g.placeable_counter(cell.0, cell.1), 3);
    }

    /// `StampTrapPatch` (0x0074E5E0) with no patch for the state (the bounds test at 0x0074E5ED, the null tests at
    /// 0x0074E5FC and 0x0074E602) does not call `StampPlaceablePatch`, so the grid is left untouched.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_with_no_patch_changes_nothing() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        g.count_trap(OTHER_TRAP, Some(&one_cell_patch()), TRAP_AT, Vec2::Y);
        let before = g.clone();
        g.count_trap(PATCHLESS_TRAP, None, TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&before));
    }

    /// `StampPlaceablePatch` (0x00A46E60) in mode 1 (`RemovePlaceableCounter` 0x00A49110 at 0x00A46F7D) takes one off
    /// every grid cell under the patch's rectangle (columns +0x20 by rows +0x24). A patch with no bytes and level cells
    /// of any kind are handled alike, and each kind is left unchanged.
    #[test]
    fn stamp_placeable_patch_0x00a46e60_mode_1_takes_one_off_every_cell() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            rows: 2,
            cells: Vec::new(),
            ..one_cell_patch()
        };
        let cells = [
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.25)),
            g.point_cell(TRAP_AT + Vec2::new(0.25, 0.75)),
            g.point_cell(TRAP_AT + Vec2::new(0.75, 0.75)),
        ];
        let kinds = [0u8, 6, 8, OFF_GRID];
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            g.set_kind(r, c, kind);
            g.add_counter(r, c);
            g.add_counter(r, c);
        }
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        for ((r, c), kind) in cells.into_iter().zip(kinds) {
            assert_eq!((g.placeable_counter(r, c), g.kind(r, c)), (1, kind), "({r}, {c})");
        }
    }

    /// `StampPlaceablePatch` (0x00A46E60) leaves a grid with no rows or no columns alone (0x00A46E96, 0x00A46EA0) in either
    /// mode.
    #[test]
    fn stamp_placeable_patch_0x00a46e60_leaves_a_grid_with_no_cells_alone() {
        let mut g = make(Vec::new(), 0);
        let patch = one_cell_patch();
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.spring_trap(Some(&patch), TRAP_AT, Vec2::Y);
        assert!(g.same_bytes(&make(Vec::new(), 0)));
    }

    /// `StampPlaceablePatch` (0x00A46E60): a patch cell whose point lands past the grid's last row or column changes no
    /// cell, while the patch's other cells are counted.
    #[test]
    fn stamp_placeable_patch_0x00a46e60_counts_nothing_past_the_grid() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = WalkPatch {
            columns: 2,
            ..one_cell_patch()
        };
        // At (4.5, 4.5) the patch's points are (4.75, 4.75), in the last cell, and (5.25, 4.75), past the last column.
        let at = Vec2::new(4.5, 4.5);
        let inside = g.point_cell(at + Vec2::new(0.25, 0.25));
        let past = g.point_cell(at + Vec2::new(0.75, 0.25));
        assert!(past.1 >= TRAP_GRID_COLUMNS);
        g.count_trap(TRAP, Some(&patch), at, Vec2::Y);
        assert_eq!(g.placeable_counter(inside.0, inside.1), 1);
        let counted = (0..TRAP_GRID_COLUMNS)
            .flat_map(|r| (0..TRAP_GRID_COLUMNS).map(move |c| (r, c)))
            .filter(|&(r, c)| g.placeable_counter(r, c) > 0)
            .count();
        assert_eq!(counted, 1);
    }
}
