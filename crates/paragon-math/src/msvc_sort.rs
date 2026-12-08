//! `std::sort` as the exe's MSVC library has it (`std::_Sort` 0x007C51D0), for the places where the order of elements
//! the predicate calls equal is seen: an introsort that hands a range of 32 or fewer to an insertion sort (stable),
//! splits a larger one by `_Unguarded_partition` (a median of three, or of nine above 40 elements, as the pivot) and
//! falls back to a heap sort when its depth allowance (`ideal`, the length to begin with, three quarters of it each
//! split) is spent. Each helper is the exe's: `_Insertion_sort` (over `_Rotate`), `_Median`, `_Med3`, `_Make_heap`,
//! `_Sort_heap`, `_Adjust_heap`, `_Push_heap`.

/// A range of this many elements or fewer is insertion-sorted (`std::_Sort` 0x007C51D0 tests `iVar2 < 0x21`).
const INSERTION_MAX: usize = 32;
/// A range of more than this many elements has its pivot taken as the median of nine (`std::_Median` 0x007C4F80 tests
/// `0x28 < iVar1`).
const MEDIAN_OF_NINE_OVER: usize = 40;

/// Sorts `v` with `less` as `std::sort(v.begin(), v.end(), less)` does in the exe.
pub fn sort<T: Copy>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    let n = v.len() as i64;
    sort_range(v, 0, v.len(), n, &less);
}

fn sort_range<T: Copy>(v: &mut [T], mut first: usize, mut last: usize, mut ideal: i64, less: &impl Fn(&T, &T) -> bool) {
    loop {
        let n = last - first;
        if n <= INSERTION_MAX {
            if n > 1 {
                insertion_sort(&mut v[first..last], less);
            }
            return;
        }
        if ideal < 1 {
            let part = &mut v[first..last];
            make_heap(part, less);
            sort_heap(part, less);
            return;
        }
        let (lo, hi) = unguarded_partition(v, first, last, less);
        // 0x007C51D0: the allowance for the halves, `ideal / 2 + (ideal / 2) / 2`.
        ideal = ideal / 2 + (ideal / 2) / 2;
        if lo - first < last - hi {
            sort_range(v, first, lo, ideal, less);
            first = hi;
        } else {
            sort_range(v, hi, last, ideal, less);
            last = lo;
        }
    }
}

/// `_Insertion_sort`: each element goes before the run of earlier ones it is less than (the front if less than the
/// first).
fn insertion_sort<T: Copy>(v: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    for middle in 1..v.len() {
        let at = if less(&v[middle], &v[0]) {
            0
        } else {
            let mut at = middle;
            while at > 0 && less(&v[middle], &v[at - 1]) {
                at -= 1;
            }
            at
        };
        if at != middle {
            v[at..=middle].rotate_right(1);
        }
    }
}

/// `_Med3`: the median of three ends up in `mid`, the least in `first` and the greatest in `last`.
fn med3<T: Copy>(v: &mut [T], first: usize, mid: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    if less(&v[mid], &v[first]) {
        v.swap(mid, first);
    }
    if less(&v[last], &v[mid]) {
        v.swap(last, mid);
    }
    if less(&v[mid], &v[first]) {
        v.swap(mid, first);
    }
}

/// `_Median` (`last` is the last element, not the end).
fn median<T: Copy>(v: &mut [T], first: usize, mid: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    let n = last - first;
    if n > MEDIAN_OF_NINE_OVER {
        // 0x007C4F80: the step is an eighth of the range (`(n + 1) >> 3`), and the first triple's end is two steps on.
        let step = (n + 1) / 8;
        let mid_lo = first + step;
        med3(v, first, mid_lo, first + step + step, less);
        med3(v, mid - step, mid, mid + step, less);
        let mid_hi = last - step;
        med3(v, last - step - step, mid_hi, last, less);
        med3(v, mid_lo, mid, mid_hi, less);
    } else {
        med3(v, first, mid, last, less);
    }
}

/// `_Unguarded_partition`: the range equal to the pivot, as `(start, end)`, with smaller elements before it and greater
/// after.
fn unguarded_partition<T: Copy>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &impl Fn(&T, &T) -> bool,
) -> (usize, usize) {
    // 0x007C5030: the pivot starts at the range's middle.
    let mut mid = first + (last - first) / 2;
    median(v, first, mid, last - 1, less);
    let mut pm = mid;
    while first < pm && !less(&v[pm - 1], &v[pm]) && !less(&v[pm], &v[pm - 1]) {
        pm -= 1;
    }
    let (mut pg, mut pf);
    loop {
        mid += 1;
        pg = mid;
        pf = pm;
        if last <= mid || less(&v[mid], &v[pm]) || less(&v[pm], &v[mid]) {
            break;
        }
    }
    loop {
        // The scan up from `pg` over the elements equal to the pivot or greater; it stops at the end or at a smaller
        // one.
        if pg < last {
            if less(&v[pm], &v[pg]) {
                pg += 1;
                continue;
            }
            if !less(&v[pg], &v[pm]) {
                v.swap(mid, pg);
                mid += 1;
                pg += 1;
                continue;
            }
        }
        // The scan down from `pf`, moving the elements equal to the pivot to before it.
        while first < pf {
            if !less(&v[pf - 1], &v[pm]) {
                if less(&v[pm], &v[pf - 1]) {
                    break;
                }
                pm -= 1;
                v.swap(pm, pf - 1);
            }
            pf -= 1;
        }
        if pf == first {
            if pg == last {
                return (pm, mid);
            }
            if mid != pg {
                v.swap(pm, mid);
            }
            v.swap(pm, pg);
            mid += 1;
            pm += 1;
            pg += 1;
        } else {
            pf -= 1;
            if pg == last {
                pm -= 1;
                if pf != pm {
                    v.swap(pf, pm);
                }
                mid -= 1;
                v.swap(pm, mid);
            } else {
                v.swap(pg, pf);
                pg += 1;
            }
        }
    }
}

fn make_heap<T: Copy>(v: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    let len = v.len();
    if len <= 1 {
        return;
    }
    // 0x00538A40: the heap is built from its middle down.
    let mut hole = len / 2;
    while hole > 0 {
        hole -= 1;
        let value = v[hole];
        adjust_heap(v, hole, len, value, less);
    }
}

fn sort_heap<T: Copy>(v: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    let mut end = v.len();
    while end > 1 {
        let value = v[end - 1];
        v[end - 1] = v[0];
        adjust_heap(v, 0, end - 1, value, less);
        end -= 1;
    }
}

/// `_Adjust_heap` over `_Push_heap`: the hole sinks to a leaf along the greater children, then the value rises.
fn adjust_heap<T: Copy>(v: &mut [T], top: usize, len: usize, value: T, less: &impl Fn(&T, &T) -> bool) {
    let mut hole = top;
    // 0x00538910: a node's right child is `hole * 2 + 2`, as `(hole + 1) << 1`.
    let mut child = (hole + 1) << 1;
    while child < len {
        if less(&v[child], &v[child - 1]) {
            child -= 1;
        }
        v[hole] = v[child];
        hole = child;
        child = (hole + 1) << 1;
    }
    if child == len {
        v[hole] = v[len - 1];
        hole = len - 1;
    }
    while hole > top {
        // 0x007C4CA0: a node's parent is `(hole - 1) / 2`, as a shift.
        let parent = (hole - 1) >> 1;
        if !less(&v[parent], &value) {
            break;
        }
        v[hole] = v[parent];
        hole = parent;
    }
    v[hole] = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed >> 33
    }

    // std::_Sort 0x007C51D0 orders by the predicate for every length, through insertion sort (32 or fewer), the
    // partition and the heap fallback.
    #[test]
    fn std_sort_orders_by_the_predicate_at_every_length() {
        let mut seed = 7;
        for len in [0usize, 1, 2, 5, 32, 33, 40, 41, 100, 500] {
            for modulus in [3u64, 1000] {
                let mut v: Vec<(u32, usize)> = (0..len).map(|i| ((lcg(&mut seed) % modulus) as u32, i)).collect();
                sort(&mut v, |a, b| a.0 < b.0);
                assert!(v.windows(2).all(|w| w[0].0 <= w[1].0), "len {len} modulus {modulus}");
            }
        }
        // The heap fallback sorts too (a depth allowance of 0).
        let mut v: Vec<(u32, usize)> = (0..200).map(|i| ((lcg(&mut seed) % 50) as u32, i)).collect();
        let n = v.len();
        sort_range(&mut v, 0, n, 0, &|a: &(u32, usize), b: &(u32, usize)| a.0 < b.0);
        assert!(v.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    // `_Insertion_sort` moves an element only past those it is strictly less than: equals keep their order (a range of
    // 32 or fewer).
    #[test]
    fn std_sort_keeps_the_order_of_equals_in_a_range_of_32_or_fewer() {
        let mut seed = 11;
        let mut v: Vec<(u32, usize)> = (0..32).map(|i| ((lcg(&mut seed) % 4) as u32, i)).collect();
        sort(&mut v, |a, b| a.0 < b.0);
        assert!(
            v.windows(2)
                .all(|w| w[0].0 < w[1].0 || (w[0].0 == w[1].0 && w[0].1 < w[1].1))
        );
    }
}
