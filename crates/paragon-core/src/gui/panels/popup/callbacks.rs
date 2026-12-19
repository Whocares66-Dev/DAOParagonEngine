use super::BUTTONS;
use crate::gui::load_slot::{GUI_DIALOG_RESULT, GuiDialogAction, add_in_force_load_confirm_popup};
use crate::gui::tree::Tree;

/// The message text the layer registers (`RegisterText<ScriptDialogResultMessage>` at 0x0070A988, under the layer's
/// GUIPopupLayer token), as the movie's buttons send it.
const SCRIPT_DIALOG_RESULT: &str = "GUIPopupLayer.ScriptDialogResult";

/// The `popups` table (`FindTable(0xCF)` at 0x006638EC), whose rows are the script boxes' kinds.
pub const POPUPS_TABLE: i32 = 0xCF;

/// A script box's button columns in its popups.gda row, in order: Button1 to Button4 (their hashes 0x335F4422,
/// 0x187217E1, 0x016926A0 and 0x4E28B067 pushed at 0x00663946, 0x00663972, 0x0066399D and 0x006639C8).
pub const BUTTON_COLUMNS: [&str; BUTTONS] = ["Button1", "Button2", "Button3", "Button4"];

/// The buttons of a script's box, as `ScriptCommand::SHOWPOPUP` (0x00663810) fills its `PopupData`: each label is
/// `label` of its column of the row ([`BUTTON_COLUMNS`], the table's slot +0x28 at 0x00663952..0x006639D0), and button
/// `i` (1 to 4) sends `GUIPopupLayer.ScriptDialogResult <row> <i> <owner>` (the format at 0xB07FD8, its arguments
/// pushed at 0x00663A0B..0x00663A10), the owner's id written by `%d`, so OBJECT_INVALID is -1.
///
/// Left: the callbacks are written only when all four cell reads succeed (`AND BL, AL` at 0x0066397C, 0x006639A7 and
/// 0x006639D2, `JZ` at 0x006639E7), and a read that fails leaves the id of the read before it in the out value (zeroed
/// once, at 0x0066394E). A read fails only for a row popups.gda lacks, whose box has no label and so no button to send
/// a callback (`SetPopupData` counts the labels); the rows scripts ask for are the table's.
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

/// The answer a `CClientExoApp.GUIDialogResult` text gives `CClientExoApp::HandleMessage_GUIDialogResultMessage`
/// (0x005DAA30; the message's +0x4, read at 0x005DAABE): its first number, 0 where it has none (the button of
/// `LoadModule`'s missing module box sends the text bare, [`GUI_DIALOG_RESULT`]); none for any other text.
pub fn gui_dialog_result(message: &str) -> Option<i64> {
    let args = message.strip_prefix(GUI_DIALOG_RESULT)?;
    if !args.is_empty() && !args.starts_with(' ') {
        return None;
    }
    let answer = args.split_whitespace().next().and_then(|a| a.parse().ok());
    Some(answer.unwrap_or(0))
}

/// `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30): closes the active dialog box first
/// (`DialogBoxClosedMessage` at 0x005DAA9F), then dispatches answers 1–3 (`CClientExoApp.cpp:2139-2170`):
/// - `1` ("Enable and Load"): enables the recorded disabled add-ins in `tree.content` (marking `tree.add_ins_dirty`)
///   and returns [`GuiDialogAction::EnableAndLoad`] so the host persists `AddIns.xml` and retries the kept save;
/// - `2` ("Force Load", first prompt): queues the second force-load confirmation box (TLK 0x62A52, buttons 0x60AFD ->
///   answer 3 and 0x4F76C -> cancel) via `ShowPopup` (0x00606BD0) while retaining the kept save;
/// - `3` ("Force Load", confirmed): sets `interface.add_in_load.warning_accepted = true` and returns
///   [`GuiDialogAction::ForceLoad`] so the host retries the kept save past the add-in check;
/// - any other answer (including cancel's bare `0`): clears pending retry state and returns [`GuiDialogAction::Closed`].
///
/// `string` is the talk-table lookup passed to `ShowPopup` when answer `2` queues the confirmation box.
pub fn handle_message_gui_dialog_result_message(
    tree: &mut Tree,
    world: &mut crate::world::World,
    answer: i64,
    string: impl Fn(u32) -> Option<String>,
) -> GuiDialogAction {
    tree.handle_message_dialog_box_closed_message(world);
    match answer {
        1 => {
            let load = &mut world.interface_mut().add_in_load;
            let disabled_uids = std::mem::take(&mut load.disabled_uids);
            let save = load.pending_save.take();
            load.warning_accepted = false;
            match save {
                Some(save) => {
                    tree.enable_installed_add_ins(&disabled_uids);
                    GuiDialogAction::EnableAndLoad { save, disabled_uids }
                }
                None => GuiDialogAction::Closed,
            }
        }
        2 => {
            let ui = world.interface_mut();
            if ui.add_in_load.pending_save.is_none() {
                ui.add_in_load.clear();
                return GuiDialogAction::Closed;
            }
            let popup = add_in_force_load_confirm_popup();
            let first_label = popup.notice.as_ref().map_or(0, |n| n.label);
            if ui.show_popup(popup, first_label, string) {
                GuiDialogAction::ConfirmForceLoad
            } else {
                ui.add_in_load.clear();
                GuiDialogAction::Closed
            }
        }
        3 => {
            let load = &mut world.interface_mut().add_in_load;
            load.disabled_uids.clear();
            if let Some(save) = load.pending_save.take() {
                load.warning_accepted = true;
                GuiDialogAction::ForceLoad { save }
            } else {
                load.warning_accepted = false;
                GuiDialogAction::Closed
            }
        }
        _ => {
            world.interface_mut().add_in_load.clear();
            GuiDialogAction::Closed
        }
    }
}

/// The message's first number (the box's row): read at +0x4 (`MOV ECX, [EDI + 0x4]` at 0x00709957).
const FIRST_FIELD: usize = 0x4;
/// The message's owner: read at +0xC as the event's object 0 (`MOV EAX, [EDI + 0xc]` at 0x0070993B).
const OWNER_FIELD: usize = 0xC;
/// The owner's place among the callback's numbers (`<row> <button> <owner>`, ShowPopup 0x00663810): its field's
/// distance from the row's, in the message's 4-byte fields.
pub const OWNER_ARG: usize = (OWNER_FIELD - FIRST_FIELD) / size_of::<i32>();

#[cfg(test)]
mod tests;
