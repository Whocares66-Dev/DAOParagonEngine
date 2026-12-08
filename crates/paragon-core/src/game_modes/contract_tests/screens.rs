//! The game modes' requirements: the screens the host shows over the script world, a file a screen: the party picker
//! (`GameModePartyPicker`, mode 12) and the death screen with the script box (`GameModeDead`, mode 2; `GUIDeath`; the
//! popup layer). A test sends the screen its message as the host does and reads the picker's choice, the events the
//! module is queued or given, the portraits the interface is asked to render, and what the host is told to show.
//!
//! Every test's world is the root's [`picker_world`]: [`world`] with the pool the cases name. The components: the party
//! picker (`GameModePartyPicker`), the death screen (`GUIDeath`, with `GameModeDead`'s handlers) and the popup layer
//! (`GUIPopupLayer`).
//!
//! Its open items are the root's 11 and 12.

use super::*;
use crate::game::party::membership::{ACTIVE, AVAILABLE, LOCKED_ACTIVE, SUSPENDED, UNAVAILABLE};

mod death;
mod picker;
