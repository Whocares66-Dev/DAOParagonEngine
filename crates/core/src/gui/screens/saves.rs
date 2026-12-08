//! The save and load screen's hero selection, list refresh, and save start.

use crate::gui::tree::{HeroEntry, Tree};

impl Tree {
    /// `SaveLoad.SelectHero <n>` (`SaveLoadProxy::HandleMessage_SelectHeroMessage` 0x006D1790): the hero the save
    /// screen lists the saves of, an index of 0 or more inside the hero list (0x006D179D, 0x006D17C6) with a hero there
    /// (0x006D17E9) taken (its name and save folder, one value here: the ledger's note on 0x006D1817). The engine
    /// delivers a movie's `SendMessage` synchronously (0x0051B5E0 → `Messages::Send` 0x004D20C0; DAOLib dev/GUI.md),
    /// and saveload's `ConfirmHero` plays the Load scene straight after its send, whose `PlayerName_mc` reads
    /// `SaveLoad.CurrentHero` as it is made (SaveLoad.as). The caller lists the saves again at once, for any index, a
    /// bad one included (`RefreshSaves` called unconditionally, 0x006D1838). An index past the list is left.
    pub fn hero_selected(&mut self, message: &str) {
        if let Some(h) = message
            .strip_prefix("SaveLoad.SelectHero ")
            .and_then(|n| n.trim().parse::<usize>().ok())
            .and_then(|i| self.saves.heroes.get(i))
        {
            self.saves.hero = h.folder.clone();
            // CurrentHero takes the entry's Name with it, over a name `ChooseHero` (0x006CBF10) gave it from the
            // party's hero (0x006CC016).
            self.saves.hero_name = None;
        }
    }

    /// `SaveLoadProxy::HandleMessage_SelectHeroMessage` (0x006D1790): the hero at the message's index is chosen
    /// ([`Tree::hero_selected`]), then the saves are listed again (`RefreshSaves` 0x006D1160, called at 0x006D1838
    /// whatever the index), `refresh_saves` being the caller's listing from the install. The hero list is not made
    /// again (no `RefreshHeroes` 0x006CFB60) and the mode is not touched. The message is handled (`MOV AL, 1` at
    /// 0x006D183E).
    pub fn handle_message_select_hero_message(&mut self, message: &str, refresh_saves: impl FnOnce(&mut Self)) -> bool {
        self.hero_selected(message);
        refresh_saves(self);
        true
    }

    /// `SaveLoadProxy::HandleMessage_RefreshHeroesMessage` (0x006D0890): the hero list made again, every character's
    /// (`RefreshHeroes(0)` 0x006CFB60, the `PUSH 0` at 0x006D0890: no narrowing for the import), `heroes` being the
    /// caller's making of it from the install. `RefreshHeroes` empties the list first (`ClearHeroList` 0x006CE9D0, the
    /// list at +0x150 alone), so the list is `heroes` and nothing of the one before; the hero chosen, the mode and the
    /// saves' list stay as they were (no `RefreshSaves` 0x006D1160). The message is handled (`MOV AL, 1` at
    /// 0x006D0897).
    ///
    /// Left: the `RET 0x4` (0x006D0899) pops the message's pointer, which the handler never reads; here the message is
    /// matched by its name before the call.
    pub fn handle_message_refresh_heroes_message(&mut self, heroes: Vec<HeroEntry>) -> bool {
        self.saves.heroes = heroes;
        true
    }

    /// The save screen's description as the movie wrote it (`SaveLoad.SaveName`, the proxy's +0x10C): the name a manual
    /// save is begun with.
    pub const SAVE_NAME: &str = "SaveLoad.SaveName";

    /// `SaveLoadProxy::HandleMessage_SaveGameMessage` (0x006D1C60) once its save is begun
    /// ([`crate::save::ask::ask_for_save`] gave the slot, `BeginSave` 0x005D7FC0 called at 0x006D1E0C): the description
    /// (+0x10C, [`Tree::SAVE_NAME`]) set to the empty string (slot 0x54 at 0x006D1E1D), then `SetMode(0)` (0x006D1A50,
    /// the CALL at 0x006D1E23: the mode 0 and the saves cleared). A kind other than 0 also empties the description
    /// before the save (0x006D1DEC), which is why only a manual save is begun with one.
    pub fn save_game_begun(&mut self) {
        self.written.insert(Self::SAVE_NAME.to_owned(), String::new());
        self.saves.set_mode(crate::gui::panels::saves::MODE_NONE, None, |_| {});
    }
}
