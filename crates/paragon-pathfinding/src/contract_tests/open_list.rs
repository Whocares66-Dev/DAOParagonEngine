//! The searches' open list and the pieces of a search that need no grid: which of two open nodes is worse (`IsWorse`
//! 0x00A52350, `HeapNodeWorse` 0x00A53700), the heap's order of pops (`HeapSiftUp` 0x00A54B80, `HeapSiftDown`
//! 0x00A54CD0), a node's state (`NodeState` 0x00A52470), the relaxation (`RelaxOpenNode` 0x00A533C0, `SiftUpNode`
//! 0x00A55280), the fine search's costs in half cells (`PushOpenNode` 0x00A552E0, 0x00A55480), the obtuse corner
//! (`IsObtuseTurn` 0x00A4BAA0), and a mover's width and stamp record against the grid (`MovementPath::Step` 0x00A62640,
//! `GetStampRecordSize` 0x00A468F0, `GetCellSize` 0x00A46980).

use super::*;
use crate::path_search::{
    EngineHeap, HeapItem, HeapState, corner_is_obtuse, get_cell_size, get_stamp_record_size, pushed_g2, relaxed_g2,
};

/// An open node of f and g, keyed.
fn node(f: f32, g: f32, key: usize) -> HeapItem {
    HeapItem { f, g, key }
}

/// A fine-search node as `HeapNodeWorse` reads its word: g and the heuristic in half cells, f their sum halved.
fn fine(g2: u16, h2: u16, key: usize) -> HeapItem {
    node(0.5 * f32::from(g2 + h2), 0.5 * f32::from(g2), key)
}

/// The keys in the order the heap pops them.
fn pops(heap: &mut EngineHeap) -> Vec<usize> {
    std::iter::from_fn(|| heap.pop().map(|i| i.key)).collect()
}

/// A heap holding `pushed`, in that order.
fn heap_of(pushed: &[HeapItem]) -> EngineHeap {
    let mut heap = EngineHeap::with_keys(0);
    for &item in pushed {
        heap.push(item);
    }
    heap
}

/// When two open nodes are compared, the pathfinder shall take the first as worse when its f is over by more than the
/// float 0.001 widened (the double at 0x00AE7118), or within it its g is under by more than it. NaN never wins.
/// [internal; IsWorse 0x00A52350: 0x00A52368, 0x00A52383, 0x00A523A1; HeapNodeWorse 0x00A53700: 0x00A537BC-0x00A53845]
#[test]
fn a_node_is_worse_by_a_higher_f_or_among_equal_f_a_lower_g() {
    struct Fine {
        name: &'static str,
        first: (u16, u16),
        second: (u16, u16),
        worse: bool,
    }

    struct Compare {
        name: &'static str,
        first: (f32, f32),
        second: (f32, f32),
        worse: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Compare { name: "the float 0.001 over 0 is at the tolerance, the same float widened, not over it", first: (0.001, 10.0), second: (0.0, 0.0), worse: false },
        Compare { name: "the next float over the tolerance is worse, whatever the g", first: (0.001_000_000_2, 10.0), second: (0.0, 0.0), worse: true },
        Compare { name: "within the tolerance: the higher g is not worse", first: (0.0005, 10.0), second: (0.0, 0.0), worse: false },
        Compare { name: "within the tolerance: the lower g is worse", first: (0.0005, 0.0), second: (0.0, 10.0), worse: true },
        Compare { name: "1.001 at the rounded upper bound", first: (1.001, 0.0), second: (1.0, 1.0), worse: false },
        Compare { name: "equal f with both bounds rounded to f", first: (60000.0, 0.0), second: (60000.0, 60000.0), worse: false },
        Compare { name: "a higher f, a far higher g", first: (2.0, 100.0), second: (1.0, 0.0), worse: true },
        Compare { name: "f 0.002 over", first: (1.002, 100.0), second: (1.0, 0.0), worse: true },
        Compare { name: "f 0.0005 over: g decides", first: (1.0005, 100.0), second: (1.0, 0.0), worse: false },
        Compare { name: "a lower f, a far lower g", first: (1.0, 0.0), second: (2.0, 100.0), worse: false },
        Compare { name: "f 0.002 under", first: (0.998, 0.0), second: (1.0, 100.0), worse: false },
        Compare { name: "f 0.0005 under: the lower g is worse", first: (0.9995, 0.0), second: (1.0, 100.0), worse: true },
        Compare { name: "equal f, g 1 under", first: (1.0, 1.0), second: (1.0, 2.0), worse: true },
        Compare { name: "equal f, g 0.002 under", first: (1.0, 1.998), second: (1.0, 2.0), worse: true },
        Compare { name: "equal f, equal g", first: (1.0, 2.0), second: (1.0, 2.0), worse: false },
        Compare { name: "equal f, g 0.0005 under", first: (1.0, 1.9995), second: (1.0, 2.0), worse: false },
        Compare { name: "equal f, a higher g", first: (1.0, 3.0), second: (1.0, 2.0), worse: false },
        Compare { name: "a NaN f first", first: (f32::NAN, 0.0), second: (1.0, 100.0), worse: false },
        Compare { name: "a NaN f second", first: (1.0, 0.0), second: (f32::NAN, 100.0), worse: false },
        Compare { name: "both f NaN", first: (f32::NAN, 0.0), second: (f32::NAN, 100.0), worse: false },
        Compare { name: "a NaN g first", first: (1.0, f32::NAN), second: (1.0, 100.0), worse: false },
        Compare { name: "a NaN g second", first: (1.0, 0.0), second: (1.0, f32::NAN), worse: false },
    ];
    for row in rows {
        let (a, b) = (node(row.first.0, row.first.1, 0), node(row.second.0, row.second.1, 1));
        assert_eq!(EngineHeap::worse(&a, &b), row.worse, "{}", row.name);
    }
    // (g, heuristic) in half cells.
    #[rustfmt::skip]
    let fine_rows = [
        Fine { name: "half a cell more f, a far lower g", first: (11, 0), second: (0, 10), worse: true },
        Fine { name: "one more f, a far higher g", first: (100, 1), second: (0, 100), worse: true },
        Fine { name: "one more f by the heuristic", first: (0, 7), second: (6, 0), worse: true },
        Fine { name: "one less f", first: (0, 9), second: (10, 0), worse: false },
        Fine { name: "one less f by the heuristic", first: (0, 1), second: (2, 0), worse: false },
        Fine { name: "no f against 100", first: (0, 0), second: (100, 0), worse: false },
        Fine { name: "equal f, the lower g", first: (4, 6), second: (5, 5), worse: true },
        Fine { name: "equal f, the higher g", first: (5, 5), second: (4, 6), worse: false },
        Fine { name: "equal f, g 0 against 20", first: (0, 20), second: (20, 0), worse: true },
        Fine { name: "equal f, g 20 against 0", first: (20, 0), second: (0, 20), worse: false },
        Fine { name: "a full tie", first: (6, 4), second: (6, 4), worse: false },
        Fine { name: "a full tie at nothing", first: (0, 0), second: (0, 0), worse: false },
        Fine { name: "the whole f: far and cheap is worse than near and dear", first: (2, 20), second: (10, 8), worse: true },
        Fine { name: "near and dear is not worse", first: (10, 8), second: (2, 20), worse: false },
    ];
    for row in fine_rows {
        let (a, b) = (fine(row.first.0, row.first.1, 0), fine(row.second.0, row.second.1, 1));
        assert_eq!(EngineHeap::worse(&a, &b), row.worse, "{}", row.name);
    }
}

/// When open nodes are popped, the pathfinder shall pop them in this order: the lowest f first, then the larger g, a
/// full tie as the heap's shape leaves it. [HeapSiftUp 0x00A54B80: 0x00A54BA7, 0x00A54C13; HeapSiftDown 0x00A54CD0:
/// 0x00A54D01, 0x00A54D15, 0x00A54D72-0x00A54D81, 0x00A54DF0; HeapPop 0x00A55160]
#[test]
fn open_nodes_pop_by_lowest_f_then_larger_g_and_a_full_tie_by_the_heaps_shape() {
    struct Order {
        name: &'static str,
        pushed: Vec<HeapItem>,
        popped: Vec<usize>,
    }
    #[rustfmt::skip]
    let rows = [
        Order { name: "by f, among equals the larger g", pushed: vec![fine(0, 12, 0), fine(2, 10, 1), fine(1, 6, 2), fine(8, 4, 3), fine(4, 8, 4)], popped: vec![2, 3, 4, 1, 0] },
        Order { name: "the best pushed last rises to the top", pushed: vec![fine(0, 10, 0), fine(0, 12, 1), fine(0, 14, 2), fine(0, 16, 3), fine(0, 18, 4), fine(0, 20, 5), fine(0, 22, 6), fine(0, 2, 7)], popped: vec![7, 0, 1, 2, 3, 4, 5, 6] },
        Order { name: "it stops under the first parent not worse", pushed: vec![fine(0, 2, 0), fine(0, 6, 1), fine(0, 4, 2), fine(0, 5, 3)], popped: vec![0, 2, 3, 1] },
        Order { name: "pushed worse it stays below", pushed: vec![fine(0, 2, 0), fine(0, 4, 1)], popped: vec![0, 1] },
        Order { name: "a full tie: first, last, middle", pushed: vec![fine(2, 4, 0), fine(2, 4, 1), fine(2, 4, 2)], popped: vec![0, 2, 1] },
        Order { name: "equal f: the larger g rises over its parent", pushed: vec![fine(2, 8, 0), fine(6, 4, 1)], popped: vec![1, 0] },
        Order { name: "each pop sinks the moved node", pushed: [10, 6, 16, 2, 18, 4, 14, 8, 12].iter().enumerate().map(|(k, &h)| fine(0, h, k)).collect(), popped: vec![3, 5, 1, 7, 0, 8, 6, 2, 4] },
        Order { name: "tied children: the left first", pushed: vec![fine(0, 2, 0), fine(0, 6, 1), fine(0, 6, 2), fine(0, 10, 3)], popped: vec![0, 1, 2, 3] },
        Order { name: "a lone left child", pushed: vec![fine(0, 2, 0), fine(0, 4, 1), fine(0, 6, 2)], popped: vec![0, 1, 2] },
        Order { name: "a node tied with its child stays above it", pushed: vec![fine(0, 2, 0), fine(0, 6, 1), fine(0, 10, 2), fine(0, 6, 3)], popped: vec![0, 3, 1, 2] },
        Order { name: "children of equal f: the larger g picked", pushed: vec![fine(0, 2, 0), fine(0, 6, 1), fine(4, 2, 2), fine(0, 10, 3)], popped: vec![0, 2, 1, 3] },
        Order { name: "equal f in float: the larger g first", pushed: vec![node(5.0, 1.0, 0), node(5.0, 3.0, 1), node(5.0, 2.0, 2)], popped: vec![1, 2, 0] },
        Order { name: "a float full tie: first, last, middle", pushed: vec![node(4.0, 2.0, 0), node(4.0, 2.0, 1), node(4.0, 2.0, 2)], popped: vec![0, 2, 1] },
        Order { name: "a lower f beats a larger g", pushed: vec![node(3.0, 0.0, 7), node(2.0, 0.0, 8)], popped: vec![8, 7] },
    ];
    for row in rows {
        assert_eq!(pops(&mut heap_of(&row.pushed)), row.popped, "{}", row.name);
    }
}

/// When an open node is relaxed by a strictly lower g, the pathfinder shall lower its f by the g saved and raise it
/// past every worse ancestor; an equal, higher or NaN g shall change nothing. [RelaxOpenNode 0x00A533C0:
/// 0x00A53408-0x00A53416; HeapUpdate 0x00A53290; SiftUpNode 0x00A55280: 0x00A552BB, 0x00A552C5]
#[test]
fn a_relaxed_node_lowers_its_f_by_the_g_saved_and_rises_from_its_place() {
    struct Raise {
        name: &'static str,
        pushed: Vec<HeapItem>,
        relaxed: HeapItem,
        popped: Vec<usize>,
    }

    struct Relax {
        name: &'static str,
        g: f32,
        relaxed: bool,
        top: (f32, f32),
    }
    #[rustfmt::skip]
    let rows = [
        Relax { name: "the same g", g: 4.0, relaxed: false, top: (10.0, 4.0) },
        Relax { name: "a higher g", g: 5.0, relaxed: false, top: (10.0, 4.0) },
        Relax { name: "a NaN g", g: f32::NAN, relaxed: false, top: (10.0, 4.0) },
        Relax { name: "g 1: f 10 - (4 - 1)", g: 1.0, relaxed: true, top: (7.0, 1.0) },
    ];
    for row in rows {
        let mut heap = heap_of(&[node(10.0, 4.0, 0)]);
        assert_eq!(heap.relax_open_node(0, row.g), row.relaxed, "{}", row.name);
        let top = heap.pop().unwrap();
        assert_eq!((top.f, top.g), row.top, "{}", row.name);
    }
    let mut heap = heap_of(&[node(2.0, 0.0, 0), node(5.0, 0.0, 1), node(10.0, 9.0, 2)]);
    assert!(heap.relax_open_node(2, 0.0));
    assert_eq!(heap.state(2), HeapState::Open, "relaxed stays open");
    let top = heap.pop().unwrap();
    assert_eq!(
        (top.key, top.f, top.g),
        (2, 1.0, 0.0),
        "the last entry relaxed under the front comes first"
    );
    assert_eq!(pops(&mut heap), vec![0, 1]);
    #[rustfmt::skip]
    let raised = [
        Raise { name: "past every worse ancestor, under a better root", pushed: vec![fine(0, 2, 0), fine(0, 8, 1), fine(0, 10, 2), fine(0, 12, 3)], relaxed: fine(0, 4, 3), popped: vec![0, 3, 1, 2] },
        Raise { name: "better than the root: to the top", pushed: vec![fine(0, 2, 0), fine(0, 8, 1), fine(0, 10, 2), fine(0, 12, 3)], relaxed: fine(0, 1, 3), popped: vec![3, 0, 1, 2] },
        Raise { name: "deep in the heap, to the top", pushed: [2, 6, 8, 10, 12, 14, 16].iter().enumerate().map(|(k, &h)| fine(0, h, k)).collect(), relaxed: fine(0, 1, 6), popped: vec![6, 0, 1, 2, 3, 4, 5] },
        Raise { name: "tied with its parent: it does not pass it", pushed: vec![fine(0, 2, 0), fine(0, 6, 1), fine(0, 8, 2), fine(0, 12, 3)], relaxed: fine(0, 6, 3), popped: vec![0, 3, 1, 2] },
        Raise { name: "a float entry to the front", pushed: vec![node(6.0, 0.0, 9), node(3.0, 0.0, 7)], relaxed: node(1.0, 0.0, 9), popped: vec![9, 7] },
    ];
    for row in raised {
        let mut heap = heap_of(&row.pushed);
        heap.relax(row.relaxed);
        assert_eq!(pops(&mut heap), row.popped, "{}", row.name);
    }
}

/// When a node's state is asked, the pathfinder shall answer unseen before its push, open from its push and while
/// relaxed, and closed for good from its pop. [internal; NodeState 0x00A52470: 0x00A524AA, 0x00A524BD;
/// AbstractSearch::Search 0x00A53440]
#[test]
fn a_node_is_unseen_until_pushed_open_until_popped_and_then_closed() {
    let heap = EngineHeap::with_keys(4);
    for key in [0, 3, 100] {
        assert_eq!(
            heap.state(key),
            HeapState::Unseen,
            "no record for {key}, within the keys or past them"
        );
    }
    let mut heap = heap_of(&(0..5).map(|k| node(k as f32, 0.0, k)).collect::<Vec<_>>());
    for key in 0..5 {
        assert_eq!(heap.state(key), HeapState::Open, "{key} anywhere in the list");
    }
    let mut through = EngineHeap::with_keys(3);
    through.push(node(5.0, 0.0, 0));
    through.push(node(3.0, 0.0, 1));
    through.relax(node(1.0, 0.0, 0));
    assert_eq!(through.state(0), HeapState::Open, "relaxed stays open");
    assert_eq!(through.pop().map(|i| i.key), Some(0));
    assert_eq!(through.state(0), HeapState::Closed, "popped");
    assert_eq!(through.state(1), HeapState::Open);
    assert_eq!(through.pop().map(|i| i.key), Some(1));
    assert_eq!(
        (through.state(0), through.state(1), through.state(2)),
        (HeapState::Closed, HeapState::Closed, HeapState::Unseen)
    );
    assert_eq!(heap.pop().map(|i| i.key), Some(0));
    assert_eq!(pops(&mut heap), [1, 2, 3, 4]);
    assert!(heap.pop().is_none(), "then empty");
}

/// When a fine node is pushed or relaxed, the pathfinder shall store its g in half cells truncated: a push adds 1 for a
/// turn, a relaxation none and only for a strictly smaller g. [internal; PushOpenNode 0x00A552E0: 0x00A5534D;
/// 0x00A55480]
#[test]
fn a_push_charges_a_turn_in_half_cells_and_a_relaxation_does_not() {
    struct Relaxed {
        name: &'static str,
        stored: u16,
        cost: f32,
        g2: Option<u16>,
    }

    assert_eq!(pushed_g2(1.5, false), 3, "1.5 without a turn");
    assert_eq!(pushed_g2(1.5, true), 5, "with a turn, + 1");
    #[rustfmt::skip]
    let rows = [
        Relaxed { name: "1.9 of 2.5 stored", stored: 5, cost: 1.9, g2: Some(3) },
        Relaxed { name: "equal is no relaxation", stored: 5, cost: 2.5, g2: None },
        Relaxed { name: "higher", stored: 5, cost: 3.0, g2: None },
        Relaxed { name: "truncated to the half cell", stored: 8, cost: 2.9, g2: Some(5) },
    ];
    for row in rows {
        assert_eq!(relaxed_g2(row.stored, row.cost), row.g2, "{}", row.name);
    }
}

/// When a corner's angle is asked, the pathfinder shall immediately answer obtuse exactly when the squares of its two
/// sides sum under the square of the third, in integer cells. [IsObtuseTurn 0x00A4BAA0: 0x00A4BAF9]
#[test]
fn a_corner_is_obtuse_when_its_sides_squares_sum_under_the_thirds() {
    struct Corner {
        name: &'static str,
        points: [(i32, i32); 3],
        obtuse: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Corner { name: "4 + 9 under 25", points: [(0, 0), (2, 0), (5, 2)], obtuse: true },
        Corner { name: "2 + 5 under 9", points: [(0, 0), (1, 1), (3, 0)], obtuse: true },
        Corner { name: "acute", points: [(0, 0), (4, 0), (1, 3)], obtuse: false },
        Corner { name: "acute at a diagonal", points: [(0, 0), (3, 3), (0, 5)], obtuse: false },
        Corner { name: "a right angle is not, the compare strict", points: [(0, 0), (3, 0), (3, 4)], obtuse: false },
        Corner { name: "a right angle at a diagonal", points: [(0, 0), (2, 2), (4, 0)], obtuse: false },
        Corner { name: "the corner on its first end", points: [(1, 1), (1, 1), (6, 4)], obtuse: false },
        Corner { name: "the corner on its last end", points: [(1, 1), (6, 4), (6, 4)], obtuse: false },
        Corner { name: "three points on one cell", points: [(3, 3), (3, 3), (3, 3)], obtuse: false },
        Corner { name: "straight on", points: [(0, 0), (3, 0), (7, 0)], obtuse: true },
        Corner { name: "straight on along the diagonal", points: [(0, 0), (2, 2), (5, 5)], obtuse: true },
        Corner { name: "turning back short of the start", points: [(0, 0), (5, 0), (2, 0)], obtuse: false },
        Corner { name: "turning back past the start", points: [(0, 0), (5, 0), (-2, 0)], obtuse: false },
    ];
    for row in rows {
        let [p1, p2, p3] = row.points;
        assert_eq!(corner_is_obtuse(p1, p2, p3), row.obtuse, "{}", row.name);
        assert_eq!(
            corner_is_obtuse(p3, p2, p1),
            row.obtuse,
            "{}: the ends swapped",
            row.name
        );
        let neg = |p: (i32, i32)| (-p.0, -p.1);
        assert_eq!(
            corner_is_obtuse(neg(p1), neg(p2), neg(p3)),
            row.obtuse,
            "{}: mirrored",
            row.name
        );
        let shift = |p: (i32, i32)| (p.0 - 40, p.1 - 17);
        assert_eq!(
            corner_is_obtuse(shift(p1), shift(p2), shift(p3)),
            row.obtuse,
            "{}: shifted",
            row.name
        );
    }
}

/// When a search slice is set up, the pathfinder shall take a mover as wide only when 0.6 of its personal space is over
/// the area's cell size, 0.5 m for an area with no grid or one of no columns or rows. [MovementPath::Step 0x00A62640:
/// 0x00A626A3; StepPath 0x00A467A0: 0x00A467DB; GetCellSize 0x00A46980: 0x00A4699A, 0x00A469A0, 0x00A469A2,
/// 0x00A469A8]
#[test]
fn a_mover_is_wide_when_its_stamp_radius_is_over_the_areas_cell() {
    struct Width {
        name: &'static str,
        personal_space: f32,
        wide: bool,
    }

    struct Cell {
        name: &'static str,
        grid: Option<(i32, i32, f32)>,
        cell: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Cell { name: "no grid", grid: None, cell: 0.5 },
        Cell { name: "no columns", grid: Some((0, 10, 2.0)), cell: 0.5 },
        Cell { name: "negative columns", grid: Some((-1, 10, 2.0)), cell: 0.5 },
        Cell { name: "no rows", grid: Some((10, 0, 2.0)), cell: 0.5 },
        Cell { name: "negative rows", grid: Some((10, -1, 2.0)), cell: 0.5 },
        Cell { name: "one cell of 2 m", grid: Some((1, 1, 2.0)), cell: 2.0 },
        Cell { name: "cells of a quarter metre", grid: Some((10, 10, 0.25)), cell: 0.25 },
    ];
    for row in rows {
        let g = row.grid.map(|(columns, rows, cell)| sized_grid(columns, rows, cell));
        assert_eq!(get_cell_size(g.as_ref()), row.cell, "{}", row.name);
    }
    let m = Mover {
        size: 1.0,
        ..Mover::default()
    };
    let radius = 0.6;
    assert!(!m.is_wide(radius), "a radius equal to the cell is not wide");
    assert!(!m.is_wide(radius + 0.01));
    assert!(m.is_wide(radius - 0.01));
    assert!(
        m.is_wide(get_cell_size(Some(&sized_grid(0, 0, 2.0)))),
        "wide against 0.5 m on an empty grid"
    );
    assert!(
        !m.is_wide(get_cell_size(Some(&sized_grid(10, 10, 2.0)))),
        "narrow under a 2 m cell"
    );
    #[rustfmt::skip]
    let widths = [
        Width { name: "a bear, PersonalSpace 1.0", personal_space: 1.0, wide: true },
        Width { name: "0.45", personal_space: 0.45, wide: false },
        Width { name: "a human, PersonalSpace 0.35", personal_space: 0.35, wide: false },
        Width { name: "0.83: a radius of 0.498", personal_space: 0.83, wide: false },
        Width { name: "0.84: a radius of 0.504", personal_space: 0.84, wide: true },
    ];
    for row in widths {
        let m = Mover {
            size: row.personal_space,
            ..Mover::default()
        };
        assert_eq!(m.is_wide(0.5), row.wide, "{}: against 0.5 m", row.name);
    }
}

/// When a stamp's record is sized, the walk grid shall immediately answer one bit a cell of a square of ceil(2r / cell)
/// cells, in whole bytes, and -1 with no grid or one of no columns or rows. [internal; GetStampRecordSize 0x00A468F0:
/// 0x00A4690A, 0x00A46910, 0x00A46950-0x00A46979]
#[test]
fn a_stamp_record_is_a_bit_a_cell_of_its_square_in_whole_bytes() {
    struct Record {
        name: &'static str,
        grid: Option<(i32, i32, f32)>,
        radius: f32,
        bytes: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Record { name: "no grid", grid: None, radius: 1.0, bytes: -1 },
        Record { name: "no columns", grid: Some((0, 10, 0.5)), radius: 1.0, bytes: -1 },
        Record { name: "negative columns", grid: Some((-1, 10, 0.5)), radius: 1.0, bytes: -1 },
        Record { name: "no rows", grid: Some((10, 0, 0.5)), radius: 1.0, bytes: -1 },
        Record { name: "negative rows", grid: Some((10, -1, 0.5)), radius: 1.0, bytes: -1 },
        Record { name: "side 4 exactly: 16 bits", grid: Some((10, 10, 0.5)), radius: 1.0, bytes: 2 },
        Record { name: "side ceil 4.04 = 5: 25 bits", grid: Some((10, 10, 0.5)), radius: 1.01, bytes: 4 },
        Record { name: "a human's radius and margin: side 5", grid: Some((10, 10, 0.5)), radius: 0.6 * 0.35 + 1.0, bytes: 4 },
        Record { name: "side 3: 9 bits", grid: Some((10, 10, 1.0)), radius: 1.5, bytes: 2 },
        Record { name: "side 2: 4 bits", grid: Some((10, 10, 1.0)), radius: 1.0, bytes: 1 },
        Record { name: "side 8: 64 bits exactly", grid: Some((10, 10, 1.0)), radius: 4.0, bytes: 8 },
        Record { name: "no radius", grid: Some((10, 10, 0.5)), radius: 0.0, bytes: 0 },
    ];
    for row in rows {
        let g = row.grid.map(|(columns, rows, cell)| sized_grid(columns, rows, cell));
        assert_eq!(get_stamp_record_size(g.as_ref(), row.radius), row.bytes, "{}", row.name);
    }
}
