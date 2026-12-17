//! script.ldf's `EVENT_TYPE_POPUP_RESULT`: a script popup dialog button was clicked.

use crate::game::data_arrays::{Int, Object, Text};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 76;

/// The popup's owner object (`SetObject(0, ..)`).
pub const OWNER: Object = Object::at(0);
/// The popup's row id (`SetInteger(0, ..)`).
pub const ROW: Int = Int::at(0);
/// The clicked button id (`SetInteger(1, ..)`).
pub const BUTTON: Int = Int::at(1);
/// The popup's input box text (`SetString(0, ..)`).
pub const INPUT: Text = Text::at(0);

/// Part of `GUI::GUIPopupLayer::HandleMessage_ScriptDialogResultMessage` (0x007098C0): creator the controlled creature,
/// no target, object 0 `owner`, ints `[row, button]`, string 0 `input`.
pub(crate) fn script_dialog_result(creator: u32, owner: u32, row: i32, button: i32, input: &str) -> EventData {
    let mut e = EventData::from_creator(KIND, creator);
    e.data.set(OWNER, owner);
    e.data.set(ROW, row);
    e.data.set(BUTTON, button);
    e.data.set(INPUT, input.to_owned());
    e
}
