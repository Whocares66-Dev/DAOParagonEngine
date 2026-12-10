//! script.ldf's `EVENT_TYPE_GIFT_ITEM`: the gift screen gives an item from the hero to a follower.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number (0x52).
pub const KIND: i32 = 82;

/// The gifted item (`SetObject(0, ..)`).
pub const ITEM: Object = Object::at(0);

/// `GameModeGUI::HandleMessage_GiftItemMessage` (0x00718210, 0x0071828C): creator the hero, target the follower,
/// object 0 the item.
pub fn gift(hero: u32, follower: u32, item: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = hero;
    e.target = follower;
    e.data.set(ITEM, item);
    e
}
