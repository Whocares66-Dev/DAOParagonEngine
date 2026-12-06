//! Which of the game's scenes are up, as the GUI system holds them, and the system's small messages over the tree.
//!
//! A scene is up when its own show has run and no close or hide since (`GUIScene` +0xBC): the full-screen scenes by their
//! stack ([`super::full_screen`]); the HUD's seven by the last mode change and the interface key; the conversation's, the
//! death screen's, the loading and saving screens' and the book's by the state that showed them ([`Tree::screen_open`]).
//! [`Tree::scenes_up`] lists every scene up by its id, which the scripts are told of as each comes up
//! ([`super::system::gui_opened`], EVENT_TYPE_GUI_OPENED from `ShowScene` 0x0060AEB0). The rest of this file is the
//! system's messages that are not the stack's: an attribute a movie sets, the book's and the drag's messages, the save
//! screen's hero, the credits and the pregame mode's enter.

use super::full_screen::Screen;
use super::mode_effects::{CreditEntry, return_to_start_menu_credits_name};
use super::tree::{Hud, HudCall, IN_GAME, Tree};
use super::{GameMode, scenes};

/// The front end's value at the start menu.
const START_MENU: u8 = 0;
/// The front end's value in character creation.
const CREATION: u8 = 1;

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

/// Whether a movie's scene is hidden and kept rather than closed when it goes down (`HideScene` 0x006066F0, the scene's
/// hide-keep 0x00A55990): the HUD's seven (`HideHud` 0x00606D50; `CloseHud` 0x00606CF0 closes them instead,
/// [`crate::gui::views::hud_closed_on_mode`]), the slideshow (0x00610880 and its hide), and the tooltips, which no
/// function of the exe shows, hides or closes by id: they are up the whole game. Not the conversation's: its show closes
/// the old movie first (`GUIConversation::OnShow` 0x00733840 calls `GUISystem::CloseScreen("conversation")`), so each
/// show is a fresh movie.
pub fn hidden_not_closed(movie: &str) -> bool {
    is_hud_movie(movie) || movie_of_any(&[scenes::SLIDESHOW, scenes::TOOLTIPS], movie)
}

/// Whether the movie is one of these scenes'.
fn movie_of_any(ids: &[i32], movie: &str) -> bool {
    ids.iter().filter_map(|id| scenes::by_id(*id)).any(|s| s.movie == movie)
}

impl Tree {
    /// `HandleMessage_ToggleMainInterfaceMessage` (0x00606720): the byte +0x1F8 (the interface is shown; 1 from the
    /// constructor, 0x00613CD6) picks the call, 0 `ShowHud` and 1 `HideHud`, and is then flipped. The byte is kept as its
    /// opposite, `interface_hidden`.
    pub fn toggle_main_interface(&mut self) -> HudCall {
        let call = if self.interface_hidden {
            HudCall::Show
        } else {
            HudCall::Hide
        };
        self.interface_hidden = !self.interface_hidden;
        call
    }

    /// Whether a movie's scene is up: a full-screen scene while it is shown (the inventory's also for the loot panel), the
    /// others by the state that shows them, and a movie that is no scene's always.
    pub fn screen_open(&self, name: &str) -> bool {
        let tree = self;
        if tree.interface_hidden && is_hud_movie(name) {
            return false;
        }
        let game = tree.front_end == IN_GAME;
        match name {
            "inventory" => game && tree.up(Screen::Inventory),
            "abilities" => game && tree.abilities_up(),
            // Pushed over the start menu by the pregame mode's enter or the menu's Credits.
            "credits" => tree.front_end == START_MENU && tree.up(Screen::Credits),
            // The start menu pushes the load screen and the options over itself (StartMenu.as's LoadGame and Options).
            "saveload" | "optionsmenu" => {
                matches!(tree.front_end, START_MENU | IN_GAME) && tree.up(Screen::of_movie(name))
            }
            // GameModeDead's scene, up while the mode lasts.
            "deathscreen" => game && tree.game_mode == GameMode::Dead,
            // Scenes 0x3C and 0x3B, each its own movie (BookBack under the book's pages by its layer, BookFront over them).
            "bookfront" => tree.bookback.front_up,
            "bookback" => tree.bookback.back_up,
            // After the start-up movies.
            "startmenu2" => tree.front_end == START_MENU && !tree.movie_playing,
            "chargen" => tree.front_end == CREATION,
            // The conversation's scene is up in the conversation and cutscene modes alone (GM_CONVERSATION 4, GM_CUTSCENE 5).
            // A script's cutscene shows the Conversation scene, not the Cutscene one (0x05, cutscene.gfx): GameModeCutscene's
            // enter calls the GUI's slot 0x88 (0x00692BE7), `ShowScene(4)` (0x00610860), and its leave slot 0x8C,
            // `CloseConversation` (0x00610870, `CloseScene(4)`). The movie's subtitle is the cut's line.
            "conversation" => {
                tree.game_mode.is_dialog_or_cutscene() && !tree.conversation.as_ref().is_some_and(|c| c.slideshow)
            }
            // BeginSlideshow's conversation shows the Slideshow scene (0x30) in its place (dialogue mode's enter 0x006913E0:
            // the force byte +0x20D takes GUI slot 0x90, 0x00610880 = ShowScene(0x30)).
            "slideshow" => {
                tree.game_mode == GameMode::Dialog && tree.conversation.as_ref().is_some_and(|c| c.slideshow)
            }
            // The loading screen's scene, over the rest while the area is built.
            "load_town" => tree.loading_up && !tree.loading_light && !tree.loading_map,
            "load_light" => tree.loading_up && tree.loading_light && !tree.loading_map,
            // The Saving scene, from the save's mode's enter until its movie's outro has ended.
            "savescreen" => tree.saving_up,
            // The HUD's scenes as the last mode change left them ([`crate::gui::views::hud_on_mode`]), and in GM_DEAD not at
            // all (the running game's scene list in the mode: Tooltips, PopupLayer and DeathScreen alone). The alerts are
            // not shown in a conversation, and in explore and combat a training mode under way hides them (the mode
            // change's HUD: the tutorial control's +0x88 != 0, then `HideScene(0x2C)`).
            "notifications" => {
                game && tree.game_mode != GameMode::Dead
                    && tree.hud == Hud::Up
                    && !(tree.training && matches!(tree.game_mode, GameMode::Explore | GameMode::Combat))
            }
            "quickbar" | "portraits" | "minimap" | "navbar" => game && tree.hud != Hud::Down,
            "armycontrol" => tree.game_mode != GameMode::Dead && tree.hud != Hud::Down,
            // `CloseHud` (0x00606CF0) closes the floaty layer with the rest of the seven in every mode but explore, combat,
            // the GUI, creation, loading and the party picker's.
            "floatylayer" => tree.game_mode != GameMode::Dead && tree.hud == Hud::Up,
            other => match Screen::of_movie(other) {
                Screen::None => true,
                screen => game && tree.up(screen),
            },
        }
    }

    /// Every scene up by its id (script.ldf's `GUI_*`), each with whether it is the inventory as a container's view: what
    /// `ShowScene` (0x0060AEB0) raises EVENT_TYPE_GUI_OPENED for as each comes up, with a module loaded (so not at the start
    /// menu, whose pregame mode unloads the module, 0x0064CB9F). The popup layer is not counted (its scene is shown once
    /// for the game), nor the tooltips (never shown by id).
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

    /// `GuiFSCommand::SetValue` 0x0051BD40: the path up to the first space, the rest the value (with no space both the
    /// whole argument; [`super::gui::gui_fs_command_set_value`](crate::gui::system::gui_fs_command_set_value)), set on the attribute (nothing for a path the tree lacks);
    /// nothing is answered. What a player's or party's attribute needs of the world is the message returned.
    pub fn set_value(&mut self, args: &str) -> Option<String> {
        let (path, value) = super::system::gui_fs_command_set_value(args);
        self.set_attribute(path, value)
    }

    /// `GuiFSCommand::SetValueUnicode` 0x0051F6E0: the UTF-8 argument, to its first NUL, cut as `SetValue` cuts it and the
    /// value decoded to 16-bit units ([`super::gui::gui_fs_command_set_value_unicode`](crate::gui::system::gui_fs_command_set_value_unicode)), set on the attribute as
    /// [`Self::set_value`] sets it (slot +0x28, 0x0051F872; nothing for a path the tree lacks); nothing is answered.
    pub fn set_value_unicode(&mut self, args: &str) -> Option<String> {
        let (path, value) = super::system::gui_fs_command_set_value_unicode(args);
        self.set_attribute(path, &value)
    }

    /// The attribute the path names set from the value (the slot +0x28 that `SetValue` 0x0051BD40 calls at 0x0051BDED and
    /// `SetValueUnicode` 0x0051F6E0 at 0x0051F872). What a player's or party's attribute needs of the world is the message
    /// returned.
    pub fn set_attribute(&mut self, path: &str, value: &str) -> Option<String> {
        let tree = self;
        // A number attribute takes NaN (a layout not yet made) as 0.
        let value = if value == "NaN" { "0" } else { value };
        if matches!(path, "Player.MapZoom" | "Player.LegendVisible") {
            // The player's attributes (CCPlayer +0x64 and +0x74, saved as 16295 and 16296), which the map's movie sets
            // (Map.as), set in the world by the message and read back through the tree.
            if path == "Player.MapZoom" {
                tree.map_zoom = value.parse().unwrap_or(tree.map_zoom);
            } else {
                tree.legend_visible = matches!(value, "true" | "1");
            }
            return Some(format!("{path} {value}"));
        }
        if matches!(path, "Party.QuickbarLocked" | "Party.QuickbarExpandValue") {
            // The party's attributes (CCParty +0x94 and +0xB4, saved as 16292 and 16310), set in the world by the message
            // and read back through the tree.
            if path == "Party.QuickbarLocked" {
                tree.quickbar_locked = matches!(value, "true" | "1");
            } else {
                tree.quickbar_expand = value.parse().unwrap_or(0.0);
            }
            return Some(format!("{path} {value}"));
        }
        if path == "Party.HoldPositions" {
            // The party's own value, set in the world by the message, read back through the tree.
            tree.hold = matches!(value, "true" | "1");
            return Some(format!("Party.HoldPositions {value}"));
        }
        if let Some(name) = path.strip_prefix("GUIJournal.") {
            // The scene's own attributes; a name it has not is the engine's missing path, which takes nothing.
            tree.journal_scene.set(name, value);
        } else if !super::panels::approval::set(&mut tree.alerts, path, value) {
            // The Background slider's setter also writes the party hero (0x007FF450), in the world by the message.
            let message = super::portrait::background_set(tree, path, value)
                .map(|v| format!("{} {v}", super::portrait::BACKGROUND_SET));
            tree.written.insert(path.to_owned(), value.to_owned());
            return message;
        }
        None
    }

    /// The book's messages, which bookback.gfx and bookfront.gfx send: `GUIBookback.ShowBookContents` (0x00716A40: the
    /// pages may show), `ShowBookFront` (0x007170C0), `HideBookFront` (0x00717100) and `HideBookBack` (0x00717120, at the
    /// end of the book's outro). True where it was one of them. `travel_state` is the world map's travel state, which the
    /// front's show reads.
    ///
    /// `GUI::GUIBookback::RegisterHandler_ShowBookContentsMessage` (0x007172A0) is this routing for its message: the class
    /// `ShowBookContentsMessage` (its name, `GetName` 0x00716C90) is registered to GUIBookback's `HandleMessage`
    /// (0x00716A40). `RegisterHandler_ShowBookFrontMessage` (0x00717320) is the same for `ShowBookFrontMessage`
    /// (0x007170C0, [`crate::gui::views::BookBack::show_book_front`]), `RegisterHandler_HideBookFrontMessage` (0x007173A0) for
    /// `HideBookFrontMessage` (0x00717100, [`crate::gui::views::BookBack::hide_book_front`]) and
    /// `RegisterHandler_HideBookBackMessage` (0x00717420) for `HideBookBackMessage` (0x00717120,
    /// [`crate::gui::views::BookBack::hide_book_back`]).
    pub fn book_message(&mut self, message: &str, travel_state: u8) -> bool {
        let name = message.trim();
        let name = name.strip_prefix("GUIBookback.").unwrap_or(name);
        match name {
            "ShowBookContents" | "ShowBookContentsMessage" => self.bookback.show_contents = true,
            "ShowBookFront" | "ShowBookFrontMessage" => self.bookback.show_book_front(Some(travel_state)),
            "HideBookFront" | "HideBookFrontMessage" => self.bookback.hide_book_front(),
            "HideBookBack" | "HideBookBackMessage" => {
                let shown = self.book_up();
                self.bookback.hide_book_back(shown);
            }
            _ => return false,
        }
        true
    }

    /// The book's show and hide on `GUIBookback`'s switches: going away, or going up on a back not shown, it starts with
    /// its contents hidden (`SetShowBookBack(false)` 0x0060B1CD, OnShow 0x007169D0, Close 0x00717090), until its frame 2 asks for them
    /// ([`Self::book_message`]). The world map serving as the loading screen (`GameModeLoading::UseWorldMapAsScreen`
    /// 0x006C60D5) turns the black backing on, its close (0x0072EF61) off. `was_up` and `was_map` are the book's and the
    /// world map's state at the last call, kept by the caller.
    pub fn book_scene(&mut self, was_up: &mut bool, was_map: &mut bool) {
        let t = self;
        let up = t.book_up();
        if up != *was_up {
            *was_up = up;
            // `SetShowBookBack` (0x0060B1A0): the book's scenes shown with the screen, its contents hidden when it goes.
            if up {
                // OnShow (0x007169D0) hides the contents only on a back not yet shown (+0xBC, JNZ 0x007169DA);
                // `SetShowBookBack(true)` itself leaves them (JNZ 0x0060B1BC).
                if !t.bookback.back_up {
                    t.bookback.show_contents = false;
                }
                t.bookback.book_shown();
            } else {
                t.bookback.book_hidden();
            }
        }
        let map = t.up(Screen::WorldMap);
        if t.loading_map && t.loading_up && map {
            t.bookback.show_black = true;
        }
        if *was_map && !map {
            t.bookback.show_black = false;
        }
        *was_map = map;
    }

    /// The external drag's messages, as `DragonAgeGUISystem` registers them: `StartDraggingMessage` to its handler
    /// 0x0060F3D0 (`RegisterHandler_StartDraggingMessage` 0x0060F9A0) and `StopDraggingMessage` to 0x0060F5E0. `GUI.Dragging`
    /// is set or cleared; the movies' side (Tooltips told, the front movie recorded and told) is the host's, where the
    /// pointer is. True where the message was one of them.
    pub fn drag_message(&mut self, message: &str) -> bool {
        let mut words = message.split_whitespace();
        match words.next() {
            Some("GUI.StartDragging" | "StartDragging") => {
                // The message's two floats, 0.0 where it has none (as `CreateDefault` 0x00607EA0 makes them).
                let mut float = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
                let x = float();
                let y = float();
                self.drag.start((x, y));
                true
            }
            Some("GUI.StopDragging" | "StopDragging") => {
                // The message's bool, the byte its field holds (false where it has none, as `CreateDefault` 0x00607F10
                // makes it).
                let value = words.next().and_then(|w| w.parse::<u8>().ok()).is_some_and(|b| b != 0);
                self.drag.stop(value);
                true
            }
            _ => false,
        }
    }

    /// `SaveLoad.SelectHero <n>` (`SaveLoadProxy::HandleMessage_SelectHeroMessage` 0x006D1790): the hero the save screen lists
    /// the saves of, an index of 0 or more inside the hero list (0x006D179D, 0x006D17C6) with a hero there (0x006D17E9) taken
    /// (its name and save folder, one value here: the ledger's note on 0x006D1817). The engine delivers a movie's `SendMessage`
    /// synchronously (0x0051B5E0 → `Messages::Send` 0x004D20C0; DAOLib dev/GUI.md), and saveload's `ConfirmHero` plays the
    /// Load scene straight after its send, whose `PlayerName_mc` reads `SaveLoad.CurrentHero` as it is made (SaveLoad.as).
    /// The caller lists the saves again at once, for any index, a bad one included (`RefreshSaves` called unconditionally,
    /// 0x006D1838). An index past the list is left.
    pub fn hero_selected(&mut self, message: &str) {
        if let Some(h) = message
            .strip_prefix("SaveLoad.SelectHero ")
            .and_then(|n| n.trim().parse::<usize>().ok())
            .and_then(|i| self.saves.heroes.get(i))
        {
            self.saves.hero = h.folder.clone();
            // CurrentHero takes the entry's Name with it, over a name `ChooseHero` (0x006CBF10) gave it from the party's
            // hero (0x006CC016).
            self.saves.hero_name = None;
        }
    }

    /// `SaveLoadProxy::HandleMessage_SelectHeroMessage` (0x006D1790): the hero at the message's index is chosen
    /// ([`Tree::hero_selected`]), then the saves are listed again (`RefreshSaves` 0x006D1160, called at 0x006D1838 whatever
    /// the index), `refresh_saves` being the caller's listing from the install. The hero list is not made again (no
    /// `RefreshHeroes` 0x006CFB60) and the mode is not touched. The message is handled (`MOV AL, 1` at 0x006D183E).
    pub fn handle_message_select_hero_message(&mut self, message: &str, refresh_saves: impl FnOnce(&mut Tree)) -> bool {
        self.hero_selected(message);
        refresh_saves(self);
        true
    }

    /// `SaveLoadProxy::HandleMessage_RefreshHeroesMessage` (0x006D0890): the hero list made again, every character's
    /// (`RefreshHeroes(0)` 0x006CFB60, the `PUSH 0` at 0x006D0890: no narrowing for the import), `heroes` being the caller's
    /// making of it from the install. `RefreshHeroes` empties the list first (`ClearHeroList` 0x006CE9D0, the list at +0x150
    /// alone), so the list is `heroes` and nothing of the one before; the hero chosen, the mode and the saves' list stay as
    /// they were (no `RefreshSaves` 0x006D1160). The message is handled (`MOV AL, 1` at 0x006D0897).
    ///
    /// Left: the `RET 0x4` (0x006D0899) pops the message's pointer, which the handler never reads; here the message is
    /// matched by its name before the call.
    pub fn handle_message_refresh_heroes_message(&mut self, heroes: Vec<super::tree::HeroEntry>) -> bool {
        self.saves.heroes = heroes;
        true
    }

    /// The save screen's description as the movie wrote it (`SaveLoad.SaveName`, the proxy's +0x10C): the name a manual save
    /// is begun with.
    pub const SAVE_NAME: &str = "SaveLoad.SaveName";

    /// `SaveLoadProxy::HandleMessage_SaveGameMessage` (0x006D1C60) once its save is begun
    /// ([`crate::save::ask::ask_for_save`] gave the slot, `BeginSave` 0x005D7FC0 called at 0x006D1E0C):
    /// the description (+0x10C, [`Tree::SAVE_NAME`]) set to the empty string (slot 0x54 at 0x006D1E1D), then
    /// `SetMode(0)` (0x006D1A50, the CALL at 0x006D1E23: the mode 0 and the saves cleared). A kind other than 0 also empties
    /// the description before the save (0x006D1DEC), which is why only a manual save is begun with one.
    pub fn save_game_begun(&mut self) {
        self.written.insert(Self::SAVE_NAME.to_owned(), String::new());
        self.saves.set_mode(crate::gui::panels::saves::MODE_NONE, None, |_| {});
    }

    /// The start menu's Credits: `GameModePregame.RefreshCreditEntries` makes the list (0x0064D7A0, `entries` its making),
    /// `GameModePregame.ShowCredits <n>` shows entry n (0x0064D050). True where it was one.
    pub fn credit_message(&mut self, message: &str, entries: impl FnOnce() -> Vec<CreditEntry>) -> bool {
        if message == "GameModePregame.RefreshCreditEntries" {
            self.credit_entries = entries();
            return true;
        }
        let Some(args) = message.strip_prefix("GameModePregame.ShowCredits") else {
            return false;
        };
        let n: i32 = args.trim().parse().unwrap_or(0);
        // The entries' list (RefreshCreditEntries 0x0064D7A0, made by the movie's message before it); an `n` outside it
        // does nothing (0x0064D09F, the name copied into the scene at 0x0064D0A2). The scene lookup (screen 0x3E, slot
        // 0x60, `JZ` at 0x0064D06C) always finds the credits screen here, so that skip never occurs.
        let shown = super::mode_effects::handle_message_show_credits_message(&self.credit_entries, n)
            .map(|(name, chargen)| (name.to_owned(), chargen));
        let Some((name, chargen)) = shown else {
            return true;
        };
        self.credits_chargen = chargen; // the music object's +0x95 = (n != 0)
        self.credits_name = name;
        if !self.up(Screen::Credits) {
            self.full_screens.show_and_push(Screen::Credits);
        }
        true
    }

    /// `GameModePregame::Enter` (0x0064CB50) on the tree, the start menu shown: the scene the pregame data holds (+0x84) is
    /// pushed when it is not -1 (`CMP -1` at 0x0064CCCF, `ShowAndPushScene` 0x00610CE0 at 0x0064CCD7), and taken, so the menu
    /// shown again pushes nothing. The data's scene is the credits' (62) or -1 and no other: `ReturnToStartMenu` (0x005DD310,
    /// [`crate::world::World::return_to_start_menu`]) and a failed load ([`crate::world::World::fail_load`]) are all that make the data, and a
    /// tree no enter was filed on holds 0, which is none too. The credits are shown with the file `ReturnToStartMenu` names
    /// (0x005DD403 to 0x005DD4CF, [`return_to_start_menu_credits_name`] over the module's name it kept,
    /// `pregame_credits_module`, the options' `language` and the resource manager's `has_resource`): the base game's `dao`
    /// unless the module has its own. Answers the
    /// theme the enter sets, [`PREGAME_THEME`] (`SetTheme` 0x005BB510 with false at 0x0064CC91), for the host's music.
    ///
    /// The rest of the enter is where its state is: the base enter, the box of the data (+0x88, `ShowPopup` at 0x0064CCC4)
    /// and the cleared requests in `World::switch_taken`; the input group in [`crate::input::contexts::mode_group`];
    /// `ResetForPregame` (0x006D0720 at 0x0064CC20) in [`crate::gui::views::SaveView::reset_for_pregame`]; `[Movies] FirstRun`
    /// cleared and saved (0x0064CCE2) in the options' `end_first_run`; the start menu's
    /// scene shown (the GUI system's slot 0x78, `ShowStartMenu` 0x00610820, at 0x0064CC0F) is the tree's `front_end` 0.
    ///
    /// Left: the module's unload (`UnloadModule` 0x005D6A50 at 0x0064CB9F), the host's start over, which makes the script
    /// world again from the install's files; `ShowStartMenuContents` cleared (the bool at +0x8C, slot 0x54 with 0 at
    /// 0x0064CB88), which `GameModePregame::Update` (0x0064CD20) sets again once the core rim files are loaded: nothing
    /// loads under Paragon's menu, so the tree answers it 1 at once; the movie player stopped (`g_graphics` slot 0xC0, its
    /// slot 0x18 at 0x0064CC3C): `GameModeMovie::Finish` (0x006DC040) stops it before the menu's mode is asked for, and the
    /// host's menu waits on `movie_playing`; and the player's slot 0x30 with 1 (0x0064CC57; 0 at the leave, 0x0064CFAD),
    /// a flag of the exe's movie player that Paragon's video has not.
    pub fn game_mode_pregame_enter(&mut self, language: &str, has_resource: impl Fn(&str) -> bool) -> &'static str {
        let credits = Screen::Credits.id();
        let module = self.pregame_credits_module.take();
        if std::mem::replace(&mut self.pregame_scene, NO_PREGAME_SCENE) == credits {
            // The scene's +0xF8 name, written by `ReturnToStartMenu` (0x005DD4CF).
            self.credits_name = return_to_start_menu_credits_name(module.as_deref(), language, has_resource);
            self.full_screens.show_and_push(Screen::Credits); // CALL 0x00610CE0 at 0x0064CCD7
        }
        PREGAME_THEME
    }
}

/// The pregame data's scene for none (`CMP EAX, -0x1` at 0x0064CCCF; `ReturnToStartMenu` 0x005DD310 files it without
/// credits).
pub const NO_PREGAME_SCENE: i32 = -1;

/// The theme `GameModePregame::Enter` (0x0064CB50) sets: the string at 0x00B06C0C, `SetTheme` with false at 0x0064CC91.
pub const PREGAME_THEME: &str = "music/_menu";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::Interface;

    /// The HUD's seven movies, in `ShowHud`'s order.
    const HUD_MOVIES: [&str; 7] = [
        "floatylayer",
        "navbar",
        "armycontrol",
        "minimap",
        "portraits",
        "quickbar",
        "notifications",
    ];
    use crate::gui::mode_effects::{BASE_CREDITS_ENTRY, credits_file_name};
    use crate::gui::tree::{BookBack, ItemView, StoreView};
    use crate::world::World;

    /// A tree with a book screen (the skills) up in game: `book_up` holds.
    fn book_tree() -> Tree {
        let mut t = Tree {
            front_end: 2,
            ..Tree::default()
        };
        t.full_screens.show_only(Screen::Skills);
        assert!(t.book_up());
        t
    }

    /// A book scene's close (the book bit, 8, tested at 0x00A5595E) calls `SetShowBookBack(false)` (GUI system slot 0x64
    /// with 0, 0x00A55987): `GUI.ShowBookBack` reads 0 and the book's contents are hidden (0x0060B1D1).
    #[test]
    fn gui_scene_close_0x00a55910_of_a_book_scene_clears_show_book_back() {
        let mut t = book_tree();
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        t.book_message("ShowBookContents", 0);
        assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
        assert!(t.bookback.show_contents);
        t.pop_full_screens();
        t.book_scene(&mut was_up, &mut was_map);
        assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("0"));
        assert!(!t.bookback.show_contents);
    }

    /// `GameModePregame::Enter` (0x0064CB50) pushes the data's scene when it is not -1 (`CMP -1` at 0x0064CCCF,
    /// `ShowAndPushScene` at 0x0064CCD7): `ReturnToStartMenu(TRUE)`'s scene, the credits', is up over the start menu with
    /// the base game's credits file.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_pushes_the_credits_the_data_holds() {
        let mut w = World::default();
        w.return_to_start_menu(true);
        // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
        w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        assert_eq!(w.interface().pregame.scene, Screen::Credits.id());
        let mut t = Tree {
            pregame_scene: w.interface().pregame.scene,
            ..Tree::default()
        };
        t.game_mode_pregame_enter("en-us", |_| false);
        assert_eq!(t.full_screens.ids(), [Screen::Credits]);
        assert!(t.up(Screen::Credits));
        assert_eq!(t.credits_name, "dao_en-us.cre");
        assert_eq!(t.credits_name, credits_file_name(BASE_CREDITS_ENTRY, "en-us"));
    }

    /// `ReturnToStartMenu(TRUE)` (0x005DD310) with a module whose credits are a resource: the credits scene the pregame mode
    /// pushes shows the module's file (0x005DD49C, written to the scene at 0x005DD4CF), not `dao`'s.
    #[test]
    fn return_to_start_menu_0x005dd310_shows_the_modules_credits_where_it_has_them() {
        let mut w = World::default();
        w.module_lists_mut().module_name = "Awakening".into();
        w.return_to_start_menu(true);
        // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
        w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        let mut t = Tree {
            pregame_scene: w.interface().pregame.scene,
            pregame_credits_module: w.interface().pregame.credits_module.clone(),
            ..Tree::default()
        };
        t.game_mode_pregame_enter("en-us", |f| f == "awakening_en-us.cre");
        assert_eq!(t.full_screens.ids(), [Screen::Credits]);
        assert_eq!(t.credits_name, "awakening_en-us.cre");
    }

    /// `ReturnToStartMenu(TRUE)` (0x005DD310) with a module whose credits file is no resource (`JZ` at 0x005DD491): the
    /// base game's `dao` file is shown.
    #[test]
    fn return_to_start_menu_0x005dd310_shows_dao_where_the_module_has_no_credits() {
        let mut w = World::default();
        w.module_lists_mut().module_name = "Single Player".into();
        w.return_to_start_menu(true);
        // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
        w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        let mut t = Tree {
            pregame_scene: w.interface().pregame.scene,
            pregame_credits_module: w.interface().pregame.credits_module.clone(),
            ..Tree::default()
        };
        t.game_mode_pregame_enter("en-us", |f| f == "dao_en-us.cre");
        assert_eq!(t.credits_name, credits_file_name(BASE_CREDITS_ENTRY, "en-us"));
    }

    /// `ReturnToStartMenu(FALSE)` (0x005DD310) names no credits file (`JZ` at 0x005DD3FD): the name a start menu's
    /// ShowCredits gave the scene is kept, even with a module that has credits.
    #[test]
    fn return_to_start_menu_0x005dd310_without_credits_leaves_the_credits_name() {
        let mut w = World::default();
        w.module_lists_mut().module_name = "Awakening".into();
        w.return_to_start_menu(false);
        // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
        w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        let mut t = Tree {
            pregame_scene: w.interface().pregame.scene,
            pregame_credits_module: w.interface().pregame.credits_module.clone(),
            credits_name: "earlier_en-us.cre".into(),
            ..Tree::default()
        };
        t.game_mode_pregame_enter("en-us", |_| true);
        assert!(t.full_screens.is_empty());
        assert_eq!(t.credits_name, "earlier_en-us.cre");
    }

    /// `GameModePregame::Enter` (0x0064CB50) with the data's scene -1 pushes nothing (`JZ` at 0x0064CCD2):
    /// `ReturnToStartMenu(FALSE)`'s start menu is alone, and no credits file is named.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_pushes_nothing_for_minus_one() {
        let mut w = World::default();
        w.return_to_start_menu(false);
        // The controller's take hands the request's data to the mode (`AcceptData` 0x0064CA30).
        w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
        assert_eq!(w.interface().pregame.scene, NO_PREGAME_SCENE);
        let mut t = Tree {
            pregame_scene: w.interface().pregame.scene,
            ..Tree::default()
        };
        t.game_mode_pregame_enter("en-us", |_| false);
        assert!(t.full_screens.is_empty());
        assert!(!t.up(Screen::Credits));
        assert!(t.credits_name.is_empty());
        // A tree no request was filed on pushes none either.
        let mut t = Tree::default();
        t.game_mode_pregame_enter("en-us", |_| false);
        assert!(t.full_screens.is_empty());
    }

    /// `GameModePregame::Enter` (0x0064CB50) pushes the scene of the data the enter took (+0x84, 0x0064CCC9): the menu shown
    /// again with no new request pushes nothing, and a new request with credits pushes them again.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_pushes_the_data_scene_once() {
        let credits = Screen::Credits.id();
        let mut t = Tree {
            pregame_scene: credits,
            ..Tree::default()
        };
        t.game_mode_pregame_enter("en-us", |_| false);
        t.full_screens.pop_all(); // the credits closed
        t.game_mode_pregame_enter("en-us", |_| false);
        assert!(t.full_screens.is_empty(), "the data's scene was taken");
        t.pregame_scene = credits;
        t.game_mode_pregame_enter("en-us", |_| false);
        assert_eq!(t.full_screens.ids(), [Screen::Credits]);
    }

    /// `GameModePregame::Enter` (0x0064CB50) sets the theme `music/_menu` (the string at 0x00B06C0C, `SetTheme` at
    /// 0x0064CC91) before it looks at the data's scene: with the credits or without.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_sets_the_menu_theme() {
        for scene in [NO_PREGAME_SCENE, Screen::Credits.id()] {
            let mut t = Tree {
                pregame_scene: scene,
                ..Tree::default()
            };
            assert_eq!(t.game_mode_pregame_enter("en-us", |_| false), "music/_menu");
        }
        assert_eq!(PREGAME_THEME, "music/_menu");
    }

    /// `GUIBookback::OnShow` (0x007169D0) on a back scene not yet shown (+0xBC clear) runs the base show
    /// (`GUIScene::OnShow` 0x00A55820, which marks it shown): the book coming up raises scene 0x3B.
    #[test]
    fn on_show_0x007169d0_raises_the_back_scene() {
        let mut t = book_tree();
        assert!(!t.bookback.back_up);
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(t.bookback.back_up);
        assert!(was_up);
    }

    /// A fresh show sets ShowContents (+0xC0) to 0 (slot +0x54 with 0, 0x007169F2), whatever it held: the movie reads 0.
    #[test]
    fn on_show_0x007169d0_hides_the_contents_on_a_fresh_show() {
        let mut t = book_tree();
        t.bookback.show_contents = true;
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(!t.bookback.show_contents);
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
    }

    /// The show touches the base show and +0xC0 alone: ShowBlack (+0xD0) keeps its value, on or off.
    #[test]
    fn on_show_0x007169d0_leaves_show_black() {
        for black in [false, true] {
            let mut t = book_tree();
            t.bookback.show_black = black;
            let (mut was_up, mut was_map) = (false, false);
            t.book_scene(&mut was_up, &mut was_map);
            assert_eq!(t.bookback.show_black, black);
        }
    }

    /// With the back scene already shown (+0xBC set, JNZ 0x007169DA) the show does nothing: contents the book's frame 2
    /// asked for (`ShowBookContents` 0x00716A40) stay shown, and the scene stays up.
    #[test]
    fn on_show_0x007169d0_when_already_shown_does_nothing() {
        let mut t = book_tree();
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(t.book_message("ShowBookContents", 0));
        assert!(t.bookback.show_contents);
        let before = t.bookback;
        t.book_scene(&mut was_up, &mut was_map);
        assert_eq!(t.bookback, before);
        assert!(t.bookback.show_contents && t.bookback.back_up);
    }

    /// `HideBookBack` (0x00717120) with no book screen up runs `GUIBookback::Close` (0x00717090): the back goes down and the
    /// movie reads ShowContents 0; with the book up the message closes nothing.
    #[test]
    fn close_0x00717090_from_the_hide_book_back_message() {
        let mut t = book_tree();
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        t.book_message("ShowBookContents", 0);
        assert!(t.book_message("GUIBookback.HideBookBack", 0));
        assert!(t.bookback.back_up && t.bookback.show_contents, "the book up: held");
        t.front_end = 0;
        assert!(!t.book_up());
        t.bookback.show_contents = true;
        assert!(t.book_message("GUIBookback.HideBookBack", 0));
        assert!(!t.bookback.back_up);
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
    }

    /// `SetShowBookBack` (0x0060B1A0) sets the ShowBookBack attribute to `show` (slot +0x54 at 0x0060B1B8): the movie
    /// reads 1 once the book comes up and 0 once it goes.
    #[test]
    fn set_show_book_back_0x0060b1a0_sets_the_attribute() {
        let mut t = book_tree();
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
        t.full_screens.pop_all();
        t.book_scene(&mut was_up, &mut was_map);
        assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("0"));
        // Cleared, the outro's HideBookBack (0x00717120) now closes the back.
        assert!(t.bookback.back_up);
        t.book_message("HideBookBack", 0);
        assert!(!t.bookback.back_up);
    }

    /// `SetShowBookBack(false)` gives scene 0x3B `SetShowContents(false)` (0x0060B1D1): the contents go, while ShowBlack
    /// and both book scenes stay as they were.
    #[test]
    fn set_show_book_back_0x0060b1a0_false_hides_only_the_contents() {
        let mut t = book_tree();
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        t.book_message("ShowBookContents", 0);
        t.book_message("ShowBookFront", 0);
        t.bookback.show_black = true;
        t.full_screens.pop_all();
        t.book_scene(&mut was_up, &mut was_map);
        assert_eq!(
            t.bookback,
            BookBack {
                show_contents: false,
                show_black: true,
                front_up: true,
                back_up: true,
            }
        );
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
    }

    /// `SetShowBookBack(true)` jumps past SetShowContents (JNZ 0x0060B1BC), and the back's OnShow (0x007169D0) does nothing
    /// on a back still shown: the book coming back up during its outro keeps the contents as they are.
    #[test]
    fn set_show_book_back_0x0060b1a0_true_leaves_the_contents() {
        let mut t = book_tree();
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        t.full_screens.pop_all();
        t.book_scene(&mut was_up, &mut was_map);
        assert!(t.bookback.back_up, "the outro has not hidden the back yet");
        t.book_message("ShowBookContents", 0);
        t.full_screens.show_only(Screen::Skills);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(t.bookback.show_contents);
        assert_eq!(t.get("GUI.ShowBookBack").as_deref(), Some("1"));
    }

    /// The contents hidden by a show come back only on `ShowBookContents` (0x00716A40) after it: shown, the book's
    /// frame 2 message sets ShowContents to 1.
    #[test]
    fn on_show_0x007169d0_then_show_book_contents_shows_them() {
        let mut t = book_tree();
        t.bookback.show_contents = true;
        let (mut was_up, mut was_map) = (false, false);
        t.book_scene(&mut was_up, &mut was_map);
        assert!(!t.bookback.show_contents);
        t.book_message("ShowBookContents", 0);
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("1"));
    }

    /// `GUIConversation::OnShow` (0x00733840) closes the conversation's movie (the GUI system's slot 0x48, CloseScreen, at
    /// 0x0073385B, with the scene's filename +0x74) before the base show: the conversation is closed, not hidden and kept,
    /// so each show is a fresh movie. The main interface's seven are hidden and kept.
    #[test]
    fn the_conversation_is_closed_on_its_show_not_kept() {
        assert!(!hidden_not_closed("conversation"));
        assert!(HUD_MOVIES.iter().all(|m| hidden_not_closed(m)));
    }

    /// `GuiFSCommand::SetValue` 0x0051BD40 sets the attribute the path names from the value's text (slot +0x28,
    /// 0x0051BDED): the tree reads it back.
    #[test]
    fn set_value_0x0051bd40_sets_the_attribute_from_the_value() {
        let mut t = Tree::default();
        assert_eq!(t.set_value("GUI.X Two Words"), None);
        assert_eq!(t.get("GUI.X").as_deref(), Some("Two Words"));
        assert_eq!(t.set_value("GUIJournal.LastSelectedQuest q1"), None);
        assert_eq!(t.get("GUIJournal.LastSelectedQuest").as_deref(), Some("q1"));
    }

    /// With no space the path and the value are both the whole argument (npos + 1 wraps to 0, 0x0051BDA7).
    #[test]
    fn set_value_0x0051bd40_with_no_space_sets_the_whole_argument_on_itself() {
        let mut t = Tree::default();
        assert_eq!(t.set_value("GUI.X"), None);
        assert_eq!(t.get("GUI.X").as_deref(), Some("GUI.X"));
    }

    /// A path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051BDD6 to 0x0051BDDF) takes nothing.
    #[test]
    fn set_value_0x0051bd40_a_missing_attribute_takes_nothing() {
        let mut t = Tree::default();
        let before = t.journal_scene.clone();
        assert_eq!(t.set_value("GUIJournal.NoSuch 1"), None);
        assert_eq!(t.journal_scene, before);
        assert_eq!(t.get("GUIJournal.NoSuch"), None);
        assert!(t.written.is_empty());
    }

    /// `GuiFSCommand::SetValueUnicode` 0x0051F6E0 sets the attribute the path names (slot +0x28, 0x0051F872) from the value
    /// decoded to 16-bit units (`DecodeString` 0x0090ED00 at 0x0051F811): the basic plane's characters reach the attribute
    /// as they are, one beyond it as U+FFFD (0x0090ED27); with no space the attribute takes the whole argument.
    #[test]
    fn set_value_unicode_0x0051f6e0_sets_the_attribute_from_the_decoded_value() {
        let mut t = Tree::default();
        assert_eq!(t.set_value_unicode("GUI.Name Ça ß Two"), None);
        assert_eq!(t.get("GUI.Name").as_deref(), Some("Ça ß Two"));
        assert_eq!(t.set_value_unicode("GUI.Y a\u{1F600}b"), None);
        assert_eq!(t.get("GUI.Y").as_deref(), Some("a\u{FFFD}b"));
        assert_eq!(t.set_value_unicode("GUI.X"), None);
        assert_eq!(t.get("GUI.X").as_deref(), Some("GUI.X"));
    }

    /// 0x0051F6E0 sets what `SetValue` 0x0051BD40 sets where the value holds nothing to replace: the same slot +0x28
    /// (0x0051F872, 0x0051BDED) of the same attribute.
    #[test]
    fn set_value_unicode_0x0051f6e0_sets_as_set_value_does() {
        let (mut a, mut b) = (Tree::default(), Tree::default());
        for args in ["GUI.X Two Words", "GUIJournal.LastSelectedQuest q1"] {
            assert_eq!(a.set_value_unicode(args), b.set_value(args));
        }
        assert_eq!(a.get("GUI.X").as_deref(), Some("Two Words"));
        assert_eq!(a.get("GUIJournal.LastSelectedQuest").as_deref(), Some("q1"));
        for path in ["GUI.X", "GUIJournal.LastSelectedQuest"] {
            assert_eq!(a.get(path), b.get(path));
        }
    }

    /// 0x0051F6E0: a path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051F857 and 0x0051F85B) takes nothing.
    #[test]
    fn set_value_unicode_0x0051f6e0_a_missing_attribute_takes_nothing() {
        let mut t = Tree::default();
        let before = t.journal_scene.clone();
        assert_eq!(t.set_value_unicode("GUIJournal.NoSuch Ça"), None);
        assert_eq!(t.journal_scene, before);
        assert_eq!(t.get("GUIJournal.NoSuch"), None);
        assert!(t.written.is_empty());
    }

    /// 0x0051F6E0 sets no return value: nothing is answered, and only the attribute named changes.
    #[test]
    fn set_value_unicode_0x0051f6e0_answers_nothing_and_touches_nothing_else() {
        let mut t = Tree::default();
        t.written.insert("GUI.Y".into(), "2".into());
        assert_eq!(t.set_value_unicode("GUI.X é"), None);
        assert_eq!(t.written.len(), 2);
        assert_eq!(t.get("GUI.Y").as_deref(), Some("2"));
        assert!(!t.quit);
    }

    /// SetValue answers nothing and touches only the attribute named: no other attribute changes.
    #[test]
    fn set_value_0x0051bd40_answers_nothing_and_touches_nothing_else() {
        let mut t = Tree::default();
        t.written.insert("GUI.Y".into(), "2".into());
        assert_eq!(t.set_value("GUI.X 1"), None);
        assert_eq!(t.written.len(), 2);
        assert_eq!(t.get("GUI.Y").as_deref(), Some("2"));
        assert!(!t.quit);
    }

    /// `GUIStore::Close` (0x00729820) releases its list attributes (0x0072992F, 0x0072993A): once the store screen is closed
    /// its StoreView lists nothing.
    #[test]
    fn gui_store_close_0x00729820_releases_the_store_list() {
        let mut t = Tree::default();
        t.full_screens.show_only(Screen::Store);
        t.store = Some(StoreView {
            id: 1,
            items: vec![ItemView::default()],
            ..Default::default()
        });
        assert_eq!(t.count("GUIStore.StoreView"), 1);
        t.pop_full_screens();
        assert_eq!(t.count("GUIStore.StoreView"), 0);
    }

    /// `RegisterHandler_StartDraggingMessage` 0x0060F9A0: `StartDraggingMessage` is registered to
    /// `HandleMessage_StartDraggingMessage` 0x0060F3D0 (stored at 0x0060F9BF, registered at 0x0060FA25), so the message is
    /// handled and the external drag begins: `GUI.Dragging` set and the host asked to begin.
    #[test]
    fn register_handler_start_dragging_message_0x0060f9a0_routes_the_message_to_its_handler() {
        let mut tree = Tree::default();
        assert!(tree.drag_message("GUI.StartDragging 1.5 2"));
        let drag = tree.drag.clone();
        assert!(drag.active, "GUI.Dragging set");
        assert!(drag.beginning, "the host asked to begin");
        assert!(!drag.ending);
    }

    /// `HandleMessage_StartDraggingMessage` 0x0060F3D0 sets `GUI.Dragging` (+0x194's slot 0x54 with 1, 0x0060F40F).
    #[test]
    fn handle_message_start_dragging_message_sets_the_dragging_attribute() {
        let mut tree = Tree::default();
        assert!(!tree.drag.active);
        tree.drag_message("GUI.StartDragging 3 4");
        assert!(tree.drag.active);
    }

    /// 0x0060F3D0 hands `Tooltips.StartDragging` the message's two floats, +4 then +8 (0x0060F53E-0x0060F554), not the pointer.
    #[test]
    fn handle_message_start_dragging_message_keeps_the_messages_two_floats_in_order() {
        let mut tree = Tree::default();
        tree.drag_message("GUI.StartDragging 12.5 -3");
        assert_eq!(tree.drag.at, (12.5, -3.0));
        tree.drag_message("StartDragging 7 9.25");
        assert_eq!(tree.drag.at, (7.0, 9.25));
    }

    /// A StartDragging message without values holds 0.0 and 0.0 (`CreateDefault` 0x00607EA0), so Tooltips is told 0 and 0.
    #[test]
    fn handle_message_start_dragging_message_without_values_gives_zeros() {
        let mut tree = Tree::default();
        tree.drag_message("GUI.StartDragging 5 6");
        tree.drag_message("GUI.StartDragging");
        assert_eq!(tree.drag.at, (0.0, 0.0));
        tree.drag_message("GUI.StartDragging 8");
        assert_eq!(tree.drag.at, (8.0, 0.0));
    }

    /// 0x0060F3D0 answers handled (AL 1 at 0x0060F5BC), whatever the message holds.
    #[test]
    fn handle_message_start_dragging_message_is_always_handled() {
        let mut tree = Tree::default();
        assert!(tree.drag_message("GUI.StartDragging"));
        assert!(tree.drag_message("GUI.StartDragging 1 2"));
        assert!(tree.drag_message("StartDragging x y"));
    }

    /// 0x0060F3D0 records the movie in front (the hit list's last, +0x80, into +0x234, 0x0060F41F-0x0060F440) and has
    /// Tooltips told; with no movie in front it records none, and Tooltips is still told and the attribute still set.
    #[test]
    fn handle_message_start_dragging_message_records_the_front_movie() {
        let mut tree = Tree::default();
        tree.drag_message("GUI.StartDragging 1 2");
        tree.drag.settle(Some("inventory".into()));
        assert_eq!(tree.drag.from.as_deref(), Some("inventory"));
        assert!(tree.drag.tell_tooltips);
        assert!(!tree.drag.beginning);

        let mut none = Tree::default();
        none.drag_message("GUI.StartDragging 1 2");
        none.drag.settle(None);
        assert_eq!(none.drag.from, None);
        assert!(none.drag.tell_tooltips);
        assert!(none.drag.active);
    }

    /// The drag the handler begins is what the host joins Tooltips to the drag list for (0x005159A0): it lasts while
    /// `GUI.Dragging` holds, and a StopDragging (0x0060F5E0) ends it.
    #[test]
    fn handle_message_start_dragging_message_keeps_the_drag_until_stopped() {
        let mut tree = Tree::default();
        tree.drag_message("GUI.StartDragging 1 2");
        tree.drag.settle(None);
        assert!(tree.drag.active);
        tree.drag_message("GUI.StopDragging 0");
        assert!(!tree.drag.active);
    }

    /// 0x0060F9A0 registers the handler for `StartDraggingMessage` alone: another message is not routed to it.
    #[test]
    fn register_handler_start_dragging_message_0x0060f9a0_routes_no_other_message() {
        let mut tree = Tree::default();
        assert!(!tree.drag_message("GUI.StartDraggingX 1 2"));
        assert!(!tree.drag_message("GUI.SetCursor hand2"));
        assert!(!tree.drag.active);
    }

    /// `RegisterHandler_StopDraggingMessage` 0x0060FA30: `StopDraggingMessage` is registered to
    /// `HandleMessage_StopDraggingMessage` 0x0060F5E0 (stored at 0x0060FA4F, registered at 0x0060FAB5), so the message is
    /// handled and the external drag ends: `GUI.Dragging` cleared and the host asked to end it.
    #[test]
    fn register_handler_stop_dragging_message_0x0060fa30_routes_the_message_to_its_handler() {
        let mut tree = Tree::default();
        tree.drag.active = true;
        assert!(tree.drag_message("GUI.StopDragging"));
        let drag = tree.drag.clone();
        assert!(!drag.active, "GUI.Dragging cleared");
        assert!(drag.ending, "the host asked to end");
        assert!(!drag.beginning);
    }

    /// 0x0060FA30 registers the handler for `StopDraggingMessage` alone: another message does not end a drag in progress.
    #[test]
    fn register_handler_stop_dragging_message_0x0060fa30_routes_no_other_message() {
        let mut tree = Tree::default();
        tree.drag.active = true;
        assert!(!tree.drag_message("GUI.StopDraggingX"));
        assert!(!tree.drag_message("GUI.SetCursor hand2"));
        let drag = tree.drag.clone();
        assert!(drag.active, "the drag still runs");
        assert!(!drag.ending);
    }

    /// The two registrations (0x0060F9A0, 0x0060FA30) go to separate handlers: a drag started and then stopped before the
    /// host's turn is left ended, not still beginning.
    #[test]
    fn register_handler_stop_dragging_message_0x0060fa30_ends_a_drag_the_start_handler_began() {
        let mut tree = Tree::default();
        assert!(tree.drag_message("GUI.StartDragging 1 2"));
        assert!(tree.drag_message("GUI.StopDragging"));
        let drag = tree.drag.clone();
        assert!(!drag.active);
        assert!(drag.ending);
        assert!(!drag.beginning, "the begin is withdrawn");
    }

    /// `HandleMessage_StopDraggingMessage` 0x0060F5E0 passes the message's bool byte (+4, 0x0060F64C) as the GFx bool of
    /// `StopExternalDrag`: a byte not 0 is true, and a message with no value (`CreateDefault` 0x00607F10) false.
    #[test]
    fn handle_message_stop_dragging_message_passes_the_messages_bool() {
        for (message, value) in [
            ("GUI.StopDragging 1", true),
            ("GUI.StopDragging 0", false),
            ("GUI.StopDragging 37", true),
            ("GUI.StopDragging", false),
        ] {
            let mut tree = Tree::default();
            assert!(tree.drag_message("GUI.StartDragging 1 2"));
            assert!(tree.drag_message(message), "{message} handled");
            let drag = tree.drag.clone();
            assert_eq!(drag.end_value, value, "{message}");
            assert!(!drag.active);
        }
    }

    /// 0x0060F5E0 takes Tooltips off the manager's drag list (`StopDragging` 0x005129F0): the list is made from
    /// `GUI.Dragging`, which the stop clears whatever its bool, and the message is handled either way (returns 1).
    #[test]
    fn handle_message_stop_dragging_message_ends_the_tooltips_drag() {
        for message in ["GUI.StopDragging 0", "GUI.StopDragging 1"] {
            let mut tree = Tree::default();
            assert!(tree.drag_message("GUI.StartDragging 1 2"));
            assert!(tree.drag.active);
            assert!(tree.drag_message(message));
            assert!(!tree.drag.active);
        }
    }

    /// A script's cutscene, like a conversation, closes the HUD (OnGameModeChanged 0x0060BC60 → CloseHud 0x00606CF0): no
    /// approval notice and no floaty text is up in it, and both come back with the explore mode.
    #[test]
    fn a_cutscene_closes_the_notices_and_the_floaty_layer() {
        let hud = |mode| Tree {
            front_end: 2,
            game_mode: mode,
            hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
            ..Tree::default()
        };
        for mode in [GameMode::Cutscene, GameMode::Dialog] {
            let t = hud(mode);
            assert!(!t.screen_open("notifications"), "{mode:?}");
            assert!(!t.screen_open("floatylayer"), "{mode:?}");
        }
        let t = hud(GameMode::Explore);
        assert!(t.screen_open("notifications") && t.screen_open("floatylayer"));
    }

    /// `ShowConversation` (0x00610860) is `ShowScene(4)` alone: the cut's enter brings up the Conversation scene, not the
    /// Slideshow (0x30, slot 0x90's 0x00610880), and the HUD is not brought up with it.
    #[test]
    fn show_conversation_0x00610860_shows_the_conversation_scene_alone() {
        let t = Tree {
            front_end: IN_GAME,
            game_mode: GameMode::Cutscene,
            hud: crate::gui::views::hud_on_mode(GameMode::Cutscene, false, false, 0),
            ..Tree::default()
        };
        assert!(t.screen_open("conversation"));
        assert!(!t.screen_open("slideshow"));
        for name in HUD_MOVIES {
            assert!(!t.screen_open(name), "{name} up in a cutscene");
        }
    }

    /// A dialogue mode's tree in the game, its conversation a slideshow's or not.
    fn dialog_tree(slideshow: bool) -> Tree {
        Tree {
            front_end: IN_GAME,
            game_mode: GameMode::Dialog,
            hud: crate::gui::views::hud_on_mode(GameMode::Dialog, false, false, 0),
            conversation: Some(crate::gui::views::ConversationView {
                slideshow,
                ..Default::default()
            }),
            ..Tree::default()
        }
    }

    /// `GameModeDialog::EndConversation` (0x0068F640) calls the GUI's slot 0x8C (0x0068F697), `CloseConversation`
    /// (0x00610870, `CloseScene(4)`): the conversation scene up in dialogue mode goes once the mode is left for explore.
    #[test]
    fn end_conversation_0x0068f640_closes_the_conversation_scene() {
        assert!(dialog_tree(false).screen_open("conversation"));
        let left = Tree {
            front_end: IN_GAME,
            game_mode: GameMode::Explore,
            hud: crate::gui::views::hud_on_mode(GameMode::Explore, false, false, 0),
            ..Tree::default()
        };
        assert!(!left.screen_open("conversation"));
    }

    /// `ShowSlideshow` (0x00610880) is `ShowScene(0x30)` (PUSH 0x30 at 0x00610885, slot +0x34): a slideshow's conversation
    /// brings up the Slideshow scene in the Conversation's place.
    #[test]
    fn show_slideshow_0x00610880_shows_the_slideshow_in_the_conversations_place() {
        let t = dialog_tree(true);
        assert!(t.screen_open("slideshow"));
        assert!(!t.screen_open("conversation"));
    }

    /// 0x00610880 shows scene 0x30, not 4: the scenes the scripts are told of (ShowScene's GUI_OPENED) hold the slideshow's.
    #[test]
    fn show_slideshow_0x00610880_reports_scene_0x30_not_4() {
        let up = dialog_tree(true).scenes_up();
        assert!(up.contains(&(scenes::SLIDESHOW, false)));
        assert!(!up.iter().any(|&(id, _)| id == scenes::CONVERSATION));
    }

    /// 0x00610880 goes through `ShowScene` (slot +0x34), whose scenes are hidden, not closed: the slideshow's movie is kept.
    #[test]
    fn show_slideshow_0x00610880_shows_a_scene_hidden_not_closed() {
        assert!(hidden_not_closed("slideshow"));
    }

    /// Slot 0x90 (0x00610880) is the forced conversation's alone: an unforced one takes slot 0x88's `ShowScene(4)`, the
    /// Conversation scene, and no slideshow.
    #[test]
    fn show_slideshow_0x00610880_is_not_shown_for_an_unforced_conversation() {
        let t = dialog_tree(false);
        assert!(t.screen_open("conversation"));
        assert!(!t.screen_open("slideshow"));
        let up = t.scenes_up();
        assert!(up.contains(&(scenes::CONVERSATION, false)));
        assert!(!up.iter().any(|&(id, _)| id == scenes::SLIDESHOW));
    }

    /// `CloseConversation` (0x00610870) closes scene 4 (`CloseScene`, slot 0x38), not hides it (slot 0x3C): the conversation
    /// is not among the scenes whose movies are kept down, while the slideshow (0x30) and the HUD's seven are.
    #[test]
    fn close_conversation_0x00610870_closes_rather_than_hides() {
        assert!(!hidden_not_closed("conversation"));
        assert!(hidden_not_closed("slideshow"));
        for name in HUD_MOVIES {
            assert!(hidden_not_closed(name), "{name}");
        }
    }

    /// `OnGameModeChanged` (0x0060BC60) run on an interface in `mode` with the screens as given: the HUD and whether it
    /// was closed, and the tree the movies read with them.
    fn switched(mode: GameMode, panel: bool, popup: bool, loading_kind: i32, training: bool) -> (Interface, Tree) {
        let mut ui = Interface {
            full_screen_panel: panel,
            popup_up: popup,
            loading_kind,
            ..Interface::default()
        };
        ui.on_game_mode_changed(mode);
        let tree = Tree {
            front_end: IN_GAME,
            game_mode: mode,
            hud: ui.hud,
            training,
            ..Tree::default()
        };
        (ui, tree)
    }

    /// The five the kept HUD shows (0x28, 0x1C, 0x2A, 0x2B, 0x29 by ShowScene) and the two it hides (0x2F, 0x2C).
    const KEPT_SHOWN: [&str; 5] = ["navbar", "armycontrol", "minimap", "portraits", "quickbar"];
    const KEPT_HIDDEN: [&str; 2] = ["floatylayer", "notifications"];

    fn assert_kept(ui: &Interface, tree: &Tree, what: &str) {
        assert_eq!(ui.hud, Hud::Panel, "{what}");
        assert!(!ui.hud_closed, "{what}: hidden, not closed");
        for name in KEPT_SHOWN {
            assert!(tree.screen_open(name), "{name} down: {what}");
        }
        for name in KEPT_HIDDEN {
            assert!(!tree.screen_open(name), "{name} up: {what}");
        }
    }

    /// 0x0060BC75/0x0060BC82: explore and combat show the HUD (`ShowHud`, slot 0x6C), all seven up, panel or box or not.
    #[test]
    fn on_game_mode_changed_0x0060bc60_shows_the_hud_in_explore_and_combat() {
        for mode in [GameMode::Explore, GameMode::Combat] {
            for (panel, popup) in [(false, false), (true, false), (false, true), (true, true)] {
                let (ui, tree) = switched(mode, panel, popup, 0, false);
                assert_eq!(ui.hud, Hud::Up, "{mode:?}");
                assert!(!ui.hud_closed, "{mode:?}");
                for name in HUD_MOVIES {
                    assert!(tree.screen_open(name), "{name} down in {mode:?}");
                }
            }
        }
    }

    /// 0x0060BD95..0x0060BDCA: with a training mode under way, explore and combat hide the alerts (`HideScene(0x2C)`) after
    /// the show; the other six stay up. Without one the alerts are up.
    #[test]
    fn on_game_mode_changed_0x0060bc60_training_hides_the_alerts_in_explore_and_combat() {
        for mode in [GameMode::Explore, GameMode::Combat] {
            let (_, tree) = switched(mode, false, false, 0, true);
            assert!(!tree.screen_open("notifications"), "{mode:?}");
            for name in HUD_MOVIES.iter().filter(|n| **n != "notifications") {
                assert!(tree.screen_open(name), "{name} down in {mode:?}");
            }
            let (_, tree) = switched(mode, false, false, 0, false);
            assert!(tree.screen_open("notifications"), "{mode:?}");
        }
    }

    /// 0x0060BC88..0x0060BC9F: the GUI mode and creation with a full-screen panel up keep the HUD over it: five shown, the
    /// floaty layer and the alerts hidden, nothing closed.
    #[test]
    fn on_game_mode_changed_0x0060bc60_a_panel_keeps_the_hud_in_the_gui_mode_and_creation() {
        for mode in [GameMode::Gui, GameMode::CharGen] {
            let (ui, tree) = switched(mode, true, false, 0, false);
            assert_kept(&ui, &tree, &format!("{mode:?} over a panel"));
        }
        // No other mode asks of the panels.
        let (ui, _) = switched(GameMode::Dialog, true, false, 0, false);
        assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true));
    }

    /// 0x0060BCA6..0x0060BCB4: a box (+0x1FA) keeps the HUD in the GUI mode alone; creation with a box and no panel closes it.
    #[test]
    fn on_game_mode_changed_0x0060bc60_a_box_keeps_the_hud_in_the_gui_mode_only() {
        let (ui, tree) = switched(GameMode::Gui, false, true, 0, false);
        assert_kept(&ui, &tree, "GUI mode under a box");
        let (ui, tree) = switched(GameMode::CharGen, false, true, 0, false);
        assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true));
        for name in HUD_MOVIES {
            assert!(!tree.screen_open(name), "{name} up in creation under a box");
        }
    }

    /// 0x0060BCB8..0x0060BCDE: the loading mode keeps the HUD for a load of kind 3 (a save's) and closes it for any other.
    #[test]
    fn on_game_mode_changed_0x0060bc60_a_saves_load_keeps_the_hud() {
        let kept = crate::gui::views::LOADING_KIND_HUD_KEPT;
        let (ui, tree) = switched(GameMode::Loading, false, false, kept, false);
        assert_kept(&ui, &tree, "a save's load");
        for kind in [0, 1, 2, 4, 7] {
            let (ui, _) = switched(GameMode::Loading, false, false, kind, false);
            assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true), "load kind {kind}");
        }
        // The kind is asked of the loading mode alone.
        let (ui, _) = switched(GameMode::Dialog, false, false, kept, false);
        assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true));
    }

    /// 0x0060BCF0..0x0060BD0A: with nothing keeping it, the GUI mode hides the HUD (`HideHud`, slot 0x74), its movies kept,
    /// and every other mode closes it (`CloseHud`, slot 0x70), its movies dropped.
    #[test]
    fn on_game_mode_changed_0x0060bc60_hides_in_the_gui_mode_and_closes_elsewhere() {
        let (ui, tree) = switched(GameMode::Gui, false, false, 0, false);
        assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, false));
        for name in HUD_MOVIES {
            assert!(!tree.screen_open(name), "{name} up in the GUI mode");
        }
        for mode in [
            GameMode::Dead,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            let (ui, tree) = switched(mode, false, false, 0, false);
            assert_eq!((ui.hud, ui.hud_closed), (Hud::Down, true), "{mode:?}");
            for name in HUD_MOVIES {
                assert!(!tree.screen_open(name), "{name} up in {mode:?}");
            }
        }
    }

    /// `SetTrainingMode` (0x00692E90) runs the mode change again after a change (0x0069316A): in explore the alerts go with
    /// training on and come back with it off, the HUD shown throughout.
    #[test]
    fn on_game_mode_changed_0x0060bc60_follows_a_training_change() {
        let (mut ui, mut tree) = switched(GameMode::Explore, false, false, 0, false);
        assert!(tree.screen_open("notifications"));
        tree.training = true;
        ui.on_game_mode_changed(GameMode::Explore);
        tree.hud = ui.hud;
        assert_eq!(ui.hud, Hud::Up);
        assert!(!tree.screen_open("notifications"));
        assert!(tree.screen_open("quickbar"));
        tree.training = false;
        ui.on_game_mode_changed(GameMode::Explore);
        tree.hud = ui.hud;
        assert!(tree.screen_open("notifications"));
    }

    /// `CloseHud` (0x00606CF0) closes all seven of the HUD's scenes by slot 0x38 (0x2F, 0x28, 0x1C, 0x2A, 0x2B, 0x29, 0x2C),
    /// not the floaty layer and the alerts alone: in every mode the switch sends to it none of [`HUD_MOVIES`] is up and
    /// the HUD is marked closed (its movies dropped). Back in explore all seven are up again.
    #[test]
    fn close_hud_0x00606cf0_closes_all_seven_hud_scenes() {
        let tree = |mode| Tree {
            front_end: IN_GAME,
            game_mode: mode,
            hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
            ..Tree::default()
        };
        for mode in [
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Dead,
            GameMode::CharGen,
            GameMode::Loading,
        ] {
            let t = tree(mode);
            assert_eq!(t.hud, Hud::Down, "{mode:?}");
            assert!(crate::gui::views::hud_closed_on_mode(mode, t.hud), "{mode:?}");
            for name in HUD_MOVIES {
                assert!(!t.screen_open(name), "{name} up in {mode:?}");
            }
        }
        let t = tree(GameMode::Explore);
        assert!(!crate::gui::views::hud_closed_on_mode(GameMode::Explore, t.hud));
        for name in HUD_MOVIES {
            assert!(t.screen_open(name), "{name} down in explore");
        }
    }

    /// `GameModeCutscene::Leave` (0x00692450) calls the GUI's slot 0x8C (0x0069260E), `CloseConversation` (0x00610870,
    /// `CloseScene(4)`): the conversation scene its enter showed (slot 0x88, `ShowScene(4)`) goes as the cut is left for
    /// explore.
    #[test]
    fn leave_0x00692450_closes_the_conversation_scene() {
        let tree = |mode| Tree {
            front_end: 2,
            game_mode: mode,
            hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
            ..Tree::default()
        };
        assert!(tree(GameMode::Cutscene).screen_open("conversation"));
        assert!(!tree(GameMode::Explore).screen_open("conversation"));
    }

    /// `GameModeCutscene::Enter` (0x00692980) calls the GUI's slot 0x88 (0x00692BE7), `ShowScene(4)` (0x00610860): the
    /// conversation scene, down in explore, is up once the cut's mode is entered.
    #[test]
    fn enter_0x00692980_shows_the_conversation_scene() {
        let tree = |mode| Tree {
            front_end: 2,
            game_mode: mode,
            hud: crate::gui::views::hud_on_mode(mode, false, false, 0),
            ..Tree::default()
        };
        assert!(!tree(GameMode::Explore).screen_open("conversation"));
        assert!(tree(GameMode::Cutscene).screen_open("conversation"));
    }

    /// `GUIBookback::RegisterMessageHandlers` (0x00717530) registers ShowBookContents to its handler 0x00716A40
    /// (0x007172A0): the message is taken and the pages may show.
    #[test]
    fn register_message_handlers_0x00717530_routes_show_book_contents() {
        let mut tree = Tree::default();
        let world = World::default();
        assert!(!tree.bookback.show_contents);
        assert!(tree.book_message(
            "GUIBookback.ShowBookContents",
            world.world_map().travel_state().number()
        ));
        assert!(tree.bookback.show_contents);
    }

    /// ShowBookFront is registered to 0x007170C0 (0x00717320): the front is shown.
    #[test]
    fn register_message_handlers_0x00717530_routes_show_book_front() {
        let mut tree = Tree::default();
        let world = World::default();
        assert!(tree.book_message("GUIBookback.ShowBookFront", world.world_map().travel_state().number()));
        assert!(tree.bookback.front_up);
    }

    /// The ShowBookFront handler (0x007170C0) takes the message even when it does not show the front, while the world map
    /// travels to an event.
    #[test]
    fn register_message_handlers_0x00717530_show_book_front_is_taken_while_travelling() {
        let mut tree = Tree::default();
        let mut world = World::default();
        world.world_map_complete_random_encounter();
        assert!(tree.book_message("GUIBookback.ShowBookFront", world.world_map().travel_state().number()));
        assert!(!tree.bookback.front_up);
    }

    /// HideBookFront is registered to 0x00717100 (0x007173A0): the front is hidden.
    #[test]
    fn register_message_handlers_0x00717530_routes_hide_book_front() {
        let mut tree = Tree::default();
        let world = World::default();
        tree.bookback.front_up = true;
        assert!(tree.book_message("GUIBookback.HideBookFront", world.world_map().travel_state().number()));
        assert!(!tree.bookback.front_up);
    }

    /// `HideBookFrontMessage` 0x00717100 always answers handled (`MOV AL,1` at 0x00717114), the front up or not, under
    /// either of its names.
    #[test]
    fn hide_book_front_message_0x00717100_is_always_handled() {
        for message in [
            "HideBookFront",
            "HideBookFrontMessage",
            "GUIBookback.HideBookFrontMessage",
        ] {
            for front_up in [false, true] {
                let mut tree = Tree::default();
                tree.bookback.front_up = front_up;
                assert!(tree.book_message(message, 0), "{message} front_up {front_up}");
                assert!(!tree.bookback.front_up);
            }
        }
    }

    /// HideBookBack is registered to 0x00717120 (0x00717420): with no book screen up, the back is hidden.
    #[test]
    fn register_message_handlers_0x00717530_routes_hide_book_back() {
        let mut tree = Tree::default();
        let world = World::default();
        tree.bookback.back_up = true;
        assert!(tree.book_message("GUIBookback.HideBookBack", world.world_map().travel_state().number()));
        assert!(!tree.bookback.back_up);
    }

    /// Only those four are registered for GUIBookback: any other message is not the book's, and leaves it as it was.
    #[test]
    fn register_message_handlers_0x00717530_registers_only_the_four() {
        let mut tree = Tree::default();
        let world = World::default();
        assert!(!tree.book_message("GUIBookback.SetShowBlack", world.world_map().travel_state().number()));
        assert!(!tree.book_message("ShowBookBack", world.world_map().travel_state().number()));
        assert_eq!(tree.bookback, BookBack::default());
    }

    /// `GUIBookback::RegisterClass` (0x00717560) ends in RegisterMessageHandlers (0x0071759D): once the class is
    /// registered, each of the book's four messages is taken by its handler.
    #[test]
    fn register_class_0x00717560_leaves_the_four_messages_routed() {
        let mut tree = Tree::default();
        let world = World::default();
        assert!(tree.book_message(
            "GUIBookback.ShowBookContents",
            world.world_map().travel_state().number()
        ));
        assert!(tree.book_message("GUIBookback.ShowBookFront", world.world_map().travel_state().number()));
        {
            let t = &tree;
            assert!(t.bookback.show_contents);
            assert!(t.bookback.front_up);
        }
        assert!(tree.book_message("GUIBookback.HideBookFront", world.world_map().travel_state().number()));
        assert!(!tree.bookback.front_up);
        tree.bookback.back_up = true;
        assert!(tree.book_message("GUIBookback.HideBookBack", world.world_map().travel_state().number()));
        assert!(!tree.bookback.back_up);
    }

    /// The registration is done once (s_classInfo checked at 0x00717580): a message sent again goes to the same one
    /// handler, and leaves the book as the first one did.
    #[test]
    fn register_class_0x00717560_registers_each_handler_once() {
        let mut once = Tree::default();
        let mut twice = Tree::default();
        let world = World::default();
        for name in ["GUIBookback.ShowBookContents", "GUIBookback.ShowBookFront"] {
            assert!(once.book_message(name, world.world_map().travel_state().number()));
            assert!(twice.book_message(name, world.world_map().travel_state().number()));
            assert!(twice.book_message(name, world.world_map().travel_state().number()));
        }
        assert_eq!(once.bookback, twice.bookback);
        for name in ["GUIBookback.HideBookFront", "GUIBookback.HideBookBack"] {
            assert!(once.book_message(name, world.world_map().travel_state().number()));
            assert!(twice.book_message(name, world.world_map().travel_state().number()));
            assert!(twice.book_message(name, world.world_map().travel_state().number()));
        }
        assert_eq!(once.bookback, twice.bookback);
    }

    /// A hero chosen in the list is the current hero before the frame's messages run (#328): the Load scene the
    /// movie plays right after its send reads the new name. An index past the list leaves the hero.
    #[test]
    fn a_hero_selected_is_current_at_once() {
        let mut tree = Tree::default();
        tree.saves.hero = "Lyna".into();
        for name in ["Lyna", "Leliana"] {
            tree.saves.heroes.push(crate::gui::tree::HeroEntry {
                name: name.into(),
                folder: name.into(),
                ..Default::default()
            });
        }
        tree.hero_selected("SaveLoad.SelectHero 1");
        assert_eq!(tree.saves.hero, "Leliana");
        tree.hero_selected("SaveLoad.SelectHero 5");
        assert_eq!(tree.saves.hero, "Leliana");
        tree.hero_selected("SaveLoad.LoadGame 1 0");
        assert_eq!(tree.saves.hero, "Leliana");
    }

    /// A tree whose hero list holds two heroes (each Name unlike its folder), the first chosen.
    fn two_heroes() -> Tree {
        let mut tree = Tree::default();
        for (name, folder) in [
            ("Lyna: the Dalish", "Lyna_ the Dalish"),
            ("Aedan: Cousland", "Aedan_ Cousland"),
        ] {
            tree.saves.heroes.push(crate::gui::tree::HeroEntry {
                name: name.into(),
                folder: folder.into(),
                ..Default::default()
            });
        }
        tree.saves.hero = "Lyna_ the Dalish".into();
        tree
    }

    /// A hero entry whose Name and folder are `name`.
    fn hero_entry(name: &str) -> crate::gui::tree::HeroEntry {
        crate::gui::tree::HeroEntry {
            name: name.into(),
            folder: name.into(),
            ..Default::default()
        }
    }

    /// [`two_heroes`] on the load screen, with a save of the hero chosen listed.
    fn two_heroes_listed() -> Tree {
        let mut tree = two_heroes();
        tree.saves.mode = 2;
        tree.saves.files.push(crate::gui::tree::SaveEntry {
            name: "Before the tower".into(),
            ..Default::default()
        });
        tree
    }

    /// 0x006D0890 → `RefreshHeroes(0)` (CALL at 0x006D0892): `ClearHeroList` (0x006CE9D0, the call at 0x006CFBA1) empties the
    /// list before it is made again, so it holds the heroes made now alone, in the order made; a hero no longer found is
    /// gone, and none found leaves it empty.
    #[test]
    fn handle_message_refresh_heroes_message_0x006d0890_makes_the_hero_list_again_whole() {
        let mut tree = two_heroes_listed();
        tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana"), hero_entry("Lyna_ the Dalish")]);
        assert_eq!(
            tree.saves.heroes.iter().map(|h| h.folder.as_str()).collect::<Vec<_>>(),
            ["Leliana", "Lyna_ the Dalish"]
        );
        tree.handle_message_refresh_heroes_message(Vec::new());
        assert!(tree.saves.heroes.is_empty());
    }

    /// 0x006D0890 pushes 0 for `RefreshHeroes`' import flag and makes no ImportEnabled call (0x006D08A0 does both): the
    /// creation screen's import stays as it was, even with no hero found.
    #[test]
    fn handle_message_refresh_heroes_message_0x006d0890_leaves_import_enabled() {
        for import in [true, false] {
            let mut tree = two_heroes_listed();
            tree.chargen_import = import;
            tree.handle_message_refresh_heroes_message(Vec::new());
            assert_eq!(tree.chargen_import, import);
            tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana")]);
            assert_eq!(tree.chargen_import, import);
        }
    }

    /// 0x006D0890 writes nothing but the hero list (no `ChooseHero` 0x006CBF10, no `RefreshSaves` 0x006D1160): the hero
    /// chosen stays, even where it is no longer in the list, and so do the mode and the saves listed.
    #[test]
    fn handle_message_refresh_heroes_message_0x006d0890_keeps_the_hero_the_mode_and_the_saves() {
        let mut tree = two_heroes_listed();
        tree.saves.hero_name = Some("Lyna".into());
        tree.handle_message_refresh_heroes_message(vec![hero_entry("Aedan_ Cousland")]);
        assert_eq!(tree.saves.hero, "Lyna_ the Dalish");
        assert_eq!(tree.saves.hero_name.as_deref(), Some("Lyna"));
        assert_eq!(tree.saves.mode, 2);
        assert_eq!(
            tree.saves.files.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Before the tower"]
        );
    }

    /// 0x006D0890 answers 1 (`MOV AL, 1` at 0x006D0897) whether or not a hero is found: the message is handled.
    #[test]
    fn handle_message_refresh_heroes_message_0x006d0890_is_handled() {
        let mut tree = two_heroes_listed();
        assert!(tree.handle_message_refresh_heroes_message(Vec::new()));
        assert!(tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana")]));
    }

    /// 0x006D1790 after 0x006D0890: `SelectHero`'s index is into the list as made again, so it takes the new list's hero.
    #[test]
    fn handle_message_select_hero_message_0x006d1790_indexes_the_list_made_again() {
        let mut tree = two_heroes_listed();
        tree.handle_message_refresh_heroes_message(vec![hero_entry("Leliana"), hero_entry("Sten")]);
        tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
        assert_eq!(tree.saves.hero, "Sten");
    }

    /// 0x006D1790: an index inside the list (0x006D179D, 0x006D17C6) makes its hero current, CurrentHeroDir its folder
    /// (+0x98, 0x006D1817) and CurrentHero its Name (+0x70, 0x006D17EB).
    #[test]
    fn handle_message_select_hero_message_0x006d1790_takes_the_hero_at_the_index() {
        let mut tree = two_heroes();
        tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
        assert_eq!(tree.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Aedan_ Cousland"));
        assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Aedan: Cousland"));
        tree.handle_message_select_hero_message("SaveLoad.SelectHero 0", |_| {});
        assert_eq!(tree.saves.hero, "Lyna_ the Dalish");
        assert_eq!(tree.saves.current_hero(), "Lyna: the Dalish");
    }

    /// `ChooseHero` (0x006CBF10) in play gives CurrentHero the party's hero's own name (0x006CC016), which the movie reads
    /// as `SaveLoad.CurrentHero`; a hero then selected in the list (0x006D1790) puts its Name over it (0x006D17EB), and a
    /// bad index leaves the party's.
    #[test]
    fn handle_message_select_hero_message_0x006d1790_takes_the_listed_name_over_the_party_heros() {
        let mut tree = two_heroes();
        tree.saves.choose_hero(Some(crate::gui::views::PartyHero {
            folder: "Tabris_".into(),
            name: "Tabris!".into(),
        }));
        assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Tabris!"));
        assert_eq!(tree.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Tabris_"));
        tree.handle_message_select_hero_message("SaveLoad.SelectHero 9", |_| {});
        assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Tabris!"));
        tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
        assert_eq!(tree.get("SaveLoad.CurrentHero").as_deref(), Some("Aedan: Cousland"));
        assert_eq!(tree.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Aedan_ Cousland"));
    }

    /// 0x006D1790: a negative index (JL at 0x006D179D) or one at or past the length (JNC at 0x006D17C6) leaves the hero.
    #[test]
    fn handle_message_select_hero_message_0x006d1790_leaves_the_hero_for_a_bad_index() {
        for message in [
            "SaveLoad.SelectHero -1",
            "SaveLoad.SelectHero 2",
            "SaveLoad.SelectHero 7",
        ] {
            let mut tree = two_heroes();
            tree.handle_message_select_hero_message(message, |_| {});
            assert_eq!(tree.saves.hero, "Lyna_ the Dalish", "{message}");
            assert_eq!(tree.saves.current_hero(), "Lyna: the Dalish", "{message}");
        }
    }

    /// 0x006D1790: `RefreshSaves` (0x006D1160, the call at 0x006D1838) runs for every index, a bad one included, and after
    /// the choice, so it lists the new hero's saves.
    #[test]
    fn handle_message_select_hero_message_0x006d1790_lists_the_saves_after_the_choice() {
        for (message, listed) in [
            ("SaveLoad.SelectHero 1", "Aedan_ Cousland"),
            ("SaveLoad.SelectHero -1", "Lyna_ the Dalish"),
            ("SaveLoad.SelectHero 9", "Lyna_ the Dalish"),
        ] {
            let mut tree = two_heroes();
            let mut seen = Vec::new();
            tree.handle_message_select_hero_message(message, |t| seen.push(t.saves.hero.clone()));
            assert_eq!(seen, vec![listed.to_owned()], "{message}");
        }
    }

    /// 0x006D1790 calls no `RefreshHeroes` (0x006CFB60): the hero list is left as it was.
    #[test]
    fn handle_message_select_hero_message_0x006d1790_leaves_the_hero_list() {
        let mut tree = two_heroes();
        let before: Vec<(String, String)> = tree
            .saves
            .heroes
            .iter()
            .map(|h| (h.name.clone(), h.folder.clone()))
            .collect();
        tree.handle_message_select_hero_message("SaveLoad.SelectHero 1", |_| {});
        let after: Vec<(String, String)> = tree
            .saves
            .heroes
            .iter()
            .map(|h| (h.name.clone(), h.folder.clone()))
            .collect();
        assert_eq!(before, after);
    }

    /// 0x006D1790 answers 1 (`MOV AL, 1` at 0x006D183E) for any index: the message is handled.
    #[test]
    fn handle_message_select_hero_message_0x006d1790_is_always_handled() {
        for message in [
            "SaveLoad.SelectHero 0",
            "SaveLoad.SelectHero -1",
            "SaveLoad.SelectHero 5",
        ] {
            assert!(
                two_heroes().handle_message_select_hero_message(message, |_| {}),
                "{message}"
            );
        }
    }

    /// `HandleMessage_SaveGameMessage` (0x006D1C60) once its save is begun: the description emptied (0x006D1E1D), then
    /// `SetMode(0)` (0x006D1E23): the mode 0, the list emptied and the open slot -1. The hero chosen stays.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_begun_empties_the_name_and_sets_mode_0() {
        let mut t = Tree::default();
        t.written
            .insert(Tree::SAVE_NAME.to_owned(), "Before the Landsmeet".to_owned());
        t.saves.mode = crate::gui::panels::saves::MODE_SAVE;
        t.saves.open_slot = 4;
        t.saves.hero = "Surana".to_owned();
        t.saves.files.push(crate::gui::views::SaveEntry::default());
        t.save_game_begun();
        assert_eq!(t.written.get(Tree::SAVE_NAME).map(String::as_str), Some(""));
        assert_eq!(t.saves.mode, crate::gui::panels::saves::MODE_NONE);
        assert!(t.saves.files.is_empty());
        assert_eq!(t.saves.open_slot, crate::gui::views::SaveView::CLEARED_SLOT);
        assert_eq!(t.saves.hero, "Surana");
    }

    /// A tree with `screen` up and `pushed` over it.
    fn stacked(screen: Screen, pushed: &[Screen]) -> Tree {
        let mut t = Tree {
            front_end: 2,
            ..Tree::default()
        };
        t.full_screens.show_and_push(screen);
        for s in pushed {
            t.full_screens.show_and_push(*s);
        }
        t
    }

    /// The mode is finished first (`FinishFullScreenGUIForMode` 0x0060B200, the CALL at 0x0060B2E3): in character creation
    /// with the hero's folder made, the controller's next update leaves creation for the base mode.
    #[test]
    fn handle_message_hide_full_screen_gui_message_0x0060b2e0_finishes_character_creation() {
        let mut world = World::default();
        world.ask_and_take(GameMode::Explore, true);
        world.set_game_mode(GameMode::CharGen, false);
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
        let mut t = stacked(Screen::LevelUp, &[]);
        t.handle_message_hide_full_screen_gui_message(&mut world, true);
        assert!(!world.interface().chargen.is_interruptible());
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    }

    /// In character creation with the hero's folder not made (`SaveGame::CreateCharacterFolder` false, the JZ at
    /// 0x0060B235) creation is not finished; the screens are popped all the same (the CALL at 0x0060B2EF).
    #[test]
    fn handle_message_hide_full_screen_gui_message_0x0060b2e0_without_the_folder_only_pops() {
        let mut world = World::default();
        world.ask_and_take(GameMode::Explore, true);
        world.set_game_mode(GameMode::CharGen, false);
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
        let mut t = stacked(Screen::LevelUp, &[]);
        assert!(t.handle_message_hide_full_screen_gui_message(&mut world, false));
        assert!(world.interface().chargen.is_interruptible(), "creation is not finished");
        assert!(!t.any_screen(), "the screen is closed all the same");
        world.tick(0.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
    }
}
