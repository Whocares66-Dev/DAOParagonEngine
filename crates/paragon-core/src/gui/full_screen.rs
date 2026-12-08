//! The full-screen scenes and their stack: which of the book's screens and the menus are up, in what order, and what
//! the messages that open and close them do. The exe holds it in `GUI::DragonAgeGUISystem`: one vector of scene ids
//! (+0x1E4, the last on top), each scene's shown byte (`GUIScene` +0xBC), the ring Tab steps through (+0x1D4) and the
//! last of the ring shown (+0x1D0).
//!
//! What happens, in order:
//! 1. a scene is shown and pushed (`ShowAndPushScene` 0x00610CE0): kept as the ring's last when it is in the ring,
//!    shown unless it is shown already, and its id pushed whatever (so a scene pushed twice is on the stack twice);
//! 2. the top is popped (`PopFullScreen` 0x0060F1E0): closed, then its id taken off; `PopAllFullScreens` (0x0060F240)
//!    pops until the stack is empty; `ShowOnlyFullScreen` (0x00611740) pops all, then shows and pushes one;
//! 3. a scene closed (`CloseScene` 0x00606650, only a scene shown) is not shown from that call on, and its movie is
//!    told `_root.FinishSceneFromGame()` in the same call (`GUISystem::CloseScreen` 0x00523FF0): here the stack keeps
//!    the scenes closed until the host, which has the movies, takes them ([`FullScreenStack::take_closed`]) and tells
//!    each movie;
//! 4. the messages ([`Tree`]'s `handle_message_*` below) are the ways in: `SetFullScreenGUIMessage` (0x0060B260),
//!    `ToggleFullScreenGUIMessage` (0x0060F2A0), `PushGUIScreenMessage` (0x00610D20), `PopGUIScreenMessage`
//!    (0x0060F270), `HideGUIScreenMessage` (0x0060FAF0), `HideFullScreenGUIMessage` (0x0060B2E0), the cycles
//!    (0x006117B0, 0x00611890), `DisplayLastFullScreenGUIMessage` (0x00611780) and `DialogBoxClosedMessage`
//!    (0x0060FB50); each that empties the stack finishes the GUI mode where the exe's does;
//! 5. the GUI mode (game mode 3) and the screens ([`Tree::follow_gui_mode`]): its enter selects the screens' default
//!    character, its leave pops every screen unless the world map is the load's screen.
//!
//! Where Paragon departs: in the exe the screen follows the mode (`SetFullScreenGUIMessage` asks for mode 3 and stores
//! the screen in `GameModeGUI`, whose enter shows it, 0x007183C0, 0x007187D0); here a message shows its screen at once
//! and the mode follows the screens ([`Tree::follow_gui_mode`] asks for it when one is up and finishes it when none
//! is). Every screen a script opens, the loot panel among them (the inventory set full screen), is one message
//! (panels/openers.rs), so the screen could follow the mode as the exe's does; the keys' and the movies' messages and
//! the death screen's push still show a screen at once. The screen is up one frame sooner than the exe's.

mod messages;
mod mode;
mod screen;
mod stack;

pub use messages::Toggled;
pub use mode::GuiModeFollow;
pub use screen::{CYCLE, SCREENS, Screen};
pub use stack::FullScreenStack;

use super::tree::Tree;

/// The twelve scenes `IsFullScreenPanelShown` (0x00606DB0) asks the shown byte of: one of them up keeps part of the
/// HUD.
const PANELS: [Screen; 12] = [
    Screen::CharacterRecord,
    Screen::LevelUp,
    Screen::Inventory,
    Screen::Journal,
    Screen::SpellsTalents,
    Screen::Skills,
    Screen::Map,
    Screen::WorldMap,
    Screen::Chanters,
    Screen::Tactics,
    Screen::Store,
    Screen::Crafting,
];

impl Tree {
    /// Whether a scene is shown.
    pub fn up(&self, screen: Screen) -> bool {
        self.full_screens.is_up(screen)
    }

    /// The scene on top of the stack.
    pub fn top(&self) -> Screen {
        self.full_screens.top()
    }

    /// Whether any id is on the stack.
    pub fn any_screen(&self) -> bool {
        !self.full_screens.is_empty()
    }

    /// Whether the skills' or the spells' screen is up (the `abilities` movie).
    pub fn abilities_up(&self) -> bool {
        self.up(Screen::Skills) || self.up(Screen::SpellsTalents)
    }

    /// Whether a book screen is up in the game (the loot panel or a full-screen one): the book is drawn, the world
    /// blurred.
    pub fn book_up(&self) -> bool {
        self.front_end == super::tree::IN_GAME && self.full_screens.ids().iter().any(|s| self.up(*s) && s.book())
    }

    /// `IsFullScreenPanelShown` (0x00606DB0): any of its twelve scenes shown (the loot panel is the inventory's).
    pub fn is_full_screen_panel_shown(&self) -> bool {
        PANELS.iter().any(|s| self.up(*s))
    }

    /// What `OnGameModeChanged` (0x0060BC60) asks of the screens, told to the interface before a switch: one of the
    /// twelve panels up. The box byte it asks too (+0x1FA) is the interface's own
    /// ([`crate::gui::Interface::popup_up`]).
    pub fn report_screens(&self, ui: &mut crate::gui::Interface) {
        ui.full_screen_panel = self.is_full_screen_panel_shown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(ids: &[Screen]) -> FullScreenStack {
        let mut s = FullScreenStack::default();
        for id in ids {
            s.show_and_push(*id);
        }
        s.take_closed();
        s
    }

    /// The ring's ids are the constructor's, 0, 8, 9, 0xF, 0x11, 0x14 (0x0061652F-0x006166F6), and each name is found
    /// back.
    #[test]
    fn the_ring_is_its_six_scenes_in_order() {
        let ids: Vec<i32> = CYCLE.iter().map(|s| s.id()).collect();
        assert_eq!(ids, [0, 8, 9, 0xF, 0x11, 0x14]);
        for s in SCREENS {
            assert_eq!(Screen::named(s.name()), Some(s), "{s:?}");
            assert_eq!(Screen::of_id(s.id()), s);
        }
        assert_eq!(Screen::named("OptionsMenu"), Some(Screen::Options));
        assert_eq!(Screen::named("NoSuch"), None);
        assert_eq!(Screen::of_movie("abilities"), Screen::Skills);
        assert_eq!(Screen::of_movie("quickbar"), Screen::None);
    }

    /// The twelve panels are the scenes 0, 0x2E, 8, 9, 0xA, 0xD, 0xF, 0x10, 0x16, 0x17, 0x20, 0x26.
    #[test]
    fn the_twelve_panels() {
        let mut ids: Vec<i32> = PANELS.iter().map(|s| s.id()).collect();
        ids.sort_unstable();
        assert_eq!(ids, [0, 8, 9, 0xA, 0xD, 0xF, 0x10, 0x16, 0x17, 0x20, 0x26, 0x2E]);
    }

    /// A scene popped twice from a stack it was pushed on twice is closed once: the second pop finds it not shown.
    #[test]
    fn a_scene_pushed_twice_is_closed_by_the_first_pop() {
        let mut s = stack(&[Screen::MainMenu, Screen::SaveLoad, Screen::SaveLoad]);
        assert_eq!(s.ids(), [Screen::MainMenu, Screen::SaveLoad, Screen::SaveLoad]);
        s.pop();
        assert!(!s.is_up(Screen::SaveLoad));
        assert_eq!(s.take_closed(), [Screen::SaveLoad]);
        s.pop();
        assert!(s.take_closed().is_empty(), "the second pop closes nothing");
        assert_eq!(s.top(), Screen::MainMenu);
    }
}
