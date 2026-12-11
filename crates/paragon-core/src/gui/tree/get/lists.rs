//! List sizes and shared lookups by index or object id.

use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;
use crate::gui::views::{ChainView, ItemView};

impl Tree {
    /// How many members a list has (`GetNumMembers`): 0 for a path that is no list.
    pub fn count(&self, path: &str) -> usize {
        self.world_map_count(path)
            .or_else(|| self.map_count(path))
            .or_else(|| (path == "Client.ModuleInfoList").then_some(self.module_infos.len()))
            .or_else(|| (path == "GameModePregame.CreditEntryNames").then_some(self.credit_entries.len()))
            .or_else(|| self.content.count(path))
            .or_else(|| crate::gui::panels::tutorials::count(&self.tutorials, path))
            .or_else(|| crate::gui::panels::chanters::count(self.chanters.as_ref(), path))
            .or_else(|| {
                let tactics = self.members.get(self.selected).and_then(|m| m.tactics.as_ref());
                crate::ai::tactics::screen::member_count(tactics, path)
            })
            .or_else(|| crate::gui::panels::crafting::count(&self.crafting, path))
            .or_else(|| crate::gui::panels::store::count(self.store.as_ref(), &self.backpack_items, path))
            .or_else(|| self.item_list_count(path))
            .or_else(|| {
                if self.upgrade.is_some() && self.up(Screen::ItemUpgrade) {
                    return crate::gui::panels::upgrade::count(self, path);
                }
                None
            })
            .or_else(|| crate::gui::panels::fademap::count(self, path))
            .or_else(|| crate::gui::panels::appearance::count(&self.appearance, path))
            .or_else(|| {
                path.strip_prefix("Journal.")
                    .map(|rest| self.journal_count(rest).unwrap_or(0))
            })
            .or_else(|| {
                path.strip_prefix("ClientOptions.")
                    .map(|list| self.options.count(list).unwrap_or(0))
            })
            .or_else(|| self.picker_count(path))
            .or_else(|| self.party_count(path))
            .or_else(|| self.inventory_count(path))
            .or_else(|| self.chains_count(path))
            .or_else(|| self.save_load_count(path))
            .or_else(|| self.conversation_count(path))
            .or_else(|| self.effect_list_count(path))
            .unwrap_or(0)
    }

    /// How many effect icons a creature's `EffectList` holds (`GUI.SelectedChar.EffectList`, `SelectedChar.EffectList`,
    /// `Party.Members.<i>.EffectList`, `Party.Summons.<i>.EffectList`, `Party.PoolMembers.<i>.EffectList`).
    fn effect_list_count(&self, path: &str) -> Option<usize> {
        if matches!(path, "GUI.SelectedChar.EffectList" | "SelectedChar.EffectList") {
            return Some(self.effect_count());
        }
        let rest = path.strip_prefix("Party.")?.strip_suffix(".EffectList")?;
        let (list, n) = rest.split_once('.')?;
        let idx = n.parse::<usize>().ok()?;
        Some(self.party_list_member(list, idx).map_or(0, |m| m.effects.len()))
    }

    /// An item's list members (`Properties`, `PropertyPowers`, `RuneSlots`), under any token path that resolves to an
    /// item (`GUI.SelectedChar.Equipment.<slot>`, `GUIInventory.PartyBackpackView.<n>.Item`, `GUIStore.StoreView.<n>.Item`,
    /// `Party.Members.<i>.Equipment.<slot>`, `...RuneSlots.<k>`, etc.).
    fn item_list_count(&self, path: &str) -> Option<usize> {
        let (_, tail) = path.rsplit_once('.')?;
        matches!(tail, "Properties" | "PropertyPowers" | "RuneSlots")
            .then(|| self.get(path).and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// How many entries a list of the party picker holds, none for another path.
    fn picker_count(&self, path: &str) -> Option<usize> {
        let picker = self.picker.as_ref();
        match path {
            "PartyPicker.LockedPartyMembers" => Some(picker.map_or(0, |p| p.locked.len())),
            "PartyPicker.SelectedPartyMember" => Some(picker.map_or(0, |p| p.chosen.len())),
            _ => None,
        }
    }

    /// The level-up's list by its token name ([`crate::gui::tree::lists::chain_kind`]; any other name is `SkillChains`'), a member
    /// of it.
    pub fn chain(&self, list: &str, n: usize) -> Option<&ChainView> {
        const SKILL_CHAINS: i32 = 3;
        let kind = crate::gui::tree::lists::chain_kind(list).unwrap_or(SKILL_CHAINS);
        self.chains.get(&kind)?.get(n)
    }

    /// An item the interface has been given, by its id: the backpack's, a plot item, the container's, the store's,
    /// the upgrade screen's, or a member's worn.
    pub fn item(&self, id: u32) -> Option<&ItemView> {
        self.backpack_items
            .iter()
            .chain(&self.plot_items)
            .chain(self.container.iter().flat_map(|c| c.items.iter()))
            .chain(self.store.iter().flat_map(|s| s.items.iter()))
            .chain(self.members.iter().flat_map(|m| m.equipment.values()))
            .chain(self.outsider.iter().flat_map(|m| m.equipment.values()))
            .chain(
                self.upgrade
                    .iter()
                    .flat_map(|u| u.backpack.iter().chain(u.inactive.iter().map(|(item, _)| item))),
            )
            .find(|i| i.id == id)
    }
}
