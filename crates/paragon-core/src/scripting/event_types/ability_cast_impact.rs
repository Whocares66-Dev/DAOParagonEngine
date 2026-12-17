//! script.ldf's `EVENT_TYPE_ABILITY_CAST_IMPACT`: a use's impact, from its cast record, to `ability_core`.

use crate::game::data_arrays::{Int, Object, ObjectsFrom, Vector};
use crate::math::Vec3;
use crate::scripting::events::EventData;

/// Its type number (0x1F).
pub const KIND: i32 = 31;

/// The record's ability (+0, `SetInteger(0, ..)`).
pub const ABILITY: Int = Int::at(0);
/// The record's result (+8, `SetInteger(1, ..)`).
pub const RESULT: Int = Int::at(1);
/// An animation's hit counter (+0xC, `SetInteger(2, ..)`, `CCCreature::RaiseAbilityImpact` 0x006AF430).
pub const HIT: Int = Int::at(2);
/// An animation's impact named by its event string: 1 unless the string begins with "Left" (0x006AF430, set only when
/// the string is not empty, 0x006AF539).
pub const NOT_LEFT: Int = Int::at(3);
/// The caster, or a projectile's receiver (`SetObject(0, ..)`).
pub const CASTER: Object = Object::at(0);
/// The record's item for an item ability, else none (`SetObject(1, ..)`, `SetItemObjectForAbility` 0x006A0DA0).
pub const ITEM: Object = Object::at(1);
/// The record's target (+4, `SetObject(2, ..)`). Object 2 has a second name, the projectile's: [`STRUCK`].
pub const TARGET: Object = Object::at(2);
/// The ids a projectile struck, from object 2, or with no hit list the record's target (`QueueAbilityCastImpact`
/// 0x007E71C0, 0x007E72BC..0x007E7311).
pub const STRUCK: ObjectsFrom = ObjectsFrom::at(2);
/// The record's vector (+0x10), or where a projectile is (+0x120) (`SetVector(0, ..)`).
pub const AT: Vector = Vector::at(0);
/// A projectile model's Y axis, the flight's direction (`Quaternion::GetYAxis` 0x004CBD30, `SetVector(1, ..)`,
/// 0x007E71C0).
pub const HEADING: Vector = Vector::at(1);

/// What a use's record gives its impact.
pub struct Cast {
    pub caster: u32,
    pub item: u32,
    pub target: u32,
    pub ability: i32,
    pub result: i32,
    pub at: Vec3,
}

/// Part of `CSSubActionHandler::UseAbility` (0x007A7440, 0x007A76AB..0x007A7746): sub-action 8's direct impact event,
/// creator the caster, objects 0 to 2, ints 0 and 1, vector 0. The target field is left at the constructor's -1
/// (0x0069BAC0).
pub fn direct(cast: Cast) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = cast.caster;
    e.data.set(CASTER, cast.caster);
    e.data.set(ITEM, cast.item);
    e.data.set(TARGET, cast.target);
    e.data.set(ABILITY, cast.ability);
    e.data.set(RESULT, cast.result);
    e.data.set(AT, cast.at);
    e
}

/// The optional fourth integer of an animation hit (0x006AF539).
pub(crate) fn not_left(text: &str) -> Option<i32> {
    (!text.is_empty()).then(|| i32::from(!text.starts_with("Left")))
}

/// `CCCreature::RaiseAbilityImpact` (0x006AF430), an animation's impact: creator the creature; objects 0 to 2; the
/// target field the record's target; ints 0 to 2, int 3 where the event's string gives one; vector 0 (0x006AF4DA..
/// 0x006AF5C6).
pub fn animation(cast: Cast, hit: i32, not_left: Option<i32>) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = cast.caster;
    e.data.set(CASTER, cast.caster);
    e.data.set(ITEM, cast.item);
    e.data.set(TARGET, cast.target);
    e.target = cast.target;
    e.data.set(ABILITY, cast.ability);
    e.data.set(RESULT, cast.result);
    e.data.set(HIT, hit);
    if let Some(not_left) = not_left {
        e.data.set(NOT_LEFT, not_left);
    }
    e.data.set(AT, cast.at);
    e
}

/// Part of `CProjectile::QueueAbilityCastImpact` (0x007E71C0) (the event it queues): an ability projectile's, creator
/// `creator` (the projectile's own id, 0x007E722D), the target field left -1; object 0 the receiver and 1 the item
/// (0x007E7230, 0x007E7240), ints 0 and 1 (0x007E726A..0x007E727E), vectors 0 and 1, then the ids struck from object 2.
pub fn projectile(
    creator: u32,
    receiver: u32,
    item: u32,
    struck: &[u32],
    ability: i32,
    result: i32,
    at: Vec3,
    heading: Vec3,
) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creator;
    e.data.set(CASTER, receiver);
    e.data.set(ITEM, item);
    e.data.set(ABILITY, ability);
    e.data.set(RESULT, result);
    e.data.set(AT, at);
    e.data.set(HEADING, heading);
    e.data.set(STRUCK, struck.to_vec());
    e
}
