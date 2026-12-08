//! The inventory and store screens' item lists, as `FilteredGroupedItemView::Refresh` (0x007FB570) makes them: the
//! filter the tab chose, the recipes the party already knows left out, equal items folded into one entry with a count,
//! and the location's sort (item_order.rs). Read in DAOLib dev/GUI.md (gui-34/35) and checked in the exe's
//! decompilation.

use super::item_order::sorted;
use crate::game::crafting::BASE_ITEM_RECIPE;
use crate::gui::views::{ContainerView, ItemView};
use crate::world::World;

/// The item lists' filters, keyed as the view's map is (the constructor 0x007FAEB0): the `SetItemListFilter` value of a
/// tab. `SetFilterByKey` (0x007FBBD0) takes `filters[key]`, which inserts a null filter for an unknown key:
/// [`Self::All`] is the null filter, key 0 and any other, that accepts everything.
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

    /// Each filter's `Accept` (0x0080E010 weapons, 0x0080E030 armour, 0x0080E070 accessories, 0x0080E0C0 other,
    /// 0x0080E110 crafting, 0x0080E100 plot, 0x0080E120 buy-back and sell-back), on bitm_base's EquippableSlots mask (1
    /// << slot) and the item's tag, not its StorePanel.
    pub fn accepts(self, item: &ItemView) -> bool {
        let mask = item.slots;
        match self {
            Self::All => true,
            // The main hand, ammunition, Shale's right arm.
            Self::Weapons => mask & 0x10005 != 0,
            // Chest, head, boots, gloves, Shale's chest, the dog's warpaint and collar; or the off hand alone
            // (shields).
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

fn item_included(item: &ItemView, filter: ItemFilter, known_recipes: &[i32]) -> bool {
    filter.accepts(item) && !(item.base_item == BASE_ITEM_RECIPE && known_recipes.contains(&item.recipe))
}

/// One entry of an inventory or store item view (`GroupSize`, `AbilityInstance`, `Item.*`).
pub(super) fn item_entry(item: &ItemView, instance: Option<&crate::gui::views::Slot>, tail: &[&str]) -> Option<String> {
    match tail {
        ["AbilityInstance"] => Some(instance.map_or(0, |s| s.ability).to_string()),
        ["AbilityInstance", field @ ..] => crate::gui::tree::Tree::slot(instance?, field),
        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
        ["Item", field @ ..] => item.field(field),
        _ => None,
    }
}

/// The entry an item makes is `Entry::Entry(item, count)` (0x007F8800), from the build at 0x007FB8E2; a tab's choice is
/// `SetFilterByKey` (0x007FBBD0) over `SetFilter` (0x007FBBB0), which rebuilds the list. The entries are read back by
/// `GetEntry` (0x007F85C0) and `GetEntryCount` (0x007F89C0), as the data tree's paths `GUIStore.StoreView.<n>.Item` and
/// the movie's list length.
///
/// What `Refresh` makes of a location's items (`items`, in the location's order) for the list's filter and the
/// location's sort mode. `known_recipes` are the party's learnt recipes (its inventory +0x20C list +0x38),
/// `grouping_off` the client option `DisableItemGrouping`. Each item returned stands for its entry: its `group_size` is
/// the entry's `GroupSize`, it shows as newly acquired if any item of its group is (which
/// [`NewlyAcquiredShown::write_back`] writes back to the world), and its `instance_key` is the ability and tag of its
/// group's item walked last.
///
/// The steps, as read: collect the items the filter accepts, leaving out a recipe (base item 108) whose `RecipeID` the
/// party knows; walk them from the last to the first, folding an item into the newest entry when its `StackingGroupID`
/// is not 0 and equals the previous entry's and grouping is not off; then sort.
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
        .filter(|i| item_included(i, filter, known_recipes))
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
/// container mode (`ShowContainer`, +0x22C) sets it. It is first 0 (0x00731423); then, the container's view (+0x21C)
/// made over its items, the view filtered by key 6 ([`ItemFilter::Plot`], 0x007314F3) and by key 0
/// ([`ItemFilter::All`], 0x00731511), and the byte set to 1 (0x00731544) where the two entry counts (`GetEntryCount`
/// 0x007F89C0) are equal: every entry a plot item, an empty container too. The view is made once a show (its attribute
/// null, 0x00731445; the close 0x007315E0 empties it), so the byte is the show's and holds while the panel is up,
/// whatever is taken from it after: `shown` is the panel as it stands (none before its show), `container` the one it is
/// to show, and a panel already up over that container keeps its byte. `items` are the container's, as [`refresh`]
/// takes them.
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
    // Sorting changes no count. Walk borrowed items with Refresh's filtering and run grouping instead.
    let count = |filter: ItemFilter| {
        let mut last = None;
        items
            .iter()
            .rev()
            .filter(|i| item_included(i, filter, known_recipes))
            .filter(|i| {
                let group = i.stacking_group;
                let new_entry = grouping_off || group == 0 || last != Some(group);
                last = Some(group);
                new_entry
            })
            .count()
    };
    count(ItemFilter::Plot) == count(ItemFilter::All)
}

/// The entries a refresh of the interface's lists showed newly acquired whose world items are not, kept from the
/// refresh, which only reads the world, to [`write_back`](Self::write_back), which makes `Refresh`'s write (0x007FB8CF)
/// right after it in the same frame.
#[derive(bevy_ecs::resource::Resource, Debug, Default)]
pub struct NewlyAcquiredShown(pub Vec<ItemView>);

impl NewlyAcquiredShown {
    /// What `Refresh` (0x007FB570) writes back to the items: an item folded into an entry that is newly acquired (item
    /// +0x620, 0x007FB842) makes the entry's own item newly acquired (`GetItemById` of the entry's `Item`, its +0x620
    /// set to 1, 0x007FB8CF), so the flag is the world item's, which the save keeps and `ClearNewlyAcquiredFlag`
    /// clears. The entries kept are [`refresh`]'s, whose `newly_acquired` is already that, and are let go; one whose
    /// item is gone is skipped (0x007FB8BC).
    pub fn write_back(&mut self, world: &mut World) {
        for e in std::mem::take(&mut self.0).iter().filter(|e| e.newly_acquired) {
            if let Some(i) = world.item_mut(e.id)
                && !i.newly_acquired
            {
                i.newly_acquired = true;
            }
        }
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

    fn sizes(v: &[ItemView]) -> Vec<i32> {
        v.iter().map(|i| i.group_size).collect()
    }

    /// The ids of `items` listed under `filter` and the location's sort `sort`, grouping on.
    fn listed(items: &[ItemView], filter: ItemFilter, sort: i32) -> Vec<u32> {
        ids(&refresh(items.to_vec(), filter, &[], sort, false))
    }

    fn slotted(slots: i32) -> ItemView {
        ItemView {
            id: 1,
            slots,
            ..Default::default()
        }
    }

    fn tagged(tag: &str) -> ItemView {
        ItemView {
            id: 1,
            tag: tag.into(),
            ..Default::default()
        }
    }

    fn traded(store_flag: i32) -> ItemView {
        ItemView {
            id: 1,
            store_flag,
            ..Default::default()
        }
    }

    fn plot(id: u32, group: i32) -> ItemView {
        ItemView {
            plot: true,
            ..item(id, group)
        }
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

    /// `Refresh` 0x007FB570 walks from the location's last item to its first (0x007FB7A4): a mode other than 0 or 1
    /// leaves that order; after the walk the list is sorted by the location's mode (0x007FBA65): 0 by type (0x007FBAF3,
    /// InvSubgroup first), 1 by name (0x007FBAB0), anything else not sorted.
    #[test]
    fn refresh_0x007fb570_sorts_by_the_locations_mode_and_otherwise_reverses_it() {
        let items = vec![item(1, 0), item(2, 0), item(3, 0)];
        assert_eq!(listed(&items, ItemFilter::All, 2), [3, 2, 1]);
        assert_eq!(listed(&items, ItemFilter::All, 7), [3, 2, 1]);

        let with = |id, sub_group, name: &str| ItemView {
            id,
            sub_group,
            name: name.into(),
            ..Default::default()
        };
        let items = vec![with(1, 2, "b"), with(2, 1, "c"), with(3, 3, "a")];
        assert_eq!(listed(&items, ItemFilter::All, 0), [2, 1, 3]);
        assert_eq!(listed(&items, ItemFilter::All, 1), [3, 1, 2]);
        assert_eq!(listed(&items, ItemFilter::All, 2), [3, 2, 1]);
    }

    /// An item folds into the newest entry when its group is not 0, equals the group that entry was made by, and
    /// grouping is not off (0x007FB7CC..0x007FB7E1; the group compared is the newest entry's, 0x007FB944, so only a run
    /// folds); the entry's GroupSize counts it (0x007FB83D) and its Item stays the item that made it (the location's
    /// last of the run); the entry shows as new when any of its items is, and grouping off and group 0 never fold.
    #[test]
    fn refresh_0x007fb570_folds_a_run_of_a_group_into_the_newest_entry() {
        let items = vec![item(1, 4), item(2, 4), item(3, 4), item(4, 0), item(5, 0)];
        let out = refresh(items.clone(), ItemFilter::All, &[], 2, false);
        assert_eq!(ids(&out), [5, 4, 3]);
        assert_eq!(sizes(&out), [1, 1, 3]);
        let off = refresh(items, ItemFilter::All, &[], 2, true);
        assert_eq!(ids(&off), [5, 4, 3, 2, 1]);
        assert!(off.iter().all(|i| i.group_size == 1));

        let out = refresh(vec![item(1, 4), item(2, 9), item(3, 4)], ItemFilter::All, &[], 2, false);
        assert_eq!(ids(&out), [3, 2, 1]);
        assert!(out.iter().all(|i| i.group_size == 1));

        let mut older = item(1, 7);
        older.newly_acquired = true;
        let list = vec![older, item(3, 7), item(2, 0)];
        let out = refresh(list.clone(), ItemFilter::All, &[], 2, false);
        assert_eq!(ids(&out), [2, 3]);
        assert_eq!(sizes(&out), [1, 2]);
        assert!(out[1].newly_acquired);
        let out = refresh(list, ItemFilter::All, &[], 2, true);
        assert_eq!(ids(&out), [2, 3, 1]);
    }

    /// Base item 108 (+0x4EC, 0x007FB6A2) with a RecipeID (+0x670) the party knows is left out; a recipe it does not
    /// know, or another base item with that RecipeID, is listed.
    #[test]
    fn refresh_0x007fb570_leaves_out_only_a_known_recipe() {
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

    /// The entry's AbilityInstance is set after every item from that item's ability (+0x660) and tag (+0xB8)
    /// (0x007FB9CB): a group's is that of its item walked last, the location's first of the run.
    #[test]
    fn refresh_0x007fb570_looks_an_entrys_instance_up_by_its_groups_last_walked_item() {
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

    /// `SetFilterByKey` 0x007FBBD0 over `SetFilter` 0x007FBBB0 sets the filter (+0x5C, 0x007FBBE5) and rebuilds from
    /// the view's location: the list then holds what the new filter accepts and nothing the old one let in, the
    /// location's sort mode and grouping kept. A view with no filter (+0x5C null, 0x007FB67A) lists every item: key 0
    /// is ItemFilterAll (0x007FAEB0), and a key the map does not hold finds the null filter its lookup inserts
    /// (0x004DFE40).
    #[test]
    fn a_tabs_key_picks_its_filter_and_rebuilds_the_list() {
        for (key, filter) in [
            (0, ItemFilter::All),
            (1, ItemFilter::Weapons),
            (2, ItemFilter::Armour),
            (3, ItemFilter::Accessories),
            (4, ItemFilter::Other),
            (5, ItemFilter::Crafting),
            (6, ItemFilter::Plot),
            (7, ItemFilter::BuybackSellback),
            (-1, ItemFilter::All),
            (8, ItemFilter::All),
            (100, ItemFilter::All),
        ] {
            assert_eq!(ItemFilter::from_key(key), filter, "{key}");
        }
        let odd = ItemView {
            id: 1,
            slots: 0x1E00,
            plot: true,
            store_flag: 1,
            tag: "gen_im_cft_x".into(),
            ..Default::default()
        };
        assert!(ItemFilter::from_key(0).accepts(&odd));
        assert!(ItemFilter::from_key(0).accepts(&item(2, 0)));

        assert_eq!(listed(&armoury(), ItemFilter::from_key(1), 2), [3, 1]);
        assert_eq!(listed(&armoury(), ItemFilter::from_key(2), 2), [2]);
        for key in [0, 42] {
            assert_eq!(listed(&armoury(), ItemFilter::from_key(key), 2), [3, 2, 1], "{key}");
        }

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
        assert_eq!((ids(&weapons), sizes(&weapons)), (vec![4, 2], vec![1, 2]));
        let all = refresh(items, ItemFilter::All, &[], 1, false);
        assert_eq!((ids(&all), sizes(&all)), (vec![4, 2, 3], vec![1, 2, 1]));

        let plots = vec![
            ItemView {
                name: "b".into(),
                ..plot(1, 3)
            },
            ItemView {
                name: "b".into(),
                ..plot(2, 3)
            },
            item(3, 0),
            ItemView {
                name: "a".into(),
                ..plot(4, 0)
            },
        ];
        let out = refresh(plots, ItemFilter::from_key(6), &[], 1, false);
        assert_eq!((ids(&out), sizes(&out)), (vec![4, 2], vec![1, 2]));
    }

    #[test]
    fn container_plot_count_matches_refresh_across_filtered_group_runs() {
        // Filtering can join separated runs, and mixed plot flags within a run can make
        // the counts equal even when some underlying items are not plot items.
        let choices = [
            item(1, 0),
            item(2, 4),
            plot(3, 4),
            plot(4, 9),
            ItemView {
                base_item: BASE_ITEM_RECIPE,
                recipe: 5,
                ..plot(5, 4)
            },
        ];
        for n in 0..625 {
            let mut code = n;
            let items: Vec<_> = (0..4)
                .map(|_| {
                    let item = choices[code % choices.len()].clone();
                    code /= choices.len();
                    item
                })
                .collect();
            for grouping_off in [false, true] {
                for known in [&[][..], &[5][..]] {
                    let count = |filter| refresh(items.clone(), filter, known, 0, grouping_off).len();
                    assert_eq!(
                        gui_inventory_on_show(None, 1, &items, known, grouping_off),
                        count(ItemFilter::Plot) == count(ItemFilter::All),
                        "case {n}, grouping_off {grouping_off}, known {known:?}"
                    );
                }
            }
        }
    }

    /// A folded item that is newly acquired (+0x620, 0x007FB848) makes the entry's own item newly acquired in the world
    /// (0x007FB8CF); an entry no new item folded into is left as it is, and an entry whose item is gone is skipped. The
    /// entries a refresh kept are written to their items once and let go.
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
            w.insert_part(id, data);
            id
        };
        let (older, newest, alone) = (add(&mut world, true), add(&mut world, false), add(&mut world, false));
        let view = |w: &World, id: u32, group| ItemView {
            id,
            stacking_group: group,
            newly_acquired: w.item(id).unwrap().newly_acquired,
            ..Default::default()
        };
        let items = vec![view(&world, older, 3), view(&world, newest, 3), view(&world, alone, 0)];
        let mut out = refresh(items, ItemFilter::All, &[], 2, false);
        out.push(ItemView {
            id: 999,
            newly_acquired: true,
            ..Default::default()
        });
        let mut shown = NewlyAcquiredShown(out);
        shown.write_back(&mut world);
        let new = |id: u32| world.item(id).unwrap().newly_acquired;
        assert!(new(newest));
        assert!(new(older));
        assert!(!new(alone));
        assert!(shown.0.is_empty());
    }

    /// `ItemFilterWeapons::Accept` (0x0080E010): any of the main hand (bit 0), ammunition (bit 2) or Shale's right arm
    /// (bit 16) in the EquippableSlots mask, whatever else it holds; no bit of 0x10005 (the off hand alone, armour,
    /// accessories or an empty mask) is not a weapon (0x0080E01F).
    ///
    /// `ItemFilterArmour::Accept` (0x0080E030): any bit of 0xC80F0 (chest, head, boots, gloves, Shale's chest, the
    /// dog's warpaint and collar), whatever else the mask holds, even the off hand; a mask of the off hand alone (2), a
    /// shield, is armour (0x0080E050), the off hand with any other slot outside 0xC80F0 is not; no bit of 0xC80F0 and
    /// not exactly 2 is not armour (0x0080E055).
    ///
    /// `ItemFilterAccessories::Accept` (0x0080E070): any bit of 0x1E00 (the rings, the amulet, the belt), whatever else
    /// it holds; no bit of it (weapons, armour, the off hand or an empty mask) is not an accessory.
    #[test]
    fn the_slot_filters_accept_by_the_equippable_slots_mask() {
        for (filter, accepted, refused) in [
            (
                ItemFilter::Weapons,
                vec![1, 4, 0x10000, 1 | 2, 4 | 0x80, 0x10000 | 0x200],
                vec![0, 2, 0x10, 0x200, 0x8000, 0x20000],
            ),
            (
                ItemFilter::Armour,
                vec![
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
                    2,
                ],
                vec![
                    2 | 1,
                    2 | 4,
                    2 | 0x200,
                    2 | 0x10000,
                    0,
                    1,
                    4,
                    0x200,
                    0x1000,
                    0x10000,
                    0x20000,
                ],
            ),
            (
                ItemFilter::Accessories,
                vec![0x200, 0x400, 0x800, 0x1000, 0x1E00, 0x200 | 1, 0x1000 | 0x10],
                vec![0, 1, 2, 4, 0x10, 0x100, 0x2000, 0x10000, 0x80000],
            ),
        ] {
            for mask in accepted {
                assert!(filter.accepts(&slotted(mask)), "{filter:?} {mask:#x}");
            }
            for mask in refused {
                assert!(!filter.accepts(&slotted(mask)), "{filter:?} {mask:#x}");
            }
        }
    }

    /// `ItemFilter::IsCraftingItem` (0x0080E090): the first `_im_cft` (0xB26568) of the tag starts at its character 3,
    /// found by `Find` comparing characters exactly (0x004C03F0, so another case does not match) and answering an index
    /// in the tag's UTF-16 units (0x004C0437, 0x004C0455), not its bytes: "é" is one unit before the mark, a character
    /// beyond the BMP two. Only the first occurrence is compared with 3. No `_im_cft`, an empty tag or one too short to
    /// hold it at character 3 is not crafting.
    #[test]
    fn a_tag_with_im_cft_at_character_3_is_a_crafting_item() {
        let m = CRAFTING_TAG_MARK;
        for (tag, crafting) in [
            ("gen_im_cft_x", true),
            ("abc_im_cft", true),
            ("xyz_im_cft_im_cft", true),
            ("_im_cft", false),
            ("a_im_cft", false),
            ("ab_im_cft", false),
            ("abcd_im_cft", false),
            ("gen_wpn_im_cft", false),
            ("", false),
            ("gen", false),
            ("gen_im_cf", false),
            ("gen_im_wpn_x", false),
            ("gen_im_c", false),
            ("gen_IM_CFT_x", false),
            ("gen_Im_cft", false),
            ("GEN_IM_CFT", false),
            ("a\u{e9}_im_cft", false),
            ("a\u{e9}b_im_cft", true),
            ("\u{e9}\u{e9}\u{e9}_im_cft_x", true),
            (format!("\u{1F600}a{m}").as_str(), true),
            (format!("\u{1F600}ab{m}").as_str(), false),
            (format!("abc{m}{m}x{m}").as_str(), true),
            (format!("{m}{m}").as_str(), false),
            (format!("{m}abc{m}").as_str(), false),
        ] {
            assert_eq!(ItemFilter::Crafting.accepts(&tagged(tag)), crafting, "{tag}");
        }
    }

    /// `ItemFilterOther::Accept` (0x0080E0C0) refuses a crafting item even with no slot of 0xD9EF7, and takes the same
    /// item untagged; any bit of 0xD9EF7 refuses the item, crafting tag or not; no bit of it and no crafting tag (an
    /// empty mask or bits outside it alone) is an other item.
    #[test]
    fn the_other_tab_refuses_crafting_items_and_equipment_slots() {
        let crafting = ItemView {
            slots: 0,
            ..tagged("gen_im_cft_x")
        };
        assert!(ItemFilter::Crafting.accepts(&crafting));
        assert!(!ItemFilter::Other.accepts(&crafting));
        let plain = tagged("gen_im_misc");
        assert!(!ItemFilter::Crafting.accepts(&plain));
        assert!(ItemFilter::Other.accepts(&plain));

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

    /// `ItemFilterPlot::Accept` (0x0080E100) reads the item's plot flag (item +0x2C4) alone;
    /// `ItemFilterBuybackSellback::Accept` (0x0080E120) any trade state (item +0x5C0) but 0, its whole 32 bits, the
    /// negative ones too, alone; the weapons filter the mask alone and the other tab the mask and tag alone: the fields
    /// of the other filters change nothing.
    #[test]
    fn each_tab_reads_only_its_own_fields() {
        let odd = |slots, plot, store_flag| ItemView {
            plot,
            slots,
            store_flag,
            ..tagged("gen_im_cft_x")
        };
        assert!(ItemFilter::Plot.accepts(&odd(0x1E00 | 1 | 0x10, true, 2)));
        assert!(!ItemFilter::Plot.accepts(&odd(0x1E00 | 1 | 0x10, false, 2)));
        assert!(!ItemFilter::Plot.accepts(&slotted(0)));
        assert!(ItemFilter::BuybackSellback.accepts(&odd(0xD9EF7 | 0x1E00, true, 2)));
        assert!(!ItemFilter::BuybackSellback.accepts(&odd(0xD9EF7 | 0x1E00, true, 0)));
        for flag in [1, 2, 3, 0x100, 0x10000, i32::MAX, -1, i32::MIN] {
            assert!(ItemFilter::BuybackSellback.accepts(&traded(flag)), "{flag}");
        }
        assert!(!ItemFilter::BuybackSellback.accepts(&traded(0)));
        assert!(ItemFilter::Weapons.accepts(&odd(1, true, 2)));
        assert!(!ItemFilter::Weapons.accepts(&odd(0, true, 2)));
        let untagged = |slots| ItemView {
            plot: true,
            store_flag: 2,
            ..slotted(slots)
        };
        assert!(ItemFilter::Other.accepts(&untagged(0)));
        assert!(!ItemFilter::Other.accepts(&untagged(1)));
    }

    /// `GUIInventory::OnShow` (0x007314F3-0x00731544): the plot filter's count equals the null filter's when every item
    /// of the container is a plot item, and ContainerHasPlotItems is 1, an empty container too (both counts 0, `CMP
    /// EBX, EAX` at 0x00731531); one item that is no plot item makes the counts differ, and the byte stays the 0
    /// written first (0x00731423). The counts are the view's entries (`GetEntryCount` 0x007F89C0): plot items folded
    /// into one entry still count as all plot, whether grouping folds them or not. The views leave a known recipe out
    /// under every filter (0x007FB570), so a known recipe beside plot items does not count against them; a recipe the
    /// party does not know is listed and makes it 0.
    #[test]
    fn gui_inventory_on_show_0x00731280_sets_the_byte_where_every_entry_is_a_plot_item() {
        assert!(gui_inventory_on_show(None, 1, &[plot(1, 0), plot(2, 0)], &[], false));
        assert!(!gui_inventory_on_show(None, 1, &[plot(1, 0), item(2, 0)], &[], false));
        assert!(!gui_inventory_on_show(None, 1, &[item(1, 0)], &[], false));
        assert!(gui_inventory_on_show(None, 1, &[], &[], false));

        let stack = [plot(1, 7), plot(2, 7), plot(3, 7)];
        assert!(gui_inventory_on_show(None, 1, &stack, &[], false));
        assert!(gui_inventory_on_show(None, 1, &stack, &[], true));

        let recipe = ItemView {
            base_item: BASE_ITEM_RECIPE,
            recipe: 5,
            ..item(2, 0)
        };
        let items = [plot(1, 0), recipe];
        assert!(gui_inventory_on_show(None, 1, &items, &[5], false));
        assert!(!gui_inventory_on_show(None, 1, &items, &[6], false));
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
}
