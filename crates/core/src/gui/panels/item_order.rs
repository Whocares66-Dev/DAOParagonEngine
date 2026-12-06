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
pub fn sorted(mut items: Vec<ItemView>, mode: i32) -> Vec<ItemView> {
    match mode {
        SORT_BY_TYPE => msvc_sort(&mut items, by_type),
        SORT_BY_NAME => msvc_sort(&mut items, by_name),
        _ => {}
    }
    items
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

const INSERTION_MOST: usize = 32;
const NINTHER_PAST: usize = 40;

/// MSVC 2005's `std::sort` (`_Sort`: quicksort gathering the pivot's equals, a median of three or of nine past 40 items, an
/// insertion sort below 33). Its heap sort, after 1.5 log2(n) divisions, is not here (the lists are a backpack's 96 at most):
/// past that depth this finishes with the insertion sort, which sorts, though perhaps not in the game's order.
pub fn msvc_sort<T>(a: &mut [T], less: impl Fn(&T, &T) -> bool + Copy) {
    let n = a.len();
    range(a, 0, n, n, less);
}

fn range<T>(a: &mut [T], mut first: usize, mut last: usize, mut ideal: usize, less: impl Fn(&T, &T) -> bool + Copy) {
    while INSERTION_MOST < last - first && 0 < ideal {
        let (pivots, after) = partition(a, first, last, less);
        ideal /= 2;
        ideal += ideal / 2;
        if pivots - first < last - after {
            range(a, first, pivots, ideal, less);
            first = after;
        } else {
            range(a, after, last, ideal, less);
            last = pivots;
        }
    }
    if 1 < last - first {
        insertion(a, first, last, less);
    }
}

fn insertion<T>(a: &mut [T], first: usize, last: usize, less: impl Fn(&T, &T) -> bool) {
    for next in first + 1..last {
        let at = if less(&a[next], &a[first]) {
            first
        } else {
            let mut at = next;
            while less(&a[next], &a[at - 1]) {
                at -= 1;
            }
            at
        };
        a[at..=next].rotate_right(1);
    }
}

fn median3<T>(a: &mut [T], first: usize, mid: usize, last: usize, less: impl Fn(&T, &T) -> bool) {
    if less(&a[mid], &a[first]) {
        a.swap(mid, first);
    }
    if less(&a[last], &a[mid]) {
        a.swap(last, mid);
    }
    if less(&a[mid], &a[first]) {
        a.swap(mid, first);
    }
}

fn median<T>(a: &mut [T], first: usize, mid: usize, last: usize, less: impl Fn(&T, &T) -> bool + Copy) {
    if NINTHER_PAST < last - first {
        let step = (last - first + 1) / 8;
        median3(a, first, first + step, first + 2 * step, less);
        median3(a, mid - step, mid, mid + step, less);
        median3(a, last - 2 * step, last - step, last, less);
        median3(a, first + step, mid, last - step, less);
    } else {
        median3(a, first, mid, last, less);
    }
}

/// The range split around a pivot: `[first, p.0)` before it, `[p.0, p.1)` its equals, `[p.1, last)` after.
fn partition<T>(a: &mut [T], first: usize, last: usize, less: impl Fn(&T, &T) -> bool + Copy) -> (usize, usize) {
    let mid = first + (last - first) / 2;
    median(a, first, mid, last - 1, less);
    let equal = |a: &[T], i: usize, j: usize| !less(&a[i], &a[j]) && !less(&a[j], &a[i]);
    let (mut p_first, mut p_last) = (mid, mid + 1);
    while first < p_first && equal(a, p_first - 1, p_first) {
        p_first -= 1;
    }
    while p_last < last && equal(a, p_last, p_first) {
        p_last += 1;
    }
    let (mut g_first, mut g_last) = (p_last, p_first);
    loop {
        // Above the pivots: past what is greater, the pivot's equals swapped in beside it, to the first that is less.
        while g_first < last {
            if less(&a[p_first], &a[g_first]) {
            } else if less(&a[g_first], &a[p_first]) {
                break;
            } else {
                a.swap(p_last, g_first);
                p_last += 1;
            }
            g_first += 1;
        }
        // Below them, the same the other way.
        while first < g_last {
            if less(&a[g_last - 1], &a[p_first]) {
            } else if less(&a[p_first], &a[g_last - 1]) {
                break;
            } else {
                p_first -= 1;
                a.swap(p_first, g_last - 1);
            }
            g_last -= 1;
        }
        if g_last == first && g_first == last {
            return (p_first, p_last);
        }
        if g_last == first {
            if p_last != g_first {
                a.swap(p_first, p_last);
            }
            p_last += 1;
            a.swap(p_first, g_first);
            p_first += 1;
            g_first += 1;
        } else if g_first == last {
            g_last -= 1;
            p_first -= 1;
            if g_last != p_first {
                a.swap(g_last, p_first);
            }
            p_last -= 1;
            a.swap(p_first, p_last);
        } else {
            g_last -= 1;
            a.swap(g_first, g_last);
            g_first += 1;
        }
    }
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

    #[test]
    fn a_long_list_comes_out_sorted() {
        let mut v: Vec<u32> = (0..200).map(|i| (i * 7919) % 211).collect();
        msvc_sort(&mut v, |a, b| a < b);
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
    }
}
