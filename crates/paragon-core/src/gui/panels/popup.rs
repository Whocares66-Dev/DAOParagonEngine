//! A script's message box (#146): the decision on a box asked for, the modes that show one, and the popup layer's
//! attributes (`ResetPopup` 0x00708C70). Moved from the app's ui/popup.rs (#392); its head says what was taken from
//! where.

mod callbacks;
mod layer;

pub use callbacks::{
    BUTTON_COLUMNS, OWNER_ARG, POPUPS_TABLE, gui_dialog_result, handle_message_gui_dialog_result_message,
    script_dialog_result, show_popup_buttons,
};
pub use layer::{ATTRIBUTES, PopupData, reset_popup_layer, show_popup_layer, unset};

use crate::gui::{GameMode, Interface, Popup};

impl Interface {
    /// `GUI::DragonAgeGUISystem::ShowPopup` (0x00606BD0), decided as the box is asked for: with no box waiting (+0x1F9)
    /// and none up (+0x1FA), a box whose first button's label (`PopupData` +0x28, `locs28[0]`:
    /// `LocString::EnsureResolved` on `[EDI + 0x28]` at 0x00606BEB) resolves (`resolves`) is the one waiting; any other
    /// is refused and dropped. `first_label` is that label's string id (a script's box its popups.gda row's Button1,
    /// ShowPopup 0x00663810; an engine box its one button's), `string` the talk table's lookup. Whether it was taken.
    ///
    /// Left: the layer's fill (`SetPopupData` and `Filter` 1, 0x00606C16 to 0x00606C2B) is the host's when it shows the
    /// box (nothing reads the layer before), and the popup scene's null test (0x00606C11): `Scene(0x1E)` is the GUI
    /// system's own popup layer, there whenever a box is asked for. The callers read no answer.
    pub fn show_popup(&mut self, popup: Popup, first_label: i32, string: impl Fn(u32) -> Option<String>) -> bool {
        if self.popup_pending.is_some() || self.popup_up || !resolves(first_label, string) {
            return false;
        }
        self.popup_pending = Some(popup);
        true
    }

    /// `GUI::DragonAgeGUISystem::ShowPendingDialogBox` (0x0060BA80): with a box waiting (+0x1F9) it is no longer
    /// waiting but up (+0x1FA), and shown, switching to the GUI mode first from a mode that needs it; with none,
    /// nothing (false).
    pub fn show_pending_dialog_box(&mut self, mode: GameMode) -> Option<PendingShown<Popup>> {
        let shown = self.popup_pending.take()?;
        self.popup_up = true;
        Some(PendingShown {
            shown,
            switch_to_gui: needs_gui_mode(mode),
        })
    }
}

/// The modes that run `ShowPendingDialogBox` (0x0060BA80's callers).
pub fn shows_pending(mode: GameMode) -> bool {
    use GameMode::*;
    matches!(mode, Explore | Combat | Gui | Pregame | CharGen | Dead)
}

/// The modes the box needs no switch from (0x0060BAC1).
fn needs_gui_mode(mode: GameMode) -> bool {
    use GameMode::*;
    !matches!(mode, Gui | Pregame | CharGen | Dead)
}

/// A waiting box taken to be shown by [`Interface::show_pending_dialog_box`].
#[derive(Debug, PartialEq, Eq)]
pub struct PendingShown<T> {
    /// The box, for the show (`ShowDialogBoxMessage`, sent at 0x0060BB2A).
    pub shown: T,
    /// The mode was none of those `needs_gui_mode` spares: the show switches to the GUI mode with PopupLayer its screen
    /// (`SetGameMode(3)` 0x0060BAEA, `GameModeGUI::SetScreen(0x1E)` 0x0060BB06).
    pub switch_to_gui: bool,
}

/// A box's buttons (`PopupData`'s four labels at +0x28 and four callbacks at +0xC8): the count stops at 4
/// (`CMP EBX, 0x4` at 0x007092A7).
const BUTTONS: usize = 4;

/// Whether a string resolves (the box's first button label, `ShowPopup` 0x00606BEB): the talk table has its string id
/// (`LocString::Resolve` sets +0x25 only then), an empty text included. `LocString::EnsureResolved` (0x004D1E90)
/// answers that byte, resolving the string first unless it already resolved (its byte +0, set with +0x25 and cleared
/// with it, so a string that failed is looked up again: the answer is a fresh lookup's). `string` is the talk table's
/// lookup (`Talks::string`): `CTlkTable::GetString` (0x004E4990) is handed the id as it is, unsigned, -1 like any other
/// (0x004D1DB2), and no table means no string (0x004D1D9A).
///
/// Left: the gender flag Resolve copies to the table before the lookup (0x004D1DA8) chooses the text's variant, not
/// whether the id is found; `Talks` orders its tables by the hero's gender instead.
pub fn resolves(id: i32, string: impl Fn(u32) -> Option<String>) -> bool {
    string(id as u32).is_some()
}

#[cfg(test)]
mod tests;
