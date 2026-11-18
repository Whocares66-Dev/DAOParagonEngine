//! The snap SetPosition ends in (`CCCreature::SetPosition` 0x006B5EF0 calls 0x006B1790 unless the game mode is 9, loading;
//! DAOLib dev/PATHFINDING.md and dev/COLLISION.md section 5, #233, 64955be, issue #144): the creature's body is put at the ground's
//! z, and where its capsule would overlap a shape there, at the nearest safe place instead.
//!
//! - **The overlap test** (0x006B1600 over `PhysicsScene::OverlapCapsule` 0x0082EC20, mask 0x02011134) \[C\]: a vertical
//!   capsule from (x, y, c - h/2) to (x, y, c + h/2), c the feet's z plus the creature's +0x784, its radius the
//!   controller's (+0x64) and h its height (+0x6C); true when any shape the mask meets overlaps it. The mask has the
//!   creatures' controllers' bit (0x10); the mover's own is excluded by id (below). False with no controller or no area.
//! - **The search** \[C\]: on an overlap, GetSafeLocation (0x0073E370, 10 m, snapped to the ground; at 0x006B18E0), for a
//!   moving creature NearestFree (0x0073E7F0; at 0x006B18A9). With no overlap only the ground z is taken.
//! - **The capsule's size** (0x006B1ED0, PATHFINDING.md:523-528) \[C\]: h = min(the creature's
//!   height, 1.7) (slot 0x1B0 through 0x0069EE10: apr_base Height), r = apr_base PerSpace; a member of the active party
//!   (the "big kind" 0x006A2CE0 is IsFollower 0x00631830 == 1 on the party's +0x234 map) has the floors h >= 1.426 and
//!   r >= 0.35 (0x00B0F280, 0x00B0F284). With s = 0.6 r: cr = max(s, 0.1) (+0x77C, 0x006B2024..0x006B207A), ch =
//!   max(h - 2 s - 0.2, cr + 0.1) (+0x780), the centre above the feet s + ch/2 + 0.1 (+0x784, 0x006B20B7). The controller's
//!   radius is cr and its height ch.
//! - **The mover is excluded by id** \[C\] (PATHFINDING.md:361, COLLISION.md section 5 :247, :263, :291): 0x006B1600 pushes the creature's own id (0x006F1340, 0x006B16AF..0x006B16C8)
//!   into the exclusion list given to OverlapCapsule, whose report (0x00827690, callback 0x008276B0) skips any shape whose
//!   GetActorObjectId (0x0081C970) is in it. The mover's own controller never counts, wherever it still stands; only other
//!   creatures' controllers (0x10), static shapes and placeables do. A short move onto free ground runs no search.
//!
//! - **IsLocationSafe** \[C\] (PATHFINDING.md :61, 266466d): the grid's IsFree and one diagonal ray from pos + (-s, -s, 0) to
//!   pos + (s, s, 2 s) (:409, mask 0x02011134, s = max(0.6 PerSpace, 0.1)); with creatureCheck also 0x0073D780, a 2-D segment
//!   against creatures' discs (:415). The snap passes creatureCheck 0 (:423); the script SetPosition's 5 m search (safe
//!   flag, 0x006554B0, :808) passes 1, so `safe_probe(object, true)` there. Their `mc` is creature+0xA40, not +0xA30.
//! - **The search's kind** \[C\] (PATHFINDING.md:953): NearestFree for a creature whose movement controller is "moving" (0x00A630E0: not bound by
//!   a scene or conversation, and its movement state +0xF0 not 0, walking, running, stopping, turning in place, or its drawn
//!   figure's movement tree not yet faded), else GetSafeLocation. `World::moving` is kept by walk.rs; `World::movement_off`
//!   is the bind.
//!
//! NearestFree's direction is minus the creature's normalised movement direction (0x006B1850, `Functions::toward`).
//! INFERRED here: the level's statics are asked through the host ([`crate::world::game::Data::capsule_overlaps`]); the other
//! creatures' controllers are tested as capsules of the same size at their positions (dead ones not: a corpse's
//! controller is taken as gone).

use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

/// The most the creature's height is taken as (0x0069EE10's cap, the double at 0x00B0F310 and the float at 0x00B0F30C).
const HEIGHT_CAP: f32 = 1.7;

/// `CCCreature::GetControllerHeight` (0x0069EE10): the creature's `GetHeight(0)` (slot 0x1B0) where it is below 1.7, else
/// 1.7. A NaN height is unordered and takes 1.7 (`TEST AH, 0x5` / `JP` at 0x0069EE28), as `f32::min` does.
pub fn get_controller_height(height: f32) -> f32 {
    height.min(HEIGHT_CAP)
}
/// The least controller radius (`CreatePhysicsController` 0x006B1ED0: the double 0.1 at 0x00AE7D70 it compares with, the
/// float at 0x00B0F290 it stores).
pub const LEAST_RADIUS: f32 = 0.1;
/// The floors of an active party member's height and personal space (0x00B0F280, 0x00B0F284).
const PARTY_HEIGHT: f32 = 1.426;
const PARTY_SPACE: f32 = 0.35;
/// How far the snap's GetSafeLocation goes for a standing creature (0x00B0F298, 10.0).
pub const SNAP_REACH: f32 = 10.0;
/// How far the snap's NearestFree goes for a moving creature (`SnapToGround` 0x006B1790 pushes 0x3F800000 at 0x006B1896).
pub const NEAREST_FREE_REACH: f32 = 1.0;

/// How far 0x0067CFA0 lifts both ends of IsLocationSafe's ray (0xB0DAA0, 0.500001).
pub const RAY_LIFT: f32 = 0.500_001;

/// A creature's controller capsule: its radius, the cylinder's height and the centre's height over the feet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controller {
    pub radius: f32,
    pub height: f32,
    pub above: f32,
}

impl Controller {
    /// `CreatePhysicsController` (0x006B1ED0) from the creature's height and personal space: s = 0.6 PerSpace
    /// (0x006B2028); the radius s, at least [`LEAST_RADIUS`] (+0x77C, 0x006B2059..0x006B207A); the cylinder h - 2 s - 0.2, at
    /// least the radius + 0.1 (+0x780, 0x006B2082..0x006B20B1); the centre s + cylinder / 2 + 0.1 over the feet (+0x784,
    /// 0x006B20B7..0x006B20CB). The cylinder and the centre take s unfloored. Each floor is the exe's compare: a NaN keeps
    /// the value compared (the JNZ at 0x006B2066, the JP at 0x006B2099). The exe's constants are doubles (0.6 at
    /// 0x00B0F500, 0.1 at 0x00AE7D70, 0.2 at 0x00AF7608, 0.5 at 0x00AE70F8) and each of s, the cylinder and the centre is
    /// rounded to a float where it is stored (0x006B202E, 0x006B20A1, 0x006B20C3), so the sums are made in f64 here.
    pub fn new(height: f32, personal_space: f32) -> Self {
        let h = get_controller_height(height);
        let s = (f64::from(personal_space) * 0.6) as f32;
        let radius = if s < LEAST_RADIUS { LEAST_RADIUS } else { s };
        let least = f64::from(radius) + 0.1;
        let cylinder = f64::from(h) - (f64::from(s) + f64::from(s)) - 0.2;
        let cylinder = (if cylinder < least { least } else { cylinder }) as f32;
        Controller {
            radius,
            height: cylinder,
            above: (f64::from(s) + f64::from(cylinder) * 0.5 + 0.1) as f32,
        }
    }

    /// Whether this controller at `feet` and another at theirs share a point: two vertical capsules, the distance between
    /// their segments within the radii's sum. Standalone reference for hosts without physics; Paragon supplies PhysX
    /// through `Data::controllers_overlap`.
    pub fn overlaps(&self, feet: Vec3, other: &Controller, other_feet: Vec3) -> bool {
        let span = |c: &Controller, f: Vec3| {
            let mid = f.z + c.above;
            (mid - c.height * 0.5, mid + c.height * 0.5)
        };
        let (a, b) = (span(self, feet), span(other, other_feet));
        let gap = (a.0 - b.1).max(b.0 - a.1).max(0.0);
        let flat = (feet.x - other_feet.x).hypot(feet.y - other_feet.y);
        flat.hypot(gap) <= self.radius + other.radius
    }
}

/// A creature's controller where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub controller: Controller,
    pub feet: Vec3,
}

impl Placed {
    /// Whether the segment `from` to `to` touches the capsule: the distance between it and the capsule's vertical segment
    /// within the radius.
    pub fn meets_segment(&self, from: Vec3, to: Vec3) -> bool {
        let mid = self.feet.z + self.controller.above;
        let half = self.controller.height * 0.5;
        let base = Vec3::new(self.feet.x, self.feet.y, mid - half);
        let top = Vec3::new(self.feet.x, self.feet.y, mid + half);
        segment_distance(from, to, base, top) <= self.controller.radius
    }
}

/// One creature `IsSegmentClearOfCreatures` (0x0073D780) tests a segment against: its id, its xy and its radius (its movement
/// parameters' +4, max(0.6 PerSpace, 0.1)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disc {
    pub id: u32,
    pub centre: Vec2,
    pub radius: f32,
}

/// What the contact test (`CCArea::CreatureContactTest` 0x0073D570) knows of the mover.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact {
    /// `limitToStartRadii`: a creature the segment's start already lies within the radii of is no block, the mover may
    /// move away from it.
    pub limit_to_start_radii: bool,
    /// `testWalkTarget` with the mover's walk target creature (mover+0x94): its xy and radius; a blocker whose centre is
    /// within the two radii of it is no block, being what the mover walks to.
    pub walk_target: Option<(Vec2, f32)>,
}

/// `CreatureContactTest` (0x0073D570) for a creature the segment met: whether it is no block, with `radius` the sum of the
/// mover's and the creature's plus 0.01 (`IsSegmentClearOfCreatures` 0x0073D780 passes the `radius` it computed at 0x0073D780's
/// decompile, the creature's movement radius + the mover's + 0.01, to the test at 0x0073DC34 and 0x0073DCA2, as it uses it for the circle).
fn contact_allows(contact: &Contact, start: Vec2, creature: &Disc, radius: f32) -> bool {
    if contact.limit_to_start_radii && (start.x - creature.centre.x).hypot(start.y - creature.centre.y) <= radius {
        return true;
    }
    if let Some((target, target_radius)) = contact.walk_target {
        let d = target.distance_squared(creature.centre);
        if d < (target_radius + creature.radius).powi(2) {
            return true;
        }
    }
    false
}

/// How near in x and in y a segment's ends are for `CCArea::IsSegmentClearOfCreatures` (0x0073D780) to take it as of no
/// length: the double 1e-6 at 0x00AE09B0, each end within it of the other, the bound included (0x0073D7A7-0x0073D7E5).
const NO_LENGTH: f64 = 1e-6;

/// What `CCArea::IsSegmentClearOfCreatures` (0x0073D780) adds to the mover's radius: the double 0.01 at 0x00AE7FF0
/// (0x0073D819), the sum stored as a float (0x0073D82A).
const MOVER_MARGIN: f64 = 0.01;

/// `CCArea::IsSegmentClearOfCreatures` (0x0073D780): whether the xy segment `from` to `to`, walked by a mover of
/// `mover_radius` + [`MOVER_MARGIN`], meets no creature of `discs` that blocks. A segment of no length is clear. A
/// creature is met where the segment comes within its radius plus the mover's ([`segment_meets_disc`]); the contact test
/// ([`Contact`]) lets a met creature through. Answers the first blocker's id, as the exe's out argument has it. The list is
/// the caller's candidates after the exe's filters (the mover, the dead, those not shown or not active:
/// [`Functions::safe_probe`]); the exe's x-sorted +-6 m window is only a cull.
///
/// Left: the exe also passes over the creature whose id the mover's path holds at +0x94 (0x0073DA4B), the walk target the
/// move update wrote before its last RequestPath (0x007A92BB-0x007A92DA) and `MovementPath::Reset` zeroes (0x00A628CB).
/// Paragon keeps no such field: [`crate::ai::move_update::request_path`] reads the target from the current command, which
/// for this test's callers (a jump, the script SetPosition, party follow) is not what the path last walked to. The push
/// aside filter (0x0073DA90) and the id written for a clear segment (0x0073DDA2) are off in the only caller,
/// IsLocationSafe (0x0073DE70), which pushes 0 for both (0x0073DF19-0x0073DF21).
pub fn segment_clear_of_creatures(
    from: Vec2,
    to: Vec2,
    mover_radius: f32,
    discs: &[Disc],
    contact: &Contact,
) -> Result<(), u32> {
    let near = |a: f32, b: f32| (f64::from(a) - f64::from(b)).abs() <= NO_LENGTH;
    if near(from.x, to.x) && near(from.y, to.y) {
        return Ok(());
    }
    let mover = (f64::from(mover_radius) + MOVER_MARGIN) as f32;
    for d in discs {
        let reach = d.radius + mover;
        if segment_meets_disc(from, to, d.centre, reach) && !contact_allows(contact, from, d, reach) {
            return Err(d.id);
        }
    }
    Ok(())
}

/// The geometry of `CCArea::IsSegmentClearOfCreatures` (0x0073D780) for one creature: whether the segment `from` to `to`
/// comes within `reach` of `centre`.
///
/// - A centre farther from `from` than `reach` plus the segment's length is not met (0x0073DB17-0x0073DB37).
/// - A vertical segment (the ends' x equal, 0x0073DB3D): level with its lower end or below it the distance to that end,
///   level with its upper end or above it the distance to that end, and between them the x within `reach` of the
///   segment's (0x0073DC46-0x0073DC6E); each bound included.
///
/// The first test is implied by the others (a point within `reach` of the segment is within `reach` plus its length of
/// its start); it is kept in the exe's order.
/// - Any other: the line's distance from the centre, strictly under `reach` (0x0073DCF4), and the chord the circle cuts
///   from the line overlapping the segment's x range (0x0073DD57-0x0073DDCD). A line only touching the circle is not met.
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

/// What `CCArea::GetSafeLocation` (0x0073E370) answered and wrote to its `out`, for the one caller that uses both (the script
/// command GETSAFELOCATION, 0x0065B0D0): the callers that only ask for a spot take [`SafeSearch::Found`] and nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SafeSearch {
    /// Answer 1, `out` written: the point itself if it is safe, else the first safe point of the rings about it.
    Found(Vec3),
    /// Answer 0, `out` written: the point on the ground, where the search ended before the rings (the point is blocked by
    /// the level's geometry under the reachable flag's sphere test, returned at 0x0073E496; or the grid has no cell size, returned at 0x0073E4D1).
    Stopped(Vec3),
    /// Answer 0, `out` left as the caller had it: the rings held no safe point.
    Nothing,
}

/// What a candidate spot's ray needs (see [`Functions::safe_probe`]).
#[derive(Clone, Debug, Default)]
pub struct SafeProbe {
    /// s: the ray runs from (-s, -s, 0) to (+s, +s, 2 s) about the spot.
    pub half: f32,
    pub others: Vec<Placed>,
    /// The mover's own controller where it stands: the one hit the ray's test lets pass when it is the closest (a hit with the
    /// controller flag 0x10 and the mover's id, `IsSegmentClearExceptMover` 0x0067D0C9..0x0067D0D7). None for a caller with
    /// no mover.
    pub mover: Option<Placed>,
    /// creatureCheck's discs (0x0073D780): other creatures' xy and radius, empty when the check is off.
    pub discs: Vec<Disc>,
    /// The contact test's view of the mover; IsLocationSafe passes neither flag (the call at 0x0073DF42 pushes 0 for limitToStartRadii, testPushAside, outBlockerId and testWalkTarget, 0x0073DF19-0x0073DF21).
    pub contact: Contact,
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
            &self.contact,
        )
        .is_ok()
    }
}

impl SafeProbe {
    /// Whether the ray's hit test meets none of the other creatures' controllers (`IsSegmentClearExceptMover` 0x0067CFA0 over
    /// 0x0073DE70's ray): from (x - s, y - s, z) to (x + s, y + s, z + 2 s) about `at`, both ends lifted by [`RAY_LIFT`].
    /// Standalone reference for hosts without physics, which test the level's shapes in the same ray.
    pub fn controllers_clear_of_ray(&self, at: Vec3) -> bool {
        let s = self.half;
        let from = Vec3::new(at.x - s, at.y - s, at.z + RAY_LIFT);
        let to = Vec3::new(at.x + s, at.y + s, at.z + 2.0 * s + RAY_LIFT);
        !self.others.iter().any(|c| c.meets_segment(from, to))
    }
}

/// The least distance between two segments (Ericson, Real-Time Collision Detection, 5.1.9).
fn segment_distance(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let eps = 1e-9;
    let (s, t);
    if a <= eps && e <= eps {
        (s, t) = (0.0, 0.0);
    } else if a <= eps {
        (s, t) = (0.0, (f / e).clamp(0.0, 1.0));
    } else {
        let c = d1.dot(r);
        if e <= eps {
            (s, t) = ((-c / a).clamp(0.0, 1.0), 0.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut sv = if denom > eps {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut tv = (b * sv + f) / e;
            if tv < 0.0 {
                tv = 0.0;
                sv = (-c / a).clamp(0.0, 1.0);
            } else if tv > 1.0 {
                tv = 1.0;
                sv = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t) = (sv, tv);
        }
    }
    let c1 = p1 + d1 * s;
    let c2 = p2 + d2 * t;
    (c1 - c2).dot(c1 - c2).sqrt()
}

impl Functions<'_> {
    /// A creature's controller by its height (`GetControllerHeight` 0x0069EE10 over `GetHeight(0)` 0x006A1A30: the
    /// appearance's Height, Height_F for a woman, a found 0 kept, 1.8 with no cell) and its appearance's PerSpace.
    pub fn controller_of(&self, object: u32) -> Controller {
        let appearance = self.game.world.get(object).map_or(0, |o| o.appearance);
        let height = get_controller_height(crate::world::objects::get_height(
            self.game.world,
            self.game.tables,
            object,
            true,
        ));
        let space = crate::game::combat::attack::reach::per_space_of(self.game.tables(), appearance);
        // The "big kind": a member of the active party has floors on both (0x006A2CE0 at 0x006B1FE5), each the exe's compare
        // (the JPs at 0x006B1FFD and 0x006B2018): a NaN is kept.
        if crate::game::party::membership::is_active_party_member(self.game.world, object) {
            let floor = |v: f32, least: f32| if v < least { least } else { v };
            return Controller::new(floor(height, PARTY_HEIGHT), floor(space, PARTY_SPACE));
        }
        Controller::new(height, space)
    }

    /// What IsLocationSafe's ray needs for a place and not a mover (0x0073DE70): `half` is s, the mover's movement parameters'
    /// +4, and `except` the mover whose own controller passes, none for a caller with no mover (`ISLOCATIONSAFE` 0x0065AF40
    /// builds a path whose radius is the literal 0.5). The living creatures' controllers in `area` are the ray's hit
    /// test's besides the level's shapes. No discs: creatureCheck is for [`Self::safe_probe`].
    pub fn safe_probe_at(&self, area: u32, half: f32, except: Option<u32>) -> SafeProbe {
        let others = self
            .game
            .world
            .ids()
            .into_iter()
            .filter(|&id| {
                Some(id) != except
                    && self
                        .game
                        .world
                        .get(id)
                        .is_some_and(|o| o.kind == ObjectType::Creature && o.area == area)
                    && self.has_controller(id)
            })
            .filter_map(|id| {
                let feet = self.game.world.get(id)?.position;
                Some(Placed {
                    controller: self.controller_of(id),
                    feet,
                })
            })
            .collect();
        SafeProbe {
            half,
            others,
            ..SafeProbe::default()
        }
    }

    /// What IsLocationSafe's ray needs of the world for a mover (0x0073DE70, DAOLib dev/PATHFINDING.md): s = max(0.6 PerSpace,
    /// 0.1) (the movement parameters' +4, :249/:306), and the other living creatures' controllers in its area, which the
    /// ray's hit test counts besides the level's shapes (the mover's own passes).
    ///
    /// With `creature_check` (the script SetPosition's GetSafeLocation passes creatureCheck 1, PATHFINDING.md :808) the
    /// spot is also tested against the creatures' discs (0x0073D780, [`SafeProbe::discs`]); the snap, jumps and
    /// GETSAFELOCATION pass 0.
    pub fn safe_probe(&self, object: u32, creature_check: bool) -> SafeProbe {
        let appearance = self.game.world.get(object).map_or(0, |o| o.appearance);
        let half = (0.6 * crate::game::combat::attack::reach::per_space_of(self.game.tables(), appearance)).max(0.1);
        let area = self.game.world.get(object).map_or(OBJECT_INVALID, |o| o.area);
        let SafeProbe { others, .. } = self.safe_probe_at(area, half, Some(object));
        // 0x0073D780: creatures not dead, not shown or stealthed against the party, nor inactive, each a disc of its own movement
        // parameters' +4 (max(0.6 PerSpace, 0.1)) at its xy (the filters: vtable +0x1D0 IsDead, +0x138 GetEffectsEmit =
        // shown in its room and (party side or not stealthed), and the +0x70 member's +0x6C IsActive; DAOLib's PATHFINDING.md
        // and the items-world second reading). The room test is the creature's flag ([`crate::world::creature::room_visibility::shown_in_room`]).
        let discs = if creature_check {
            self.game
                .world
                .ids()
                .into_iter()
                .filter_map(|id| {
                    let o = self.game.world.get(id)?;
                    (id != object
                        && o.kind == ObjectType::Creature
                        && o.area == area
                        && o.is_active()
                        && !self.game.world.creature_dead(id)
                        && crate::world::creature::room_visibility::shown_in_room(self.game.world, id))
                    .then(|| {
                        let space = crate::game::combat::attack::reach::per_space_of(self.game.tables(), o.appearance);
                        Disc {
                            id,
                            centre: Vec2::new(o.position.x, o.position.y),
                            radius: (0.6 * space).max(0.1),
                        }
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        let mover = self.has_controller(object).then(|| Placed {
            controller: self.controller_of(object),
            feet: self.game.world.get(object).map_or(Vec3::ZERO, |o| o.position),
        });
        SafeProbe {
            half,
            others,
            mover,
            discs,
            contact: Contact::default(),
        }
    }

    /// Whether the creature's capsule at `feet` overlaps a shape of the level or another creature's controller (its own is
    /// excluded by id): `CCCreature::ControllerOverlaps` (0x006B1600). False for a creature with no controller (+0x770, the
    /// JZ at 0x006B1636) or no area (slot 0xA0 `GetArea` 0x00695CD0, [`crate::world::World::area`]; the JZ at 0x006B1648). The
    /// exe's null `position` (the controller's own place) has no caller: SnapToGround always passes its ground point.
    pub fn placement_overlaps(&self, object: u32, feet: Vec3) -> bool {
        if !self.has_controller(object) {
            return false;
        }
        let Some(area) = self.game.world.area(object) else {
            return false;
        };
        let me = self.controller_of(object);
        if self
            .game
            .tables
            .and_then(|d| d.capsule_overlaps(feet, me.radius, me.height, me.above))
            .unwrap_or(false)
        {
            return true;
        }
        self.game.world.ids().into_iter().any(|id| {
            id != object
                && self
                    .game
                    .world
                    .get(id)
                    .is_some_and(|o| o.kind == ObjectType::Creature && o.area == area)
                && self.has_controller(id)
                && {
                    let a = Placed { controller: me, feet };
                    let b = Placed {
                        controller: self.controller_of(id),
                        feet: self.game.world.get(id).map_or(Vec3::ZERO, |o| o.position),
                    };
                    self.game
                        .tables
                        .and_then(|d| d.controllers_overlap(a, b))
                        .unwrap_or_else(|| me.overlaps(feet, &b.controller, b.feet))
                }
        })
    }

    /// A creature put at `at` through the snap, kept for the host to move: SetPosition's end for a plain move (the remote
    /// control's `paragon/setposition`). Answers where it landed.
    pub fn put_with_snap(&mut self, object: u32, at: Vec3) -> Vec3 {
        let landed = self.snap_placement(object, at);
        let Some(was) = self
            .game
            .world
            .get_mut(object)
            .map(|o| std::mem::replace(&mut o.position, landed))
        else {
            return landed;
        };
        self.game.world.place(object);
        // The refresh of the regions OnPositionChanged ends with, inside the call.
        crate::game::combat::aoe::position_set(self.game.world, object, was);
        landed
    }

    /// `CCObject::SetPosition(p, force)` (0x00695540) of an object at run time, as the engine's own callers make it (the
    /// script's SetPosition 0x006554B0, a release 0x007F2948, a deathblow's end 0x00747360): without `force` nothing where
    /// `p` equals the object's place already (`Vector3::NotEquals` 0x004D4EF0 at 0x0069555E: exact float equality of x, y
    /// and z, a NaN unequal); else the place stored and OnPositionChanged (vtable +0x7C, 0x006955A7) run with the place it
    /// left and the flag 0: for a creature the snap (0x006B1790, [`Self::snap_placement`]) for a move over 0.05 m (0xAF70B0)
    /// outside the loading mode (0x006B5F76), else the place as given, and its regions refreshed; kept for
    /// the host to move. The ground cache the store clears (+0x1C4, 0x006955A0) is not kept: the ground is asked afresh.
    pub(crate) fn set_position(&mut self, object: u32, p: Vec3, force: bool) {
        let Some(was) = self.game.world.get(object).map(|o| o.position) else {
            return;
        };
        if !force && p == was {
            return; // JZ 0x006955A9 at 0x00695568
        }
        // OnPositionChanged's flag is 0 whatever `force` is (PUSH 0x0 at 0x00695577).
        let snaps = on_position_changed(self, object, was, p, false);
        let p = if snaps && self.game.world.game_mode_controller.mode() != crate::gui::GameMode::Loading {
            self.snap_placement(object, p)
        } else {
            p
        };
        if let Some(o) = self.game.world.get_mut(object) {
            o.position = p;
        }
        self.game.world.place(object);
        // The refresh of the regions OnPositionChanged ends with, inside the call (slot 31 is given the place left).
        crate::game::combat::aoe::position_set(self.game.world, object, was);
    }

    /// Whether the creature has a physics controller, which is all the IsLocationSafe ray and the overlap test can hit
    /// (`CCCreature::CreatePhysicsController` 0x006B1ED0): it builds one for a creature that is active (slot 0x6C, the JZ at
    /// 0x006B1F13; +0x2C5 set and +0x421 clear: [`Object::is_active`](crate::world::state::object::Object::is_active)), not a corpse (`IsDead` slot 0x1D0 and a
    /// `DecayBehaviour` other than 2, 0x006B1F29..0x006B1F3E, the same test `DEATH` destroys it by: `World::physics_released`),
    /// not playing dead (`HasSimulateDeath` 0x006B1F49), with script local int 11 clear (0x006B1F6E), in an area (slot 0xA0
    /// and the area's slot 8, 0x006B1F94 and 0x006B1FB1: [`crate::world::World::area`]), and not a ghost (+0xC90, the JNZ at
    /// 0x006B1FC5 after `DestroyPhysicsController`: the `ghost` state SetCreatureIsGhost leaves).
    pub fn has_controller(&self, object: u32) -> bool {
        let Some(o) = self.game.world.get(object) else {
            return false;
        };
        if o.kind != ObjectType::Creature || !o.is_active() || crate::game::effects::death::has_simulate_death(o) {
            return false;
        }
        // The script local the gate reads is local int 11, PHYSICS_DISABLED (`GetLocalInt` with key {0, 0xB} at 0x006B1F5F, called at 0x006B1F67).
        if o.locals.ints.get(crate::gui::PHYSICS_DISABLED).copied().unwrap_or(0) != 0 {
            return false;
        }
        if self.game.world.creature_dead(object)
            && crate::game::combat::decay::behaviour(self.game.world, self.game.tables(), object) != 2
        {
            return false;
        }
        self.game.world.area(object).is_some() && o.state.get("ghost").is_none_or(|&g| g == 0)
    }

    /// NearestFree's direction for the snap of a moving creature (0x006B1790 at 0x006B1896): minus the normalised movement
    /// direction (`Vector3::Normalized(creature+0xAB0)` 0x00451A30 at 0x006B1850, scaled by the double at 0x00AF0E48, the
    /// controller's move direction, `World::move_direction`, flat here), a zero one being the normalizer's (1, 0, 0). None for a
    /// creature that is not moving (`MovementController::IsMoving` 0x00A630E0, called at 0x006B183B): GetSafeLocation. The
    /// controller's off byte is asked as it stands now ([`World::movement_enabled`](crate::world::World::movement_enabled): a bind or a release changes it
    /// between two updates of the walker), the rest as the walker last answered ([`World::moving`](crate::world::World::moving)).
    fn toward(&self, object: u32) -> Option<Vec2> {
        if !self.game.world.movement_enabled(object) || !self.game.world.moving.contains(&object) {
            return None;
        }
        let Vec2 { x, y } = self
            .game
            .world
            .move_direction
            .get(&object)
            .copied()
            .unwrap_or(Vec2::ZERO);
        let Vec3 { x, y, z: _ } = Vec3::new(x, y, 0.0).normalized();
        Some(Vec2::new(-x, -y))
    }

    /// The snap (0x006B1790) for a creature put at `at`: the ground's z there, and where its capsule overlaps something
    /// there the nearest safe place (GetSafeLocation, [`SNAP_REACH`]) when the host finds one, else the ground point.
    pub fn snap_placement(&self, object: u32, at: Vec3) -> Vec3 {
        self.snap_to_ground(object, at, false)
    }

    /// The snap CreatePhysicsController (0x006B1ED0) makes when a creature is put into an area outside the loading mode:
    /// `SnapToGround(1)` (0x006B1790), whose flag skips the overlap test, so GetSafeLocation always runs and the creature
    /// is moved from any spot that is not itself safe (the walk grid's IsFree and the ray), as a spot in the void.
    pub fn snap_placement_forced(&self, object: u32, at: Vec3) -> Vec3 {
        self.snap_to_ground(object, at, true)
    }

    /// `CCCreature::SnapToGround` (0x006B1790) with its `forced` flag: nothing for a creature with no physics controller
    /// (+0x770, the JZ at 0x006B17A4: `at` as given); else the ground's z (`RefreshGroundCache` 0x006954C0, +0x1C0), and the
    /// search (NearestFree for a moving creature, else GetSafeLocation) where the flag is set or the capsule overlaps there
    /// (ControllerOverlaps 0x006B1600); the spot it finds, else the ground point. The exe's test of the area before the
    /// search (slot 0xA0 `GetArea`, the JZ at 0x006B1801) has no case here: [`Self::has_controller`] already answers false
    /// for a creature in no area, as CreatePhysicsController (0x006B1ED0) builds no controller for one.
    ///
    /// Not kept, each being the PhysX controller's own state: the +0x774 "in snap" byte about the exe's SetPosition
    /// (0x006B18F6, this answers the spot and calls none); the radius and height cached at +0x77C and +0x780 with the
    /// controller's slots 0x68 and 0x70 (0x006B1902, [`Self::controller_of`] computes them each time); the controller's
    /// own place at the ground point plus +0x784 (slot 0x1C, 0x006B1979: Paragon keeps one position, the feet's).
    fn snap_to_ground(&self, object: u32, at: Vec3, forced: bool) -> Vec3 {
        if !self.has_controller(object) {
            return at;
        }
        let mut ground = at;
        if let Some(z) = self.game.tables.and_then(|d| d.ground_height(at)) {
            ground.z = z;
        }
        if (forced || self.placement_overlaps(object, ground))
            && let Some(Some(spot)) = self.game.tables.and_then(|d| {
                let toward = self.toward(object);
                let reach = if toward.is_some() {
                    NEAREST_FREE_REACH
                } else {
                    SNAP_REACH
                };
                d.snap_location(ground, reach, toward, &self.safe_probe(object, false))
            })
        {
            return spot;
        }
        ground
    }
}

/// `CCCreature::OnPositionChanged` (0x006B5EF0)'s gate before the snap: the creature has a physics controller (+0x770, the JZ
/// at 0x006B5F06; [`Functions::has_controller`]), is not in manual placement (+0x420, 0x006B5F13; [`crate::ai::movement::MANUAL_PLACEMENT`])
/// and not inside its own snap (+0x774, 0x006B5F20: `SnapToGround` sets it around its own SetPosition, 0x006B18F6 to
/// 0x006B1914; [`Functions::snap_placement`] places through no SetPosition, so it is never set here); then the new place is
/// more than [`crate::world::objects::script_commands::SNAP_MOVE_SQUARED`] squared from the controller's (its position less the +0x784 lift, 0x006B5F36: the
/// creature's place before the move, as each OnPositionChanged leaves the controller), or `force` (the call's flag,
/// 0x006B5F61). The squared distance is `DistanceSquared` (0x0045B080): x, y and z summed as a float; a NaN goes to the flag.
pub(crate) fn on_position_changed(f: &Functions<'_>, object: u32, was: Vec3, to: Vec3, force: bool) -> bool {
    let manual = f.game.world.get(object).is_some_and(|o| {
        o.state
            .get(crate::ai::movement::MANUAL_PLACEMENT)
            .is_some_and(|v| *v != 0)
    });
    if !f.has_controller(object) || manual {
        return false;
    }
    let (Vec3 { x: tx, y: ty, z: tz }, Vec3 { x: wx, y: wy, z: wz }) = (to, was);
    let [dx, dy, dz] = [tx - wx, ty - wy, tz - wz];
    let squared = dz * dz + (dy * dy + dx * dx);
    f64::from(squared) > crate::world::objects::script_commands::SNAP_MOVE_SQUARED || force
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CCCreature::OnPositionChanged` (0x006B5EF0): the snap is for a creature with a controller, not in manual placement, moved
    /// more than 0.05 squared (0.2 m along one axis is 0.04, not enough; 0.3 m is 0.09), or with the flag.
    #[test]
    fn on_position_change_snaps_past_the_squared_move_with_a_controller_and_no_manual_placement() {
        /// Fixture: a move whose square (0.04) is under the threshold.
        const SHORT: Vec3 = Vec3::new(0.2, 0.0, 0.0);
        /// Fixture: a move whose square (0.09) is over it.
        const LONG: Vec3 = Vec3::new(0.3, 0.0, 0.0);
        /// Fixture: a move well past it.
        const FAR: Vec3 = Vec3::new(5.0, 0.0, 0.0);
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().active = true;
        let f = crate::scripting::delivery::functions(&mut w);
        assert!(!on_position_changed(&f, c, Vec3::ZERO, SHORT, false));
        assert!(on_position_changed(&f, c, Vec3::ZERO, LONG, false));
        assert!(on_position_changed(&f, c, Vec3::ZERO, Vec3::ZERO, true));
        drop(f);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::ai::movement::MANUAL_PLACEMENT, 1);
        let f = crate::scripting::delivery::functions(&mut w);
        assert!(!on_position_changed(&f, c, Vec3::ZERO, FAR, true));
        drop(f);
        w.get_mut(c)
            .unwrap()
            .state
            .remove(crate::ai::movement::MANUAL_PLACEMENT);
        w.get_mut(c).unwrap().active = false;
        let f = crate::scripting::delivery::functions(&mut w);
        assert!(!on_position_changed(&f, c, Vec3::ZERO, FAR, true), "no controller");
    }

    /// `GetControllerHeight` (0x0069EE10): a height below 1.7 is returned as it is (0x0069EE39).
    #[test]
    fn a_height_below_the_cap_is_returned_as_it_is() {
        assert_eq!(get_controller_height(1.5), 1.5);
        assert_eq!(get_controller_height(0.0), 0.0);
    }

    /// 0x0069EE2B taken for a height of 1.7 or more: 1.7 (0x00B0F30C).
    #[test]
    fn a_height_at_or_over_the_cap_gives_the_cap() {
        assert_eq!(get_controller_height(HEIGHT_CAP), HEIGHT_CAP);
        assert_eq!(get_controller_height(3.0), HEIGHT_CAP);
    }

    /// An unordered compare sets C0 and C2: the parity is even and the JP at 0x0069EE2B is taken, so a NaN gives 1.7.
    #[test]
    fn a_nan_height_gives_the_cap() {
        assert_eq!(get_controller_height(f32::NAN), HEIGHT_CAP);
    }

    /// A host whose apr_base rows give the Height and Height_F cells as set (None: no cell) and PerSpace 0.5.
    fn heights(male: Option<f32>, female: Option<f32>) -> crate::test_support::TableRows {
        use crate::test_support::ANY;
        let mut rows = crate::test_support::TableRows::default();
        if let Some(height) = male {
            rows = rows.float(ANY, "Height", ANY, height);
        }
        if let Some(height) = female {
            rows = rows.float(ANY, "Height_F", ANY, height);
        }
        rows.float(ANY, "PerSpace", ANY, 0.5)
    }

    /// The controller of a creature, not in the party, of the given gender under the given host.
    fn controller_under(data: &crate::test_support::TableRows, gender: Option<i32>) -> Controller {
        let mut w = crate::world::World::default();
        let area = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        if let Some(g) = gender {
            w.get_mut(c).unwrap().state.insert("gender", g);
        }
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(data);
        f.controller_of(c)
    }

    /// The height capped is `GetHeight(0)` (slot 0x1B0, the 0 pushed at 0x0069EE1C): the apr_base Height, Height_F for a woman
    /// (gender 2, 0x00748A7C), a found 0 kept, and 1.8 with no cell, which the cap makes 1.7.
    #[test]
    fn the_height_capped_is_get_height_zero() {
        let rows = heights(Some(1.2), Some(1.4));
        assert_eq!(controller_under(&rows, None), Controller::new(1.2, 0.5));
        assert_eq!(controller_under(&rows, Some(2)), Controller::new(1.4, 0.5));
        let zero = heights(Some(0.0), None);
        assert_eq!(controller_under(&zero, None), Controller::new(0.0, 0.5));
        let none = heights(None, None);
        assert_eq!(
            controller_under(&none, None),
            Controller::new(crate::gui::floaty_stats::APPEARANCE_HEIGHT, 0.5)
        );
        assert_eq!(controller_under(&none, None), Controller::new(HEIGHT_CAP, 0.5));
    }

    /// `CreatePhysicsController` (0x006B1ED0) floors an active party member's height and personal space (0x00B0F280,
    /// 0x00B0F284) where `IsActivePartyMember` (0x006A2CE0) is true; with the party gone it is false and no floor applies.
    #[test]
    fn an_active_party_members_controller_has_the_floors_and_none_without_a_party() {
        const SMALL: crate::test_support::Tables = crate::test_support::Tables {
            floats: &[
                (crate::test_support::ANY, "Height", crate::test_support::ANY, 1.0),
                (crate::test_support::ANY, "PerSpace", crate::test_support::ANY, 0.2),
            ],
            ..crate::test_support::Tables::NONE
        };
        let mut w = crate::world::World::default();
        let hero = w.hero();
        let f = {
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&SMALL);
            f.controller_of(hero)
        };
        assert_eq!(f, Controller::new(PARTY_HEIGHT, PARTY_SPACE));
        let party = w.party();
        w.destroy(party);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&SMALL);
        assert_eq!(f.controller_of(hero), Controller::new(1.0, 0.2));
    }

    /// A host whose apr_base rows give one Height and one PerSpace.
    fn apr(height: f32, space: f32) -> crate::test_support::TableRows {
        use crate::test_support::ANY;
        crate::test_support::TableRows::default()
            .float(ANY, "Height", ANY, height)
            .float(ANY, "PerSpace", ANY, space)
    }

    /// Each floor of an active party member is its own compare (0x006B1FF2 for the height against 1.426, 0x006B200D for
    /// PerSpace against 0.35): a value under its floor takes it, one over is kept, whatever the other is; a creature
    /// outside the party (the JZ at 0x006B1FEC) takes both as they are.
    #[test]
    fn each_party_floor_applies_alone_and_none_to_a_creature_outside_the_party() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "other", "other", w.module(), Vec3::ZERO);
        let of = |w: &mut crate::world::World, who: u32, height: f32, space: f32| {
            let host = apr(height, space);
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&host);
            f.controller_of(who)
        };
        assert_eq!(of(&mut w, hero, 1.0, 0.5), Controller::new(PARTY_HEIGHT, 0.5));
        assert_eq!(of(&mut w, hero, 1.6, 0.2), Controller::new(1.6, PARTY_SPACE));
        assert_eq!(of(&mut w, hero, 1.6, 0.5), Controller::new(1.6, 0.5));
        assert_eq!(of(&mut w, other, 1.0, 0.2), Controller::new(1.0, 0.2));
        assert_ne!(Controller::new(1.0, 0.2), Controller::new(PARTY_HEIGHT, PARTY_SPACE));
    }

    /// The party's PerSpace floor is a compare an unordered value fails (the JP at 0x006B2018 skips the store): a party
    /// member's NaN PerSpace is not floored at 0.35, and its sizes are NaN.
    #[test]
    fn a_party_members_nan_personal_space_is_not_floored() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        let host = apr(1.6, f32::NAN);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&host);
        let c = f.controller_of(hero);
        assert!(c.radius.is_nan());
        assert!(c.height.is_nan());
        assert!(c.above.is_nan());
    }

    /// 0x006B2059..0x006B207A: s = 0.6 PerSpace at or over 0.1 is the radius itself. A human, its height capped at 1.7, of
    /// PerSpace 0.5: radius 0.3, cylinder max(1.7 - 0.6 - 0.2, 0.4) = 0.9, centre 0.3 + 0.45 + 0.1.
    #[test]
    fn the_capsule_is_sized_as_the_engine_sizes_it() {
        let c = Controller::new(1.9, 0.5);
        assert!((c.radius - 0.3).abs() < 1e-6);
        assert!((c.height - 0.9).abs() < 1e-6);
        assert!((c.above - 0.85).abs() < 1e-6);
    }

    #[test]
    fn a_ray_across_a_footprint_meets_a_creature_inside_it_and_not_one_beside_it() {
        let c = Controller::new(1.7, 0.5);
        let here = Placed {
            controller: c,
            feet: Vec3::ZERO,
        };
        // s = 0.3: from (-0.3, -0.3) to (0.3, 0.3), rising 0.6, about a spot standing 0.5 m above its feet.
        assert!(here.meets_segment(Vec3::new(-0.3, -0.3, 0.5), Vec3::new(0.3, 0.3, 1.1)));
        let beside = Placed {
            controller: c,
            feet: Vec3::new(2.0, 0.0, 0.0),
        };
        assert!(!beside.meets_segment(Vec3::new(-0.3, -0.3, 0.5), Vec3::new(0.3, 0.3, 1.1)));
        // Over its head.
        assert!(!here.meets_segment(Vec3::new(-0.3, -0.3, 3.0), Vec3::new(0.3, 0.3, 3.6)));
    }

    #[test]
    fn creatures_discs_block_the_diagonal_and_the_check_is_off_by_default() {
        let near = SafeProbe {
            half: 0.3,
            others: vec![],
            mover: None,
            discs: vec![Disc {
                id: 9,
                centre: Vec2::new(0.5, 0.0),
                radius: 0.3,
            }],
            contact: Contact::default(),
        };
        // The segment's nearest point is 0.35 from the disc's centre, inside the radii summed (0.3 + 0.3 + 0.01).
        assert!(!near.creatures_clear(Vec2::new(0.0, 0.0)));
        assert!(near.creatures_clear(Vec2::new(-2.0, 0.0)));
        assert!(SafeProbe::default().creatures_clear(Vec2::new(0.0, 0.0)));
    }

    /// 0x0073D780 and 0x0073D570: a zero-length segment is clear; a creature the segment starts within the radii of is let
    /// through when the start radii limit applies; so is the creature the mover walks to; the blocker's id is answered.
    #[test]
    fn the_contact_test_lets_a_mover_through_what_it_overlaps_or_walks_to() {
        let disc = |id, x: f32| Disc {
            id,
            centre: Vec2::new(x, 0.0),
            radius: 0.3,
        };
        let discs = [disc(1, 0.2), disc(2, 3.0)];
        let plain = Contact::default();
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), 0.3, &discs, &plain),
            Ok(())
        );
        // Along x from 0 to 4 the first creature is met at once, the first in the list is the one answered.
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &discs, &plain),
            Err(1)
        );
        // Starting within the first's radii (0.2 <= 0.3 + 0.31) and limited to them: through it, but the second blocks.
        let limited = Contact {
            limit_to_start_radii: true,
            walk_target: None,
        };
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &discs, &limited),
            Err(2)
        );
        // Walking to the second: both let through.
        let to_second = Contact {
            limit_to_start_radii: true,
            walk_target: Some((Vec2::new(3.0, 0.0), 0.3)),
        };
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &discs, &to_second),
            Ok(())
        );
        // A creature off the line by more than the radii sum does not block.
        let off = [Disc {
            id: 3,
            centre: Vec2::new(1.0, 1.0),
            radius: 0.3,
        }];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &off, &plain),
            Ok(())
        );
    }

    /// The radius 0x0073D780 passes 0x0073D570: the creature's radius plus the mover's plus 0.01, summed as the exe does.
    fn contact_reach(creature: f32, mover: f32) -> f32 {
        creature + (f64::from(mover) + MOVER_MARGIN) as f32
    }

    const ORIGIN: Vec2 = Vec2::new(0.0, 0.0);

    fn at(id: u32, x: f32, y: f32) -> Disc {
        Disc {
            id,
            centre: Vec2::new(x, y),
            radius: 0.3,
        }
    }

    /// Whether the segment is clear of the one creature, with no contact mode.
    fn clear_of(from: Vec2, to: Vec2, disc: Disc) -> bool {
        segment_clear_of_creatures(from, to, 0.3, &[disc], &Contact::default()).is_ok()
    }

    /// 0x0073D780 (0x0073D7A7-0x0073D7EF): ends within [`NO_LENGTH`] of each other in x and in y make a clear segment,
    /// even on a creature; ends farther apart are tested.
    #[test]
    fn is_segment_clear_of_creatures_takes_ends_within_the_epsilon_as_no_segment() {
        let on = at(1, 0.0, 0.0);
        assert!(clear_of(ORIGIN, Vec2::new(0.0, 1e-6), on));
        assert!(clear_of(ORIGIN, Vec2::new(5e-7, 5e-7), on));
        assert!(!clear_of(ORIGIN, Vec2::new(0.0, 2e-6), on));
    }

    /// 0x0073D780 (0x0073D819, 0x0073DAB7): the reach is the creature's radius plus the mover's plus [`MOVER_MARGIN`].
    #[test]
    fn is_segment_clear_of_creatures_reaches_the_two_radii_and_the_margin() {
        let reach = contact_reach(0.3, 0.3);
        let to = Vec2::new(4.0, 0.0);
        assert!(!clear_of(ORIGIN, to, at(1, 2.0, reach - 0.001)));
        assert!(clear_of(ORIGIN, to, at(1, 2.0, reach + 0.001)));
        // Not the radii alone: 0.6 + 0.005 off is met.
        assert!(!clear_of(ORIGIN, to, at(1, 2.0, 0.605)));
    }

    /// 0x0073D780 (0x0073DCF4): a segment not vertical meets a creature only where its line passes strictly closer than
    /// the reach; exactly the reach off is not met.
    #[test]
    fn is_segment_clear_of_creatures_lets_a_line_touching_the_reach_pass() {
        let reach = contact_reach(0.3, 0.3);
        assert!(clear_of(ORIGIN, Vec2::new(4.0, 0.0), at(1, 2.0, reach)));
        assert!(clear_of(ORIGIN, Vec2::new(4.0, 0.0), at(1, 2.0, -reach)));
        // A diagonal: the centre 0.5 / sqrt 2 off the line is met, one 4 / sqrt 2 off is not.
        assert!(!clear_of(ORIGIN, Vec2::new(4.0, 4.0), at(1, 2.0, 2.5)));
        assert!(clear_of(ORIGIN, Vec2::new(4.0, 4.0), at(1, 4.0, 0.0)));
    }

    /// 0x0073D780 (0x0073DC46-0x0073DC6E): a vertical segment meets a creature between its ends whose x is within the
    /// reach, the bound included.
    #[test]
    fn is_segment_clear_of_creatures_meets_a_creature_at_the_reach_beside_a_vertical_segment() {
        let reach = contact_reach(0.3, 0.3);
        let to = Vec2::new(0.0, 4.0);
        assert!(!clear_of(ORIGIN, to, at(1, reach, 2.0)));
        assert!(!clear_of(ORIGIN, to, at(1, -reach, 2.0)));
        assert!(clear_of(ORIGIN, to, at(1, reach + 0.001, 2.0)));
    }

    /// 0x0073D780 (0x0073DB4E-0x0073DC00, 0x0073DD57-0x0073DDCD): past either end a creature is met only within its reach
    /// of that end, on a vertical segment and on any other.
    #[test]
    fn is_segment_clear_of_creatures_meets_past_an_end_only_within_the_reach() {
        let vertical = Vec2::new(0.0, 4.0);
        assert!(!clear_of(ORIGIN, vertical, at(1, 0.0, 4.5)));
        assert!(clear_of(ORIGIN, vertical, at(1, 0.0, 4.7)));
        assert!(!clear_of(ORIGIN, vertical, at(1, 0.0, -0.5)));
        assert!(clear_of(ORIGIN, vertical, at(1, 0.0, -0.7)));
        // Reversed ends: the same.
        assert!(!clear_of(vertical, ORIGIN, at(1, 0.0, 4.5)));
        assert!(clear_of(vertical, ORIGIN, at(1, 0.0, 4.7)));
        let level = Vec2::new(4.0, 0.0);
        assert!(!clear_of(ORIGIN, level, at(1, 4.5, 0.0)));
        assert!(clear_of(ORIGIN, level, at(1, 4.7, 0.0)));
        assert!(!clear_of(ORIGIN, level, at(1, -0.5, 0.0)));
        assert!(clear_of(ORIGIN, level, at(1, -0.7, 0.0)));
        assert!(!clear_of(level, ORIGIN, at(1, 4.5, 0.0)));
        // A diagonal: 0.3 sqrt 2 past its end is met, 0.6 sqrt 2 past it is not.
        let diagonal = Vec2::new(4.0, 4.0);
        assert!(!clear_of(ORIGIN, diagonal, at(1, 4.3, 4.3)));
        assert!(clear_of(ORIGIN, diagonal, at(1, 4.6, 4.6)));
    }

    /// 0x0073D780: a creature farther than its reach from the segment leaves it clear.
    #[test]
    fn is_segment_clear_of_creatures_is_clear_of_creatures_out_of_reach() {
        let discs = [at(1, 2.0, 1.0), at(2, 9.0, 0.0), at(3, 2.0, -3.0)];
        assert_eq!(
            segment_clear_of_creatures(ORIGIN, Vec2::new(4.0, 0.0), 0.3, &discs, &Contact::default()),
            Ok(())
        );
    }

    /// 0x0073D780 (0x0073DC3B, 0x0073DCA9): a met creature blocks, the first met answered at once.
    #[test]
    fn is_segment_clear_of_creatures_answers_the_first_creature_met() {
        let discs = [at(1, 2.0, 2.0), at(2, 3.0, 0.1), at(3, 1.0, 0.0)];
        assert_eq!(
            segment_clear_of_creatures(ORIGIN, Vec2::new(4.0, 0.0), 0.3, &discs, &Contact::default()),
            Err(2)
        );
    }

    /// 0x0073D780 (0x0073DC41, 0x0073DCAF): a met creature `CreatureContactTest` (0x0073D570) lets through is passed over
    /// and the next tested, with the reach the segment used as the test's radius.
    #[test]
    fn is_segment_clear_of_creatures_passes_over_a_creature_the_contact_test_lets_through() {
        let reach = contact_reach(0.3, 0.3);
        let discs = [at(1, reach, 0.0), at(2, 3.0, 0.0)];
        assert_eq!(
            segment_clear_of_creatures(ORIGIN, Vec2::new(4.0, 0.0), 0.3, &discs, &LIMITED),
            Err(2)
        );
        let only = [at(1, reach, 0.0)];
        assert_eq!(
            segment_clear_of_creatures(ORIGIN, Vec2::new(4.0, 0.0), 0.3, &only, &LIMITED),
            Ok(())
        );
    }

    fn line_disc(id: u32, x: f32, radius: f32) -> Disc {
        Disc {
            id,
            centre: Vec2::new(x, 0.0),
            radius,
        }
    }

    const LIMITED: Contact = Contact {
        limit_to_start_radii: true,
        walk_target: None,
    };

    /// 0x0073D570 (0x0073D579-0x0073D5EA): limited to the start radii, a creature whose centre is at the radius from the
    /// segment's start, the boundary included, is no block.
    #[test]
    fn creature_contact_test_lets_through_a_creature_at_the_start_radius() {
        let reach = contact_reach(0.3, 0.3);
        let discs = [line_disc(7, reach, 0.3)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &discs, &LIMITED),
            Ok(())
        );
        let inside = [line_disc(7, 0.1, 0.3)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &inside, &LIMITED),
            Ok(())
        );
    }

    /// 0x0073D570 (outId at 0x0073D5F7, answer 0 at 0x0073D6C6): limited to the start radii, a met creature past the radius
    /// from the start blocks and its id is the one answered.
    #[test]
    fn creature_contact_test_blocks_a_creature_past_the_start_radius() {
        let reach = contact_reach(0.3, 0.3);
        let discs = [line_disc(7, reach + 0.01, 0.3)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &discs, &LIMITED),
            Err(7)
        );
    }

    /// 0x0073D570 (0x0073D63D-0x0073D6B6): with the walk-target test, a creature strictly within its own radius plus the
    /// walk target's of the target is no block; at exactly that sum it blocks. The creature's own radius counts, not the
    /// segment's reach.
    #[test]
    fn creature_contact_test_lets_through_only_strictly_within_the_walk_targets_radii() {
        let walk = Contact {
            limit_to_start_radii: false,
            walk_target: Some((Vec2::new(2.0, 0.0), 0.25)),
        };
        let within = [line_disc(4, 2.25, 0.25)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &within, &walk),
            Ok(())
        );
        // 0.5 from the target, the radii summed: d^2 = 0.25 is not < 0.25.
        let at_sum = [line_disc(4, 2.5, 0.25)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &at_sum, &walk),
            Err(4)
        );
        // Within the segment's reach of the target (0.25 + 0.31) but past the two radii: blocks.
        let past = [line_disc(4, 2.55, 0.25)];
        assert_eq!(
            segment_clear_of_creatures(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.3, &past, &walk),
            Err(4)
        );
    }

    /// 0x0073D570 with both modes 0 (as IsLocationSafe passes, 0x0073DF19-0x0073DF21): every met creature blocks, even one the
    /// start lies on, and the first met is answered.
    #[test]
    fn creature_contact_test_with_both_modes_off_blocks_every_met_creature() {
        let discs = [line_disc(5, 0.0, 0.3), line_disc(6, 2.0, 0.3)];
        assert_eq!(
            segment_clear_of_creatures(
                Vec2::new(0.0, 0.0),
                Vec2::new(4.0, 0.0),
                0.3,
                &discs,
                &Contact::default()
            ),
            Err(5)
        );
        let later = [line_disc(6, 2.0, 0.3)];
        assert_eq!(
            segment_clear_of_creatures(
                Vec2::new(0.0, 0.0),
                Vec2::new(4.0, 0.0),
                0.3,
                &later,
                &Contact::default()
            ),
            Err(6)
        );
    }

    /// The filters of 0x0073D780's list: the inactive, the dead and a stealthed creature outside the party are left out.
    #[test]
    fn creatures_not_active_or_stealthed_are_no_discs() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let area = world.get(hero).unwrap().area;
        let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::new(1.0, 0.0, 0.0));
        let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(a).unwrap().active = true;
        world.get_mut(b).unwrap().active = true;
        // The client update has put both in a room in view (the shown-in-room flag, 0x006BD591).
        crate::world::creature::room_visibility::set_shown_in_room(&mut world, a, true);
        crate::world::creature::room_visibility::set_shown_in_room(&mut world, b, true);
        let ids = |w: &mut crate::world::World| {
            crate::scripting::delivery::functions(w)
                .safe_probe(hero, true)
                .discs
                .iter()
                .map(|d| d.id)
                .filter(|&i| i == a || i == b)
                .collect::<Vec<_>>()
        };
        let mut both = [a, b];
        both.sort();
        let mut met = ids(&mut world);
        met.sort();
        assert_eq!(met, both);
        world.get_mut(b).unwrap().state.insert("stealth", 1);
        assert_eq!(ids(&mut world), [a]);
        world.get_mut(b).unwrap().state.insert("stealth", 0);
        // One in a room out of view is no disc either.
        crate::world::creature::room_visibility::set_shown_in_room(&mut world, b, false);
        assert_eq!(ids(&mut world), [a]);
        world.get_mut(a).unwrap().active = false;
        assert!(ids(&mut world).is_empty());
    }

    #[test]
    fn two_controllers_overlap_within_their_radii_and_not_beyond() {
        let c = Controller::new(1.7, 0.5);
        assert!(c.overlaps(Vec3::ZERO, &c, Vec3::new(0.5, 0.0, 0.0)));
        assert!(!c.overlaps(Vec3::ZERO, &c, Vec3::new(0.7, 0.0, 0.0)));
        // One stood on the other's head: the segments are apart by more than the radii.
        assert!(!c.overlaps(Vec3::ZERO, &c, Vec3::new(0.0, 0.0, 3.0)));
        assert!(c.overlaps(Vec3::ZERO, &c, Vec3::new(0.0, 0.0, 0.5)));
    }

    /// 0x006B1790 for a moving creature: minus the normalised movement direction (`Vector3::Normalized` 0x00451A30, which makes a zero
    /// direction (1, 0, 0), 0x00451A64), not the facing, and none for a standing creature or one bound by a scene.
    #[test]
    fn nearest_frees_direction_is_minus_the_movement_direction_and_a_zero_one_is_minus_unit_x() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().set_facing(33.0);
        assert_eq!(crate::scripting::delivery::functions(&mut world).toward(hero), None);
        world.moving.insert(hero);
        // Moving with no direction known: the normalizer's (1, 0, 0) negated, not the facing.
        assert_eq!(
            crate::scripting::delivery::functions(&mut world).toward(hero),
            Some(Vec2::new(-1.0, 0.0))
        );
        world.move_direction.insert(hero, Vec2::new(0.0, 4.0));
        assert_eq!(
            crate::scripting::delivery::functions(&mut world).toward(hero),
            Some(Vec2::new(0.0, -1.0))
        );
        // Listed by a conversation but not bound (frozen, its controller on): `IsMoving` (0x00A630E0) still answers moving.
        world.frozen.insert(hero);
        assert_eq!(
            crate::scripting::delivery::functions(&mut world).toward(hero),
            Some(Vec2::new(0.0, -1.0))
        );
        // Bound (`BindLookAt` clears the controller's +0x75, 0x007F25BD): not moving, whatever its walker last answered.
        world.movement_off.insert(hero);
        assert_eq!(crate::scripting::delivery::functions(&mut world).toward(hero), None);
        assert_eq!(NEAREST_FREE_REACH, 1.0);
    }

    /// A creature in an area beside the hero, active: one `CreatePhysicsController` (0x006B1ED0) gives a controller.
    fn other_in_an_area(world: &mut crate::world::World) -> (u32, u32) {
        let (hero, area) = hero_in_an_area(world);
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        world.get_mut(other).unwrap().active = true;
        (hero, other)
    }

    /// A host whose DecayBehaviour is 2 for appearance 2 and 0 for any other.
    struct Decays;
    impl crate::world::game::Data for Decays {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
            Some(if appearance == 2 { 2 } else { 0 })
        }
    }

    /// 0x006B1ED0 asks slot 0x6C first (JZ 0x006B1F13): an inactive creature, or one pending deactivation (+0x421), has no
    /// controller, and so is no shape the ray or the overlap test meets.
    #[test]
    fn create_physics_controller_builds_none_for_an_inactive_creature() {
        let mut world = crate::world::World::default();
        let (hero, other) = other_in_an_area(&mut world);
        assert!(crate::scripting::delivery::functions(&mut world).has_controller(other));
        assert_eq!(
            crate::scripting::delivery::functions(&mut world)
                .safe_probe(hero, false)
                .others
                .len(),
            1
        );
        assert!(crate::scripting::delivery::functions(&mut world).placement_overlaps(hero, Vec3::ZERO));
        world.get_mut(other).unwrap().active = false;
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
        assert!(
            crate::scripting::delivery::functions(&mut world)
                .safe_probe(hero, false)
                .others
                .is_empty()
        );
        assert!(!crate::scripting::delivery::functions(&mut world).placement_overlaps(hero, Vec3::ZERO));
        world.get_mut(other).unwrap().active = true;
        world.get_mut(other).unwrap().deactivating = true;
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
    }

    /// `IsDead` (slot 0x1D0) and `GetDecayBehaviour` (0x006A3A80, `CMP EAX, 2` at 0x006B1F36): a corpse has no controller
    /// unless its decay behaviour is 2; a living creature has one whatever its behaviour.
    #[test]
    fn create_physics_controller_builds_one_for_a_corpse_only_of_decay_behaviour_2() {
        let mut world = crate::world::World::default();
        let (_, other) = other_in_an_area(&mut world);
        crate::test_support::set_health(&mut world, other, 10.0);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Decays);
        assert!(f.has_controller(other));
        drop(f);
        crate::test_support::set_health(&mut world, other, 0.0);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Decays);
        assert!(!f.has_controller(other));
        drop(f);
        world.get_mut(other).unwrap().appearance = 2;
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Decays);
        assert!(f.has_controller(other));
    }

    /// `HasSimulateDeath` (0x0079FD80 at 0x006B1F49, JNZ 0x006B1F80): a creature playing dead has no controller; an invalid
    /// SimulateDeath effect does not count.
    #[test]
    fn create_physics_controller_builds_none_under_simulate_death() {
        let mut world = crate::world::World::default();
        let (_, other) = other_in_an_area(&mut world);
        world
            .get_mut(other)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                kind: crate::game::effects::death::TYPE_SIMULATE_DEATH,
                invalid: true,
                ..Default::default()
            });
        assert!(crate::scripting::delivery::functions(&mut world).has_controller(other));
        world.get_mut(other).unwrap().effects[0].invalid = false;
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
    }

    /// The script local the gate reads is local int 11, PHYSICS_DISABLED (key {0, 0xB} at 0x006B1F5F, JNZ 0x006B1F6E), not
    /// CREATURE_SPAWN_DEAD (key {0, 4}): a creature with the first set has none, one with the second set may.
    #[test]
    fn create_physics_controller_builds_none_with_local_int_11_set() {
        let mut world = crate::world::World::default();
        let (_, other) = other_in_an_area(&mut world);
        let set = |w: &mut crate::world::World, key: &str, v: i32| {
            w.get_mut(other).unwrap().locals.ints.insert(key.into(), v);
        };
        set(&mut world, crate::game::effects::death::SPAWN_DEAD, 1);
        assert!(crate::scripting::delivery::functions(&mut world).has_controller(other));
        set(&mut world, crate::gui::PHYSICS_DISABLED, 1);
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
        set(&mut world, crate::gui::PHYSICS_DISABLED, 0);
        assert!(crate::scripting::delivery::functions(&mut world).has_controller(other));
    }

    /// GetArea (slot 0xA0, 0x006B1F94) and the area's slot 8 (0x006B1FB1): a creature whose area id names nothing, or an
    /// object that is not an area, has no controller.
    #[test]
    fn create_physics_controller_builds_none_outside_an_area() {
        let mut world = crate::world::World::default();
        let (_, other) = other_in_an_area(&mut world);
        world.put_in_area(other, OBJECT_INVALID);
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.put_in_area(other, placeable);
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
        world.put_in_area(other, area);
        assert!(crate::scripting::delivery::functions(&mut world).has_controller(other));
    }

    /// +0xC90, the ghost byte SetCreatureIsGhost sets, ends the build after `DestroyPhysicsController` (JNZ 0x006B1FC5): a
    /// ghost has no controller; one whose flag is 0 again has one.
    #[test]
    fn create_physics_controller_builds_none_for_a_ghost() {
        let mut world = crate::world::World::default();
        let (_, other) = other_in_an_area(&mut world);
        world.get_mut(other).unwrap().state.insert("ghost", 1);
        assert!(!crate::scripting::delivery::functions(&mut world).has_controller(other));
        world.get_mut(other).unwrap().state.insert("ghost", 0);
        assert!(crate::scripting::delivery::functions(&mut world).has_controller(other));
    }

    /// The sizes take s = 0.6 PerSpace (0x006B2028): the radius is floored at [`LEAST_RADIUS`], the cylinder and the centre take s
    /// unfloored (the FLD ST4 at 0x006B2086, the FADDP ST3 at 0x006B20BD). PerSpace 0.1: s 0.06, radius 0.1, cylinder
    /// 1.7 - 0.12 - 0.2 = 1.38, centre 0.06 + 0.69 + 0.1 = 0.85.
    #[test]
    fn the_cylinder_and_centre_take_the_unfloored_share_of_personal_space() {
        let c = Controller::new(1.9, 0.1);
        assert_eq!(c.radius, LEAST_RADIUS);
        assert!((c.height - 1.38).abs() < 1e-6);
        assert!((c.above - 0.85).abs() < 1e-6);
        // The cylinder's floor is the floored radius + 0.1: a short creature of PerSpace 0.1 (h 0.3: 0.3 - 0.12 - 0.2 < 0.2).
        let short = Controller::new(0.3, 0.1);
        assert!((short.height - 0.2).abs() < 1e-6);
        assert!((short.above - (0.06 + 0.1 + 0.1)).abs() < 1e-6);
    }

    /// Each floor is the exe's compare: a NaN PerSpace fails `s < 0.1` (the JNZ at 0x006B2066 takes s) and the cylinder's
    /// compare (the JP at 0x006B2099 keeps it), so all three sizes are NaN, not floored.
    #[test]
    fn a_nan_personal_space_survives_the_floors() {
        let c = Controller::new(1.7, f32::NAN);
        assert!(c.radius.is_nan());
        assert!(c.height.is_nan());
        assert!(c.above.is_nan());
    }

    /// A host's physics answer must be used even when false; no host retains the standalone reference behavior.
    #[test]
    fn placement_uses_the_physics_hosts_controller_overlap() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        let separate = crate::test_support::Collision {
            controllers_overlap: Some(false),
            ..Default::default()
        };
        let overlapping = crate::test_support::Collision {
            controllers_overlap: Some(true),
            ..Default::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        assert!(f.placement_overlaps(hero, Vec3::ZERO));
        f.game.tables = Some(&separate);
        assert!(!f.placement_overlaps(hero, Vec3::ZERO));
        f.game.tables = Some(&overlapping);
        assert!(f.placement_overlaps(hero, Vec3::new(20.0, 20.0, 20.0)));
    }

    /// A host whose level shapes and controllers answer as given: the overlap test's two kinds of shape.
    const fn shapes(statics: bool, controllers: bool) -> crate::test_support::Collision {
        crate::test_support::Collision {
            ground: None,
            capsule_overlaps: Some(statics),
            controllers_overlap: Some(controllers),
            line_of_sight: None,
            attack_line_of_sight: None,
            location_safe: None,
            walk_straight: None,
            snap: None,
            safe: None,
        }
    }

    /// Fixture: the default world's hero (made in no area) put into a new area, active. Answers the hero and the area.
    fn hero_in_an_area(world: &mut crate::world::World) -> (u32, u32) {
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        world.put_in_area(hero, area);
        world.get_mut(hero).unwrap().active = true;
        (hero, area)
    }

    /// Fixture: a host under which everything the capsule could meet overlaps it.
    const EVERYTHING: crate::test_support::Collision = shapes(true, true);

    /// 0x006B1600 tests +0x770 first (JZ 0x006B1636 to `XOR AL, AL`): a creature with no controller (inactive, or with
    /// PHYSICS_DISABLED set) overlaps nothing, even where every shape and controller would meet it.
    #[test]
    fn a_creature_with_no_controller_overlaps_nothing() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        world.get_mut(other).unwrap().active = true;
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&EVERYTHING);
            assert!(f.placement_overlaps(hero, Vec3::ZERO));
        }
        world.get_mut(hero).unwrap().active = false;
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&EVERYTHING);
            assert!(!f.placement_overlaps(hero, Vec3::ZERO));
            f.game.tables = None;
            assert!(!f.placement_overlaps(hero, Vec3::ZERO));
        }
        world.get_mut(hero).unwrap().active = true;
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .ints
            .insert(crate::gui::PHYSICS_DISABLED.into(), 1);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&EVERYTHING);
        assert!(!f.placement_overlaps(hero, Vec3::ZERO));
    }

    /// 0x006B1600 then asks slot 0xA0 (`GetArea` 0x00695CD0, JZ 0x006B1648): a creature whose area id names nothing, or
    /// names an object that is not an area, overlaps nothing, even with a creature on the spot in that same id.
    #[test]
    fn a_creature_in_no_area_overlaps_nothing() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        let other = world.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(other).unwrap().active = true;
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            assert!(!f.placement_overlaps(hero, Vec3::ZERO));
            f.game.tables = Some(&EVERYTHING);
            assert!(!f.placement_overlaps(hero, Vec3::ZERO));
        }
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        let not_an_area = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.put_in_area(hero, not_an_area);
        world.put_in_area(other, not_an_area);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&EVERYTHING);
        assert!(!f.placement_overlaps(hero, Vec3::ZERO));
    }

    /// The capsule OverlapCapsule is given (0x006B16D7..0x006B173B): at the position passed, not where the creature stands,
    /// with the controller's own radius (+0x64), cylinder height (+0x6C) and centre over the feet (+0x784).
    #[test]
    fn the_capsule_tested_is_the_controllers_at_the_position_given() {
        struct Record(std::sync::Mutex<Option<(Vec3, f32, f32, f32)>>);
        impl crate::world::game::Data for Record {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
                match column {
                    "Height" => Some(1.5),
                    "PerSpace" => Some(0.5),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn capsule_overlaps(&self, feet: Vec3, radius: f32, height: f32, above: f32) -> Option<bool> {
                *self.0.lock().unwrap() = Some((feet, radius, height, above));
                Some(false)
            }
        }
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        world.get_mut(hero).unwrap().position = Vec3::new(1.0, 1.0, 1.0);
        let record = Record(std::sync::Mutex::new(None));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&record);
        let at = Vec3::new(4.0, 5.0, 6.0);
        assert!(!f.placement_overlaps(hero, at));
        let me = f.controller_of(hero);
        assert_eq!(*record.0.lock().unwrap(), Some((at, me.radius, me.height, me.above)));
    }

    /// Only a creature in the mover's own area and with a controller is a controller the capsule can meet: one on the spot in
    /// another area, or inactive, is not.
    #[test]
    fn creatures_in_another_area_or_with_no_controller_are_not_met() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        let elsewhere = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
        let other = world.add(
            ObjectType::Creature,
            "other",
            "other",
            elsewhere,
            Vec3::new(3.0, 0.0, 0.0),
        );
        world.get_mut(other).unwrap().active = true;
        assert!(!crate::scripting::delivery::functions(&mut world).placement_overlaps(hero, Vec3::new(3.0, 0.0, 0.0)));
        world.put_in_area(other, area);
        assert!(crate::scripting::delivery::functions(&mut world).placement_overlaps(hero, Vec3::new(3.0, 0.0, 0.0)));
        world.get_mut(other).unwrap().active = false;
        assert!(!crate::scripting::delivery::functions(&mut world).placement_overlaps(hero, Vec3::new(3.0, 0.0, 0.0)));
    }

    /// GetActorObjectId (0x0081C970) gives -1 for an actor with no owner (0x0081C9A1), so the mover's id on the exclusion
    /// list never removes a level shape: a static the capsule meets counts even for a mover alone in its area.
    #[test]
    fn a_static_shape_has_no_owner_so_the_movers_exclusion_never_removes_it() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let statics = shapes(true, false);
        let nothing = shapes(false, false);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&statics);
        assert!(f.placement_overlaps(hero, Vec3::ZERO));
        f.game.tables = Some(&nothing);
        assert!(!f.placement_overlaps(hero, Vec3::ZERO));
    }

    /// GetActorObjectId (0x0081C970) gives an owned actor its owner's id (0x0081C99A, or the attribute 0x0081C995): another
    /// creature's controller is reported under that creature's id, not the mover's, so it counts where it stands.
    #[test]
    fn another_creatures_controller_is_its_own_id_and_counts() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::new(3.0, 0.0, 0.0));
        world.get_mut(other).unwrap().active = true;
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(f.placement_overlaps(hero, Vec3::new(3.0, 0.0, 0.0)));
        assert!(!f.placement_overlaps(hero, Vec3::new(9.0, 0.0, 0.0)));
    }

    /// OverlapCapsule's report (0x008276B0) skips a shape whose GetActorObjectId (0x0081C970) is on the exclusion list
    /// 0x006B1600 fills with the mover's id: the mover's own controller never counts, wherever it stands, even under a host
    /// that says every pair of controllers overlaps; another's at the same place still does.
    #[test]
    fn the_movers_own_controller_never_counts_wherever_it_stands() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        let all = shapes(false, true);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&all);
        assert!(!f.placement_overlaps(hero, Vec3::ZERO));
        let here = f.game.world.get(hero).unwrap().position;
        assert!(!f.placement_overlaps(hero, here));
        drop(f);
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        world.get_mut(other).unwrap().active = true;
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&all);
        assert!(f.placement_overlaps(hero, Vec3::ZERO));
    }

    /// The report 0x008276B0 with no exclusion list (+0x14 null, 0x008276D5) keeps every shape it meets, the mover's own
    /// included; with the mover's id on it, the mover's own is dropped and only it.
    #[test]
    fn with_no_exclusion_list_every_controller_is_kept_the_movers_own_included() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(other).unwrap().active = true;
        let hero_at = world.get(hero).unwrap().position;
        let f = crate::scripting::delivery::functions(&mut world);
        let feet = |p: &SafeProbe| {
            let mut v: Vec<Vec3> = p.others.iter().map(|o| o.feet).collect();
            v.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
            v
        };
        let mut both = vec![hero_at, Vec3::new(2.0, 0.0, 0.0)];
        both.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
        assert_eq!(feet(&f.safe_probe_at(area, 0.3, None)), both);
        assert_eq!(
            feet(&f.safe_probe_at(area, 0.3, Some(hero))),
            vec![Vec3::new(2.0, 0.0, 0.0)]
        );
    }

    /// 0x008276D9 clears the found flag for every shape: the mover's own controller, dropped, does not carry over to
    /// another creature's controller standing on the same spot, which counts.
    #[test]
    fn each_shape_is_judged_on_its_own_an_excluded_one_does_not_drop_the_next() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        world.get_mut(hero).unwrap().position = Vec3::new(5.0, 0.0, 0.0);
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::new(5.0, 0.0, 0.0));
        world.get_mut(other).unwrap().active = true;
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(f.placement_overlaps(hero, Vec3::new(5.0, 0.0, 0.0)));
    }

    /// 0x008277BD: the report always answers true, so the query goes on through every shape: with the mover's own
    /// controller and one far creature met before it, the last creature, on the spot, still counts.
    #[test]
    fn the_query_goes_on_past_excluded_and_clear_shapes_to_the_last() {
        let mut world = crate::world::World::default();
        let (hero, area) = hero_in_an_area(&mut world);
        world.get_mut(hero).unwrap().position = Vec3::new(5.0, 0.0, 0.0);
        let far = world.add(ObjectType::Creature, "far", "far", area, Vec3::new(20.0, 0.0, 0.0));
        world.get_mut(far).unwrap().active = true;
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(!f.placement_overlaps(hero, Vec3::new(5.0, 0.0, 0.0)));
        drop(f);
        let last = world.add(ObjectType::Creature, "last", "last", area, Vec3::new(5.0, 0.0, 0.0));
        world.get_mut(last).unwrap().active = true;
        let f = crate::scripting::delivery::functions(&mut world);
        assert!(f.placement_overlaps(hero, Vec3::new(5.0, 0.0, 0.0)));
    }

    /// CreatePhysicsController's SnapToGround(1) skips the overlap test: a spot that overlaps nothing but is not safe
    /// (the void) is left by a forced snap and kept by the unforced one.
    #[test]
    fn a_forced_snap_searches_without_an_overlap() {
        let void = crate::test_support::Collision {
            capsule_overlaps: Some(false),
            controllers_overlap: Some(false),
            snap: Some(Some(Vec3::new(1.0, 2.0, 0.0))),
            ..Default::default()
        };
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&void);
        assert_eq!(
            f.snap_placement(hero, Vec3::new(9.0, 9.0, 0.0)),
            Vec3::new(9.0, 9.0, 0.0)
        );
        assert_eq!(
            f.snap_placement_forced(hero, Vec3::new(9.0, 9.0, 0.0)),
            Vec3::new(1.0, 2.0, 0.0)
        );
    }

    /// Fixture: the ground's z under the [`Snap`] host.
    const SNAP_GROUND: f32 = 3.0;
    /// Fixture: the spot the [`Snap`] host's search answers.
    const FOUND: Vec3 = Vec3::new(1.0, 2.0, 3.0);

    /// A host for SnapToGround: the ground at [`SNAP_GROUND`], the level's shapes overlapping the capsule or not, a search
    /// answering `answer`; each search's point, reach and direction recorded.
    struct Snap {
        overlap: bool,
        answer: Option<Vec3>,
        asked: std::sync::Mutex<Vec<(Vec3, f32, Option<Vec2>)>>,
    }
    impl Snap {
        fn new(overlap: bool, answer: Option<Vec3>) -> Self {
            Snap {
                overlap,
                answer,
                asked: std::sync::Mutex::new(Vec::new()),
            }
        }
        fn asked(&self) -> Vec<(Vec3, f32, Option<Vec2>)> {
            self.asked.lock().unwrap().clone()
        }
    }
    impl crate::world::game::Data for Snap {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, _: Vec3) -> Option<f32> {
            Some(SNAP_GROUND)
        }
        fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
            Some(self.overlap)
        }
        fn controllers_overlap(&self, _: Placed, _: Placed) -> Option<bool> {
            Some(false)
        }
        fn snap_location(&self, at: Vec3, reach: f32, toward: Option<Vec2>, _: &SafeProbe) -> Option<Option<Vec3>> {
            self.asked.lock().unwrap().push((at, reach, toward));
            Some(self.answer)
        }
    }

    /// Fixture: where a snapped creature is put.
    const PUT: Vec3 = Vec3::new(9.0, 9.0, 0.0);
    /// Fixture: [`PUT`] on the [`Snap`] host's ground.
    const PUT_GROUNDED: Vec3 = Vec3::new(9.0, 9.0, SNAP_GROUND);

    /// 0x006B1790 tests +0x770 first (JZ 0x006B17A4 to the return): a creature with no controller is left as given, no ground
    /// z taken and no search, forced or not.
    #[test]
    fn snap_to_ground_leaves_a_creature_with_no_controller_as_given() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        world.get_mut(hero).unwrap().active = false;
        let host = Snap::new(true, Some(FOUND));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&host);
        assert_eq!(f.snap_placement(hero, PUT), PUT);
        assert_eq!(f.snap_placement_forced(hero, PUT), PUT);
        assert!(host.asked().is_empty());
    }

    /// RefreshGroundCache (0x006954C0) gives the z (+0x1C0 at 0x006B17D1); with no overlap there nothing is searched and the
    /// creature lands on the ground point.
    #[test]
    fn snap_to_ground_takes_the_grounds_z_and_searches_nothing_without_an_overlap() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let host = Snap::new(false, Some(FOUND));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&host);
        assert_eq!(f.snap_placement(hero, PUT), PUT_GROUNDED);
        assert!(host.asked().is_empty());
    }

    /// Unforced, the search runs only on ControllerOverlaps' hit (0x006B17E4, JZ 0x006B1979); the flag skips the test
    /// (JNZ 0x006B17DB), so a forced snap searches with no overlap.
    #[test]
    fn snap_to_ground_searches_on_an_overlap_or_when_forced() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let clear = Snap::new(false, Some(FOUND));
        let blocked = Snap::new(true, Some(FOUND));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&clear);
        assert_eq!(f.snap_placement(hero, PUT), PUT_GROUNDED);
        assert_eq!(f.snap_placement_forced(hero, PUT), FOUND);
        f.game.tables = Some(&blocked);
        assert_eq!(f.snap_placement(hero, PUT), FOUND);
        assert_eq!(f.snap_placement_forced(hero, PUT), FOUND);
    }

    /// GetArea (slot 0xA0) answering 0 skips the search (JZ 0x006B1801). A creature in no area never got a controller either
    /// (`CreatePhysicsController` 0x006B1ED0 refuses it at 0x006B1F94), so the snap leaves it as given, forced or overlapping,
    /// and searches nothing.
    #[test]
    fn snap_to_ground_searches_nothing_for_a_creature_in_no_area() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().active = true;
        let host = Snap::new(true, Some(FOUND));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&host);
        assert_eq!(f.snap_placement_forced(hero, PUT), PUT);
        assert_eq!(f.snap_placement(hero, PUT), PUT);
        assert!(host.asked().is_empty());
    }

    /// A standing creature's search is GetSafeLocation (0x006B18E0) about the ground point within [`SNAP_REACH`] (0x00B0F298).
    #[test]
    fn a_standing_creatures_snap_asks_get_safe_location_within_ten_metres_of_the_ground_point() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let host = Snap::new(true, Some(FOUND));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&host);
        f.snap_placement(hero, PUT);
        assert_eq!(host.asked(), vec![(PUT_GROUNDED, SNAP_REACH, None)]);
        assert_eq!(SNAP_REACH, 10.0);
    }

    /// A moving creature's search is NearestFree (0x006B18A9) within [`NEAREST_FREE_REACH`] (FLD1 at 0x006B1896), aimed at
    /// minus its normalised movement direction; a zero one normalises to (1, 0, 0). One bound by a scene (its controller off) is standing.
    #[test]
    fn a_moving_creatures_snap_asks_nearest_free_against_its_movement() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        world.moving.insert(hero);
        world.move_direction.insert(hero, Vec2::new(0.0, 4.0));
        let host = Snap::new(true, Some(FOUND));
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&host);
            assert_eq!(f.snap_placement(hero, PUT), FOUND);
        }
        world.move_direction.insert(hero, Vec2::ZERO);
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&host);
            f.snap_placement(hero, PUT);
        }
        world.movement_off.insert(hero);
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&host);
            f.snap_placement(hero, PUT);
        }
        assert_eq!(
            host.asked(),
            vec![
                (PUT_GROUNDED, NEAREST_FREE_REACH, Some(Vec2::new(0.0, -1.0))),
                (PUT_GROUNDED, NEAREST_FREE_REACH, Some(Vec2::new(-1.0, 0.0))),
                (PUT_GROUNDED, SNAP_REACH, None),
            ]
        );
        assert_eq!(NEAREST_FREE_REACH, 1.0);
    }

    /// The search's spot is SetPosition's (0x006B18FD); a search that answers none skips it (JZ 0x006B18E7), the creature on
    /// the ground point.
    #[test]
    fn snap_to_ground_takes_the_searchs_spot_and_the_ground_point_when_it_finds_none() {
        let mut world = crate::world::World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let found = Snap::new(true, Some(FOUND));
        let none = Snap::new(true, None);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&found);
        assert_eq!(f.snap_placement(hero, PUT), FOUND);
        f.game.tables = Some(&none);
        assert_eq!(f.snap_placement(hero, PUT), PUT_GROUNDED);
        assert_eq!(f.snap_placement_forced(hero, PUT), PUT_GROUNDED);
    }

    /// Fixture: a place inside the plate trigger of [`plate`].
    const INSIDE: Vec3 = Vec3::new(0.5, 0.0, 0.0);
    /// Fixture: a place outside it.
    const OUTSIDE: Vec3 = Vec3::new(5.0, 0.0, 0.0);

    /// A world with a plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set as `regions`
    /// says (not refreshed from its place): what a SetPosition's handler would change is seen against it.
    fn plate(at: Vec3, regions: bool) -> (crate::world::World, u32, u32) {
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.get_mut(hero).unwrap().active = false;
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = w.add(ObjectType::Creature, "c", "c", area, at);
        let o = w.get_mut(c).unwrap();
        o.active = true;
        o.properties
            .store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 10.0);
        if regions {
            o.creature.regions.push(trigger);
        }
        (w, trigger, c)
    }

    /// The trigger events queued for `trigger`, by kind, drained.
    fn kinds(w: &mut crate::world::World, trigger: u32) -> Vec<i32> {
        std::iter::from_fn(|| w.next_due_to())
            .filter(|(to, _)| *to == trigger)
            .map(|(_, q)| q.event.kind)
            .collect()
    }

    fn regions(w: &crate::world::World, c: u32) -> Vec<u32> {
        w.get(c).unwrap().creature.regions.clone()
    }

    /// 0x0069555E: without force, a place equal to the object's own (Vector3::Equals 0x004D4EB0) returns at once (JZ
    /// 0x006955A9): OnPositionChanged is not called, so a creature's trigger set is not refreshed and nothing is queued.
    #[test]
    fn set_position_to_its_own_place_without_force_does_nothing_0x0069555e() {
        // Standing outside with a stale set: a refresh would empty it and queue an EXIT.
        let (mut w, trigger, c) = plate(OUTSIDE, true);
        crate::scripting::delivery::functions(&mut w).set_position(c, OUTSIDE, false);
        assert_eq!(w.get(c).unwrap().position, OUTSIDE);
        assert_eq!(regions(&w, c), [trigger], "the set left as it was");
        assert!(kinds(&mut w, trigger).is_empty());
        // Standing inside with an empty set: a refresh would find the trigger and queue an ENTER.
        let (mut w, trigger, c) = plate(INSIDE, false);
        crate::scripting::delivery::functions(&mut w).set_position(c, INSIDE, false);
        assert!(regions(&w, c).is_empty());
        assert!(kinds(&mut w, trigger).is_empty());
    }

    /// 0x004D4EB0 compares x, y and z each exactly: a place one float step off in any one of them is unequal, so it is
    /// stored as given (MOVAPS at 0x0069558E) and the handler runs (0x006955A7), refreshing the creature's set.
    #[test]
    fn set_position_stores_a_place_off_in_any_one_axis_by_one_float_step_and_runs_the_handler() {
        let step = |v: f32| f32::from_bits(v.to_bits() + 1);
        for axis in 0..3 {
            let (mut w, trigger, c) = plate(INSIDE, false);
            let mut to = INSIDE.to_array();
            to[axis] = step(to[axis]);
            let to = Vec3::from_array(to);
            assert_ne!(to, INSIDE);
            crate::scripting::delivery::functions(&mut w).set_position(c, to, false);
            assert_eq!(w.get(c).unwrap().position, to, "axis {axis}: stored as given");
            assert_eq!(regions(&w, c), [trigger], "axis {axis}: the handler refreshed the set");
            assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER], "axis {axis}");
        }
    }

    /// 0x004D4EB0's FUCOMPP with JP: an unordered compare (a NaN) is unequal, so a creature standing at a NaN place set to that
    /// same NaN place is still stored and its handler run: its stale set emptied, the EXIT queued.
    #[test]
    fn a_nan_place_is_never_equal_so_set_position_always_runs_the_handler() {
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        let (mut w, trigger, c) = plate(nan, true);
        crate::scripting::delivery::functions(&mut w).set_position(c, nan, false);
        assert!(w.get(c).unwrap().position.x.is_nan());
        assert!(regions(&w, c).is_empty(), "the handler ran");
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
        // A NaN asked of a creature at a plain place: stored too.
        let (mut w, trigger, c) = plate(INSIDE, true);
        crate::scripting::delivery::functions(&mut w).set_position(c, nan, false);
        assert!(w.get(c).unwrap().position.x.is_nan());
        assert!(regions(&w, c).is_empty());
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
    }

    /// 0x004D4EB0's FUCOMPP sets C3 for -0 against +0: a place differing only in the sign of its zero components is equal,
    /// so without force set_position returns at once: the +0 place is kept as it was and the stale set is not refreshed.
    #[test]
    fn a_place_differing_only_in_the_sign_of_a_zero_is_equal_so_set_position_does_nothing() {
        let (mut w, trigger, c) = plate(OUTSIDE, true);
        crate::scripting::delivery::functions(&mut w).set_position(c, Vec3::new(5.0, -0.0, -0.0), false);
        let at = w.get(c).unwrap().position;
        assert_eq!(at.y.to_bits(), 0.0f32.to_bits(), "the +0 kept, the -0 not stored");
        assert_eq!(at.z.to_bits(), 0.0f32.to_bits());
        assert_eq!(regions(&w, c), [trigger], "the handler did not run");
        assert!(kinds(&mut w, trigger).is_empty());
    }

    /// 0x00695549-0x00695554: with force the compare is skipped (JNZ 0x0069556A): a place equal to its own is stored and the
    /// handler runs, refreshing a stale set.
    #[test]
    fn set_position_with_force_runs_the_handler_at_its_own_place_0x00695554() {
        let (mut w, trigger, c) = plate(OUTSIDE, true);
        crate::scripting::delivery::functions(&mut w).set_position(c, OUTSIDE, true);
        assert_eq!(w.get(c).unwrap().position, OUTSIDE);
        assert!(regions(&w, c).is_empty());
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
        let (mut w, trigger, c) = plate(INSIDE, false);
        crate::scripting::delivery::functions(&mut w).set_position(c, INSIDE, true);
        assert_eq!(regions(&w, c), [trigger]);
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER]);
    }

    /// A host whose ground is at z 2 everywhere and where nothing overlaps: the snap (0x006B1790) puts a creature on it.
    /// Fixture: the ground's height under every place.
    const GROUND_Z: f32 = 2.0;
    const GROUND: crate::test_support::Collision = crate::test_support::Collision {
        ground: Some(GROUND_Z),
        ..shapes(false, false)
    };

    /// `CCCreature::OnPositionChanged` (0x006B5EF0) on a creature of `plate` moved to `to` by SetPosition over the flat ground
    /// at [`GROUND_Z`]: where it is then.
    fn moved(w: &mut crate::world::World, c: u32, to: Vec3) -> Vec3 {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&GROUND);
        f.set_position(c, to, false);
        f.game.world.get(c).unwrap().position
    }

    /// SnapToGround(0) at 0x006B5F80: a creature with a controller moved more than 0.05 squared outside the loading mode is put
    /// on the ground.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_snaps_a_long_move_to_the_ground() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        assert_eq!(
            moved(&mut w, c, Vec3::new(8.0, 1.0, 0.0)),
            Vec3::new(8.0, 1.0, GROUND_Z)
        );
    }

    /// 0x006B5F5C then 0x006B5F61: a move of 0.05 squared or less, the flag 0, is kept as given.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_keeps_a_short_move_as_given() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        let to = Vec3::new(5.2, 0.0, 0.0);
        assert_eq!(moved(&mut w, c, to), to);
    }

    /// +0x770 null (0x006B5F06): a creature with no physics controller, here a ghost, is not snapped however far it moves.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_does_not_snap_without_a_controller() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        w.get_mut(c).unwrap().state.insert("ghost", 1);
        let to = Vec3::new(20.0, 0.0, 0.0);
        assert_eq!(moved(&mut w, c, to), to);
    }

    /// +0x420 (0x006B5F13): a creature in manual placement is not snapped, even with the flag.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_does_not_snap_in_manual_placement() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::ai::movement::MANUAL_PLACEMENT, 1);
        let to = Vec3::new(20.0, 0.0, 0.0);
        assert!(!on_position_changed(
            &crate::scripting::delivery::functions(&mut w),
            c,
            OUTSIDE,
            to,
            true
        ));
        assert_eq!(moved(&mut w, c, to), to);
    }

    /// 0x006B5F61: with the flag the snap is asked for any move, none at all too.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_the_flag_snaps_any_move() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        let f = crate::scripting::delivery::functions(&mut w);
        assert!(on_position_changed(&f, c, OUTSIDE, OUTSIDE, true));
        assert!(!on_position_changed(&f, c, OUTSIDE, OUTSIDE, false));
    }

    /// Game mode 9 (0x006B5F76): no snap while loading; the controller goes to the place given and the creature keeps its z.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_does_not_snap_while_loading() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
        let to = Vec3::new(20.0, 0.0, 0.5);
        assert_eq!(moved(&mut w, c, to), to);
    }

    /// The base `CCObject::OnPositionChanged` (0x006B5FC3, its MoveLinkedObjects): an area of effect attached to the creature is
    /// at the creature's new place, the snapped one, by the call's return.
    #[test]
    fn cccreature_on_position_changed_0x006b5ef0_carries_its_areas_of_effect() {
        let (mut w, _, c) = plate(OUTSIDE, false);
        let area = w.get(c).unwrap().area;
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, OUTSIDE);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
            owner: c,
            ..crate::game::combat::aoe::AoeData::default()
        });
        let at = moved(&mut w, c, Vec3::new(8.0, 0.0, 0.0));
        assert_eq!(w.get(aoe).unwrap().position, at);
    }

    /// PUSH 0x0 at 0x00695577: OnPositionChanged's flag is 0 whatever force is, and the old place it gets is the one left
    /// (read before the store, 0x0069556A-0x00695597). So a forced set at the creature's own place, or within 0.05 squared of
    /// it, is not snapped (CCCreature::OnPositionChanged 0x006B5EF0's gate), while a move past it is put on the ground.
    #[test]
    fn force_does_not_force_the_snap_the_handler_gets_flag_0_at_0x00695577() {
        let (mut w, _, c) = plate(Vec3::ZERO, false);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&GROUND);
        f.set_position(c, Vec3::ZERO, true);
        assert_eq!(
            f.game.world.get(c).unwrap().position,
            Vec3::ZERO,
            "its own place, forced: not snapped"
        );
        f.set_position(c, Vec3::new(0.1, 0.0, 0.0), true);
        assert_eq!(
            f.game.world.get(c).unwrap().position,
            Vec3::new(0.1, 0.0, 0.0),
            "a short move, forced: not snapped"
        );
        f.set_position(c, Vec3::new(3.0, 0.0, 0.0), false);
        assert_eq!(
            f.game.world.get(c).unwrap().position,
            Vec3::new(3.0, 0.0, GROUND_Z),
            "a long move: on the ground"
        );
    }

    /// The handler runs after the store (MOVAPS at 0x0069558E, CALL at 0x006955A7): the creature's set is refreshed against
    /// the new place inside the call, its ENTER or EXIT queued by its return.
    #[test]
    fn set_position_refreshes_the_trigger_set_against_the_new_place_inside_the_call() {
        let (mut w, trigger, c) = plate(OUTSIDE, false);
        crate::scripting::delivery::functions(&mut w).set_position(c, INSIDE, false);
        assert_eq!(regions(&w, c), [trigger]);
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER]);
        crate::scripting::delivery::functions(&mut w).set_position(c, OUTSIDE, false);
        assert!(regions(&w, c).is_empty());
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
    }

    /// A host whose ground rises with x (z = x / 2) west of x = 10, has no ground from there, and where nothing overlaps:
    /// the ground the cache (`CCObject::RefreshGroundCache` 0x006954C0) holds under a place for the snap.
    struct Slope;
    impl crate::world::game::Data for Slope {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, at: Vec3) -> Option<f32> {
            (at.x < 10.0).then_some(at.x / 2.0)
        }
        fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
            Some(false)
        }
        fn controllers_overlap(&self, _: Placed, _: Placed) -> Option<bool> {
            Some(false)
        }
    }

    /// A lone creature in an area of its own, at the origin.
    fn lone(w: &mut crate::world::World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
    }

    /// `RefreshGroundCache` (0x006954C0) asks `GroundHeight` (CALL 0x00685430 at 0x0069551A) under the object's own place
    /// (+0x120, LEA at 0x00695511): the height the snap (0x006B1790) puts it at is the ground straight under the place it is
    /// given, its x and y kept.
    #[test]
    fn refresh_ground_cache_0x006954c0_holds_the_ground_straight_under_the_place() {
        let mut w = crate::world::World::default();
        let c = lone(&mut w);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&Slope);
        assert_eq!(f.snap_placement(c, Vec3::new(4.0, 3.0, 9.0)), Vec3::new(4.0, 3.0, 2.0));
        assert_eq!(
            f.snap_placement(c, Vec3::new(6.0, -1.0, -5.0)),
            Vec3::new(6.0, -1.0, 3.0)
        );
    }

    /// Where no ground is met under the place, the cached height is the object's own z (+0x128 stored at 0x006954FC, which
    /// `GroundHeight`'s miss answers again, its result being the place's z): the snap leaves the place as it is.
    #[test]
    fn refresh_ground_cache_0x006954c0_keeps_the_own_z_where_no_ground_is_met() {
        let mut w = crate::world::World::default();
        let c = lone(&mut w);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&Slope);
        assert_eq!(
            f.snap_placement(c, Vec3::new(12.0, 3.0, 9.0)),
            Vec3::new(12.0, 3.0, 9.0)
        );
    }

    /// With no area to ask (GetArea null, JZ at 0x0069550C) the cache keeps the own z: a host with no ground leaves the
    /// place as given.
    #[test]
    fn refresh_ground_cache_0x006954c0_keeps_the_own_z_with_nothing_to_ask() {
        let mut w = crate::world::World::default();
        let c = lone(&mut w);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(f.snap_placement(c, Vec3::new(4.0, 3.0, 9.0)), Vec3::new(4.0, 3.0, 9.0));
    }

    /// The level normal (0, 0, 1) the cache starts from (0x006954D6..0x006954F1) leaves a run's step whole
    /// (`CornerFactor` 0x00A63450 reads it at +0x1B0), whatever way the creature faces.
    #[test]
    fn refresh_ground_cache_0x006954c0_level_normal_leaves_the_step_whole() {
        for facing in [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.6, 0.8, 0.0),
        ] {
            assert_eq!(crate::ai::movement::slope_factor(Vec3::new(0.0, 0.0, 1.0), facing), 1.0);
        }
    }
}
