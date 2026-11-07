//! Contracts of an area's creatures as a saved game brings them back (`CCArea::ReadFromSave` 0x006882C0), through core's
//! public API alone (#438).

use paragon_core::area_index::CreatureSelection;
use paragon_core::area_rules::names;

/// `CCArea::ReadCreatureList` (0x00683820): the area's minimum importance comes from the graphics detail
/// (ClientOptions +0x4F0, `VideoOptions.GraphicsDetailLevel`, default 3), not the difficulty. A save made at 1, the
/// Korcari Wilds' with its importance-1 squirrels, keeps them at the default detail and drops them at a low one, reading no
/// file either way.
#[test]
fn read_creature_list_0x00683820_keeps_a_saves_detail_creatures_at_high_graphics_detail() {
    let default_detail = CreatureSelection::of(3, Some(Some(1)));
    assert!(default_detail.keeps_saved(Some(1)) && default_detail.keeps_saved(Some(0)));
    assert!(
        default_detail.file.is_none(),
        "a save made at 1 reads none of the file's creatures"
    );
    let low = CreatureSelection::of(1, Some(Some(1)));
    assert!(!low.keeps_saved(Some(1)) && low.keeps_saved(Some(0)) && low.file.is_none());
}

/// `CCArea::ReadCreatureList` (0x00683820): a new area makes its importance-1 creatures only at detail 2 or more; a save made
/// at 0 loaded at a high detail keeps its own and takes only the importance-1 ones from the file, so none is made twice; a
/// save with no minimum keeps everything it holds.
#[test]
fn read_creature_list_0x00683820_never_makes_a_saved_creature_twice() {
    let (low, high) = (CreatureSelection::of(1, None), CreatureSelection::of(2, None));
    assert!(low.makes_from_file(Some(0)) && !low.makes_from_file(Some(1)));
    assert!(high.makes_from_file(Some(0)) && high.makes_from_file(Some(1)));
    assert!(
        !high.makes_from_file(None),
        "a file's creature with no importance is not made"
    );
    let up = CreatureSelection::of(3, Some(Some(0)));
    assert!(up.keeps_saved(Some(0)) && !up.keeps_saved(Some(1)) && up.keeps_saved(None));
    assert!(up.makes_from_file(Some(1)) && !up.makes_from_file(Some(0)));
    assert!(CreatureSelection::of(1, Some(Some(0))).file.is_none());
    let old = CreatureSelection::of(1, Some(None));
    assert!(old.keeps_saved(Some(1)) && old.file.is_none() && old.area_min == -1);
}

/// `CCObject::LoadFromStruct` (0x00698ED0, 0x00699366-0x0069939D): a saved object's tag is the save's, and where the save
/// wrote none, its saved TemplateResRef; no tag from the area's file ever stands in.
#[test]
fn load_from_struct_0x00698ed0_tags_an_untagged_saved_object_by_its_template() {
    assert_eq!(names("pre200cr_wolf", "").1, "pre200cr_wolf");
    assert_eq!(names("pre200cr_wolf", "pre200cr_wolf_t12").1, "pre200cr_wolf_t12");
}
