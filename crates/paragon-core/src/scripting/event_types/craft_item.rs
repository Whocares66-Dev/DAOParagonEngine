//! script.ldf's `EVENT_TYPE_CRAFT_ITEM`: the crafting screen's Create was handled, delivered at once to the module.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number (0x66).
pub const KIND: i32 = 102;

/// The character the screen crafted for, the message's (`SetObject(0, ..)` at 0x007264B3 in
/// `GUI::GUICrafting::HandleMessage_CraftItemMessage` 0x00726430).
pub const CHARACTER: Object = Object::at(0);

/// `GUI::GUICrafting::HandleMessage_CraftItemMessage` (0x00726430, 0x0072649C..0x007264E2): object 0, then creator the
/// module; no target field (the module's handler sets none).
pub fn crafted(module: u32, character: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.data.set(CHARACTER, character);
    e.creator = module;
    e
}
