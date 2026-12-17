//! Codex entry updated event (type 100), queued to the module by `Journal::UpdateCodexEntry`.

use crate::game::data_arrays::{Int, Text};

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
