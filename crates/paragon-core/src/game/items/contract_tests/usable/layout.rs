//! The equipment layout a creature takes from its table when it is loaded: the slots it has, and whether it may switch
//! weapon sets.

use super::*;
use crate::game::items::can_use::{available_slots, equipment_layout};

/// A row of `equipmentlayout`: its Tag and the cells of Layout, EnableWeaponSets and AvailableEquipmentSlots (none for
/// a cell the row lacks).
struct Cells {
    tag: &'static str,
    layout: Option<i32>,
    sets: Option<i32>,
    slots: Option<i32>,
}

const fn cells(tag: &'static str, layout: Option<i32>, sets: Option<i32>, slots: Option<i32>) -> Cells {
    Cells {
        tag,
        layout,
        sets,
        slots,
    }
}

const WITH_DOG: [Cells; 2] = [
    cells("DEFAULT", Some(1), Some(1), Some(0x3FF7)),
    cells(DOG, Some(2), Some(0), Some(8)),
];
const LAST_STANDS: [Cells; 4] = [
    cells("DEFAULT", Some(1), Some(1), Some(7)),
    cells("dog", Some(2), Some(0), Some(8)),
    cells("other", Some(9), Some(1), Some(9)),
    cells("dog", Some(3), Some(1), Some(4)),
];
const LAYOUT_ALONE: [Cells; 1] = [cells("DEFAULT", Some(6), None, None)];
const SETS_OFF: [Cells; 1] = [cells("DEFAULT", None, Some(0), None)];
const SETS_ON: [Cells; 1] = [cells("DEFAULT", None, Some(2), None)];
const SETS_NEGATIVE: [Cells; 1] = [cells("DEFAULT", None, Some(-1), None)];
const SLOTS_NONE: [Cells; 1] = [cells("DEFAULT", None, None, Some(0))];
const SLOTS_A_HOUNDS: [Cells; 1] = [cells("DEFAULT", None, None, Some(0xC_2000))];
const SLOTS_ALL: [Cells; 1] = [cells("DEFAULT", None, None, Some(-1))];

/// What the creature has after the load.
struct Got {
    layout: u32,
    sets: bool,
    slots: i32,
}

const fn got(layout: u32, sets: bool, slots: i32) -> Got {
    Got { layout, sets, slots }
}

/// The values the creature's constructor leaves (`CCCreature` 0x006BA20D, 0x006BA221, 0x006BA6EE).
const CONSTRUCTED: Got = got(0, true, -1);

/// A table, the creature's tag, and what the creature has.
struct Loaded {
    case: &'static str,
    table: Option<&'static [Cells]>,
    tag: &'static str,
    has: Got,
}

const fn loaded(case: &'static str, table: Option<&'static [Cells]>, tag: &'static str, has: Got) -> Loaded {
    Loaded { case, table, tag, has }
}

/// The first row of [`WITH_DOG`]: what any creature gets.
const FIRST_ROW: Got = got(1, true, 0x3FF7);
/// A creature no row names, and the dog the second row names.
const PERSON: &str = "gen00fl_alistair";
const DOG: &str = "gen00fl_dog";

const LOADED: [Loaded; 15] = [
    loaded("no table", None, DOG, CONSTRUCTED),
    loaded("row 0, anyone", Some(&WITH_DOG), PERSON, FIRST_ROW),
    loaded("row 0, no tag", Some(&WITH_DOG), "", FIRST_ROW),
    loaded("an exact tag", Some(&WITH_DOG), DOG, got(2, false, 8)),
    loaded("another case", Some(&WITH_DOG), "GEN00FL_DOG", FIRST_ROW),
    loaded("part of a tag", Some(&WITH_DOG), "gen00fl_do", FIRST_ROW),
    loaded("the last row stands", Some(&LAST_STANDS), "dog", got(3, true, 4)),
    loaded("another tag", Some(&LAST_STANDS), "other", got(9, true, 9)),
    loaded("the Layout cell", Some(&LAYOUT_ALONE), "x", got(6, true, -1)),
    loaded("sets off by 0", Some(&SETS_OFF), "x", got(0, false, -1)),
    loaded("sets on by 2", Some(&SETS_ON), "x", got(0, true, -1)),
    loaded("sets on by minus 1", Some(&SETS_NEGATIVE), "x", got(0, true, -1)),
    loaded("no slots", Some(&SLOTS_NONE), "x", got(0, true, 0)),
    loaded("a hound's slots", Some(&SLOTS_A_HOUNDS), "x", got(0, true, 0xC_2000)),
    loaded("all slots as stored", Some(&SLOTS_ALL), "x", got(0, true, -1)),
];

/// When a creature is loaded, a row of equipmentlayout without a Tag cell shall be a row of the empty tag: it gives its
/// cells to a creature whose tag is empty, and to no other past row 0. [`CCCreature::LoadEquipmentLayout` 0x006A3EB0:
/// the empty string made at 0x006A3F1A, the read into it at 0x006A3F39, then the compare with the creature's tag]
#[test]
fn a_row_without_a_tag_answers_a_creature_with_an_empty_tag() {
    let mut d = Sheets::default();
    d.rows.insert(EQUIPMENT_LAYOUT, vec![10, 11]);
    d.strings.insert((EQUIPMENT_LAYOUT, "Tag", 10), "DEFAULT".into());
    d.ints.insert((EQUIPMENT_LAYOUT, "Layout", 10), 1);
    // Row 11 has no Tag cell.
    d.ints.insert((EQUIPMENT_LAYOUT, "Layout", 11), 5);
    assert_eq!(equipment_layout(&d, "").layout, 5, "the empty tag");
    assert_eq!(equipment_layout(&d, PERSON).layout, 1, "another tag");
}

/// When a creature is loaded, the creature shall take its layout cells from the last row of equipmentlayout that is row
/// 0 or has its tag, else the constructor's. [`CCCreature::LoadEquipmentLayout` 0x006A3EB0 at 0x006A3EF9, 0x006A3F46,
/// 0x006A3F4F, 0x006A3F9F, 0x006A3FBF]
#[test]
fn a_creature_takes_its_layout_from_the_last_row_of_its_tag() {
    for Loaded { case, table, tag, has } in LOADED {
        let mut d = Sheets::default();
        if let Some(rows) = table {
            // The row ids are the index plus 10, so a lookup by index in place of the id finds nothing.
            let ids: Vec<i32> = (10..10 + rows.len() as i32).collect();
            for (&row, cells) in ids.iter().zip(rows) {
                for (column, cell) in [
                    ("Layout", cells.layout),
                    ("EnableWeaponSets", cells.sets),
                    ("AvailableEquipmentSlots", cells.slots),
                ] {
                    if let Some(value) = cell {
                        d.ints.insert((EQUIPMENT_LAYOUT, column, row), value);
                    }
                }
                d.strings.insert((EQUIPMENT_LAYOUT, "Tag", row), cells.tag.into());
            }
            d.rows.insert(EQUIPMENT_LAYOUT, ids);
        }
        let l = equipment_layout(&d, tag);
        assert_eq!(
            (l.layout, l.can_switch_weapon_sets, l.available_slots),
            (has.layout, has.sets, has.slots),
            "{case}"
        );
        assert_eq!(
            available_slots(&d, tag),
            has.slots,
            "{case}: the slots the can-use rule reads"
        );
    }
}
