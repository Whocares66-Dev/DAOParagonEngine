use super::*;

/// Render (0x007F46E0) searches from row 1. A failed Appearance read skips a row, but an
/// empty Override at the first match ends the search and falls through to rendering.
#[test]
fn static_portrait_uses_only_the_first_matching_appearance_after_row_zero() {
    let cases: &[(&[(Option<i32>, &str)], i32, Option<&str>)] = &[
        (&[], 12, None),
        (&[(Some(30), "portrait_bear")], 30, None),
        (
            &[(Some(30), "portrait_bear"), (None, ""), (Some(31), "portrait_wolf")],
            30,
            None,
        ),
        (
            &[(Some(30), "portrait_bear"), (None, ""), (Some(31), "portrait_wolf")],
            31,
            Some("portrait_wolf"),
        ),
        (
            &[(None, ""), (Some(30), "first"), (Some(30), "second")],
            30,
            Some("first"),
        ),
        (&[(None, ""), (Some(30), ""), (Some(30), "second")], 30, None),
        (&[(None, ""), (Some(12), "portrait_09")], 12, Some("portrait_09")),
        (&[(None, ""), (Some(12), ""), (Some(13), "portrait_09")], 12, None),
        (&[(None, ""), (Some(12), ""), (Some(13), "portrait_09")], 14, None),
        (&[(None, ""), (Some(0), "portrait_00")], 0, Some("portrait_00")),
        (
            &[(None, ""), (None, "portrait_x"), (Some(5), "portrait_05")],
            5,
            Some("portrait_05"),
        ),
    ];
    for &(rows, appearance, expected) in cases {
        let got = static_portrait(rows, |row| row.0, |row| Some(row.1.to_owned()), appearance);
        assert_eq!(got.as_deref(), expected, "{appearance} in {rows:?}");
    }
}

/// ReadPortraitRow (0x007F3740) uses the first case-insensitive match from row 1.
/// The constructor (0x007F3D80) sets the fallback to row 1. The hero skips every read.
#[test]
fn renderer_uses_the_first_tag_match_after_row_zero_except_for_the_hero() {
    let tags = ["zero", "default", "first", "first", "player"];
    for (tag, count, expected) in [
        ("zero", 5, 1),
        ("default", 5, 1),
        ("first", 5, 2),
        ("FIRST", 5, 2),
        ("none", 5, 1),
        ("none", 0, 1),
    ] {
        assert_eq!(
            renderer_row(count, |i| Some(tags[i].to_owned()), tag),
            expected,
            "{tag}"
        );
    }
    assert_eq!(renderer_row(tags.len(), |_| panic!("hero read the table"), "player"), 1);
}

/// ReadPortraitRow (0x007F3740) keeps the tag's tint and expression even when PlaceCamera
/// (0x007F3130) switches to the shape's row. Distinct pitches and tints identify each row.
#[test]
fn portrait_pose_selects_the_camera_and_expression_independently() {
    // portraits.gda layout, including a Human row which an untagged human must skip.
    let rows = [
        ("", 0, 50.0, 7),
        ("default", 0, 10.0, 2),
        ("gen00fl_morrigan", 0, 20.0, 3),
        ("", 9, 30.0, 4),
        ("", 57, 40.0, 5),
        ("", 15, 60.0, 6),
    ];
    for (tag, appearance, original, pitch, tint, expression) in [
        ("gen00fl_morrigan", 3, 3, 20.0, 3, 0.3),
        ("gen00fl_morrigan", 57, 3, 40.0, 3, 0.3),
        ("player", 9, 3, 30.0, 1, 0.0),
        ("player", 77, 3, 10.0, 1, 0.0),
        ("player", 3, 3, -5.0, 1, 0.0),
        ("bhm600cr_wolf", 9, 9, 30.0, 2, 0.2),
        ("bhm600cr_guard", 15, 15, 10.0, 2, 0.2),
        ("bhm600cr_thing", 77, 77, 10.0, 2, 0.2),
        ("paperdoll", 57, 3, -5.0, 2, 0.2),
        ("paperdoll", 9, 9, -5.0, 2, 0.2),
    ] {
        let pose = Pose::of_rows(
            rows.len(),
            |i, col| (col == "Tag").then(|| rows[i].0.to_owned()),
            |i, col| match col {
                "Appearance" => Some(rows[i].1 as f32),
                "CameraPitch" => Some(rows[i].2),
                "PortraitTint" => Some(rows[i].3 as f32),
                "Expression" => Some(rows[i].3 as f32 / 10.0),
                _ => None,
            },
            tag,
            (appearance, original),
            Some((-5.0, 10.0, 0.4, 0.02, 0.01)),
        );
        assert_eq!(
            (pose.pitch, pose.tint, pose.expression),
            (pitch, tint, expression),
            "{tag} {appearance}/{original}"
        );
    }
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

/// PlaceCamera (0x007F3130, 0x007F317A–0x007F31C2) forces the appearance lookup for a
/// changed shape or a non-human still on the start row, subject to the two tag exceptions.
#[test]
fn camera_lookup_depends_on_shape_and_start_row() {
    for (tag, row, appearance, original, forced) in [
        ("gen00fl_morrigan", 2, 57, 3, true),
        ("player", 1, 15, 3, true),
        ("bhm600cr_guard", 2, 15, 3, true),
        ("gen00fl_morrigan", 2, 57, 57, false),
        ("bhm600cr_wolf", 1, 9, 9, true),
        ("player", 1, 9, 9, false),
        ("bhm600cr_guard", 1, 15, 15, false),
        ("bhm600cr_wolf", 2, 9, 9, false),
        ("bhm600cr_thing", 1, 77, 77, true),
        ("paperdoll", 1, 57, 3, false),
        ("paperdoll", 1, 9, 9, false),
    ] {
        assert_eq!(
            camera_forced(tag, row, appearance, original),
            forced,
            "{tag} {row} {appearance}/{original}"
        );
    }
}

/// The forced search starts at index 1 (0x007F31DC), passes over a row whose Appearance cannot be read
/// (0x007F3204), and takes the first match (0x007F3229); with none it keeps the renderer's row (0x007F322D), and
/// unforced it reads none.
#[test]
fn the_forced_search_takes_the_first_readable_match_from_index_1() {
    let cells = [Some(9), None, Some(9), Some(9)];
    let of = |i: usize| cells[i];
    assert_eq!(
        camera_row(3, true, cells.len(), of, 9),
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

/// CharGenStartAppearanceScene (0x00739D20) copies the first full Label match from
/// index 0, ignoring case and skipping unreadable cells. With no match it copies row 1.
#[test]
fn portrait_default_row_uses_the_first_matching_label_or_row_one() {
    let cases: &[(&[Option<&str>], usize)] = &[
        (&[Some("a"), Some("b"), Some("Default")], 2),
        (&[Some("DEFAULT"), Some("b"), Some("default")], 0),
        (&[Some("a"), Some("b"), Some("dEfAuLt"), Some("default")], 2),
        (&[Some("defaults"), Some("a"), Some("default")], 2),
        (&[Some("other"); 3], 1),
        (&[None; 3], 1),
        (&[], 1),
        (&[None, None, Some("default")], 2),
    ];
    for &(labels, expected) in cases {
        assert_eq!(
            default_row(labels.len(), |i| labels[i].map(str::to_owned)),
            expected,
            "{labels:?}"
        );
    }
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

/// The paperdoll and the hero are framed by their own record (0x007F4954, 0x007F496E); every other creature by its
/// row.
#[test]
fn the_paperdoll_and_the_hero_are_framed_by_their_record() {
    assert!(framed_by_record("paperdoll"));
    assert!(framed_by_record("player"));
    assert!(!framed_by_record("gen00fl_alistair"));
    assert!(!framed_by_record(""));
}
