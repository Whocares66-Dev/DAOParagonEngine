//! The GUI's message names: the classes a movie's `SendMessage` or a key binding can make by name.
//!
//! What was taken from where (#351's gui-05, gui-08, gui-09, gui-13 and gui-14, reconciled):
//! - `GUI::DragonAgeGUISystem::DragonAgeGUISystem` (0x00613B40) files 40 names in the text registry (the CRC-32 of the
//!   UTF-16 name, 0x004CA9A0), through `Messages::RegisterText<…>` 0x00611960-0x00613760, in this order. Only
//!   InvokeCallbackMessage goes in the binding registry too (`RegisterBindingText` 0x00611A20,
//!   `GetBindingTextRegistry` 0x00613A30): of these, it alone may be made by a key binding.
//! - `GUISystem`'s own seven (0x00526430): the console's and the log's, the scripts' and SetCursorMessage.
//! - The movies name a class with or without its `Message` (`GUI.GoToQuest`, `GUI.GoToGuiWithFollowerMessage`).
//! - `GuiExternal::SendMessage` (0x0051C83B) takes the object path and the name at the last dot (`BuildSendMessage`
//!   0x00524E30) and has the new message read the remaining values in order (0x00524D40). A value's reader does nothing
//!   past the last value, so a field left over keeps its default, 0, false or empty. Numbers are cut toward zero (an
//!   int by `_ftol`, 0x005271E0; an unsigned by FISTP under round-toward-zero, keeping the low word, 0x00527210), a
//!   float is the double narrowed (0x00527260), a string reads a value's string (0x005270A0), and a bool copies the
//!   value's first payload byte (0x005270F0).
//!
//! Paragon's message handlers take text, as the fscommand's route gives it (`ExternalCommands.SendMessageArgs`), so the
//! typed route (`ExternalCommands.SendMessageValues`, which no shipped movie calls) is turned into the same text in `from_values`.
//!
//! A value of the wrong kind is read as the payload is found (`ReadBool` 0x005270F0, `ReadWString` 0x005270A0 test no
//! type): a number's low byte for a bool field is reproduced; a string's pointer read as a bool and a number read as a
//! string's pointer are addresses, which read here as false and empty. The messages marked `None` have no field list
//! here: their values go as text.

mod module_load;
mod registry;
mod values;

pub use module_load::{
    CAMPAIGN_ADD_IN, LoadModuleStep, NEW_GAME_SCREEN, SINGLE_PLAYER_MODULE, START_MENU_MOVIE, load_module,
};
pub use registry::{Field, GUI_MESSAGES, GuiMessage, SYSTEM_MESSAGES, bindable, find};
pub use values::{
    INT_INDEFINITE, InputStringStream, QWORD_INDEFINITE, Value, from_values, int, parse_assign_battle_menu_args,
    parse_istream_bool, parse_set_quickslot_args, set_cursor_name, unsigned,
};

/// The first word of a message's text: `<path>.<name>`.
pub fn name_of(message: &str) -> &str {
    message.split_whitespace().next().unwrap_or("")
}

#[cfg(test)]
mod tests;
