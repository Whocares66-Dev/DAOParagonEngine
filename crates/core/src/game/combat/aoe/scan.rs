use super::AoeShape;
use super::regions::{enter_withheld, list_in, listed, queue_region_event};
use crate::math::Vec3;
use crate::world::state::object::ObjectType;
use crate::world::{World, area_index};

/// The top of the segment's share: the double 1.0 at 0x00ADE218 (`FCOM` at 0x004EEE5F).
const SHARE_MAX: f32 = 1.0;
/// The bottom of the segment's share: the double 0.0 at 0x00ADE210 (`FCOM` at 0x004EEE78).
const SHARE_MIN: f32 = 0.0;

/// The point of the segment from `a` to `b` nearest `p`: `Geometry::NearestPointOnSegment` (0x004EED50). `a` where the
/// two are equal in x, y and z (`Vector3::Equals` 0x004D4EB0, exact; a NaN is never equal), else `a` + t * (`b` - `a`)
/// with t = (`p` - `a`) . (`b` - `a`) / |`b` - `a`|², 0 where that length is 0 (the `FUCOM` at 0x004EEE1C; a NaN
/// divides), over 1 taken as 1 and under 0 as 0 (a NaN kept).
fn nearest_point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    if a == b {
        return a;
    }
    let (Vec3 { x: ax, y: ay, z: az }, Vec3 { x: bx, y: by, z: bz }, Vec3 { x: px, y: py, z: pz }) = (a, b, p);
    // b - a by SUBPS (0x004EEDC0).
    let (abx, aby, abz) = (bx - ax, by - ay, bz - az);
    let wide = |v: f32| f64::from(v);
    // Each square stored as a float (0x004EEDE8, 0x004EEDF6, 0x004EEE06), summed y² + x² then + z² on the x87 stack and
    // stored (0x004EEE12): the sums wider than a float, done in f64 here.
    let square = |v: f32| wide(v * v);
    let len2 = ((square(aby) + square(abx)) + square(abz)) as f32;
    let t = if len2 == 0.0 {
        len2
    } else {
        // p - a by SUBPS (0x004EEE31).
        let (apx, apy, apz) = (px - ax, py - ay, pz - az);
        // The products and sums kept on the x87 stack, the dot stored as a float (0x004EEE4F), then divided
        // (0x004EEE53).
        let dot = (wide(apy) * wide(aby) + wide(abx) * wide(apx) + wide(abz) * wide(apz)) as f32;
        dot / len2
    };
    // Over 1 taken as 1 (0x004EEE5F), under 0 as 0 (0x004EEE78); a NaN fails both compares and is kept, as clamp keeps
    // it.
    let t = t.clamp(SHARE_MIN, SHARE_MAX);
    // Each t * (b - a) stored as a float (0x004EEE9E-0x004EEEAE), added to `a` by ADDPS (0x004EEEB7).
    Vec3::new(ax + t * abx, ay + t * aby, az + t * abz)
}

/// What the enter and exit scan (0x007E5950) starts short of the least x by, beside the radius: the double at
/// 0x00AE70F8 (`FSUB` at 0x007E5A18).
const SCAN_MARGIN: f32 = 0.5;

/// The enter and exit scan (0x007E5950), run when an area of effect joins its area (0x007E63F9), moves (slot 31, +0x7C,
/// 0x007E64A0, which `CCObject::SetPosition` 0x00695540 calls with the centre it left) and is attached again
/// (0x007E5E46). Nothing for one in no area (`GetArea` slot 0xA0 null, 0x007E5977). It walks the area's list by x
/// (+0x690, [`crate::world::World::objects_by_x`]) from the first index whose x is not below the least x of the centres
/// less the radius and 0.5 (`FindObjectIndexByX` 0x0067CD00, [`crate::world::area_index::find_index_by_x`]; where it
/// finds none, every object below, the index stays the 0 it was set to at 0x007E59C7 and the whole list is walked), and
/// stops after an object, not inside, whose x is more than the radius past the greatest (0x007E5CB3). An object not
/// there, not active (slot 0x6C, 0x00699FA0) or dead is stepped past without that stop. Only an active creature (type
/// byte 6) not dead (ForScript_IsDead, asked of every object: `World::is_dead`) counts: [`area_of_effect_membership`].
/// Its two arguments are `from` (param_2: for a move the sphere's current centre, the move's slot pushing its own
/// +0x120) and `centre`, the override (param_3, tested against null at 0x007E597F: the centre it left; null for the
/// others, and then the object's own +0x120, `MOVAPS XMM0,[ESI+0x120]` at 0x007E5986, else `MOVAPS XMM0,[EDI]` at
/// 0x007E5981).
pub(crate) fn scan_area_of_effect(world: &mut World, aoe: u32, from: Option<Vec3>, centre: Option<Vec3>) {
    let Some((own, radius)) = world
        .aoe(aoe)
        .zip(world.place(aoe))
        .map(|(a, place)| (place.position, a.radius))
    else {
        return;
    };
    let Some(area) = world.area(aoe) else {
        return; // 0x007E5977
    };
    let centre = centre.unwrap_or(own);
    let (low, high) = from.map_or((centre.x, centre.x), |f| (f.x.min(centre.x), f.x.max(centre.x)));
    let list = world.objects_by_x(area);
    let x_of = |id: u32| world.place(id).map(|o| o.position.x);
    let start = area_index::find_index_by_x(&list, low - radius - SCAN_MARGIN, x_of).unwrap_or(0);
    for &id in &list[start..] {
        let Some(o) = world.get(id).filter(|o| o.kind.is_object()) else {
            continue;
        };
        if !world
            .activity(id)
            .is_some_and(crate::world::state::activity::Activity::is_active)
            || world.is_dead(id)
        {
            continue;
        }
        let creature = o.kind == ObjectType::Creature;
        let inside = creature && area_of_effect_membership(world, aoe, id, from, centre);
        // 0x007E5C95: the object's x read again, after its events were queued.
        if !inside && world.place(id).is_some_and(|o| o.position.x - high > radius) {
            return;
        }
    }
}

/// One creature's part of the scan (0x007E5950, 0x007E5B23–0x007E5D57): whether it is inside now. A sphere scanned with
/// a `from` first enters a creature not listed that the segment from `centre` to `from` passed within the radius of
/// while it is not within the radius of `from` (pushed and ENTER; then the test below takes it off with an EXIT,
/// 0x007E5B4D). The point the segment is measured to is the creature's position plus `centre` (read, 0x007E5B29 to
/// 0x007E5B56: the listing adds the two, where the nearest point to the creature would take its position alone), so it
/// finds one only near the origin or on a line through it: the exe's own reading, kept. Inside (a sphere: the 3D
/// distance to `from` within the radius, 0x007E5C17, or to the centre where there is no `from`, 0x007E5CBE; anything
/// else: slot 0x180, [`AoeData::contains`]) and not listed: pushed onto the creature's +0xBA8 (0x0076B540) and sent
/// ENTER unless withheld ([`enter_withheld`]). Outside and listed: taken off (0x004E9640) and sent EXIT. All queued.
fn area_of_effect_membership(world: &mut World, aoe: u32, creature: u32, from: Option<Vec3>, centre: Vec3) -> bool {
    let Some((a, place)) = world.aoe(aoe).zip(world.place(aoe)) else {
        return false;
    };
    let Some(at) = world.place(creature).map(|c| c.position) else {
        return false;
    };
    let mut was = listed(world, creature, aoe);
    let inside = if a.shape_kind() == AoeShape::Sphere {
        let radius = a.radius;
        let distance = at.distance(from.unwrap_or(centre));
        if let Some(from) = from
            && !was
            && at.distance(nearest_point_on_segment(centre, from, at + centre)) <= radius // 0x007E5B4D, 0x007E5B95
            && distance > radius
        // 0x007E5BC5
        {
            mark_membership(world, aoe, creature, true, true);
            was = true;
        }
        distance <= radius // 0x007E5C17 (`from`), 0x007E5CBE (null `from`)
    } else {
        a.contains(place.position, at)
    };
    if inside && !was {
        mark_membership(world, aoe, creature, true, !enter_withheld(world, creature));
    } else if !inside && was {
        mark_membership(world, aoe, creature, false, true);
    }
    inside
}

fn mark_membership(world: &mut World, aoe: u32, creature: u32, enter: bool, queue: bool) {
    list_in(world, creature, aoe, enter);
    if queue {
        queue_region_event(world, aoe, enter, creature);
    }
}
