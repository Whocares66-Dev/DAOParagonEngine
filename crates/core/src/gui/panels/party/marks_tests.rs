use super::*;

fn mark(tag: &str, x: f32) -> StageMark {
    StageMark {
        tag: tag.into(),
        place: Vec3::new(x, 0.0, 0.0),
        facing: Vec3::new(0.0, x, 0.0),
    }
}

fn stage_entry(creature: u32, key: i32, tag: &str, stature: i64) -> StageEntry {
    StageEntry {
        creature,
        key,
        tag: tag.into(),
        stature,
    }
}

/// The place of each answer, by its x (the marks of the tests are put at x and face y = x).
fn xs(placed: &[(Vec3, Vec3)]) -> Vec<f32> {
    placed.iter().map(|p| p.0.x).collect()
}

/// The x of each mark of a list.
fn mark_xs(list: &[StageMark]) -> Vec<f32> {
    list.iter().map(|m| m.place.x).collect()
}

/// The sort at 0x0076AEF2 by key first, entries of one key in their order; the places are answered in that order.
#[test]
fn sort_and_place_entries_0x0076ae90_sorts_by_key_then_places() {
    let marks = StageMarks {
        med: vec![
            mark("char_med_1", 1.0),
            mark("char_med_2", 2.0),
            mark("char_med_3", 3.0),
        ],
        ..Default::default()
    };
    let mut entries = vec![
        stage_entry(10, crate::game::party::picker_stage::STAGE_NO_ROW_KEY, "x", 1),
        stage_entry(11, 5, "y", 1),
        stage_entry(12, 0, "z", 1),
    ];
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [12, 11, 10]);
    assert_eq!(xs(&placed), [1.0, 2.0, 3.0]);
    let mut same = vec![stage_entry(1, 4, "a", 1), stage_entry(2, 4, "b", 1)];
    sort_and_place_entries(&mut same, &marks);
    assert_eq!(same.iter().map(|e| e.creature).collect::<Vec<_>>(), [1, 2]);
}

/// 0x0076B028 to 0x0076B0EC: a named mark whose tag past its first five characters is the creature's, in any case,
/// gives its place and orientation vector; the first such mark wins over a stature mark and a later named one.
#[test]
fn sort_and_place_entries_0x0076ae90_puts_a_creature_on_its_named_mark() {
    let marks = StageMarks {
        med: vec![mark("char_med", 1.0)],
        named: vec![
            mark("char_morrigan", 7.0),
            mark("CHAR_Alistair", 8.0),
            mark("char_alistair", 9.0),
        ],
        ..Default::default()
    };
    let mut entries = vec![stage_entry(1, 0, "alistair", 1)];
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(placed, [(Vec3::new(8.0, 0.0, 0.0), Vec3::new(0.0, 8.0, 0.0))]);
}

/// The named match jumps past the counters (0x0076B0FE): two entries of one tag share the mark, and the stature
/// list is still whole for the next entry.
#[test]
fn sort_and_place_entries_0x0076ae90_a_named_mark_is_not_used_up() {
    let marks = StageMarks {
        med: vec![mark("char_med_a", 1.0), mark("char_med_b", 2.0)],
        named: vec![mark("char_dog", 5.0)],
        ..Default::default()
    };
    let mut entries = vec![
        stage_entry(1, 0, "dog", 1),
        stage_entry(2, 1, "dog", 1),
        stage_entry(3, 2, "wynne", 1),
    ];
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(xs(&placed), [5.0, 5.0, 1.0]);
}

/// 0x0076B145 to 0x0076B315: stature 0 the short list, 2 the tall, any other the medium, each list its own count.
#[test]
fn sort_and_place_entries_0x0076ae90_takes_the_next_mark_of_the_statures_list() {
    let marks = StageMarks {
        short: vec![mark("char_short_1", 1.0), mark("char_short_2", 2.0)],
        med: vec![mark("char_med_1", 11.0), mark("char_med_2", 12.0)],
        tall: vec![mark("char_tall_1", 21.0)],
        named: Vec::new(),
    };
    let mut entries = vec![
        stage_entry(1, 0, "a", 0),
        stage_entry(2, 1, "b", 2),
        stage_entry(3, 2, "c", 1),
        stage_entry(4, 3, "d", 0),
        stage_entry(5, 4, "e", 7),
    ];
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(xs(&placed), [1.0, 21.0, 11.0, 2.0, 12.0]);
}

/// Each entry starts at the origin and the zero vector (0x0076AF26 to 0x0076AF46): a stature list run out leaves it
/// there, whatever the other lists hold.
#[test]
fn sort_and_place_entries_0x0076ae90_a_list_run_out_leaves_the_origin() {
    let marks = StageMarks {
        short: vec![mark("char_short", 1.0)],
        med: vec![mark("char_med", 2.0)],
        ..Default::default()
    };
    let mut entries = vec![
        stage_entry(1, 0, "a", 2),
        stage_entry(2, 1, "b", 0),
        stage_entry(3, 2, "c", 0),
    ];
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(placed[0], (Vec3::ZERO, Vec3::ZERO));
    assert_eq!(placed[1].0.x, 1.0);
    assert_eq!(placed[2], (Vec3::ZERO, Vec3::ZERO));
}

/// No creature (0x0076AFA3): the tag stays empty, which only a named mark of five characters matches; else the
/// stature's.
#[test]
fn sort_and_place_entries_0x0076ae90_no_creature_has_the_empty_tag() {
    let lists = |named| StageMarks {
        med: vec![mark("char_med", 2.0)],
        named,
        ..Default::default()
    };
    let mut entries = vec![stage_entry(1, 0, "", 1)];
    let placed = sort_and_place_entries(&mut entries, &lists(vec![mark("char_x", 4.0), mark("char_", 3.0)]));
    assert_eq!(xs(&placed), [3.0]);
    let placed = sort_and_place_entries(&mut entries, &lists(vec![mark("char_x", 4.0)]));
    assert_eq!(xs(&placed), [2.0]);
}

/// `GatherStageMarks` (0x0076CC90): by the tag's start in any case, tall, then medium, then short, then any other
/// `char_` named; a mark of none is in no list.
#[test]
fn gather_stage_marks_0x0076cc90_files_marks_by_their_tags_start() {
    let marks = StageMarks::gather([
        mark("char_tall_01", 1.0),
        mark("CHAR_MED", 2.0),
        mark("char_short2", 3.0),
        mark("char_player", 4.0),
        mark("Char_Medium", 5.0),
        mark("stage_light", 6.0),
        mark("char", 7.0),
    ]);
    assert_eq!(mark_xs(&marks.tall), [1.0]);
    assert_eq!(mark_xs(&marks.med), [2.0, 5.0]);
    assert_eq!(mark_xs(&marks.short), [3.0]);
    assert_eq!(mark_xs(&marks.named), [4.0]);
}

/// When the stage's marks are gathered, the picker shall put each stature list's marks in the order of their tags,
/// so the figures stand on them by tag whatever order the stage lists them in, and shall leave the named marks in
/// the stage's order. [GameModePartyPicker::GatherStageMarks 0x0076CC90: the sorts at 0x0076CE91, 0x0076CED3,
/// 0x0076CF15]
#[test]
fn the_stature_marks_are_taken_by_tag_and_the_named_marks_in_the_stages_order() {
    let marks = StageMarks::gather([
        mark("char_med_3", 3.0),
        mark("char_med_1", 1.0),
        mark("char_med_2", 2.0),
        mark("char_zevran", 9.0),
        mark("char_alistair", 8.0),
    ]);
    assert_eq!(mark_xs(&marks.med), [1.0, 2.0, 3.0]);
    assert_eq!(mark_xs(&marks.named), [9.0, 8.0]);
}

/// The two together, as the stage runs them: `char_player` is the hero's mark (its tag past `char_`), and the
/// followers without a mark of their own fill their stature's list.
#[test]
fn sort_and_place_entries_0x0076ae90_over_gathered_marks() {
    let marks = StageMarks::gather([
        mark("char_med_01", 1.0),
        mark("char_player", 9.0),
        mark("char_med_02", 2.0),
    ]);
    let mut entries = vec![
        stage_entry(1, crate::game::party::picker_stage::STAGE_NO_ROW_KEY, "leliana", 1),
        stage_entry(2, 0, "player", 1),
        stage_entry(3, 3, "sten", 1),
    ];
    let placed = sort_and_place_entries(&mut entries, &marks);
    assert_eq!(entries.iter().map(|e| e.creature).collect::<Vec<_>>(), [2, 3, 1]);
    assert_eq!(xs(&placed), [9.0, 1.0, 2.0]);
}
