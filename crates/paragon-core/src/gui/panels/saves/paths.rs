/// The save and load screens as their movie reads them below the root `SaveLoad` (`SaveLoadProxy`, its constructor
/// 0x006D2230 filing each attribute by name): the mode, the free slot, the current hero, whether saving is on, and the
/// lists of saves and heroes. A list's own text is empty; it tells its observers when its saves or heroes change
/// (lists.rs).
impl crate::gui::tree::Tree {
    /// A path below `SaveLoad`.
    pub(crate) fn save_load_path(&self, rest: &[&str]) -> Option<String> {
        use crate::gui::panels::openers::{flag, index};
        let s = &self.saves;
        match rest {
            ["Mode"] => Some(s.mode.to_string()),
            ["OpenSlot"] => Some(s.open_slot.to_string()),
            // CurrentHero (+0xBC) and CurrentHeroDir (+0xE4), set together (`ResetForPregame` 0x006D0720,
            // `ImportHeroFromSave` 0x006D1850): the chosen hero's Name (HeroInfo +0x70, 0x006D0824) and its folder
            // (HeroInfo +0x98, 0x006D086F), which the list here is keyed by.
            ["CurrentHero"] => Some(s.current_hero().to_owned()),
            ["CurrentHeroDir"] => Some(s.hero.clone()),
            ["SavingEnabled"] => Some(flag(self.saving_enabled)),
            ["ImportItemIssues"] => Some(flag(s.import_item_issues)),
            ["SaveFileList" | "HeroList"] => Some(String::new()),
            ["SaveFileList", n, tail @ ..] => s.files.get(index(n)?)?.field(tail),
            ["HeroList", n, tail @ ..] => s.heroes.get(index(n)?)?.field(tail),
            _ => None,
        }
    }

    /// How many saves or heroes a list below `SaveLoad` holds, none for another path.
    pub(crate) fn save_load_count(&self, path: &str) -> Option<usize> {
        match path {
            "SaveLoad.SaveFileList" => Some(self.saves.files.len()),
            "SaveLoad.HeroList" => Some(self.saves.heroes.len()),
            _ => None,
        }
    }
}
