use super::*;

/// Render (0x007F46E0) searches the portraits table from row index 1 (0x007F47A7): row 0 is never examined, even
/// when its Appearance is the creature's.
#[test]
fn the_static_portrait_search_never_reads_row_0() {
    let (rows, app, over) = table(&[(Some(30), "portrait_bear"), (None, ""), (Some(31), "portrait_wolf")]);
    assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    assert_eq!(
        static_portrait(&rows, &app, &over, 31).as_deref(),
        Some("portrait_wolf")
    );
    // A table of one row has nothing from index 1 on (`CMP EBX, EBP`, `JLE`, 0x007F47AC).
    let (rows, app, over) = table(&[(Some(30), "portrait_bear")]);
    assert_eq!(static_portrait(&rows, &app, &over, 30), None);
}

/// Render stops at the first row whose Appearance matches (0x007F47DF), and reads only that row's Override: a later
/// matching row with an Override is not reached when the first match's is empty.
#[test]
fn the_first_matching_row_settles_the_static_portrait() {
    let (rows, app, over) = table(&[(None, ""), (Some(30), "first"), (Some(30), "second")]);
    assert_eq!(static_portrait(&rows, &app, &over, 30).as_deref(), Some("first"));
    let (rows, app, over) = table(&[(None, ""), (Some(30), ""), (Some(30), "second")]);
    assert_eq!(static_portrait(&rows, &app, &over, 30), None);
}

/// A non-empty Override is the creature's portrait and nothing is rendered (0x007F47FE-0x007F4847).
#[test]
fn a_non_empty_override_is_the_portrait() {
    let (rows, app, over) = table(&[(None, ""), (Some(12), "portrait_09")]);
    assert_eq!(static_portrait(&rows, &app, &over, 12).as_deref(), Some("portrait_09"));
}

/// No row of the appearance, or a matching row's empty Override, leaves the creature to be rendered (0x007F4803 to
/// 0x007F485D).
#[test]
fn no_override_falls_through_to_the_render() {
    let (rows, app, over) = table(&[(None, ""), (Some(12), ""), (Some(13), "portrait_09")]);
    assert_eq!(static_portrait(&rows, &app, &over, 12), None);
    assert_eq!(static_portrait(&rows, &app, &over, 14), None);
    let none: Vec<usize> = Vec::new();
    assert_eq!(static_portrait(&none, &app, &over, 12), None);
}

/// Appearance type 0 is searched like any other (0x007F47D4-0x007F47DB compare the cell with the type alone).
#[test]
fn appearance_0_is_searched_like_any_other() {
    let (rows, app, over) = table(&[(None, ""), (Some(0), "portrait_00")]);
    assert_eq!(static_portrait(&rows, &app, &over, 0).as_deref(), Some("portrait_00"));
}

/// A row whose Appearance cell read (slot +0x48, 0x007F47C2) does not return 1 is passed over (`CMP AL, 0x1`,
/// `JNZ`, 0x007F47C4), and the search goes on to the next row.
#[test]
fn a_row_with_no_appearance_never_matches() {
    let (rows, app, over) = table(&[(None, ""), (None, "portrait_x"), (Some(5), "portrait_05")]);
    assert_eq!(static_portrait(&rows, &app, &over, 5).as_deref(), Some("portrait_05"));
}

/// A portraits table as the shipped portraits.gda lays it out where it matters: row 0 blank, row 1 the Default row,
/// then a companion's Tag row and rows keyed by appearance only (bear 9, spider 57; a Human row to show it is not
/// searched).
fn portraits() -> Vec<(&'static str, Option<i32>)> {
    vec![
        ("", Some(0)),
        ("default", Some(0)),
        ("gen00fl_morrigan", Some(0)),
        ("", Some(9)),
        ("", Some(57)),
        ("", Some(APPEARANCE_HUMAN)),
    ]
}

/// The row PlaceCamera reads for a creature (`ReadPortraitRow` 0x007F3740, then 0x007F3175-0x007F322D).
fn place_camera_row(tag: &str, appearance: i32, original: i32) -> (usize, usize, bool) {
    let rows = portraits();
    let renderer = renderer_row(rows.len(), |i| Some(rows[i].0.to_owned()), tag);
    let forced = camera_forced(tag, renderer, appearance, original);
    let camera = camera_row(renderer, forced, rows.len(), |i| rows[i].1, appearance);
    (renderer, camera, forced)
}

/// ReadPortraitRow (0x007F3740) searches from index 1, so the row at index 1 is examined, and compares the tags
/// lower-cased.
#[test]
fn the_renderers_row_is_the_first_tag_match_from_index_1() {
    let rows = [("x", Some(0)), ("first", Some(0)), ("first", Some(0))];
    let tag = |i: usize| Some(rows[i].0.to_owned());
    assert_eq!(renderer_row(rows.len(), tag, "first"), 1);
    assert_eq!(renderer_row(rows.len(), tag, "FIRST"), 1, "the tags are lower-cased");
    assert_eq!(
        renderer_row(rows.len(), tag, "x"),
        RENDERER_START_INDEX,
        "row 0 is never examined"
    );
    assert_eq!(renderer_row(rows.len(), tag, "none"), RENDERER_START_INDEX);
}

/// The hero's renderer never searches the table (0x004C0E50 on `g_TagPlayer`): a `player` row (Darkspawn
/// Chronicles' portraits_drk has one) is not its row.
#[test]
fn the_heros_renderer_row_is_the_start_row_whatever_the_table() {
    let rows = [("", Some(0)), ("default", Some(0)), (TAG_PLAYER, Some(0))];
    assert_eq!(
        renderer_row(rows.len(), |i| Some(rows[i].0.to_owned()), TAG_PLAYER),
        RENDERER_START_INDEX
    );
}

/// A tagged companion in its own shape is framed by its Tag row: the renderer's row is not the start row, and the
/// appearance has not changed.
#[test]
fn a_tagged_companion_is_framed_by_its_tag_row() {
    assert_eq!(place_camera_row("gen00fl_morrigan", 3, 3), (2, 2, false));
}

/// A shapechanged companion (+0x58 not +0x5A) is forced to its shape's row (0x007F319B): Morrigan as a spider is
/// framed by the spider's row, while her tint and expression stay her Tag row's (the renderer's).
#[test]
fn a_shapechanged_companion_is_framed_by_its_shapes_row() {
    assert_eq!(place_camera_row("gen00fl_morrigan", 57, 3), (2, 4, true));
}

/// A shapechanged hero is forced too, and so takes its camera from its shape's row rather than its record; with no
/// row of that shape it is framed by the start row.
#[test]
fn a_shapechanged_hero_is_framed_by_its_shapes_row() {
    assert_eq!(place_camera_row(TAG_PLAYER, 9, 3), (1, 3, true));
    assert_eq!(place_camera_row(TAG_PLAYER, 77, 3), (1, 1, true));
    assert_eq!(
        place_camera_row(TAG_PLAYER, 3, 3),
        (1, 1, false),
        "the hero in its own shape is not forced"
    );
}

/// A creature with no Tag row is forced to its appearance's row, but a Human (15) is not (0x007F31A9) and keeps the
/// start row.
#[test]
fn an_untagged_creature_takes_its_appearances_row_but_a_human() {
    assert_eq!(place_camera_row("bhm600cr_wolf", 9, 9), (1, 3, true));
    assert_eq!(
        place_camera_row("bhm600cr_guard", APPEARANCE_HUMAN, APPEARANCE_HUMAN),
        (1, 1, false)
    );
    assert_eq!(
        place_camera_row("bhm600cr_thing", 77, 77),
        (1, 1, true),
        "no row of the type: the start row"
    );
}

/// The paper creature is never forced (0x007F317A), whatever its appearance.
#[test]
fn the_paper_creature_is_never_forced() {
    assert_eq!(place_camera_row(TAG_PAPERDOLL, 57, 3), (1, 1, false));
    assert_eq!(place_camera_row(TAG_PAPERDOLL, 9, 9), (1, 1, false));
}

/// Each value is the row's where passed unset or forced, else the value passed; a cell that cannot be read leaves
/// it.
#[test]
fn a_value_is_the_rows_where_unset_or_forced() {
    assert_eq!(camera_value(UNSET, false, || Some(0.6)), 0.6);
    assert_eq!(camera_value(-7.5, false, || Some(0.6)), -7.5);
    assert_eq!(camera_value(-7.5, true, || Some(0.6)), 0.6);
    assert_eq!(camera_value(-7.5, true, || None), -7.5);
    assert_eq!(camera_value(UNSET, false, || None), UNSET);
}

/// A portraits table of (Tag, PortraitTint, Expression) rows, any cell possibly missing, and the tint and
/// expression `ReadPortraitRow` (0x007F3740) gives a creature of `tag` from it.
fn tint_and_expression(rows: &[(Option<&str>, Option<f32>, Option<f32>)], tag: &str) -> (i32, f32) {
    let pose = Pose::of_rows(
        rows.len(),
        |i, column| (column == "Tag").then(|| rows[i].0.map(str::to_owned)).flatten(),
        |i, column| match column {
            "PortraitTint" => rows[i].1,
            "Expression" => rows[i].2,
            _ => None,
        },
        tag,
        (3, 3),
        None,
    );
    (pose.tint, pose.expression)
}

/// The hero (the tags compared exactly, 0x007F3794) reads nothing: tint 1 and expression 0.0
/// (0x007F3772-0x007F3790), even where a row is tagged `player` or the start row has values.
#[test]
fn the_hero_keeps_tint_1_and_expression_0_with_no_read() {
    let rows = [
        (Some(""), Some(7.0), Some(7.0)),
        (Some("default"), Some(4.0), Some(0.5)),
        (Some(TAG_PLAYER), Some(5.0), Some(0.25)),
    ];
    assert_eq!(tint_and_expression(&rows, TAG_PLAYER), (1, 0.0));
    assert_eq!((Pose::DEFAULT.tint, Pose::DEFAULT.expression), (1, 0.0));
}

/// The tint and the expression are the renderer's row's: its Tag's, matched lower-cased (0x007F381A-0x007F3842),
/// from index 1 (0x007F38A3-0x007F38C6).
#[test]
fn the_tint_and_expression_are_the_tag_rows() {
    let rows = [
        (Some("Gen00fl_Morrigan"), Some(7.0), Some(7.0)),
        (Some("default"), Some(4.0), Some(0.5)),
        (Some("GEN00FL_MORRIGAN"), Some(2.0), Some(1.5)),
    ];
    assert_eq!(tint_and_expression(&rows, "gen00fl_morrigan"), (2, 1.5));
    assert_eq!(
        tint_and_expression(&rows, "bhm600cr_wolf"),
        (4, 0.5),
        "no Tag row: the start row's"
    );
}

/// The constructor (0x007F3D80) starts the renderer's row at 1 (0x007F3DEF): a creature with no Tag row, and the
/// hero (whose read is skipped), keep index 1, never row 0.
#[test]
fn a_new_renderer_starts_at_row_1() {
    assert_eq!(RENDERER_START_INDEX, 1);
    let rows = [Some("zero"), Some("default"), Some("other")];
    let tag = |i: usize| rows[i].map(str::to_owned);
    assert_eq!(renderer_row(rows.len(), tag, "none"), RENDERER_START_INDEX);
    assert_eq!(
        renderer_row(rows.len(), tag, "zero"),
        RENDERER_START_INDEX,
        "row 0 is never taken"
    );
    assert_eq!(renderer_row(rows.len(), tag, TAG_PLAYER), RENDERER_START_INDEX);
    assert_eq!(
        renderer_row(0, tag, "none"),
        RENDERER_START_INDEX,
        "an empty table leaves the start row"
    );
}

/// A row whose Tag cannot be read is passed over (0x007F3805), and the first match is kept (0x007F3888).
#[test]
fn an_unreadable_tag_is_passed_over_and_the_first_match_kept() {
    let rows = [
        (None, None, None),
        (None, Some(4.0), Some(0.5)),
        (Some("x"), Some(2.0), Some(1.0)),
        (Some("x"), Some(3.0), Some(2.0)),
    ];
    assert_eq!(tint_and_expression(&rows, "x"), (2, 1.0));
    assert_eq!(renderer_row(rows.len(), |i| rows[i].0.map(str::to_owned), "x"), 2);
}

/// A tint or expression cell that cannot be read leaves the starting value, 1 or 0.0 (the reads at 0x007F38AB and
/// 0x007F38C6 write nothing on failure).
#[test]
fn an_unreadable_tint_or_expression_keeps_its_starting_value() {
    let rows = [
        (Some(""), None, None),
        (Some("default"), None, Some(0.5)),
        (Some("y"), Some(3.0), None),
    ];
    assert_eq!(tint_and_expression(&rows, "z"), (1, 0.5));
    assert_eq!(tint_and_expression(&rows, "y"), (3, 0.0));
}

/// A creature whose appearance type is not its original one is forced (`SETNZ` at 0x007F319B), whatever its row,
/// its type or its tag, the hero's too; one whose type is its original one, on its own Tag row, is not.
#[test]
fn a_changed_appearance_type_forces_the_row_read() {
    assert!(camera_forced("gen00fl_morrigan", 2, 57, 3));
    assert!(camera_forced(TAG_PLAYER, RENDERER_START_INDEX, APPEARANCE_HUMAN, 3));
    assert!(camera_forced("bhm600cr_guard", 2, APPEARANCE_HUMAN, 3));
    assert!(!camera_forced("gen00fl_morrigan", 2, 57, 57));
}

/// On the start row a type other than Human forces the read for any tag but the hero's (0x007F31A0-0x007F31C2); off
/// the start row it does not.
#[test]
fn the_start_row_forces_a_non_human_but_not_the_hero() {
    assert!(camera_forced("bhm600cr_wolf", RENDERER_START_INDEX, 9, 9));
    assert!(!camera_forced(TAG_PLAYER, RENDERER_START_INDEX, 9, 9));
    assert!(!camera_forced(
        "bhm600cr_guard",
        RENDERER_START_INDEX,
        APPEARANCE_HUMAN,
        APPEARANCE_HUMAN
    ));
    assert!(!camera_forced("bhm600cr_wolf", 2, 9, 9));
}

/// The forced search starts at index 1 (0x007F31DC), passes over a row whose Appearance cannot be read
/// (0x007F3204), and takes the first match (0x007F3229); with none it keeps the renderer's row (0x007F322D), and
/// unforced it reads none.
#[test]
fn the_forced_search_takes_the_first_readable_match_from_index_1() {
    let cells = [Some(9), None, Some(9), Some(9)];
    let of = |i: usize| cells[i];
    assert_eq!(
        camera_row(2, true, cells.len(), of, 9),
        2,
        "row 0 is not examined, row 1 unreadable"
    );
    assert_eq!(
        camera_row(3, true, cells.len(), of, 4),
        3,
        "no match: the renderer's row"
    );
    assert_eq!(camera_row(3, false, cells.len(), |_| panic!("no read"), 9), 3);
}

/// 0x00739EB9-0x00739F2B: the row character creation copies is the first, from index 0, whose Label is "default"
/// whatever its case; row 0 is looked at too, and a later match is not taken.
#[test]
fn default_row_is_the_first_label_default_from_index_0_whatever_the_case() {
    assert_eq!(DEFAULT_LABEL, "default");
    let label = |labels: &'static [&'static str]| move |i: usize| Some(labels[i].to_owned());
    assert_eq!(default_row(3, label(&["a", "b", "Default"])), 2);
    assert_eq!(default_row(3, label(&["DEFAULT", "b", "default"])), 0);
    assert_eq!(default_row(4, label(&["a", "b", "dEfAuLt", "default"])), 2);
    // The whole Label is compared (the lengths first, 0x004C0A50): a longer one is no match.
    assert_eq!(default_row(3, label(&["defaults", "a", "default"])), 2);
}

/// 0x00739DA5 / 0x00739F52: with no Label "default" the copy is from row index 1, and a Label that cannot be read
/// is passed over.
#[test]
fn default_row_is_index_1_where_no_label_is_default() {
    assert_eq!(DEFAULT_ROW_ELSE, 1);
    assert_eq!(default_row(3, |_| Some("other".to_owned())), 1);
    assert_eq!(default_row(3, |_| None), 1);
    assert_eq!(default_row(0, |_| None), 1);
    assert_eq!(default_row(3, |i| (i == 2).then(|| "default".to_owned())), 2);
}

/// 0x00739EDA: the column read is the Label, not the Tag. The paper creature's camera, with no record of a save, is
/// the Label "Default" row's (0x00739F61-0x00739FD9), though another row's Tag is "default"; X is given the other
/// way.
#[test]
fn the_paper_creatures_camera_is_the_label_default_rows_not_the_tags() {
    let rows = [("", ""), ("x", "default"), ("Default", "")];
    let pose = Pose::of_rows(
        rows.len(),
        |i, column| match column {
            "Label" => Some(rows[i].0.to_owned()),
            "Tag" => Some(rows[i].1.to_owned()),
            _ => None,
        },
        |i, column| match (i, column) {
            (2, "CameraPitch") => Some(-3.0),
            (2, "CameraRotation") => Some(12.0),
            (2, "CameraDistance") => Some(0.5),
            (2, "CameraZAdjust") => Some(0.25),
            (2, "CameraXAdjust") => Some(0.125),
            (1, _) => Some(9.0),
            _ => None,
        },
        TAG_PAPERDOLL,
        (APPEARANCE_HUMAN, APPEARANCE_HUMAN),
        None,
    );
    assert_eq!(
        (pose.pitch, pose.rotation, pose.distance, pose.z, pose.x),
        (-3.0, 12.0, 0.5, 0.25, -0.125)
    );
}

/// The lights are placed at the row's LightX/Y/Z (0x007F3650-0x007F3699): Render passes them unset even for the
/// hero, whose camera is its record's.
#[test]
fn the_lights_are_the_rows_even_where_the_camera_is_the_records() {
    let tags = ["", "default"];
    let pose = Pose::of_rows(
        tags.len(),
        |i, column| (column == "Tag").then(|| tags[i].to_owned()),
        |i, column| match (i, column) {
            (1, "LightXAdjust") => Some(1.0),
            (1, "LightYAdjust") => Some(2.0),
            (1, "LightZAdjust") => Some(3.0),
            (1, _) => Some(9.0),
            _ => None,
        },
        TAG_PLAYER,
        (APPEARANCE_HUMAN, APPEARANCE_HUMAN),
        Some((-5.0, 10.0, 0.4, 0.02, 0.01)),
    );
    assert_eq!(pose.light, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!((pose.pitch, pose.rotation, pose.distance), (-5.0, 10.0, 0.4));
}

/// A table of rows (appearance, override), each row its own index.
fn table(
    rows: &[(Option<i32>, &str)],
) -> (
    Vec<usize>,
    impl Fn(usize) -> Option<i32>,
    impl Fn(usize) -> Option<String>,
) {
    let appearances: Vec<Option<i32>> = rows.iter().map(|r| r.0).collect();
    let overrides: Vec<String> = rows.iter().map(|r| r.1.to_owned()).collect();
    (
        (0..rows.len()).collect(),
        move |r| appearances[r],
        move |r| Some(overrides[r].clone()),
    )
}

/// The paperdoll and the hero are framed by their own record (0x007F4954, 0x007F496E); every other creature by its
/// row.
#[test]
fn the_paperdoll_and_the_hero_are_framed_by_their_record() {
    assert!(framed_by_record("paperdoll"));
    assert!(framed_by_record("player"));
    assert!(!framed_by_record("gen00fl_alistair"));
    assert!(!framed_by_record(""));
}
