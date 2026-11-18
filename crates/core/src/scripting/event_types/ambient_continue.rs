//! events_h's `EVENT_TYPE_AMBIENT_CONTINUE`: a creature's ambient behaviour is told to go on, a party member being near
//! or a conversation letting it go, run at once on its script.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number (0x402).
pub const KIND: i32 = 1026;

/// The party member found within range (`SetObject(0, ..)` at 0x006BE6B8).
pub const MEMBER: Object = Object::at(0);
/// The creature itself, a conversation's release (`SetObject(0, ..)` at 0x007F2780).
pub const RELEASED: Object = Object::at(0);

/// `CCCreature::Update` (0x006BE4B0), its ambient clock (0x006BE69B..0x006BE6C5): creator the creature, object 0 the
/// member, then the target field the creature.
pub fn party_near(creature: u32, member: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(MEMBER, member);
    e.target = creature;
    e
}

/// `Conversation::SendAmbientContinue` (0x007F26F0, 0x007F2765..0x007F2791), at a conversation's or a staged scene's
/// release of the creature: creator the creature, object 0 the creature, then the target field the creature.
pub fn released(creature: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(RELEASED, creature);
    e.target = creature;
    e
}
