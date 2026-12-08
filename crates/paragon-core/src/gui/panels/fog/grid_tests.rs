use super::*;
use crate::gui::panels::fog::SEEN;

/// West Brecilian Forest's rectangle (dev/FEASIBILITY.md): 264 by 217 m, 44 by 36 cells.
pub(in crate::gui::panels::fog) fn forest() -> Grid {
    Grid::new(-8.2475, 32.0926, 255.8165, 249.1079)
}

/// The area load's grid (0x0068BB75 to 0x0068BDC0): the session's bits before the save's, taken only where they
/// are the grid's size; a linked area's bits OR-ed in, its tag matched without case; none over an empty rectangle.
#[test]
fn the_area_loads_grid_takes_the_kept_bits_and_ors_in_the_linked_areas() {
    let map = AreaMap {
        left: -8.2475,
        bottom: 32.0926,
        right: 255.8165,
        top: 249.1079,
        ..Default::default()
    };
    let size = forest().bytes().len();
    let bits = |byte: u8| vec![byte; size];
    let mut w = crate::world::World::default();
    // The save's areas by tag without case, as the app's save tree keys them (`SaveTree::area`, lower case).
    let saved = |tag: &str| match tag.to_ascii_lowercase().as_str() {
        "a" => Some(bits(0x10)),
        "b" => Some(bits(0x02)),
        _ => None,
    };
    let grid = |w: &crate::world::World, tag: &str| Grid::of_area(w, saved, tag, &map).expect("a rectangle");
    assert_eq!(
        grid(&w, "a").bytes(),
        bits(0x10),
        "the save's, with none kept this session"
    );
    w.interface_mut().explored.insert("a".into(), bits(0x01));
    assert_eq!(grid(&w, "a").bytes(), bits(0x01), "the session's before the save's");
    w.interface_mut().explored.insert("a".into(), vec![0xFF; size + 1]);
    assert_eq!(
        grid(&w, "a").bytes(),
        forest().bytes(),
        "bits not the grid's size are not taken"
    );
    w.interface_mut().explored.insert("a".into(), bits(0x01));
    w.interface_mut().minimap_links.push(("B".into(), "A".into()));
    assert_eq!(grid(&w, "a").bytes(), bits(0x03), "the linked area's OR-ed in");
    let empty = AreaMap::default();
    assert_eq!(Grid::of_area(&w, saved, "a", &empty), None, "an empty rectangle");
}

#[test]
fn the_grid_is_in_whole_cells_of_6_m() {
    let g = forest();
    assert_eq!((g.w, g.h), (44, 36));
    assert_eq!(g.bytes().len(), 44 * 36 / 8 + 1);
}

/// 0x007C9D3C then 0x007C9D60: the place's cell by WorldToCell is the one bit set.
#[test]
fn marking_a_place_sets_its_cells_bit_alone() {
    // 60 by 30 m: 10 by 5 cells. (30, 12) is the cell (5, 2).
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    assert!(g.is_set((5, 2)));
    assert_eq!(g.count(), 1);
}

/// 0x007C9D45-0x007C9D51: a place in the last cell marked is skipped, even when that cell's bit was cleared since.
#[test]
fn the_last_cell_is_not_marked_again_though_cleared() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    g.set_all(false);
    // (31, 13) is the cell (5, 2) too.
    assert!(!g.mark_position(31.0, 13.0));
    assert!(!g.is_set((5, 2)));
    assert_eq!(g.count(), 0);
}

/// 0x007C9D4C, 0x007C9D51: a cell is new when its column or its row differs.
#[test]
fn a_new_row_or_a_new_column_is_a_new_cell() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    // The same column, the next row: the cell (5, 3).
    assert!(g.mark_position(30.0, 18.0));
    assert!(g.is_set((5, 3)));
    // The same row, the next column: the cell (6, 3).
    assert!(g.mark_position(36.0, 18.0));
    assert!(g.is_set((6, 3)));
    assert_eq!(g.count(), 3);
}

/// 0x007C9D57, 0x007C9D5D: only the one last cell is kept, so coming back to a cell after another marks it again.
#[test]
fn only_the_last_cell_is_remembered() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    assert!(g.mark_position(42.0, 12.0));
    g.set_all(false);
    assert!(g.mark_position(30.0, 12.0));
    assert!(g.is_set((5, 2)));
    assert_eq!(g.count(), 1);
}

/// 0x007C9D57-0x007C9D60: a cell outside the grid sets nothing but becomes the last cell.
#[test]
fn a_cell_outside_the_grid_becomes_the_last_one() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    g.set_all(false);
    // (60, 12) is the cell (10, 2), past the last column: nothing set.
    assert!(!g.mark_position(60.0, 12.0));
    assert_eq!(g.count(), 0);
    // The cell (5, 2) is no longer the last: marked again.
    assert!(g.mark_position(30.0, 12.0));
    assert!(g.is_set((5, 2)));
    // A place in the outside cell after an inside one: still nothing set.
    assert!(!g.mark_position(1000.0, 12.0));
    assert_eq!(g.count(), 1);
}

/// 0x007C9589-0x007C959B: a fresh grid's last cell is (-1, -1) (`MapExploredGrid::Init` 0x007C9594, 0x007C959B),
/// which no place reaches, so the cell (0, 0) is marked first, at any rectangle.
#[test]
fn the_first_place_is_marked_even_at_cell_0() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(0.0, 0.0));
    assert!(g.is_set((0, 0)));
    // A place far before the rectangle, kept to the cell (0, 0) by WorldToCell: the same cell, skipped.
    let mut h = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(h.mark_position(-100.0, -100.0));
    assert!(h.is_set((0, 0)));
    h.set_all(false);
    assert!(!h.mark_position(0.0, 0.0));
    assert_eq!(h.count(), 0);
}

/// 0x007C9E0D-0x007C9E1A: explored fills all W * H / 8 + 1 bytes with 0xFF, the last byte's spare bits too.
#[test]
fn filling_explored_sets_every_byte_and_cell() {
    // 60 by 30 m: 10 by 5 cells, 51 bits in 7 bytes.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    g.set_all(true);
    assert_eq!(g.bytes(), &[0xFF; 7]);
    assert_eq!(g.count(), 7 * 8);
    assert!((0..10).all(|x| (0..5).all(|y| g.is_set((x, y)))));
}

/// 0x007C9E10: a zero flag fills every byte with 0.
#[test]
fn filling_unexplored_clears_every_byte() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    g.set_all(true);
    g.set_all(false);
    assert_eq!(g.bytes(), &[0; 7]);
    assert_eq!(g.count(), 0);
    assert!(!(0..10).any(|x| (0..5).any(|y| g.is_set((x, y)))));
}

/// 0x007C9E1A: a memset, so whatever the grid held is replaced, not OR-ed into.
#[test]
fn the_fill_replaces_the_bits() {
    let mixed = [0xA5, 0x01, 0, 0x80, 0x3C, 0, 0x04];
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.load(&mixed));
    g.set_all(false);
    assert_eq!(g.bytes(), &[0; 7]);
    assert!(g.load(&mixed));
    g.set_all(true);
    assert_eq!(g.bytes(), &[0xFF; 7]);
}

/// Only the bits (+0x10) are written: the last cell marked stays, so MarkPosition (0x007C9D20) still skips it
/// after.
#[test]
fn the_fill_keeps_the_last_marked_cell() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    g.set_all(false);
    assert!(!g.mark_position(30.0, 12.0));
    assert!(!g.is_set((5, 2)));
    // Another cell is marked as ever.
    assert!(g.mark_position(36.0, 12.0));
    assert!(g.is_set((6, 2)));
}

/// 0x007C9700: a cell's lower left corner, 2 * (x / W) - 1 on each axis: (0, 0) is (-1, -1), half way is 0.
#[test]
fn a_cell_maps_to_its_lower_left_corner_in_clip_units() {
    // 60 by 60 m: 10 by 10 cells.
    let g = Grid::new(0.0, 0.0, 60.0, 60.0);
    assert_eq!(g.cell_to_clip((0, 0)), (-1.0, -1.0));
    assert_eq!(g.cell_to_clip((5, 5)), (0.0, 0.0));
    assert_eq!(g.cell_to_clip((5, 0)), (0.0, -1.0));
}

/// 0x007C970A, 0x007C9712: x over the width, y over the height.
#[test]
fn each_axis_is_over_its_own_cell_count() {
    // 60 by 30 m: 10 by 5 cells.
    let g = Grid::new(0.0, 0.0, 60.0, 30.0);
    let (x, y) = g.cell_to_clip((2, 2));
    assert!((x - -0.6).abs() < 1e-6, "{x}");
    assert!((y - -0.2).abs() < 1e-6, "{y}");
}

/// 0x007C970D then 0x007C9728: the fraction is a float before it is doubled less one, and the result a float again.
/// 1 of 3 cells: f32(1/3) is 0x3EAAAAAB, so 2 * it - 1 is 0xBEAAAAAA, not -1/3 rounded once (0xBEAAAAAB). Its bits
/// are the seed.
#[test]
fn the_fraction_is_rounded_to_a_float_before_it_is_doubled() {
    // 18 by 30 m: 3 by 5 cells.
    let g = Grid::new(0.0, 0.0, 18.0, 30.0);
    let (x, _) = g.cell_to_clip((1, 0));
    assert_eq!(x.to_bits(), 0xBEAA_AAAA);
    assert_ne!(x, (-1.0_f64 / 3.0) as f32);
}

/// 0x007C96C5-0x007C96CC: a cell's index is y * W + x, row 0 first; (0, 1) follows (W - 1, 0).
#[test]
fn cells_are_numbered_row_by_row_from_the_bottom() {
    // 60 by 30 m: 10 by 5 cells, 51 bits in 7 bytes.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // (0, 6) is the cell (0, 1): index 10, byte 1, bit 2.
    assert!(g.mark_position(0.0, 6.0));
    assert_eq!(g.bytes(), &[0, 0x04, 0, 0, 0, 0, 0]);
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // Index 9, byte 1, bit 1: the cell (9, 0), the last of row 0.
    assert!(g.load(&[0, 0x02, 0, 0, 0, 0, 0]));
    assert!(g.is_set((9, 0)));
    assert!(!g.is_set((0, 1)) && !g.is_set((1, 0)));
}

/// 0x007C96D4-0x007C96DA: a cell's byte is its index over 8.
#[test]
fn eight_cells_share_a_byte() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.load(&[0xFF, 0, 0, 0, 0, 0, 0]));
    assert!((0..8).all(|x| g.is_set((x, 0))));
    assert!(!g.is_set((8, 0)));
    assert_eq!(g.count(), 8);
}

/// 0x007C96DD-0x007C96EB: a cell's bit is its index modulo 8, lowest first.
#[test]
fn the_lowest_bit_is_the_first_cell() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.load(&[0x01, 0, 0, 0, 0, 0, 0]));
    assert!(g.is_set((0, 0)) && !g.is_set((7, 0)));
    assert!(g.load(&[0x80, 0, 0, 0, 0, 0, 0]));
    assert!(g.is_set((7, 0)) && !g.is_set((0, 0)));
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // (42, 0) is the cell (7, 0).
    assert!(g.mark_position(42.0, 0.0));
    assert_eq!(g.bytes()[0], 0x80);
}

/// 0x007C9698, 0x007C969F: a cell with a coordinate below zero is outside, even with every bit set.
#[test]
fn a_cell_below_zero_is_not_in_the_grid() {
    // 60 by 30 m: 10 by 5 cells.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    g.set_all(true);
    assert!(!g.is_set((-1, 0)));
    assert!(!g.is_set((0, -1)));
    assert!(!g.is_set((-1, -1)));
}

/// 0x007C96A4, 0x007C96A9: a cell at or past the width or the height is outside, though its bit index lands on a
/// bit of the grid's own bytes; a place on the right edge marks nothing.
#[test]
fn a_cell_at_the_width_or_height_is_not_in_the_grid() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert_eq!((g.w, g.h), (10, 5));
    // (60, 12) is the cell (10, 2): its index 30 is the cell (0, 3)'s.
    assert!(!g.mark_position(60.0, 12.0));
    assert_eq!(g.count(), 0);
    assert!(!g.is_set((0, 3)));
    g.set_all(true);
    assert!(!g.is_set((10, 0)));
    assert!(!g.is_set((0, 5)));
    assert!(!g.is_set((10, 5)));
}

/// 0x007C96AB: every cell from (0, 0) to (W - 1, H - 1) is inside; the corners mark and read as explored.
#[test]
fn the_corner_cells_are_in_the_grid() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(0.0, 0.0));
    assert!(g.mark_position(54.0, 24.0));
    assert!(g.is_set((0, 0)) && g.is_set((9, 4)));
    assert_eq!(g.count(), 2);
    g.set_all(true);
    assert!((0..10).all(|x| (0..5).all(|y| g.is_set((x, y)))));
}

/// 0x007C9747-0x007C9770: x is over the rectangle's width and W, y over its height and H, each on its own.
#[test]
fn each_axis_of_a_place_is_over_its_own_side_and_count() {
    // 60 by 30 m: 10 by 5 cells. Half way across is cell 5 of 10; half way up, 3 of 5 (2.5 rounded up).
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 0.0));
    assert!(g.is_set((5, 0)));
    assert!(g.mark_position(0.0, 15.0));
    assert!(g.is_set((0, 3)));
    // Both at once: the same cells' columns and rows.
    assert!(g.mark_position(30.0, 15.0));
    assert!(g.is_set((5, 3)));
    assert_eq!(g.count(), 3);
}

/// 0x007C9774-0x007C9786: the fraction times the count plus [`CELL_ROUND`], truncated: the nearest whole cell.
#[test]
fn a_place_goes_to_the_nearest_whole_cell() {
    // 60 by 30 m: 10 by 5 cells of 6 m. 2.9 m is 0.48 of a cell, cell 0; 3.5 m is 0.58, cell 1.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(2.9, 0.0));
    assert!(g.is_set((0, 0)));
    assert!(g.mark_position(3.5, 0.0));
    assert!(g.is_set((1, 0)));
    // 8.9 m is 1.48 cells, still cell 1: nothing new.
    let mut h = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(h.mark_position(8.9, 0.0));
    assert!(h.is_set((1, 0)) && h.count() == 1);
}

/// 0x007C975E: the fraction is stored as a float before it is multiplied by the count. 201326592 m wide is 2^25
/// cells, where a float fraction near 0.75 steps by 2 cells: 150994960 m is 0.75 + 1/(3 * 2^22) of the width,
/// 25165827.17 cells unrounded, but the float fraction is 0.75 + 2^-24, 25165826 cells.
#[test]
fn the_fraction_is_a_float_before_it_is_times_the_count() {
    let mut g = Grid::new(0.0, 0.0, 201_326_592.0, 6.0);
    assert_eq!((g.w, g.h), (1 << 25, 1));
    assert!(g.mark_position(150_994_960.0, 0.0));
    assert!(g.is_set((25_165_826, 0)));
    assert!(!g.is_set((25_165_827, 0)));
    assert_eq!(g.count(), 1);
}

/// 0x007C978B-0x007C9795, 0x007C97C5-0x007C97CF: a cell below 0 is 0, so a place left of or below the rectangle
/// marks the first column or row.
#[test]
fn a_place_before_the_rectangle_is_cell_0() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(-100.0, 12.0));
    assert!(g.is_set((0, 2)));
    assert!(g.mark_position(12.0, -100.0));
    assert!(g.is_set((2, 0)));
    assert!(g.mark_position(-100.0, -100.0));
    assert!(g.is_set((0, 0)));
    assert_eq!(g.count(), 3);
}

/// 0x007C9797-0x007C97A9, 0x007C97D1-0x007C97EE: a cell is at most W (H), one past the last; a place in the last
/// half cell or past the far edges marks nothing.
#[test]
fn a_place_at_or_past_the_far_edge_is_cell_w_or_h() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // 56 m is 9.33 cells: the last column.
    assert!(g.mark_position(56.0, 0.0));
    assert!(g.is_set((9, 0)));
    // 57.5 m is 9.58 cells, cell 10; 1000 m is cell 10 too, kept there.
    assert!(!g.mark_position(57.5, 0.0));
    assert!(!g.mark_position(1000.0, 6.0));
    assert!(!g.mark_position(0.0, 1000.0));
    assert_eq!(g.count(), 1);
}

/// `_ftol2_sse` (0x008E3505, `CVTTSD2SI`): a sum past the int range is 0x80000000, which the lower limit makes 0,
/// so a place that far past the right edge marks the first column, not nothing.
#[test]
fn a_place_too_far_for_an_int_is_cell_0() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // 1e9 m is 1.7e8 cells, in range: cell 10, outside.
    assert!(!g.mark_position(1.0e9, 0.0));
    assert_eq!(g.count(), 0);
    // 3e10 m is 5e9 cells, past 2^31: cell 0.
    assert!(g.mark_position(3.0e10, 0.0));
    assert!(g.is_set((0, 0)));
    // The same on y: (12, 3e10) is the cell (2, 0).
    assert!(g.mark_position(12.0, 3.0e10));
    assert!(g.is_set((2, 0)));
    assert!(g.mark_position(3.0e10, 12.0));
    assert!(g.is_set((0, 2)));
    assert_eq!(g.count(), 3);
}

/// 0x007C981B-0x007C9836: a cell's place is its lower left corner, min + side * i / n.
#[test]
fn a_cells_place_is_its_lower_left_corner() {
    // 60 by 30 m from (10, 20): 10 by 5 cells of 6 m.
    let g = Grid::new(10.0, 20.0, 70.0, 50.0);
    assert_eq!(g.cell_to_world((0, 0)), (10.0, 20.0));
    assert_eq!(g.cell_to_world((3, 2)), (28.0, 32.0));
    assert_eq!(g.cell_to_world((9, 4)), (64.0, 44.0));
}

/// 0x007C9805-0x007C9817: x is over W and the width, y over H and the height.
#[test]
fn each_axis_of_a_cell_is_over_its_own_count_and_side() {
    // 60 by 30 m: 10 by 5 cells. Row 3 of 5 is 18 m up (3 of 10 would be 9).
    let g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert_eq!(g.cell_to_world((5, 0)), (30.0, 0.0));
    assert_eq!(g.cell_to_world((0, 3)), (0.0, 18.0));
    assert_eq!(g.cell_to_world((5, 3)), (30.0, 18.0));
}

/// 0x007C9817 then 0x007C9828: the cell over the count is a float before it is times the side, and the corner a
/// float. 18 m from -3: 3 cells, and cell 1 is f32(1/3) * 18 - 3 = 3.00000018, stored as the float above 3
/// (0x40400001), not the 3 that 18 / 3 - 3 is.
#[test]
fn the_cells_fraction_is_a_float_before_it_is_times_the_side() {
    let g = Grid::new(-3.0, 0.0, 15.0, 6.0);
    assert_eq!((g.w, g.h), (3, 1));
    let (x, y) = g.cell_to_world((1, 0));
    assert_eq!(x.to_bits(), 0x4040_0001);
    assert_ne!(x, 3.0);
    assert_eq!(y, 0.0);
}

/// No limit between 0x007C9800 and 0x007C983A: cell W (H) is the far edge, and cells outside lie on the same line.
#[test]
fn a_cell_outside_the_grid_has_a_place_past_its_edges() {
    let g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert_eq!(g.cell_to_world((10, 5)), (60.0, 30.0));
    assert_eq!(g.cell_to_world((12, 0)), (72.0, 0.0));
    assert_eq!(g.cell_to_world((-1, -1)), (-6.0, -6.0));
}

/// 0x007C9A50 measures from each set cell's corner (0x007C9800), not its centre.
#[test]
fn nearness_is_measured_from_a_cells_corner() {
    // 60 by 30 m: (30, 12) marks the cell (5, 2), corner (30, 12), centre (33, 15).
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    assert!(g.is_set((5, 2)));
    // 34 m right of the corner (31.1 from the centre): near within SEEN, 34.2 m.
    assert!(!g.no_explored_cell_near(64.0, 12.0));
    // 34.5 m right of the corner, though 31.6 from the centre: not near.
    assert!(g.no_explored_cell_near(64.5, 12.0));
}

/// 0x007C99F6: a cell's bit is ORed into its byte; every other bit stays, and a cell already set changes nothing.
#[test]
fn marking_a_cell_keeps_every_other_bit() {
    // 60 by 30 m: 10 by 5 cells, 51 bits in 7 bytes.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.load(&[0xFF, 0x01, 0xA0, 0, 0, 0, 0x04]));
    // (6, 6) is the cell (1, 1): index 11, byte 1, bit 3.
    assert!(g.mark_position(6.0, 6.0));
    assert_eq!(g.bytes(), &[0xFF, 0x09, 0xA0, 0, 0, 0, 0x04]);
    // (0, 0) is the cell (0, 0), already set: the bytes are as they were.
    assert!(!g.mark_position(0.0, 0.0));
    assert_eq!(g.bytes(), &[0xFF, 0x09, 0xA0, 0, 0, 0, 0x04]);
}

/// 0x007C9A2F-0x007C9A3D: a cell in the grid reads its own bit alone, whatever the rest of its byte holds.
#[test]
fn a_cell_reads_only_its_own_bit() {
    // 60 by 30 m: 10 by 5 cells. Byte 1 holds the indices 8 to 15: (8, 0), (9, 0), then (0, 1) to (5, 1).
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // Every bit of byte 1 but bit 3, the index 11, the cell (1, 1).
    assert!(g.load(&[0, 0xF7, 0, 0, 0, 0, 0]));
    assert!(!g.is_set((1, 1)));
    assert!(g.is_set((0, 1)) && g.is_set((2, 1)) && g.is_set((9, 0)));
    // Only bit 3: the cell (1, 1) alone.
    assert!(g.load(&[0, 0x08, 0, 0, 0, 0, 0]));
    assert!(g.is_set((1, 1)));
    assert!(!g.is_set((0, 1)) && !g.is_set((2, 1)));
}

/// 0x007C9A8E, 0x007C9B44, 0x007C9BA8: true until an explored cell is found near; an unexplored one never counts.
#[test]
fn only_an_explored_cell_is_near() {
    // 60 by 30 m: 10 by 5 cells, none explored: no place has one near.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.no_explored_cell_near(30.0, 12.0));
    assert!(g.no_explored_cell_near(0.0, 0.0));
    // The cell (5, 2), corner (30, 12): near at its corner, though every cell around is unexplored.
    assert!(g.mark_position(30.0, 12.0));
    assert!(!g.no_explored_cell_near(30.0, 12.0));
    assert!(!g.no_explored_cell_near(10.0, 12.0));
}

/// 0x007C9A6B, 0x007C9B6F: the radius is [`SEEN`], the float at 0xC38DF4, whoever asks.
#[test]
fn the_radius_is_seen() {
    // 120 by 60 m: 20 by 10 cells. (30, 12) is the cell (5, 2), corner (30, 12).
    let mut g = Grid::new(0.0, 0.0, 120.0, 60.0);
    assert!(g.mark_position(30.0, 12.0));
    assert_eq!(g.cell_to_world((5, 2)), (30.0, 12.0));
    assert!(!g.no_explored_cell_near(30.0 + SEEN - 0.1, 12.0));
    assert!(g.no_explored_cell_near(30.0 + SEEN + 0.1, 12.0));
    assert!(!g.no_explored_cell_near(30.0, 12.0 + SEEN - 0.1));
    assert!(g.no_explored_cell_near(30.0, 12.0 + SEEN + 0.1));
}

/// 0x007C9B9F-0x007C9BA6: near is strictly below R squared, so a corner exactly [`SEEN`] away is not near.
#[test]
fn a_corner_exactly_the_radius_away_is_not_near() {
    // 60 by 60 m: (0, 0) is the cell (0, 0), corner (0, 0).
    let mut g = Grid::new(0.0, 0.0, 60.0, 60.0);
    assert!(g.mark_position(0.0, 0.0));
    assert!(g.no_explored_cell_near(SEEN, 0.0));
    assert!(g.no_explored_cell_near(0.0, SEEN));
    // The float below the radius: near.
    let under = f32::from_bits(SEEN.to_bits() - 1);
    assert!(!g.no_explored_cell_near(under, 0.0));
    assert!(!g.no_explored_cell_near(0.0, under));
}

/// 0x007C9AD2-0x007C9B06: the cells searched are kept inside the grid, so a place outside the rectangle still finds
/// the explored cells at its edge.
#[test]
fn a_place_outside_the_rectangle_finds_the_edge_cells() {
    // 60 by 30 m: 10 by 5 cells. (0, 0) and (0, 24) are the cells (0, 0) and (0, 4).
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(0.0, 0.0));
    // 11.2 m left of and below the corner (0, 0).
    assert!(!g.no_explored_cell_near(-10.0, -5.0));
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(0.0, 24.0));
    // 20 m above the rectangle, 26.5 m from the corner (0, 24).
    assert!(!g.no_explored_cell_near(5.0, 50.0));
    // Above the rectangle and farther than the radius from the corner: not near.
    assert!(g.no_explored_cell_near(0.0, 24.0 + SEEN + 0.1));
}

/// 0x007C9B67-0x007C9B85: the distance is the flat straight line, dx squared plus dy squared, not each axis alone.
#[test]
fn nearness_is_the_straight_line_in_x_and_y() {
    // 120 by 60 m: (30, 12) is the cell (5, 2), corner (30, 12).
    let mut g = Grid::new(0.0, 0.0, 120.0, 60.0);
    assert!(g.mark_position(30.0, 12.0));
    // 24 m along each axis is 33.9 m: near. 25 m along each is 35.4 m: not, though each axis is under the radius.
    assert!(!g.no_explored_cell_near(54.0, 36.0));
    assert!(g.no_explored_cell_near(55.0, 37.0));
    assert!(g.no_explored_cell_near(5.0, -13.0));
}

/// 0x007C9AF3, 0x007C9B03, 0x007C9B20: a grid with no columns or no rows has no explored cell near any place.
#[test]
fn a_grid_without_cells_has_none_near() {
    // 5 m wide: no column. 5 m high: no row.
    for g in [Grid::new(0.0, 0.0, 5.0, 30.0), Grid::new(0.0, 0.0, 60.0, 5.0)] {
        assert_eq!(g.w * g.h, 0);
        let mut g = g;
        g.set_all(true);
        assert!(g.no_explored_cell_near(0.0, 0.0));
        assert!(g.no_explored_cell_near(2.0, 2.0));
    }
}

/// `ExploredAreaMap::ExploredAreaMap` (0x007C9890) leaves the bits null (0x007C989D, 0x007C98A3), and
/// `CCArea::Load`'s `Init` (0x007C9580) then gives the map W * H / 8 + 1 zero bytes: no cell of a new map is
/// explored.
#[test]
fn a_new_explored_map_has_no_explored_cells() {
    // 60 by 30 m: 10 by 5 cells, 7 bytes.
    let g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert_eq!(g.bytes(), &[0; 7]);
    assert_eq!(g.count(), 0);
    assert!(!g.any());
    assert!((0..10).all(|x| (0..5).all(|y| !g.is_set((x, y)))));
    // No object shows near any place of it on the full map.
    assert!(g.no_explored_cell_near(30.0, 15.0));
}

/// `MapExploredGrid::Init` (0x007C9580): the width is (right - left) / CELL and the height (top - bottom) / CELL,
/// each truncated by `_ftol2` (0x007C95AA-0x007C95C9), wherever the rectangle lies.
#[test]
fn map_explored_grid_init_0x007c9580_counts_whole_cells_truncated() {
    // 63 by 47 m: 10.5 and 7.83 cells.
    let g = Grid::new(0.0, 0.0, 63.0, 47.0);
    assert_eq!((g.w, g.h), (10, 7));
    let moved = Grid::new(-20.0, 5.0, 43.0, 52.0);
    assert_eq!((moved.w, moved.h), (10, 7));
    // Exactly 10 cells across stays 10.
    let whole = Grid::new(0.0, 0.0, 10.0 * CELL as f32, 3.0 * CELL as f32);
    assert_eq!((whole.w, whole.h), (10, 3));
}

/// When a side of the rectangle is a hair under a whole number of cells in double precision but not in single, the
/// grid shall count the whole number: the side and its cells are floats on the game thread's x87.
/// [`MapExploredGrid::Init` 0x007C9580: `FSUBRP` 0x007C95AA, `FDIV` 0x007C95B2 by the double 6.0 at 0xB1B7C0, at
/// single precision]
#[test]
fn map_explored_grid_init_0x007c9580_counts_cells_in_single_precision() {
    // 0.1 to 6.1 m: 6.0 m and 1 cell as floats (6.1f32 - 0.1f32 rounds to 6.0), 5.99999998 m and 0 cells in
    // doubles.
    let (left, right) = (0.1f32, 6.1f32);
    assert!(
        (f64::from(right) - f64::from(left)) / CELL < 1.0,
        "the doubles' count is 0"
    );
    let g = Grid::new(left, 0.0, right, 6.0);
    assert_eq!((g.w, g.h), (1, 1));
}

/// `MapExploredGrid::Init` (0x007C9580): the bits are W * H / 8 + 1 bytes (0x007C95CC-0x007C95D8), all zero (the
/// memset at 0x007C9608): a grid of 64 cells still has a ninth byte.
#[test]
fn map_explored_grid_init_0x007c9580_gives_w_times_h_over_8_plus_one_zero_bytes() {
    // 10 by 7 cells: 70 / 8 + 1 = 9 bytes.
    assert_eq!(Grid::new(0.0, 0.0, 63.0, 47.0).bytes(), &[0; 9]);
    // 8 by 8 cells: 64 / 8 + 1 = 9 bytes, not 8.
    let g = Grid::new(0.0, 0.0, 48.0, 48.0);
    assert_eq!(g.bytes(), &[0; 9]);
    assert_eq!(g.count(), 0);
    // A save of 8 bytes is not the grid's size; one of 9 is.
    let mut kept = g;
    assert!(!kept.load(&[0xFF; 8]));
    assert!(kept.load(&[0; 9]));
}

/// `MapExploredGrid::SetBits` (0x007C9620): bytes as many as the grid's own (+0x14, 0x007C9624) are copied over its
/// bits (0x007C9633), so every cell is as the save has it.
#[test]
fn set_bits_0x007c9620_takes_bytes_of_the_grids_size() {
    // 60 by 30 m: 10 by 5 cells, 7 bytes.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    let saved = [0x01, 0x02, 0, 0, 0, 0, 0x04];
    assert!(g.load(&saved));
    assert_eq!(g.bytes(), &saved);
    // Index 0 is (0, 0) and index 9 (byte 1, bit 1) is (9, 0); byte 6's bit 2, index 50, is past the last row but
    // kept.
    assert!(g.is_set((0, 0)) && g.is_set((9, 0)));
    assert_eq!(g.count(), 3);
}

/// `MapExploredGrid::SetBits` (0x007C9620) is a memcpy (0x007C9633), not an OR: a cell set before the load and
/// clear in the save is clear afterwards.
#[test]
fn set_bits_0x007c9620_replaces_what_was_set() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // (6, 6) is the cell (1, 1).
    assert!(g.mark_position(6.0, 6.0));
    assert!(g.is_set((1, 1)));
    assert!(g.load(&[0x01, 0, 0, 0, 0, 0, 0]));
    assert!(!g.is_set((1, 1)));
    assert_eq!(g.bytes(), &[0x01, 0, 0, 0, 0, 0, 0]);
    assert!(g.load(&[0; 7]));
    assert!(!g.any());
}

/// `MapExploredGrid::OrBits` (0x007C9640): bytes as many as the grid's own (+0x14, 0x007C9648) are OR-ed in byte by
/// byte at the same index (0x007C9660-0x007C9670): a cell explored in either is explored after.
#[test]
fn or_bits_0x007c9640_ors_bytes_of_the_grids_size() {
    // 60 by 30 m: 10 by 5 cells, 7 bytes.
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.load(&[0x01, 0, 0x10, 0, 0, 0, 0]));
    assert!(g.merge(&[0x02, 0x08, 0x10, 0, 0, 0, 0x01]));
    assert_eq!(g.bytes(), &[0x03, 0x08, 0x10, 0, 0, 0, 0x01]);
    // (0, 0) from the grid, (1, 0) and (1, 1) (index 11, byte 1 bit 3) from the bytes.
    assert!(g.is_set((0, 0)) && g.is_set((1, 0)) && g.is_set((1, 1)));
}

/// `MapExploredGrid::OrBits` (0x007C9640) ORs (0x007C9669), never clears: a cell set in the grid and clear in the
/// bytes stays set, so OR-ing all zeros changes nothing.
#[test]
fn or_bits_0x007c9640_keeps_what_was_set() {
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    // (6, 6) is the cell (1, 1).
    assert!(g.mark_position(6.0, 6.0));
    let before = g.bytes().to_vec();
    assert!(g.merge(&[0; 7]));
    assert_eq!(g.bytes(), &before[..]);
    assert!(g.is_set((1, 1)));
}

/// `MapExploredGrid::SetBits` (0x007C9620, the JNZ at 0x007C9627 past the copy) and `OrBits` (0x007C9640, the JNZ
/// at 0x007C964B): bytes of any other count, fewer, more or none, leave the grid as it was.
#[test]
fn set_bits_and_or_bits_of_another_size_change_nothing() {
    for (case, take) in [
        ("SetBits", Grid::load as fn(&mut Grid, &[u8]) -> bool),
        ("OrBits", Grid::merge),
    ] {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(6.0, 6.0));
        let before = g.bytes().to_vec();
        for wrong in [&[][..], &[0xFF; 6][..], &[0xFF; 8][..]] {
            assert!(!take(&mut g, wrong), "{case}");
            assert_eq!(g.bytes(), &before[..], "{case}: {} bytes", wrong.len());
        }
    }
}
/// `MapExploredGrid::Init` (0x007C9580) is called with (left, top, right, bottom) (`CCArea::Load` 0x0068BB48) and
/// keeps left at +0, bottom at +4, right at +8 and top at +0xC (0x007C9587-0x007C95A5): the minimum is (left,
/// bottom), so the cell (0, 0) has its corner at (left, bottom), clip (-1, -1), and the cell (W, H) at (right,
/// top).
#[test]
fn map_explored_grid_init_0x007c9580_measures_from_left_and_bottom() {
    let g = Grid::new(100.0, 200.0, 160.0, 230.0);
    assert_eq!((g.w, g.h), (10, 5));
    assert_eq!(g.cell_to_world((0, 0)), (100.0, 200.0));
    assert_eq!(g.cell_to_clip((0, 0)), (-1.0, -1.0));
    assert_eq!(g.cell_to_world((10, 5)), (160.0, 230.0));
    assert_eq!(g.cell_to_clip((10, 5)), (1.0, 1.0));
}
