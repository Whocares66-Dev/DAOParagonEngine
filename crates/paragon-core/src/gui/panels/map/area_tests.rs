use super::*;
use crate::world::pool::RESREF_LEN;
use std::cell::Cell;

/// A level without a `_mmi.gff` is mapped over its own bounds: the union of its rooms' boxes; a room whose corners
/// lack an x or a y is passed over, and no room leaves no bounds.
#[test]
fn layout_bounds_are_the_union_of_the_rooms_boxes() {
    let rooms: [(&[f32], &[f32]); 3] = [
        (&[0.0, 5.0, 1.0], &[10.0, 20.0, 3.0]),
        (&[-4.0, 8.0], &[6.0, 30.0]),
        (&[-99.0], &[99.0, 99.0]),
    ];
    assert_eq!(super::layout_bounds(rooms), Some((-4.0, 5.0, 10.0, 30.0)));
    assert_eq!(super::layout_bounds(std::iter::empty()), None);
}

const COORDS: [f32; 3] = [0.75, 0.5, 1.0];
const LOWER_LEFT: [f32; 3] = [-8.0, 32.0, 0.0];
const UPPER_RIGHT: [f32; 3] = [256.0, 249.0, 0.0];

fn info<'a>(c: &'a [f32], lo: &'a [f32], hi: &'a [f32]) -> MiniMapInfo<'a> {
    MiniMapInfo {
        texture_coords: c,
        lower_left: lo,
        upper_right: hi,
    }
}

fn with_file(layout: &str, mmi: MiniMapInfo, has: bool) -> AreaMap {
    area_load_minimap(layout, "area01", Some(mmi), |_| has, || Some((1.0, 2.0, 3.0, 4.0))).unwrap()
}

/// 0x0068B6B0 / 0x0068B702, set at 0x0068B788 to 0x0068B7E0: the corners are 0xC42 (left, bottom) and 0xC43
/// (right, top).
#[test]
fn load_0x0068b1b0_takes_the_corners_from_the_mmi() {
    let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), true);
    assert_eq!((m.left, m.bottom, m.right, m.top), (-8.0, 32.0, 256.0, 249.0));
}

/// The FLDZ defaults (0x0068B680, 0x0068B6DE): an absent corner field reads 0, and the file is still taken: the
/// layout's bounds are not asked for.
#[test]
fn load_0x0068b1b0_an_absent_corner_reads_zero() {
    let asked = Cell::new(false);
    let m = area_load_minimap(
        "lvl",
        "area01",
        Some(info(&COORDS, &[], &UPPER_RIGHT)),
        |_| true,
        || {
            asked.set(true);
            Some((1.0, 2.0, 3.0, 4.0))
        },
    )
    .unwrap();
    assert_eq!((m.left, m.bottom), (0.0, 0.0));
    assert_eq!((m.right, m.top), (256.0, 249.0));
    assert!(
        !asked.get(),
        "0x0068B664 jumps to the bounds at 0x0068B94E only without the file"
    );
    let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &[]), true);
    assert_eq!((m.right, m.top), (0.0, 0.0));
}

/// 0x0068B7E8 / 0x0068B804: the part of the picture filled is 0xC41; FLD1 (0x0068B733) where it is absent.
#[test]
fn load_0x0068b1b0_takes_the_texture_coords_or_one() {
    let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), true);
    assert_eq!((m.width, m.height), (0.75, 0.5));
    let m = with_file("lvl", info(&[], &LOWER_LEFT, &UPPER_RIGHT), true);
    assert_eq!((m.width, m.height), (1.0, 1.0));
}

/// 0x0068B822 to 0x0068B8BA: the lowered layout with `_mmap_ph`, asked as `<that>.dds` of the resources.
#[test]
fn load_0x0068b1b0_takes_the_placeholder_picture_where_it_is() {
    let asked = Cell::new(String::new());
    let m = area_load_minimap(
        "Lvl_A",
        "area01",
        Some(info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT)),
        |name| {
            asked.set(name.to_owned());
            name == "lvl_a_mmap_ph.dds"
        },
        || None,
    )
    .unwrap();
    assert_eq!(m.texture, "lvl_a_mmap_ph");
    assert_eq!(asked.take(), "lvl_a_mmap_ph.dds");
}

/// 0x0068B8DF to 0x0068B92C: with no `_mmap_ph.dds`, the lowered layout with `_mmap`, not tested for itself.
#[test]
fn load_0x0068b1b0_falls_back_to_the_mmap_picture() {
    let m = with_file("Lvl_A", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), false);
    assert_eq!(m.texture, "lvl_a_mmap");
}

/// 0x0068B94E to 0x0068B9DB: with no `_mmi.gff` the corners are the layout's bounds, the whole picture filled (the
/// 1s of 0x0068B5EE / 0x0068B605).
#[test]
fn load_0x0068b1b0_without_the_mmi_takes_the_layouts_bounds() {
    let m = area_load_minimap("lvl", "area01", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
    assert_eq!((m.left, m.bottom, m.right, m.top), (1.0, 2.0, 3.0, 4.0));
    assert_eq!((m.width, m.height), (1.0, 1.0));
}

/// 0x0068BA42 to 0x0068BA91: with no `_mmi.gff` the picture is `minimap_` and the resref's first six characters
/// (`Left(6)`); a shorter resref whole.
#[test]
fn load_0x0068b1b0_without_the_mmi_names_minimap_and_six_of_the_resref() {
    let bounds = || Some((1.0, 2.0, 3.0, 4.0));
    let m = area_load_minimap("lvl", "den02ar_market", None, |_| true, bounds).unwrap();
    assert_eq!(m.texture, "minimap_den02a");
    assert_eq!(m.texture.len(), "minimap_".len() + MINIMAP_RESREF_CHARS);
    let m = area_load_minimap("lvl", "ab", None, |_| true, bounds).unwrap();
    assert_eq!(m.texture, "minimap_ab");
}

/// 0x0068B9DD to 0x0068BA14: with no `_mmi.gff`, Area.ResRef (+0x480) is the area's resref, whole.
#[test]
fn load_0x0068b1b0_without_the_mmi_sets_the_resref() {
    let m = area_load_minimap("lvl", "den02ar_market", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
    assert_eq!(m.resref, "den02ar_market");
}

/// The store at 0x0068BA14 is the only one of +0x480, on the path without the file: with the file it stays empty.
#[test]
fn load_0x0068b1b0_with_the_mmi_leaves_the_resref_empty() {
    let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), true);
    assert_eq!(m.resref, "");
    let m = with_file("lvl", info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT), false);
    assert_eq!(m.resref, "");
}

/// `ResRef::ToCString` (0x00A29F40, called at 0x0068B9E3 and 0x0068BA30) gives the CResRef's text: lower case, at
/// most `RESREF_LEN` characters, for the picture's name and for Area.ResRef both.
#[test]
fn load_0x0068b1b0_reads_the_resref_as_a_cresref() {
    let bounds = || Some((1.0, 2.0, 3.0, 4.0));
    let m = area_load_minimap("lvl", "Den02AR_Market", None, |_| true, bounds).unwrap();
    assert_eq!(m.texture, "minimap_den02a");
    assert_eq!(m.resref, "den02ar_market");
    let long = "A".repeat(RESREF_LEN + 5);
    let m = area_load_minimap("lvl", &long, None, |_| true, bounds).unwrap();
    assert_eq!(m.resref, "a".repeat(RESREF_LEN));
}

/// The movies read the load's attributes through the tree: `Area.ResRef` and `Area.Minimap` are the map's own.
#[test]
fn load_0x0068b1b0_the_tree_answers_the_resref_and_picture() {
    let mut t = crate::gui::tree::Tree::default();
    t.mapview.map = area_load_minimap("lvl", "area01", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
    assert_eq!(t.get("Area.ResRef").as_deref(), Some("area01"));
    assert_eq!(t.get("Area.Minimap").as_deref(), Some("minimap_area01"));
}
