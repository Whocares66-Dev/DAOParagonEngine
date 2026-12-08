use super::*;
use crate::gui::tree::Tree;

/// An interface with `popup` waiting, as `ShowPopup` (0x00606BD0) leaves it.
fn waiting(popup: Popup) -> Interface {
    Interface {
        popup_pending: Some(popup),
        ..Interface::default()
    }
}

/// `ShowPendingDialogBox` 0x0060BA80: with no box waiting nothing changes and the answer is false (0x0060BAA7); the
/// waiting box is no longer waiting, is up, and is the one shown (0x0060BAB5-0x0060BABB, 0x0060BB2A), once; from
/// explore and combat (and any mode but 3, 8, 11, 2: 0x0060BAD0-0x0060BB06) the show switches to the GUI mode, and
/// in the GUI, pregame, creation and dead modes there is no switch (0x0060BAD3/D8/DD/E2), the box still shown.
#[test]
fn show_pending_dialog_box_0x0060ba80_shows_the_waiting_box() {
    let mut ui = Interface::default();
    assert_eq!(ui.show_pending_dialog_box(GameMode::Explore), None);
    assert!(!ui.popup_up);
    assert_eq!(ui.popup_pending, None);

    let mut ui = waiting(asked(9, 7));
    let shown = ui.show_pending_dialog_box(GameMode::Gui).expect("shown");
    assert_eq!(shown.shown.kind, 7);
    assert!(ui.popup_up);
    assert_eq!(ui.popup_pending, None);
    assert_eq!(ui.show_pending_dialog_box(GameMode::Gui), None);
    assert!(ui.popup_up);

    for (mode, switches) in [
        (GameMode::Explore, true),
        (GameMode::Combat, true),
        (GameMode::Dialog, true),
        (GameMode::Loading, true),
        (GameMode::Gui, false),
        (GameMode::Pregame, false),
        (GameMode::CharGen, false),
        (GameMode::Dead, false),
    ] {
        let mut ui = waiting(asked(9, 1));
        let shown = ui.show_pending_dialog_box(mode).expect("shown");
        assert_eq!(shown.switch_to_gui, switches, "{mode:?}");
        assert_eq!(shown.shown.kind, 1);
        assert!(ui.popup_up, "{mode:?}");
    }
}

/// The modes that run `ShowPendingDialogBox`: a box waits for a mode that shows it and is switched to the GUI from
/// the world's.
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

/// A talk table with string 9 "Yes", string 8 an empty text and string 0x80000005 "High.", and no other.
fn table(id: u32) -> Option<String> {
    match id {
        9 => Some("Yes".into()),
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

/// The row of the box waiting, none with none.
fn kind(ui: &Interface) -> Option<i32> {
    ui.popup_pending.as_ref().map(|p| p.kind)
}

/// `ShowPopup` 0x00606BD0: with a box waiting (+0x1F9, 0x00606BD6/0x00606BDC) a second is refused and dropped, the
/// first staying the one waiting; with a box up (+0x1FA, 0x00606BDE/0x00606BE4) every box asked for is refused, its
/// label resolving or not.
#[test]
fn show_popup_0x00606bd0_refuses_a_box_while_one_waits_or_is_up() {
    let mut ui = Interface::default();
    assert!(ui.show_popup(asked(1, 1), 9, table));
    assert!(!ui.show_popup(asked(1, 2), 9, table));
    assert!(!ui.show_popup(asked(1, 3), 9, table));
    assert_eq!(kind(&ui), Some(1));

    let mut ui = Interface {
        popup_up: true,
        ..Interface::default()
    };
    for (label, row) in [(9, 1), (8, 2), (7, 3)] {
        assert!(!ui.show_popup(asked(1, row), label, table), "label {label}");
    }
    assert_eq!(kind(&ui), None);
}

/// 0x00606BEB/0x00606BEE/0x00606BF5: the string tested is the first button's label (`PopupData` +0x28,
/// `locs28[0]`), not the message (+0x0): a box whose label the talk table lacks is refused, whatever its message,
/// so the next asked, whose label resolves, waits though its message does not; a label with empty text resolves.
#[test]
fn show_popup_0x00606bd0_tests_the_first_buttons_label_not_the_message() {
    let mut ui = Interface::default();
    assert!(
        !ui.show_popup(asked(9, 1), 7, table),
        "the message resolves, the label does not"
    );
    assert_eq!(kind(&ui), None);
    assert!(
        ui.show_popup(asked(7, 2), 9, table),
        "the label resolves, the message does not"
    );
    assert_eq!(kind(&ui), Some(2));
    let mut ui = Interface::default();
    assert!(ui.show_popup(asked(7, 3), 8, table), "an empty text resolves");
    assert_eq!(kind(&ui), Some(3));
}

/// 0x00606C05: the box taken waits (+0x1F9), and the pending show (0x0060BA80) puts it up; until it closes
/// (0x0060FB50 clears +0x1FA), nothing more is taken, and after, the next asked waits.
#[test]
fn show_popup_0x00606bd0_takes_a_box_that_then_waits_to_be_shown() {
    let mut ui = Interface::default();
    assert!(ui.show_popup(asked(1, 1), 9, table));
    let shown = ui.show_pending_dialog_box(GameMode::Gui).expect("shown");
    assert_eq!(shown.shown.kind, 1);
    assert!(!ui.show_popup(asked(1, 2), 9, table), "one is up");
    assert_eq!(
        ui.show_pending_dialog_box(GameMode::Gui),
        None,
        "the refused box does not wait"
    );
    ui.popup_up = false;
    assert!(ui.show_popup(asked(1, 4), 9, table));
    assert_eq!(kind(&ui), Some(4));
}

/// 0x00606BDE reads +0x1FA as the box is asked for, and the result's event (0x00709996) runs before the close
/// clears it (0x0060FB96): a box asked for while one is up is refused then, and none is shown after the close.
#[test]
fn show_popup_0x00606bd0_refuses_a_box_asked_before_the_close() {
    let mut t = Tree::default();
    let mut w = crate::world::World::default();
    assert!(w.interface_mut().show_popup(asked(1, 1), 9, table));
    w.interface_mut().show_pending_dialog_box(GameMode::Gui).expect("shown");
    assert!(!w.interface_mut().show_popup(asked(1, 2), 9, table));
    t.handle_message_dialog_box_closed_message(&mut w);
    assert!(!w.interface().popup_up, "the close clears +0x1FA");
    assert_eq!(w.interface_mut().show_pending_dialog_box(GameMode::Gui), None);
}

/// `LocString::EnsureResolved` (0x004D1E90) answers byte +0x25, which `LocString::Resolve` 0x004D1D50 sets
/// (0x004D1E3B) on the lookup alone (0x004D1DBA) when `CTlkTable::GetString` finds the id: an entry whose text is
/// empty resolves, an id the talk table lacks does not (Resolve clears +0x25, 0x004D1E51). The id goes to GetString
/// as it is, unsigned (0x004D1DA3, 0x004D1DB2): -1 is looked up as 0xFFFFFFFF, which resolves only where a table
/// has it, and an id with the high bit set that the table has resolves.
#[test]
fn a_string_id_resolves_where_the_talk_table_has_it_unsigned() {
    assert!(resolves(9, table));
    assert!(resolves(8, table));
    assert!(!resolves(7, table));
    assert!(!resolves(-1, table));
    assert!(resolves(-1, |id| (id == u32::MAX).then(String::new)));
    assert!(resolves(0x8000_0005_u32 as i32, table));
}
