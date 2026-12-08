//! The GUI's message names: the classes a movie's `SendMessage` or a key binding can make by name, and a movie's values
//! as the text a message's handler takes. Moved from the app's ui/messages.rs (#392), whose head says what was taken
//! from where.

mod module_load;
mod registry;
mod values;

pub use module_load::{
    CAMPAIGN_ADD_IN, LoadModuleStep, NEW_GAME_SCREEN, SINGLE_PLAYER_MODULE, START_MENU_MOVIE, load_module,
};
pub use registry::{Field, GUI_MESSAGES, GuiMessage, SYSTEM_MESSAGES, bindable, find};
pub use values::{INT_INDEFINITE, QWORD_INDEFINITE, Value, from_values, int, set_cursor_name, unsigned};

/// The first word of a message's text: `<path>.<name>`.
pub fn name_of(message: &str) -> &str {
    message.split_whitespace().next().unwrap_or("")
}

#[cfg(test)]
mod tests;
