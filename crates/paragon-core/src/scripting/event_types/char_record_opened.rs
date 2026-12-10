//! script.ldf's `EVENT_TYPE_CHAR_RECORD_OPENED`: the character record shown or switched to another member.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number (0x5F).
pub const KIND: i32 = 0x5F;

/// The selected creature (`SetObject(0, ..)`, 0x0073C2B7).
pub const SELECTED: Object = Object::at(0);

/// `GUI::GUICharacterRecord::OnShow` (0x0073C1D0, 0x0073C2AD) and `SelectAdjacentCharacter` (0x0060F07D): creator and
/// target the module, object 0 the selected creature.
pub fn on_show(module: u32, selected: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = module;
    e.target = module;
    e.data.set(SELECTED, selected);
    e
}
