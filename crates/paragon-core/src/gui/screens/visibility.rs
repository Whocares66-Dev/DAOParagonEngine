//! Scene visibility, including the HUD and scenes outside the full-screen stack.

use super::{CREATION, START_MENU};
use crate::gui::full_screen::Screen;
use crate::gui::tree::{Hud, HudCall, IN_GAME, Tree};
use crate::gui::{GameMode, scenes};

/// The scenes up by a state of their own, not by the full-screen stack: the HUD's seven, the conversation's and the
/// slideshow's, the death screen, the loading and saving screens, the book's back and front, and character creation's.
const SHOWN_BY_STATE: [i32; 16] = [
    scenes::FLOATY_LAYER,
    scenes::NAV_BAR,
    scenes::ARMY_CONTROL,
    scenes::MINIMAP,
    scenes::PORTRAITS,
    scenes::QUICKBAR,
    scenes::NOTIFICATIONS,
    scenes::CONVERSATION,
    scenes::SLIDESHOW,
    scenes::DEATH_SCREEN,
    scenes::LOADING,
    scenes::LIGHT_LOADING,
    scenes::SAVING,
    scenes::BOOK_BACK,
    scenes::BOOK_FRONT,
    scenes::CHARGEN,
];

/// Whether a movie is one of the HUD's seven, which `ShowHud`, `HideHud` and `CloseHud` take together and the interface
/// key hides and shows (`ToggleMainInterfaceMessage` 0x00606720).
pub fn is_hud_movie(movie: &str) -> bool {
    movie_of_any(&scenes::HUD, movie)
}

/// Movies kept loaded while hidden. `HideHud` (0x00606D50) keeps the HUD movies unless the mode calls `CloseHud`
/// ([`crate::gui::views::hud_closed_on_mode`]). Tooltips stay up until shutdown.
/// `GameModeDialog::Leave` (0x006911C4) closes both Slideshow and Conversation.
/// Slideshow's FinishScene removes its input listeners and pops ConversationContext.
pub fn hidden_not_closed(movie: &str) -> bool {
    is_hud_movie(movie)
        || movie_of_any(&[scenes::TOOLTIPS], movie)
        || crate::gui::controller::is_console_hud_movie(movie)
}

/// Whether the movie is one of these scenes'.
fn movie_of_any(ids: &[i32], movie: &str) -> bool {
    ids.iter().filter_map(|id| scenes::by_id(*id)).any(|s| s.movie == movie)
}

impl Tree {
    /// Close creation's scene (1), returning whether it was open.
    pub fn close_creation(&mut self) -> bool {
        if self.front_end != CREATION {
            return false;
        }
        self.front_end = IN_GAME;
        true
    }

    /// `HandleMessage_ToggleMainInterfaceMessage` (0x00606720): the byte +0x1F8 (the interface is shown; 1 from the
    /// constructor, 0x00613CD6) picks the call, 0 `ShowHud` and 1 `HideHud`, and is then flipped. The byte is kept as
    /// its opposite, `interface_hidden`.
    pub fn toggle_main_interface(&mut self) -> HudCall {
        let call = if self.interface_hidden {
            HudCall::Show
        } else {
            HudCall::Hide
        };
        self.interface_hidden = !self.interface_hidden;
        call
    }

    /// Whether a movie's scene is up: a full-screen scene while it is shown (the inventory's also for the loot panel),
    /// the others by the state that shows them, and a movie that is no scene's always.
    pub fn screen_open(&self, name: &str) -> bool {
        let tree = self;
        if !crate::gui::controller::movie_allowed_in_mode(name, tree.controller.ui_mode()) {
            return false;
        }
        if tree.interface_hidden && (is_hud_movie(name) || crate::gui::controller::is_console_hud_movie(name)) {
            return false;
        }
        let game = tree.front_end == IN_GAME;
        match name {
            "guiachievementunlocked" => tree.up(Screen::AchievementUnlocked),
            "inventory" => game && tree.up(Screen::Inventory),
            "abilities" => game && tree.abilities_up(),
            // Pushed over the start menu by the pregame mode's enter or the menu's Credits.
            "credits" => tree.front_end == START_MENU && tree.up(Screen::Credits),
            // Campaign selection pushed over the start menu when Awakening is enabled (`LoadModule` 0x0051B8D0).
            "newgame" => tree.front_end == START_MENU && tree.up(Screen::NewGame),
            // The start menu pushes the load screen, options, Player Profile and downloadable content over itself.
            "saveload" | "optionsmenu" | "prccontentmanager" | "guicommunityfeatures" => {
                matches!(tree.front_end, START_MENU | IN_GAME) && tree.up(Screen::of_movie(name))
            }
            // GameModeDead's scene, up while the mode lasts.
            "deathscreen" => game && tree.game_mode == GameMode::Dead,
            // Scenes 0x3C and 0x3B, each its own movie (BookBack under the book's pages by its layer, BookFront over
            // them).
            "bookfront" => tree.bookback.front_up,
            "bookback" => tree.bookback.back_up,
            // After the start-up movies.
            "startmenu2" => tree.front_end == START_MENU && !tree.movie_playing,
            "chargen" => tree.front_end == CREATION,
            // The conversation's scene is up in the conversation and cutscene modes alone (GM_CONVERSATION 4,
            // GM_CUTSCENE 5). A script's cutscene shows the Conversation scene, not the Cutscene one (0x05,
            // cutscene.gfx): GameModeCutscene's enter calls the GUI's slot 0x88 (0x00692BE7), `ShowScene(4)`
            // (0x00610860), and its leave slot 0x8C, `CloseConversation` (0x00610870, `CloseScene(4)`). The movie's
            // subtitle is the cut's line. In dialogue, BeginConversation (0x0069159A) shows exactly one of the two
            // scenes. After the last slide the view is gone while the mode still waits to leave (0x006910D0).
            // Opening scene 4 then would give the final SelectResponse callback a new, unstarted movie where
            // FindMovie (0x0060ED7F) would have found none.
            "conversation" => {
                tree.game_mode == GameMode::Cutscene
                    || (tree.game_mode == GameMode::Dialog && tree.conversation.as_ref().is_some_and(|c| !c.slideshow))
            }
            // BeginSlideshow's conversation shows the Slideshow scene (0x30) in its place (dialogue mode's enter
            // 0x006913E0: the force byte +0x20D takes GUI slot 0x90, 0x00610880 = ShowScene(0x30)).
            "slideshow" => {
                tree.game_mode == GameMode::Dialog && tree.conversation.as_ref().is_some_and(|c| c.slideshow)
            }
            // The loading screen's scene, over the rest while the area is built (down once its outro closes it).
            "load_town" => tree.loading_up && !tree.loading_closed && !tree.loading_light && !tree.loading_map,
            "load_light" => tree.loading_up && !tree.loading_closed && tree.loading_light && !tree.loading_map,
            // The Saving scene, from the save's mode's enter until its movie's outro has ended.
            "savescreen" => tree.saving_up && !tree.saving_closed,
            // The HUD's scenes as the last mode change left them ([`crate::gui::views::hud_on_mode`]), and in GM_DEAD
            // not at all (the running game's scene list in the mode: Tooltips, PopupLayer and DeathScreen alone). The
            // alerts are not shown in a conversation, and in explore and combat a training mode under way hides them
            // (the mode change's HUD: the tutorial control's +0x88 != 0, then `HideScene(0x2C)`).
            "notifications" => {
                game && tree.game_mode != GameMode::Dead
                    && tree.hud == Hud::Up
                    && !(tree.training && matches!(tree.game_mode, GameMode::Explore | GameMode::Combat))
            }
            "quickbar" | "navbar" | "portraits" | "minimap" => game && tree.hud != Hud::Down,
            "battlemenu" => game && tree.game_mode != GameMode::Dead && tree.hud != Hud::Down,
            // Only show `radialquickbar` while the radial wheel is actually open so its center targeting reticule
            // (`Reticule_mc`) does not sit on screen during normal explore/combat. Because `hidden_not_closed` keeps
            // the player warm once loaded, subsequent LT presses open instantaneously.
            "radialquickbar" => {
                game && tree.game_mode != GameMode::Dead && tree.hud == Hud::Up && tree.controller.radial_open
            }
            "armycontrol" => game && tree.game_mode != GameMode::Dead && tree.hud != Hud::Down,
            // `CloseHud` (0x00606CF0) closes the floaty layer with the rest of the seven in every mode but explore,
            // combat, the GUI, creation, loading and the party picker's.
            "floatylayer" => game && tree.game_mode != GameMode::Dead && tree.hud == Hud::Up,
            // The popup layer's scene is shown for the whole run (`CClientExoApp::Initialize` 0x005DB7F0,
            // [`Tree::client_initialize_scenes`]) and again by a box where a pop closed it (0x0060BB60), whatever the
            // front end: the start menu's and character creation's boxes are its as the game's are. Up with no box, it
            // takes the pointer only where its movie draws (`MoviesUnderPoint` 0x00515560 hit-tests visible shapes).
            "popuplayer" => tree.up(Screen::PopupLayer),
            "tooltips" => true,
            other => match Screen::of_movie(other) {
                Screen::None => true,
                screen => game && tree.up(screen),
            },
        }
    }

    /// Every scene up by its id (script.ldf's `GUI_*`), each with whether it is the inventory as a container's view:
    /// what `ShowScene` (0x0060AEB0) raises EVENT_TYPE_GUI_OPENED for as each comes up, with a module loaded (so not at
    /// the start menu, whose pregame mode unloads the module, 0x0064CB9F). The popup layer is not counted, nor the
    /// tooltips (both shown for the whole run by `CClientExoApp::Initialize` 0x005DB7F0, with no module loaded).
    pub fn scenes_up(&self) -> Vec<(i32, bool)> {
        if self.front_end == START_MENU {
            return Vec::new();
        }
        let shown = |s: &scenes::Scene| match Screen::of_id(s.id) {
            Screen::None => SHOWN_BY_STATE.contains(&s.id) && self.screen_open(s.movie),
            Screen::PopupLayer => false,
            screen => self.up(screen),
        };
        scenes::SCENES
            .iter()
            .filter(|s| shown(s))
            .map(|s| (s.id, s.id == scenes::INVENTORY && self.container.is_some()))
            .collect()
    }
}
