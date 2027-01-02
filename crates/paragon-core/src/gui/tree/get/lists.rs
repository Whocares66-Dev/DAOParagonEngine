//! List sizes and shared lookups by index or object id.

use crate::game::party::party_bar::BAR_SLOTS;
use crate::gui::tree::Tree;
use crate::gui::views::{ChainView, ItemView};

impl Tree {
    /// What `GetNumMembers` (0x0051BE40) answers for `path`: [`Tree::count`] of the attribute `TokenManager::Find`
    /// (0x005C6E80) answers, and none where it answers no attribute at all (the null pointer the command tests,
    /// `TEST ESI, ESI` at 0x0051BEA0), which leaves the movie's `fsc_retval` as it was. That is a path of no segment:
    /// `ResolvePath` (0x005C6C80) looks nothing up with `TokenPath`'s count 0. A path the tree lacks is not that case:
    /// the exe's lookups answer the shared null attribute (0x00BF99E0) for a root or a member they lack
    /// (`NamedMemberLookup::FindMember` 0x004072F0), whose `GetMemberCount` is 0 (the slot +0x40 of its vtable
    /// 0x00AFFC5C, 0x004137B0), and the command sets that 0.
    ///
    /// Left: a list of attribute pointers that holds a null one in a slot it has (`IndexedPointerMemberLookup`'s
    /// `FindMemberPolicy` hands the slot's pointer on as it is), the other way `Find` answers no attribute; the tree
    /// keeps no such slot apart from a path it lacks.
    pub fn member_count(&self, path: &str) -> Option<usize> {
        Self::has_token_segments(path).then(|| self.count(path))
    }

    /// How many members a list or an object has (the attribute's `GetMemberCount`, which `GetNumMembers` 0x0051BE40
    /// answers through [`Tree::member_count`]): an object's whose members the tree models ([`Tree::member_names`]),
    /// else a list's; 0 for a path that is neither.
    pub fn count(&self, path: &str) -> usize {
        let path = &*crate::gui::tree::token_path(path);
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
            "Paperdoll.SeededCharacters" => return self.paperdoll.seeded.len(),
            "Client.ModuleInfoList" => return self.module_infos.len(),
            "GUICommunityFeatures.ScreenshotFilters" => return self.profile.as_ref().map_or(0, |p| p.filters.len()),
            "GUICommunityFeatures.ScreenshotInfo" => return self.profile.as_ref().map_or(0, |p| p.screenshots.len()),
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
                // `GameModePartyPicker::GameModePartyPicker` (0x0076BAB0): `selectedPartyMember.Resize(4)` holds four
                // fixed slots (`0xFFFFFFFF` when empty).
                "PartyPicker.SelectedPartyMember" => Some(
                    self.picker
                        .as_ref()
                        .map_or(0, |_| crate::game_modes::screens::PICKER_MOST),
                ),
                // RebuildBar (0x00635B60) keeps all four slots, including empty members and summons.
                "Party.Members" => Some(BAR_SLOTS),
                "Party.Summons" => Some(self.summons.len()),
                "Party.Approval" => Some(self.approvals.len()),
                "Party.Alerts" => Some(self.alerts.list.len()),
                "Party.UberAlerts" => Some(self.alerts.uber.len()),
                "Party.PoolMembers" => Some(self.pool_members.len()),
                "GUIInventory.PartyBackpackView" => Some(self.backpack_items.len()),
                "GUIInventory.PartyPlotItemsView" => Some(self.plot_items.len()),
                "Container.Inventory" => Some(self.container.as_ref().map_or(0, |c| c.inventory_count)),
                "GUIInventory.ContainerView" => Some(self.container.as_ref().map_or(0, |c| c.items.len())),
                _ => None,
            })
            .or_else(|| {
                let (index, list) = path.strip_prefix("Paperdoll.SeededCharacters.")?.split_once('.')?;
                self.paperdoll.seeded.get(index.parse::<usize>().ok()?)?.count(list)
            })
            .or_else(|| self.chains_count(path))
            .or_else(|| match path {
                "SaveLoad.SaveFileList" => Some(self.saves.files.len()),
                "SaveLoad.HeroList" => Some(self.saves.heroes.len()),
                "Conversation.Responses" => Some(self.conversation.as_ref().map_or(0, |c| c.responses.len())),
                _ => None,
            })
            .or_else(|| self.effect_list_count(path))
            .or_else(|| crate::gui::panels::abilities::minimized_headers_count(self, path))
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
        Self::item_list(path).map(|_| self.text(path).and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// An item's list (`CCItem::RegisterDataTree` 0x007546F0: `Properties`, `PropertyPowers`, `RuneSlots`) a path ends
    /// in: the item's path and the list's name.
    pub(crate) fn item_list(path: &str) -> Option<(&str, &str)> {
        path.rsplit_once('.')
            .filter(|(_, list)| matches!(*list, "Properties" | "PropertyPowers" | "RuneSlots"))
    }

    /// `SetFromText` of an item's list (`ArrayFromText`, 0x005E4B20 for `Properties` and `PropertyPowers`, 0x00634DB0
    /// for `RuneSlots`): the list emptied whatever the text, on every view of the item (one `CCItem` in the exe) and
    /// of a rune of it. False where the path names no item's list.
    pub(crate) fn clear_item_list(&mut self, path: &str) -> bool {
        let Some((id, list)) = Self::item_list(path)
            .and_then(|(item, list)| Some((self.text(&format!("{item}.ID"))?.parse().ok()?, list)))
        else {
            return false;
        };
        let list = list.to_owned();
        self.backpack_items
            .iter_mut()
            .chain(&mut self.plot_items)
            .chain(self.container.iter_mut().flat_map(|c| c.items.iter_mut()))
            .chain(self.store.iter_mut().flat_map(|s| s.items.iter_mut()))
            .chain(self.members.iter_mut().flat_map(|m| m.equipment.values_mut()))
            .chain(self.pool_members.iter_mut().flat_map(|m| m.equipment.values_mut()))
            .chain(self.outsider.iter_mut().flat_map(|m| m.equipment.values_mut()))
            .chain(
                self.upgrade
                    .iter_mut()
                    .flat_map(|u| u.backpack.iter_mut().chain(u.inactive.iter_mut().map(|(item, _)| item))),
            )
            .for_each(|item| item.clear_list(id, &list));
        true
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
            .chain(self.pool_members.iter().flat_map(|m| m.equipment.values()))
            .chain(self.outsider.iter().flat_map(|m| m.equipment.values()))
            .chain(
                self.upgrade
                    .iter()
                    .flat_map(|u| u.backpack.iter().chain(u.inactive.iter().map(|(item, _)| item))),
            )
            .find(|i| i.id == id)
    }
}

#[cfg(test)]
mod tests {
    use crate::game::party::party_bar::BAR_SLOTS;
    use crate::gui::tree::Tree;

    /// `GetNumMembers` 0x0051BE40 sets its answer whenever `TokenManager::Find` 0x005C6E80 answers an attribute, the
    /// shared null attribute (0x00BF99E0) included, whose member count is 0 (0x004137B0). It sets none for the null
    /// pointer alone, which `ResolvePath` 0x005C6C80 answers for a path `SplitText` 0x005C8070 cuts no segment from.
    #[test]
    fn get_num_members_answers_nothing_only_for_a_path_of_no_segment() {
        let tree = Tree::default();
        for path in ["", ".", "..."] {
            assert_eq!(tree.member_count(path), None, "{path:?}");
        }
        // A root or a member the tree lacks, and a segment of blanks (a root no one registered): the null attribute's 0.
        for path in ["NoSuchRoot", "NoSuchRoot.NoSuchMember", " "] {
            assert_eq!(tree.member_count(path), Some(0), "{path:?}");
        }
        // A list the tree has with nothing in it is 0 as well, and one with members its count.
        assert_eq!(tree.member_count("Client.ModuleInfoList"), Some(0));
        assert_eq!(tree.member_count("Scaleform"), Some(2));
        assert_eq!(tree.member_count("Party.Members"), Some(BAR_SLOTS));
        // The empty segments are passed over, as in any token path.
        assert_eq!(tree.member_count(".Party..Members."), Some(BAR_SLOTS));
    }
}
