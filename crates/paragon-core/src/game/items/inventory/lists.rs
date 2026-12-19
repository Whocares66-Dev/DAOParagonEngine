//! Inventory list routing and stack placement.

use crate::game::crafting::BASE_ITEM_RECIPE;
use crate::game::items::ItemData;
use crate::game::items::loot::COPPER;
use crate::game::items::stacking::{self, ItemRecords};
use crate::world::World;
use crate::world::game::Data;

/// A list location's MaxItems (+0x28) that sets no limit: the one value `ListItemLocation::CanAdd` exempts (`CMP EAX,
/// -0x1` at 0x007CA8CC), a store's repository's (`Store::ReadFields` 0x007EBDD0).
pub(crate) const NO_ITEM_LIMIT: i32 = -1;

/// Where `ListItemLocation::FindLocationFor` (0x007CA5E0) puts an arriving item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ListPlace {
    /// InsertItem (0x007CAC30) uses the index found by the search. Keep the
    /// physical index, since the backpack and plot items share one vector.
    /// None appends to the appropriate list.
    pub index: Option<usize>,
    pub group: f32,
    pub stack: Option<u32>,
}

/// Which of an `Inventory`'s three locations holds an item (`Inventory::Add` 0x00740950): a plot item (+0x2C4 set)
/// goes to `PlotItems` (+0x18), copper (`base_item == 17`) goes to `Money` (+0x28) only when the inventory is the
/// party's (`IsPartyInventory(ownerId)`), and any other item — including copper held by a non-party creature — goes to
/// `Backpack` (+0x8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InventoryList {
    Backpack,
    PlotItems,
    Money,
}

impl InventoryList {
    pub(crate) fn of(item: &ItemData, is_party: bool) -> Self {
        if item.plot {
            Self::PlotItems
        } else if item.base_item == COPPER && is_party {
            Self::Money
        } else {
            Self::Backpack
        }
    }
}

/// The entries of one list location (`ListItemLocation`, 0x007CA5E0's `this`) an arriving item is placed among: the
/// backpack's, the plot items' (an `Inventory` keeps them apart, +0x18; party copper is the money's) or a repository's,
/// in list order.
pub(crate) struct ListItemLocation<'a> {
    records: ItemRecords<'a>,
    entries: &'a [u32],
    apart: bool,
    is_party: bool,
    kind: Option<InventoryList>,
}

impl<'a> ListItemLocation<'a> {
    /// The list of `to` that `item` goes to: in an `Inventory` the location of the item's kind
    /// (`Inventory::Add` 0x00740950), a repository's only list otherwise.
    pub(crate) fn of(records: ItemRecords<'a>, to: u32, item: u32) -> Self {
        let is_party = records.world.is_party_inventory(to);
        Self {
            records,
            entries: records.world.backpack(to),
            apart: records.world.is_inventory(to),
            is_party,
            kind: records.world.item(item).map(|d| InventoryList::of(d, is_party)),
        }
    }

    fn indexed(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.entries.iter().copied().enumerate().filter(|&(_, entry)| {
            !self.apart
                || self
                    .records
                    .world
                    .item(entry)
                    .map(|d| InventoryList::of(d, self.is_party))
                    == self.kind
        })
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.indexed().map(|(_, item)| item)
    }

    /// How many units the existing stacks can take before removing anything from the source.
    pub(super) fn merge_count(&self, item: u32) -> i32 {
        let r = self.records;
        if r.world.inventory_flags().0 & crate::game::items::NO_MERGE != 0 || !r.stacks(item) {
            return 0;
        }
        let Some(arriving) = r.world.item(item) else {
            return 0;
        };
        let mut count = 0i32;
        for stack in self.iter().filter(|&s| s != item && r.can_stack(item, s)) {
            let Some(entry) = r.world.item(stack) else { continue };
            count = count.saturating_add(r.max_stack(stack) - entry.stack);
            if entry.props.infinite || count >= arriving.stack {
                return arriving.stack;
            }
        }
        count
    }

    /// `ListItemLocation::FindLocationFor` (0x007CA5E0), `this` the list: walking it in order, the first entry that
    /// matches decides. A stackable item (0x00753C60) asks `CanStack` of each with itself as `this` and the entry
    /// pushed (0x007CA618, the call 0x007CA61A), any other asks `CanMergeWith` (0x007CA63C) and takes the entry's
    /// `StackingGroupID`; no entry is skipped, the item's own included. `CanStack` is `this` the arriving item, the
    /// entry its argument (0x007CA616 is the item, 0x007CA615 pushes the entry), so the size-below-maximum test
    /// (0x007CA621 on its answer) is the entry's own against its own maximum (0x00755CB0): a full entry is passed over.
    /// A non-stackable item's `CanMergeWith` (0x007CA63C, taken at 0x007CA643) is asked of every entry just the same.
    pub(super) fn find_location_for(&self, item: u32) -> ListPlace {
        let r = self.records;
        let group = |e: u32| r.world.item(e).map_or(0.0, |i| i.props.stacking_group);
        let stacks = r.stacks(item);
        let mut last = None;
        for (index, e) in self.indexed() {
            let matches = if stacks {
                r.can_stack(item, e)
            } else {
                r.can_merge_with(item, e)
            };
            if matches {
                return ListPlace {
                    index: Some(index),
                    group: group(e),
                    stack: stacks.then_some(e),
                };
            }
            last = Some(e);
        }
        ListPlace {
            index: None,
            group: last.map_or(1.0, |e| group(e).trunc() + 1.0),
            stack: None,
        }
    }
}

impl ItemData {
    /// Improvement over the exe. Inventory::Add (0x00740950) consumes recipes
    /// immediately, so buying or looting one never needs a free slot.
    pub(crate) fn takes_backpack_slot(&self, is_party: bool) -> bool {
        InventoryList::of(self, is_party) == InventoryList::Backpack && self.base_item != BASE_ITEM_RECIPE
    }
}

pub(crate) fn in_backpack(world: &World, owner: u32, item: u32) -> bool {
    let is_party = world.is_party_inventory(owner);
    world.item(item).is_some_and(|d| d.takes_backpack_slot(is_party))
}

/// `ItemLocation::FindLocationForOrInvalid` (0x00761340, through the list's `FindLocationFor` 0x007CA5E0,
/// [`ListItemLocation::find_location_for`], the one search): the stack in `to`'s list an item merges onto, None where
/// the place is not a stack's. `CanAdd` (0x007CA890) takes the entry at the location its caller gives rather than
/// walking the list; here the search answers for it, the item's own entry not excluded (an in-pack item answers for
/// itself, as in `CanAdd`, 0x007CA900).
pub(crate) fn find_location_for_or_invalid(world: &World, tables: &dyn Data, to: u32, item: u32) -> Option<u32> {
    ListItemLocation::of(stacking::records(world, tables), to, item)
        .find_location_for(item)
        .stack
}
