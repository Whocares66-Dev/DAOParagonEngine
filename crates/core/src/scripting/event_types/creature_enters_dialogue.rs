//! script.ldf's `EVENT_TYPE_CREATURE_ENTERS_DIALOGUE`: a creature is taken into a conversation's scene, told to the
//! module from the creature and delivered at once.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number (0x56).
pub const KIND: i32 = 86;

/// The creature that enters (`SetObject(0, ..)` at 0x007F2568 and at 0x0068E7A8).
pub const CREATURE: Object = Object::at(0);

/// The conversation's two raise sites, one layout: `Conversation::BindObjectForScene` (0x007F2460, 0x007F254D..0x007F2581)
/// as a scene binds a creature, and `GameModeDialog::ShowLine` (0x0068E250, 0x0068E78D..0x0068E7C1) for a line with no
/// cut whose speaker is a creature. Each sets creator the creature, object 0 the creature, then the target field the
/// module.
pub fn participant(creature: u32, module: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(CREATURE, creature);
    e.target = module;
    e
}
