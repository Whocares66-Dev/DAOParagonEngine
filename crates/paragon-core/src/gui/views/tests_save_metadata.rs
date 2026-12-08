use super::super::{
    BACKGROUND_NAMES_TABLE, CLASS_NAME_HASH, CLASSES_TABLE, GENDER_NAME_HASH, GENDERS_TABLE, HeroEntry,
    RACE_LABEL_HASH, RACES_TABLE, SaveView, read_meta_background, read_meta_class, read_meta_gender, read_meta_name,
};

/// `HeroInfo::ReadMetaName` (0x006CC090) reads the `.das.met`'s character name (field 0x41A7) into the hero's Name:
/// the list shows the name as typed, not the folder the character is saved under.
#[test]
fn read_meta_name_0x006cc090_is_the_metas_character_name() {
    assert_eq!(read_meta_name("Lyna Mahariel", "LynaMahariel"), "Lyna Mahariel");
    assert_eq!(read_meta_name("Aeducan", "Hero"), "Aeducan");
    let entry = HeroEntry {
        name: read_meta_name("Lyna Mahariel", "LynaMahariel"),
        folder: "LynaMahariel".into(),
        ..Default::default()
    };
    assert_eq!(entry.field(&["Name"]).as_deref(), Some("Lyna Mahariel"));
}

/// A `.das.met` with no field 0x41A7 reads the read's default, the empty string (0x006CC0B3), as no `.das.met` at
/// all leaves Name; `SaveLoadProxy::AddHero` (0x006CEEFF, 0x006CEF0E) then gives the empty Name the character's
/// folder.
#[test]
fn read_meta_name_0x006cc090_leaves_an_absent_name_to_the_folder() {
    assert_eq!(read_meta_name("", "Lyna"), "Lyna");
    assert_eq!(read_meta_name("", ""), "");
}

/// A genders' table of one row, ID 2, whose `Name` is string 700, as the table's int getter by row ID and column
/// hash answers it; any other table, row or column has no cell.
fn gender_name(table: i32, row: i32, column: u32) -> Option<u32> {
    (table == GENDERS_TABLE && row == 2 && column == GENDER_NAME_HASH).then_some(700)
}

/// A talk table of string 700 alone.
fn gender_text(id: u32) -> Option<String> {
    (id == 700).then(|| "Female".to_owned())
}

/// `HeroInfo::ReadMetaGender` (0x006CC570) asks the genders' table (92, 0x006CC630) for the row whose ID is the
/// `.das.met`'s gender (0x006CC64C) in the column of hash 0xB22D0123 (0x006CC647), once.
#[test]
fn read_meta_gender_0x006cc570_asks_the_genders_table_for_the_metas_row_and_the_name_column() {
    let asked = std::cell::RefCell::new(Vec::new());
    read_meta_gender(
        2,
        |table, row, column| {
            asked.borrow_mut().push((table, row, column));
            None
        },
        |_| None,
    );
    assert_eq!(*asked.borrow(), [(92, 2, 0xB22D_0123)]);
    assert_eq!((GENDERS_TABLE, GENDER_NAME_HASH), (92, 0xB22D_0123));
}

/// The id the getter writes becomes the hero's gender's string (0x006CC655 to 0x006CC66E): the list shows its text.
#[test]
fn read_meta_gender_0x006cc570_is_the_string_the_tables_name_cell_names() {
    assert_eq!(read_meta_gender(2, gender_name, gender_text), "Female");
    let entry = HeroEntry {
        gender: read_meta_gender(2, gender_name, gender_text),
        ..Default::default()
    };
    assert_eq!(entry.field(&["Gender"]).as_deref(), Some("Female"));
}

/// With no genders' table (`JZ` at 0x006CC63B) or no such row or cell (`JZ` at 0x006CC653) the gender stays the
/// empty string it was first made (0x006CC599), and no string is looked up; an id the talk table has no text for
/// gives a string with no text: the gender is empty.
#[test]
fn read_meta_gender_0x006cc570_is_empty_where_the_table_has_no_such_cell_or_the_string_no_text() {
    let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
    assert_eq!(read_meta_gender(3, gender_name, no_string), "");
    assert_eq!(read_meta_gender(2, |_, _, _| None, no_string), "");
    // A `.das.met` without the field reads 0 (0x006CC5FB), a row like any other.
    assert_eq!(read_meta_gender(0, gender_name, no_string), "");
    assert_eq!(read_meta_gender(2, |_, _, _| Some(701), gender_text), "");
}

/// A classes' table of one row, ID 1, whose `NameStrRef` is string 900, and a row 0 whose is string 901, as the
/// table's int getter by row ID and column hash answers it; any other table, row or column has no cell.
fn class_name(table: i32, row: i32, column: u32) -> Option<u32> {
    match (table == CLASSES_TABLE && column == CLASS_NAME_HASH, row) {
        (true, 1) => Some(900),
        (true, 0) => Some(901),
        _ => None,
    }
}

/// A talk table of strings 900 and 901.
fn class_text(id: u32) -> Option<String> {
    match id {
        900 => Some("Warrior".to_owned()),
        901 => Some("Zero".to_owned()),
        _ => None,
    }
}

/// `SaveLoadProxy::ReadMetaClass` (0x006CC300) asks the classes' table (3, 0x006CC3C9) for the row whose ID is the
/// `.das.met`'s class (0x006CC3E1) in the column of hash 0x3273F70D (0x006CC3E3), once.
#[test]
fn read_meta_class_0x006cc300_asks_the_classes_table_for_the_metas_row_and_the_name_column() {
    let asked = std::cell::RefCell::new(Vec::new());
    read_meta_class(
        1,
        |table, row, column| {
            asked.borrow_mut().push((table, row, column));
            None
        },
        |_| None,
    );
    assert_eq!(*asked.borrow(), [(CLASSES_TABLE, 1, CLASS_NAME_HASH)]);
    assert_eq!((CLASSES_TABLE, CLASS_NAME_HASH), (3, 0x3273_F70D));
}

/// The id the getter writes becomes the hero's class's string (0x006CC3F1 to 0x006CC40D): the list shows its text.
#[test]
fn read_meta_class_0x006cc300_is_the_string_the_tables_name_cell_names() {
    let entry = HeroEntry {
        class: read_meta_class(1, class_name, class_text),
        ..Default::default()
    };
    assert_eq!(entry.field(&["Class"]).as_deref(), Some("Warrior"));
}

/// With no classes' table (`JZ` at 0x006CC3D2) the class stays the empty string it was first made (0x006CC325), and
/// no string is looked up; with no row of that ID or no `NameStrRef` cell (`JZ` at 0x006CC3EF) the class is empty;
/// an id the talk table has no text for gives an empty class too.
#[test]
fn read_meta_class_0x006cc300_is_empty_where_the_table_has_no_such_cell() {
    let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
    assert_eq!(read_meta_class(1, |_, _, _| None, no_string), "");
    assert_eq!(read_meta_class(7, class_name, no_string), "");
    assert_eq!(read_meta_class(1, |_, _, _| Some(902), class_text), "");
}

/// A `.das.met` without the class field reads 0 (0x006CC38B), and row ID 0 is looked up like any other: a table
/// that has a row 0 names it.
#[test]
fn read_meta_class_0x006cc300_looks_up_row_0_for_an_absent_class() {
    assert_eq!(read_meta_class(0, class_name, class_text), "Zero");
}

/// A races' table of one row, ID 4, whose `Label` is "Name", as the table's string getter by row ID and column hash
/// answers it. The label is a column's name whose hash the exe itself holds: `Name` is 0xB22D0123 (0x006CC647).
fn race_label(table: i32, row: i32, column: u32) -> Option<String> {
    (table == RACES_TABLE && row == 4 && column == RACE_LABEL_HASH).then(|| "Name".to_owned())
}

/// A backgrounds' names' table of one row, ID 6, whose cell in the column named `name` is string 800.
fn background_name(table: i32, row: i32, column: u32) -> Option<u32> {
    (table == BACKGROUND_NAMES_TABLE && row == 6 && column == GENDER_NAME_HASH).then_some(800)
}

/// A talk table of string 800 alone.
fn background_text(id: u32) -> Option<String> {
    (id == 800).then(|| "Dalish Elf".to_owned())
}

/// The column the names' table is asked for when the race's label is `label`.
fn background_column(label: &str) -> u32 {
    let asked = std::cell::Cell::new(None);
    read_meta_background(
        4,
        6,
        |_, _, _| Some(label.to_owned()),
        |_, _, column| {
            asked.set(Some(column));
            None
        },
        |_| None,
    );
    asked.get().expect("the names' table is asked")
}

/// `HeroInfo::ReadMetaBackground` (0x006CC6A0) asks the races' table (5, 0x006CC7A1) for the row whose ID is the
/// `.das.met`'s race (0x006CC7D9) in the column of hash 0xB49CA166 (0x006CC7E7), once.
#[test]
fn read_meta_background_0x006cc6a0_asks_the_races_table_for_the_metas_race_and_the_label_column() {
    let asked = std::cell::RefCell::new(Vec::new());
    read_meta_background(
        4,
        6,
        |table, row, column| {
            asked.borrow_mut().push((table, row, column));
            None
        },
        |_, _, _| None,
        |_| None,
    );
    assert_eq!(*asked.borrow(), [(5, 4, 0xB49C_A166)]);
    assert_eq!((RACES_TABLE, RACE_LABEL_HASH), (5, 0xB49C_A166));
}

/// The names' table (210, 0x006CC7B4) is asked for the row whose ID is the `.das.met`'s background (`PUSH EBX` at
/// 0x006CC829) in the column whose hash is the CRC-32 of the label's UTF-16 text (0x006CC820), once: a race
/// labelled `name` asks for the column whose hash the exe holds for `Name`, and one labelled `label` for
/// 0xB49CA166.
#[test]
fn read_meta_background_0x006cc6a0_asks_the_names_table_for_the_metas_background_in_the_labels_column() {
    let asked = std::cell::RefCell::new(Vec::new());
    read_meta_background(
        4,
        6,
        |_, _, _| Some("name".to_owned()),
        |table, row, column| {
            asked.borrow_mut().push((table, row, column));
            None
        },
        |_| None,
    );
    assert_eq!(*asked.borrow(), [(210, 6, 0xB22D_0123)]);
    assert_eq!(BACKGROUND_NAMES_TABLE, 210);
    assert_eq!(background_column("label"), 0xB49C_A166);
}

/// The label is lowered before it is hashed (`String::ToLowerAscii` 0x004C3970 at 0x006CC809), A to Z alone
/// (`CMP AX, 0x19` at 0x004C39FE): any ASCII case names one column, and no other letter is folded.
#[test]
fn read_meta_background_0x006cc6a0_lowers_the_labels_a_to_z_alone() {
    for label in ["name", "Name", "NAME", "nAmE"] {
        assert_eq!(background_column(label), GENDER_NAME_HASH, "{label}");
    }
    assert_ne!(background_column("É"), background_column("é"));
    // The hash is of the whole text as it stands: nothing is trimmed.
    assert_ne!(background_column("name "), GENDER_NAME_HASH);
}

/// The id the names' table's getter writes becomes the hero's background's string (0x006CC848 to 0x006CC861): the
/// list shows its text.
#[test]
fn read_meta_background_0x006cc6a0_is_the_string_the_names_cell_names() {
    assert_eq!(
        read_meta_background(4, 6, race_label, background_name, background_text),
        "Dalish Elf"
    );
    let entry = HeroEntry {
        background: read_meta_background(4, 6, race_label, background_name, background_text),
        ..Default::default()
    };
    assert_eq!(entry.field(&["Background"]).as_deref(), Some("Dalish Elf"));
    // An id the talk table has no text for gives a string with no text.
    assert_eq!(
        read_meta_background(4, 6, race_label, |_, _, _| Some(801), background_text),
        ""
    );
}

/// A race with no label (`JZ` at 0x006CC7FE) leaves the background the empty string it was first made (0x006CC6DC):
/// the names' table is not asked and no string is looked up.
#[test]
fn read_meta_background_0x006cc6a0_is_empty_where_the_race_has_no_label() {
    let no_name = |_: i32, _: i32, _: u32| -> Option<u32> { panic!("no cell is asked for without a label") };
    let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a label") };
    assert_eq!(read_meta_background(5, 6, race_label, no_name, no_string), "");
    // A `.das.met` without the field reads 0 (0x006CC73F), a row like any other.
    assert_eq!(read_meta_background(0, 6, race_label, no_name, no_string), "");
    // No races' table at all (`JZ` at 0x006CC7C2).
    assert_eq!(read_meta_background(4, 6, |_, _, _| None, no_name, no_string), "");
}

/// With no such row or cell in the names' table (`JZ` at 0x006CC846), or no names' table (`JZ` at 0x006CC7CA), the
/// background stays empty and no string is looked up.
#[test]
fn read_meta_background_0x006cc6a0_is_empty_where_the_names_table_has_no_such_cell() {
    let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
    assert_eq!(read_meta_background(4, 7, race_label, background_name, no_string), "");
    assert_eq!(read_meta_background(4, 0, race_label, background_name, no_string), "");
    assert_eq!(read_meta_background(4, 6, race_label, |_, _, _| None, no_string), "");
    // A label naming a column the table lacks finds no cell.
    let other = |_: i32, _: i32, _: u32| Some("Label".to_owned());
    assert_eq!(read_meta_background(4, 6, other, background_name, no_string), "");
}

/// The name read is assigned over the destination (wstring operator= at 0x006CC0EB): the Name is the meta's text
/// alone, with nothing of the folder or a name before it.
#[test]
fn read_meta_name_0x006cc090_replaces_the_name_whole() {
    let mut entry = HeroEntry {
        name: "Lyna".into(),
        folder: "Lyna".into(),
        ..Default::default()
    };
    entry.name = read_meta_name("Ana", &entry.folder);
    assert_eq!(entry.name, "Ana");
    assert_eq!(
        read_meta_name(" ", "Lyna"),
        " ",
        "a name of a space is a name, not an absent one"
    );
}

/// The Name ReadMetaName fills is only shown: choosing the hero makes its folder current (`ResetForPregame`
/// 0x006D086F, `ImportHeroFromSave` 0x006D18B4), so a name a folder cannot hold still finds its saves.
#[test]
fn read_meta_name_0x006cc090_leaves_the_list_keyed_by_folder() {
    let hero = |character: &str, folder: &str| HeroEntry {
        name: read_meta_name(character, folder),
        folder: folder.into(),
        ..Default::default()
    };
    let mut v = SaveView {
        heroes: vec![hero("Lyna: the Dalish", "Lyna_ the Dalish"), hero("", "Surana")],
        ..Default::default()
    };
    v.reset_for_pregame();
    assert_eq!(v.hero, "Lyna_ the Dalish");
    assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| None));
    assert_eq!(v.hero, "Surana");
    assert_eq!(v.heroes[0].name, "Lyna: the Dalish");
    assert_eq!(v.heroes[1].name, "Surana");
}
