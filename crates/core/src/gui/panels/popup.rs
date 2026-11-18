//! A script's message box (#146): what the gate leaves of the boxes asked for, the modes that show one, and the popup layer's
//! attributes (`ResetPopup` 0x00708C70). Moved from the app's ui/popup.rs (#392); its head says what was taken from where.

use crate::gui::GameMode;
use crate::gui::Popup;
use crate::gui::load_slot::GUI_DIALOG_RESULT;
use crate::gui::tree::Tree;

/// What the gate leaves of the boxes asked for: while one is up nothing, else the first, the one waiting (0x00606BD0). How many
/// it dropped.
pub fn gate<T>(asked: &mut Vec<T>, up: bool) -> usize {
    let keep = usize::from(!up);
    let dropped = asked.len().saturating_sub(keep);
    asked.truncate(keep);
    dropped
}

/// `GUI::DragonAgeGUISystem::ShowPopup` (0x00606BD0) over the boxes asked for since the last pass, in the order asked:
/// a box whose text does not resolve ([`resolves`], 0x00606BEE) is refused and never waits, then of the rest the first
/// waits (+0x1F9) unless one is up (+0x1FA) and every other is refused ([`gate`]). `string` is the talk table's lookup.
/// How many it refused.
///
/// Left: the popup scene's null test (0x00606C11): `Scene(0x1E)` is the GUI system's own popup layer, there whenever a
/// box is asked for, as the tree's `GUIPopupLayer` is. And the bool answer (0x00606C2F): `ScriptCommand::SHOWPOPUP`
/// (0x00663810) and the engine's own boxes (`LoadGameFromSlot`, `LoadModule`, `GameModePregame::Enter`) queue theirs and
/// read no answer.
pub fn show_popup(asked: &mut Vec<Popup>, up: bool, string: impl Fn(u32) -> Option<String>) -> usize {
    let before = asked.len();
    asked.retain(|p| resolves(p.message, &string));
    gate(asked, up);
    before - asked.len()
}

/// What an accepted box writes to the layer's `Filter` (+0x130): 1, whatever the box (`PUSH EBX` with BL 1, 0x00606C2A).
pub const POPUP_FILTER: &str = "1";

/// ShowPopup's fill of the layer for the box it takes: `SetPopupData` (0x00606C16, [`set_popup_data`]), then `Filter` set
/// to [`POPUP_FILTER`] (0x00606C2B).
pub fn show_popup_layer(written: &mut std::collections::HashMap<String, String>, data: &PopupData) {
    set_popup_data(written, data);
    written.insert("GUIPopupLayer.Filter".into(), POPUP_FILTER.into());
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

/// A box's buttons (`PopupData`'s four labels at +0x28 and four callbacks at +0xC8): the count stops at 4
/// (`CMP EBX, 0x4` at 0x007092A7).
pub const BUTTONS: usize = 4;

/// What a box fills the layer with (`PopupData`, its texts resolved): the message (+0x0), the buttons' labels (+0x28 on,
/// 0x28 apart) and callbacks (+0xC8 on, 0x1C apart), whether it has an input field (+0x138) and the field's text (+0x13C).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PopupData {
    pub message: String,
    pub labels: [String; BUTTONS],
    pub callbacks: [String; BUTTONS],
    pub input: bool,
    pub input_text: String,
}

/// `GUI::GUIPopupLayer::SetPopupData` (0x00709280): the layer reset ([`reset_popup`]), then `NumButtons` the labels before
/// the first empty one, and the message, all four labels and callbacks (an empty one's too, past the count), `InputBox`
/// and `InputText` written from the box.
pub fn set_popup_data(written: &mut std::collections::HashMap<String, String>, data: &PopupData) {
    reset_popup(written);
    let buttons = data.labels.iter().take_while(|l| !l.is_empty()).count();
    let mut set = |name: &str, value: String| {
        written.insert(format!("GUIPopupLayer.{name}"), value);
    };
    set("NumButtons", buttons.to_string());
    set("DialogBoxText", data.message.clone());
    for (i, label) in data.labels.iter().enumerate() {
        set(&format!("Label{i}"), label.clone());
    }
    for (i, callback) in data.callbacks.iter().enumerate() {
        set(&format!("Callback{i}"), callback.clone());
    }
    set("InputBox", u8::from(data.input).to_string());
    set("InputText", data.input_text.clone());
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

/// A script box's button columns in its popups.gda row, in order: Button1 to Button4 (their hashes 0x335F4422,
/// 0x187217E1, 0x016926A0 and 0x4E28B067 pushed at 0x00663946, 0x00663972, 0x0066399D and 0x006639C8).
pub const BUTTON_COLUMNS: [&str; BUTTONS] = ["Button1", "Button2", "Button3", "Button4"];

/// The buttons of a script's box, as `ScriptCommand::SHOWPOPUP` (0x00663810) fills its `PopupData`: each label is
/// `label` of its column of the row ([`BUTTON_COLUMNS`], the table's slot +0x28 at 0x00663952..0x006639D0), and button
/// `i` (1 to 4) sends `GUIPopupLayer.ScriptDialogResult <row> <i> <owner>` (the format at 0xB07FD8, its arguments pushed
/// at 0x00663A0B..0x00663A10), the owner's id written by `%d`, so OBJECT_INVALID is -1.
///
/// Left: the callbacks are written only when all four cell reads succeed (`AND BL, AL` at 0x0066397C, 0x006639A7 and
/// 0x006639D2, `JZ` at 0x006639E7), and a read that fails leaves the id of the read before it in the out value (zeroed
/// once, at 0x0066394E). A read fails only for a row popups.gda lacks, whose box has no label and so no button to send
/// a callback (`set_popup_data` counts the labels); the rows scripts ask for are the table's.
pub fn show_popup_buttons(
    kind: i32,
    owner: u32,
    label: impl Fn(&str) -> String,
) -> ([String; BUTTONS], [String; BUTTONS]) {
    let labels = BUTTON_COLUMNS.map(label);
    let callbacks = std::array::from_fn(|i| format!("{SCRIPT_DIALOG_RESULT} {kind} {} {}", i + 1, owner as i32));
    (labels, callbacks)
}

/// A ScriptDialogResult text's numbers (row, button, owner); none for any other text, which is not the layer's.
pub fn script_dialog_result(message: &str) -> Option<Vec<i64>> {
    let args = message.strip_prefix(SCRIPT_DIALOG_RESULT)?;
    Some(args.split_whitespace().filter_map(|a| a.parse().ok()).collect())
}

/// The answer a `CClientExoApp.GUIDialogResult` text gives `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30;
/// the message's +0x4, read at 0x005DAABE): its first number, 0 where it has none (the button of `LoadModule`'s missing
/// module box sends the text bare, [`GUI_DIALOG_RESULT`]); none for any other text.
pub fn gui_dialog_result(message: &str) -> Option<i64> {
    let args = message.strip_prefix(GUI_DIALOG_RESULT)?;
    if !args.is_empty() && !args.starts_with(' ') {
        return None;
    }
    let answer = args.split_whitespace().next().and_then(|a| a.parse().ok());
    Some(answer.unwrap_or(0))
}

/// The answers `HandleMessage_GUIDialogResultMessage` (0x005DAA30) acts on besides closing the box, each the add-in
/// prompts' (`SUB EAX, 1` thrice from 0x005DAAC1; any other answer goes straight to 0x005DAD29): 1 enables the add-ins
/// listed and loads the save, 2 asks again with the add-ins box (TLK 0x62A52), 3 loads it as it is.
pub const ADD_IN_ANSWERS: std::ops::RangeInclusive<i64> = 1..=3;

/// `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30): the box is closed first, whatever the answer
/// (`DialogBoxClosedMessage` sent to the GUI system at 0x005DAA9F). The answers 1 to 3 ([`ADD_IN_ANSWERS`]) are the add-in
/// prompts' (enable the listed add-ins and load the save, ask again with the add-ins box, load it as it is): those boxes are
/// `LoadModule`'s unauthorized add-in box (TLK 0x6311E) and this handler's own, which Paragon does not raise, its add-ins
/// being the app's PARAGON_ADDINS (the ledger's note on 0x005DAA30), so the answer says whether it was one of theirs, for the
/// host to log. Any other answer, the missing module box's 0 among them, then reaches 0x005DAD29: in the pregame (mode 8) the
/// start menu (scene 0x12) is shown where it is not. That step is not taken here: Paragon's popup layer shows a box only in a
/// game (the app's ui/popup.rs `show`, the front end 2), never over the start menu, so the box this closes was never up in
/// the pregame.
pub fn handle_message_gui_dialog_result_message(tree: &mut Tree, world: &mut crate::world::World, answer: i64) -> bool {
    tree.handle_message_dialog_box_closed_message(world);
    ADD_IN_ANSWERS.contains(&answer)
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

    /// A box with the given labels, its callbacks named after their place.
    fn boxed(labels: [&str; BUTTONS]) -> PopupData {
        PopupData {
            message: "Leave?".into(),
            labels: labels.map(String::from),
            callbacks: ["c0", "c1", "c2", "c3"].map(String::from),
            input: false,
            input_text: String::new(),
        }
    }

    fn get<'a>(written: &'a std::collections::HashMap<String, String>, name: &str) -> &'a str {
        &written[&format!("GUIPopupLayer.{name}")]
    }

    /// 0x00709286: ResetPopup first, so what the box does not set is back to its reset value.
    #[test]
    fn setting_a_box_resets_what_it_does_not_set() {
        let mut written = filled();
        set_popup_data(&mut written, &boxed(["Yes", "", "", ""]));
        for (name, value) in ATTRIBUTES {
            if ["DialogBoxText", "NumButtons", "InputBox", "InputText"].contains(&name)
                || name.starts_with("Label")
                || name.starts_with("Callback")
            {
                continue;
            }
            assert_eq!(get(&written, name), value, "{name}");
        }
    }

    /// 0x0070929F: the count ends at the first label without text.
    #[test]
    fn the_buttons_counted_end_at_the_first_empty_label() {
        let mut written = std::collections::HashMap::new();
        set_popup_data(&mut written, &boxed(["Yes", "No", "", "Maybe"]));
        assert_eq!(get(&written, "NumButtons"), "2");
    }

    /// 0x007092A7: the count stops at four.
    #[test]
    fn four_labels_count_four_buttons() {
        let mut written = std::collections::HashMap::new();
        set_popup_data(&mut written, &boxed(["a", "b", "c", "d"]));
        assert_eq!(get(&written, "NumButtons"), BUTTONS.to_string());
    }

    /// 0x0070929F before the first increment: an empty first label counts none.
    #[test]
    fn an_empty_first_label_counts_no_buttons() {
        let mut written = filled();
        set_popup_data(&mut written, &boxed(["", "No", "Maybe", "Later"]));
        assert_eq!(get(&written, "NumButtons"), "0");
    }

    /// 0x007092D9: DialogBoxText is the box's message.
    #[test]
    fn the_message_is_the_dialog_box_text() {
        let mut written = filled();
        set_popup_data(&mut written, &boxed(["Yes", "", "", ""]));
        assert_eq!(get(&written, "DialogBoxText"), "Leave?");
    }

    /// 0x007092F7-0x00709354: all four labels are written, one past the count too.
    #[test]
    fn every_label_is_written_past_the_count() {
        let mut written = filled();
        set_popup_data(&mut written, &boxed(["Yes", "No", "", "Maybe"]));
        assert_eq!(get(&written, "Label0"), "Yes");
        assert_eq!(get(&written, "Label1"), "No");
        assert_eq!(get(&written, "Label2"), "");
        assert_eq!(get(&written, "Label3"), "Maybe");
    }

    /// 0x0070936C-0x007093B4: all four callbacks are written whatever the count.
    #[test]
    fn every_callback_is_written_whatever_the_count() {
        let mut written = filled();
        set_popup_data(&mut written, &boxed(["Yes", "", "", ""]));
        for i in 0..BUTTONS {
            assert_eq!(get(&written, &format!("Callback{i}")), format!("c{i}"));
        }
    }

    /// 0x007093B6: InputBox is the box's flag, 0 or 1.
    #[test]
    fn the_input_flag_is_the_input_box() {
        let mut written = std::collections::HashMap::new();
        let mut data = boxed(["Yes", "", "", ""]);
        data.input = true;
        set_popup_data(&mut written, &data);
        assert_eq!(get(&written, "InputBox"), "1");
        data.input = false;
        set_popup_data(&mut written, &data);
        assert_eq!(get(&written, "InputBox"), "0");
    }

    /// 0x007093EA: InputText is the box's input text.
    #[test]
    fn the_input_text_is_written() {
        let mut written = filled();
        let mut data = boxed(["Yes", "", "", ""]);
        data.input_text = "Alistair".into();
        set_popup_data(&mut written, &data);
        assert_eq!(get(&written, "InputText"), "Alistair");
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

    /// A script's box of row `kind` with the message `message`.
    fn asked(message: i32, kind: i32) -> Popup {
        Popup {
            message,
            kind,
            owner: crate::scripting::value::OBJECT_INVALID,
            input: false,
            default_input: 0,
            notice: None,
            argument: None,
        }
    }

    fn kinds(asked: &[Popup]) -> Vec<i32> {
        asked.iter().map(|p| p.kind).collect()
    }

    /// 0x00606BD6/0x00606BDC: with a box waiting (+0x1F9) a second is refused; the first stays the one waiting.
    #[test]
    fn show_popup_0x00606bd0_refuses_a_box_while_one_waits() {
        let mut waiting = vec![asked(9, 1)];
        assert_eq!(show_popup(&mut waiting, false, table), 0);
        waiting.push(asked(9, 2));
        waiting.push(asked(9, 3));
        assert_eq!(show_popup(&mut waiting, false, table), 2);
        assert_eq!(kinds(&waiting), [1]);
    }

    /// 0x00606BDE/0x00606BE4: with a box up (+0x1FA) every box asked for is refused, its text resolving or not.
    #[test]
    fn show_popup_0x00606bd0_refuses_every_box_while_one_is_up() {
        let mut waiting = vec![asked(9, 1), asked(8, 2), asked(7, 3)];
        assert_eq!(show_popup(&mut waiting, true, table), 3);
        assert!(waiting.is_empty());
    }

    /// 0x00606BEE/0x00606BF5: a box whose text the talk table lacks is refused before it can wait, so the next asked,
    /// whose text resolves, waits; an entry with empty text resolves and is taken.
    #[test]
    fn show_popup_0x00606bd0_refuses_a_box_whose_text_does_not_resolve() {
        let mut waiting = vec![asked(7, 1), asked(9, 2)];
        assert_eq!(show_popup(&mut waiting, false, table), 1);
        assert_eq!(kinds(&waiting), [2]);
        let mut waiting = vec![asked(7, 1)];
        assert_eq!(show_popup(&mut waiting, false, table), 1);
        assert!(waiting.is_empty());
        let mut waiting = vec![asked(8, 3)];
        assert_eq!(show_popup(&mut waiting, false, table), 0);
        assert_eq!(kinds(&waiting), [3]);
    }

    /// 0x00606C05: the box taken waits (+0x1F9), and the pending show (0x0060BA80) puts it up; until it closes, nothing
    /// more is taken.
    #[test]
    fn show_popup_0x00606bd0_takes_a_box_that_then_waits_to_be_shown() {
        let mut waiting = vec![asked(9, 1)];
        let mut up = false;
        assert_eq!(show_popup(&mut waiting, up, table), 0);
        assert_eq!(kinds(&waiting), [1]);
        let shown = show_pending_dialog_box(&mut waiting, &mut up, GameMode::Gui).expect("shown");
        assert_eq!(shown.shown.kind, 1);
        waiting.push(asked(9, 2));
        assert_eq!(show_popup(&mut waiting, up, table), 1);
        assert!(waiting.is_empty());
        up = false;
        waiting.push(asked(9, 4));
        assert_eq!(show_popup(&mut waiting, up, table), 0);
        assert_eq!(kinds(&waiting), [4]);
    }

    /// 0x00606BDE reads +0x1FA as the box is asked for, and the result's event (0x00709996) runs before the close clears it
    /// (0x0060FB96): a box asked for then is refused and none is shown after the close; with no box up, the first waits.
    #[test]
    fn show_popup_0x00606bd0_refuses_a_box_asked_before_the_close() {
        let mut waiting = vec![asked(9, 1)];
        let mut up = false;
        show_pending_dialog_box(&mut waiting, &mut up, GameMode::Gui).expect("shown");
        waiting.push(asked(9, 2));
        assert_eq!(gate(&mut waiting, up), 1);
        up = false;
        assert!(show_pending_dialog_box(&mut waiting, &mut up, GameMode::Gui).is_none());
        assert!(!up);
        waiting.push(asked(9, 3));
        waiting.push(asked(9, 4));
        assert_eq!(gate(&mut waiting, up), 1);
        assert_eq!(kinds(&waiting), [3]);
    }

    /// 0x00606C16: the box taken fills the layer through SetPopupData, reset first, so nothing of an earlier box stays.
    #[test]
    fn show_popup_0x00606bd0_fills_the_layer_reset_first() {
        let mut written = filled();
        let mut data = boxed(["Yes", "No", "", ""]);
        data.input = true;
        data.input_text = "Alistair".into();
        show_popup_layer(&mut written, &data);
        assert_eq!(get(&written, "DialogBoxText"), "Leave?");
        assert_eq!(get(&written, "NumButtons"), "2");
        assert_eq!(get(&written, "Label1"), "No");
        assert_eq!(get(&written, "Callback3"), "c3");
        assert_eq!(get(&written, "InputBox"), "1");
        assert_eq!(get(&written, "InputText"), "Alistair");
        for name in [
            "Checkbox",
            "CheckboxText",
            "PickerList",
            "PickerDefault",
            "ItemSplitAmount",
            "ItemSplitMax",
        ] {
            assert_eq!(Some(get(&written, name).to_owned()), unset(name), "{name}");
        }
        assert_eq!(get(&written, "ItemStack"), u32::MAX.to_string());
    }

    /// 0x00606C2A-0x00606C2B: Filter (+0x130) is set to 1 after the fill, whatever the box, though the reset zeroes it.
    #[test]
    fn show_popup_0x00606bd0_sets_the_filter_whatever_the_box() {
        for labels in [["Yes", "", "", ""], ["", "", "", ""], ["a", "b", "c", "d"]] {
            for input in [false, true] {
                let mut written = filled();
                let mut data = boxed(labels);
                data.input = input;
                show_popup_layer(&mut written, &data);
                assert_eq!(get(&written, "Filter"), POPUP_FILTER, "{labels:?} {input}");
            }
        }
        assert_eq!(POPUP_FILTER, "1");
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

    /// 0x005DAABE: the app's dialog result answers its first number; the missing module's box sends the text bare, which
    /// answers 0, none of the add-in prompts' 1 to 3. Another message is not the app's.
    #[test]
    fn the_apps_dialog_result_answers_its_number_and_a_bare_one_none_of_the_add_in_prompts() {
        assert_eq!(gui_dialog_result("CClientExoApp.GUIDialogResult"), Some(0));
        assert!(!ADD_IN_ANSWERS.contains(&0));
        assert_eq!(gui_dialog_result("CClientExoApp.GUIDialogResult 3 0"), Some(3));
        assert!(ADD_IN_ANSWERS.contains(&3));
        assert_eq!(gui_dialog_result("CClientExoApp.GUIDialogResultMessage"), None);
        assert_eq!(gui_dialog_result("GUI.DialogBoxClosed"), None);
    }

    /// 0x005DA3CF: the missing module's box is its string's text with the module's name in its `%ls`; a box with no
    /// argument shows its string as it is.
    #[test]
    fn a_box_with_an_argument_fills_its_strings_ls() {
        let missing = crate::gui::load_slot::module_missing_popup("Leliana's Song".to_owned());
        assert_eq!(
            missing.text("The module \"%ls\" is missing."),
            "The module \"Leliana's Song\" is missing."
        );
        let plain = crate::gui::load_slot::failed_popup();
        assert_eq!(plain.text("100% %ls"), "100% %ls");
    }

    /// 0x00663938..0x006639E0: the four labels are the row's Button1 to Button4 cells, in that order.
    #[test]
    fn show_popup_0x00663810_labels_are_the_rows_four_button_columns() {
        let (labels, _) = show_popup_buttons(2, 5, |column| format!("<{column}>"));
        assert_eq!(labels, BUTTON_COLUMNS.map(|c| format!("<{c}>")));
        assert_eq!(BUTTON_COLUMNS, ["Button1", "Button2", "Button3", "Button4"]);
    }

    /// The box as the layer takes it (`SetPopupData` 0x00709280): a row with two labels has two buttons, though all four
    /// callbacks are written (the loop at 0x00663A03 runs four times whatever the labels).
    #[test]
    fn show_popup_0x00663810_a_row_with_two_labels_gives_the_layer_two_buttons() {
        let (labels, callbacks) = show_popup_buttons(1, 5, |column| match column {
            "Button1" => "Yes".to_owned(),
            "Button2" => "No".to_owned(),
            _ => String::new(),
        });
        let data = PopupData {
            labels,
            callbacks,
            ..PopupData::default()
        };
        let mut written = std::collections::HashMap::new();
        set_popup_data(&mut written, &data);
        assert_eq!(written["GUIPopupLayer.NumButtons"], "2");
        assert_eq!(written["GUIPopupLayer.Label1"], "No");
        assert_eq!(
            written["GUIPopupLayer.Callback3"],
            format!("{SCRIPT_DIALOG_RESULT} 1 4 5")
        );
    }

    /// 0x00663A03..0x00663A37: button i (1 to 4) sends `ScriptDialogResult <row> <i> <owner>`, the owner by `%d`, so
    /// OBJECT_INVALID is -1; the layer's handler reads the row, the button and the owner back from it.
    #[test]
    fn show_popup_0x00663810_each_button_sends_row_number_and_owner() {
        let (_, callbacks) = show_popup_buttons(3, 42, |_| String::new());
        assert_eq!(
            callbacks,
            [1, 2, 3, 4].map(|i| format!("{SCRIPT_DIALOG_RESULT} 3 {i} 42"))
        );
        let (_, callbacks) = show_popup_buttons(1, crate::scripting::value::OBJECT_INVALID, |_| String::new());
        assert_eq!(callbacks[1], format!("{SCRIPT_DIALOG_RESULT} 1 2 -1"));
        let n = script_dialog_result(&callbacks[1]).unwrap();
        assert_eq!((n[0], n[1], n[OWNER_ARG]), (1, 2, -1));
    }

    /// 0x005DAA9F: the app's dialog result closes the box before anything else, the missing module box's bare answer (0)
    /// and an add-in prompt's alike; only the add-in prompt's is one of theirs.
    #[test]
    fn the_apps_dialog_result_closes_the_box() {
        for (answer, add_in) in [(0, false), (3, true)] {
            let (mut t, mut w) = (Tree::default(), crate::world::World::default());
            t.popup = true;
            t.show_popup_layer_alone();
            assert_eq!(handle_message_gui_dialog_result_message(&mut t, &mut w, answer), add_in);
            assert!(!t.popup && !t.any_screen(), "answer {answer}");
        }
    }
}
