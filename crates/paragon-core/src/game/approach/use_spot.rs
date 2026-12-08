use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::objects::door::DOOR_BASE_TYPE;
use crate::world::objects::placeable::Placeable;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};

/// The reach of `CCPlaceable::InMeleeReach` (slot 33, 0x0074D0A0): within this of the placeable's centre (the float 1.0
/// at 0x00B0F268, compared at 0x0074D109).
pub(super) const MELEE_REACH: f32 = 1.0;
/// The distance under which the walker is on the spot (the float at 0x00B1BC9C, 1e-6, compared at 0x0074D183).
pub(super) const ON_SPOT: f32 = 1e-6;

/// `CCPlaceable::InMeleeReach` (slot 33, 0x0074D0A0): the walker's 3D distance to the placeable's centre (x, y and z of
/// +0x120) within 1.0 (0x0074D109), or the spot no nearer to the centre than the walker is (0x0074D163: d2 not below
/// d1), or the walker on the spot (`Vector4f::Distance` 0x004519D0 under 1e-6, 0x0074D183, tested at 0x0074D191). d1
/// and d2 are 3D (the roots of x, y and z squared, 0x0074D0DC, the fourth lane not summed).
pub fn in_melee_reach(centre: Vec3, walker: Vec3, spot: Vec3) -> bool {
    let d1 = walker.distance(centre);
    d1 <= MELEE_REACH || spot.distance(centre) >= d1 || spot.distance(walker) < ON_SPOT
}

/// Slot 33's arrival of a use (0x0074D0A0, the later runs of ApproachMelee 0x007AA893): within 1.0 of the placeable's
/// centre, or no farther from it than the spot is, or on the spot ([`in_melee_reach`]). Only a placeable (the target's
/// slot 0x24 not null, 0x007AA89C) that is no door asks it on a later run (the object's byte +0x638 is not 1); a door's
/// walk, and one to an object that is no placeable, ends by the band alone. The door is the object's `base_type` state,
/// the byte +0x638 the host sets at the placeable's template load (`GetPlaceableBaseType` 0x0065EFC0,
/// `placeable_types.BaseType`).
pub(crate) fn use_arrived(world: &World, target: u32, here: Vec3, spot: Vec3) -> bool {
    let Some(entity) = world.entity_of(target) else {
        return false;
    };
    let Ok(entity_ref) = world.ecs().get_entity(entity) else {
        return false;
    };
    let (Some(o), Some(place)) = (entity_ref.get::<Object>(), entity_ref.get::<Place>()) else {
        return false;
    };
    if o.kind != ObjectType::Placeable {
        return false;
    }
    let is_door = entity_ref
        .get::<Placeable>()
        .and_then(|h| h.base_type)
        .is_some_and(|byte| (byte & 0xFF) == DOOR_BASE_TYPE);
    if is_door {
        return false;
    }
    in_melee_reach(place.position, here, spot)
}

/// The milliseconds between `ApproachMelee`'s re-asks of a use spot (its int 3, `PUSH 0x5dc` at 0x007AA71D, 0x007AA846,
/// 0x007AA8F6 and 0x007AA92D).
pub(crate) const USE_SPOT_RENEW_MS: i32 = 1500;

/// How far a use spot asked again must lie from the walk's (vector 1) to be its new goal, squared and flat: the float
/// 0.01 at 0x00AF7498, compared at 0x007AA994.
const USE_SPOT_MOVED_SQUARED: f32 = 0.01;

/// `ApproachMelee` (0x007AA560)'s later run toward an object that is no creature, whether the use spot is asked again
/// (0x007AA8DD..0x007AA92D): its int 3 (`renew_ms`) less the creature's update's milliseconds (`ObjectTimer` +8, read
/// at 0x007AA8EC) below 0 (`JNS` at 0x007AA8EF), or, else, the object moved from where the spot was last asked
/// (`moved`: [`super::goal_moved`] of vector 3 to vector 0, 0x007AA919). A re-ask sets int 3 back to 1500 (0x007AA92D);
/// otherwise it keeps what is left.
pub(crate) fn use_spot_due(renew_ms: &mut i32, ms: i32, moved: impl FnOnce() -> bool) -> bool {
    let left = renew_ms.wrapping_sub(ms);
    let due = left < 0 || moved();
    *renew_ms = if due { USE_SPOT_RENEW_MS } else { left };
    due
}

/// Whether a use spot asked again (`asked`) is the walk's new goal (0x007AA976..0x007AA9A2): the flat squared distance
/// from the walk's own (vector 1, `spot`; the differences floats, `SUBPS` at 0x007AA986) above 0.01
/// (`Vector3::LengthSquared2D` 0x004EADB0; a NaN is no move, `TEST AH, 0x41`).
pub(crate) fn use_spot_moved(spot: Vec2, asked: Vec2) -> bool {
    (spot - asked).length_squared() > USE_SPOT_MOVED_SQUARED
}
