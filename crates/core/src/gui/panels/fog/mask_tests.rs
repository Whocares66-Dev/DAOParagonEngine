use super::super::grid::tests::forest;
use super::*;
use crate::math::Vec3;

#[test]
fn the_picture_shows_where_the_mask_is() {
    let mut mask = vec![0u8; MASK * MASK * 4];
    for px in mask.chunks_mut(4).take(MASK * MASK / 2) {
        px[3] = 255;
    }
    // A 2 by 2 opaque white picture: the mask's upper half keeps its upper row.
    let out = compose(&mask, &[255; 16], 2, 2, 2, 2);
    assert_eq!([out[3], out[7], out[11], out[15]], [255, 255, 0, 0]);
}
/// 0x007C9E24: the mask is repainted from the filled bits: stamped all over after explored, clear after unexplored.
#[test]
fn the_mask_follows_the_fill() {
    // 1800 m: 300 by 300 cells under a 256 pixel mask, each stamp 12.8 pixels on a side.
    let mut g = Grid::new(0.0, 0.0, 1800.0, 1800.0);
    assert!(g.mark_position(900.0, 900.0));
    g.set_all(true);
    let mask = g.mask(&[255; 16], 4, 4, &mut Randoms::default());
    assert!(mask.chunks(4).all(|p| p[3] == 255));
    g.set_all(false);
    assert!(
        g.mask(&[255; 16], 4, 4, &mut Randoms::default())
            .iter()
            .all(|b| *b == 0)
    );
}

#[test]
fn the_stamp_angle_is_the_crts() {
    // srand(0): the generator's first draw is 38, the CRT's known value after srand(0) (seed 0x269EC3 >> 16 = 38).
    assert_eq!(stamp_angle(0.0, 0.0, &mut Randoms::default()), 38);
    // Whole degrees, 0 to 359, wherever the place.
    for i in -20..=20 {
        for j in -20..=20 {
            assert!(stamp_angle(i as f32 / 20.0, j as f32 / 20.0, &mut Randoms::default()) < 360);
        }
    }
}

/// `MinimapRefreshOperation::Execute` (0x007C9C60) stamps the explored cells x outer and y inner (0x007C9C9E,
/// 0x007C9CAC), and each stamp reseeds the process's CRT stream (`srand` at 0x0072F08B) and draws it once (`rand`
/// at 0x0072F099): the world's stream after the mask is the last stamp's, the explored cell of the greatest x and
/// of those the greatest y, whatever was drawn before, and a brush with no picture is stamped all the same.
#[test]
fn the_mask_leaves_the_crt_stream_at_its_last_stamps_draw() {
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    g.mark_position(15.0, 120.0);
    g.mark_position(60.0, 18.0);
    let (high_row, high_column) = (g.cell(15.0, 120.0), g.cell(60.0, 18.0));
    assert!(
        high_row.0 < high_column.0 && high_row.1 > high_column.1,
        "the later column has the lower row"
    );
    let mut random = Randoms::default();
    random.crt_rand();
    random.crt_rand();
    g.mask(&[255; 16], 4, 4, &mut random);
    let (x, y) = g.cell_to_clip(high_column);
    let mut want = Randoms::default();
    stamp_angle(x, y, &mut want);
    assert_eq!(
        random, want,
        "the last stamp is the later column's, not the higher row's"
    );
    let mut bare = Randoms::default();
    assert!(g.mask(&[], 0, 0, &mut bare).iter().all(|b| *b == 0));
    assert_eq!(bare, want, "stamped with no picture");
    let mut none = Randoms::default();
    none.crt_rand();
    let before = none;
    Grid::new(0.0, 0.0, 180.0, 180.0).mask(&[255; 16], 4, 4, &mut none);
    assert_eq!(none, before, "no explored cell, no stamp");
}

/// 0x0072F077-0x0072F08B: srand is given the float's bits, not the float truncated to an integer.
#[test]
fn the_seed_is_the_bits_of_x_times_10_plus_y() {
    // 0.25 * 10 - 0.5 = 2.0, bits 0x40000000: 0x40269EC3 >> 16 & 0x7FFF = 0x4026 = 16422, % 360 = 222; srand(2)
    // would draw 45.
    assert_eq!(stamp_angle(0.25, -0.5, &mut Randoms::default()), 222);
    // 0.1 * 10 = 1.0, bits 0x3F800000: 0x41A69EC3 >> 16 = 16806, % 360 = 246; srand(1) would draw 41.
    assert_eq!(stamp_angle(0.1, 0.0, &mut Randoms::default()), 246);
}

/// The seed is set on every call: a place's angle is always its own, and places whose x * 10 + y are the same float
/// share it.
#[test]
fn a_place_always_gets_the_same_angle() {
    assert_eq!(
        stamp_angle(0.3, 0.7, &mut Randoms::default()),
        stamp_angle(0.3, 0.7, &mut Randoms::default())
    );
    assert_eq!(
        stamp_angle(0.1, 0.0, &mut Randoms::default()),
        stamp_angle(0.0, 1.0, &mut Randoms::default())
    );
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    g.mark_position(90.0, 90.0);
    g.mark_position(30.0, 120.0);
    assert_eq!(
        g.mask(&[255; 16], 4, 4, &mut Randoms::default()),
        g.mask(&[255; 16], 4, 4, &mut Randoms::default())
    );
}

/// 0x004EE200 called with (angle, 0, 0): a yaw about +z, degrees turned to radians by the exe's factor, no pitch or
/// roll.
#[test]
fn the_turn_is_a_yaw_of_the_angle_in_the_exes_degrees() {
    let a = stamp_angle(0.25, -0.5, &mut Randoms::default());
    let turn = stamp_turn(0.25, -0.5, &mut Randoms::default());
    assert_eq!(turn, Quat::from_yaw_pitch_roll(a as f32, 0.0, 0.0));
    assert_eq!(
        turn,
        Quat::from_rotation_z(crate::math::angle::degrees_to_radians(a as f32))
    );
    let r = f64::from(crate::math::angle::degrees_to_radians(a as f32));
    let Vec3 { x, y, z } = turn.rotate(Vec3::new(1.0, 0.0, 0.0));
    assert!((f64::from(x) - r.cos()).abs() < 1e-6 && (f64::from(y) - r.sin()).abs() < 1e-6 && z.abs() < 1e-6);
}

fn close(a: f32, b: f64) -> bool {
    (f64::from(a) - b).abs() < 1e-6
}

/// 0x0072F0B7 then 0x0072F0D4: the matrix's x row is (cos, -sin) and its y row (sin, cos) of the place's angle.
#[test]
fn the_brush_matrix_turns_counter_clockwise_by_the_stamp_angle() {
    // The place (0, 0) turns by 38 degrees, the place (1, 0) (seed bits of 10.0, 0x41200000: the draw 15558) by 78.
    for (place, degrees) in [([0.0, 0.0], 38.0_f32), ([1.0, 0.0], 78.0)] {
        assert_eq!(stamp_angle(place[0], place[1], &mut Randoms::default()) as f32, degrees);
        let (sin, cos) = f64::from(crate::math::angle::degrees_to_radians(degrees)).sin_cos();
        let [[m00, m01, _], [m10, m11, _]] = stamp_brush(place, 1.0, &mut Randoms::default());
        assert!(close(m00, cos) && close(m01, -sin), "{m00} {m01}");
        assert!(close(m10, sin) && close(m11, cos), "{m10} {m11}");
    }
}

/// 0x0072F05A and 0x0072F067: the one float at GUIMap+0xC4 scales x and y alike, so each axis of the quad is that
/// long.
#[test]
fn the_brush_matrix_is_scaled_alike_on_both_axes() {
    let one = stamp_brush([0.25, -0.5], 1.0, &mut Randoms::default());
    let third = stamp_brush([0.25, -0.5], 0.3, &mut Randoms::default());
    for row in 0..2 {
        for col in 0..2 {
            assert!(close(third[row][col], f64::from(one[row][col]) * f64::from(0.3_f32)));
        }
    }
    let [[m00, m01, _], [m10, m11, _]] = third;
    assert!(close(m00.hypot(m10), f64::from(0.3_f32)) && close(m01.hypot(m11), f64::from(0.3_f32)));
    // No turn is lost to the scale: the columns stay at right angles.
    assert!(close(m00 * m01 + m10 * m11, 0.0));
}

/// 0x0072F0C7: the place is the matrix's translation as it was given, whatever the scale and the turn.
#[test]
fn the_brush_matrix_is_centred_on_its_place() {
    let [[_, _, tx], [_, _, ty]] = stamp_brush([0.25, -0.5], 0.3, &mut Randoms::default());
    assert_eq!((tx, ty), (0.25, -0.5));
    let place = [-1.0 / 3.0, 0.7];
    let [[_, _, tx], [_, _, ty]] = stamp_brush(place, 2.0, &mut Randoms::default());
    assert_eq!([tx, ty], place);
}

/// The quad turns counter-clockwise in clip space (y up): the brush's right side lands at (cos a, sin a) from the
/// centre, which on the mask (y down) is up and to the right for a = 38.
#[test]
fn the_stamp_turns_counter_clockwise_on_the_map() {
    // A 180 m wide map: the quad is 180 / 180 clip units, 128 pixels, on a side; the cell at (90, 90) is centred at
    // clip (0, 0), pixel (128, 128), and its angle is 38.
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    g.mark_position(90.0, 90.0);
    assert_eq!(stamp_angle(0.0, 0.0, &mut Randoms::default()), 38);
    // Opaque only in the brush's two rightmost columns of 8.
    let brush: Vec<u8> = (0..64).map(|i| if i % 8 >= 6 { 255 } else { 0 }).collect();
    let mask = g.mask(&brush, 8, 8, &mut Randoms::default());
    let a = f64::from(crate::math::angle::degrees_to_radians(38.0));
    let at = |angle: f64| {
        let (x, y) = (128.0 + 0.4 * 128.0 * angle.cos(), 128.0 - 0.4 * 128.0 * angle.sin());
        mask[(y.round() as usize * MASK + x.round() as usize) * 4 + 3]
    };
    assert_eq!(at(a), 255);
    // Turned the other way, or the far side: clear.
    assert_eq!(at(-a), 0);
    assert_eq!(at(a + std::f64::consts::PI), 0);
}

/// 0x004D3E30 with the scale (s, s, 0) and the place as the translation: the quad is square on the mask whatever
/// the rectangle's height, side 180 / width clip units, centred on the place.
#[test]
fn the_stamp_is_square_and_centred_on_its_place() {
    // 180 by 90 m: the quad is 128 pixels on a side for both axes; its area stays 128 * 128 whatever its turn.
    let mut g = Grid::new(0.0, 0.0, 180.0, 90.0);
    g.mark_position(90.0, 45.0);
    let mask = g.mask(&[255; 16], 4, 4, &mut Randoms::default());
    let lit: Vec<(f64, f64)> = (0..MASK * MASK)
        .filter(|i| mask[i * 4 + 3] == 255)
        .map(|i| ((i % MASK) as f64, (i / MASK) as f64))
        .collect();
    let area = lit.len() as f64;
    assert!((area - 128.0 * 128.0).abs() < 128.0 * 128.0 * 0.03, "{area}");
    // The cell (15, 8) of 30 by 15: clip (0, 16 / 15 - 1), pixel (128, (1 - 1 / 15) / 2 * 256).
    let (cx, cy) = (
        lit.iter().map(|p| p.0).sum::<f64>() / area,
        lit.iter().map(|p| p.1).sum::<f64>() / area,
    );
    assert!(
        (cx - 128.0).abs() < 1.0 && (cy - (1.0 - 1.0 / 15.0) / 2.0 * 256.0).abs() < 1.0,
        "{cx} {cy}"
    );
}

/// Clip y grows with the row: a cell high on the map is stamped high on the mask (y down), none of it low.
#[test]
fn a_higher_row_is_higher_on_the_mask() {
    // 1800 m wide: 300 by 300 cells, the quad 12.8 pixels on a side. (900, 1500) is the cell (150, 250): clip (0,
    // 2/3), pixel (128, 256 / 6).
    let mut g = Grid::new(0.0, 0.0, 1800.0, 1800.0);
    assert!(g.mark_position(900.0, 1500.0));
    assert!(g.cell_to_clip((150, 250)).1 > g.cell_to_clip((150, 249)).1);
    let mask = g.mask(&[255; 16], 4, 4, &mut Randoms::default());
    assert_eq!(mask[(42 * MASK + 128) * 4 + 3], 255);
    assert_eq!(mask[(213 * MASK + 128) * 4 + 3], 0);
}

/// The mask's alpha where a point of the brush quad (in its own units, y up) lands, for the one stamp of a 180 m
/// wide map explored at (90, 90): clip (0, 0), pixel (128, 128), 128 pixels on a side, turned by 38 degrees.
fn stamped(brush: &[u8], w: usize, h: usize, (qx, qy): (f64, f64)) -> u8 {
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    g.mark_position(90.0, 90.0);
    let mask = g.mask(brush, w, h, &mut Randoms::default());
    let (sin, cos) = f64::from(crate::math::angle::degrees_to_radians(
        stamp_angle(0.0, 0.0, &mut Randoms::default()) as f32,
    ))
    .sin_cos();
    let (ox, oy) = (128.0 * (qx * cos - qy * sin), 128.0 * (qx * sin + qy * cos));
    let (x, y) = ((128.0 + ox).round() as usize, (128.0 - oy).round() as usize);
    mask[(y * MASK + x) * 4 + 3]
}

/// 0x0072F6E6-0x0072F710: the target is 256 by 256 and cleared as it is made; `BeginMaskRender` (0x0072F110) with
/// clear true (0x007C9C80) clears it to (0, 0, 0, 0) (0x0072F168-0x0072F18E) before any stamp, so a map with
/// nothing explored has an all zero mask whatever the brush.
#[test]
fn the_mask_is_256_square_and_starts_clear() {
    assert_eq!(MASK, 256);
    let g = Grid::new(0.0, 0.0, 180.0, 180.0);
    let mask = g.mask(&[255; 16], 4, 4, &mut Randoms::default());
    assert_eq!(mask.len(), 256 * 256 * 4);
    assert!(mask.iter().all(|b| *b == 0));
}

/// The quad's corners are at -0.5 and 0.5 (0x00AE7100, 0x00AE7104): a whole opaque brush covers the square and no
/// more.
#[test]
fn the_quad_is_a_unit_square_about_its_place() {
    let full = [255; 64];
    assert_eq!(stamped(&full, 8, 8, (0.45, 0.45)), 255);
    assert_eq!(stamped(&full, 8, 8, (-0.45, -0.45)), 255);
    assert_eq!(stamped(&full, 8, 8, (0.55, 0.0)), 0);
    assert_eq!(stamped(&full, 8, 8, (0.0, -0.55)), 0);
}

/// v = y + 0.5: the brush's first rows lie along the quad's -y edge, its last along +y.
#[test]
fn the_brushs_first_row_is_the_quads_bottom_edge() {
    let top_rows: Vec<u8> = (0..64).map(|i| if i / 8 < 2 { 255 } else { 0 }).collect();
    assert_eq!(stamped(&top_rows, 8, 8, (0.0, -0.4)), 255);
    assert_eq!(stamped(&top_rows, 8, 8, (0.0, 0.4)), 0);
}

/// u = x + 0.5: the brush's first columns lie along the quad's -x edge, not mirrored.
#[test]
fn the_brushs_first_column_is_the_quads_left_edge() {
    let left_columns: Vec<u8> = (0..64).map(|i| if i % 8 < 2 { 255 } else { 0 }).collect();
    assert_eq!(stamped(&left_columns, 8, 8, (-0.4, 0.0)), 255);
    assert_eq!(stamped(&left_columns, 8, 8, (0.4, 0.0)), 0);
}

/// Texture (0.5, 0.5) is the quad's origin: the brush's middle lands on the stamp's place.
#[test]
fn the_brushs_middle_lands_on_the_place() {
    let middle: Vec<u8> = (0..64)
        .map(|i| {
            if (3..5).contains(&(i % 8)) && (3..5).contains(&(i / 8)) {
                255
            } else {
                0
            }
        })
        .collect();
    assert_eq!(stamped(&middle, 8, 8, (0.0, 0.0)), 255);
    assert_eq!(stamped(&middle, 8, 8, (0.3, 0.3)), 0);
    assert_eq!(stamped(&middle, 8, 8, (-0.3, -0.3)), 0);
}

/// The vertices are white (0xFFFFFFFF): a brush texel's alpha reaches the mask as it is.
#[test]
fn the_brushs_alpha_is_stamped_unscaled() {
    assert_eq!(stamped(&[77; 16], 4, 4, (0.0, 0.0)), 77);
    assert_eq!(stamped(&[200; 16], 4, 4, (0.2, -0.3)), 200);
}

/// No brush, no stamp: the mask stays clear whatever is explored.
#[test]
fn nothing_is_stamped_without_a_brush() {
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    g.mark_position(90.0, 90.0);
    assert!(g.mask(&[], 0, 0, &mut Randoms::default()).iter().all(|b| *b == 0));
}

/// Each set cell is drawn once, overlapping stamps keeping the larger alpha: two half-alpha stamps that overlap
/// stay half.
#[test]
fn overlapping_stamps_keep_the_larger_alpha() {
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    g.mark_position(90.0, 90.0);
    g.mark_position(96.0, 90.0);
    let mask = g.mask(&[128; 16], 4, 4, &mut Randoms::default());
    assert!(mask.chunks(4).all(|p| p[3] == 0 || p[3] == 128));
    assert_eq!(mask[(128 * MASK + 130) * 4 + 3], 128);
}

/// The lit pixels of a mask, as (x, y).
fn lit(mask: &[u8]) -> Vec<(f64, f64)> {
    (0..MASK * MASK)
        .filter(|i| mask[i * 4 + 3] != 0)
        .map(|i| ((i % MASK) as f64, (i / MASK) as f64))
        .collect()
}

/// 0x007C9CBF-0x007C9CC6: a cell is stamped only when IsCellExplored (0x007C9A00) says so; every lit pixel lies
/// within the one explored cell's stamp.
#[test]
fn only_explored_cells_are_stamped() {
    // 360 m wide: 60 by 60 cells, the quad 64 pixels on a side. (180, 180) is the cell (30, 30), pixel (128, 128).
    let mut g = Grid::new(0.0, 0.0, 360.0, 360.0);
    assert!(g.mark_position(180.0, 180.0));
    let mask = g.mask(&[255; 16], 4, 4, &mut Randoms::default());
    let lit = lit(&mask);
    assert!(!lit.is_empty());
    let reach = 64.0 * std::f64::consts::SQRT_2 / 2.0 + 1.0;
    assert!(lit.iter().all(|(x, y)| (x - 128.0).hypot(y - 128.0) <= reach));
    // The unexplored cell (10, 10), pixel (42.7, 213.3), is not stamped.
    assert_eq!(mask[(213 * MASK + 43) * 4 + 3], 0);
}

/// 0x007C9C6D-0x007C9C78: the brush scale the operation holds (`ExploredAreaMap::RequestMaskRepaint` 0x007C9D70,
/// stored at 0x007C9DB9: RADIUS over the width, doubled twice and widened) sizes every stamp: a quad of RADIUS /
/// width * 2 * 2 * 1.25 clip units, half that of the mask's side.
#[test]
fn the_stamp_is_sized_by_the_brush_scale_of_the_width() {
    for width in [180.0_f32, 360.0] {
        let mut g = Grid::new(0.0, 0.0, width, width);
        assert!(g.mark_position(width / 2.0, width / 2.0));
        let side = f64::from(RADIUS) / f64::from(width)
            * BRUSH_DOUBLE
            * BRUSH_DOUBLE
            * BRUSH_SPREAD
            * (MASK as f64 / CLIP_SCALE);
        let area = lit(&g.mask(&[255; 16], 4, 4, &mut Randoms::default())).len() as f64;
        assert!(
            (area - side * side).abs() < side * side * 0.03,
            "{width}: {area} against {}",
            side * side
        );
    }
}

/// `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) takes the brush scale from the width alone (+8 less +0,
/// 0x007C9D8E-0x007C9D91): rectangles 360 m wide give the same stamp whatever their height or place, one 180 m wide
/// another.
#[test]
fn request_mask_repaint_0x007c9d70_the_scale_is_the_widths_alone() {
    // Each place below is the cell (30, k) whose corner is the rectangle's centre, clip (0, 0), so the turn is the
    // same.
    let stamp = |left: f32, bottom: f32, right: f32, top: f32| {
        let mut g = Grid::new(left, bottom, right, top);
        assert!(g.mark_position((left + right) / 2.0, (bottom + top) / 2.0));
        assert_eq!(g.cell_to_clip((30, g.h as i64 / 2)), (0.0, 0.0));
        g.mask(&[255; 16], 4, 4, &mut Randoms::default())
    };
    let short = stamp(0.0, 0.0, 360.0, 180.0);
    assert!(short.chunks(4).any(|p| p[3] != 0));
    assert_eq!(stamp(0.0, 0.0, 360.0, 720.0), short);
    assert_eq!(stamp(-500.0, 40.0, -140.0, 400.0), short);
    // Half the width, twice the scale: a larger stamp at the same place.
    let narrow = {
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        assert!(g.mark_position(90.0, 90.0));
        g.mask(&[255; 16], 4, 4, &mut Randoms::default())
    };
    let lit = |m: &[u8]| m.chunks(4).filter(|p| p[3] != 0).count();
    assert!(lit(&narrow) > 3 * lit(&short));
}

/// 0x007C9C9E-0x007C9D06: both indices run from 0 to below the grid's counts, so the first cell and the last are
/// stamped.
#[test]
fn the_first_and_last_cells_are_stamped() {
    // 1800 m: 300 by 300 cells, the quad 12.8 pixels on a side. The cell (0, 0) is at pixel (0, 256), the cell
    // (299, 299) at (254.1, 0.9).
    let mut first = Grid::new(0.0, 0.0, 1800.0, 1800.0);
    assert!(first.mark_position(0.0, 0.0));
    let mut last = Grid::new(0.0, 0.0, 1800.0, 1800.0);
    assert!(last.mark_position(1794.0, 1794.0));
    assert!(last.is_set((299, 299)));
    let mut both = last.clone();
    assert!(both.mark_position(0.0, 0.0));
    let (low, high) = ((254 * MASK + 2) * 4 + 3, (MASK + 254) * 4 + 3);
    let (first, last, both) = (
        first.mask(&[255; 16], 4, 4, &mut Randoms::default()),
        last.mask(&[255; 16], 4, 4, &mut Randoms::default()),
        both.mask(&[255; 16], 4, 4, &mut Randoms::default()),
    );
    assert_eq!((first[low], first[high]), (255, 0));
    assert_eq!((last[low], last[high]), (0, 255));
    assert_eq!((both[low], both[high]), (255, 255));
}

/// The MAX blend the stamps are drawn with: two stamps together are, pixel by pixel, the larger of each drawn
/// alone, whichever cell is visited first.
#[test]
fn two_stamps_are_the_larger_of_each_alone() {
    let brush: Vec<u8> = (0..64).map(|i| (i * 4) as u8).collect();
    // 180 m wide: the cells (15, 15) and (16, 15) overlap by most of their 128 pixels.
    let one = |x: f32| {
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        assert!(g.mark_position(x, 90.0));
        g.mask(&brush, 8, 8, &mut Randoms::default())
    };
    let (a, b) = (one(90.0), one(96.0));
    let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
    assert!(g.mark_position(96.0, 90.0));
    assert!(g.mark_position(90.0, 90.0));
    let both = g.mask(&brush, 8, 8, &mut Randoms::default());
    assert!(a.iter().zip(&b).any(|(x, y)| *x != 0 && *y != 0 && x != y));
    for i in 0..MASK * MASK {
        assert_eq!(both[i * 4 + 3], a[i * 4 + 3].max(b[i * 4 + 3]), "pixel {i}");
    }
}

/// `BeginMaskRender` (0x0072F110) sets the viewport made by 0x0072F5D0, (0, 0, 256, 256) (0x0072F1A1): clip -1 to 1
/// spans the whole mask, so a stamp at clip (0, 0) is centred on pixel (128, 128) and one at clip (0.5, 0.5) on
/// (192, 64).
#[test]
fn begin_mask_render_0x0072f110_the_viewport_spans_the_whole_mask() {
    // 360 m wide: the cell (30, 30) has its corner at (180, 180), clip (0, 0); the cell (45, 45) at (270, 270),
    // clip (0.5, 0.5).
    let at = |x: f32| {
        let mut g = Grid::new(0.0, 0.0, 360.0, 360.0);
        assert!(g.mark_position(x, x));
        g.mask(&[255; 16], 4, 4, &mut Randoms::default())
    };
    let (middle, quarter) = (at(180.0), at(270.0));
    assert_eq!(middle[(128 * MASK + 128) * 4 + 3], 255);
    assert_eq!(quarter[(64 * MASK + 192) * 4 + 3], 255);
    assert_eq!(middle[(64 * MASK + 192) * 4 + 3], 0);
    assert_eq!(quarter[(128 * MASK + 128) * 4 + 3], 0);
}

/// `BeginMaskRender` (0x0072F110) with clear false, as 0x007C9840 passes to add one stamp, skips the clear
/// (0x0072F166): what was drawn stays, so one more explored cell only raises the mask, never lowers a pixel.
#[test]
fn begin_mask_render_0x0072f110_without_clear_keeps_what_was_drawn() {
    let brush: Vec<u8> = (0..64).map(|i| (i * 4) as u8).collect();
    let mut g = Grid::new(0.0, 0.0, 360.0, 360.0);
    assert!(g.mark_position(180.0, 180.0));
    let before = g.mask(&brush, 8, 8, &mut Randoms::default());
    assert!(g.mark_position(270.0, 270.0));
    let after = g.mask(&brush, 8, 8, &mut Randoms::default());
    for i in 0..MASK * MASK {
        assert!(after[i * 4 + 3] >= before[i * 4 + 3], "pixel {i}");
    }
    assert!((0..MASK * MASK).any(|i| before[i * 4 + 3] != 0 && after[i * 4 + 3] == before[i * 4 + 3]));
    assert!((0..MASK * MASK).any(|i| after[i * 4 + 3] > before[i * 4 + 3]));
}

#[test]
fn the_mask_is_clear_where_nothing_was_explored_and_filled_at_a_cell() {
    let mut g = forest();
    assert!(
        g.mask(&[255; 16], 4, 4, &mut Randoms::default())
            .iter()
            .all(|b| *b == 0)
    );
    g.mark_position(100.0, 100.0);
    let mask = g.mask(&[255; 16], 4, 4, &mut Randoms::default());
    assert!(mask.chunks(4).any(|p| p[3] == 255));
    assert!(mask.chunks(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));
    // The corner of the world, far from the one cell, stays clear.
    assert_eq!(mask[3], 0);
}
