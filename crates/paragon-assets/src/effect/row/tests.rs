use super::{Cell, EffectRow, Row, gda};

fn text(column: &str, value: &str) -> (u32, Cell) {
    (gda::hash(column), Cell::Text(value.to_owned()))
}

fn number(column: &str, value: f64) -> (u32, Cell) {
    (gda::hash(column), Cell::Number(value))
}

/// VisualEffectEntry::Load (0x007E9E00) keeps the raw names and reads extra models only for positive Size1.
#[test]
fn row_keeps_untrimmed_model_and_sound_names() {
    let row = EffectRow::from_cells(
        10,
        Row(vec![
            text("ModelName1", " \tpeer\t "),
            number("Size1", 0.0),
            text("ModelName2", "larger"),
            number("Size2", 6.0),
            text("BlendTreeName", "tree"),
            number("CrustEffect", 1.0),
            text("SoundImpact", " impact "),
            number("SoundImpactVolume", 0.5),
            number("SoundImpactPitch", 2.0),
        ]),
    );
    assert_eq!((row.id, row.tree.as_str(), row.crust), (10, "tree", true));
    assert_eq!(row.sizes, [(" \tpeer\t ".to_owned(), 0.0)]);
    assert_eq!(row.sound_impact, " impact ");
    assert_eq!(
        (row.sound_impact_volume, row.sound_impact_pitch),
        (Some(0.5), Some(2.0))
    );
}

#[test]
fn a_whitespace_slot_does_not_hide_a_larger_model() {
    let row = EffectRow::from_cells(
        10,
        Row(vec![
            text("ModelName1", "small"),
            number("Size1", 1.0),
            text("ModelName2", " \t"),
            number("Size2", 2.0),
            text("ModelName3", "large"),
            number("Size3", 3.0),
        ]),
    );
    assert_eq!(row.sizes.len(), 3);
    assert_eq!(row.sizes[2].0, "large");
}

/// VisualEffectEntry::Load (0x007E9E00) reads volume and pitch only for a
/// nonempty name, including whitespace. Use the vfx_base.gda column names
/// independently of the hashes used to look them up.
#[test]
fn each_named_sound_takes_its_own_levels() {
    let impact = (Some(0.5), Some(2.0));
    let duration = (Some(0.25), Some(3.0));
    let cessation = (Some(0.75), Some(4.0));
    let absent = (None, None);
    for (names, expected) in [
        (
            [Some("impact"), Some("duration"), Some("cessation")],
            [impact, duration, cessation],
        ),
        ([Some(" "), Some("  "), Some(" \t")], [impact, duration, cessation]),
        ([Some(""), Some("duration"), None], [absent, duration, absent]),
        ([None, Some(""), Some("cessation")], [absent, absent, cessation]),
    ] {
        let mut cells = vec![
            number("SoundImpactVolume", 0.5),
            number("SoundImpactPitch", 2.0),
            number("SoundDurationVolume", 0.25),
            number("SoundDurationPitch", 3.0),
            number("SoundCessationVolume", 0.75),
            number("SoundCessationPitch", 4.0),
        ];
        for (column, name) in ["SoundImpact", "SoundDuration", "SoundCessation"]
            .into_iter()
            .zip(names)
        {
            if let Some(name) = name {
                cells.push(text(column, name));
            }
        }
        let row = EffectRow::from_cells(10, Row(cells));
        assert_eq!(
            [
                (row.sound_impact_volume, row.sound_impact_pitch),
                (row.sound_duration_volume, row.sound_duration_pitch),
                (row.sound_cessation_volume, row.sound_cessation_pitch),
            ],
            expected,
            "{names:?}"
        );
    }
}

/// Load (0x007E9E00) reads volume and pitch separately even when one column is missing.
#[test]
fn a_missing_level_does_not_suppress_the_other() {
    let row = EffectRow::from_cells(
        10,
        Row(vec![
            text("SoundImpact", "impact"),
            number("SoundImpactPitch", 2.0),
            text("SoundCessation", "cessation"),
            number("SoundCessationVolume", 0.75),
        ]),
    );
    assert_eq!((row.sound_impact_volume, row.sound_impact_pitch), (None, Some(2.0)));
    assert_eq!(
        (row.sound_cessation_volume, row.sound_cessation_pitch),
        (Some(0.75), None)
    );
    assert_eq!((row.sound_duration_volume, row.sound_duration_pitch), (None, None));
}
