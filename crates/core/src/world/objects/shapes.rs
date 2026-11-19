//! Objects in a shape (a sphere, a cone, a rectangle) as the engine measures them, facing along a direction, and the
//! cluster of enemies an ability's area would take.

use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// script.ldf's `SHAPE_*`.
pub(super) const SHAPE_SPHERE: i32 = 1;
pub(super) const SHAPE_CONE: i32 = 2;

/// A creature's StealthRadius (+0x7F4): how near a stealthed creature has to be for `GetClusterCenter` to count it. The
/// constructor's value (`InitMembers` 0x006B4532, the float at 0x00AE7130), which the creature's load replaces with its
/// field of that name (`CCCreature::ReadFields` 0x006C0B19 and 0x006C0B36); no other code writes it, and no template of the
/// install carries the field. The creature's writer has no such field (read), so a loaded game's value is the constructor's.
pub(super) const STEALTH_RADIUS: f32 = 3.0;

/// The radius of an ability's area (`GetClusterCenter`, effect_access.md): persistent.gda's (96)
/// Radius at its AOE_Idx where that is not 0, else its AOE_Param1; doubled for an AOE_Type of 1.
/// 0 with no tables at hand.
fn ability_radius(data: Option<&dyn Data>, ability: i32) -> f32 {
    let Some(d) = data else { return 0.0 };
    let index = d.m2da_int(1, "AOE_Idx", ability, "").unwrap_or(0);
    let radius = if index != 0 {
        d.m2da_float(96, "Radius", index, "").unwrap_or(0.0)
    } else {
        d.m2da_float(1, "AOE_Param1", ability, "").unwrap_or(0.0)
    };
    if d.m2da_int(1, "AOE_Type", ability, "") == Some(1) {
        radius * 2.0
    } else {
        radius
    }
}

/// An engine angle's direction on the ground, `Vector3::FromAngle` (0x004EAE30): the angle negated (`FCHS`) times the double
/// [`crate::math::angle::RADIANS_PER_DEGREE`], rounded to a float (0x004EAE4F); its sine and cosine (`FSINCOS`) each rounded to a
/// float, as (sin, cos, 0): (-sin a, cos a, 0).
pub(crate) fn direction(facing: f32) -> Vec3 {
    let radians = f64::from((-f64::from(facing) * crate::math::angle::RADIANS_PER_DEGREE) as f32);
    Vec3::new(radians.sin() as f32, radians.cos() as f32, 0.0)
}

/// The widest cone `Geometry::InCone2D` takes, in degrees: the float at 0x00AF14D0.
pub(crate) const CONE_WIDEST: f32 = 180.0;

/// The double at 0x00AE70F8 `Geometry::InCone2D` halves a cone's width by (0x004EB41A).
const CONE_HALF: f64 = 0.5;

/// The engine angle along a direction on the ground, -180 to 180: `Vector::ToAngle` 0x004EE570, atan2(-x, y).
pub(super) fn facing_along(x: f32, y: f32) -> f32 {
    Vec3::new(x, y, 0.0).to_angle()
}

/// The facing apply (`ScriptBackend::SetFacing` 0x00655170) of SetFacing, SetFacingPosition and SetFacingObject (0x006551D0,
/// 0x006556B0, 0x00655790), for the direction `d` they made (posorient.md, "The facing apply"):
/// - an object not active (0x00699FA0) stores `d` as it is (`CCObject::SetOrientation` at 0x0065518B): a 3-D direction
///   keeps its tilt, a vertical one stays vertical;
/// - an active creature turns to `d` on the ground (`MovementController::SetDesiredFacing` 0x00A638B0 normalizes (x, y, 0)).
///   Its length test is of `d` in 3-D (0x00A638BF to 0x00A638EA, the float 1e-6 at 0x00B596B8): one straight above or below
///   passes it and is the normalize's (1, 0, 0), east; only a `d` of squared length 1e-6 or less clears the desired facing
///   (0x00A63999) and so turns nothing, which no caller here gives (theirs are unit). The turn over frames (state 4) is the
///   host's walker's, which takes the facing when the object is placed (#169);
/// - any other active object takes the angle along it (`Vector::ToAngle`, then slot 0x78): a placeable turns to it
///   (`CCPlaceable::SetFacingAngle` 0x0074BB10; its turn's first step is taken here with no time, which with a turn rate of 0
///   (every row but Ballista 2's) ends where the exe's next update does; [`super::placeables::placeable_update_turn`] goes on
///   each frame), anything else is set to it (`CCObject::SetFacing(float)` 0x00699EB0),
///   north for a vertical `d`.
pub(crate) fn apply_facing(world: &mut World, data: Option<&dyn Data>, id: u32, d: Vec3) {
    let Some(o) = world.get_mut(id) else { return };
    if !o.is_active() {
        o.orientation = d;
        return;
    }
    match o.kind {
        ObjectType::Creature => {
            let Some(Vec3 { x, y, z: _ }) = crate::ai::movement::desired_facing_along(d) else {
                return;
            };
            o.set_facing(facing_along(x, y));
        }
        ObjectType::Placeable => {
            super::placeables::placeable_set_facing_angle(world, id, facing_along(d.x, d.y));
            super::placeables::placeable_update_turn(world, data, id, 0.0);
        }
        _ => o.set_facing(facing_along(d.x, d.y)),
    }
}

/// Whether an object at `at` with personal space `space` is in a shape at a location (`FilterOrGetObjectsInShape`,
/// 0x00670EB0, its test at 0x00671101; DAOLib dev/script_commands/get_nearest.md, 8cc56dc): a sphere (0x004EB340, the
/// object's slot 39 its space) or a cone ([`in_cone_2d`] along the location's orientation vector); any other shape holds
/// nothing. Measured on the ground. Whether the object is active, of the type and (with bExcludeDead) living is the caller's.
pub(super) fn in_shape(at: Vec3, space: f32, shape: i32, l: &Location, a: f32, b: f32) -> bool {
    match shape {
        SHAPE_SPHERE => within(at, space, l.position, a),
        SHAPE_CONE => in_cone_2d(at, space, l.position, l.vector(), a, b),
        _ => false,
    }
}

/// 0x004EB340 ([`crate::math::Vec2::within_radius`]) of the object's circle and the shape's, on the ground.
fn within(at: Vec3, space: f32, centre: Vec3, reach: f32) -> bool {
    at.xy().within_radius(space, centre.xy(), reach)
}

/// `Geometry::InCone2D` (0x004EB3B0): whether a circle of `space` about `q` is in the cone from `apex` along `orientation`,
/// `angle` its whole width in degrees and `length` its reach. Refused for a width below 0, above [`CONE_WIDEST`] or NaN
/// (0x004EB3C9, 0x004EB3DD), and unless the circle is within `length` of the apex (`crate::math::angle::within_radius_2d`,
/// 0x004EB3F9). The bearing is `crate::math::angle::to_angle` of `orientation` as given (0x004EB40A), the half width the
/// width times [`CONE_HALF`] rounded to a float; the edges run `length` from the apex ([`direction`], each product with
/// `length` rounded to a float, added to the apex in single precision: `ADDPS`), the left at the half plus the bearing,
/// the right at the bearing less the half, each angle rounded to a float. In when the centre lies strictly on the inner
/// side of both edges, each cross product worked on the x87 stack (the right edge's first, 0x004EB4B6 to 0x004EB4F1; the
/// left's at 0x004EB4F3 to 0x004EB517; a NaN is not in), else when the circle meets the left edge, then the right
/// ([`touches_edge`], 0x004EB531 and 0x004EB54B).
pub fn in_cone_2d(q: Vec3, space: f32, apex: Vec3, orientation: Vec3, angle: f32, length: f32) -> bool {
    if !(0.0..=CONE_WIDEST).contains(&angle) || !within(q, space, apex, length) {
        return false;
    }
    let p = apex;
    let heading = orientation.to_angle();
    let half = (f64::from(angle) * CONE_HALF) as f32;
    let edge = |a: f32| p + direction(a) * length;
    // The edges by get_nearest.md's names: Lft at the angle plus the half, Rgt minus.
    let (left, right) = (edge(half + heading), edge(heading - half));
    let w = f64::from;
    let inside_right = (w(p.y) - w(right.y)) * (w(q.x) - w(right.x)) - (w(p.x) - w(right.x)) * (w(q.y) - w(right.y));
    let inside_left = (w(q.x) - w(p.x)) * (w(left.y) - w(p.y)) - (w(left.x) - w(p.x)) * (w(q.y) - w(p.y));
    if inside_right > 0.0 && inside_left > 0.0 {
        return true;
    }
    touches_edge(p, left, q, space) || touches_edge(p, right, q, space)
}

/// `Geometry::SegmentMeetsCircle` (0x004EB240): whether a circle of `radius` at `q` touches the segment from `p` to `end`,
/// on the ground: either end strictly inside it, or the foot of `q` on the segment ([`foot_on_segment`]) at most `radius`
/// from it. Each end's squared distance from `q` is taken on the x87 stack, the products exact, and stored as a float
/// (0x004EB28C, 0x004EB2AF), against the square of `radius` stored as a float (0x004EB2A1); the foot's squared distance is
/// held against that square kept as a double (0x004EB29D, `FCOMP double` 0x004EB30A). A NaN meets nothing.
pub(crate) fn touches_edge(p: Vec3, end: Vec3, q: Vec3, radius: f32) -> bool {
    let wide = f64::from(radius) * f64::from(radius);
    let r2 = wide as f32;
    let squared = |e: Vec3| {
        let [x, y] = [e.x - q.x, e.y - q.y].map(f64::from);
        (y * y + x * x) as f32
    };
    if squared(p) < r2 || squared(end) < r2 {
        return true;
    }
    let (within, squared) = foot_on_segment(q, p, end);
    within && f64::from(squared) <= wide
}

/// `Geometry::FootOnSegment` (0x004EAF10): the foot of `q` on the line from `p` to `end`, as whether it lies on the segment
/// (ends included) and its squared distance from `q` on the ground. The differences `end - p` and `q - p` are taken in
/// single precision (`SUBPS`, 0x004EAF28 and 0x004EAF39). On the x87 stack, where the products are exact: the whole,
/// dy² + dx² plus 0² (`FLDZ`, 0x004EAF48), stored as a float (0x004EAF5F); the dot product, y·y' + x·x' summed first, then
/// z·z', stored as a float (0x004EAF7F); their quotient stored as a float (0x004EAF93), and each of its products with
/// `end - p` stored as a float (0x004EAFA1 to 0x004EAFB5), less `q - p` in single precision (`SUBPS`, 0x004EAFBE). The
/// squared distance is fy² + fx² plus the 0², stored as a float (0x004EAFDA). On the segment when 0 is at most the dot
/// product (0x004EAFDC to 0x004EAFE5) and the dot product at most the whole (`FCOMPP`, 0x004EAFE7 to 0x004EAFEE): a NaN is
/// off it.
pub(crate) fn foot_on_segment(q: Vec3, p: Vec3, end: Vec3) -> (bool, f32) {
    let (Vec3 { x: px, y: py, z: pz }, Vec3 { x: ex, y: ey, z: ez }, Vec3 { x: qx, y: qy, z: qz }) = (p, end, q);
    let [dx, dy, dz] = [ex - px, ey - py, ez - pz];
    let [wx, wy, wz] = [qx - px, qy - py, qz - pz];
    let wide = |a: f32, b: f32| f64::from(a) * f64::from(b);
    let whole = (wide(dy, dy) + wide(dx, dx)) as f32;
    let along = (wide(wy, dy) + wide(wx, dx) + wide(dz, wz)) as f32;
    let share = along / whole;
    let (fx, fy) = (share * dx - wx, share * dy - wy);
    let squared = (wide(fy, fy) + wide(fx, fx)) as f32;
    (along >= 0.0 && along <= whole, squared)
}

/// An object type's `OBJECT_TYPE_*` bit back to its kind, for `CreateObject`.
pub(super) fn kind_of(bit: i32) -> Option<ObjectType> {
    use ObjectType::*;
    [
        Module, Area, Store, Creature, Item, Trigger, Placeable, Waypoint, Sound, Party,
    ]
    .into_iter()
    .find(|k| k.bit() == bit)
}

impl Functions<'_> {
    /// `ScriptCommand::FilterOrGetObjectsInShape` (0x00670EB0): the objects of `among` (FilterObjectsInShape, the array
    /// given, in its order, repeats kept, whatever area each is in: the location's area is not asked) or, with none
    /// (GetObjectsInShape), of the location's area's list (+0x690, in its x order, [`crate::world::World::objects_by_x`];
    /// none where the location's area is no area, `GetAreaById` 0x00671040) that are in the shape. An id is kept when it
    /// names an object (`GetObjectById` 0x006710B5), active (slot 0x6C of +0x70, 0x006710CD, `CCObject::IsActive`
    /// 0x00699FA0: active with no deactivation pending, [`crate::world::state::object::Object::is_active`]), of the type mask
    /// (`IsOfTypeMask` 0x006710DE), with `exclude_dead` not dead (`ForScript_IsDead` 0x00695300, any object whose health
    /// is at or below 0: [`crate::world::World::is_dead`]), and in the shape ([`in_shape`], the object's personal space its
    /// slot 39, 0x9C).
    pub(crate) fn filter_or_get_objects_in_shape(
        &self,
        among: Option<Vec<u32>>,
        kind: i32,
        shape: i32,
        l: &Location,
        a: f32,
        b: f32,
        exclude_dead: bool,
    ) -> Vec<Value> {
        let mut ids = among.unwrap_or_else(|| match self.game.world.get(l.area) {
            Some(area) if area.kind == ObjectType::Area => self.game.world.objects_by_x(l.area),
            _ => Vec::new(),
        });
        ids.retain(|&id| {
            self.game.world.get(id).is_some_and(|o| {
                o.is_active()
                    && o.kind.bit() & kind != 0
                    && !(exclude_dead && self.game.world.is_dead(id))
                    && in_shape(
                        o.position,
                        crate::game::combat::attack::reach::space_of_target(self.game.world, self.game.tables(), id),
                        shape,
                        l,
                        a,
                        b,
                    )
            })
        });
        ids.into_iter().map(Value::Object).collect()
    }

    /// `GetClusterCenter` (0x00671980, DAOLib dev/script_commands/effect_access.md): the middle of the best cluster of
    /// the creator's enemies an ability's area would take. The candidates are what the area's creature tree meets in a
    /// sphere about the creator of its perception range (the float at +0x68 of the stats attribute, +0x7C4: the
    /// creature's `PrimaryRange`, DAOLib dev/COMBAT.md), in the walk's order (`creatures_near`, the tree the frame's
    /// rebuild left: the creatures in a room, alive and active then); a stealthed one is kept only within its
    /// [`STEALTH_RADIUS`] of the creator (0x00671C30). Each
    /// living hostile candidate seeds a cluster of the living candidates in order, each joining when within the radius
    /// of the seed and of the members already in, as the exe tests it: a member is held to the new one by the distance
    /// worked out when it was a seed itself (a member that was no seed, an ally, or one after this seed is not held to
    /// it, the seed's own distance standing in for the latter; a seed that took an earlier seed's distance to a candidate
    /// keeps 0 for it). The score is enemies less allies; a cluster with at
    /// least `size` enemies and a score of at least the best so far (the first best -1; ties to the later) is then
    /// refused when `Random(100) < allies * ally_fail` (wrapping). The location is the sum of the best cluster's members
    /// in the slots whose index is no ally member's candidate index, over its enemies' count (0/0 where it has none),
    /// orientation 0, in the creator's area; the default (area none) where there is none, or when the best was seeded by
    /// the first candidate (`cmp [best],0; jle` 0x00672043).
    pub(crate) fn cluster_center(&mut self, creator: u32, ability: i32, size: i32, ally_fail: i32) -> Location {
        let none = Location {
            area: OBJECT_INVALID,
            ..Location::default()
        };
        let Some(me) = self.game.world.get(creator) else {
            return none;
        };
        let Some(perception) = me.creature_data().map(|c| &c.perception) else {
            return none;
        };
        if self.game.world.get(me.area).is_none() {
            return none;
        }
        let (area, at) = (me.area, me.position);
        let range = match perception.range() {
            r if r > 0.0 => r,
            _ => crate::game::combat::perception::DEFAULT_RANGE,
        };
        let radius = ability_radius(self.game.tables, ability);
        // (id, position, hostile to the creator, dead now): what the tree's walk meets, those alive and active when it was
        // rebuilt (the query's flags), a stealthed one (+0x7F0) only within its StealthRadius of the creator (+0x7F4).
        // One killed since the rebuild is in the list, and held out of the clusters below as the exe holds it (slot 0x1D0).
        // The query is made with the mask of the creator's room (`GetRoomById` of its +0x150, +0x278, 0x00671BD2).
        let query = self
            .game
            .tables
            .and_then(|d| d.rooms_seen(self.game.world, creator))
            .unwrap_or(crate::world::rooms::RoomMask::ALL);
        let found: Vec<(u32, Vec3, bool, bool)> =
            crate::world::area::creature_tree::creatures_near(self.game.world, area, query, at, range)
                .into_iter()
                .filter_map(|id| self.game.world.get(id).map(|o| (id, o)))
                .filter(|&(_, o)| {
                    o.creature_data().is_none_or(|c| c.concealment.stealth_mode == 0)
                        || at.distance(o.position) <= STEALTH_RADIUS
                })
                .map(|(id, o)| {
                    let hostile = crate::game::combat::hostile_to(self.game.world, creator, id);
                    (id, o.position, hostile, self.game.world.creature_dead(id))
                })
                .collect();
        let n = found.len();
        // Each seed's distances to the candidates after it, kept as the exe keeps them (zero where never worked out).
        let mut seen = vec![vec![0.0f32; n]; n];
        let mut best: Option<(usize, i32, Vec<usize>, Vec<bool>)> = None;
        for (seed, s) in found.iter().enumerate() {
            if !s.2 || s.3 {
                continue;
            }
            let mut members: Vec<usize> = Vec::new();
            // The cluster's ally flags (its ByteArray, +0x10), set by candidate index (0x00671FC8).
            let mut ally = vec![false; n];
            let mut allies = 0;
            for (j, c) in found.iter().enumerate() {
                if j != seed && c.3 {
                    continue;
                }
                // An earlier seed's nonzero distance to this one is taken as it is and not written again here
                // (0x00671E27 jumps past the store at 0x00671E8B), so this seed's own entry for it stays 0.
                let d = match j {
                    j if j == seed => 0.0,
                    j if j < seed && seen[j][seed] != 0.0 => seen[j][seed],
                    j => {
                        let d = s.1.distance(c.1);
                        seen[seed][j] = d;
                        d
                    }
                };
                // Out when the radius is below it, or either is NaN (`TEST AH,0x1` at 0x00671E95).
                if d.is_nan() || radius.is_nan() || d > radius {
                    continue;
                }
                if d > 0.0
                    && members.iter().any(|&m| {
                        let held = if seed < m { s.1.distance(found[m].1) } else { seen[m][j] };
                        held > radius
                    })
                {
                    continue;
                }
                members.push(j);
                if !c.2 {
                    allies += 1;
                    ally[j] = true;
                }
            }
            let enemies = members.len() as i32 - allies;
            let score = enemies - allies;
            if enemies >= size && score >= best.as_ref().map_or(-1, |b| b.1) {
                // `IMUL` (0x0067200B): the product wraps.
                if self.random(100) < allies.wrapping_mul(ally_fail) {
                    continue;
                }
                best = Some((seed, score, members, ally));
            }
        }
        match best {
            Some((seed, _, members, ally)) if seed > 0 => {
                // The sum takes the member in slot k where the flag at index k is clear (0x00672085 reads the flags by
                // slot, though they were set by candidate index), and is divided by the enemies' count (0x006720C2).
                let sum = members
                    .iter()
                    .enumerate()
                    .filter(|&(k, _)| !ally[k])
                    .map(|(_, &m)| found[m].1)
                    .fold(Vec3::ZERO, |s, p| s + p);
                let n = (members.len() - ally.iter().filter(|&&a| a).count()) as f32;
                Location {
                    area,
                    position: Vec3::new(sum.x / n, sum.y / n, sum.z / n),
                    facing: 0.0,
                    orientation: None,
                }
            }
            _ => none,
        }
    }
}
