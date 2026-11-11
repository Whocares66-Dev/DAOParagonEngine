//! The inventory and store screens' item lists, as `FilteredGroupedItemView::Refresh` (0x007FB570) makes them: the filter
//! the tab chose, the recipes the party already knows left out, equal items folded into one entry with a count, and the
//! location's sort (item_order.rs). Read in DAOLib dev/GUI.md (gui-34/35) and checked in the exe's decompilation.

use super::item_order::sorted;
use crate::crafting::BASE_ITEM_RECIPE;
use crate::views::ItemView;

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

/// `ItemFilter::IsCraftingItem` (0x0080E090): the tag has `_im_cft` first at its character 3 (string 0xB26568).
fn is_crafting_item(item: &ItemView) -> bool {
    item.tag.get(3..).is_some_and(|t| t.starts_with("_im_cft"))
}

/// The entry an item makes is `Entry::Entry(item, count)` (0x007F8800), from the build at 0x007FB8E2; a tab's choice is
/// `SetFilterByKey` (0x007FBBD0) over `SetFilter` (0x007FBBB0), which rebuilds the list. The entries are read back by
/// `GetEntry` (0x007F85C0) and `GetEntryCount` (0x007F89C0), as the data tree's paths `GUIStore.StoreView.<n>.Item` and
/// the movie's list length.
///
/// What `Refresh` makes of a location's items (`items`, in the location's order) for the list's filter and the
/// location's sort mode. `known_recipes` are the party's learnt recipes (its inventory +0x20C list +0x38), `grouping_off`
/// the client option `DisableItemGrouping`. Each item returned stands for its entry: its `group_size` is the entry's
/// `GroupSize`, and it shows as newly acquired if any item of its group is.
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
        match entries.last_mut() {
            Some(newest) if group != 0 && group == last && !grouping_off => {
                newest.group_size += 1;
                newest.newly_acquired |= item.newly_acquired;
            }
            _ => {
                last = group;
                entries.push(ItemView { group_size: 1, ..item });
            }
        }
    }
    sorted(entries, sort)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn the_buy_back_tab_lists_anything_with_a_trade_state() {
        // ItemFilterBuybackSellback::Accept 0x0080E120: item +0x5C0 non-zero, whichever list it is.
        let traded = ItemView {
            id: 1,
            store_flag: 2,
            ..Default::default()
        };
        assert!(ItemFilter::BuybackSellback.accepts(&traded));
        assert!(!ItemFilter::BuybackSellback.accepts(&item(2, 0)));
    }
}
