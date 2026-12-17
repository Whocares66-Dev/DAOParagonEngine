use super::*;

/// 0x0070A988: the layer registers ScriptDialogResultMessage, so the button's text reaches its handler with its
/// numbers; any other text is not the layer's.
#[test]
fn the_layer_takes_its_script_dialog_result_text() {
    let text = "GUIPopupLayer.ScriptDialogResult 1 2 -1";
    assert_eq!(script_dialog_result(text), Some(vec![1, 2, -1]));
    assert_eq!(script_dialog_result("GUIPopupLayer.Other 1 2 -1"), None);
    assert_eq!(script_dialog_result("PopupLayer.ShowDialogBoxFromGame"), None);
}

/// 0x005DAABE: the app's dialog result answers its first number; the missing module's box sends the text bare,
/// which answers 0, none of the add-in prompts' 1 to 3. Another message is not the app's.
#[test]
fn the_apps_dialog_result_answers_its_number_and_a_bare_one_none_of_the_add_in_prompts() {
    assert_eq!(gui_dialog_result("CClientExoApp.GUIDialogResult"), Some(0));
    assert_eq!(gui_dialog_result("CClientExoApp.GUIDialogResult 3 0"), Some(3));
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

/// `ScriptCommand::SHOWPOPUP` 0x00663810: the four labels are the row's Button1 to Button4 cells, in that order
/// (0x00663938..0x006639E0); button i (1 to 4) sends `ScriptDialogResult <row> <i> <owner>`
/// (0x00663A03..0x00663A37), the owner by `%d`, so OBJECT_INVALID is -1, and the layer's handler reads the row, the
/// button and the owner back from it.
#[test]
fn show_popup_0x00663810_labels_are_the_button_columns_and_each_button_sends_row_number_and_owner() {
    let (labels, _) = show_popup_buttons(2, 5, |column| format!("<{column}>"));
    assert_eq!(labels, ["<Button1>", "<Button2>", "<Button3>", "<Button4>"]);

    let (_, callbacks) = show_popup_buttons(3, 42, |_| String::new());
    assert_eq!(
        callbacks,
        [
            "GUIPopupLayer.ScriptDialogResult 3 1 42",
            "GUIPopupLayer.ScriptDialogResult 3 2 42",
            "GUIPopupLayer.ScriptDialogResult 3 3 42",
            "GUIPopupLayer.ScriptDialogResult 3 4 42",
        ]
    );
    let (_, callbacks) = show_popup_buttons(1, crate::scripting::value::OBJECT_INVALID, |_| String::new());
    assert_eq!(callbacks[1], "GUIPopupLayer.ScriptDialogResult 1 2 -1");
    let n = script_dialog_result(&callbacks[1]).unwrap();
    assert_eq!((n[0], n[1], n[OWNER_ARG]), (1, 2, -1));
}

/// 0x005DAA9F: the app's dialog result closes the box before anything else, the missing module box's bare answer
/// (0) and an add-in prompt's alike; only the add-in prompt's is one of theirs.
#[test]
fn the_apps_dialog_result_closes_the_box() {
    for (answer, add_in) in [(0, false), (1, true), (2, true), (3, true), (4, false)] {
        let (mut t, mut w) = (Tree::default(), crate::world::World::default());
        t.popup = true;
        t.full_screens.show_only(crate::gui::full_screen::Screen::PopupLayer);
        assert_eq!(handle_message_gui_dialog_result_message(&mut t, &mut w, answer), add_in);
        assert!(!t.popup && !t.any_screen(), "answer {answer}");
    }
}
