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
