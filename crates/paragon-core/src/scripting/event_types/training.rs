//! Tutorial / training events sent to `genev_tutorial` (`TutorialControl::SendEvent` 0x00693290 and
//! `ForScript_SetTrainingMode` 0x00692E90).

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// `EVENT_TYPE_TRAINING_BEGIN` (0x423).
pub const BEGIN: i32 = 1059;

/// The active training mode id (`SetInteger(0, ..)`).
pub const MODE: Int = Int::at(0);

/// `ForScript_SetTrainingMode` (0x00692E90): `BEGIN`, no creator or target, int 0 `mode`.
pub fn begin(mode: i32) -> EventData {
    send(BEGIN, mode)
}

/// Part of `TutorialControl::SendEvent` (0x00693290): `kind`, no creator or target, int 0 `mode`.
pub fn send(kind: i32, mode: i32) -> EventData {
    let mut e = EventData::new(kind);
    e.data.set(MODE, mode);
    e
}
