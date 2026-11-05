//! The order of the inventory and store screens' item lists, as `FilteredGroupedItemView::Refresh` (0x007FB570) makes it.
//!
//! It walks the location's items from the last to the first, so the list starts in the reverse of the location's order, and
//! then sorts by the location's sort attribute (`ListItemLocation` +0x38, vtable slot 11 0x007CAB80; the party's backpack
//! has the one `GUIInventory`/`GUIStore` `SetBackpackSortMessage` sets through `CCParty::SetBackpackSort` 0x00630380, any
//! other location keeps its constructor's 0, 0x007CAAE0): 0 sorts by type (`EntryOrder` 0x007F8410, by `std::sort`), 1 by
//! name (`EntryNameLess` 0x007F8DD0, by `std::sort`), anything else (2, newest first) leaves the reversed order.
//!
//! `std::sort` here is MSVC 2005's, which is not stable, and `EntryOrder` answers true for two items alike, so the order of
//! items alike is the sort's own: [`msvc_sort`] is that sort step for step (DAOLib `AddInOrder.h` is the same, in C++).

pub(crate) use paragon_core::panels::item_order::listed;
