//! `GUI::DragonAgeGUISystem`'s full-screen stack as the tree holds it.

use crate::gui::tree::CYCLE;
use crate::gui::tree::HudCall;
use crate::gui::tree::Screen;
use crate::gui::tree::Tree;

impl Tree {
    /// The handler's whole body: the byte at +0x1F8 (the interface is shown; set to 1 by the constructor, 0x00613CD6) picks the
    /// call, 0 `ShowHud` and 1 `HideHud`, and is then flipped. The byte is kept as its opposite, `interface_hidden`.
    pub fn toggle_main_interface(&mut self) -> HudCall {
        let call = if self.interface_hidden {
            HudCall::Show
        } else {
            HudCall::Hide
        };
        self.interface_hidden = !self.interface_hidden;
        call
    }

    /// Whether a book screen is up (the loot panel or a full-screen one): the book is drawn, the world blurred.
    pub fn book_up(&self) -> bool {
        self.front_end == 2 && (self.container.is_some() || self.screen.book())
    }

    /// Whether a screen is up, as the base or pushed over it.
    pub fn up(&self, screen: Screen) -> bool {
        self.screen == screen || self.pushed.contains(&screen)
    }

    /// The screen on top: the last pushed, else the base.
    pub fn top(&self) -> Screen {
        self.pushed.last().copied().unwrap_or(self.screen)
    }

    /// Whether the skills' or the spells' screen is up (the `abilities` movie).
    pub fn abilities_up(&self) -> bool {
        matches!(self.screen, Screen::Skills | Screen::SpellsTalents)
    }

    /// `IsFullScreenPanelShown` (0x00606DB0): any of its twelve scenes up. The rest (the Escape menu, the options, the
    /// save screen, the party picker...) don't keep the HUD.
    pub fn is_full_screen_panel_shown(&self) -> bool {
        std::iter::once(self.screen)
            .chain(self.pushed.iter().copied())
            .any(|s| crate::gui::scenes::def(s).panel)
            || self.container.is_some()
    }

    /// A full-screen screen shown: every screen up before it is closed, and nothing is closing (`ShowOnlyFullScreen`
    /// 0x00611740). The screens' own hooks run as the change is seen (`scenes::hooks`).
    pub fn show_screen(&mut self, screen: Screen) {
        self.remember_ring(screen);
        self.screen = screen;
        self.pushed.clear();
        self.closing = false;
        self.finished = false;
    }

    /// The screen Tab or Shift+Tab shows (`HandleMessage_CycleFullScreenGUIRightMessage` 0x00611890,
    /// `HandleMessage_CycleFullScreenGUILeftMessage` 0x006117B0): only while exactly one full-screen GUI is up (the stack
    /// +0x1E8 holds one id, 0x006117CC) and it is in the ring, the next or previous of [`CYCLE`]; else none, nothing to do.
    pub fn cycle_full_screen_gui(&self, right: bool) -> Option<Screen> {
        if !self.pushed.is_empty() {
            return None;
        }
        self.screen.cycled(right)
    }

    /// The last menu of the ring shown (`ShowAndPushScene`, 0x00610CE0: the id is kept at +0x1D0 when it is in the ring at
    /// +0x1D4, whether it was shown or pushed); a `DisplayLastFullScreenGUIMessage` shows it again.
    pub fn remember_ring(&mut self, screen: Screen) {
        if CYCLE.contains(&screen) {
            self.last_ring = Some(screen);
        }
    }

    /// The menu `DisplayLastFullScreenGUIMessage` shows (`HandleMessage` 0x00611780: `ShowOnlyFullScreen` of +0x1D0, which the
    /// constructor sets to 8, the inventory, 0x00613C99).
    pub fn last_ring(&self) -> Screen {
        self.last_ring.unwrap_or(Screen::Inventory)
    }

    /// `HandleMessage_PushGUIScreenMessage` (0x00610D20) for a name that is a scene (a name that is none is answered
    /// unhandled, 0x00610D3B, and does nothing): `ShowAndPushScene` (0x00610CE0), the scene kept as the ring's last where it
    /// is in the ring ([`Tree::remember_ring`]), shown (slot 0x34) and pushed on the full-screen stack.
    ///
    /// A scene up already is not pushed again here. The exe's push of it (its `ShowScene` refuses a shown scene, 0x0060AEB0,
    /// but the id is pushed all the same, 0x00610D13) leaves its id on the stack twice; the first pop closes the scene in both,
    /// and only a second pop differs, closing an already closed scene where Paragon closes the one under it.
    pub fn handle_message_push_gui_screen_message(&mut self, screen: Screen) {
        if !self.up(screen) {
            self.remember_ring(screen);
            self.pushed.push(screen);
        }
    }

    /// Every full-screen screen closed.
    pub fn hide_all(&mut self) {
        self.show_screen(Screen::None);
    }

    /// `HandleMessage_DialogBoxClosedMessage` (0x0060FB50), which every dialog result sends: the box's +0x1FA cleared, and
    /// PopupLayer off the full-screen stack, which ends the GUI mode if it was the last there.
    pub fn handle_message_dialog_box_closed_message(&mut self) {
        self.popup = false;
        self.popup_gui = false;
    }

    /// Whether any full-screen screen is up (not the loot panel's container).
    pub fn any_screen(&self) -> bool {
        self.screen != Screen::None || !self.pushed.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::views::ContainerView;

    /// `HandleMessage_DialogBoxClosedMessage` (0x0060FB50): the box's +0x1FA is cleared on every close (0x0060FB96), so the
    /// one-box gate lets the next one be shown, and `OnGameModeChanged` no longer sees a box up.
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_clears_the_box_up() {
        let mut t = Tree {
            popup: true,
            ..Default::default()
        };
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup);
        let mut ui = crate::gui::Interface {
            popup_up: true,
            ..Default::default()
        };
        t.report_screens(&mut ui);
        assert!(!ui.popup_up);
    }

    /// 0x0060FB6A: PopupLayer (0x1E), which a pending box switched to the GUI mode for, is taken off the full-screen stack.
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_takes_the_popup_layer_off_the_stack() {
        let mut t = Tree {
            popup: true,
            popup_gui: true,
            ..Default::default()
        };
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup_gui);
    }

    /// 0x0060FB71-0x0060FB90: with the layer the stack's one id, the close leaves it empty and the GUI mode is finished:
    /// nothing is left to hold the mode (no layer, no screen).
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_with_the_stack_left_empty_ends_the_gui_mode() {
        let mut t = Tree {
            popup: true,
            popup_gui: true,
            ..Default::default()
        };
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup_gui && !t.any_screen());
    }

    /// 0x0060FB78 (`JZ`): a box shown over a screen in the GUI mode pushed no layer; the screen stays up, and with it the mode.
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_keeps_the_screens_under_the_box() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        t.popup = true;
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup);
        assert!(t.any_screen());
        assert_eq!(t.top(), Screen::Inventory);
    }

    /// 0x006117B0: with no full-screen GUI up, or more than one (a screen pushed over another), nothing cycles
    /// (0x006117BB, 0x006117CF).
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_needs_exactly_one_screen_up() {
        let mut t = Tree::default();
        t.hide_all();
        assert_eq!(t.cycle_full_screen_gui(false), None);
        t.show_screen(Screen::Journal);
        t.pushed.push(Screen::Inventory);
        assert_eq!(t.cycle_full_screen_gui(false), None);
        t.pushed.clear();
        assert_eq!(t.cycle_full_screen_gui(false), Some(Screen::Inventory));
    }

    /// 0x006117B0: a full-screen GUI not in the ring does not cycle (VectorIndexOf -1, 0x0061180E).
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_leaves_a_screen_not_in_the_ring() {
        let mut t = Tree::default();
        for screen in [Screen::Skills, Screen::SpellsTalents] {
            assert!(!CYCLE.contains(&screen));
            t.show_screen(screen);
            assert_eq!(t.cycle_full_screen_gui(false), None, "{screen:?}");
        }
    }

    /// 0x006117B0 shows the screen by ShowOnlyFullScreen (0x00611740): every full screen popped, then it shown, so it is
    /// the one screen up, and a second Shift+Tab steps on from it.
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_shows_the_screen_alone() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        let next = t.cycle_full_screen_gui(false).unwrap();
        t.show_screen(next);
        assert_eq!(t.screen, Screen::CharacterRecord);
        assert!(t.pushed.is_empty());
        assert_eq!(t.top(), Screen::CharacterRecord);
        assert_eq!(t.cycle_full_screen_gui(false), Some(Screen::MainMenu));
    }

    /// 0x00611890: with no full-screen GUI up, or more than one (a screen pushed over another), nothing cycles
    /// (0x0061189B, 0x006118AF).
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_needs_exactly_one_screen_up() {
        let mut t = Tree::default();
        t.hide_all();
        assert_eq!(t.cycle_full_screen_gui(true), None);
        t.show_screen(Screen::MainMenu);
        t.pushed.push(Screen::Options);
        assert_eq!(t.cycle_full_screen_gui(true), None);
        t.pushed.clear();
        assert_eq!(t.cycle_full_screen_gui(true), Some(Screen::CharacterRecord));
    }

    /// 0x00611890: a full-screen GUI not in the ring does not cycle (VectorIndexOf -1, 0x006118EE).
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_leaves_a_screen_not_in_the_ring() {
        let mut t = Tree::default();
        for screen in [Screen::Skills, Screen::SpellsTalents] {
            assert!(!CYCLE.contains(&screen));
            t.show_screen(screen);
            assert_eq!(t.cycle_full_screen_gui(true), None, "{screen:?}");
        }
    }

    /// 0x00611890 shows the screen by ShowOnlyFullScreen (0x00611740): every full screen popped, then it shown, so it is
    /// the one screen up, and a second Tab steps on from it.
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_shows_the_screen_alone() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        let next = t.cycle_full_screen_gui(true).unwrap();
        t.show_screen(next);
        assert_eq!(t.screen, Screen::Journal);
        assert!(t.pushed.is_empty());
        assert_eq!(t.top(), Screen::Journal);
        assert_eq!(t.cycle_full_screen_gui(true), Some(Screen::Map));
    }

    /// IsFullScreenPanelShown 0x00606DB0: the loot panel is the inventory's scene (8) in its container mode, one of the
    /// twelve; with no screen and no container nothing keeps the HUD.
    #[test]
    fn is_full_screen_panel_shown_0x00606db0_counts_the_loot_panel_as_the_inventory() {
        let mut t = Tree::default();
        assert!(!t.is_full_screen_panel_shown());
        t.container = Some(ContainerView::default());
        assert!(t.is_full_screen_panel_shown());
    }

    /// IsFullScreenPanelShown 0x00606DB0: a panel pushed over a screen that is none keeps the HUD too (the scene's shown
    /// byte +0xBC is read whichever way it came up).
    #[test]
    fn is_full_screen_panel_shown_0x00606db0_reads_a_pushed_panel() {
        let mut t = Tree {
            screen: Screen::MainMenu,
            ..Tree::default()
        };
        t.pushed.push(Screen::Journal);
        assert!(t.is_full_screen_panel_shown());
    }

    /// DisplayLastFullScreenGUIMessage 0x00611780 shows +0x1D0, the inventory until a menu of the ring was shown (the
    /// constructor's 8, 0x00613C99); a screen outside the ring is not kept (ShowAndPushScene 0x00610CE0).
    #[test]
    fn display_last_full_screen_gui_0x00611780_shows_the_last_ring_menu() {
        let mut t = Tree::default();
        assert_eq!(t.last_ring(), Screen::Inventory);
        t.show_screen(Screen::Journal);
        t.show_screen(Screen::Store);
        assert_eq!(t.last_ring(), Screen::Journal, "the store is no menu of the ring");
    }

    /// 0x00613C99: the ring's last (+0x1D0) starts at 8, the inventory's scene.
    #[test]
    fn dragon_age_gui_system_0x00613b40_the_rings_last_starts_at_the_inventory() {
        let t = Tree::default();
        assert_eq!(t.last_ring(), Screen::Inventory);
        assert_eq!(crate::gui::scenes::def(t.last_ring()).id, 8);
    }

    /// 0x00610CEE-0x00610CFB: a scene of the ring ([`CYCLE`]) pushed becomes the ring's last (+0x1D0), every one of them.
    #[test]
    fn show_and_push_scene_0x00610ce0_keeps_a_ring_scene_as_the_last() {
        for screen in CYCLE {
            let mut t = Tree::default();
            t.handle_message_push_gui_screen_message(screen);
            assert_eq!(t.last_ring(), screen);
        }
    }
}
