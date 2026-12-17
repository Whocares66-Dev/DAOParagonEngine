//! Space, room visibility and stealth checks for perceived creatures.

use crate::game::combat::{self, hostile_to};
use crate::math::Vec3;
use crate::world::World;
use crate::world::properties::health_from_properties;
use crate::world::properties::set::CreatureProperties;
use crate::world::state::activity::Activity;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};

/// The eyes' height above a creature's position, for the line of sight (`FindPerceptionNewcomers` 0x006B8540, z + 1.8;
/// `IsStillPerceived` 0x006A8D60 the same).
pub const EYE_HEIGHT: f32 = 1.8;

/// `Math::Vector4f::Distance2D` (0x0067A000): the distance on the ground alone, x and y, that perception measures (its
/// z term is `FLDZ` squared, 0x0067A02D, so the 60 m is horizontal). The difference is taken in single precision
/// (`SUBPS`, 0x0067A015), the two squares summed on the x87 stack, where they are exact, and the sum stored as a float
/// (0x0067A033) before its square root (`_CIsqrt` 0x008E6240), itself stored as a float (0x0067A040).
pub fn distance_2d(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = (f64::from(a.x - b.x), f64::from(a.y - b.y));
    let sum = (dx * dx + dy * dy) as f32;
    f64::from(sum).sqrt() as f32
}

/// Why a perceived creature is no longer perceived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lost {
    /// Gone, elsewhere, unseen, dead, inactive, too far or out of sight.
    Out,
    /// Hostile and in stealth (the out byte, 0x006A8E79): the stealth check is armed again.
    Stealth,
}

/// The part of the IsStillPerceived gate shared by every target in this update.
pub(super) fn perception_origin<'a>(
    world: &'a World,
    perceiver: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Option<&'a Place> {
    let place = world.place(perceiver)?;
    (world.get(place.area).is_some() && view(world, perceiver, perceiver) && !world.creature_dead(perceiver))
        .then_some(place)
}

/// `CCCreature::IsStillPerceived` (0x006A8D60): the other creature must be active and alive in a visible
/// room of the same area, within the ground distance, and cannot be a stealthed hostile.
pub(super) fn still_perceived(
    world: &World,
    perceiver: u32,
    origin: &Place,
    other: u32,
    measure: f32,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Result<(), Lost> {
    let entity = world.entity_of(other).ok_or(Lost::Out)?;
    let ecs = world.ecs();
    let place = ecs.get::<Place>(entity).ok_or(Lost::Out)?;
    if !ecs
        .get::<Object>(entity)
        .is_some_and(|o| o.kind == ObjectType::Creature)
        || origin.area != place.area
        || !view(world, perceiver, other)
        || !ecs.get::<Activity>(entity).is_some_and(|a| a.active)
        || health_from_properties(ecs.get::<CreatureProperties>(entity)) <= 0
        || distance_2d(origin.position, place.position) >= measure
    {
        return Err(Lost::Out);
    }
    if ecs
        .get::<combat::CreatureData>(entity)
        .is_some_and(|o| o.concealment.stealth_mode != 0)
        && hostile_to(world, perceiver, other)
    {
        return Err(Lost::Stealth);
    }
    Ok(())
}

/// Part of `IsStillPerceived` (0x006A8D60): [`still_perceived`] measured by the perceiver's own range and in sight, as
/// `CCParty::CatchUpMembers` (0x006326C0, its call at 0x0063279B) asks it of a member and the controlled creature:
/// `view` as the update's, `ray` the eye-to-eye line of sight.
pub fn still_perceived_in_own_range(
    world: &World,
    perceiver: u32,
    other: u32,
    view: &dyn Fn(&World, u32, u32) -> bool,
    ray: &dyn Fn(&World, u32, u32) -> bool,
) -> bool {
    perception_origin(world, perceiver, view).is_some_and(|origin| {
        still_perceived(world, perceiver, origin, other, own_range(world, perceiver), view).is_ok()
            && ray(world, perceiver, other)
    })
}

/// A creature's own perception range: the stats' +0x68.
pub(super) fn own_range(world: &World, id: u32) -> f32 {
    world.creature(id).map_or(0.0, |o| o.perception.range())
}

/// A creature's stealth mode (+0x7F0) set.
pub(super) fn stealthed(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.concealment.stealth_mode != 0)
}
