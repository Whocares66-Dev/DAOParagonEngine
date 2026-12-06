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

use super::scenes;
use super::tree::Tree;
use super::views::Invoke;
use crate::gui::GameMode;
use crate::world::World;

/// The object of the popup layer's movie the engine calls (`PopupLayer.ShowDialogBoxFromGame`, the string at 0x00B02C90
/// pushed at 0x0060BBA3).
const POPUP_LAYER_OBJECT: &str = "PopupLayer";
/// The popup layer's method that shows the box the layer's attributes hold (0x00B02C90).
const SHOW_DIALOG_BOX_FROM_GAME: &str = "ShowDialogBoxFromGame";

/// The scenes that can be on the full-screen stack: the book's screens, the menus, and the popup layer a box shown
/// outside the GUI mode puts there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// No scene (the id -1).
    #[default]
    None,
    Inventory,
    CharacterRecord,
    LevelUp,
    /// The Escape menu (scene 0x14), and the screens it pushes over itself.
    MainMenu,
    SaveLoad,
    Journal,
    Map,
    WorldMap,
    /// The options (scene 0x11), pushed over the Escape menu or the start menu.
    Options,
    /// A merchant's store (scene 0x20), which OpenStore opens (#148).
    Store,
    /// The party picker (scene 0x1B, game mode 12), which ShowPartyPickerGUI opens (#147).
    PartyPicker,
    /// The Chanter's board (scene 0x16), which ShowChantersGUI opens (#153).
    Chanters,
    /// The tactics screen (scene 0x17, the book's).
    Tactics,
    /// The crafting screen (scene 0x26), which ShowCraftingGUI opens.
    Crafting,
    /// The credits (scene 0x3E), over the start menu.
    Credits,
    /// The skills (scene 0xD) and the spells or talents (scene 0xA): two scenes on one movie, `abilities`.
    Skills,
    SpellsTalents,
    /// The item examined (scene 0x3A, modal), pushed over the inventory, the store or the item upgrade.
    ItemExamine,
    /// The item upgrade (scene 0x25, the runes), which OpenItemUpgradeGUI opens.
    ItemUpgrade,
    /// The Fade map (scene 0x1F), which OpenFadeMap opens.
    FadeMap,
    /// FadeToBlackLoading (scene 0x22): the cover the party picker's exit shows before it closes.
    FadeToBlackLoading,
    /// The popup layer (scene 0x1E): the GUI mode's screen while a script's box is shown outside it
    /// (`ShowPendingDialogBox` 0x0060BA80), taken off without a close as the box closes (0x0060FB50).
    PopupLayer,
}

/// Every full-screen scene, [`Screen::None`] apart.
pub const SCREENS: [Screen; 22] = [
    Screen::Inventory,
    Screen::CharacterRecord,
    Screen::LevelUp,
    Screen::MainMenu,
    Screen::SaveLoad,
    Screen::Journal,
    Screen::Map,
    Screen::WorldMap,
    Screen::Options,
    Screen::Store,
    Screen::PartyPicker,
    Screen::Chanters,
    Screen::Tactics,
    Screen::Crafting,
    Screen::Credits,
    Screen::Skills,
    Screen::SpellsTalents,
    Screen::ItemExamine,
    Screen::ItemUpgrade,
    Screen::FadeMap,
    Screen::FadeToBlackLoading,
    Screen::PopupLayer,
];

/// The menus Tab and Shift+Tab step through, in order, wrapping (the ring the constructor fills at +0x1D4: scenes 0, 8,
/// 9, 0xF, 0x11, 0x14; 0x006164F8-0x0061671E).
pub const CYCLE: [Screen; 6] = [
    Screen::CharacterRecord,
    Screen::Inventory,
    Screen::Journal,
    Screen::Map,
    Screen::Options,
    Screen::MainMenu,
];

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

impl Screen {
    /// The scene's id (script.ldf's `GUI_*`); -1 for none.
    pub const fn id(self) -> i32 {
        match self {
            Self::None => -1,
            Self::CharacterRecord => 0x00,
            Self::Inventory => 0x08,
            Self::Journal => 0x09,
            Self::SpellsTalents => 0x0A,
            Self::Skills => 0x0D,
            Self::Map => 0x0F,
            Self::WorldMap => 0x10,
            Self::Options => 0x11,
            Self::MainMenu => 0x14,
            Self::SaveLoad => 0x15,
            Self::Chanters => 0x16,
            Self::Tactics => 0x17,
            Self::PartyPicker => 0x1B,
            Self::PopupLayer => 0x1E,
            Self::FadeMap => 0x1F,
            Self::Store => 0x20,
            Self::FadeToBlackLoading => 0x22,
            Self::ItemUpgrade => 0x25,
            Self::Crafting => 0x26,
            Self::LevelUp => 0x2E,
            Self::ItemExamine => 0x3A,
            Self::Credits => 0x3E,
        }
    }

    /// The scene of that id, none for one no full-screen scene has.
    pub fn of_id(id: i32) -> Self {
        SCREENS.into_iter().find(|s| s.id() == id).unwrap_or_default()
    }

    /// The scene's row in the constructor's table.
    pub fn scene(self) -> Option<&'static scenes::Scene> {
        scenes::by_id(self.id())
    }

    /// The scene's name, as the messages give it.
    pub fn name(self) -> &'static str {
        self.scene().map_or("", |s| s.name)
    }

    /// The scene's movie.
    pub fn movie(self) -> &'static str {
        self.scene().map_or("", |s| s.movie)
    }

    /// A book screen (its behaviour's book bit): the world blurred, the book drawn under it.
    pub fn book(self) -> bool {
        self.scene().is_some_and(|s| s.behaviour.book())
    }

    /// The name a scene's own movie gives it when it hides itself (`HideGUIScreen <class>`): the options' movie names
    /// its scene by its class, `OptionsMenu`; every other by the scene's name.
    pub fn class(self) -> &'static str {
        match self {
            Self::Options => OPTIONS_CLASS,
            other => other.name(),
        }
    }

    /// The scene a name is (`SceneIdByName` 0x00523ED0), or the options' class name, which its movie sends.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        if name == OPTIONS_CLASS {
            return Some(Self::Options);
        }
        let id = scenes::by_name(name)?.id;
        Some(Self::of_id(id)).filter(|s| *s != Self::None)
    }

    /// The scene a movie is (the skills' and the spells' share `abilities`: the skills' is answered); none for a movie
    /// that is no full-screen scene's.
    pub fn of_movie(movie: &str) -> Self {
        if movie == Self::Skills.movie() {
            return Self::Skills;
        }
        scenes::by_movie(movie).map_or(Self::None, |s| Self::of_id(s.id))
    }

    /// The menu after (`right`) or before this one in [`CYCLE`], wrapping; none for a screen not in it
    /// (`CycleFullScreenGUIRight` 0x00611890: (i + 1) mod n; Left 0x006117B0: (n + i - 1) mod n).
    pub fn cycled(self, right: bool) -> Option<Self> {
        let i = CYCLE.iter().position(|s| *s == self)?;
        let n = CYCLE.len();
        Some(CYCLE[if right { (i + 1) % n } else { (n + i - 1) % n }])
    }
}

/// The class name the options' movie gives its scene (`OptionsMenu`).
const OPTIONS_CLASS: &str = "OptionsMenu";

/// `DragonAgeGUISystem`'s full-screen stack and the shown bytes of its scenes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullScreenStack {
    /// The stack (+0x1E4), the last on top.
    ids: Vec<Screen>,
    /// The full-screen scenes shown (each scene's +0xBC): a scene pushed twice is shown once, and closed by the first
    /// pop.
    shown: Vec<Screen>,
    /// The last scene of the ring shown (+0x1D0).
    last_ring: Screen,
    /// The scenes closed whose movies are still to be told `FinishSceneFromGame`, in the order closed.
    closed: Vec<Screen>,
    /// The GUI mode's screen (`GameModeGUI` +0x98, `SetScreen` 0x007183C0) asked while a conversation or a cutscene
    /// holds the mode's request (the controller keeps it until that mode is over): the last one asked, shown then.
    waiting: Option<Screen>,
}

impl Default for FullScreenStack {
    /// The constructor's: an empty stack, and the inventory (8) as the ring's last (0x00613C99).
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            shown: Vec::new(),
            last_ring: Screen::Inventory,
            closed: Vec::new(),
            waiting: None,
        }
    }
}

impl FullScreenStack {
    /// `ShowAndPushScene` (0x00610CE0): kept as the ring's last when it is in the ring, shown, and pushed. A scene
    /// shown already is pushed all the same (`ShowScene` 0x0060AEB0 refuses it, the push at 0x00610D13 does not).
    pub fn show_and_push(&mut self, screen: Screen) {
        if screen == Screen::None {
            return;
        }
        if CYCLE.contains(&screen) {
            self.last_ring = screen;
        }
        self.show(screen);
        self.ids.push(screen);
    }

    /// `ShowOnlyFullScreen` (0x00611740): every scene popped, then this one shown and pushed.
    pub fn show_only(&mut self, screen: Screen) {
        self.pop_all();
        self.show_and_push(screen);
    }

    /// `PopFullScreen` (0x0060F1E0): the top closed and taken off; nothing on an empty stack.
    pub fn pop(&mut self) {
        if let Some(top) = self.ids.last().copied() {
            self.close(top);
            self.ids.pop();
        }
    }

    /// `PopAllFullScreens` (0x0060F240): popped until empty, the top first.
    pub fn pop_all(&mut self) {
        while !self.ids.is_empty() {
            self.pop();
        }
    }

    /// `HideAndUnstack` (0x0060FAC0): the scene closed, then every one of its ids taken off the stack, the others
    /// keeping their order.
    pub fn hide_and_unstack(&mut self, screen: Screen) {
        self.close(screen);
        self.ids.retain(|s| *s != screen);
    }

    /// Every id of the scene taken off with no close (`VectorRemoveValue` on +0x1E4, as `DialogBoxClosedMessage`
    /// 0x0060FB50 takes the popup layer off): the scene stays shown.
    pub fn remove(&mut self, screen: Screen) {
        self.ids.retain(|s| *s != screen);
    }

    /// The scene on top; none for an empty stack.
    pub fn top(&self) -> Screen {
        self.ids.last().copied().unwrap_or_default()
    }

    /// The scene at the stack's bottom, the one the others were pushed over; none for an empty stack.
    pub fn base(&self) -> Screen {
        self.ids.first().copied().unwrap_or_default()
    }

    /// The ids on the stack, the bottom first.
    pub fn ids(&self) -> &[Screen] {
        &self.ids
    }

    /// Whether the stack holds no id.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether the scene is shown (its +0xBC).
    fn is_up(&self, screen: Screen) -> bool {
        self.shown.contains(&screen)
    }

    /// The last scene of the ring shown, which `DisplayLastFullScreenGUIMessage` shows again.
    pub fn last_ring(&self) -> Screen {
        self.last_ring
    }

    /// The scene Tab or Shift+Tab shows: only with exactly one id on the stack and that id in the ring
    /// (`CycleFullScreenGUILeft` 0x006117B0, `Right` 0x00611890: the stack's count tested at 0x006117CC).
    pub fn cycled(&self, right: bool) -> Option<Screen> {
        match self.ids.as_slice() {
            [only] => only.cycled(right),
            _ => None,
        }
    }

    /// The scenes closed since the host last took them: each movie is to be told `_root.FinishSceneFromGame()`, then
    /// dropped unless its scene is shown again.
    pub fn take_closed(&mut self) -> Vec<Screen> {
        std::mem::take(&mut self.closed)
    }

    /// The screen asked for while a conversation or a cutscene held the GUI mode's request, taken to be shown now.
    pub fn take_waiting(&mut self) -> Option<Screen> {
        self.waiting.take()
    }

    /// The scenes closed and not yet taken.
    pub fn closed(&self) -> &[Screen] {
        &self.closed
    }

    /// `ShowScene` (0x0060AEB0) of a full-screen scene: nothing for one shown already. The stack is not touched: a
    /// scene shown so alone (the party picker's cover, 0x22, `GameModePartyPicker::Enter` 0x0076CF40) is up but on no
    /// stack, so it asks for no GUI mode ([`Tree::follow_gui_mode`]).
    pub fn show(&mut self, screen: Screen) {
        if !self.shown.contains(&screen) {
            self.shown.push(screen);
        }
    }

    /// `CloseScene` (0x00606650): a scene shown is closed (its `Close`, 0x00A55910: shown cleared, its movie finished);
    /// one not shown is left. The stack is not touched.
    pub fn close(&mut self, screen: Screen) {
        if let Some(at) = self.shown.iter().position(|s| *s == screen) {
            self.shown.remove(at);
            self.closed.push(screen);
        }
    }
}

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

/// The host's memory of the screens and the GUI mode between frames, for [`Tree::follow_gui_mode`].
#[derive(Clone, Copy, Debug, Default)]
pub struct GuiModeFollow {
    /// The screens asked the GUI mode at the last frame.
    asked: bool,
    /// The GUI mode's enter has been seen since it was asked for.
    entered: bool,
    /// The screens up are the death screen's own (its load screen), which ask no GUI mode.
    over_death: bool,
}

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

    /// `HandleMessage_SetFullScreenGUIMessage` (0x0060B260): a name that is no scene pops every screen (0x0060B27F);
    /// the world map is refused while its GUI status is 0 (`WorldMap::GetGuiStatus` 0x00700150, the `JZ` at
    /// 0x0060B299), with no screen changed; any other scene is shown alone (`ShowOnlyFullScreen`, the GUI mode's show
    /// of its screen). Under a conversation or a cutscene (`mode`) the mode's request waits, and the scene is kept as
    /// the mode's screen (`SetScreen` 0x0060B2C2 stores it however the request fares), shown when that mode is over
    /// ([`FullScreenStack::take_waiting`]). Answers the scene shown.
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
        if screen == Screen::WorldMap && world_map_status == 0 {
            return None;
        }
        if mode.is_dialog_or_cutscene() {
            self.full_screens.waiting = Some(screen);
            return None;
        }
        self.full_screens.show_only(screen);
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
        match self.handle_message_set_full_screen_gui_message(name, world_map_status, mode) {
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
        match Screen::named(name) {
            Some(screen) => {
                self.full_screens.show_and_push(screen);
                true
            }
            None => false,
        }
    }

    /// `HandleMessage_PopGUIScreenMessage` (0x0060F270): the top popped; the stack left empty finishes the mode
    /// (`FinishFullScreenGUIForMode` 0x0060B200).
    pub fn handle_message_pop_gui_screen_message(&mut self, world: &mut World) {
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
        if self.full_screens.is_empty() {
            world.finish_gui_mode();
        }
    }

    /// `HandleMessage_CycleFullScreenGUILeftMessage` (0x006117B0) and `...RightMessage` (0x00611890): with one ring
    /// scene alone on the stack, its neighbour shown alone (`ShowOnlyFullScreen`); else nothing. Answers the scene
    /// shown.
    pub fn handle_message_cycle_full_screen_gui_message(&mut self, right: bool) -> Option<Screen> {
        let next = self.full_screens.cycled(right)?;
        self.full_screens.show_only(next);
        Some(next)
    }

    /// `HandleMessage_DisplayLastFullScreenGUIMessage` (0x00611780): the last scene of the ring shown alone (the mode
    /// is asked for by the screen up, [`Self::follow_gui_mode`]). Answers the scene shown.
    pub fn handle_message_display_last_full_screen_gui_message(&mut self) -> Screen {
        let last = self.full_screens.last_ring();
        self.full_screens.show_only(last);
        last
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
    /// the box byte (+0x1FA) is left (only `ShowPendingDialogBox` sets it). The popup movie is the front, with the
    /// pointer and the keys, until the box's close ([`Self::handle_message_dialog_box_closed_message`]). Always handled
    /// (AL = 1 at 0x0060BBB0).
    pub fn handle_message_show_dialog_box_message(&mut self) -> bool {
        self.show_popup_layer(SHOW_DIALOG_BOX_FROM_GAME);
        true
    }

    /// What the box's show (0x0060BB60) and the item split's (0x0060B960) both do: the popup layer's scene shown where
    /// it is not, then its movie told to run `PopupLayer.<method>` with no argument; the box is up.
    pub fn show_popup_layer(&mut self, method: &str) {
        self.full_screens.show(Screen::PopupLayer);
        self.popup = true;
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

    /// `ShowPendingDialogBox` (0x0060BA80) outside the modes that show a box as they are (GUI, pregame, creation,
    /// dead): the GUI mode asked for with the popup layer as its screen, whose enter shows it alone
    /// (`GameModeGUI::SetScreen` 0x007183C0, `ShowOnlyFullScreen(0x1E)`).
    pub fn show_popup_layer_alone(&mut self) {
        self.full_screens.show_only(Screen::PopupLayer);
    }

    /// The GUI mode as the screens make it, once a frame: a full-screen screen up asks for it (`World::ask_gui_mode`),
    /// the last one gone finishes it (`World::finish_gui_mode`); its enter selects the screens' default character
    /// (`SelectDefaultCharacter` 0x0060C890, at 0x00718895); a mode that takes 3 away by itself (a conversation, a
    /// cutscene, a load) is its leave, which pops every screen (0x007188C0's call of `PopAllFullScreens` behind +0x95)
    /// unless the world map is the load's screen.
    ///
    /// Which screens ask: not the party picker's (its own mode, 12) nor the level-up's (character creation's, 11, shown
    /// by that mode's enter); and not the death screen's load screen, pushed with no mode asked
    /// (`PushGUIScreenMessage`), whose dead mode stays under it until its leave pops it. The loot panel is the
    /// inventory on the stack (`ShowInventoryGUIMessage` 0x0060C530 sets "Inventory" full screen).
    pub fn follow_gui_mode(&mut self, world: &mut World, follow: &mut GuiModeFollow) {
        let mode = world.game_mode_controller().mode();
        follow.over_death = crate::game_modes::screens::pushed_over_death(follow.over_death, mode, self.any_screen());
        // The popup layer on the stack (a box shown outside the modes that show one, `SetScreen(0x1E)`), not merely
        // shown: its scene is up the whole run (`CClientExoApp::Initialize`, [`Self::client_initialize_scenes`]).
        let asks = self.front_end == super::tree::IN_GAME
            && (self.full_screens.ids().contains(&Screen::PopupLayer)
                || (!matches!(self.full_screens.base(), Screen::PartyPicker | Screen::LevelUp)
                    && self.any_screen()
                    && !follow.over_death));
        // The screens as they stand now, which the switch's `OnGameModeChanged` asks of them.
        self.report_screens(world.interface_mut());
        if std::mem::replace(&mut follow.asked, asks) != asks {
            follow.entered = false;
            if asks {
                world.ask_gui_mode();
            } else {
                world.finish_gui_mode();
            }
            return;
        }
        if !asks {
            return;
        }
        if mode == GameMode::Gui && !follow.entered {
            follow.entered = true;
            let redirect = default_character_redirect(world);
            self.select_default_character(redirect);
        } else if mode != GameMode::Gui && follow.entered {
            follow.entered = false;
            let map_loading = mode == GameMode::Loading && world.interface().loading_world_map_asked;
            let map_loading = super::system::keeps_world_map_up(
                map_loading,
                self.up(Screen::WorldMap),
                world.world_map().travel_state().number(),
            );
            if !map_loading {
                self.pop_full_screens();
            }
        }
    }

    /// `GameModeGUI::Leave` (0x007188C0) popping every full-screen screen (the GUI's slot 0x40), behind the mode's byte
    /// +0x95, which the enter sets (0x0071880C) and the loading mode clears when the world map serves as the loading
    /// screen (0x006C60A8): every scene closed, the top first, and what the store, the Chanter's board and crafting
    /// held of the world let go with their scenes (`GUIStore::Close` 0x00729820 and the others' closes).
    pub fn pop_full_screens(&mut self) {
        self.full_screens.pop_all();
        self.store = None;
        self.chanters = None;
        self.crafting.recipes.clear();
    }

    /// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of
    /// the world they were over: the loot panel's container, the store, the party picker, the Chanter's board. The
    /// picker's cover, shown on no stack, is closed as the picker's leave closes it (`CloseScene(0x22)`,
    /// `GameModePartyPicker::Leave` 0x0076BEC0).
    pub fn close_screens(&mut self, world: &mut World) {
        self.full_screens.pop_all();
        self.full_screens.close(Screen::FadeToBlackLoading);
        self.handle_message_dialog_box_closed_message(world);
        self.saves.mode = 0;
        self.container = None;
        self.store = None;
        self.picker = None;
        self.chanters = None;
    }
}

/// `FinishFullScreenGUIForMode` (0x0060B200): in the GUI mode, its finish (`GameModeGUI::SetFinished`); in character
/// creation, its finish once the character's folder is made (`SaveGame::CreateCharacterFolder`, `character_folder` its
/// answer; `GameModeCharGen::SetFinished`); in any other mode nothing.
fn finish_full_screen_gui_for_mode(world: &mut World, character_folder: bool) {
    if !world.finish_gui_mode() {
        world.finish_chargen(character_folder);
    }
}

/// The creature `SelectDefaultCharacter` (0x0060C890) puts the screens on in the GUI mode where the controlled creature
/// is a summon: its summoner (0x0060C906, `GetSummonEffectObject`, the link collected by its type alone).
fn default_character_redirect(world: &World) -> Option<u32> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    world.effects(controlled).and_then(|o| {
        crate::game::effects::holder::summon_redirect(
            o.with_invalid(),
            controlled,
            crate::game::party::membership::in_pool(world, controlled),
            true,
        )
    })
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
