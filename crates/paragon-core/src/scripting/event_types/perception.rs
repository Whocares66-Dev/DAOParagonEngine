//! script.ldf's `EVENT_TYPE_PERCEPTION_APPEAR` and `_DISAPPEAR`: a creature came into or went out of another's
//! perception, queued to the perceiver (the queue entry's caller, `AIMaster::AddEventDeltaTime` 0x0064ACE0). Neither
//! names a creator: the event's +0x24 stays the constructor's -1 (0x0069BAC0), which `GetEventCreator` (0x006582A0)
//! answers. Both put the other in object 0 and the target field; APPEAR says the hostility in int 0, DISAPPEAR in
//! flag 0.

use crate::game::data_arrays::{Flag, Int, Object};
use crate::scripting::events::EventData;

/// `EVENT_TYPE_PERCEPTION_APPEAR`.
pub const APPEAR: i32 = 25;
/// `EVENT_TYPE_PERCEPTION_DISAPPEAR`.
pub const DISAPPEAR: i32 = 26;

/// The creature perceived (`SetObject(0, ..)`).
pub const OTHER: Object = Object::at(0);
/// APPEAR's: whether the perceiver is hostile to it (`IsHostileTo` 0x006A2B80 at 0x006AFDAE, `SetInteger(0, ..)` at
/// 0x006AFDB8).
pub const HOSTILE: Int = Int::at(0);
/// DISAPPEAR's: whether the perceiver is hostile to it as it lets it go (`IsHostileTo` at 0x006B8BCA, `SetFlag(0, ..)`
/// at 0x006B8BD4). DISAPPEAR sets no int.
pub const LOST_HOSTILE: Flag = Flag::at(0);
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

/// Part of `CCCreature::SendPerceptionAppear` (0x006AFCF0, 0x006AFD95..0x006AFDF7) (the event it raises): the target
/// field the other, ints 0 to 3, object 0 the other; no creator.
pub fn appear(other: u32, seen: Seen) -> EventData {
    let mut e = EventData::new(APPEAR);
    e.target = other;
    e.data.set(HOSTILE, i32::from(seen.hostile));
    e.data.set(STEALTHED, i32::from(seen.stealthed));
    e.data.set(HOSTILITY_CHANGED, i32::from(seen.hostility_changed));
    e.data.set(EVERY_UPDATE, i32::from(seen.every_update));
    e.data.set(OTHER, other);
    e
}

/// `CCCreature::UpdatePerception` (0x006B89B0) for one perceived lost (0x006B8BB8..0x006B8BD4, queued at 0x006B8BEA):
/// the target field and object 0 the other, flag 0 the hostility; no creator, no int.
pub fn disappear(other: u32, hostile: bool) -> EventData {
    let mut e = EventData::new(DISAPPEAR);
    e.target = other;
    e.data.set(OTHER, other);
    e.data.set(LOST_HOSTILE, i32::from(hostile));
    e
}
