//! The inventory and store screens' item lists, as `FilteredGroupedItemView::Refresh` (0x007FB570) makes them: the filter
//! the tab chose, the recipes the party already knows left out, equal items folded into one entry with a count, and the
//! location's sort (item_order.rs). Read in DAOLib dev/GUI.md (gui-34/35) and checked in the exe's decompilation.

use super::item_order::sorted;
use crate::game::crafting::BASE_ITEM_RECIPE;
use crate::gui::views::{ContainerView, ItemView};
use crate::world::World;

/// The item lists' filters, keyed as the view's map is (the constructor 0x007FAEB0): the `SetItemListFilter` value of a tab.
/// `SetFilterByKey` (0x007FBBD0) takes `filters[key]`, which inserts a null filter for an unknown key: [`Self::All`] is
/// the null filter, key 0 and any other, that accepts everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemFilter {
    All,
    Weapons,
    Armour,
    Accessories,
    Other,
    Crafting,
    Plot,
    BuybackSellback,
}

/// The tab key of [`ItemFilter::All`], the filter a new view has (`FilteredGroupedItemView`'s constructor, 0x007FAEB0).
pub const ALL_ITEMS_KEY: i32 = 0;

impl ItemFilter {
    pub fn from_key(key: i32) -> Self {
        match key {
            1 => Self::Weapons,
            2 => Self::Armour,
            3 => Self::Accessories,
            4 => Self::Other,
            5 => Self::Crafting,
            6 => Self::Plot,
            7 => Self::BuybackSellback,
            _ => Self::All,
        }
    }

    /// Each filter's `Accept` (0x0080E010 weapons, 0x0080E030 armour, 0x0080E070 accessories, 0x0080E0C0 other, 0x0080E110
    /// crafting, 0x0080E100 plot, 0x0080E120 buy-back and sell-back), on bitm_base's EquippableSlots mask (1 << slot) and
    /// the item's tag, not its StorePanel.
    pub fn accepts(self, item: &ItemView) -> bool {
        let mask = item.slots;
        match self {
            Self::All => true,
            // The main hand, ammunition, Shale's right arm.
            Self::Weapons => mask & 0x10005 != 0,
            // Chest, head, boots, gloves, Shale's chest, the dog's warpaint and collar; or the off hand alone (shields).
            Self::Armour => mask & 0xC80F0 != 0 || mask == 2,
            // The rings, the amulet, the belt.
            Self::Accessories => mask & 0x1E00 != 0,
            Self::Other => mask & 0xD9EF7 == 0 && !is_crafting_item(item),
            Self::Crafting => is_crafting_item(item),
            Self::Plot => item.plot,
            // The trade state (item +0x5C0) is anything but 0: bought from a store or sold to one.
            Self::BuybackSellback => item.store_flag != 0,
        }
    }
}

/// The crafting items' tag mark, the wide string at 0xB26568 that 0x0080E096 pushes.
const CRAFTING_TAG_MARK: &str = "_im_cft";

/// Where the mark's first occurrence must be, in the tag's UTF-16 units (0x0080E0A8 `CMP EAX, 3`).
const CRAFTING_TAG_MARK_AT: usize = 3;

/// `ItemFilter::IsCraftingItem` (0x0080E090): the tag's (item +0xB8) first `_im_cft`, found case-sensitively from its
/// start (`ECString::Find` 0x004C0FB0, its search 0x004C03F0), is at its wide character 3 (as in `gen_im_cft_...`).
/// The tag is a wide string and Find answers an index in its 16-bit units, so what stands before the mark is counted
/// in UTF-16 units, not bytes.
fn is_crafting_item(item: &ItemView) -> bool {
    item.tag
        .find(CRAFTING_TAG_MARK)
        .is_some_and(|at| item.tag[..at].encode_utf16().count() == CRAFTING_TAG_MARK_AT)
}

/// The entry an item makes is `Entry::Entry(item, count)` (0x007F8800), from the build at 0x007FB8E2; a tab's choice is
/// `SetFilterByKey` (0x007FBBD0) over `SetFilter` (0x007FBBB0), which rebuilds the list. The entries are read back by
/// `GetEntry` (0x007F85C0) and `GetEntryCount` (0x007F89C0), as the data tree's paths `GUIStore.StoreView.<n>.Item` and
/// the movie's list length.
///
/// What `Refresh` makes of a location's items (`items`, in the location's order) for the list's filter and the
/// location's sort mode. `known_recipes` are the party's learnt recipes (its inventory +0x20C list +0x38), `grouping_off`
/// the client option `DisableItemGrouping`. Each item returned stands for its entry: its `group_size` is the entry's
/// `GroupSize`, it shows as newly acquired if any item of its group is (which [`mark_newly_acquired`] writes back to the
/// world), and its `instance_key` is the ability and tag of its group's item walked last.
///
/// The steps, as read: collect the items the filter accepts, leaving out a recipe (base item 108) whose `RecipeID` the
/// party knows; walk them from the last to the first, folding an item into the newest entry when its `StackingGroupID` is
/// not 0 and equals the previous entry's and grouping is not off; then sort.
pub fn refresh(
    items: Vec<ItemView>,
    filter: ItemFilter,
    known_recipes: &[i32],
    sort: i32,
    grouping_off: bool,
) -> Vec<ItemView> {
    let mut entries: Vec<ItemView> = Vec::new();
    let mut last = 0;
    for item in items
        .into_iter()
        .rev()
        .filter(|i| filter.accepts(i) && !(i.base_item == BASE_ITEM_RECIPE && known_recipes.contains(&i.recipe)))
    {
        let group = item.stacking_group;
        // Whichever branch, the newest entry's AbilityInstance is then looked up by this item's ability and tag.
        let key = (item.ability, item.tag.clone());
        match entries.last_mut() {
            Some(newest) if group != 0 && group == last && !grouping_off => {
                newest.group_size += 1;
                newest.newly_acquired |= item.newly_acquired;
                newest.instance_key = key;
            }
            _ => {
                last = group;
                entries.push(ItemView {
                    group_size: 1,
                    instance_key: key,
                    ..item
                });
            }
        }
    }
    sorted(entries, sort)
}

/// `GUI::GUIInventory::OnShow` (0x00731280): the `ContainerHasPlotItems` byte (+0x23C) as the inventory's show in its
/// container mode (`ShowContainer`, +0x22C) sets it. It is first 0 (0x00731423); then, the container's view (+0x21C) made
/// over its items, the view filtered by key 6 ([`ItemFilter::Plot`], 0x007314F3) and by key 0 ([`ItemFilter::All`],
/// 0x00731511), and the byte set to 1 (0x00731544) where the two entry counts (`GetEntryCount` 0x007F89C0) are equal: every
/// entry a plot item, an empty container too. The view is made once a show (its attribute null, 0x00731445; the close
/// 0x007315E0 empties it), so the byte is the show's and holds while the panel is up, whatever is taken from it after:
/// `shown` is the panel as it stands (none before its show), `container` the one it is to show, and a panel already up
/// over that container keeps its byte. `items` are the container's, as [`refresh`] takes them.
///
/// Left of the show: the paperdoll made anew at 270 by 459 (0x007312D5), the party's backpack and plot views
/// (0x00731330, 0x007313A2), the token observers' refreshes (0x005C7CE0), the scene's own show and the paperdoll's
/// refresh and movie (0x00731560-0x007315C6), all of which the app's stage, paperdoll and list systems derive each
/// frame; the container found by its token (0x0073144B), kept here as the interface's open container; and the opening
/// sound (0x007314EE), asked where OpenInventory opens the panel.
pub fn gui_inventory_on_show(
    shown: Option<&ContainerView>,
    container: u32,
    items: &[ItemView],
    known_recipes: &[i32],
    grouping_off: bool,
) -> bool {
    if let Some(up) = shown.filter(|up| up.id == container) {
        return up.has_plot_items;
    }
    let count = |filter| refresh(items.to_vec(), filter, known_recipes, 0, grouping_off).len();
    count(ItemFilter::Plot) == count(ItemFilter::All)
}

/// What `Refresh` (0x007FB570) writes back to the items: an item folded into an entry that is newly acquired (item +0x620,
/// 0x007FB842) makes the entry's own item newly acquired (`GetItemById` of the entry's `Item`, its +0x620 set to 1,
/// 0x007FB8CF), so the flag is the world item's, which the save keeps and `ClearNewlyAcquiredFlag` clears. `entries` are
/// [`refresh`]'s, whose `newly_acquired` is already that; an entry whose item is gone is skipped (0x007FB8BC).
pub fn mark_newly_acquired(world: &mut World, entries: &[ItemView]) {
    for e in entries.iter().filter(|e| e.newly_acquired) {
        if let Some(i) = world.get_mut(e.id).and_then(|o| o.item.as_mut())
            && !i.newly_acquired
        {
            i.newly_acquired = true;
        }
    }
}

/// The entries a refresh of the interface's lists showed newly acquired whose world items are not, kept from the refresh,
/// which only reads the world, to [`write_back`](Self::write_back), which makes `Refresh`'s write (0x007FB8CF) right after it
/// in the same frame.
#[derive(bevy_ecs::resource::Resource, Debug, Default)]
pub struct NewlyAcquiredShown(pub Vec<ItemView>);

impl NewlyAcquiredShown {
    /// [`mark_newly_acquired`] over the entries kept, which are let go.
    pub fn write_back(&mut self, world: &mut World) {
        mark_newly_acquired(world, &std::mem::take(&mut self.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn item(id: u32, group: i32) -> ItemView {
        ItemView {
            id,
            stacking_group: group,
            ..Default::default()
        }
    }

    fn ids(v: &[ItemView]) -> Vec<u32> {
        v.iter().map(|i| i.id).collect()
    }

    #[test]
    fn equal_items_fold_into_one_entry_that_counts_them_and_shows_new_if_any_is() {
        // 0x007FB570's walk from the last item to the first: the entry is the last item, which carries the count; a
        // group shows as new when any of its items is; grouping off and group 0 never fold.
        let mut newest = item(3, 7);
        newest.newly_acquired = false;
        let mut older = item(1, 7);
        older.newly_acquired = true;
        let list = vec![older, newest, item(2, 0)];
        let out = refresh(list.clone(), ItemFilter::All, &[], 2, false);
        assert_eq!(ids(&out), [2, 3]);
        assert_eq!(out.iter().map(|i| i.group_size).collect::<Vec<_>>(), [1, 2]);
        assert!(out[1].newly_acquired);
        let out = refresh(list, ItemFilter::All, &[], 2, true);
        assert_eq!(ids(&out), [2, 3, 1]);
    }

    #[test]
    fn a_recipe_the_party_knows_is_not_listed() {
        // Refresh leaves out a base-item-108 item whose RecipeID is in the party's learnt list (0x007FB570).
        let recipe = |id, r| ItemView {
            id,
            base_item: BASE_ITEM_RECIPE,
            recipe: r,
            ..Default::default()
        };
        let out = refresh(vec![recipe(1, 5), recipe(2, 6)], ItemFilter::All, &[5], 2, false);
        assert_eq!(ids(&out), [2]);
    }

    #[test]
    fn a_tab_shows_what_its_filter_accepts_and_an_unknown_tab_everything() {
        let sword = ItemView {
            id: 1,
            slots: 1,
            ..Default::default()
        };
        let shield = ItemView {
            id: 2,
            slots: 2,
            ..Default::default()
        };
        let all = vec![sword, shield];
        assert_eq!(ids(&refresh(all.clone(), ItemFilter::from_key(1), &[], 2, false)), [1]);
        assert_eq!(ids(&refresh(all.clone(), ItemFilter::from_key(2), &[], 2, false)), [2]);
        assert_eq!(refresh(all, ItemFilter::from_key(99), &[], 2, false).len(), 2);
    }

    /// A view with no filter (+0x5C null, 0x007FB67A) lists every item; a tab's filter keeps only what it accepts.
    #[test]
    fn a_list_holds_only_what_its_filter_accepts() {
        let plot = ItemView {
            id: 1,
            plot: true,
            ..Default::default()
        };
        let all = vec![plot, item(2, 0)];
        assert_eq!(ids(&refresh(all.clone(), ItemFilter::All, &[], 2, false)), [2, 1]);
        assert_eq!(ids(&refresh(all, ItemFilter::Plot, &[], 2, false)), [1]);
    }

    /// Base item 108 (+0x4EC, 0x007FB6A2) with a RecipeID (+0x670) the party knows is left out; a recipe it does not know,
    /// or another base item with that RecipeID, is listed.
    #[test]
    fn only_a_known_recipe_is_left_out() {
        let recipe = |id, base, r| ItemView {
            id,
            base_item: base,
            recipe: r,
            ..Default::default()
        };
        let items = vec![
            recipe(1, BASE_ITEM_RECIPE, 5),
            recipe(2, BASE_ITEM_RECIPE, 6),
            recipe(3, BASE_ITEM_RECIPE + 1, 5),
        ];
        assert_eq!(ids(&refresh(items, ItemFilter::All, &[5], 2, false)), [3, 2]);
    }

    /// The walk is from the location's last item to its first (0x007FB7A4): a mode other than 0 or 1 leaves that order.
    #[test]
    fn unsorted_the_list_is_the_location_reversed() {
        let items = vec![item(1, 0), item(2, 0), item(3, 0)];
        assert_eq!(ids(&refresh(items.clone(), ItemFilter::All, &[], 2, false)), [3, 2, 1]);
        assert_eq!(ids(&refresh(items, ItemFilter::All, &[], 7, false)), [3, 2, 1]);
    }

    /// An item folds into the newest entry when its group is not 0, equals the group that entry was made by, and grouping
    /// is not off (0x007FB7CC..0x007FB7E1); the entry's GroupSize counts it (0x007FB83D) and its Item stays the item that
    /// made it (the location's last of the run).
    #[test]
    fn an_item_folds_into_the_newest_entry_of_its_group() {
        let items = vec![item(1, 4), item(2, 4), item(3, 4), item(4, 0), item(5, 0)];
        let out = refresh(items.clone(), ItemFilter::All, &[], 2, false);
        assert_eq!(ids(&out), [5, 4, 3]);
        assert_eq!(out.iter().map(|i| i.group_size).collect::<Vec<_>>(), [1, 1, 3]);
        let off = refresh(items, ItemFilter::All, &[], 2, true);
        assert_eq!(ids(&off), [5, 4, 3, 2, 1]);
        assert!(off.iter().all(|i| i.group_size == 1));
    }

    /// Only a run folds: the group compared is the newest entry's (0x007FB944), so an item of a group after one of another
    /// group starts its own entry.
    #[test]
    fn only_consecutive_items_of_a_group_fold() {
        let out = refresh(vec![item(1, 4), item(2, 9), item(3, 4)], ItemFilter::All, &[], 2, false);
        assert_eq!(ids(&out), [3, 2, 1]);
        assert!(out.iter().all(|i| i.group_size == 1));
    }

    /// A folded item that is newly acquired (+0x620, 0x007FB848) makes the entry's own item newly acquired in the world
    /// (0x007FB8CF); an entry no new item folded into is left as it is, and an entry whose item is gone is skipped.
    #[test]
    fn a_new_folded_item_marks_the_entrys_item_new_in_the_world() {
        let mut world = World::default();
        let add = |w: &mut World, new: bool| {
            let id = w.add(
                crate::world::state::object::ObjectType::Item,
                "gem",
                "gem",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
            data.newly_acquired = new;
            w.get_mut(id).unwrap().item = Some(data);
            id
        };
        let (older, newest, alone) = (add(&mut world, true), add(&mut world, false), add(&mut world, false));
        let view = |w: &World, id: u32, group| ItemView {
            id,
            stacking_group: group,
            newly_acquired: w.get(id).unwrap().item.as_ref().unwrap().newly_acquired,
            ..Default::default()
        };
        let items = vec![view(&world, older, 3), view(&world, newest, 3), view(&world, alone, 0)];
        let mut out = refresh(items, ItemFilter::All, &[], 2, false);
        out.push(ItemView {
            id: 999,
            newly_acquired: true,
            ..Default::default()
        });
        mark_newly_acquired(&mut world, &out);
        let new = |id: u32| world.get(id).unwrap().item.as_ref().unwrap().newly_acquired;
        assert!(new(newest));
        assert!(new(older));
        assert!(!new(alone));
    }

    /// The entries a refresh kept for the write-back are written to their items by it (0x007FB8CF) and let go, so the
    /// write is made once for the refresh that showed them.
    #[test]
    fn the_entries_a_refresh_kept_are_written_back_once() {
        let mut world = World::default();
        let id = world.add(
            crate::world::state::object::ObjectType::Item,
            "gem",
            "gem",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.newly_acquired = false;
        world.get_mut(id).unwrap().item = Some(data);
        let mut shown = NewlyAcquiredShown(vec![ItemView {
            id,
            newly_acquired: true,
            ..Default::default()
        }]);
        shown.write_back(&mut world);
        assert!(world.get(id).unwrap().item.as_ref().unwrap().newly_acquired);
        assert!(shown.0.is_empty());
    }

    /// The entry's AbilityInstance is set after every item from that item's ability (+0x660) and tag (+0xB8)
    /// (0x007FB9CB): a group's is that of its item walked last, the location's first of the run.
    #[test]
    fn an_entrys_instance_is_looked_up_by_its_groups_last_walked_item() {
        let with = |id, ability, tag: &str| ItemView {
            id,
            stacking_group: 4,
            ability,
            tag: tag.into(),
            ..Default::default()
        };
        let out = refresh(
            vec![with(1, 7, "first"), with(2, 8, "second")],
            ItemFilter::All,
            &[],
            2,
            false,
        );
        assert_eq!(ids(&out), [2]);
        assert_eq!(out[0].instance_key, (7, "first".to_owned()));
        let alone = refresh(vec![with(3, 9, "own")], ItemFilter::All, &[], 2, false);
        assert_eq!(alone[0].instance_key, (9, "own".to_owned()));
    }

    /// After the walk the list is sorted by the location's mode (0x007FBA65): 0 by type (0x007FBAF3, InvSubgroup first),
    /// 1 by name (0x007FBAB0), anything else not sorted.
    #[test]
    fn the_list_is_sorted_by_the_locations_mode() {
        let with = |id, sub_group, name: &str| ItemView {
            id,
            sub_group,
            name: name.into(),
            ..Default::default()
        };
        let items = vec![with(1, 2, "b"), with(2, 1, "c"), with(3, 3, "a")];
        assert_eq!(ids(&refresh(items.clone(), ItemFilter::All, &[], 0, false)), [2, 1, 3]);
        assert_eq!(ids(&refresh(items.clone(), ItemFilter::All, &[], 1, false)), [3, 1, 2]);
        assert_eq!(ids(&refresh(items, ItemFilter::All, &[], 2, false)), [3, 2, 1]);
    }

    /// A location of two swords (slot mask 1) and a shield (mask 2).
    fn armoury() -> Vec<ItemView> {
        let with = |id, slots| ItemView {
            id,
            slots,
            ..Default::default()
        };
        vec![with(1, 1), with(2, 2), with(3, 1)]
    }

    /// `SetFilter` (0x007FBBB0) sets the filter (+0x5C) and rebuilds from the view's location: the list then holds what the
    /// new filter accepts and nothing the old one let in.
    #[test]
    fn a_new_filter_rebuilds_the_list_with_only_what_it_accepts() {
        let weapons = refresh(armoury(), ItemFilter::from_key(1), &[], 2, false);
        assert_eq!(ids(&weapons), [3, 1]);
        let armour = refresh(armoury(), ItemFilter::from_key(2), &[], 2, false);
        assert_eq!(ids(&armour), [2]);
    }

    /// A null filter, `SetFilterByKey`'s for an unknown key (0x007FBBD0), lists the whole location again (0x007FB67A).
    #[test]
    fn a_null_filter_lists_every_item_again() {
        assert_eq!(ids(&refresh(armoury(), ItemFilter::from_key(2), &[], 2, false)), [2]);
        assert_eq!(
            ids(&refresh(armoury(), ItemFilter::from_key(42), &[], 2, false)),
            [3, 2, 1]
        );
        assert_eq!(ids(&refresh(armoury(), ItemFilter::All, &[], 2, false)), [3, 2, 1]);
    }

    /// Only the filter changes: the rebuilt list keeps the location's sort mode and folds equal items as before.
    #[test]
    fn a_new_filter_keeps_the_sort_and_the_grouping() {
        let with = |id, slots, group, name: &str| ItemView {
            id,
            slots,
            stacking_group: group,
            name: name.into(),
            ..Default::default()
        };
        let items = vec![
            with(1, 1, 5, "b"),
            with(2, 1, 5, "b"),
            with(3, 2, 0, "c"),
            with(4, 1, 0, "a"),
        ];
        let weapons = refresh(items.clone(), ItemFilter::from_key(1), &[], 1, false);
        assert_eq!(ids(&weapons), [4, 2]);
        assert_eq!(weapons.iter().map(|i| i.group_size).collect::<Vec<_>>(), [1, 2]);
        let all = refresh(items, ItemFilter::All, &[], 1, false);
        assert_eq!(ids(&all), [4, 2, 3]);
        assert_eq!(all.iter().map(|i| i.group_size).collect::<Vec<_>>(), [1, 2, 1]);
    }

    /// The view's map as its constructor (0x007FAEB0) fills it: each tab's key to its filter.
    #[test]
    fn a_tabs_key_picks_its_filter() {
        assert_eq!(ItemFilter::from_key(1), ItemFilter::Weapons);
        assert_eq!(ItemFilter::from_key(2), ItemFilter::Armour);
        assert_eq!(ItemFilter::from_key(3), ItemFilter::Accessories);
        assert_eq!(ItemFilter::from_key(4), ItemFilter::Other);
        assert_eq!(ItemFilter::from_key(5), ItemFilter::Crafting);
        assert_eq!(ItemFilter::from_key(6), ItemFilter::Plot);
        assert_eq!(ItemFilter::from_key(7), ItemFilter::BuybackSellback);
    }

    /// Key 0 is ItemFilterAll (0x007FAEB0): every item, whatever it is.
    #[test]
    fn key_zero_accepts_every_item() {
        let filter = ItemFilter::from_key(0);
        let odd = ItemView {
            id: 1,
            slots: 0x1E00,
            plot: true,
            store_flag: 1,
            tag: "gen_im_cft_x".into(),
            ..Default::default()
        };
        assert!(filter.accepts(&odd));
        assert!(filter.accepts(&item(2, 0)));
    }

    /// A key the map does not hold finds the null filter its lookup inserts (0x004DFE40): the list shows every item.
    #[test]
    fn an_unknown_key_lists_every_item() {
        for key in [-1, 8, 100] {
            assert_eq!(ItemFilter::from_key(key), ItemFilter::All);
            assert_eq!(
                ids(&refresh(armoury(), ItemFilter::from_key(key), &[], 2, false)),
                [3, 2, 1]
            );
        }
    }

    /// The filter picked is set and the list rebuilt at once (SetFilter, 0x007FBBE5): the plot tab's list is the plot items,
    /// sorted and grouped as the location's.
    #[test]
    fn a_tabs_key_rebuilds_the_list_with_its_filter() {
        let plot = |id, name: &str, group| ItemView {
            id,
            plot: true,
            name: name.into(),
            stacking_group: group,
            ..Default::default()
        };
        let items = vec![plot(1, "b", 3), plot(2, "b", 3), item(3, 0), plot(4, "a", 0)];
        let out = refresh(items, ItemFilter::from_key(6), &[], 1, false);
        assert_eq!(ids(&out), [4, 2]);
        assert_eq!(out.iter().map(|i| i.group_size).collect::<Vec<_>>(), [1, 2]);
    }

    fn slotted(slots: i32) -> ItemView {
        ItemView {
            id: 1,
            slots,
            ..Default::default()
        }
    }

    /// `ItemFilterWeapons::Accept` (0x0080E010): any of the main hand (bit 0), ammunition (bit 2) or Shale's right arm
    /// (bit 16) in the EquippableSlots mask, whatever else it holds.
    #[test]
    fn the_weapons_filter_accepts_a_main_hand_ammunition_or_right_arm_slot() {
        for mask in [1, 4, 0x10000, 1 | 2, 4 | 0x80, 0x10000 | 0x200] {
            assert!(ItemFilter::Weapons.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// No bit of 0x10005: the off hand alone, armour, accessories or an empty mask are not weapons (0x0080E01F).
    #[test]
    fn the_weapons_filter_refuses_a_mask_without_those_slots() {
        for mask in [0, 2, 0x10, 0x200, 0x8000, 0x20000] {
            assert!(!ItemFilter::Weapons.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// The weapons filter tests the mask alone: plot, trade state and a crafting tag change nothing.
    #[test]
    fn the_weapons_filter_tests_only_the_mask() {
        let odd = |slots| ItemView {
            plot: true,
            store_flag: 2,
            tag: "gen_im_cft_x".into(),
            ..slotted(slots)
        };
        assert!(ItemFilter::Weapons.accepts(&odd(1)));
        assert!(!ItemFilter::Weapons.accepts(&odd(0)));
    }

    /// `ItemFilterArmour::Accept` (0x0080E030): any bit of 0xC80F0 (chest, head, boots, gloves, Shale's chest, the dog's
    /// warpaint and collar) in the EquippableSlots mask, whatever else it holds, even the off hand.
    #[test]
    fn the_armour_filter_accepts_any_armour_slot() {
        for mask in [
            0x10,
            0x20,
            0x40,
            0x80,
            0x8000,
            0x40000,
            0x80000,
            0x10 | 2,
            0x80 | 1,
            0x40000 | 0x200,
        ] {
            assert!(ItemFilter::Armour.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// A mask of the off hand alone (2), a shield, is armour (0x0080E050).
    #[test]
    fn the_armour_filter_accepts_the_off_hand_alone() {
        assert!(ItemFilter::Armour.accepts(&slotted(2)));
    }

    /// The off hand with any other slot outside 0xC80F0 is not the off hand alone: refused.
    #[test]
    fn the_armour_filter_refuses_the_off_hand_with_other_slots() {
        for mask in [2 | 1, 2 | 4, 2 | 0x200, 2 | 0x10000] {
            assert!(!ItemFilter::Armour.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// No bit of 0xC80F0 and not exactly 2: weapons, accessories or an empty mask are not armour (0x0080E055).
    #[test]
    fn the_armour_filter_refuses_other_masks() {
        for mask in [0, 1, 4, 0x200, 0x1000, 0x10000, 0x20000] {
            assert!(!ItemFilter::Armour.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// `ItemFilterAccessories::Accept` (0x0080E070): any bit of 0x1E00 (the rings, the amulet, the belt) in the
    /// EquippableSlots mask, whatever else it holds.
    #[test]
    fn the_accessories_filter_accepts_a_ring_amulet_or_belt_slot() {
        for mask in [0x200, 0x400, 0x800, 0x1000, 0x1E00, 0x200 | 1, 0x1000 | 0x10] {
            assert!(ItemFilter::Accessories.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// No bit of 0x1E00: weapons, armour, the off hand or an empty mask are not accessories.
    #[test]
    fn the_accessories_filter_refuses_a_mask_without_those_slots() {
        for mask in [0, 1, 2, 4, 0x10, 0x100, 0x2000, 0x10000, 0x80000] {
            assert!(!ItemFilter::Accessories.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    fn tagged(tag: &str) -> ItemView {
        ItemView {
            id: 1,
            tag: tag.into(),
            ..Default::default()
        }
    }

    /// `ItemFilter::IsCraftingItem` (0x0080E090): the first `_im_cft` (0xB26568) of the tag starts at its character 3.
    #[test]
    fn a_tag_with_im_cft_at_character_3_is_a_crafting_item() {
        for tag in ["gen_im_cft_x", "abc_im_cft", "xyz_im_cft_im_cft"] {
            assert!(ItemFilter::Crafting.accepts(&tagged(tag)), "{tag}");
        }
    }

    /// `_im_cft` elsewhere than character 3 is not where Find must return 3.
    #[test]
    fn im_cft_at_another_character_is_not_a_crafting_item() {
        for tag in ["_im_cft", "a_im_cft", "ab_im_cft", "abcd_im_cft", "gen_wpn_im_cft"] {
            assert!(!ItemFilter::Crafting.accepts(&tagged(tag)), "{tag}");
        }
    }

    /// No `_im_cft` at all, an empty tag or one too short to hold it at character 3: not crafting.
    #[test]
    fn a_tag_without_im_cft_is_not_a_crafting_item() {
        for tag in ["", "gen", "gen_im_cf", "gen_im_wpn_x", "gen_im_c"] {
            assert!(!ItemFilter::Crafting.accepts(&tagged(tag)), "{tag}");
        }
    }

    /// Find compares characters exactly (0x004C03F0): another case does not match.
    #[test]
    fn the_crafting_match_is_case_sensitive() {
        for tag in ["gen_IM_CFT_x", "gen_Im_cft", "GEN_IM_CFT"] {
            assert!(!ItemFilter::Crafting.accepts(&tagged(tag)), "{tag}");
        }
    }

    /// Find's index counts the tag's UTF-16 units (0x004C0437, 0x004C0455), not its bytes: "é" is one unit before the
    /// mark.
    #[test]
    fn the_im_cft_position_counts_wide_characters() {
        assert!(!ItemFilter::Crafting.accepts(&tagged("a\u{e9}_im_cft")));
        for tag in ["a\u{e9}b_im_cft", "\u{e9}\u{e9}\u{e9}_im_cft_x"] {
            assert!(ItemFilter::Crafting.accepts(&tagged(tag)), "{tag}");
        }
        // A character beyond the BMP is two units: with one more character the mark is at unit 3, with two more at
        // unit 4 though only three characters stand before it.
        assert!(ItemFilter::Crafting.accepts(&tagged(&format!("\u{1F600}a{CRAFTING_TAG_MARK}"))));
        assert!(!ItemFilter::Crafting.accepts(&tagged(&format!("\u{1F600}ab{CRAFTING_TAG_MARK}"))));
    }

    /// Find answers the mark's first occurrence alone: one at unit 3 is a crafting item whatever follows, and one at
    /// unit 0 is not, though another follows it.
    #[test]
    fn only_the_first_im_cft_is_compared_with_3() {
        let m = CRAFTING_TAG_MARK;
        assert!(ItemFilter::Crafting.accepts(&tagged(&format!("abc{m}{m}x{m}"))));
        assert!(!ItemFilter::Crafting.accepts(&tagged(&format!("{m}{m}"))));
        assert!(!ItemFilter::Crafting.accepts(&tagged(&format!("{m}abc{m}"))));
    }

    /// `ItemFilterOther::Accept` (0x0080E0C0) refuses a crafting item even with no slot of 0xD9EF7, and takes the
    /// same item untagged.
    #[test]
    fn the_other_tab_refuses_crafting_items_the_crafting_tab_lists() {
        let crafting = ItemView {
            slots: 0,
            ..tagged("gen_im_cft_x")
        };
        assert!(ItemFilter::Crafting.accepts(&crafting));
        assert!(!ItemFilter::Other.accepts(&crafting));
        let plain = tagged("gen_im_misc");
        assert!(!ItemFilter::Crafting.accepts(&plain));
        assert!(ItemFilter::Other.accepts(&plain));
    }

    /// `ItemFilterOther::Accept` (0x0080E0C0): any bit of 0xD9EF7 refuses the item, crafting tag or not.
    #[test]
    fn the_other_tab_refuses_a_mask_with_an_equipment_slot() {
        for mask in [
            1,
            2,
            4,
            0x10,
            0x80,
            0x200,
            0x1000,
            0x8000,
            0x10000,
            0x40000,
            0x80000,
            0x8 | 0x10,
        ] {
            assert!(!ItemFilter::Other.accepts(&slotted(mask)), "{mask:#x}");
            let crafting = ItemView {
                slots: mask,
                ..tagged("gen_im_cft_x")
            };
            assert!(!ItemFilter::Other.accepts(&crafting), "{mask:#x}");
        }
    }

    /// No bit of 0xD9EF7 and no crafting tag: an empty mask or bits outside it alone are other items.
    #[test]
    fn the_other_tab_accepts_an_untagged_item_without_those_slots() {
        for mask in [
            0,
            0x8,
            0x100,
            0x2000,
            0x4000,
            0x20000,
            0x8 | 0x100 | 0x2000 | 0x4000 | 0x20000,
        ] {
            assert!(ItemFilter::Other.accepts(&slotted(mask)), "{mask:#x}");
        }
    }

    /// The other tab reads the mask and the tag alone: plot and trade state change nothing.
    #[test]
    fn the_other_tab_tests_only_the_mask_and_tag() {
        let odd = |slots| ItemView {
            plot: true,
            store_flag: 2,
            ..slotted(slots)
        };
        assert!(ItemFilter::Other.accepts(&odd(0)));
        assert!(!ItemFilter::Other.accepts(&odd(1)));
    }

    /// `ItemFilterPlot::Accept` (0x0080E100): the item's plot flag (item +0x2C4) set.
    #[test]
    fn the_plot_tab_accepts_a_plot_item() {
        let plot = ItemView {
            plot: true,
            ..slotted(0)
        };
        assert!(ItemFilter::Plot.accepts(&plot));
    }

    /// No plot flag: refused.
    #[test]
    fn the_plot_tab_refuses_an_item_without_the_plot_flag() {
        assert!(!ItemFilter::Plot.accepts(&slotted(0)));
    }

    /// The plot tab reads the flag alone: slots, a crafting tag and the trade state change nothing.
    #[test]
    fn the_plot_tab_tests_only_the_plot_flag() {
        let odd = |plot| ItemView {
            plot,
            slots: 0x1E00 | 1 | 0x10,
            store_flag: 2,
            ..tagged("gen_im_cft_x")
        };
        assert!(ItemFilter::Plot.accepts(&odd(true)));
        assert!(!ItemFilter::Plot.accepts(&odd(false)));
    }

    fn traded(store_flag: i32) -> ItemView {
        ItemView {
            id: 1,
            store_flag,
            ..Default::default()
        }
    }

    /// `ItemFilterBuybackSellback::Accept` (0x0080E120): any trade state (item +0x5C0) but 0, its whole 32 bits, the
    /// negative ones too.
    #[test]
    fn the_buy_back_tab_accepts_any_non_zero_trade_state() {
        for flag in [1, 2, 3, 0x100, 0x10000, i32::MAX, -1, i32::MIN] {
            assert!(ItemFilter::BuybackSellback.accepts(&traded(flag)), "{flag}");
        }
    }

    /// Trade state 0: refused.
    #[test]
    fn the_buy_back_tab_refuses_a_zero_trade_state() {
        assert!(!ItemFilter::BuybackSellback.accepts(&traded(0)));
    }

    /// The buy-back tab reads the trade state alone: slots, a crafting tag and the plot flag change nothing.
    #[test]
    fn the_buy_back_tab_tests_only_the_trade_state() {
        let odd = |store_flag| ItemView {
            store_flag,
            slots: 0xD9EF7 | 0x1E00,
            plot: true,
            ..tagged("gen_im_cft_x")
        };
        assert!(ItemFilter::BuybackSellback.accepts(&odd(2)));
        assert!(!ItemFilter::BuybackSellback.accepts(&odd(0)));
    }

    fn plot(id: u32, group: i32) -> ItemView {
        ItemView {
            plot: true,
            ..item(id, group)
        }
    }

    /// `GUIInventory::OnShow` (0x007314F3-0x00731544): the plot filter's count equals the null filter's when every item of
    /// the container is a plot item, and ContainerHasPlotItems is 1.
    #[test]
    fn gui_inventory_on_show_0x00731280_every_plot_item_sets_the_byte() {
        assert!(gui_inventory_on_show(None, 1, &[plot(1, 0), plot(2, 0)], &[], false));
    }

    /// One item that is no plot item makes the counts differ, and the byte stays the 0 written first (0x00731423).
    #[test]
    fn gui_inventory_on_show_0x00731280_an_item_not_plot_leaves_the_byte_0() {
        assert!(!gui_inventory_on_show(None, 1, &[plot(1, 0), item(2, 0)], &[], false));
        assert!(!gui_inventory_on_show(None, 1, &[item(1, 0)], &[], false));
    }

    /// An empty container: both counts are 0, equal (`CMP EBX, EAX` at 0x00731531), so the byte is 1.
    #[test]
    fn gui_inventory_on_show_0x00731280_an_empty_container_sets_the_byte() {
        assert!(gui_inventory_on_show(None, 1, &[], &[], false));
    }

    /// The byte is worked out only while the view is not made yet (0x00731445), and the close empties the view: a panel
    /// up over the same container keeps the byte its show set, whatever its items are now; a panel over another
    /// container, like no panel, has it worked out from the items.
    #[test]
    fn gui_inventory_on_show_0x00731280_a_panel_up_keeps_its_shows_byte() {
        let up = |has_plot_items| ContainerView {
            id: 4,
            has_plot_items,
            ..Default::default()
        };
        assert!(gui_inventory_on_show(Some(&up(true)), 4, &[item(1, 0)], &[], false));
        assert!(!gui_inventory_on_show(Some(&up(false)), 4, &[plot(1, 0)], &[], false));
        assert!(!gui_inventory_on_show(Some(&up(true)), 5, &[item(1, 0)], &[], false));
        assert!(gui_inventory_on_show(Some(&up(false)), 5, &[plot(1, 0)], &[], false));
    }

    /// The counts are the view's entries (`GetEntryCount` 0x007F89C0): plot items folded into one entry still count as all
    /// plot, whether grouping folds them or not.
    #[test]
    fn gui_inventory_on_show_0x00731280_counts_entries_after_grouping() {
        let stack = [plot(1, 7), plot(2, 7), plot(3, 7)];
        assert!(gui_inventory_on_show(None, 1, &stack, &[], false));
        assert!(gui_inventory_on_show(None, 1, &stack, &[], true));
    }

    /// The views leave a known recipe out under every filter (0x007FB570), so a known recipe beside plot items does not
    /// count against them: the byte is 1. A recipe the party does not know is listed and makes it 0.
    #[test]
    fn gui_inventory_on_show_0x00731280_a_known_recipe_is_not_counted() {
        let recipe = ItemView {
            base_item: BASE_ITEM_RECIPE,
            recipe: 5,
            ..item(2, 0)
        };
        let items = [plot(1, 0), recipe];
        assert!(gui_inventory_on_show(None, 1, &items, &[5], false));
        assert!(!gui_inventory_on_show(None, 1, &items, &[6], false));
    }
}
