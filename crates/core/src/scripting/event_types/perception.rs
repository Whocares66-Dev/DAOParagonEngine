//! script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`: a creature came into or went out of another's
//! perception, queued to the perceiver. One layout for both types.
//!
//! Left (filed for perception's own turn): the exe also sets flag 0 on DISAPPEAR (`CCCreature::UpdatePerception`
//! 0x006B89B0, `SetFlag(0, ..)`), which no constructor here sets.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// `EVENT_TYPE_PERCEPTION_APPEAR`.
pub const APPEAR: i32 = 25;
/// `EVENT_TYPE_PERCEPTION_DISAPPEAR`.
pub const DISAPPEAR: i32 = 26;

/// The creature perceived (`SetObject(0, ..)`).
pub const OTHER: Object = Object::at(0);
/// Whether the perceiver is hostile to it (`IsHostileTo` 0x006AFDAE, `SetInteger(0, ..)`).
pub const HOSTILE: Int = Int::at(0);
/// APPEAR's: the other's stealth mode (+0x7F0, `SetInteger(1, ..)`).
pub const STEALTHED: Int = Int::at(1);
/// APPEAR's: whether the hostility changed, its caller's (`SetInteger(2, ..)`).
pub const HOSTILITY_CHANGED: Int = Int::at(2);
/// APPEAR's: the party's Survival-4 announcement, its caller's (`SetInteger(3, ..)`).
pub const EVERY_UPDATE: Int = Int::at(3);

/// What an APPEAR says of the other.
pub struct Seen {
    pub hostile: bool,
    pub stealthed: bool,
    pub hostility_changed: bool,
    pub every_update: bool,
}

/// `CCCreature::SendPerceptionAppear` (0x006AFCF0): creator the perceiver, target field and object 0 the other, ints 0
/// to 3. Its fields and order are the existing code's, read again in perception's own turn.
pub fn appear(perceiver: u32, other: u32, seen: Seen) -> EventData {
    let mut e = EventData::new(APPEAR);
    e.creator = perceiver;
    e.target = other;
    e.data.set(OTHER, other);
    e.data.set(HOSTILE, i32::from(seen.hostile));
    e.data.set(STEALTHED, i32::from(seen.stealthed));
    e.data.set(HOSTILITY_CHANGED, i32::from(seen.hostility_changed));
    e.data.set(EVERY_UPDATE, i32::from(seen.every_update));
    e
}

/// `CCCreature::UpdatePerception` (0x006B89B0) for one perceived lost (the queue at 0x006B8BEA): creator the perceiver,
/// target field and object 0 the other, int 0. Its fields and order are the existing code's, read again in perception's
/// own turn.
pub fn disappear(perceiver: u32, other: u32, hostile: bool) -> EventData {
    let mut e = EventData::new(DISAPPEAR);
    e.creator = perceiver;
    e.target = other;
    e.data.set(OTHER, other);
    e.data.set(HOSTILE, i32::from(hostile));
    e
}
