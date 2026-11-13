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

/// A waiting box taken to be shown by [`show_pending_dialog_box`].
#[derive(Debug, PartialEq, Eq)]
pub struct PendingShown<T> {
    /// The box, for the show (`ShowDialogBoxMessage`, sent at 0x0060BB2A).
    pub shown: T,
    /// The mode was none of those [`needs_gui_mode`] spares: the show switches to the GUI mode with PopupLayer its screen
    /// (`SetGameMode(3)` 0x0060BAEA, `GameModeGUI::SetScreen(0x1E)` 0x0060BB06).
    pub switch_to_gui: bool,
}

/// `GUI::DragonAgeGUISystem::ShowPendingDialogBox` (0x0060BA80): with a box waiting (+0x1F9) it is no longer waiting but up
/// (+0x1FA), and shown, switching to the GUI mode first from a mode that needs it; with none, nothing (false).
pub fn show_pending_dialog_box<T>(waiting: &mut Vec<T>, up: &mut bool, mode: GameMode) -> Option<PendingShown<T>> {
    if waiting.is_empty() {
        return None;
    }
    let shown = waiting.remove(0);
    *up = true;
    Some(PendingShown {
        shown,
        switch_to_gui: needs_gui_mode(mode),
    })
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

/// Whether the box's text resolves: the talk table has its string id (`LocString::Resolve` sets +0x25 only then), an
/// empty text included. `LocString::EnsureResolved` (0x004D1E90) answers that byte, resolving the string first unless
/// it already resolved (its byte +0, set with +0x25 and cleared with it, so a string that failed is looked up again:
/// the answer is a fresh lookup's). `string` is the talk table's lookup (`Talks::string`): `CTlkTable::GetString`
/// (0x004E4990) is handed the id as it is, unsigned, -1 like any other (0x004D1DB2), and no table means no string
/// (0x004D1D9A).
///
/// Left: the gender flag Resolve copies to the table before the lookup (0x004D1DA8) chooses the text's variant, not
/// whether the id is found; `Talks` orders its tables by the hero's gender instead.
pub fn resolves(id: i32, string: impl Fn(u32) -> Option<String>) -> bool {
    string(id as u32).is_some()
}

/// The message text the layer registers (`RegisterText<ScriptDialogResultMessage>` at 0x0070A988, under the layer's
/// GUIPopupLayer token), as the movie's buttons send it.
pub const SCRIPT_DIALOG_RESULT: &str = "GUIPopupLayer.ScriptDialogResult";

/// A ScriptDialogResult text's numbers (row, button, owner); none for any other text, which is not the layer's.
pub fn script_dialog_result(message: &str) -> Option<Vec<i64>> {
    let args = message.strip_prefix(SCRIPT_DIALOG_RESULT)?;
    Some(args.split_whitespace().filter_map(|a| a.parse().ok()).collect())
}

/// The message's first number (the box's row): read at +0x4 (`MOV ECX, [EDI + 0x4]` at 0x00709957).
const FIRST_FIELD: usize = 0x4;
/// The message's owner: read at +0xC as the event's object 0 (`MOV EAX, [EDI + 0xc]` at 0x0070993B).
const OWNER_FIELD: usize = 0xC;
/// The owner's place among the callback's numbers (`<row> <button> <owner>`, ShowPopup 0x00663810): its field's distance
/// from the row's, in the message's 4-byte fields.
pub const OWNER_ARG: usize = (OWNER_FIELD - FIRST_FIELD) / size_of::<i32>();

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTS: [&str; 14] = [
        "DialogBoxText",
        "InputText",
        "CheckboxText",
        "CheckboxControlledAttribute",
        "PickerList",
        "PickerDescriptions",
        "Label0",
        "Callback0",
        "Label1",
        "Callback1",
        "Label2",
        "Callback2",
        "Label3",
        "Callback3",
    ];
    const NUMBERS: [&str; 8] = [
        "NumButtons",
        "InputBox",
        "Checkbox",
        "PickerDefault",
        "PickerResult",
        "ItemSplitAmount",
        "ItemSplitMax",
        "Filter",
    ];

    /// A layer an earlier box filled: every attribute written with something.
    fn filled() -> std::collections::HashMap<String, String> {
        TEXTS
            .iter()
            .chain(NUMBERS.iter())
            .chain(["ItemStack"].iter())
            .map(|n| (format!("GUIPopupLayer.{n}"), "5".to_owned()))
            .collect()
    }

    /// 0x00708C97 on: every text attribute is emptied, whatever the earlier box left.
    #[test]
    fn the_reset_empties_every_text() {
        let mut written = filled();
        reset_popup(&mut written);
        for name in TEXTS {
            assert_eq!(written[&format!("GUIPopupLayer.{name}")], "", "{name}");
        }
    }

    /// 0x00708CE2 and the like, Filter last at 0x0070905E: every number but ItemStack is 0.
    #[test]
    fn the_reset_zeroes_every_number_but_the_stack() {
        let mut written = filled();
        reset_popup(&mut written);
        for name in NUMBERS {
            assert_eq!(written[&format!("GUIPopupLayer.{name}")], "0", "{name}");
        }
    }

    /// 0x0070904C: ItemStack is -1, read as an unsigned id.
    #[test]
    fn the_reset_sets_the_stack_to_no_object() {
        let mut written = filled();
        reset_popup(&mut written);
        assert_eq!(written["GUIPopupLayer.ItemStack"], u32::MAX.to_string());
    }

    /// The 23 attributes and no others: nothing else is made or touched.
    #[test]
    fn the_reset_writes_the_layers_attributes_only() {
        let mut written = std::collections::HashMap::new();
        written.insert("GUI.Other".to_owned(), "1".to_owned());
        reset_popup(&mut written);
        assert_eq!(written.len(), 24);
        assert_eq!(written["GUI.Other"], "1");
        let mut names: Vec<&str> = TEXTS.iter().chain(NUMBERS.iter()).copied().collect();
        names.push("ItemStack");
        for name in names {
            assert!(written.contains_key(&format!("GUIPopupLayer.{name}")), "{name}");
        }
        assert!(!written.contains_key("GUIPopupLayer.NoSuch"));
    }

    /// 0x00709CDD-0x00709FA6: the constructor makes every text attribute empty.
    #[test]
    fn a_new_layers_texts_are_empty() {
        for name in TEXTS {
            assert_eq!(unset(name).as_deref(), Some(""), "{name}");
        }
    }

    /// 0x00709D06-0x00709FDC: the constructor makes every number but ItemStack 0.
    #[test]
    fn a_new_layers_numbers_are_zero() {
        for name in NUMBERS {
            assert_eq!(unset(name).as_deref(), Some("0"), "{name}");
        }
    }

    /// 0x00709FEC: a new layer's ItemStack is -1, read as an unsigned id.
    #[test]
    fn a_new_layers_stack_is_no_object() {
        assert_eq!(unset("ItemStack"), Some(u32::MAX.to_string()));
    }

    /// 0x0070A070-0x0070A957: the 23 names, and no others, are the layer's.
    #[test]
    fn a_new_layer_has_its_23_attributes_only() {
        assert_eq!(ATTRIBUTES.len(), 23);
        for name in TEXTS.iter().chain(NUMBERS.iter()).chain(["ItemStack"].iter()) {
            assert!(unset(name).is_some(), "{name}");
        }
        for name in ["NoSuch", "PopupLayer", "ScriptDialogResult", "dialogboxtext", ""] {
            assert_eq!(unset(name), None, "{name}");
        }
    }

    /// The reset leaves the layer as the constructor (0x00709C30) does: an unwritten attribute reads what a reset one holds.
    #[test]
    fn an_unwritten_attribute_reads_as_a_reset_one() {
        let mut written = filled();
        reset_popup(&mut written);
        for (name, _) in ATTRIBUTES {
            assert_eq!(
                unset(name).as_deref(),
                Some(written[&format!("GUIPopupLayer.{name}")].as_str()),
                "{name}"
            );
        }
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

    /// 0x0060BAA7: with no box waiting nothing changes and the answer is false.
    #[test]
    fn with_no_box_waiting_nothing_is_shown() {
        let mut waiting: Vec<u32> = Vec::new();
        let mut up = false;
        assert_eq!(show_pending_dialog_box(&mut waiting, &mut up, GameMode::Explore), None);
        assert!(!up);
        assert!(waiting.is_empty());
    }

    /// 0x0060BAB5-0x0060BABB, 0x0060BB2A: the waiting box is no longer waiting, is up, and is the one shown.
    #[test]
    fn the_waiting_box_goes_up_and_is_shown() {
        let mut waiting = vec![7];
        let mut up = false;
        let shown = show_pending_dialog_box(&mut waiting, &mut up, GameMode::Gui).expect("shown");
        assert_eq!(shown.shown, 7);
        assert!(up);
        assert!(waiting.is_empty());
        // Shown once: a second call has nothing waiting.
        assert_eq!(show_pending_dialog_box(&mut waiting, &mut up, GameMode::Gui), None);
        assert!(up);
    }

    /// 0x0060BAD0-0x0060BB06: from explore and combat (and any mode but 3, 8, 11, 2) the show switches to the GUI mode.
    #[test]
    fn a_box_shown_from_the_world_switches_to_the_gui_mode() {
        for mode in [GameMode::Explore, GameMode::Combat, GameMode::Dialog, GameMode::Loading] {
            let mut up = false;
            let shown = show_pending_dialog_box(&mut vec![1], &mut up, mode).expect("shown");
            assert!(shown.switch_to_gui, "{mode:?}");
            assert!(up, "{mode:?}");
        }
    }

    /// 0x0060BAD3/D8/DD/E2: in the GUI, pregame, creation and dead modes there is no switch, and the box is still shown.
    #[test]
    fn a_box_shown_in_the_gui_pregame_creation_or_dead_mode_switches_nothing() {
        for mode in [GameMode::Gui, GameMode::Pregame, GameMode::CharGen, GameMode::Dead] {
            let mut up = false;
            let shown = show_pending_dialog_box(&mut vec![1], &mut up, mode).expect("shown");
            assert!(!shown.switch_to_gui, "{mode:?}");
            assert_eq!(shown.shown, 1);
            assert!(up, "{mode:?}");
        }
    }

    /// With the gate (0x00606BD0) before it: of several asked for, one waits and is shown; nothing comes over one up.
    #[test]
    fn of_several_asked_for_only_the_first_is_shown() {
        let mut waiting = vec![1, 2, 3];
        let mut up = false;
        gate(&mut waiting, up);
        assert_eq!(
            show_pending_dialog_box(&mut waiting, &mut up, GameMode::Explore).map(|s| s.shown),
            Some(1)
        );
        waiting.push(4);
        gate(&mut waiting, up);
        assert_eq!(show_pending_dialog_box(&mut waiting, &mut up, GameMode::Explore), None);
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

    /// A talk table with string 9 "Find the bandits.", string 8 an empty text and string 0x80000005 "High.", and no other.
    fn table(id: u32) -> Option<String> {
        match id {
            9 => Some("Find the bandits.".into()),
            8 => Some(String::new()),
            0x8000_0005 => Some("High.".into()),
            _ => None,
        }
    }

    /// `LocString::EnsureResolved` (0x004D1E90) answers byte +0x25, which `LocString::Resolve` 0x004D1D50 sets (0x004D1E3B)
    /// when `CTlkTable::GetString` finds the id.
    #[test]
    fn a_string_id_the_talk_table_has_resolves() {
        assert!(resolves(9, table));
    }

    /// Resolve sets +0x25 on the lookup alone (0x004D1DBA): an entry whose text is empty resolves (its length is
    /// `LocString::HasText`'s test, 0x004D1EE3, not this one).
    #[test]
    fn a_string_id_whose_text_is_empty_resolves() {
        assert!(resolves(8, table));
    }

    /// GetString fails (0x004D1DBA) and Resolve clears +0x25 (0x004D1E51): an id the talk table lacks does not resolve.
    #[test]
    fn a_string_id_the_talk_table_lacks_does_not_resolve() {
        assert!(!resolves(7, table));
    }

    /// The id goes to GetString as it is, unsigned (0x004D1DA3, 0x004D1DB2): -1 is looked up as 0xFFFFFFFF, which resolves
    /// only where a table has it, and an id with the high bit set that the table has resolves.
    #[test]
    fn the_string_id_is_looked_up_unsigned() {
        assert!(!resolves(-1, table));
        assert!(resolves(-1, |id| (id == u32::MAX).then(String::new)));
        assert!(resolves(0x8000_0005_u32 as i32, table));
    }

    /// 0x0070A988: the layer registers ScriptDialogResultMessage, so the button's text reaches its handler with its numbers;
    /// any other text is not the layer's.
    #[test]
    fn the_layer_takes_its_script_dialog_result_text() {
        let text = format!("{SCRIPT_DIALOG_RESULT} 1 2 -1");
        assert_eq!(script_dialog_result(&text), Some(vec![1, 2, -1]));
        assert_eq!(script_dialog_result("GUIPopupLayer.Other 1 2 -1"), None);
        assert_eq!(script_dialog_result("PopupLayer.ShowDialogBoxFromGame"), None);
    }
}
