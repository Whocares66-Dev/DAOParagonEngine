//! Character creation's requirements: what the paperdoll keeps of the player's picks (`Picks`, `GUIPaperdoll`'s
//! `CharData` 0x007B7A60), the record it writes (`WriteCharFile` 0x007BE490) and the record a character file reads back
//! as (`ReadCharFile` 0x007BA7F0).

use super::*;
use crate::game_modes::chargen::Picks;
use crate::game_modes::chargen::gui_paperdoll::{Hero, PortraitRecord};

/// The hero the writer is given.
fn hero() -> Hero {
    Hero {
        gender: 2,
        race: 3,
        class: 1,
        background: 4,
        name: "Tester".into(),
    }
}

/// The record written for `hero` with its head made, the picks and portrait given and the preset named.
fn written(picks: &Picks, portrait: &PortraitRecord, preset: &str) -> CharData {
    CharData::for_writing(Some(hero()), true, picks, portrait, preset).expect("a hero with its head")
}

/// A portrait with every field distinct, so a field in the wrong place shows.
const DISTINCT: PortraitRecord = PortraitRecord {
    pitch: 1.0,
    yaw: 2.0,
    distance: 3.0,
    move_h: 4.0,
    move_v: 5.0,
    background: 6.0,
    expression: 7.0,
};

/// When an attribute assignment comes, the paperdoll shall immediately add the points to its kept total (32-bit,
/// wrapping), keep a new one as given, and erase a kept one that comes to 0. [HandleMessage_CharGenAssignAttribute
/// 0x007B70C0: 0x005195F0 at 0x007B7100, 0x007B7107, 0x007B7139, 0x007B7149, 0x0050B600 at 0x007B7158, 0x007B7160]
#[test]
fn an_attribute_assigned_adds_to_its_kept_total_and_a_total_of_0_is_erased() {
    struct Case {
        case: &'static str,
        assigns: &'static [(u32, i32)],
        kept: &'static [(u32, i32)],
    }
    const fn row(case: &'static str, assigns: &'static [(u32, i32)], kept: &'static [(u32, i32)]) -> Case {
        Case { case, assigns, kept }
    }
    #[rustfmt::skip]
    const CASES: [Case; 10] = [
        row("new ones kept as given, 0 and negative too", &[(3, 2), (5, -1), (6, 0)], &[(3, 2), (5, -1), (6, 0)]),
        row("a kept one adds", &[(3, 2), (3, 3)], &[(3, 5)]),
        row("a negative amount takes points back", &[(3, 2), (3, 3), (3, -1)], &[(3, 4)]),
        row("a refund to 0 erases", &[(3, 2), (3, -2)], &[]),
        row("a kept one below 0 stays", &[(4, 1), (4, -3)], &[(4, -2)]),
        row("a kept 0 given 0 more is erased", &[(6, 0), (6, 0)], &[]),
        row("the sum wraps", &[(3, i32::MAX), (3, 1)], &[(3, i32::MIN)]),
        row("a wrap to 0 erases", &[(3, i32::MAX), (3, 1), (3, i32::MIN)], &[]),
        row("unsigned id order", &[(5, 1), (u32::MAX, 4), (2, 3), (4, 2)], &[(2, 3), (4, 2), (5, 1), (u32::MAX, 4)]),
        row("one assignment touches no other", &[(2, 1), (4, 1), (2, 1)], &[(2, 2), (4, 1)]),
    ];
    for Case { case, assigns, kept } in CASES {
        let mut picks = Picks::default();
        for &(attribute, points) in assigns {
            picks.assign_attribute(attribute, points);
        }
        assert_eq!(picks.attributes().collect::<Vec<_>>(), kept, "{case}");
    }
}

/// When an ability assignment comes, the paperdoll shall immediately add a non-negative id once, last, and take back
/// the id a negative one's negation names, the others' order kept. [HandleMessage_CharGenAssignAbility 0x007B8900:
/// 0x007B890D, 0x007B890F, VectorRemoveValue 0x004E9640, VectorContains 0x008663A0 at 0x007B8935, 0x007B8941]
#[test]
fn an_ability_assigned_is_kept_once_in_order_and_a_negative_takes_it_back() {
    struct Case {
        case: &'static str,
        assigns: &'static [i32],
        kept: &'static [u32],
    }
    const fn row(case: &'static str, assigns: &'static [i32], kept: &'static [u32]) -> Case {
        Case { case, assigns, kept }
    }
    const CASES: [Case; 7] = [
        row("each once, in the order first taken", &[9, 5, 9, 7, 5], &[9, 5, 7]),
        row("taken back", &[12, -12], &[]),
        row("taken back, the others' order kept", &[5, 7, 9, -7], &[5, 9]),
        row("taking back one never taken changes nothing", &[5, 9, -8], &[5, 9]),
        row("taken again it goes last", &[9, 5, 7, -5, 5], &[9, 7, 5]),
        row("ability 0 is added once", &[0, 0], &[0]),
        row("i32::MIN takes back its own bits", &[7, i32::MIN], &[7]),
    ];
    for Case { case, assigns, kept } in CASES {
        let mut picks = Picks::default();
        for &ability in assigns {
            picks.assign_ability(ability);
        }
        assert_eq!(picks.abilities(), kept, "{case}");
    }
}

/// When the character file is written, the paperdoll shall list the attributes by ascending unsigned id with their
/// points and the abilities in the order taken. [WriteCharFile 0x007BE490: 0x007BF5A9..0x007BF637,
/// 0x007BF6A4..0x007BF800; the map at +0xDC]
#[test]
fn the_written_picks_are_attributes_by_unsigned_id_and_abilities_as_taken() {
    let mut picks = Picks::default();
    for (attribute, points) in [(5, 1), (u32::MAX, 4), (2, 3), (4, 2)] {
        picks.assign_attribute(attribute, points);
    }
    for ability in [30, 10, 20] {
        picks.assign_ability(ability);
    }
    let record = written(&picks, &PortraitRecord::default(), "");
    assert_eq!(record.attribute_ids, [2, 4, 5, u32::MAX]);
    assert_eq!(record.attribute_points, [3, 2, 1, 4]);
    assert_eq!(record.abilities, [30, 10, 20]);
}

/// When the character file is written, the paperdoll shall write the hero's gender, race, class, background and name,
/// the seven portrait floats in the file's order as held, the preset named, and no file name. [WriteCharFile
/// 0x007BE490: 0x007BF466..0x007BF5A4, 0x007BF81B..0x007BFA43; GetPortraitBackground 0x007FE9A0 at 0x007FE9B7]
#[test]
fn the_written_record_carries_the_heros_values_and_the_portrait_as_held() {
    struct Case {
        case: &'static str,
        portrait: PortraitRecord,
        floats: [f32; 7],
    }
    const fn row(case: &'static str, portrait: PortraitRecord, floats: [f32; 7]) -> Case {
        Case { case, portrait, floats }
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        row("distinct fields in order", DISTINCT, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]),
        row("equal values all written", PortraitRecord { pitch: 0.0, yaw: 0.0, distance: 0.0, move_h: 0.0, move_v: 0.0, background: 0.0, expression: 0.0, }, [0.0; 7]),
        row("a background with a fraction", PortraitRecord { pitch: 0.0, yaw: 0.0, distance: 0.0, move_h: 0.0, move_v: 0.0, background: 2.75, expression: 0.0, }, [0.0, 0.0, 0.0, 0.0, 0.0, 2.75, 0.0]),
        row("a negative background", PortraitRecord { pitch: 0.0, yaw: 0.0, distance: 0.0, move_h: 0.0, move_v: 0.0, background: -3.5, expression: 0.0, }, [0.0, 0.0, 0.0, 0.0, 0.0, -3.5, 0.0]),
    ];
    for Case { case, portrait, floats } in CASES {
        let record = written(&Picks::default(), &portrait, "HM_CPS_P01.mop");
        assert_eq!(
            (
                record.gender,
                record.race,
                record.class,
                record.background,
                record.name.as_str()
            ),
            (2, 3, 1, 4, "Tester"),
            "{case}"
        );
        assert_eq!(record.portrait, floats, "{case}");
        assert_eq!(record.preset, "HM_CPS_P01.mop", "{case}");
        assert!(record.filename.is_empty(), "{case}");
    }
}

/// If the screen has no hero or no head recipe, then the paperdoll shall immediately write no character file.
/// [WriteCharFile 0x007BE490, its guard]
#[test]
fn no_file_is_written_without_a_hero_and_its_head() {
    struct Case {
        case: &'static str,
        has_hero: Is,
        has_head: Is,
        writes: Is,
    }
    const fn row(case: &'static str, has_hero: Is, has_head: Is, writes: Is) -> Case {
        Case {
            case,
            has_hero,
            has_head,
            writes,
        }
    }
    const CASES: [Case; 3] = [
        row("no hero", Is::No, Is::Yes, Is::No),
        row("no head", Is::Yes, Is::No, Is::No),
        row("both", Is::Yes, Is::Yes, Is::Yes),
    ];
    for Case {
        case,
        has_hero,
        has_head,
        writes,
    } in CASES
    {
        let record = CharData::for_writing(
            has_hero.yes().then(hero),
            has_head.yes(),
            &Picks::default(),
            &PortraitRecord::default(),
            "",
        );
        assert_eq!(record.is_some(), writes.yes(), "{case}");
    }
}

/// When a character file is read, the paperdoll shall immediately take the gender, race, class, background and name as
/// read and every attribute pair in the file's order, repeats kept. [ReadCharFile 0x007BA7F0: slot +0x54 at 0x007BA914,
/// 0x007BA94D, 0x007BA986, 0x007BA9C5, 0x007BAA0A; 0x007BAB69, 0x007BABA0]
#[test]
fn a_read_file_gives_its_single_fields_and_every_attribute_pair() {
    let read = CharData::from_read(CharFields {
        gender: 2,
        race: 7,
        class: 9,
        background: 11,
        name: "Ana Maria".into(),
        attributes: vec![(3, 2), (1, 2), (3, 5)],
        ..CharFields::default()
    });
    assert_eq!(
        (read.gender, read.race, read.class, read.background, read.name.as_str()),
        (2, 7, 9, 11, "Ana Maria")
    );
    assert_eq!(read.attribute_ids, [3, 1, 3]);
    assert_eq!(read.attribute_points, [2, 2, 5]);
}

/// When a character file is read, the paperdoll shall immediately keep each ability and each portrait float only at its
/// first sight, the rest shifted down. [ReadCharFile 0x007BA7F0: IndexOf at 0x007BAC9A, 0x007BACAB; 0x007BAD76,
/// 0x007BAD87]
#[test]
fn a_read_file_keeps_each_ability_and_portrait_float_once() {
    struct Case {
        case: &'static str,
        abilities: &'static [u32],
        portrait: &'static [f32],
        kept_abilities: &'static [u32],
        kept_portrait: &'static [f32],
    }
    const fn row(
        case: &'static str,
        abilities: &'static [u32],
        portrait: &'static [f32],
        kept_abilities: &'static [u32],
        kept_portrait: &'static [f32],
    ) -> Case {
        Case {
            case,
            abilities,
            portrait,
            kept_abilities,
            kept_portrait,
        }
    }
    #[rustfmt::skip]
    const CASES: [Case; 3] = [
        row("repeats later in the list", &[9, 4, 9, 7, 4], &[0.5, 0.25, 0.5, 1.0, 0.25, 2.0, 0.5], &[9, 4, 7], &[0.5, 0.25, 1.0, 2.0]),
        row("a flat portrait", &[5, 5, 6], &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5], &[5, 6], &[0.0, 1.0, 0.5]),
        row("no lists in the file", &[], &[], &[], &[]),
    ];
    for Case {
        case,
        abilities,
        portrait,
        kept_abilities,
        kept_portrait,
    } in CASES
    {
        let read = CharData::from_read(CharFields {
            abilities: abilities.to_vec(),
            portrait: portrait.to_vec(),
            ..CharFields::default()
        });
        assert_eq!(read.abilities, kept_abilities, "{case}");
        assert_eq!(read.portrait, kept_portrait, "{case}");
    }
}

/// When a character file is read, the paperdoll shall immediately keep the name it was read by as the record's Filename
/// and take no preset, so a written record reads back as itself but for its preset. [ReadCharFile 0x007BA7F0:
/// 0x007BADD0, no field 0x3D0FD; CharData 0x007B7A60 at 0x007B7BE4]
#[test]
fn a_read_file_keeps_its_name_as_filename_and_no_preset() {
    let mut picks = Picks::default();
    picks.assign_attribute(3, 2);
    picks.assign_ability(100011);
    let portrait = PortraitRecord {
        pitch: 0.1,
        yaw: 0.2,
        distance: 0.3,
        move_h: 0.4,
        move_v: 0.5,
        background: 0.6,
        expression: 0.7,
    };
    let record = written(&picks, &portrait, "HM_CPS_P01.mop");
    let read = CharData::from_read(CharFields {
        gender: record.gender,
        race: record.race,
        class: record.class,
        background: record.background,
        name: record.name.clone(),
        attributes: record
            .attribute_ids
            .iter()
            .copied()
            .zip(record.attribute_points.iter().copied())
            .collect(),
        abilities: record.abilities.clone(),
        portrait: record.portrait.clone(),
        filename: "a.chr".into(),
    });
    assert_eq!(read.filename, "a.chr");
    assert_eq!(read.preset, "", "no preset read");
    assert_eq!(
        read,
        CharData {
            preset: String::new(),
            filename: "a.chr".into(),
            ..record
        }
    );
    assert_eq!(read.seeded_portrait(), Some(portrait));
    assert_eq!(
        CharData::from_read(CharFields::default()),
        CharData::default(),
        "a file holding nothing is a new record"
    );
}

/// When the interface reads a character record by name, the paperdoll shall immediately answer its six fields, its
/// three lists by index and size, and nothing for another name. [CharData::CharData 0x007B7A60: 0x007B7BF8..0x007B7F61]
#[test]
fn a_character_record_answers_its_named_members_and_no_other() {
    struct Case {
        case: &'static str,
        path: &'static [&'static str],
        answer: Option<&'static str>,
        new_answer: Option<&'static str>,
    }
    const fn row(
        case: &'static str,
        path: &'static [&'static str],
        answer: Option<&'static str>,
        new_answer: Option<&'static str>,
    ) -> Case {
        Case {
            case,
            path,
            answer,
            new_answer,
        }
    }
    const CASES: [Case; 18] = [
        row("Gender", &["Gender"], Some("2"), Some("0")),
        row("Race", &["Race"], Some("1"), Some("0")),
        row("Class", &["Class"], Some("3"), Some("0")),
        row("Background", &["Background"], Some("5"), Some("0")),
        row("Name", &["Name"], Some("Tester"), Some("")),
        row("Filename", &["Filename"], Some("seed.chr"), Some("")),
        row("an attribute id", &["AttributeIDs", "1"], Some("4"), None),
        row("an attribute's points", &["AttributePoints", "1"], Some("-1"), None),
        row("an ability", &["Abilities", "2"], Some("9"), None),
        row("past an ability list's end", &["Abilities", "3"], None, None),
        row("past the attribute ids' end", &["AttributeIDs", "2"], None, None),
        row("the portrait floats have no name", &["Portrait"], None, None),
        row("nor by index", &["Portrait", "0"], None, None),
        row("another name for them", &["PortraitFloats"], None, None),
        row("the preset has no name", &["Preset"], None, None),
        row("a name's case matters", &["gender"], None, None),
        row("an empty name", &[""], None, None),
        row("a single member by index", &["Gender", "0"], None, None),
    ];
    struct Count {
        case: &'static str,
        list: &'static str,
        size: Option<usize>,
        new_size: Option<usize>,
    }
    const fn count_row(case: &'static str, list: &'static str, size: Option<usize>, new_size: Option<usize>) -> Count {
        Count {
            case,
            list,
            size,
            new_size,
        }
    }
    const COUNTS: [Count; 5] = [
        count_row("AttributeIDs", "AttributeIDs", Some(2), Some(0)),
        count_row("AttributePoints", "AttributePoints", Some(2), Some(0)),
        count_row("Abilities", "Abilities", Some(3), Some(0)),
        count_row("a single member", "Gender", None, None),
        count_row("the portrait floats", "Portrait", None, None),
    ];

    let d = CharData {
        gender: 2,
        race: 1,
        class: 3,
        background: 5,
        name: "Tester".into(),
        filename: "seed.chr".into(),
        attribute_ids: vec![1, 4],
        attribute_points: vec![2, -1],
        abilities: vec![7, 8, 9],
        portrait: vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7],
        preset: "HM_CPS_P01.mop".into(),
    };
    let new = CharData::default();
    for Case {
        case,
        path,
        answer,
        new_answer,
    } in CASES
    {
        assert_eq!(d.get(path).as_deref(), answer, "{case}");
        assert_eq!(new.get(path).as_deref(), new_answer, "a new record: {case}");
    }
    for Count {
        case,
        list,
        size,
        new_size,
    } in COUNTS
    {
        assert_eq!(d.count(list), size, "{case}");
        assert_eq!(new.count(list), new_size, "a new record: {case}");
    }
    assert_eq!(new.seeded_portrait(), None, "a new record holds no portrait");
}
