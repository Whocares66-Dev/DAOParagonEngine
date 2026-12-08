use super::BUTTONS;
use crate::gui::load_slot::GUI_DIALOG_RESULT;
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

/// The answers `HandleMessage_GUIDialogResultMessage` (0x005DAA30) acts on besides closing the box, each the add-in
/// prompts' (`SUB EAX, 1` thrice from 0x005DAAC1; any other answer goes straight to 0x005DAD29): 1 enables the add-ins
/// listed and loads the save, 2 asks again with the add-ins box (TLK 0x62A52), 3 loads it as it is.
const ADD_IN_ANSWERS: std::ops::RangeInclusive<i64> = 1..=3;

/// `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30): the box is closed first, whatever the answer
/// (`DialogBoxClosedMessage` sent to the GUI system at 0x005DAA9F). The answers 1 to 3 (`ADD_IN_ANSWERS`) are the
/// add-in prompts' (enable the listed add-ins and load the save, ask again with the add-ins box, load it as it is):
/// those boxes are `LoadModule`'s unauthorized add-in box (TLK 0x6311E) and this handler's own, which Paragon does not
/// raise, its add-ins being the app's PARAGON_ADDINS (the ledger's note on 0x005DAA30), so the answer says whether it
/// was one of theirs, for the host to log. Any other answer, the missing module box's 0 among them, then reaches
/// 0x005DAD29: in the pregame (mode 8) the start menu (scene 0x12) is shown where it is not. That step is not taken
/// here: Paragon's popup layer shows a box only in a game (the app's ui/popup.rs `show`, the front end 2), never over
/// the start menu, so the box this closes was never up in the pregame.
pub fn handle_message_gui_dialog_result_message(tree: &mut Tree, world: &mut crate::world::World, answer: i64) -> bool {
    tree.handle_message_dialog_box_closed_message(world);
    ADD_IN_ANSWERS.contains(&answer)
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
