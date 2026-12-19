//! Objects in a shape (a sphere, a cone, a rectangle) as the engine measures them, facing along a direction, and the
//! cluster of enemies an ability's area would take.

use crate::game::combat;
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::value::Value;
use crate::tables::{abi_base, persistent};
use crate::world::World;
use crate::world::area::creature_tree;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// script.ldf's `SHAPE_*`.
pub(super) const SHAPE_SPHERE: i32 = 1;
pub(super) const SHAPE_CONE: i32 = 2;

/// A creature's StealthRadius (+0x7F4): how near a stealthed creature has to be for `GetClusterCenter` to count it. The
/// constructor's value (`InitMembers` 0x006B4532, the float at 0x00AE7130), which the creature's load replaces with its
/// field of that name (`CCCreature::ReadFields` 0x006C0B19 and 0x006C0B36); no other code writes it, and no template of
/// the install carries the field. The creature's writer has no such field (read), so a loaded game's value is the
/// constructor's.
pub(super) const STEALTH_RADIUS: f32 = 3.0;

/// The radius of an ability's area (`GetClusterCenter`, effect_access.md): persistent.gda's (96)
/// Radius at its AOE_Idx where that is not 0, else its AOE_Param1; doubled for an AOE_Type of 1.
fn ability_radius(tables: &dyn Data, ability: i32) -> f32 {
    let index = abi_base::aoe_idx(tables, ability);
    let radius = if index != 0 {
        persistent::radius(tables, index)
    } else {
        abi_base::aoe_param1(tables, ability)
    };
    if abi_base::aoe_type(tables, ability) == Some(1) {
        radius * 2.0
    } else {
        radius
    }
}

/// The widest cone `Geometry::InCone2D` takes, in degrees: the float at 0x00AF14D0.
const CONE_WIDEST: f32 = 180.0;

/// The double at 0x00AE70F8 `Geometry::InCone2D` halves a cone's width by (0x004EB41A).
const CONE_HALF: f32 = 0.5;

/// The engine angle along a direction on the ground, -180 to 180: `Vector::ToAngle` 0x004EE570, atan2(-x, y).
fn facing_along(x: f32, y: f32) -> f32 {
    Vec3::new(x, y, 0.0).to_angle()
}

/// The facing apply (`ScriptBackend::SetFacing` 0x00655170) of SetFacing, SetFacingPosition and SetFacingObject
/// (0x006551D0, 0x006556B0, 0x00655790), for the direction `d` they made (posorient.md, "The facing apply"):
/// - an object not active (0x00699FA0) stores `d` as it is (`CCObject::SetOrientation` at 0x0065518B): a 3-D direction
///   keeps its tilt, a vertical one stays vertical;
/// - an active creature's movement controller is asked for `d` (`MovementController::SetDesiredFacing` 0x00A638B0,
///   called at 0x006551A8) and its orientation is left as it is: the controller keeps `d` on the ground as its desired
///   facing and, standing idle and free, goes to its standing turn (state 4), which its updates carry out over the
///   following frames (`TurnTowardMovement` 0x00A63B20) while the script goes on. The ask is kept on the creature
///   ([`combat::CreatureData::facing_asked`]) for the host's walker, whose controller makes the call at its next update
///   (`MovementController::set_desired_facing_once`, crate::ai::movement); a GetFacing in the same script still answers
///   the old facing, as the exe's does;
/// - any other active object takes the angle along it (`Vector::ToAngle`, then slot 0x78): a placeable turns to it
///   (`CCPlaceable::SetFacingAngle` 0x0074BB10; its turn's first step is taken here with no time, which with a turn
///   rate of 0 (every row but Ballista 2's) ends where the exe's next update does;
///   [`super::placeables::placeable_update_turn`] goes on each frame), anything else is set to it
///   (`CCObject::SetFacing(float)` 0x00699EB0), north for a vertical `d`.
///
/// Answers whether the object's orientation was written here, which the host is told as a placing; an active creature's
/// is not (its controller turns it).
pub(crate) fn apply_facing(world: &mut World, tables: &dyn Data, id: u32, d: Vec3) -> bool {
    let active = world
        .activity(id)
        .is_some_and(crate::world::state::activity::Activity::is_active);
    let Some(o) = world.get_mut(id) else { return false };
    if !active {
        if let Some(at) = world.place_mut(id) {
            at.orientation = d;
        }
        return true;
    }
    match o.kind {
        ObjectType::Creature => {
            if let Some(c) = world.creature_mut(id) {
                c.facing_asked = Some(d);
            }
            false
        }
        ObjectType::Placeable => {
            super::placeables::placeable_set_facing_angle(world, id, facing_along(d.x, d.y));
            super::placeables::placeable_update_turn(world, tables, id, 0.0);
            true
        }
        _ => {
            if let Some(at) = world.place_mut(id) {
                at.set_facing(facing_along(d.x, d.y));
            }
            true
        }
    }
}

/// Whether an object at `at` with personal space `space` is in a shape at a location (`FilterOrGetObjectsInShape`,
/// 0x00670EB0, its test at 0x00671101; DAOLib dev/script_commands/get_nearest.md, 8cc56dc): a sphere (0x004EB340, the
/// object's slot 39 its space) or a cone ([`in_cone_2d`] along the location's orientation vector); any other shape
/// holds nothing. Measured on the ground. Whether the object is active, of the type and (with bExcludeDead) living is
/// the caller's.
fn in_shape(at: Vec3, space: f32, shape: i32, l: &Location, a: f32, b: f32) -> bool {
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

/// `Geometry::InCone2D` (0x004EB3B0): whether a circle of `space` about `q` is in the cone from `apex` along
/// `orientation`, `angle` its whole width in degrees and `length` its reach. Refused for a width below 0, above
/// [`CONE_WIDEST`] or NaN (0x004EB3C9, 0x004EB3DD), and unless the circle is within `length` of the apex
/// (`crate::math::angle::within_radius_2d`, 0x004EB3F9). The bearing is `crate::math::angle::to_angle` of `orientation`
/// as given (0x004EB40A), the half width the width times [`CONE_HALF`] rounded to a float; the edges run `length` from
/// the apex ([`Vec3::from_angle`], each product with `length` rounded to a float, added to the apex in single precision:
/// `ADDPS`), the left at the half plus the bearing, the right at the bearing less the half, each angle rounded to a
/// float. In when the centre lies strictly on the inner side of both edges, each cross product worked on the x87 stack
/// (the right edge's first, 0x004EB4B6 to 0x004EB4F1; the left's at 0x004EB4F3 to 0x004EB517; a NaN is not in), else
/// when the circle meets the left edge, then the right ([`touches_edge`], 0x004EB531 and 0x004EB54B).
pub fn in_cone_2d(q: Vec3, space: f32, apex: Vec3, orientation: Vec3, angle: f32, length: f32) -> bool {
    if !(0.0..=CONE_WIDEST).contains(&angle) || !within(q, space, apex, length) {
        return false;
    }
    let p = apex;
    let heading = orientation.to_angle();
    let half = angle * CONE_HALF;
    let edge = |a: f32| p + Vec3::from_angle(a) * length;
    // The edges by get_nearest.md's names: Lft at the angle plus the half, Rgt minus.
    let (left, right) = (edge(half + heading), edge(heading - half));
    let inside_right = (q - right).xy().cross((p - right).xy());
    let inside_left = (q - p).xy().cross((left - p).xy());
    if inside_right > 0.0 && inside_left > 0.0 {
        return true;
    }
    touches_edge(p, left, q, space) || touches_edge(p, right, q, space)
}

/// `Geometry::SegmentMeetsCircle` (0x004EB240): whether a circle of `radius` at `q` touches the segment from `p` to
/// `end`, on the ground: either end strictly inside it, or the foot of `q` on the segment ([`foot_on_segment`]) at most
/// `radius` from it. All products round to 24 bits (0x00865D67), even the squared radius held as a double
/// at 0x004EB29D for the inclusive compare at 0x004EB30A. A NaN meets nothing.
pub(crate) fn touches_edge(p: Vec3, end: Vec3, q: Vec3, radius: f32) -> bool {
    let r2 = radius * radius;
    let squared = |e: Vec3| (e - q).xy().length_squared();
    if squared(p) < r2 || squared(end) < r2 {
        return true;
    }
    let (within, squared) = foot_on_segment(q, p, end);
    within && squared <= r2
}

/// `Geometry::FootOnSegment` (0x004EAF10): the foot of `q` on the line from `p` to `end`, as whether it lies on the
/// segment (ends included) and its squared distance from `q` on the ground. The differences `end - p` and `q - p` are
/// taken in single precision (`SUBPS`, 0x004EAF28 and 0x004EAF39). On the 24-bit x87 stack (0x00865D67): the
/// whole, dy² + dx² plus 0² (`FLDZ`, 0x004EAF48), stored as a float (0x004EAF5F); the dot product, y·y' + x·x' summed
/// first, then z·z', stored as a float (0x004EAF7F); their quotient stored as a float (0x004EAF93), and each of its
/// products with `end - p` stored as a float (0x004EAFA1 to 0x004EAFB5), less `q - p` in single precision (`SUBPS`,
/// 0x004EAFBE). The squared distance is fy² + fx² plus the 0², stored as a float (0x004EAFDA). On the segment when 0 is
/// at most the dot product (0x004EAFDC to 0x004EAFE5) and the dot product at most the whole (`FCOMPP`, 0x004EAFE7 to
/// 0x004EAFEE): a NaN is off it.
fn foot_on_segment(q: Vec3, p: Vec3, end: Vec3) -> (bool, f32) {
    let edge = end - p;
    let offset = q - p;
    let whole = edge.xy().length_squared();
    let along = offset.dot(edge);
    let squared = (edge.xy() * (along / whole) - offset.xy()).length_squared();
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

/// `ScriptCommand::FilterOrGetObjectsInShape` (0x00670EB0): the objects of `among` (FilterObjectsInShape, the array
/// given, in its order, repeats kept, whatever area each is in: the location's area is not asked) or, with none
/// (GetObjectsInShape), of the location's area's list (+0x690, in its x order, [`crate::world::World::objects_by_x`];
/// none where the location's area is no area, `GetAreaById` 0x00671040) that are in the shape. An id is kept when it
/// names an object (`GetObjectById` 0x006710B5), active (slot 0x6C of +0x70, 0x006710CD, `CCObject::IsActive`
/// 0x00699FA0: active with no deactivation pending, [`crate::world::state::activity::Activity::is_active`]), of the
/// type mask (`IsOfTypeMask` 0x006710DE), with `exclude_dead` not dead (`ForScript_IsDead` 0x00695300, any object whose
/// health is at or below 0: [`crate::world::World::is_dead`]), and in the shape ([`in_shape`], the object's personal
/// space its slot 39, 0x9C).
pub(crate) fn filter_or_get_objects_in_shape(
    world: &World,
    tables: &dyn Data,
    among: Option<Vec<u32>>,
    kind: i32,
    shape: i32,
    l: &Location,
    a: f32,
    b: f32,
    exclude_dead: bool,
) -> Vec<Value> {
    let mut ids = among.unwrap_or_else(|| match world.get(l.area) {
        Some(area) if area.kind == ObjectType::Area => world.objects_by_x(l.area),
        _ => Vec::new(),
    });
    ids.retain(|&id| {
        world.object(id).zip(world.place(id)).is_some_and(|(o, place)| {
            world
                .activity(id)
                .is_some_and(crate::world::state::activity::Activity::is_active)
                && o.kind.bit() & kind != 0
                && !(exclude_dead && world.is_dead(id))
                && in_shape(
                    place.position,
                    crate::game::combat::attack::reach::space_of_target(world, tables, id),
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
/// of the seed and the earlier hostile members that constrain the search. The score is enemies less allies.
/// Ties go to the later seed. Each qualifying group draws once for the chance of refusing the shot due to allies.
/// The chosen position is the mean of its enemies, with the default orientation.
pub(crate) fn cluster_center(
    world: &mut World,
    tables: &dyn Data,
    creator: u32,
    ability: i32,
    size: i32,
    ally_fail: i32,
) -> Location {
    // The result is a `CScriptLocation` as made (0x007ABD00): area none, both vectors zero; a found cluster writes its
    // area and position alone.
    let none = Location::empty();
    let (Some(_), Some(me_place)) = (world.get(creator), world.place(creator)) else {
        return none;
    };
    let Some(perception) = world.creature(creator).map(|c| &c.perception) else {
        return none;
    };
    if world.get(me_place.area).is_none() {
        return none;
    }
    let (area, at) = (me_place.area, me_place.position);
    let range = perception.range();
    let radius = ability_radius(tables, ability);
    // The tree contains creatures alive and active at rebuild. Skip those killed
    // since then (slot 0x1D0) and stealthed ones beyond their StealthRadius.
    // The query is made with the mask of the creator's room (`GetRoomById` of its +0x150, +0x278, 0x00671BD2).
    let query = tables.room_masks(world, creator).seen;
    let found: Vec<_> = creature_tree::creatures_near(world, area, query, at, range, tables)
        .into_iter()
        .filter_map(|id| {
            let position = world.place(id)?.position;
            if world.creature_dead(id)
                || (world.creature(id).is_some_and(|c| c.concealment.stealth_mode != 0)
                    && at.distance(position) > STEALTH_RADIUS)
            {
                return None;
            }
            Some((position, combat::hostile_to(world, creator, id)))
        })
        .collect();

    // Improvement over the exe. Index zero is a valid winning seed (0x00672043).
    // Sum enemies directly: vanilla writes ally flags by candidate index (0x00671FC8)
    // but reads them by compacted member index (0x00672085), so it can aim outside the group.
    let mut best = none;
    let mut best_score = -1;
    let mut earlier: Vec<Vec3> = Vec::new();
    for (seed, &(origin, hostile)) in found.iter().enumerate() {
        if !hostile {
            continue;
        }
        earlier.clear();
        let (mut enemies, mut allies) = (0i32, 0i32);
        let mut sum = Vec3::ZERO;
        for (j, &(position, enemy)) in found.iter().enumerate() {
            let d = if seed == j { 0.0 } else { origin.distance(position) };
            if d.is_nan() || radius.is_nan() || d > radius {
                continue;
            }
            // Only earlier hostile members can rule out a candidate (0x00671EAD).
            // Allies have no distance row, and later members retest their already
            // accepted distance to this seed. No pairwise distance table is needed.
            if d > 0.0 && earlier.iter().any(|&member| member.distance(position) > radius) {
                continue;
            }
            if enemy {
                if j < seed {
                    earlier.push(position);
                }
                enemies += 1;
                sum += position;
            } else {
                allies += 1;
            }
        }
        let score = enemies - allies;
        if enemies >= size && score >= best_score && world.random_below(100) >= allies.wrapping_mul(ally_fail) {
            best_score = score;
            let n = enemies as f32;
            best = Location {
                area,
                position: Vec3::new(sum.x / n, sum.y / n, sum.z / n),
                ..none
            };
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `FilterObjectsInShape` (0x00670EB0) looks up each ID via `GetObjectById`, rejecting non-`CCObject` entities
    /// (`Module`, `Area`, `Party`, `Map`, `MapPatch`) even when their position falls inside the shape and `mask == -1`.
    #[test]
    fn filter_objects_in_shape_rejects_non_ccobjects() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let area = world.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
        let map = world.add(ObjectType::Map, "map", "map", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "pin", "pin", map, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let loc = Location {
            area,
            position: Vec3::ZERO,
            ..Location::default()
        };

        let kept = filter_or_get_objects_in_shape(
            &world,
            &crate::game::NO_TABLES,
            Some(vec![module, area, party, map, pin, creature]),
            -1,
            SHAPE_SPHERE,
            &loc,
            10.0,
            0.0,
            false,
        );
        assert_eq!(kept, [Value::Object(creature)]);
    }
}
