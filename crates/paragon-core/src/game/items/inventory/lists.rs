//! Inventory list routing and stack placement.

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
pub(crate) enum ListPlace {
    /// A stackable item's first entry that `CanStack` (0x00755CB0): the location returned is that entry's own.
    Stack(u32),
    /// Any other item's first entry that `CanMergeWith` (0x00755A70): just before it, in its `StackingGroupID`.
    Before { entry: u32, group: f32 },
    /// No match: at the end (index `GetItemCount`), in the last entry's group plus 1, or 1 in an empty list.
    End { group: f32 },
}

impl ListPlace {
    /// The placement of `ListItemLocation::InsertItem` (0x007CAC30, the list's slot 0x38) for an item newly in `list`:
    /// the array's InsertAt at the place's index (`PUSH EAX` of location word 0 at 0x007CAC3B, then the call
    /// 0x007CAC46), just before the entry it went beside; at the end, where it was put, for none. The count attribute
    /// (0x007CAC68) is the list's length.
    pub(crate) fn insert_item(self, list: &mut Vec<u32>, item: u32) {
        let (Self::Stack(beside) | Self::Before { entry: beside, .. }) = self else {
            return;
        };
        let Some(at) = list.iter().position(|&i| i == beside) else {
            return;
        };
        if let Some(from) = list.iter().position(|&i| i == item) {
            list.remove(from);
            list.insert(list.iter().position(|&i| i == beside).unwrap_or(at), item);
        }
    }

    /// The `StackingGroupID` (+0x600) the item takes, the place's second word (the attribute's slot 0x54 called with
    /// location word 1 at 0x007CAC81), for every item put in a list, not only a restored one.
    pub(crate) fn group(self, entry_group: impl FnOnce(u32) -> f32) -> f32 {
        match self {
            Self::Stack(entry) => entry_group(entry),
            Self::Before { group, .. } | Self::End { group } => group,
        }
    }
}

/// Which of an `Inventory`'s three locations holds an item (`Inventory::FindLocationFor` 0x0073F710): a plot item
/// (+0x2C4 set, 0x0073F714) the PlotItems (+0x18), else copper (0x0073F739) the Money (+0x28), any other the Backpack
/// (+0x8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InventoryList {
    Backpack,
    PlotItems,
    Money,
}

impl InventoryList {
    pub(crate) fn of(item: &ItemData) -> Self {
        if item.plot {
            Self::PlotItems
        } else if item.base_item == COPPER {
            Self::Money
        } else {
            Self::Backpack
        }
    }
}

/// The entries of one list location (`ListItemLocation`, 0x007CA5E0's `this`) an arriving item is placed among: the
/// backpack's, the plot items' (an `Inventory` keeps them apart, +0x18; copper is the money's) or a repository's, in
/// list order.
pub(crate) struct ListItemLocation<'a> {
    records: ItemRecords<'a>,
    entries: &'a [u32],
    apart: bool,
    kind: Option<InventoryList>,
}

impl<'a> ListItemLocation<'a> {
    /// The list of `to` that `item` goes to: in an `Inventory` the location of the item's kind
    /// (`Inventory::FindLocationFor` 0x0073F710), a repository's only list otherwise.
    pub(crate) fn of(records: ItemRecords<'a>, to: u32, item: u32) -> Self {
        Self {
            records,
            entries: records.world.backpack(to),
            apart: records.world.is_inventory(to),
            kind: records.world.item(item).map(InventoryList::of),
        }
    }

    fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries
            .iter()
            .copied()
            .filter(|&entry| !self.apart || self.records.world.item(entry).map(InventoryList::of) == self.kind)
    }

    /// A full pack can still take a whole lot across several compatible stacks. Check the
    /// same list and merge rules before removal can notify or empty the source.
    pub(super) fn can_merge_whole(&self, item: u32) -> bool {
        let r = self.records;
        if r.world.inventory_flags().0 & crate::game::items::NO_MERGE != 0 {
            return false;
        }
        let Some(arriving) = r.world.item(item) else {
            return false;
        };
        let mut left = i64::from(arriving.stack);
        for stack in self.iter().filter(|&s| s != item && r.can_stack(item, s)) {
            let Some(entry) = r.world.item(stack) else { continue };
            left -= i64::from(r.max_stack(stack)) - i64::from(entry.stack);
            if entry.props.infinite || left <= 0 {
                return true;
            }
        }
        false
    }

    /// The list's entries in order, for the merge's walk ([`merge_onto`](crate::game::items::stacking::merge_onto)) and
    /// a store's walk of a group.
    pub(crate) fn entries(self) -> Vec<u32> {
        self.iter().collect()
    }

    /// `ListItemLocation::FindLocationFor` (0x007CA5E0), `this` the list: walking it in order, the first entry that
    /// matches decides. A stackable item (0x00753C60) asks `CanStack` of each with itself as `this` and the entry
    /// pushed (0x007CA618, the call 0x007CA61A), any other asks `CanMergeWith` (0x007CA63C) and takes the entry's
    /// `StackingGroupID`; no entry is skipped, the item's own included. `CanStack` is `this` the arriving item, the
    /// entry its argument (0x007CA616 is the item, 0x007CA615 pushes the entry), so the size-below-maximum test
    /// (0x007CA621 on its answer) is the entry's own against its own maximum (0x00755CB0): a full entry is passed over.
    /// A non-stackable item's `CanMergeWith` (0x007CA63C, taken at 0x007CA643) is asked of every entry just the same.
    pub(crate) fn find_location_for(&self, item: u32) -> ListPlace {
        let r = self.records;
        let group = |e: u32| r.world.item(e).map_or(0.0, |i| i.props.stacking_group);
        let stacks = r.stacks(item);
        let mut last = None;
        for e in self.iter() {
            if stacks {
                if r.can_stack(item, e) {
                    return ListPlace::Stack(e);
                }
            } else if r.can_merge_with(item, e) {
                return ListPlace::Before {
                    entry: e,
                    group: group(e),
                };
            }
            last = Some(e);
        }
        ListPlace::End {
            group: last.map_or(1.0, |e| group(e).trunc() + 1.0),
        }
    }
}

/// Whether an item takes a place in the backpack: not a plot item (the `Inventory` keeps those apart,
/// +0x18) nor copper (the money location, +0x28).
pub(crate) fn in_backpack(world: &World, item: u32) -> bool {
    world.item(item).is_some_and(|i| !i.plot && i.base_item != COPPER)
}

/// `ItemLocation::FindLocationForOrInvalid` (0x00761340, through the list's `FindLocationFor` 0x007CA5E0,
/// [`ListItemLocation::find_location_for`], the one search): the stack in `to`'s list an item merges onto, None where
/// the place is not a stack's. `CanAdd` (0x007CA890) takes the entry at the location its caller gives rather than
/// walking the list; here the search answers for it, the item's own entry not excluded (an in-pack item answers for
/// itself, as in `CanAdd`, 0x007CA900).
pub(crate) fn find_location_for_or_invalid(world: &World, tables: &dyn Data, to: u32, item: u32) -> Option<u32> {
    match ListItemLocation::of(stacking::records(world, tables), to, item).find_location_for(item) {
        ListPlace::Stack(entry) => Some(entry),
        ListPlace::Before { .. } | ListPlace::End { .. } => None,
    }
}
