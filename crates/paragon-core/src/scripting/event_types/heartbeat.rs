//! script.ldf's `EVENT_TYPE_AOE_HEARTBEAT` as an area of effect raises it on its first update: later heartbeats are its
//! scripts' own (`DelayEvent`).

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 74;

/// The area of effect itself (`SetObject(0, ..)`).
pub const AREA_OF_EFFECT: Object = Object::at(0);
/// Its ability (+0x4D4, `SetInteger(0, ..)`).
pub const ABILITY: Int = Int::at(0);

/// `CCAreaOfEffectObject::Update` (0x007E4AF0), its first update: creator the area's creator (+0x4AC), object 0 itself,
/// int 0 its ability, no target field; run at once on its script (`CCObject::RunEventScript` 0x00698960).
pub fn first_update(creator: u32, area_of_effect: u32, ability: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creator;
    e.data.set(AREA_OF_EFFECT, area_of_effect);
    e.data.set(ABILITY, ability);
    e
}
