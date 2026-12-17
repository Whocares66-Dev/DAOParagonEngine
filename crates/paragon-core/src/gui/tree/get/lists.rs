//! List sizes and shared lookups by index or object id.

use crate::game::party::party_bar::BAR_SLOTS;
use crate::gui::tree::Tree;
use crate::gui::views::{ChainView, ItemView};

impl Tree {
    /// How many members a list or an object has (`GetNumMembers` 0x0051BE40, the attribute's `GetMemberCount`): an
    /// object's whose members the tree models ([`Tree::member_names`]), else a list's; 0 for a path that is neither.
    pub fn count(&self, path: &str) -> usize {
        if let Some(names) = self.member_names(path) {
            return names.len();
        }
        match path {
            "WorldMap.PrimaryMap.Locations" => return self.worldmap.pins.len(),
            "WorldMap.PrimaryMap.TravelPathBeforeRandomEncounter" => return self.worldmap.before.len(),
            "WorldMap.PrimaryMap.TravelPathAfterRandomEncounter" => return self.worldmap.after.len(),
            "Journal.PlotGivers" => return self.mapview.givers.len(),
            "Journal.PlotDestinations" => return self.mapview.destinations.len(),
            "MapNoteList.MapNotes" => return self.mapview.notes.len(),
            "Client.ModuleInfoList" => return self.module_infos.len(),
            "GameModePregame.CreditEntryNames" => return self.credit_entries.len(),
            _ => {}
        }
        self.content
            .count(path)
            .or_else(|| crate::gui::panels::tutorials::count(&self.tutorials, path))
            .or_else(|| crate::gui::panels::chanters::count(self.chanters.as_ref(), path))
            .or_else(|| {
                let tactics = self.screens_member().and_then(|m| m.tactics.as_ref());
                crate::ai::tactics::screen::member_count(tactics, path)
            })
            .or_else(|| crate::gui::panels::crafting::count(&self.crafting, path))
            .or_else(|| crate::gui::panels::store::count(self.store.as_ref(), &self.backpack_items, path))
            .or_else(|| self.item_list_count(path))
            .or_else(|| crate::gui::panels::upgrade::count(self, path))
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
            .or_else(|| match path {
                "PartyPicker.LockedPartyMembers" => Some(self.picker.as_ref().map_or(0, |p| p.locked.len())),
                "PartyPicker.SelectedPartyMember" => Some(self.picker.as_ref().map_or(0, |p| p.chosen.len())),
                // RebuildBar (0x00635B60) keeps all four slots, including empty members and summons.
                "Party.Members" => Some(BAR_SLOTS),
                "Party.Summons" => Some(self.summons.len()),
                "Party.Approval" => Some(self.approvals.len()),
                "Party.Alerts" => Some(self.alerts.list.len()),
                "Party.UberAlerts" => Some(self.alerts.uber.len()),
                "Party.PoolMembers" => Some(self.pool_members.len()),
                "GUIInventory.PartyBackpackView" => Some(self.backpack_items.len()),
                "GUIInventory.PartyPlotItemsView" => Some(self.plot_items.len()),
                "Container.Inventory" | "GUIInventory.ContainerView" => {
                    Some(self.container.as_ref().map_or(0, |c| c.items.len()))
                }
                _ => None,
            })
            .or_else(|| self.chains_count(path))
            .or_else(|| match path {
                "SaveLoad.SaveFileList" => Some(self.saves.files.len()),
                "SaveLoad.HeroList" => Some(self.saves.heroes.len()),
                "Conversation.Responses" => Some(self.conversation.as_ref().map_or(0, |c| c.responses.len())),
                _ => None,
            })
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

    /// The level-up's list by its token name ([`crate::gui::tree::lists::chain_kind`]), a member of it; none for any
    /// other name, which `ResolvePath` 0x005C6C80 finds no member for (the creature's Stats file only the three,
    /// `RegisterCreatureAbilitiesAttributes` 0x0071AB10), so `GetAbilityAttributes` 0x00714570 answers nothing.
    pub fn chain(&self, list: &str, n: usize) -> Option<&ChainView> {
        self.chains.get(&crate::gui::tree::lists::chain_kind(list)?)?.get(n)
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
