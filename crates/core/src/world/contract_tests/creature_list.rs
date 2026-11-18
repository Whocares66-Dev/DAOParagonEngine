//! An area's creatures as its load reads them: which the area's file adds and which a save keeps, by the creatures'
//! importance and the graphics detail, in what order, and the names a placed object takes.

use super::*;
use crate::world::area_index::{CreatureSelection, importance_filter_matches};

/// The saved creatures of a test, by name and importance (none: no field).
const SAVED: [(&str, Option<i32>); 3] = [("s0", Some(0)), ("s1", Some(1)), ("sn", None)];
/// The area file's creatures of a test.
const FILE: [(&str, Option<i32>); 5] = [
    ("f0", Some(0)),
    ("f1", Some(1)),
    ("f2", Some(2)),
    ("fm", Some(-1)),
    ("fn", None),
];

/// A row of an area's read: the graphics detail, the save's AreaMinImportance (none for a new area; `Some(None)` a save
/// without the field), the creatures the area then holds and its minimum importance after.
struct Read {
    name: &'static str,
    detail: i32,
    saved: Option<Option<i32>>,
    holds: &'static [&'static str],
    area_min: i32,
}

/// When an area's creatures are read, the area shall immediately hold, in this order, the save's creatures its filter
/// keeps, then the file's creatures its filter makes. [`CCArea::ReadCreatureList` 0x00683820: the minimum at
/// 0x0068389C-0x006838B2, the save's marker 0x00683938-0x00683989, the saved loop 0x006839B0 and 0x00683A24, the file's
/// loop 0x00683B30 and 0x00683B7F, 0x00683B9A-0x00683BA1]
#[test]
fn an_area_holds_the_saves_kept_creatures_then_the_files_made_ones() {
    #[rustfmt::skip]
    let rows = [
        Read { name: "new, detail 0", detail: 0, saved: None, holds: &["f0"], area_min: 0 },
        Read { name: "new, detail 1", detail: 1, saved: None, holds: &["f0"], area_min: 0 },
        Read { name: "new, detail 2", detail: 2, saved: None, holds: &["f0", "f1"], area_min: 1 },
        Read { name: "new, detail 3", detail: 3, saved: None, holds: &["f0", "f1"], area_min: 1 },
        Read { name: "a save without the field keeps all", detail: 1, saved: Some(None), holds: &["s0", "s1", "sn"], area_min: -1 },
        Read { name: "a save at -1 keeps all", detail: 3, saved: Some(Some(-1)), holds: &["s0", "s1", "sn"], area_min: -1 },
        Read { name: "a save at 1, high detail", detail: 3, saved: Some(Some(1)), holds: &["s0", "s1", "sn"], area_min: 1 },
        Read { name: "a save at 1, low detail drops importance 1", detail: 1, saved: Some(Some(1)), holds: &["s0", "sn"], area_min: 0 },
        Read { name: "a save at 0, high detail adds the file's importance 1", detail: 3, saved: Some(Some(0)), holds: &["s0", "sn", "f1"], area_min: 1 },
        Read { name: "a save at 0, low detail reads no file", detail: 1, saved: Some(Some(0)), holds: &["s0", "sn"], area_min: 0 },
        Read { name: "a save at 2 keeps none with importance, reads the file anew", detail: 1, saved: Some(Some(2)), holds: &["sn", "f0"], area_min: 0 },
        Read { name: "a save at -2, high detail", detail: 3, saved: Some(Some(-2)), holds: &["sn", "f0", "f1"], area_min: 1 },
    ];
    for row in rows {
        let selection = CreatureSelection::of(row.detail, row.saved);
        let saved: &[(&str, Option<i32>)] = if row.saved.is_some() { &SAVED } else { &[] };
        let holds: Vec<&str> = selection
            .choose(saved.iter().copied(), FILE, |c| c.1)
            .into_iter()
            .map(|c| c.0)
            .collect();
        assert_eq!(holds, row.holds, "{}", row.name);
        assert_eq!(selection.area_min, row.area_min, "{}", row.name);
    }
}

/// When an importance is filtered, the area shall immediately pass only 0 or 1 under minimum 1 mode 0, 1 under minimum
/// 1 mode 1, and 0 under minimum 0 mode 0. [`ImportanceFilterMatches` 0x0067A170]
#[test]
fn the_importance_filter_passes_by_the_minimum_and_the_mode() {
    let passes: [(i32, i32, i32); 4] = [(0, 1, 0), (1, 1, 0), (1, 1, 1), (0, 0, 0)];
    for importance in [-1, 0, 1, 2, i32::MIN, i32::MAX] {
        for area_min in [-1, 0, 1, 2, i32::MAX] {
            for mode in [-1, 0, 1, 2, i32::MAX] {
                assert_eq!(
                    importance_filter_matches(importance, area_min, mode),
                    passes.contains(&(importance, area_min, mode)),
                    "importance {importance}, minimum {area_min}, mode {mode}"
                );
            }
        }
    }
}

/// If a saved creature's id is one the world already holds (a party member), then the area shall never make it again.
/// [`CCArea::ReadCreatureList` 0x00683820: `GetCreatureById` at 0x006839FC, `JNZ` 0x00683A03]
#[test]
fn a_saved_creature_the_world_holds_is_not_made_again() {
    let (mut w, a) = world();
    let member = creature(&mut w, a, "alistair", Vec3::ZERO);
    assert!(!crate::world::area_index::saved_creature_is_made(&w, member));
    assert!(crate::world::area_index::saved_creature_is_made(&w, member + 1000));
}

/// When an area places an object, the area shall immediately give it its template and its tag, each standing for the other
/// where it has none, so a saved object with no tag is tagged by its template. [`CCObject::LoadFromStruct` 0x00698ED0:
/// 0x00699366-0x0069939D]
#[test]
fn a_placed_objects_template_and_tag_stand_for_each_other() {
    struct Names {
        template: &'static str,
        tag: &'static str,
        made: (&'static str, &'static str),
    }
    let rows = [
        Names {
            template: "",
            tag: "wp",
            made: ("wp", "wp"),
        },
        Names {
            template: "utc",
            tag: "",
            made: ("utc", "utc"),
        },
        Names {
            template: "utc",
            tag: "tag",
            made: ("utc", "tag"),
        },
        Names {
            template: "pre200cr_wolf",
            tag: "pre200cr_wolf_t12",
            made: ("pre200cr_wolf", "pre200cr_wolf_t12"),
        },
    ];
    for row in rows {
        let (template, tag) = crate::world::area::names(row.template, row.tag);
        assert_eq!(
            (template.as_str(), tag.as_str()),
            row.made,
            "{} {}",
            row.template,
            row.tag
        );
    }
}
