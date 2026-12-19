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

/// A talk table that resolves every string ID.
#[expect(
    clippy::unnecessary_wraps,
    reason = "handed as the talk-table lookup, whose type answers an Option for a string the table lacks"
)]
fn any_string(_: u32) -> Option<String> {
    Some(String::new())
}

/// 0x005DAA9F: the app's dialog result closes the box before anything else, the missing module box's bare answer
/// (0) and an add-in prompt's alike; with no pending save, every answer closes cleanly without retrying.
#[test]
fn the_apps_dialog_result_closes_the_box() {
    for answer in [0, 1, 2, 3, 4] {
        let (mut t, mut w) = (Tree::default(), crate::world::World::default());
        t.popup = true;
        w.interface_mut().popup_up = true;
        t.full_screens.show_only(crate::gui::full_screen::Screen::PopupLayer);
        assert_eq!(
            handle_message_gui_dialog_result_message(&mut t, &mut w, answer, any_string),
            GuiDialogAction::Closed,
            "answer {answer}"
        );
        assert!(!t.popup && !t.any_screen(), "answer {answer}");
        assert!(!w.interface().popup_up, "answer {answer}");
        assert!(!w.interface().add_in_load.warning_accepted, "answer {answer}");
    }
}

/// `0x005DAA30` case 1 ("Enable and Load"): closes the box, enables each disabled add-in in `tree.content.installed`
/// (case-insensitively), marks `tree.add_ins_dirty`, clears pending state without setting `warning_accepted`, and
/// returns `GuiDialogAction::EnableAndLoad`.
#[test]
fn gui_dialog_result_answer_1_enables_disabled_add_ins_and_requests_reload() {
    let mut t = Tree::default();
    t.content.refresh_offline(
        &[paragon_formats::addins::AddInRecord {
            uid: "DAO_PRC_CP_2".into(),
            title: "The Stone Prisoner".into(),
            enabled: false,
            requires_authorization: true,
            authorized: true,
            ..Default::default()
        }],
        &[],
    );
    t.popup = true;
    t.full_screens.show_only(crate::gui::full_screen::Screen::PopupLayer);

    let mut w = crate::world::World::default();
    {
        let ui = w.interface_mut();
        ui.popup_up = true;
        ui.add_in_load.pending_save = Some("own:Hero/Slot_1".into());
        ui.add_in_load.disabled_uids = vec!["dao_prc_cp_2".into()];
    }

    let action = handle_message_gui_dialog_result_message(&mut t, &mut w, 1, any_string);
    assert_eq!(
        action,
        GuiDialogAction::EnableAndLoad {
            save: "own:Hero/Slot_1".into(),
            disabled_uids: vec!["dao_prc_cp_2".into()],
        }
    );
    assert!(!t.popup && !t.any_screen());
    assert!(
        t.content.installed[0].status,
        "disabled add-in enabled in content manager"
    );
    assert!(t.add_ins_dirty, "add_ins_dirty flagged so Install rebuilds on load");
    assert!(!w.interface().add_in_load.warning_accepted);
    assert_eq!(w.interface().add_in_load.pending_save, None);
    assert!(w.interface().add_in_load.disabled_uids.is_empty());
}

/// `0x005DAA30` cases 2 and 3 ("Force Load"): answer 2 closes the first prompt and queues the confirmation box
/// (TLK 0x62A52, button 0 sending answer 3) while keeping `pending_save`; answer 3 closes the confirmation box,
/// sets `warning_accepted = true`, and returns `GuiDialogAction::ForceLoad`.
#[test]
fn gui_dialog_result_answers_2_and_3_confirm_then_accept_force_load() {
    let mut t = Tree {
        popup: true,
        ..Tree::default()
    };
    t.full_screens.show_only(crate::gui::full_screen::Screen::PopupLayer);

    let mut w = crate::world::World::default();
    {
        let ui = w.interface_mut();
        ui.popup_up = true;
        ui.add_in_load.pending_save = Some("own:Hero/Slot_2".into());
        ui.add_in_load.disabled_uids = vec!["DAO_PRC_CP_2".into()];
    }

    let first = handle_message_gui_dialog_result_message(&mut t, &mut w, 2, any_string);
    assert_eq!(first, GuiDialogAction::ConfirmForceLoad);
    assert!(!t.popup && !w.interface().popup_up);
    assert_eq!(
        w.interface().add_in_load.pending_save.as_deref(),
        Some("own:Hero/Slot_2")
    );
    assert!(!w.interface().add_in_load.warning_accepted);
    let confirm = w.interface().popup_pending.as_ref().expect("confirmation popup queued");
    assert_eq!(confirm.message, crate::gui::load_slot::ADD_IN_FORCE_LOAD_CONFIRM_TEXT);
    assert_eq!(
        confirm.notice.as_ref().map(|n| (n.label, n.callback.as_str())),
        Some((0x60AFD, "CClientExoApp.GUIDialogResult 3 0"))
    );

    // Show the confirmation box, then press Force Load (answer 3).
    assert!(
        w.interface_mut()
            .show_pending_dialog_box(&mut t, crate::gui::GameMode::Gui)
            .is_some()
    );
    let second = handle_message_gui_dialog_result_message(&mut t, &mut w, 3, any_string);
    assert_eq!(
        second,
        GuiDialogAction::ForceLoad {
            save: "own:Hero/Slot_2".into(),
        }
    );
    assert!(!t.popup && !w.interface().popup_up);
    assert!(w.interface().add_in_load.warning_accepted);
    assert_eq!(w.interface().add_in_load.pending_save, None);
    assert!(w.interface().add_in_load.disabled_uids.is_empty());
}

/// `0x005DAA30` cancel (answer 0): closes the box and clears pending retry state and `warning_accepted`.
#[test]
fn gui_dialog_result_cancel_clears_pending_load_state() {
    let mut t = Tree {
        popup: true,
        ..Tree::default()
    };
    t.full_screens.show_only(crate::gui::full_screen::Screen::PopupLayer);

    let mut w = crate::world::World::default();
    {
        let ui = w.interface_mut();
        ui.popup_up = true;
        ui.add_in_load.pending_save = Some("own:Hero/Slot_3".into());
        ui.add_in_load.disabled_uids = vec!["DAO_PRC_CP_2".into()];
        ui.add_in_load.warning_accepted = true;
    }

    let action = handle_message_gui_dialog_result_message(&mut t, &mut w, 0, any_string);
    assert_eq!(action, GuiDialogAction::Closed);
    assert!(!t.popup && !w.interface().popup_up);
    assert_eq!(w.interface().add_in_load, Default::default());
}
