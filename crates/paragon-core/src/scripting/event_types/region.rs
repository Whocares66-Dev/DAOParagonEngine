//! script.ldf's `EVENT_TYPE_ENTER` and `EVENT_TYPE_EXIT` as an area of effect or a trigger raises them: a creature came
//! into or left the region, told to the region's own script. One layout for both types, from one exe function.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// `EVENT_TYPE_ENTER`.
pub const ENTER: i32 = 8;
/// `EVENT_TYPE_EXIT`.
pub const EXIT: i32 = 9;

/// An area of effect's ability, a trigger's 0 (`SetInteger(0, ..)`).
pub const ABILITY: Int = Int::at(0);
/// The area of effect or trigger (`SetObject(0, ..)`).
pub const REGION: Object = Object::at(0);

/// `CCObject::RaiseEnterOrExitEvent`, slot 96 (0x00698850, the area of effect's stub 0x007E4A30 and the trigger's
/// 0x00799850): `kind` ENTER or EXIT, creator the area of effect's creator (+0x4AC) or for a trigger the creature,
/// target field the creature, int 0, object 0, in that order.
pub fn region(kind: i32, creator: u32, creature: u32, ability: i32, region: u32) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = creator;
    e.target = creature;
    e.data.set(ABILITY, ability);
    e.data.set(REGION, region);
    e
}
