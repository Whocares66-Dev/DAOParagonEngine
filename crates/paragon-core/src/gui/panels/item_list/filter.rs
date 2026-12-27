use crate::game::{crafting::BASE_ITEM_RECIPE, items::can_use::NO_ITEM_ABILITY};
use crate::gui::views::ItemView;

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
    /// The console's Quick Items tab.
    QuickItems,
    /// The console's Junk tab.
    Junk,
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
            // `ITEM_CATEGORY_QUICK_ITEMS` and `ITEM_CATEGORY_JUNK` (inventory.gfx and store.gfx of the console).
            8 => Self::QuickItems,
            9 => Self::Junk,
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
            // inferred: the console exe is not read. What the tab is for, as its movies' text has it, is what goes on
            // the wheel: an item with an ability to use, and nothing worn or learnt.
            Self::QuickItems => {
                item.slots == 0 && item.base_item != BASE_ITEM_RECIPE && item.ability != NO_ITEM_ABILITY
            }
            Self::Junk => item.junk,
        }
    }

    /// Whether the console's tab of this filter lists the item. Its two tabs more than the PC's have their items to
    /// themselves: what is with the junk is on no other tab, and the Quick Items are not among the others (inferred:
    /// the console exe is not read).
    pub fn accepts_on_console(self, item: &ItemView) -> bool {
        self.accepts(item)
            && match self {
                Self::All | Self::Junk | Self::BuybackSellback => true,
                Self::Other => !item.junk && !Self::QuickItems.accepts(item),
                _ => !item.junk,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_consoles_quick_items_and_junk_are_on_no_other_tab() {
        let poultice = ItemView {
            ability: 201_000,
            ..ItemView::default()
        };
        let sword = ItemView {
            slots: 1,
            ability: NO_ITEM_ABILITY,
            ..ItemView::default()
        };
        let tabs = |item: &ItemView, console: bool| -> Vec<i32> {
            (1..=9)
                .filter(|&n| {
                    let filter = ItemFilter::from_key(n);
                    if console {
                        filter.accepts_on_console(item)
                    } else {
                        filter.accepts(item)
                    }
                })
                .collect()
        };
        let junk = |item: &ItemView| ItemView {
            junk: true,
            ..item.clone()
        };
        assert_eq!(tabs(&poultice, true), [8]);
        assert_eq!(tabs(&sword, true), [1]);
        assert_eq!(tabs(&junk(&poultice), true), [9]);
        assert_eq!(tabs(&junk(&sword), true), [9]);
        assert!(tabs(&poultice, false).len() > 1, "the PC's Other has it too");
    }
}
