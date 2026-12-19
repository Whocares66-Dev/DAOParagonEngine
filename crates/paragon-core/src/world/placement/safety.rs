//! Collision queries and the creature data needed by safe-location searches.

use super::{ControllerState, MOVER_MARGIN, Placed};
use crate::ai::movement::path_search::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::math::{TOLERANCE, Vec2, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::area_index::find_index_by_x;
use crate::world::creature::room_visibility;
use crate::world::game::Data;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::Objects;

/// How far past the segment's x IsSegmentClearOfCreatures looks for creatures (the double 6.0, `margin` in daodecomp `CCAreaPathing.cpp:180`).
const X_WINDOW: f32 = 6.0;

/// How far 0x0067CFA0 lifts both ends of IsLocationSafe's ray (0xB0DAA0, 0.500001).
pub const RAY_LIFT: f32 = 0.500_001;

/// One creature `IsSegmentClearOfCreatures` (0x0073D780) tests a segment against: its id, its xy and its radius (its
/// movement parameters' +4, max(0.6 PerSpace, 0.1)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disc {
    pub id: u32,
    pub centre: Vec2,
    pub radius: f32,
}

/// `CCArea::IsSegmentClearOfCreatures` (0x0073D780): whether the xy segment `from` to `to`, walked by a mover of
/// `mover_radius` + [`MOVER_MARGIN`], meets no creature of `discs` that blocks. A segment of no length, each end within
/// [`TOLERANCE`] of the other in x and in y (the double at 0x00AE09B0, the bound included, 0x0073D7A7-0x0073D7E5), is
/// clear. Only the creatures between two indexes of the x-ordered list are tested: from the first whose x is not below
/// the segment's least x less [`X_WINDOW`] (0 where none is) to the first whose x is not below its greatest x plus it
/// (the last where none is), both found by `FindObjectIndexByX` (0x0067CD00, [`find_index_by_x`]). A creature is met
/// where the segment comes within its radius plus the mover's ([`segment_meets_disc`]). The list is the caller's
/// candidates after the exe's filters (the mover, the dead, those not shown or not active: [`safe_probe`]), in the
/// area's x order; the exe searches its whole x list (+0x690), whose other objects can move the two indexes: not
/// ported, the window's ends are found over the candidates alone.
///
/// The exe also passes over the creature whose id the mover's path holds at +0x94 (0x0073DA4B), the walk target the
/// move update wrote before its last RequestPath (0x007A92BB-0x007A92DA) and `MovementPath::Reset` zeroes (0x00A628CB):
/// [`safe_probe`] leaves that creature out of the candidates ([`crate::world::World::path_target`]). The only caller,
/// IsLocationSafe (0x0073DE70), passes `(…, path, 0, 0, 0, 0)` (0x0073DF19-0x0073DF21): no start-radii limit and no
/// walk-target test for `CreatureContactTest` (0x0073D570), no push-aside filter (0x0073DA90) and no blocker out
/// (0x0073DDA2), so none of them is ported.
pub fn segment_clear_of_creatures(from: Vec2, to: Vec2, mover_radius: f32, discs: &[Disc]) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() <= TOLERANCE;
    if near(from.x, to.x) && near(from.y, to.y) {
        return true;
    }
    let mover = mover_radius + MOVER_MARGIN;
    let x_of = |d: Disc| Some(d.centre.x);
    let high = find_index_by_x(discs, from.x.max(to.x) + X_WINDOW, x_of).map_or(discs.len(), |i| i + 1);
    let low = find_index_by_x(discs, from.x.min(to.x) - X_WINDOW, x_of).unwrap_or(0);
    !discs
        .get(low..high)
        .unwrap_or_default()
        .iter()
        .any(|d| segment_meets_disc(from, to, d.centre, d.radius + mover))
}

/// The geometry of `CCArea::IsSegmentClearOfCreatures` (0x0073D780) for one creature: whether the segment `from` to
/// `to` comes within `reach` of `centre`.
///
/// - A centre farther from `from` than `reach` plus the segment's length is not met (0x0073DB17-0x0073DB37).
/// - A vertical segment (the ends' x equal, 0x0073DB3D): level with its lower end or below it the distance to that end,
///   level with its upper end or above it the distance to that end, and between them the x within `reach` of the
///   segment's (0x0073DC46-0x0073DC6E); each bound included.
///
/// The first test is implied by the others (a point within `reach` of the segment is within `reach` plus its length of
/// its start); it is kept in the exe's order.
/// - Any other: the line's distance from the centre, strictly under `reach` (0x0073DCF4), and the chord the circle cuts
///   from the line overlapping the segment's x range (0x0073DD57-0x0073DDCD). A line only touching the circle is not
///   met.
fn segment_meets_disc(from: Vec2, to: Vec2, centre: Vec2, reach: f32) -> bool {
    let length = from.distance(to);
    if from.distance(centre) > reach + length {
        return false;
    }
    let (x_min, x_max) = if from.x <= to.x { (from.x, to.x) } else { (to.x, from.x) };
    let (y_min, y_max) = if from.y <= to.y { (from.y, to.y) } else { (to.y, from.y) };
    let run = to.x - from.x;
    if run == 0.0 {
        if centre.y <= y_min {
            return Vec2::new(x_min, y_min).distance(centre) <= reach;
        }
        if centre.y >= y_max {
            return Vec2::new(x_max, y_max).distance(centre) <= reach;
        }
        return x_min - reach <= centre.x && centre.x <= reach + x_max;
    }
    let slope = (to.y - from.y) / run;
    let intercept = from.y - slope * from.x;
    // The cosine of the line's angle with x: 1 / sqrt(1 + slope^2) (0x0073D90D-0x0073D92A).
    let cos = (1.0 / (1.0 + slope * slope)).sqrt();
    let line_y = intercept + slope * centre.x;
    let off = cos * (centre.y - line_y).abs();
    if off >= reach {
        return false;
    }
    let side = if centre.y < line_y { -1.0 } else { 1.0 };
    // The foot of the perpendicular in x, and the chord's half extent in x.
    let foot = cos * side * off * slope + centre.x;
    let half = (reach * reach - off * off).sqrt() * cos;
    let (low, high) = (foot - half, half + foot);
    (x_min <= low || x_min <= high) && (low <= x_max || high <= x_max)
}

pub use paragon_pathfinding::placement::SafeSearch;

/// What a candidate spot's ray needs (see [`safe_probe`]).
#[derive(Clone, Debug, Default)]
pub struct SafeProbe {
    /// s: the ray runs from (-s, -s, 0) to (+s, +s, 2 s) about the spot.
    pub half: f32,
    pub others: Vec<Placed>,
    /// The mover's own controller where it stands: the one hit the ray's test lets pass when it is the closest (a hit
    /// with the controller flag 0x10 and the mover's id, `IsSegmentClearExceptMover` 0x0067D0C9..0x0067D0D7). None for
    /// a caller with no mover.
    pub mover: Option<Placed>,
    /// creatureCheck's discs (0x0073D780): other creatures' xy and radius, empty when the check is off.
    pub discs: Vec<Disc>,
}

impl paragon_pathfinding::placement::Probe for SafeProbe {
    fn half(&self) -> f32 {
        self.half
    }
    fn empty(half: f32) -> Self {
        Self {
            half,
            ..Self::default()
        }
    }
    fn grid_ray_clear(&self, at: Vec3) -> bool {
        self.ray_clear(at, |_, _| None)
    }
}

impl SafeProbe {
    /// 0x0073D780 for the spot: the segment (x - s, y - s) to (x + s, y + s) in xy against each disc
    /// ([`segment_clear_of_creatures`], the mover's radius s); true when none blocks.
    pub fn creatures_clear(&self, at: Vec2) -> bool {
        let s = self.half;
        segment_clear_of_creatures(
            Vec2::new(at.x - s, at.y - s),
            Vec2::new(at.x + s, at.y + s),
            s,
            &self.discs,
        )
    }

    /// IsLocationSafe's ray and creature check at a candidate (`CCArea::IsLocationSafe` 0x0073DE70 from 0x0073DEA1):
    /// `IsSegmentClearExceptMover` (0x0067CFA0) between the footprint's low corner (x - s, y - s, z) and its high one
    /// (x + s, y + s, z + 2 s), both lifted by [`RAY_LIFT`] and cast from the second to the first (the ray's origin
    /// `to`, its end `from`), so the ray runs down. The closest hit alone decides: it passes when nothing is hit, or the
    /// closest is the mover's own controller (flag 0x10 and the mover's id, 0x0067D0C9 and 0x0067D0D7). `level` is the
    /// host's closest hit of the level's and the placeables' shapes along that ray, as a distance from its origin; the
    /// creatures' controllers are cast here as capsules ([`Placed::ray_entry`]; INFERRED: a creature shape's flags byte
    /// is 0x10 and its id is the creature's). Then creatureCheck's discs ([`Self::creatures_clear`], 0x0073DF0F).
    pub fn ray_clear(&self, at: Vec3, level: impl FnOnce(Vec3, Vec3) -> Option<f32>) -> bool {
        let s = self.half;
        let low = Vec3::new(at.x - s, at.y - s, at.z);
        let high = Vec3::new(at.x + s, at.y + s, at.z + 2.0 * s);
        segment_clear_except_mover(low, high, Some(self), level) && self.creatures_clear(at.xy())
    }
}

/// `CCArea::IsSegmentClearExceptMover` (0x0067CFA0) lifts both points and casts from the second back to the first.
/// The host supplies the closest level or placeable hit. With the creature-exclusion flag, `probe` is absent.
/// Otherwise only the mover's own controller can mask a hit (0x0067D0C9).
pub fn segment_clear_except_mover(
    from: Vec3,
    to: Vec3,
    probe: Option<&SafeProbe>,
    level: impl FnOnce(Vec3, Vec3) -> Option<f32>,
) -> bool {
    let lift = |p: Vec3| Vec3::new(p.x, p.y, p.z + RAY_LIFT);
    let (origin, end) = (lift(to), lift(from));
    let direction = end - origin;
    let reach = direction.length();
    // RaycastClosestSegment (0x0082DEB0) compares length, unlike RaycastAllSegment's squared-length check.
    if reach <= TOLERANCE {
        return true;
    }
    let hit = level(origin, end);
    let Some(probe) = probe else { return hit.is_none() };
    let entry = |c: &Placed| c.ray_entry(origin, direction, reach);
    let mover = probe.mover.as_ref().and_then(entry);
    let blocks = |distance: f32| !matches!(mover, Some(own) if own <= distance);
    !hit.is_some_and(blocks) && !probe.others.iter().filter_map(entry).any(blocks)
}

/// What IsLocationSafe's ray needs for a place and not a mover (0x0073DE70): `half` is s, the mover's movement
/// parameters' +4, and `except` the mover whose own controller passes, none for a caller with no mover
/// (`ISLOCATIONSAFE` 0x0065AF40 builds a path whose radius is the literal 0.5). The living creatures' controllers in
/// `area` are the ray's hit test's besides the level's shapes. No discs: creatureCheck is for [`safe_probe`].
pub fn safe_probe_at(world: &World, tables: &dyn Data, area: u32, half: f32, except: Option<u32>) -> SafeProbe {
    // The ray tests every blocker against the same mover hit, so controller order is immaterial.
    let others = if area == OBJECT_INVALID {
        controllers_from(world, tables, creatures_in_area(world, area), except).collect()
    } else {
        controllers_from(world, tables, mobile_creatures(world, area), except).collect()
    };
    SafeProbe {
        half,
        others,
        ..SafeProbe::default()
    }
}

/// The creatures in `area`, in ascending ID order.
fn creatures_in_area(world: &World, area: u32) -> Vec<u32> {
    if area == OBJECT_INVALID {
        // `OBJECT_INVALID` has no `AreaObjects` entry, so fall back to `Objects` (already in ID order) for unplaced
        // creatures.
        let ecs = world.ecs();
        return ecs
            .resource::<Objects>()
            .iter()
            .filter_map(|(id, entity)| {
                let object = ecs.get::<Object>(entity)?;
                let place = ecs.get::<Place>(entity)?;
                (object.kind == ObjectType::Creature && place.area == area).then_some(id)
            })
            .collect();
    }
    let mut ids: Vec<u32> = mobile_creatures(world, area).collect();
    ids.sort_unstable();
    ids
}

fn mobile_creatures(world: &World, area: u32) -> impl Iterator<Item = u32> {
    world.mobile_objects(area).iter().copied().filter(move |&id| {
        world.get(id).is_some_and(|o| o.kind == ObjectType::Creature) && world.place(id).is_some_and(|p| p.area == area)
    })
}

fn controllers_from(
    world: &World,
    tables: &dyn Data,
    creatures: impl IntoIterator<Item = u32>,
    except: Option<u32>,
) -> impl Iterator<Item = Placed> {
    creatures
        .into_iter()
        .filter(move |&id| Some(id) != except)
        .filter_map(move |id| placed_controller(world, tables, id))
}

fn placed_controller(world: &World, tables: &dyn Data, object: u32) -> Option<Placed> {
    let state = ControllerState::from_world(world, object);
    let place = state.place?;
    state.has_controller(tables).then(|| Placed {
        controller: state.controller(tables),
        feet: place.position,
    })
}

/// A creature's movement parameters' radius (+4, the stamp's radius 0x00A62730; what 0x0073F230 reads at
/// `[[c+0xA40]+0x10]+4`): max(0.6 PerSpace, 0.1), PerSpace its appearance's, as [`Mover::stamp_radius`] takes it.
///
/// [`Mover::stamp_radius`]: crate::ai::movement::path_search::Mover::stamp_radius
pub(crate) fn movement_radius(world: &World, tables: &dyn Data, object: u32) -> f32 {
    Mover {
        size: crate::game::combat::attack::reach::per_space(world, tables, object),
        ..Mover::default()
    }
    .stamp_radius()
}

/// What IsLocationSafe's ray needs of the world for a mover (0x0073DE70, DAOLib dev/PATHFINDING.md): s = max(0.6
/// PerSpace, 0.1) (the movement parameters' +4, :249/:306), and the other living creatures' controllers in its area,
/// which the ray's hit test counts besides the level's shapes (the mover's own passes).
///
/// With `creature_check` (the script SetPosition's GetSafeLocation passes creatureCheck 1, PATHFINDING.md :808) the
/// spot is also tested against the creatures' discs (0x0073D780, [`SafeProbe::discs`]); the snap, jumps and
/// GETSAFELOCATION pass 0.
pub fn safe_probe(world: &World, tables: &dyn Data, object: u32, creature_check: bool) -> SafeProbe {
    let area = world.place(object).map_or(OBJECT_INVALID, |o| o.area);
    safe_probe_in(world, tables, object, area, creature_check)
}

/// The scene and creature list belong to the area doing the search (0x0067CFA0,
/// 0x0073D780). During PlaceParty the mover has yet to enter that area.
pub(crate) fn safe_probe_in(
    world: &World,
    tables: &dyn Data,
    object: u32,
    area: u32,
    creature_check: bool,
) -> SafeProbe {
    let half = movement_radius(world, tables, object);
    let mover = world
        .place(object)
        .filter(|p| p.area == area)
        .and_then(|_| placed_controller(world, tables, object));
    if !creature_check {
        return SafeProbe {
            mover,
            ..safe_probe_at(world, tables, area, half, Some(object))
        };
    }
    let area_creatures = creatures_in_area(world, area);
    let others = controllers_from(world, tables, area_creatures.iter().copied(), Some(object)).collect();
    // 0x0073D780: creatures not dead, not shown or stealthed against the party, nor inactive, each a disc of its own
    // movement parameters' +4 (max(0.6 PerSpace, 0.1)) at its xy (the filters: vtable +0x1D0 IsDead, +0x138
    // GetEffectsEmit = shown in its room and (party side or not stealthed), and the +0x70 member's +0x6C IsActive;
    // DAOLib's PATHFINDING.md and the items-world second reading). The room test is the creature's flag
    // ([`crate::world::creature::room_visibility::shown_in_room`]).
    let target = world.path_target(object);
    // In the area's x order (+0x690); an unplaced creature's, which has no such list, sorted by x.
    let mut by_x = world.objects_by_x(area);
    if area == OBJECT_INVALID {
        by_x.clone_from(&area_creatures);
        let x = |id: u32| world.place(id).map_or(0.0, |p| p.position.x);
        by_x.sort_by(|&a, &b| x(a).total_cmp(&x(b)));
    }
    let discs = by_x
        .into_iter()
        .filter(|id| area_creatures.binary_search(id).is_ok())
        .filter_map(|id| {
            let place = world.place(id)?;
            // The mover's path's walk target is no disc (`id != target`, 0x0073DA4B).
            (id != object
                && target != Some(id)
                && world
                    .activity(id)
                    .is_some_and(crate::world::state::activity::Activity::is_active)
                && !world.creature_dead(id)
                && room_visibility::shown_in_room(world, id))
            .then(|| Disc {
                id,
                centre: Vec2::new(place.position.x, place.position.y),
                radius: movement_radius(world, tables, id),
            })
        })
        .collect();
    SafeProbe {
        half,
        others,
        mover,
        discs,
    }
}

/// Whether the creature's capsule at `feet` overlaps a shape of the level or another creature's controller (its own is
/// excluded by id): `CCCreature::ControllerOverlaps` (0x006B1600). False for a creature with no controller (+0x770, the
/// JZ at 0x006B1636) or no area (slot 0xA0 `GetArea` 0x00695CD0, [`crate::world::World::area`]; the JZ at 0x006B1648).
/// The exe's null `position` (the controller's own place) has no caller: SnapToGround always passes its ground point.
pub fn placement_overlaps(world: &World, tables: &dyn Data, object: u32, feet: Vec3) -> bool {
    let state = ControllerState::from_world(world, object);
    if !state.has_controller(tables) {
        return false;
    }
    let Some(area) = world.area(object) else {
        return false;
    };
    let mover = Placed {
        controller: state.controller(tables),
        feet,
    };
    // Overlap is a yes/no query. Stop at the level geometry or the first blocking controller.
    let others = controllers_from(world, tables, mobile_creatures(world, area), Some(object));
    capsule_overlaps(&WorldScene(world, tables), mover, others)
}

/// Physics scene queries needed by [`super::snap_ground`] and [`capsule_overlaps`].
pub trait PlacementScene {
    fn ground_height(&self, _at: Vec3) -> Option<f32> {
        None
    }
    fn capsule_overlaps(&self, _feet: Vec3, _radius: f32, _height: f32, _above: f32) -> Option<bool> {
        None
    }
    fn controllers_overlap(&self, _a: Placed, _b: Placed) -> Option<bool> {
        None
    }
    fn nearest_free(
        &self,
        _grid: Option<&WalkGrid>,
        _at: Vec3,
        _dir: Vec2,
        _reach: f32,
        _probe: &SafeProbe,
    ) -> Option<SafeSearch> {
        None
    }
    fn get_safe_location(
        &self,
        _grid: Option<&WalkGrid>,
        _at: Vec3,
        _ask: SafeLocationAsk,
        _probe: &SafeProbe,
    ) -> Option<SafeSearch> {
        None
    }
}

/// Adapts `(world, tables)` as a [`PlacementScene`] for rules-side snapping and overlap checks.
pub struct WorldScene<'a>(pub &'a World, pub &'a dyn Data);

impl PlacementScene for WorldScene<'_> {
    fn ground_height(&self, at: Vec3) -> Option<f32> {
        self.1.ground_height(self.0, at)
    }
    fn capsule_overlaps(&self, feet: Vec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        self.1.capsule_overlaps(self.0, feet, radius, height, above)
    }
    fn controllers_overlap(&self, a: Placed, b: Placed) -> Option<bool> {
        self.1.controllers_overlap(a, b)
    }
    fn nearest_free(
        &self,
        grid: Option<&WalkGrid>,
        at: Vec3,
        dir: Vec2,
        reach: f32,
        probe: &SafeProbe,
    ) -> Option<SafeSearch> {
        self.1.nearest_free(self.0, grid, at, dir, reach, probe)
    }
    fn get_safe_location(
        &self,
        grid: Option<&WalkGrid>,
        at: Vec3,
        ask: SafeLocationAsk,
        probe: &SafeProbe,
    ) -> Option<SafeSearch> {
        self.1.get_safe_location(self.0, grid, at, ask, probe)
    }
}

/// Test a placed capsule against the level and the supplied other controllers.
pub fn capsule_overlaps(scene: &dyn PlacementScene, mover: Placed, others: impl IntoIterator<Item = Placed>) -> bool {
    let Placed { controller, feet } = mover;
    if scene
        .capsule_overlaps(feet, controller.radius, controller.height, controller.above)
        .unwrap_or(false)
    {
        return true;
    }
    others.into_iter().any(|other| {
        scene
            .controllers_overlap(mover, other)
            .unwrap_or_else(|| controller.overlaps(feet, &other.controller, other.feet))
    })
}
