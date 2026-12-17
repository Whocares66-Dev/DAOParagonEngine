//! Character creation's requirements: the seeded characters, listed (`LoadSeededCharacters` 0x007BB090) and one put on
//! the screen (`UpdatePaperDollFromSeededCharacter` 0x007BB3A0).

use super::*;
use crate::game_modes::chargen::gui_char_gen_base::SelectKind;
use crate::game_modes::chargen::gui_paperdoll::{
    PortraitRecord, SEEDED_PORTRAIT_FLOATS, handle_message_update_paper_doll_from_seeded_character as pick,
};

/// Seven portrait floats counting up from `first`.
fn seven_floats(first: f32) -> Vec<f32> {
    (0..SEEDED_PORTRAIT_FLOATS).map(|i| first + i as f32).collect()
}

/// A read that the gate must keep from being made.
fn no_read(_: &str) -> Option<CharFields> {
    panic!("ReadCharFile is jumped over")
}

/// A load's case: its name, the list before, the files listed as the reader gives them, the file names of the list
/// after.
struct Load {
    case: &'static str,
    before: Vec<CharData>,
    files: Vec<Option<CharFields>>,
    after: Vec<CharData>,
}

/// When the seeded characters are loaded, the paperdoll shall immediately replace its list with one record a listed
/// file, in order: the file as read, or a new record where it cannot read it. [LoadSeededCharacters 0x007BB090:
/// DestroyAll at 0x007BB0E3, 0x007BB22F, 0x007B7A60 at 0x007BB247, 0x007BB27A, ReadCharFile at 0x007BB28E, 0x007BB370]
#[test]
fn the_seeded_list_is_one_record_a_file_in_order() {
    let file = |name, race| Some(seeded_file(name, race));
    let record = |name, race| CharData::from_read(seeded_file(name, race));
    let mut repeats = seeded_file("A", 1);
    repeats.abilities = vec![10, 11, 10];
    repeats.portrait = vec![0.5, 0.5, 1.0];
    #[rustfmt::skip]
    let cases = [
        Load { case: "three files", before: vec![], files: vec![file("A", 1), file("B", 2), file("C", 3)], after: vec![record("A", 1), record("B", 2), record("C", 3)], },
        Load { case: "a file it cannot read", before: vec![], files: vec![file("A", 1), None, file("C", 3)], after: vec![record("A", 1), CharData::default(), record("C", 3)], },
        Load { case: "a file as read, repeats dropped", before: vec![], files: vec![Some(repeats.clone())], after: vec![CharData::from_read(repeats)], },
        Load { case: "no file listed", before: vec![record("Old", 1)], files: vec![], after: vec![], },
        Load { case: "a second load replaces the first", before: vec![record("A", 1), record("B", 2)], files: vec![file("C", 3)], after: vec![record("C", 3)], },
    ];
    for Load {
        case,
        before,
        files,
        after,
    } in cases
    {
        let mut seeded = before;
        assert!(load_seeded(&mut seeded, true, files), "{case}: handled");
        assert_eq!(seeded, after, "{case}");
    }
    let mut seeded = Vec::new();
    let files = ["Z.chr", "a.chr", "Z.chr"].map(String::from).to_vec();
    let mut asked = Vec::new();
    handle_message_load_seeded_characters(&mut seeded, true, &files, |name| {
        asked.push(name.to_owned());
        Some(CharFields {
            filename: name.to_owned(),
            ..CharFields::default()
        })
    });
    assert_eq!(asked, files, "each read once by its name, in order");
    assert_eq!(
        seeded.iter().map(|c| c.filename.as_str()).collect::<Vec<_>>(),
        ["Z.chr", "a.chr", "Z.chr"]
    );
}

/// If the creation screen or its paperdoll is not up, then the paperdoll shall immediately empty its seeded list and
/// read no file. [LoadSeededCharacters 0x007BB090: 0x007BB0E3, 0x007BB0FE, 0x007BB10A, 0x007BB366, 0x007BB370]
#[test]
fn without_the_screens_paperdoll_the_seeded_list_is_emptied_and_nothing_read() {
    let mut seeded = vec![CharData::default(), CharData::from_read(seeded_file("Old", 1))];
    let files = ["a.chr", "b.chr"].map(String::from).to_vec();
    assert!(
        handle_message_load_seeded_characters(&mut seeded, false, &files, no_read),
        "handled"
    );
    assert!(seeded.is_empty());
}

/// When a seeded character is picked, the paperdoll shall immediately read its file again and choose gender, race,
/// class and background for its creature, only the last with the update. [UpdatePaperDollFromSeededCharacter
/// 0x007BB3A0: ReadCharFile at 0x007BB4CE, 0x007BB4F8, 0x007BB506, 0x007BB602]
#[test]
fn a_seeded_pick_chooses_the_files_gender_race_class_and_background() {
    struct Case<'a> {
        case: &'a str,
        read: Option<CharFields>,
        news: [i32; 4],
    }
    fn row<'a>(case: &'a str, read: Option<CharFields>, news: [i32; 4]) -> Case<'a> {
        Case { case, read, news }
    }

    let seeded = vec![CharData::from_read(seeded_file("A", 1))];
    let mut fresh = seeded_file("A", 2);
    fresh.gender = 2;
    fresh.class = 3;
    fresh.background = 4;

    let cases = [
        row("the file read again", Some(fresh), [2, 2, 3, 4]),
        row("a file it cannot read again", None, [0, 0, 0, 0]),
    ];
    for Case { case, read, news } in cases {
        let mut asked = None;
        let update = pick(&seeded, 0, Some(130), |name| {
            asked = Some(name.to_owned());
            read.clone()
        })
        .expect("handled");
        assert_eq!(asked.as_deref(), Some("A.chr"), "{case}: by the listed Filename");
        let kinds: Vec<SelectKind> = update.selects.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [
                SelectKind::Gender,
                SelectKind::Race,
                SelectKind::Class,
                SelectKind::Background
            ],
            "{case}"
        );
        assert_eq!(update.selects.map(|s| s.new), news, "{case}");
        assert!(update.selects.iter().all(|s| s.creature == 130 && s.old == 0), "{case}");
        assert_eq!(update.selects.map(|s| s.update), [false, false, false, true], "{case}");
        assert_eq!(
            update.selects[1].events().len(),
            usize::from(news[1] != 0),
            "{case}: nothing to unselect"
        );
    }
}

/// When a seeded character is picked, the paperdoll shall immediately load its head from the listed record's Filename,
/// not the file read again. [UpdatePaperDollFromSeededCharacter 0x007BB3A0: LoadHeadFromCharFile at 0x007BB630]
#[test]
fn a_seeded_picks_head_comes_from_the_listed_file() {
    let seeded = vec![
        CharData::from_read(seeded_file("A", 1)),
        CharData::from_read(seeded_file("B", 2)),
    ];
    let update = pick(&seeded, 1, Some(7), |_| Some(seeded_file("Z", 3))).expect("handled");
    assert_eq!(update.head_file, "B.chr");
}

/// When a seeded character is picked, the paperdoll shall immediately set the portrait from the listed record's first
/// seven floats, only where the file read again holds seven or more. [UpdatePaperDollFromSeededCharacter 0x007BB3A0:
/// 0x007BB654, 0x007BB657, 0x007BB663..0x007BB7BD, SavePortraitSettingsToPlayerChar at 0x007BB7C4]
#[test]
fn a_seeded_picks_portrait_is_the_listed_floats_where_the_read_holds_seven() {
    struct Case<'a> {
        case: &'a str,
        read: Option<CharFields>,
        portrait: Option<PortraitRecord>,
    }
    fn row<'a>(case: &'a str, read: Option<CharFields>, portrait: Option<PortraitRecord>) -> Case<'a> {
        Case { case, read, portrait }
    }

    let mut listed = seeded_file("A", 1);
    listed.portrait = seven_floats(1.0);
    let seeded = vec![CharData::from_read(listed)];
    let read_with = |portrait: Vec<f32>| {
        let mut file = seeded_file("A", 1);
        file.portrait = portrait;
        Some(file)
    };
    let listed_portrait = PortraitRecord {
        pitch: 1.0,
        yaw: 2.0,
        distance: 3.0,
        move_h: 4.0,
        move_v: 5.0,
        background: 6.0,
        expression: 7.0,
    };

    #[rustfmt::skip]
    let cases = [
        row("seven floats read again", read_with(seven_floats(20.0)), Some(listed_portrait)),
        row("six floats read again", read_with(seven_floats(20.0)[..SEEDED_PORTRAIT_FLOATS - 1].to_vec()), None),
        row("seven that repeat, read as six", read_with(vec![1.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), None),
        row("a file it cannot read again", None, None),
    ];
    for Case { case, read, portrait } in cases {
        let update = pick(&seeded, 0, Some(7), |_| read.clone()).expect("handled");
        assert_eq!(update.portrait, portrait, "{case}");
    }
}

/// If the picked index is not below the list's length or the creation screen has no paperdoll, then the paperdoll shall
/// immediately leave the pick unhandled and read nothing. [UpdatePaperDollFromSeededCharacter 0x007BB3A0: 0x007BB407,
/// 0x007BB430, 0x007BB43C, 0x007BB449, 0x007BB860]
#[test]
fn a_seeded_pick_past_the_list_or_without_the_paperdoll_is_unhandled() {
    // (case, the list, the index, the paperdoll's creature)
    struct Case<'a> {
        case: &'a str,
        list: &'a [CharData],
        index: u32,
        paperdoll: Option<u32>,
    }
    fn row<'a>(case: &'a str, list: &'a [CharData], index: u32, paperdoll: Option<u32>) -> Case<'a> {
        Case {
            case,
            list,
            index,
            paperdoll,
        }
    }

    let seeded = vec![CharData::from_read(seeded_file("A", 1))];
    let cases = [
        row("one past the list", &seeded, 1, Some(7)),
        row("u32::MAX", &seeded, u32::MAX, Some(7)),
        row("an empty list", &[], 0, Some(7)),
        row("no paperdoll", &seeded, 0, None),
    ];
    for Case {
        case,
        list,
        index,
        paperdoll,
    } in cases
    {
        assert_eq!(pick(list, index, paperdoll, no_read), None, "{case}");
    }
}
