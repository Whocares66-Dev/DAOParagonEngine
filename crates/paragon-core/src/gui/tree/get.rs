//! The path walk: a path's text and a list's count, by the root the path starts with. The exe's tree is a map of roots
//! by name (`SmartData::TokenManager`, 0x005C7470), each root the object that filed it, walked a segment at a time
//! (`ResolvePath` 0x005C6C80). Here each root's object is answered by the file of the screen or the class it belongs to
//! (the panels under gui/panels/); the system module handles the roots without a panel.

mod lists;
mod system;

#[cfg(test)]
mod item_tests;
#[cfg(test)]
mod party_tests;
#[cfg(test)]
mod scene_tests;

use super::Tree;

/// A bare root has no segments below it. A trailing dot adds an empty segment.
fn with_tail<R>(tail: Option<&str>, read: impl FnOnce(&[&str]) -> R) -> R {
    match tail {
        Some(path) => super::with_parts(path, read),
        None => read(&[]),
    }
}

impl Tree {
    /// A path's text (`GuiExternal::GetValue` 0x0051EC60: the attribute `TokenManager::Find` 0x005C6E80 finds by the
    /// path's [`token_path`](super::token_path), then its `GetText`), or none where the tree has nothing there. An
    /// item's list answers the empty string whatever it holds, as an array attribute's `GetText` does
    /// (`Attribute<ECDynArray<E>>::GetText`, SmartData/Attribute.h); its count is `GetNumMembers`' ([`Self::count`]).
    pub fn get(&self, path: &str) -> Option<String> {
        let path = super::token_path(path);
        let text = self.text(&path)?;
        Some(Self::item_list(&path).map_or(text, |_| String::new()))
    }

    /// A token path's text before an array's `GetText`: an item's list answers its count.
    fn text(&self, path: &str) -> Option<String> {
        // Console book movies (`gp_inventory`, `gp_characterrecord`, `gp_journal`, `gp_map`, `gp_abilities`)
        // do not write `GUI.SelectedBookPage` themselves; `gp_bookback.gfx`'s `NavBar` observes it to show,
        // highlight, and animate LT/RT feedback for the active console Book tab. The loot window (`gp_container.gfx`),
        // which has the inventory's screen here, is no page of the Book, and takes the pad only while none is open.
        if path == "GUI.SelectedBookPage" && self.controller.ui_mode() == crate::gui::controller::UiMode::Console {
            let page = self
                .full_screens
                .ids()
                .iter()
                .rev()
                .filter(|&&s| s != crate::gui::full_screen::Screen::Inventory || !self.loot_window_up())
                .find(|s| crate::gui::full_screen::CONSOLE_CYCLE.contains(s))
                .map_or(super::NO_BOOK_PAGE, |s| s.id());
            return Some(page.to_string());
        }
        // What the interface itself wrote (`SetValue`) is the attribute's value from then on.
        if let Some(v) = self.written.get(path) {
            return Some(v.clone());
        }
        let (root, tail) = path
            .split_once('.')
            .map_or((path, None), |(root, tail)| (root, Some(tail)));
        // The screens whose creature or lists stand under another root's name while they are up.
        if let Some(v) = crate::gui::panels::abilities::get(self, path) {
            return Some(v);
        }
        if matches!(root, "GUI" | "GUIItemUpgrade" | "Party")
            && let Some(v) = crate::gui::panels::upgrade::get(self, path)
        {
            return v;
        }
        if let Some(v) = crate::gui::panels::army::get(self.army.as_ref(), path) {
            return v;
        }
        if let Some(v) = crate::gui::panels::fademap::get(self, path) {
            return v;
        }
        if let Some(v) = self.chargen_creature_path(path) {
            return v;
        }
        let lookup: fn(&Self, &[&str]) -> Option<String> = match root {
            "Area" | "GUIMain" | "Player" | "GameModeExplore" | "MapNoteList" => {
                return with_tail(tail, |rest| self.map_path(root, rest));
            }
            "GUI" => Self::gui_path,
            "SelectedChar" => Self::selected_member,
            "Party" => Self::party_value,
            "Objects" => Self::objects_path,
            "Journal" => Self::journal_value,
            "GUIJournal" => |tree, rest| tree.journal_scene.get(rest),
            "WorldMap" => Self::world_map_path,
            "GUIInventory" | "GUIContainer" => Self::inventory_path,
            "Container" => Self::container_path,
            "Store" => |tree, rest| crate::gui::panels::store::store_path(tree.store.as_ref(), rest),
            "GUIStore" => {
                |tree, rest| crate::gui::panels::store::scene_path(tree.store.as_ref(), &tree.backpack_items, rest)
            }
            "GUIAchievementUnlocked" => |tree, rest| tree.achievement_popup.as_ref()?.get(rest),
            "GUICommunityFeatures" => |tree, rest| tree.profile.as_ref()?.get(rest),
            "GUICrafting" => |tree, rest| crate::gui::panels::crafting::get(&tree.crafting, rest),
            "PartyPicker" => Self::party_picker_path,
            "SaveLoad" => Self::save_load_path,
            "ClientOptions" => Self::client_options_path,
            "InputMappings" => Self::input_mappings_path,
            "GUICharGen" => Self::chargen_scene_path,
            "Paperdoll" => Self::paperdoll_path,
            "Conversation" => Self::conversation_path,
            "Cutscene" => Self::cutscene_path,
            "Tutorials" => |tree, rest| crate::gui::panels::tutorials::get(&tree.tutorials, rest),
            _ => return self.system_path(root, tail),
        };
        with_tail(tail, |rest| lookup(self, rest))
    }

    /// A path below `Party`: `AutoLevelDefault`, the bool attribute `CCParty::CCParty` (0x0063A3C0) names (+0x84, the
    /// byte `GetAutoLevelFollowers` 0x00666300 pushes), as a bool attribute's text, "1" or "0"; every other member is
    /// the HUD's ([`Self::party_path`]).
    fn party_value(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["AutoLevelDefault"] => Some(u8::from(self.auto_level_default).to_string()),
            ["HealingPotionCount"] => Some(self.controller.healing_potion_count.to_string()),
            _ => self.party_path(rest),
        }
    }

    fn journal_value(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["PlotGivers" | "PlotDestinations", ..] => self.map_path("Journal", rest),
            ["ChanterBoard", tail @ ..] => crate::gui::panels::chanters::get(self.chanters.as_ref()?, tail),
            _ => self.journal_path(rest),
        }
    }
}
