use super::*;
use crate::gui::panels::party::{StageEntry, StageMark, StageMarks, sort_and_place_entries};
use crate::math::Vec3;

/// A picker table of the tests: each row's Tag and its AddAnimation, RemoveAnimation, AddSound and RemoveSound
/// (none for a cell that is not there).
type Rows = Vec<(Option<&'static str>, [Option<i32>; 4])>;

/// The entry's values read from the table `name` of `tables`, none where none of them has the name.
fn read_named(table: &str, tag: Option<&str>, tables: &[(&str, &Rows)]) -> Option<EntryRow> {
    let columns = [
        ENTRY_ADD_ANIMATION_COLUMN,
        ENTRY_REMOVE_ANIMATION_COLUMN,
        ENTRY_ADD_SOUND_COLUMN,
        ENTRY_REMOVE_SOUND_COLUMN,
    ];
    read_entry_rows(table, tag, |name| {
        let rows: &Rows = tables.iter().find(|t| t.0 == name)?.1;
        let tags: Vec<Option<String>> = rows.iter().map(|r| r.0.map(str::to_owned)).collect();
        Some((tags, move |row: usize, column: u32| {
            let at = columns.iter().position(|&c| c == column)?;
            rows.get(row)?.1[at]
        }))
    })
}

fn read(tag: Option<&str>, rows: &Rows) -> EntryRow {
    read_named("the_table", tag, &[("the_table", rows)]).unwrap()
}

/// 0x007678A0 and 0x007678D5: the table is the one the module names, `partypicker` (g_partyPickerName 0x00C35E1C,
/// the world's default) until a script names another, and found by that name.
#[test]
fn read_entry_rows_0x00767830_reads_the_table_the_module_names() {
    let stock = picker_rows();
    let other: Rows = vec![(Some("alistair"), [Some(21), Some(22), Some(23), Some(24)])];
    let tables = [
        (crate::world::area::DEFAULT_PARTY_PICKER_NAME, &stock),
        ("my_table", &other),
    ];
    let mut world = World::default();
    assert_eq!(
        read_named(&world.interface().party_picker_table, Some("alistair"), &tables),
        Some(entry([673, 675, 47, 54]))
    );
    world.interface_mut().party_picker_table = "my_table".into();
    assert_eq!(
        read_named(&world.interface().party_picker_table, Some("alistair"), &tables),
        Some(entry([21, 22, 23, 24]))
    );
}

/// The JZ at 0x007678DE: no table of the module's name, and no entry is written, whatever its tag.
#[test]
fn read_entry_rows_0x00767830_writes_nothing_where_no_table_has_the_name() {
    let stock = picker_rows();
    let tables = [("partypicker", &stock)];
    assert_eq!(read_named("no_such_table", Some("alistair"), &tables), None);
    assert_eq!(read_named("no_such_table", None, &tables), None);
    assert_eq!(read_named("", Some("player"), &tables), None);
}

fn entry(v: [i32; 4]) -> EntryRow {
    EntryRow {
        add_animation: v[0],
        remove_animation: v[1],
        add_sound: v[2],
        remove_sound: v[3],
    }
}

fn picker_rows() -> Rows {
    vec![
        (Some("player"), [Some(1), Some(1), Some(0), Some(0)]),
        (Some("alistair"), [Some(673), Some(675), Some(47), Some(54)]),
        (Some("morrigan"), [Some(10), Some(11), Some(12), Some(13)]),
        (Some("alistair"), [Some(90), Some(91), Some(92), Some(93)]),
    ]
}

/// 0x007679B0 to 0x007679E8: the rows walked by index, the first whose Tag is the creature's taken (the second
/// `alistair` row is never reached). `std::operator==` (0x004C0DE0 at 0x007679CD) compares the wide strings
/// exactly: a tag differing only in case is no match. EBP zeroed at 0x00767987 and set only on a match
/// (0x007679E8): no row with the tag, row 0's values; a row without a Tag string is no match either.
#[test]
fn read_entry_rows_0x00767830_takes_the_first_row_with_the_creatures_tag_else_row_0() {
    let rows = picker_rows();
    assert_eq!(read(Some("alistair"), &rows), entry([673, 675, 47, 54]));
    assert_eq!(read(Some("morrigan"), &rows), entry([10, 11, 12, 13]));
    assert_eq!(read(Some("Alistair"), &rows), entry([1, 1, 0, 0]));
    assert_eq!(read(Some("MORRIGAN"), &rows), entry([1, 1, 0, 0]));
    assert_eq!(read(Some("leliana"), &rows), entry([1, 1, 0, 0]));
    let rows: Rows = vec![
        (Some("player"), [Some(5), Some(6), Some(7), Some(8)]),
        (None, [Some(1), Some(2), Some(3), Some(4)]),
    ];
    assert_eq!(read(Some("dog"), &rows), entry([5, 6, 7, 8]));
}

/// No creature for the entry's id (the JZ at 0x00767990): the tag stays the empty string `L""` (0x00767971), which
/// matches a row whose Tag is empty, else row 0.
#[test]
fn read_entry_rows_0x00767830_matches_no_creature_with_the_empty_tag() {
    let rows: Rows = vec![
        (Some("player"), [Some(1), Some(1), Some(0), Some(0)]),
        (Some(""), [Some(20), Some(21), Some(22), Some(23)]),
    ];
    assert_eq!(read(None, &rows), entry([20, 21, 22, 23]));
    assert_eq!(read(None, &picker_rows()), entry([1, 1, 0, 0]));
}

/// 0x007679EF to 0x00767A57: each column into its own field, the hashes the exe pushes, AddAnimation +0x14,
/// RemoveAnimation +0x18, AddSound +0x1C, RemoveSound +0x20. The four reads share one slot ([ESP+0x14]): a failed
/// read writes nothing, so its field takes the value the read before it left.
#[test]
fn read_entry_rows_0x00767830_reads_each_column_into_its_field() {
    assert_eq!(
        (
            ENTRY_TAG_COLUMN,
            ENTRY_ADD_ANIMATION_COLUMN,
            ENTRY_REMOVE_ANIMATION_COLUMN,
            ENTRY_ADD_SOUND_COLUMN,
            ENTRY_REMOVE_SOUND_COLUMN
        ),
        (0x88578372, 0xA1A48550, 0xFCA8F41D, 0x50853E6B, 0xFD7493A7)
    );
    let rows: Rows = vec![(Some("x"), [Some(101), Some(202), Some(303), Some(404)])];
    assert_eq!(read(Some("x"), &rows), entry([101, 202, 303, 404]));
    let rows: Rows = vec![(Some("x"), [Some(673), None, Some(47), None])];
    assert_eq!(read(Some("x"), &rows), entry([673, 673, 47, 47]));
}

/// The rows' Tags are read into one string, made empty for the entry (0x0076795B): a row whose read writes nothing
/// is compared as the string the row before it left, so before any string is written it equals the empty tag of an
/// entry with no creature, and after one it equals nothing the walk has not already refused.
#[test]
fn read_entry_rows_0x00767830_a_row_without_a_tag_is_compared_as_the_string_before_it() {
    let rows: Rows = vec![
        (Some("player"), [Some(1), Some(2), Some(3), Some(4)]),
        (None, [Some(5), Some(6), Some(7), Some(8)]),
        (Some(""), [Some(9), Some(10), Some(11), Some(12)]),
    ];
    // "player" is still in the string at row 1: no match there for the empty tag, which row 2 has.
    assert_eq!(read(None, &rows), entry([9, 10, 11, 12]));
    // Nor does the stale "player" match again: the walk stopped at row 0.
    assert_eq!(read(Some("player"), &rows), entry([1, 2, 3, 4]));
    let rows: Rows = vec![
        (Some("player"), [Some(1), Some(2), Some(3), Some(4)]),
        (None, [Some(5), Some(6), Some(7), Some(8)]),
    ];
    assert_eq!(read(None, &rows), entry([1, 2, 3, 4]));
    // Nothing written yet: the string is the empty one, the tag of an entry with no creature.
    let rows: Rows = vec![
        (None, [Some(1), Some(2), Some(3), Some(4)]),
        (None, [Some(5), Some(6), Some(7), Some(8)]),
    ];
    assert_eq!(read(None, &rows), entry([1, 2, 3, 4]));
    let rows: Rows = vec![
        (Some("player"), [Some(1), Some(2), Some(3), Some(4)]),
        (None, [Some(5), Some(6), Some(7), Some(8)]),
    ];
    assert_eq!(read(Some("dog"), &rows), entry([1, 2, 3, 4]));
    let rows: Rows = vec![
        (None, [Some(1), Some(2), Some(3), Some(4)]),
        (None, [Some(5), Some(6), Some(7), Some(8)]),
        (Some("dog"), [Some(9), Some(10), Some(11), Some(12)]),
    ];
    assert_eq!(read(Some("dog"), &rows), entry([9, 10, 11, 12]));
}

/// The loop 0x007678F0 to 0x00767A8A: every entry of the list is given its own row's values, each by its own
/// creature's tag, whatever the entries before it took.
#[test]
fn read_entry_rows_0x00767830_gives_each_entry_its_own_row() {
    let rows = picker_rows();
    let entries = [
        Some("morrigan"),
        Some("player"),
        None,
        Some("alistair"),
        Some("morrigan"),
    ];
    let got: Vec<EntryRow> = entries.iter().map(|&tag| read(tag, &rows)).collect();
    assert_eq!(
        got,
        [
            entry([10, 11, 12, 13]),
            entry([1, 1, 0, 0]),
            entry([1, 1, 0, 0]),
            entry([673, 675, 47, 54]),
            entry([10, 11, 12, 13]),
        ]
    );
}

/// A stage table of the tests: each row's Tag, its ID, Stature and VFX, and its BlendTree (none for a cell that is
/// not there).
type StageRows = Vec<(Option<&'static str>, [Option<i32>; 3], Option<&'static str>)>;

/// What `build_entries` makes of `world` over the table `table` of `tables`, none where none of them has the name.
fn built_from(world: &World, table: &str, tables: &[(&str, &StageRows)]) -> Option<BuiltEntries> {
    build_entries(world, table, |name| {
        let rows: &StageRows = tables.iter().find(|t| t.0 == name)?.1;
        let tags: Vec<Option<String>> = rows.iter().map(|r| r.0.map(str::to_owned)).collect();
        let int = move |row: usize, column: u32| {
            let at = [STAGE_KEY_COLUMN, STAGE_STATURE_COLUMN, STAGE_VFX_COLUMN]
                .iter()
                .position(|&c| c == column)?;
            rows.get(row)?.1[at]
        };
        let text = move |row: usize, column: u32| {
            if column != STAGE_BLEND_TREE_COLUMN {
                return None;
            }
            rows.get(row)?.2.map(str::to_owned)
        };
        Some((tags, int, text))
    })
}

/// The entries over the world's own picker table, `rows`.
fn built(world: &World, rows: &StageRows) -> BuiltEntries {
    let name = world.interface().party_picker_table.clone();
    built_from(world, &name, &[(name.as_str(), rows)]).unwrap()
}

fn member(world: &mut World, tag: &str, state: i32) -> u32 {
    let area = world.module();
    let o = world.add(
        crate::world::state::object::ObjectType::Creature,
        tag,
        tag,
        area,
        Vec3::ZERO,
    );
    crate::game::party::membership::set_follower_state(world, o, state);
    o
}

fn entry_of(built: &BuiltEntries, creature: u32) -> PickerStageEntry {
    built.entries.iter().find(|e| e.creature == creature).cloned().unwrap()
}

/// 0x0076C235: where no table has the module's picker table's name, nothing is built, not even the slots and the
/// locks.
#[test]
fn build_entries_0x0076c170_builds_nothing_without_the_named_table() {
    let mut w = World::default();
    member(&mut w, "alistair", crate::game::party::membership::LOCKED_ACTIVE);
    let rows: StageRows = vec![(Some("alistair"), [Some(1), Some(2), Some(3)], Some("pp_alistair"))];
    assert_eq!(
        built_from(&w, &w.interface().party_picker_table.clone(), &[("other", &rows)]),
        None
    );
}

/// 0x0076C208 and 0x0076C22C: the table is the one the module names (`GetPartyPicker` 0x0062EE20), found by that
/// name.
#[test]
fn build_entries_0x0076c170_reads_the_table_the_module_names() {
    let mut w = World::default();
    let alistair = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
    let stock: StageRows = vec![(Some("alistair"), [Some(9), None, None], None)];
    let other: StageRows = vec![(Some("alistair"), [Some(5), None, None], None)];
    let tables = [
        (crate::world::area::DEFAULT_PARTY_PICKER_NAME, &stock),
        ("my_table", &other),
    ];
    let table = w.interface().party_picker_table.clone();
    assert_eq!(entry_of(&built_from(&w, &table, &tables).unwrap(), alistair).key, 9);
    w.interface_mut().party_picker_table = "my_table".into();
    let table = w.interface().party_picker_table.clone();
    assert_eq!(entry_of(&built_from(&w, &table, &tables).unwrap(), alistair).key, 5);
}

/// The loop 0x0076C261 to 0x0076C473: one entry for each creature of the pool (+0x244), in the pool's order,
/// whatever its follower state and whether or not the table has a row of it.
#[test]
fn build_entries_0x0076c170_makes_an_entry_for_each_pool_creature_in_order() {
    let mut w = World::default();
    let hero = w.hero();
    let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
    let b = member(&mut w, "leliana", crate::game::party::membership::AVAILABLE);
    let c = member(&mut w, "jowan", crate::game::party::membership::UNAVAILABLE);
    let rows: StageRows = vec![(Some("leliana"), [Some(1), None, None], None)];
    let creatures: Vec<u32> = built(&w, &rows).entries.iter().map(|e| e.creature).collect();
    assert_eq!(creatures, crate::game::party::membership::pool(&w));
    assert_eq!(creatures, [hero, a, b, c]);
}

/// 0x0076C2A9: a pool creature whose `IsSummonedCreature` byte is set gets no entry, and so neither a slot nor a
/// lock.
#[test]
fn build_entries_0x0076c170_skips_a_summoned_creature() {
    let mut w = World::default();
    let hero = w.hero();
    let summoned = member(&mut w, "summon", crate::game::party::membership::LOCKED_ACTIVE);
    w.creature_data_mut(summoned).summon_link.is_summoned = true;
    let b = built(&w, &Vec::new());
    assert_eq!(b.entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [hero]);
    assert!(!b.chosen.contains(&summoned));
    assert!(!b.locked.contains(&summoned));
}

/// 0x0076C2DC: the entry marked the hero's is the party leader's (`GetPartyLeader` +0x1E8), not the player's hero.
#[test]
fn build_entries_0x0076c170_marks_the_leaders_entry_the_heros() {
    let mut w = World::default();
    let hero = w.hero();
    let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
    assert!(entry_of(&built(&w, &Vec::new()), hero).hero);
    crate::game::party::membership::for_script_set_party_leader(&mut w, a);
    let b = built(&w, &Vec::new());
    assert!(entry_of(&b, a).hero);
    assert!(!entry_of(&b, hero).hero);
}

/// The entry the world's creature `tag` gets from `rows`.
fn entry_from_rows(tag: &str, rows: &StageRows) -> PickerStageEntry {
    let mut w = World::default();
    let a = member(&mut w, tag, crate::game::party::membership::ACTIVE);
    entry_of(&built(&w, rows), a)
}

/// The row a pool creature's entry takes its key, stature, blend tree and effect row from, cases by the exe's
/// addresses.
#[test]
fn build_entries_0x0076c170_reads_the_row_of_the_creatures_tag() {
    use crate::game::party::picker_stage::STAGE_NO_ROW_KEY;
    let none = (STAGE_NO_ROW_KEY, STAGE_DEFAULT_STATURE, "", 0);
    let cases: [(&str, &str, StageRows, (i32, i32, &str, i32)); 4] = [
        (
            // 0x0076C2EE, 0x0076C2F6, 0x0076C2FE and 0x0076C314: with no row of its tag the entry keeps key
            // 0x7FFFFFFF, stature 1, the empty blend tree and VFX 0, not row 0's.
            "no row of its tag keeps the defaults",
            "alistair",
            vec![(Some("player"), [Some(0), Some(2), Some(3042)], Some("pp_player"))],
            none,
        ),
        (
            // 0x0076C381 to 0x0076C3CF: the first row by index whose Tag is the creature's gives its ID, Stature,
            // BlendTree and VFX; a later row of the same tag is never read.
            "the first matching row gives all four",
            "morrigan",
            vec![
                (Some("alistair"), [Some(1), Some(0), Some(0)], Some("pp_alistair")),
                (Some("morrigan"), [Some(4), Some(2), Some(3042)], Some("pp_morrigan")),
                (Some("morrigan"), [Some(8), Some(0), Some(7)], Some("pp_other")),
            ],
            (4, 2, "pp_morrigan", 3042),
        ),
        (
            // `std::operator==` (0x004C0DE0 at 0x0076C355): the tags are compared as wide strings, in their case.
            "the tag is matched in its case",
            "alistair",
            vec![(Some("Alistair"), [Some(3), Some(2), Some(5)], Some("pp_alistair"))],
            none,
        ),
        (
            // 0x0076C381 to 0x0076C3CF: each read writes its own field, so a read that writes nothing leaves that
            // field's default.
            "a failed read keeps the field's default",
            "alistair",
            vec![(Some("alistair"), [Some(4), None, None], None)],
            (4, STAGE_DEFAULT_STATURE, "", 0),
        ),
    ];
    for (case, tag, rows, expected) in cases {
        let e = entry_from_rows(tag, &rows);
        assert_eq!((e.key, e.stature, e.blend_tree.as_str(), e.vfx), expected, "{case}");
    }
}

/// 0x0076C326: each row's Tag is read into a string made empty for it, so a row whose read writes nothing is the
/// empty string: no match for a tagged creature, and a match for one with the empty tag.
#[test]
fn build_entries_0x0076c170_a_row_with_no_tag_is_the_empty_string() {
    let mut w = World::default();
    let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
    let untagged = member(&mut w, "", crate::game::party::membership::AVAILABLE);
    let rows: StageRows = vec![
        (Some("alistair"), [Some(1), None, None], None),
        (None, [Some(6), None, None], None),
        (Some("x"), [Some(2), None, None], None),
    ];
    let b = built(&w, &rows);
    assert_eq!(entry_of(&b, a).key, 1);
    assert_eq!(entry_of(&b, untagged).key, 6);
}

/// The slots and locks `build_entries` leaves are `picker_start`'s (0x0076C479 to 0x0076C5DE) over the same
/// entries.
#[test]
fn build_entries_0x0076c170_leaves_picker_starts_slots_and_locks() {
    let mut w = World::default();
    member(&mut w, "alistair", crate::game::party::membership::LOCKED_ACTIVE);
    member(&mut w, "morrigan", crate::game::party::membership::ACTIVE);
    member(&mut w, "leliana", crate::game::party::membership::AVAILABLE);
    let b = built(&w, &Vec::new());
    assert_eq!((b.chosen, b.locked), crate::game_modes::screens::picker_start(&w));
}

/// The entries feed the stage's sort and placement (`SortAndPlaceEntries` 0x0076AE90): the row's ID is the key the
/// entries are sorted by, its Stature the mark list taken, a creature with no row last.
#[test]
fn build_entries_0x0076c170_keys_and_statures_order_and_place_the_stage() {
    let mut w = World::default();
    let hero = w.hero();
    let a = member(&mut w, "alistair", crate::game::party::membership::ACTIVE);
    let m = member(&mut w, "morrigan", crate::game::party::membership::AVAILABLE);
    let rows: StageRows = vec![
        (Some("alistair"), [Some(2), Some(2), None], None),
        (Some("morrigan"), [Some(1), Some(0), None], None),
    ];
    let b = built(&w, &rows);
    let mut entries: Vec<StageEntry> = b
        .entries
        .iter()
        .map(|e| StageEntry {
            creature: e.creature,
            key: e.key,
            tag: w.get(e.creature).unwrap().tag.clone(),
            stature: i64::from(e.stature),
        })
        .collect();
    let marks = StageMarks {
        short: vec![StageMark {
            tag: "char_short".into(),
            place: Vec3::new(1.0, 0.0, 0.0),
            facing: Vec3::ZERO,
        }],
        ..StageMarks::default()
    };
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [m, a, hero]);
    assert_eq!(placed[0].0, Vec3::new(1.0, 0.0, 0.0));
}
