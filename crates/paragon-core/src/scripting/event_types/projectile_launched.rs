//! script.ldf's `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED`: an ability's projectile leaves its caster, run at once with
//! `ability_core`.

use crate::game::data_arrays::{Int, Object, Vector};
use crate::math::Vec3;
use crate::scripting::events::EventData;

/// Its type number (0x5D).
pub const KIND: i32 = 93;

/// The record's ability (`SetInteger(0, ..)` at 0x006AFB16).
pub const ABILITY: Int = Int::at(0);
/// The caster, and no other object (`SetObject(0, ..)`).
pub const CASTER: Object = Object::at(0);
/// The record's vector (+0x10, `SetVector(0, ..)` at 0x006AFB25).
pub const AT: Vector = Vector::at(0);

/// Part of `CCCreature::RaiseProjectileLaunched` (0x006AFA40) (the event it delivers): creator the caster, object 0,
/// int 0, vector 0 (0x006AFB07). It sets no target field: the delivery (`CCObject::DeliverEventScript` 0x006985F0)
/// makes it the caster it runs on.
pub fn launch(caster: u32, ability: i32, at: Vec3) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = caster;
    e.data.set(CASTER, caster);
    e.data.set(ABILITY, ability);
    e.data.set(AT, at);
    e
}
