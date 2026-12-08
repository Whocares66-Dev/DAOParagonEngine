use super::*;

#[test]
fn row_keeps_the_trimmed_model_and_reads_levels_before_taking_the_sound_name() {
    let mut cells = sound(SOUND_IMPACT_COLUMNS, " impact ", 0.5, 2.0);
    cells.extend([
        text(gda::hash("ModelName1"), " \tpeer\t "),
        number(gda::hash("Size1"), 0.0),
        text(gda::hash("ModelName2"), "larger"),
        number(gda::hash("Size2"), 6.0),
    ]);
    let row = EffectRow::from_cells(10, Row(cells));
    assert_eq!(row.model, "peer");
    assert_eq!(row.sizes, [("peer".to_owned(), 0.0)]);
    assert_eq!(row.sound_impact, " impact ");
    assert_eq!(
        (row.sound_impact_volume, row.sound_impact_pitch),
        (Some(0.5), Some(2.0))
    );
}

fn text(column: u32, value: &str) -> (u32, Cell) {
    (column, Cell::Text(value.to_owned()))
}

fn number(column: u32, value: f64) -> (u32, Cell) {
    (column, Cell::Number(value))
}

/// A sound's three cells: its name, its volume and its pitch.
fn sound(columns: [u32; 3], name: &str, volume: f64, pitch: f64) -> Vec<(u32, Cell)> {
    vec![
        text(columns[0], name),
        number(columns[1], volume),
        number(columns[2], pitch),
    ]
}

fn loaded(cells: Vec<(u32, Cell)>) -> EffectRow {
    let mut row = EffectRow::default();
    load_row(&Row(cells), &mut row);
    row
}

/// `LoadRow` 0x007E9E00 (0x007E9F16..0x007E9F52, 0x007E9F6A..0x007E9F9D, 0x007E9FB8..0x007E9FF4): a named sound's
/// volume and pitch come from that sound's own two columns, each sound apart from the other two.
#[test]
fn load_row_0x007e9e00_reads_each_named_sounds_volume_and_pitch() {
    let mut cells = sound(SOUND_IMPACT_COLUMNS, "impact", 0.5, 2.0);
    cells.extend(sound(SOUND_DURATION_COLUMNS, "duration", 0.25, 3.0));
    cells.extend(sound(SOUND_CESSATION_COLUMNS, "cessation", 0.75, 4.0));
    let row = loaded(cells);
    assert_eq!(
        (row.sound_impact_volume, row.sound_impact_pitch),
        (Some(0.5), Some(2.0))
    );
    assert_eq!(
        (row.sound_duration_volume, row.sound_duration_pitch),
        (Some(0.25), Some(3.0))
    );
    assert_eq!(
        (row.sound_cessation_volume, row.sound_cessation_pitch),
        (Some(0.75), Some(4.0))
    );
}

/// `LoadRow` 0x007E9E00 (`JZ` at 0x007E9F18 and 0x007E9F20, 0x007E9F6C and 0x007E9F71, 0x007E9FBA and 0x007E9FC2):
/// a sound with an empty name, or with no name cell, has neither value read though the row has both cells, and
/// the sound beside it is read all the same.
#[test]
fn load_row_0x007e9e00_reads_no_volume_or_pitch_of_an_unnamed_sound() {
    let mut cells = sound(SOUND_IMPACT_COLUMNS, "", 0.5, 2.0);
    cells.extend(sound(SOUND_DURATION_COLUMNS, "duration", 0.25, 3.0));
    // The cessation's name cell is missing: its two numbers alone.
    cells.extend(sound(SOUND_CESSATION_COLUMNS, "cessation", 0.75, 4.0).split_off(1));
    let row = loaded(cells);
    assert_eq!((row.sound_impact_volume, row.sound_impact_pitch), (None, None));
    assert_eq!(
        (row.sound_duration_volume, row.sound_duration_pitch),
        (Some(0.25), Some(3.0))
    );
    assert_eq!((row.sound_cessation_volume, row.sound_cessation_pitch), (None, None));
}

/// `LoadRow` 0x007E9E00 (the length's `CMP` at 0x007E9F1A, 0x007E9F6E, 0x007E9FBC): the name is tested by its
/// length as written, so one of only spaces is a name.
#[test]
fn load_row_0x007e9e00_takes_a_name_of_only_spaces_as_a_name() {
    let mut cells = sound(SOUND_IMPACT_COLUMNS, " ", 0.5, 2.0);
    cells.extend(sound(SOUND_DURATION_COLUMNS, "  ", 0.25, 3.0));
    cells.extend(sound(SOUND_CESSATION_COLUMNS, " \t", 0.75, 4.0));
    let row = loaded(cells);
    assert_eq!(
        (row.sound_impact_volume, row.sound_impact_pitch),
        (Some(0.5), Some(2.0))
    );
    assert_eq!(
        (row.sound_duration_volume, row.sound_duration_pitch),
        (Some(0.25), Some(3.0))
    );
    assert_eq!(
        (row.sound_cessation_volume, row.sound_cessation_pitch),
        (Some(0.75), Some(4.0))
    );
}

/// `LoadRow` 0x007E9E00 (the two float reads at 0x007E9F39 and 0x007E9F52, neither's answer tested): a missing
/// volume or pitch cell leaves that value unread and the other of the pair read.
#[test]
fn load_row_0x007e9e00_reads_a_volume_and_a_pitch_apart() {
    let row = loaded(vec![
        text(SOUND_IMPACT_COLUMNS[0], "impact"),
        number(SOUND_IMPACT_COLUMNS[2], 2.0),
        text(SOUND_CESSATION_COLUMNS[0], "cessation"),
        number(SOUND_CESSATION_COLUMNS[1], 0.75),
    ]);
    assert_eq!((row.sound_impact_volume, row.sound_impact_pitch), (None, Some(2.0)));
    assert_eq!(
        (row.sound_cessation_volume, row.sound_cessation_pitch),
        (Some(0.75), None)
    );
    assert_eq!((row.sound_duration_volume, row.sound_duration_pitch), (None, None));
}

/// `LoadRow` 0x007E9E00 (`JZ` at 0x007E9E1D): with no table there is no cell to read, and the entry is left as it
/// was. Here that is a row of no cells: `Index::effect_row` hands the loader none when the install has no table.
#[test]
fn load_row_0x007e9e00_reads_nothing_where_there_are_no_cells() {
    let before = EffectRow {
        id: 7,
        sound_impact: "impact".to_owned(),
        sound_duration: "duration".to_owned(),
        sound_cessation: "cessation".to_owned(),
        ..EffectRow::default()
    };
    let mut row = before.clone();
    load_row(&Row(Vec::new()), &mut row);
    assert_eq!(row, before);
}

/// `load_row` beside `Index::effect_row`, which calls it on the row it took from the table: the sounds' numbers
/// alone are written, and the names, the flags and the models are as they were.
#[test]
fn load_row_0x007e9e00_leaves_the_rest_of_the_row() {
    let before = EffectRow {
        id: 7,
        tree: "tree".to_owned(),
        crust: true,
        sound_impact: "impact".to_owned(),
        sizes: vec![("model".to_owned(), 1.5)],
        ..EffectRow::default()
    };
    let mut row = before.clone();
    load_row(&Row(sound(SOUND_IMPACT_COLUMNS, "impact", 0.5, 2.0)), &mut row);
    let expected = EffectRow {
        sound_impact_volume: Some(0.5),
        sound_impact_pitch: Some(2.0),
        ..before
    };
    assert_eq!(row, expected);
}
