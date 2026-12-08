//! Which of the game's scenes are up, as the GUI system holds them, and the system's small messages over the tree.
//!
//! A scene is up when its own show has run and no close or hide since (`GUIScene` +0xBC): the full-screen scenes by
//! their stack ([`super::full_screen`]); the HUD's seven by the last mode change and the interface key; the
//! conversation's, the death screen's, the loading and saving screens' and the book's by the state that showed them
//! ([`Tree::screen_open`](super::tree::Tree::screen_open)). [`Tree::scenes_up`](super::tree::Tree::scenes_up)
//! lists every scene up by its id, which the scripts are told of as each
//! comes up ([`super::system::gui_opened`], EVENT_TYPE_GUI_OPENED from `ShowScene` 0x0060AEB0). The rest of this module
//! is the system's messages that are not the stack's: an attribute a movie sets, the book's and the drag's messages,
//! the save screen's hero, the credits and the pregame mode's enter.

mod book;
mod messages;
mod pregame;
mod saves;
#[cfg(test)]
mod tests;
mod visibility;

pub use pregame::NO_PREGAME_SCENE;
pub use visibility::{hidden_not_closed, is_hud_movie};

/// The front end's value at the start menu.
pub(crate) const START_MENU: u8 = 0;
/// The front end's value in character creation.
pub(crate) const CREATION: u8 = 1;
