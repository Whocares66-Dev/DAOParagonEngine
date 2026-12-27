use super::{Screen, Tree};
use crate::gui::{GameMode, views::Invoke};
use crate::world::World;

/// The object of the popup layer's movie the engine calls (`PopupLayer.ShowDialogBoxFromGame`, the string at 0x00B02C90
/// pushed at 0x0060BBA3).
const POPUP_LAYER_OBJECT: &str = "PopupLayer";
/// The popup layer's method that shows the box the layer's attributes hold (0x00B02C90).
const SHOW_DIALOG_BOX_FROM_GAME: &str = "ShowDialogBoxFromGame";

/// What a `ToggleFullScreenGUIMessage` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggled {
    /// A name that is no scene: the message is not handled (0x0060F2BA).
    NotHandled,
    /// The scene was on top: every screen hidden, the mode finished.
    Hidden,
    /// The scene shown alone.
    Shown(Screen),
    /// The world map refused at its GUI status 0.
    Refused,
}

impl Tree {
    /// `HandleMessage_SetFullScreenGUIMessage` (0x0060B260): a name that is no scene pops every screen (0x0060B27F);
    /// the world map is refused while its GUI status is 0 (`WorldMap::GetGuiStatus` 0x00700150, the `JZ` at
    /// 0x0060B299), with no screen changed; any other scene is asked of the GUI mode (`SetGameMode(3)` at 0x0060B2B1)
    /// and kept as its screen (`GameModeGUI::SetScreen` 0x007183C0), which shows it alone (`ShowOnlyFullScreen`) at
    /// once only in the GUI mode (`mode`); in any other the mode's enter shows it ([`Tree::enter_gui_mode`]), after a
    /// conversation or a cutscene that holds the request. Answers the scene shown.
    pub fn handle_message_set_full_screen_gui_message(
        &mut self,
        name: &str,
        world_map_status: i32,
        mode: GameMode,
    ) -> Option<Screen> {
        let Some(screen) = Screen::named(name) else {
            self.full_screens.pop_all();
            return None;
        };
        self.set_full_screen(screen, world_map_status, mode)
    }

    /// Active full-screen cycle ring for the current UI mode (PC Tab ring vs console LT/RT Book NavBar).
    pub fn book_cycle(&self) -> &'static [Screen] {
        match self.controller.ui_mode() {
            crate::gui::controller::UiMode::Console => &super::CONSOLE_CYCLE,
            crate::gui::controller::UiMode::Pc => &super::CYCLE,
        }
    }

    fn set_full_screen(&mut self, screen: Screen, world_map_status: i32, mode: GameMode) -> Option<Screen> {
        if screen == Screen::WorldMap && world_map_status == 0 {
            return None;
        }
        if mode != GameMode::Gui {
            self.full_screens.waiting = Some(screen);
            return None;
        }
        let cycle = self.book_cycle();
        self.full_screens.show_only_in(screen, cycle);
        Some(screen)
    }

    /// `HandleMessage_ToggleFullScreenGUIMessage` (0x0060F2A0): a name that is no scene is not handled; the scene on
    /// top is hidden by the hide's own handler ([`Self::handle_message_hide_full_screen_gui_message`]); any other is
    /// set as `SetFullScreenGUIMessage` sets it.
    pub fn handle_message_toggle_full_screen_gui_message(
        &mut self,
        world: &mut World,
        name: &str,
        world_map_status: i32,
    ) -> Toggled {
        let Some(screen) = Screen::named(name) else {
            return Toggled::NotHandled;
        };
        if self.top() == screen {
            self.handle_message_hide_full_screen_gui_message(world, true);
            return Toggled::Hidden;
        }
        let mode = world.game_mode_controller().mode();
        match self.set_full_screen(screen, world_map_status, mode) {
            Some(shown) => Toggled::Shown(shown),
            None => Toggled::Refused,
        }
    }

    /// `HandleMessage_HideFullScreenGUIMessage` (0x0060B2E0): the mode finished first (`FinishFullScreenGUIForMode`
    /// 0x0060B200), then every screen popped. Always handled.
    pub fn handle_message_hide_full_screen_gui_message(&mut self, world: &mut World, character_folder: bool) -> bool {
        finish_full_screen_gui_for_mode(world, character_folder);
        self.full_screens.pop_all();
        true
    }

    /// `HandleMessage_PushGUIScreenMessage` (0x00610D20): the scene shown and pushed over the others, no mode asked; a
    /// name that is no scene is not handled (0x00610D3B).
    pub fn handle_message_push_gui_screen_message(&mut self, name: &str) -> bool {
        let cycle = self.book_cycle();
        match Screen::named(name) {
            Some(screen) => {
                self.full_screens.show_and_push_in(screen, cycle);
                true
            }
            None => false,
        }
    }

    /// `HandleMessage_PopGUIScreenMessage` (0x0060F270): the top popped; the stack left empty finishes the mode
    /// (`FinishFullScreenGUIForMode` 0x0060B200). The console's inventory over a loot window gives way to the window.
    pub fn handle_message_pop_gui_screen_message(&mut self, world: &mut World) {
        if self.full_screens.is_empty() && self.screen_open("startmenu2") {
            self.start_menu_back = true;
            return;
        }
        if self.inventory_over_loot() && self.top() == Screen::Inventory {
            self.inventory_over = None;
            return;
        }
        self.full_screens.pop();
        if self.full_screens.is_empty() {
            finish_full_screen_gui_for_mode(world, true);
        }
    }

    /// `HandleMessage_HideGUIScreenMessage` (0x0060FAF0): a name that is no scene does nothing (the id -1, 0x0060FB04);
    /// else the scene closed and taken off the stack (`HideAndUnstack` 0x0060FAC0), and the stack left empty finishes
    /// the GUI mode (`GameModeGUI::SetFinished` at 0x0060FB35).
    pub fn handle_message_hide_gui_screen_message(&mut self, world: &mut World, name: &str) {
        let Some(screen) = Screen::named(name) else {
            return;
        };
        self.full_screens.hide_and_unstack(screen);
        if screen == Screen::AchievementUnlocked {
            self.achievement_popup = None;
            return;
        }
        if self.full_screens.is_empty() {
            world.finish_gui_mode();
        }
    }

    /// `HandleMessage_CycleFullScreenGUILeftMessage` (0x006117B0) and `...RightMessage` (0x00611890): with one ring
    /// scene alone on the stack, its neighbour shown alone (`ShowOnlyFullScreen`); else nothing. Answers the scene
    /// shown.
    pub fn handle_message_cycle_full_screen_gui_message(&mut self, right: bool) -> Option<Screen> {
        let cycle = self.book_cycle();
        let next = self.full_screens.cycled_in(cycle, right)?;
        self.full_screens.show_only_in(next, cycle);
        Some(next)
    }

    /// `HandleMessage_DisplayLastFullScreenGUIMessage` (0x00611780): the last scene of the ring shown alone (the mode
    /// is asked for by the screen up, [`Self::follow_gui_mode`]). Answers the scene shown.
    pub fn handle_message_display_last_full_screen_gui_message(&mut self) -> Screen {
        let cycle = self.book_cycle();
        let last = self.full_screens.last_ring();
        let screen = if cycle.contains(&last) { last } else { Screen::Inventory };
        self.full_screens.show_only_in(screen, cycle);
        screen
    }

    /// `HandleMessage_DialogBoxClosedMessage` (0x0060FB50), which every dialog result sends: the popup layer taken off
    /// the stack with no close, the GUI mode finished when the stack is then empty, and the box no longer up (+0x1FA);
    /// the popup movie lets the pointer and the keys go.
    pub fn handle_message_dialog_box_closed_message(&mut self, world: &mut World) {
        self.full_screens.remove(Screen::PopupLayer);
        if self.full_screens.is_empty() {
            world.finish_gui_mode();
        }
        world.interface_mut().popup_up = false;
        self.popup = false;
    }

    /// `HandleMessage_ShowDialogBoxMessage` (0x0060BB60), where a movie's own box (`Popups.ShowDialogBox`'s
    /// `GUI.ShowDialogBox`) and the engine's (`ShowPendingDialogBox` 0x0060BA80, its send at 0x0060BB2A) both come: the
    /// popup layer's scene (0x1E, `Scene` through slot 0x60 at 0x0060BB6B) shown where it is not (its shown byte +0xBC
    /// tested at 0x0060BB73, `GUIScene::OnShow` 0x00A55820 through slot 0x14 at 0x0060BB83), then its movie told
    /// `PopupLayer.ShowDialogBoxFromGame` (0x0060BBAA). Nothing of the front end or the mode is read: the start menu's
    /// and character creation's boxes are shown as the game's are. The scene is not pushed, no mode is asked for and
    /// the box byte (+0x1FA) is left (only `ShowPendingDialogBox` sets it). The movie's box holds the keys by its own
    /// input context ([`Self::show_popup_layer`]). Always handled
    /// (AL = 1 at 0x0060BBB0).
    pub fn handle_message_show_dialog_box_message(&mut self) -> bool {
        self.show_popup_layer(SHOW_DIALOG_BOX_FROM_GAME);
        true
    }

    /// What the box's show (0x0060BB60) and the item split's (0x0060B960) both do: the popup layer's scene shown where
    /// it is not, then its movie told to run `PopupLayer.<method>` with no argument. The movie's box then holds the
    /// keys by its own input context (`ShowDialogBox` pushes `GUIPopup`, `HideDialogBox` pops it) and the pointer by
    /// its shape in front; nothing here holds them.
    pub fn show_popup_layer(&mut self, method: &str) {
        self.full_screens.show(Screen::PopupLayer);
        self.invokes
            .push(Invoke::new(Screen::PopupLayer.movie(), POPUP_LAYER_OBJECT, method));
    }

    /// `CClientExoApp::Initialize` (0x005DB7F0) ends by showing two scenes for the whole run (the GUI system's slot
    /// 0x34, `ShowScene` 0x0060AEB0, called at 0x005DC150 with 0x2D and at 0x005DC165 with 0x1E): the tooltips, which
    /// [`Tree::screen_open`] has up the whole run, and the popup layer, shown here. Only `ShutdownGame` (0x005D7180)
    /// closes them by id (slot 0x38, `CloseScene` 0x00606650, at 0x005D71C7 and 0x005D71D2); the popup layer is
    /// otherwise closed only by a pop while it is on the stack (a box shown outside the modes that show one as they
    /// are), and shown again by the next box.
    pub fn client_initialize_scenes(&mut self) {
        self.full_screens.show(Screen::PopupLayer);
    }
}

/// `FinishFullScreenGUIForMode` (0x0060B200): in the GUI mode, its finish (`GameModeGUI::SetFinished`); in character
/// creation, its finish once the character's folder is made (`SaveGame::CreateCharacterFolder`, `character_folder` its
/// answer; `GameModeCharGen::SetFinished`, [`World::finish_chargen`], which says what of that branch is not ported); in
/// any other mode nothing.
pub(crate) fn finish_full_screen_gui_for_mode(world: &mut World, character_folder: bool) {
    if !world.finish_gui_mode() {
        world.finish_chargen(character_folder);
    }
}
