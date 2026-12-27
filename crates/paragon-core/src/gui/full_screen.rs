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
//! The screen follows the mode as the exe's does: `SetFullScreenGUIMessage` asks for mode 3 and keeps the screen as the
//! GUI mode's, which its enter shows (0x0060B260, 0x007183C0, 0x007187D0; [`Tree::enter_gui_mode`]). Where Paragon
//! departs: a screen on the stack also asks for the mode and the last one gone finishes it, where the exe's pushes ask
//! nothing.

mod messages;
mod mode;
mod screen;

pub(crate) use messages::finish_full_screen_gui_for_mode;
mod stack;

pub use messages::Toggled;
pub use mode::GuiModeFollow;
pub use screen::{CONSOLE_CYCLE, CYCLE, SCREENS, Screen};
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

    /// IsFullScreenPanelShown (0x00606DB0) checks the shown state, even for an unstacked panel.
    #[test]
    fn only_the_twelve_panels_keep_the_hud() {
        let mut tree = Tree::default();
        for screen in SCREENS {
            tree.full_screens.show(screen);
            let expected = matches!(
                screen.id(),
                0 | 8 | 9 | 0xA | 0xD | 0xF | 0x10 | 0x16 | 0x17 | 0x20 | 0x26 | 0x2E
            );
            assert_eq!(tree.is_full_screen_panel_shown(), expected, "{screen:?}");
            tree.full_screens.close(screen);
            assert!(!tree.is_full_screen_panel_shown(), "{screen:?} closed");
        }
    }

    #[test]
    fn console_book_cycle_and_selected_book_page_follow_gp_bookback_navbar() {
        let mut tree = Tree::default();
        tree.controller.active = true;
        tree.controller.console_movies_available = true;
        // Stale PC write must not shadow console `GUI.SelectedBookPage`.
        tree.set_attribute("GUI.SelectedBookPage", "-1");

        // DisplayLast opens Inventory by default and sets SelectedBookPage = GUI_INVENTORY (8).
        assert_eq!(
            tree.handle_message_display_last_full_screen_gui_message(),
            Screen::Inventory
        );
        assert_eq!(tree.get("GUI.SelectedBookPage").as_deref(), Some("8"));
        // The loot window on the same screen is no page: `Container.DoAction` takes the pad only at -1.
        tree.container = Some(Default::default());
        assert_eq!(tree.get("GUI.SelectedBookPage").as_deref(), Some("-1"));
        // Its Inventory button stands the inventory over it, a page again, and the inventory's B goes back to it.
        let mut world = crate::world::World::default();
        for can_add in [false, true] {
            tree.container = Some(crate::gui::views::ContainerView {
                id: 5,
                can_add,
                has_plot_items: true,
                ..Default::default()
            });
            assert_eq!(tree.get("GUIInventory.ContainerHasPlotItems").as_deref(), Some("1"));
            assert_eq!(tree.get("GUIInventory.ShowContainer").as_deref(), Some("1"));
            assert!(tree.show_inventory_over_loot());
            assert!(!tree.loot_window_up());
            assert_eq!(tree.get("GUI.SelectedBookPage").as_deref(), Some("8"));
            assert_eq!(tree.get("GUIInventory.ContainerHasPlotItems").as_deref(), Some("0"));
            // Only a container that takes items is what the inventory's A puts them in.
            let expected = if can_add { "1" } else { "0" };
            assert_eq!(tree.get("GUIInventory.ShowContainer").as_deref(), Some(expected));
            tree.handle_message_pop_gui_screen_message(&mut world);
            assert!(tree.loot_window_up());
            assert_eq!(tree.top(), Screen::Inventory);
        }
        tree.container = None;
        assert!(!tree.show_inventory_over_loot(), "no loot window to stand over");

        // RT cycles right through gp_bookback NavBar: Inventory -> CharacterRecord -> Skills -> SpellsTalents -> Journal -> Map.
        let expected_right = [
            (Screen::CharacterRecord, "0"),
            (Screen::Skills, "13"),
            (Screen::SpellsTalents, "10"),
            (Screen::Journal, "9"),
            (Screen::Map, "15"),
            (Screen::Inventory, "8"),
        ];
        for (screen, page_id) in expected_right {
            assert_eq!(tree.handle_message_cycle_full_screen_gui_message(true), Some(screen));
            assert_eq!(tree.get("GUI.SelectedBookPage").as_deref(), Some(page_id));
        }

        // LT cycles left from Inventory -> Map; remembering last console tab (Skills) reopens it on DisplayLast.
        assert_eq!(
            tree.handle_message_cycle_full_screen_gui_message(false),
            Some(Screen::Map)
        );
        assert_eq!(
            tree.handle_message_cycle_full_screen_gui_message(true),
            Some(Screen::Inventory)
        );
        assert_eq!(
            tree.handle_message_cycle_full_screen_gui_message(true),
            Some(Screen::CharacterRecord)
        );
        assert_eq!(
            tree.handle_message_cycle_full_screen_gui_message(true),
            Some(Screen::Skills)
        );
        tree.full_screens.pop_all();
        assert_eq!(tree.get("GUI.SelectedBookPage").as_deref(), Some("-1"));
        assert_eq!(
            tree.handle_message_display_last_full_screen_gui_message(),
            Screen::Skills
        );
        assert_eq!(tree.get("GUI.SelectedBookPage").as_deref(), Some("13"));
    }
}
