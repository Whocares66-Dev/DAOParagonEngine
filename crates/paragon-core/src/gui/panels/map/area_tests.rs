use super::*;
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

/// CCArea::Load (0x0068B1B0) takes the MMI's 0xC42 and 0xC43 corners and 0xC41 texture fractions.
/// Even a missing field keeps the load on this path. Only the placeholder DDS is probed.
#[test]
fn mmi_fields_and_placeholder_choose_the_map_without_reading_layout_bounds() {
    let full = info(&COORDS, &LOWER_LEFT, &UPPER_RIGHT);
    for (mmi, corners, size) in [
        (full, (-8.0, 32.0, 256.0, 249.0), (0.75, 0.5)),
        (info(&COORDS, &[], &UPPER_RIGHT), (0.0, 0.0, 256.0, 249.0), (0.75, 0.5)),
        (info(&COORDS, &LOWER_LEFT, &[]), (-8.0, 32.0, 0.0, 0.0), (0.75, 0.5)),
        (
            info(&[], &LOWER_LEFT, &UPPER_RIGHT),
            (-8.0, 32.0, 256.0, 249.0),
            (1.0, 1.0),
        ),
    ] {
        for (has, texture) in [(true, "lvl_a_mmap_ph"), (false, "lvl_a_mmap")] {
            let asked = Cell::new(false);
            let m = area_load_minimap(
                "Lvl_A",
                "area01",
                Some(mmi),
                |name| {
                    assert_eq!(name, "lvl_a_mmap_ph.dds");
                    assert!(!asked.replace(true));
                    has
                },
                || panic!("an MMI bypasses the layout bounds"),
            )
            .unwrap();
            assert!(asked.get());
            assert_eq!((m.left, m.bottom, m.right, m.top), corners, "{mmi:?}");
            assert_eq!((m.width, m.height), size, "{mmi:?}");
            assert_eq!(m.texture, texture);
            assert!(m.resref.is_empty());
        }
    }
}

/// Without an MMI, CCArea::Load (0x0068B94E..0x0068BA91) uses the full layout and sets Area.ResRef
/// from the 32-byte CResRef (0x00A29F40). Only its first six characters name the minimap.
#[test]
fn missing_mmi_uses_layout_bounds_and_the_area_resref() {
    for (area, resref, texture) in [
        ("area01", "area01", "minimap_area01"),
        ("den02ar_market", "den02ar_market", "minimap_den02a"),
        ("Den02AR_Market", "den02ar_market", "minimap_den02a"),
        ("ab", "ab", "minimap_ab"),
        (
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ12345678901",
            "abcdefghijklmnopqrstuvwxyz123456",
            "minimap_abcdef",
        ),
    ] {
        let m = area_load_minimap(
            "lvl",
            area,
            None,
            |_| panic!("no placeholder without an MMI"),
            || Some((1.0, 2.0, 3.0, 4.0)),
        )
        .unwrap();
        assert_eq!((m.left, m.bottom, m.right, m.top), (1.0, 2.0, 3.0, 4.0));
        assert_eq!((m.width, m.height), (1.0, 1.0));
        assert_eq!(m.texture, texture);
        assert_eq!(m.resref, resref);
    }
}

/// The movies read the load's attributes through the tree: `Area.ResRef` and `Area.Minimap` are the map's own.
#[test]
fn load_0x0068b1b0_the_tree_answers_the_resref_and_picture() {
    let mut t = crate::gui::tree::Tree::default();
    t.mapview.map = area_load_minimap("lvl", "area01", None, |_| true, || Some((1.0, 2.0, 3.0, 4.0))).unwrap();
    assert_eq!(t.get("Area.ResRef").as_deref(), Some("area01"));
    assert_eq!(t.get("Area.Minimap").as_deref(), Some("minimap_area01"));
}
