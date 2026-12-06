//! The order of the inventory and store screens' item lists, as `FilteredGroupedItemView::Refresh` (0x007FB570) makes it.
//!
//! It walks the location's items from the last to the first, so the list starts in the reverse of the location's order, and
//! then sorts by the location's sort attribute (`ListItemLocation` +0x38, vtable slot 11 0x007CAB80; the party's backpack
//! has the one `GUIInventory`/`GUIStore` `SetBackpackSortMessage` sets through `CCParty::SetBackpackSort` 0x00630380, any
//! other location keeps its constructor's 0, 0x007CAAE0): 0 sorts by type (`EntryOrder` 0x007F8410, by `std::sort`), 1 by
//! name (`EntryNameLess` 0x007F8DD0, by `std::sort`), anything else (2, newest first) leaves the reversed order.
//!
//! `std::sort` here is MSVC 2005's, which is not stable, and `EntryOrder` answers true for two items alike, so the order of
//! items alike is the sort's own: [`crate::msvc_sort::sort`] is that sort step for step, its heap sort past the depth
//! allowance included (`std::_Sort` 0x007C51D0; DAOLib `AddInOrder.h` is the same, in C++).

use crate::gui::views::ItemView;

/// The list `Refresh` makes of `items`, which are in the location's order, for the location's sort mode.
pub fn listed(mut items: Vec<ItemView>, mode: i32) -> Vec<ItemView> {
    items.reverse();
    sorted(items, mode)
}

/// The sort mode by type (`EntryOrder`), the one a location has from its constructor (0x007CAAE0) until set.
pub const SORT_BY_TYPE: i32 = 0;
/// The sort mode by name (`EntryNameLess`).
pub const SORT_BY_NAME: i32 = 1;

/// `Refresh`'s last step: the entries, in the order they were walked, sorted by the location's sort mode.
pub fn sorted(items: Vec<ItemView>, mode: i32) -> Vec<ItemView> {
    let less: fn(&ItemView, &ItemView) -> bool = match mode {
        SORT_BY_TYPE => by_type,
        SORT_BY_NAME => by_name,
        _ => return items,
    };
    // The sort moves the entries; here their places are sorted and the entries taken in that order.
    let mut order: Vec<usize> = (0..items.len()).collect();
    crate::msvc_sort::sort(&mut order, |&a, &b| less(&items[a], &items[b]));
    let mut items: Vec<Option<ItemView>> = items.into_iter().map(Some).collect();
    order.into_iter().filter_map(|at| items[at].take()).collect()
}

/// `EntryOrder::operator()` (0x007F8410): the items with an InvSubgroup (item +0x5BC) first, the lower first, those with none
/// last; within one, the dearer (item +0x5A8) first. Two alike answer true both ways, as the exe does.
fn by_type(a: &ItemView, b: &ItemView) -> bool {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match a.sub_group.cmp(&b.sub_group) {
        Equal => a.cost >= b.cost,
        Less => a.sub_group != 0,
        Greater => b.sub_group == 0,
    }
}

/// `EntryNameLess::operator()` (0x007F8DD0): the names' `std::wstring::compare`, which compares UTF-16 units as they are.
fn by_name(a: &ItemView, b: &ItemView) -> bool {
    a.name.encode_utf16().lt(b.name.encode_utf16())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, sub_group: i32, cost: i32, name: &str) -> ItemView {
        ItemView {
            id,
            sub_group,
            cost,
            name: name.to_owned(),
            ..Default::default()
        }
    }

    fn ids(items: &[ItemView]) -> Vec<u32> {
        items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn by_type_puts_the_subgrouped_first_the_dearer_first() {
        let items = vec![
            item(1, 0, 5, ""),
            item(2, 351000, 10, ""),
            item(3, 111000, 1, ""),
            item(4, 111000, 9, ""),
            item(5, 0, 50, ""),
        ];
        assert_eq!(ids(&listed(items, 0)), [4, 3, 2, 5, 1]);
    }

    // Two entries go through the insertion sort, which moves the second before the first exactly when
    // `EntryOrder(second, first)` answers true: the pair's order out of `sorted` is that one answer.

    /// Within one subgroup the dearer comes first: a cheaper `a` answers false (0x007F8477), a dearer true.
    #[test]
    fn by_type_within_a_subgroup_the_dearer_first() {
        assert_eq!(ids(&sorted(vec![item(1, 7, 3, ""), item(2, 7, 9, "")], 0)), [2, 1]);
        assert_eq!(ids(&sorted(vec![item(1, 7, 9, ""), item(2, 7, 3, "")], 0)), [1, 2]);
    }

    /// Two alike answer true both ways (0x007F847A falls to BL = 1), so the sort swaps them.
    #[test]
    fn by_type_two_alike_answer_true_and_swap() {
        assert_eq!(ids(&sorted(vec![item(1, 7, 5, ""), item(2, 7, 5, "")], 0)), [2, 1]);
        assert_eq!(ids(&sorted(vec![item(1, 0, 0, ""), item(2, 0, 0, "")], 0)), [2, 1]);
    }

    /// `a`'s subgroup the lower: true, unless it is 0, which answers false (0x007F8485).
    #[test]
    fn by_type_a_lower_subgroup_comes_first_unless_it_is_none() {
        assert_eq!(ids(&sorted(vec![item(1, 9, 0, ""), item(2, 5, 50, "")], 0)), [2, 1]);
        assert_eq!(ids(&sorted(vec![item(1, 9, 0, ""), item(2, 0, 50, "")], 0)), [1, 2]);
    }

    /// `a`'s subgroup the higher: true only when `b` has none (0x007F8490).
    #[test]
    fn by_type_a_higher_subgroup_comes_first_only_over_none() {
        assert_eq!(ids(&sorted(vec![item(1, 5, 0, ""), item(2, 9, 50, "")], 0)), [1, 2]);
        assert_eq!(ids(&sorted(vec![item(1, 0, 50, ""), item(2, 9, 0, "")], 0)), [2, 1]);
    }

    #[test]
    fn newest_first_is_the_locations_order_reversed() {
        let items = vec![item(1, 0, 5, "b"), item(2, 0, 5, "a"), item(3, 0, 5, "c")];
        assert_eq!(ids(&listed(items, 2)), [3, 2, 1]);
    }

    #[test]
    fn by_name_compares_units_as_they_are() {
        let items = vec![item(1, 0, 0, "b"), item(2, 0, 0, "B"), item(3, 0, 0, "a")];
        assert_eq!(ids(&listed(items, 1)), [2, 3, 1]);
    }

    /// The backpack's list is sorted by the location's sort attribute (+0x38, read through 0x007CAB80): the party's
    /// `backpack_sort`, 0 (by type) in a new party.
    #[test]
    fn the_backpack_is_listed_by_the_partys_backpack_sort() {
        let items = || vec![item(1, 0, 0, "b"), item(2, 111000, 0, "c"), item(3, 0, 0, "a")];
        let world = crate::world::World::default();
        assert_eq!(world.party_state().backpack_sort, 0);
        assert_eq!(ids(&listed(items(), world.party_state().backpack_sort)), [2, 1, 3]);
    }

    /// The sort attribute is read when the list is made, so a sort just set is the one the next list follows.
    #[test]
    fn a_backpack_sort_just_set_orders_the_next_list() {
        let items = || vec![item(1, 0, 0, "b"), item(2, 111000, 0, "c"), item(3, 0, 0, "a")];
        let mut world = crate::world::World::default();
        world.party_state_mut().backpack_sort = 1;
        assert_eq!(ids(&listed(items(), world.party_state().backpack_sort)), [3, 1, 2]);
        world.party_state_mut().backpack_sort = 2;
        assert_eq!(ids(&listed(items(), world.party_state().backpack_sort)), [3, 2, 1]);
        world.party_state_mut().backpack_sort = 0;
        assert_eq!(ids(&listed(items(), world.party_state().backpack_sort)), [2, 1, 3]);
    }

    /// `wstring::compare` (0x00414170) answers -1 when the common units match and the first is shorter: a name before
    /// a longer one it begins.
    #[test]
    fn by_name_the_shorter_of_a_prefix_first() {
        assert_eq!(
            ids(&sorted(vec![item(1, 0, 0, "Sword"), item(2, 0, 0, "Swor")], 1)),
            [2, 1]
        );
        assert_eq!(
            ids(&sorted(vec![item(1, 0, 0, "Swor"), item(2, 0, 0, "Sword")], 1)),
            [1, 2]
        );
    }

    /// Equal names compare 0, and SETL (0x007F8E5B) answers false: the insertion sort leaves them as they came.
    #[test]
    fn by_name_equal_names_answer_false_and_stay() {
        assert_eq!(
            ids(&sorted(vec![item(1, 0, 0, "Ring"), item(2, 0, 0, "Ring")], 1)),
            [1, 2]
        );
    }

    /// The units are UTF-16's, compared unsigned: a character past the BMP (its high surrogate 0xD83D) comes before
    /// U+FF01, though its code point is the greater.
    #[test]
    fn by_name_compares_utf16_units_not_code_points() {
        assert_eq!(
            ids(&sorted(vec![item(1, 0, 0, "\u{FF01}"), item(2, 0, 0, "\u{1F600}")], 1)),
            [2, 1]
        );
    }

    /// A list long enough to spend `std::sort`'s depth allowance (its length, three quarters of it at each split) has the
    /// rest of a range finished by a heap sort (`std::_Sort` 0x007C51D0, `_Make_heap` and `_Sort_heap`), not the insertion
    /// sort: 143 entries of no subgroup costing 0 or 1, whose alike entries answer true both ways (0x007F847A), so the
    /// splits are lopsided.
    #[test]
    fn a_list_past_the_sorts_depth_is_finished_by_a_heap_sort() {
        const COSTS: &str = concat!(
            "10011100000011100000010100100000000000011001110000000010000010100001100100011101001100110110",
            "010001111110011000101101011001100111101111010111000"
        );
        let items = COSTS
            .bytes()
            .enumerate()
            .map(|(id, c)| item(id as u32, 0, i32::from(c - b'0'), ""))
            .collect();
        assert_eq!(
            ids(&sorted(items, SORT_BY_TYPE)),
            [
                71, 54, 0, 14, 118, 12, 40, 39, 23, 45, 21, 44, 5, 4, 3, 43, 68, 26, 13, 122, 126, 86, 82, 60, 127, 87,
                62, 98, 90, 67, 115, 97, 93, 89, 128, 117, 121, 83, 75, 76, 106, 77, 137, 79, 110, 99, 131, 112, 138,
                100, 133, 132, 130, 113, 125, 105, 102, 101, 135, 139, 38, 37, 10, 17, 33, 25, 9, 32, 30, 24, 29, 46,
                28, 22, 8, 2, 7, 1, 6, 47, 27, 35, 53, 56, 36, 57, 31, 58, 61, 59, 11, 41, 63, 50, 16, 48, 15, 20, 18,
                49, 52, 64, 51, 69, 42, 19, 65, 55, 66, 70, 142, 108, 141, 140, 92, 109, 91, 136, 107, 134, 81, 80,
                104, 103, 129, 88, 72, 78, 34, 124, 123, 85, 84, 120, 119, 74, 96, 116, 95, 114, 94, 73, 111
            ]
        );
    }
}
