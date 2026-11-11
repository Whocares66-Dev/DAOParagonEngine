//! A script's message box (#146): what the gate leaves of the boxes asked for, the modes that show one, and the popup layer's
//! attributes (`ResetPopup` 0x00708C70). Moved from the app's ui/popup.rs (#392); its head says what was taken from where.

use crate::GameMode;

/// What the gate leaves of the boxes asked for: while one is up nothing, else the first, the one waiting (0x00606BD0). How many
/// it dropped.
pub fn gate<T>(asked: &mut Vec<T>, up: bool) -> usize {
    let keep = usize::from(!up);
    let dropped = asked.len().saturating_sub(keep);
    asked.truncate(keep);
    dropped
}

/// The modes that run `ShowPendingDialogBox` (0x0060BA80's callers).
pub fn shows_pending(mode: GameMode) -> bool {
    use GameMode::*;
    matches!(mode, Explore | Combat | Gui | Pregame | CharGen | Dead)
}

/// The modes the box needs no switch from (0x0060BAC1).
pub fn needs_gui_mode(mode: GameMode) -> bool {
    use GameMode::*;
    !matches!(mode, Gui | Pregame | CharGen | Dead)
}

/// The attributes `ResetPopup` (0x00708C70) sets, each with the value it gives.
pub const ATTRIBUTES: [(&str, &str); 23] = [
    ("DialogBoxText", ""),
    ("NumButtons", "0"),
    ("InputBox", "0"),
    ("InputText", ""),
    ("Filter", "0"),
    ("Checkbox", "0"),
    ("CheckboxText", ""),
    ("CheckboxControlledAttribute", ""),
    ("PickerList", ""),
    ("PickerDescriptions", ""),
    ("PickerDefault", "0"),
    ("PickerResult", "0"),
    ("Label0", ""),
    ("Callback0", ""),
    ("Label1", ""),
    ("Callback1", ""),
    ("Label2", ""),
    ("Callback2", ""),
    ("Label3", ""),
    ("Callback3", ""),
    ("ItemSplitAmount", "0"),
    ("ItemSplitMax", "0"),
    // The id's -1, as an unsigned attribute reads it (`Attribute<unsigned int, ObjectIDMemberLookup>`, its text and GetNumber).
    ("ItemStack", "4294967295"),
];

/// `ResetPopup` (0x00708C70): every attribute back to its first value.
pub fn reset_popup(written: &mut std::collections::HashMap<String, String>) {
    for (name, value) in ATTRIBUTES {
        written.insert(format!("GUIPopupLayer.{name}"), value.to_owned());
    }
}

/// What an attribute of the layer answers before anything writes it (the constructor 0x00709C30: strings empty, numbers 0, the
/// stack's id -1); none for a name it does not have.
pub fn unset(name: &str) -> Option<String> {
    ATTRIBUTES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, value)| (*value).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reset leaves nothing of an earlier box (0x00708C70), and the unwritten answers as it does.
    #[test]
    fn the_reset_clears_every_part_of_an_earlier_box() {
        let mut written = std::collections::HashMap::new();
        written.insert("GUIPopupLayer.CheckboxText".to_owned(), "Don't ask again".to_owned());
        written.insert("GUIPopupLayer.Checkbox".to_owned(), "1".to_owned());
        written.insert("GUIPopupLayer.ItemStack".to_owned(), "77".to_owned());
        reset_popup(&mut written);
        assert_eq!(written["GUIPopupLayer.CheckboxText"], "");
        assert_eq!(written["GUIPopupLayer.Checkbox"], "0");
        assert_eq!(written["GUIPopupLayer.ItemStack"], "4294967295");
        assert_eq!(unset("PickerDefault").as_deref(), Some("0"));
        assert_eq!(unset("CheckboxControlledAttribute").as_deref(), Some(""));
        assert_eq!(unset("NoSuch"), None);
    }

    #[test]
    fn a_second_box_is_dropped_and_none_comes_over_one_up() {
        let mut asked = vec![1, 2, 3];
        gate(&mut asked, false);
        assert_eq!(asked, [1]);
        gate(&mut asked, false);
        assert_eq!(asked, [1]);
        gate(&mut asked, true);
        assert!(asked.is_empty());
    }

    #[test]
    fn a_box_waits_for_a_mode_that_shows_it_and_switches_from_the_worlds() {
        for mode in [
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
            GameMode::PartyPicker,
        ] {
            assert!(!shows_pending(mode), "{mode:?}");
        }
        for mode in [GameMode::Explore, GameMode::Combat] {
            assert!(shows_pending(mode) && needs_gui_mode(mode), "{mode:?}");
        }
        for mode in [GameMode::Gui, GameMode::Pregame, GameMode::CharGen, GameMode::Dead] {
            assert!(shows_pending(mode) && !needs_gui_mode(mode), "{mode:?}");
        }
    }
}
