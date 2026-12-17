//! Codex entry updated event (type 100), queued to the module by `Journal::UpdateCodexEntry`.

use crate::game::data_arrays::{Int, Text};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 100;

/// The entry's resref (`SetString(0, ..)`).
pub const RESREF: Text = Text::at(0);
/// Whether the entry was previously locked (`SetInteger(0, ..)`).
pub const WAS_LOCKED: Int = Int::at(0);
/// The entry's name string ref (`SetInteger(1, ..)`).
pub const NAME: Int = Int::at(1);
/// The update's text string ref (`SetInteger(2, ..)`).
pub const TEXT: Int = Int::at(2);

/// `Journal::UpdateCodexEntry` (0x006F42D0): creator the module, the target left invalid (`CScriptEvent::CScriptEvent`
/// 0x0069BAC0; the module is the queue's recipient, `AddEventDeltaTime`'s own argument), string 0 the resref, ints
/// 0..2 whether just unlocked, name strref, and text strref.
pub fn update_entry(module: u32, resref: String, was_locked: bool, name: u32, text: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = module;
    e.data.set(RESREF, resref);
    e.data.set(WAS_LOCKED, i32::from(was_locked));
    e.data.set(NAME, name as i32);
    e.data.set(TEXT, text as i32);
    e
}
