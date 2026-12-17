//! Plot action events raised by `ArmyControl`: `USE_PLOT_ACTION` (0x44) on bar click and the configured event id on
//! cooldown completion.

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// `HandleMessage_UsePlotActionMessage` (0x006FC480) event type `0x44`.
pub const USE: i32 = 0x44;

/// The plot action id (`SetInteger(0, ..)`).
pub const ACTION: Int = Int::at(0);

/// Part of `ArmyControl::HandleMessage_UsePlotActionMessage` (0x006FC480, 0x006FC535): creator the controlled creature,
/// target left invalid, int 0 the plot action id.
pub(crate) fn use_action(controlled: u32, id: i32) -> EventData {
    let mut e = EventData::from_creator(USE, controlled);
    e.data.set(ACTION, id);
    e
}

/// `ArmyControl::Update` cooldown completion (0x006FC941..0x006FCA11): `kind` the cooldown's configured event type,
/// creator the controlled creature, target left invalid (delivered to `c.target`), int 0 the plot action id.
pub fn cooldown_expired(kind: i32, controlled: u32, id: i32) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = controlled;
    e.data.set(ACTION, id);
    e
}
