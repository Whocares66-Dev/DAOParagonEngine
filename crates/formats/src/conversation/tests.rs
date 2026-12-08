use super::*;
use crate::gff4::{GENERIC, LIST, REFERENCE, STRUCT};
use crate::plot::tests::{At, Builder, GENERIC_REFS, S32, STRING, STRUCT_REFS, TLK, U8, U32};

/// The templates of the test conversations: the top, a plot check, a switch, a line with every field, a reply
/// with only a text and children, a line with only a cut, a named cut and a cut of its own.
struct Shapes {
    top: u16,
    check: u16,
    switch: u16,
    full: u16,
    bare_reply: u16,
    cut_only: u16,
    named: u16,
    own: u16,
}

fn shapes(b: &mut Builder) -> Shapes {
    // The templates are numbered in the order they are added: the top's end names the check, 1.
    let top = b.template(
        *b"CONV",
        &[
            (STARTING_LIST, U32, LIST),
            (LINE_LIST, GENERIC, GENERIC_REFS),
            (END, 1, STRUCT | REFERENCE),
            (VOICE_BANK, STRING, 0),
        ],
    );
    let check = b.template(
        *b"PLOT",
        &[
            (PLOT_GUID, STRING, 0),
            (PLOT_FLAG, S32, 0),
            (PLOT_TEST, U8, 0),
            (SCRIPT, STRING, 0),
            (SCRIPT_PARAMETER, S32, 0),
        ],
    );
    let switch = b.template(*b"IMAP", &[(SWITCH_TAG, STRING, 0), (SWITCH_VALUE, S32, 0)]);
    let full = b.template(
        *b"NTRY",
        &[
            (LINE_TEXT, TLK, 0),
            (LINE_SPEAKER, STRING, 0),
            (LINE_LISTENER, STRING, 0),
            (LINE_ICON, S32, 0),
            (LINE_VISIBILITY, S32, 0),
            (LINE_AMBIENT, U8, 0),
            (LINE_CONDITION, check, STRUCT | REFERENCE),
            (LINE_ACTION, check, STRUCT | REFERENCE),
            (LINE_CUT, GENERIC, REFERENCE),
            (LINE_ANIMATION, U32, 0),
            (LINE_SKIP, U8, 0),
            (LINE_FAST_PATH, U8, 0),
            (LINE_NO_VO_IN_GAME, U8, 0),
            (LINE_REVERT_ANIMATION, U8, 0),
            (LINE_SLIDE_SHOW_TEXTURE, STRING, 0),
            (STAGE_NAME, STRING, 0),
            (STAGE_AT_CURRENT_LOCATION, U8, 0),
            (LINE_CHILDREN, U32, LIST),
            (LINE_ACTIVE, switch, STRUCT_REFS),
        ],
    );
    let bare_reply = b.template(*b"RPLY", &[(LINE_TEXT, TLK, 0), (LINE_CHILDREN, U32, LIST)]);
    let cut_only = b.template(*b"NTRY", &[(LINE_CUT, GENERIC, REFERENCE)]);
    let named = b.template(*b"CUTR", &[(LINE_CUT_RES_REF, STRING, 0)]);
    let own = b.template(*b"CUT ", &[(LINE_CUT_RES_REF, STRING, 0)]);
    Shapes {
        top,
        check,
        switch,
        full,
        bare_reply,
        cut_only,
        named,
        own,
    }
}

/// A plot check with every field set.
fn check(b: &mut Builder, k: &Shapes, plot: &str, flag: i32, test: u8, script: &str, parameter: i32) -> At {
    let at = b.add(k.check);
    b.string(at, PLOT_GUID, plot);
    b.u32(at, PLOT_FLAG, flag as u32);
    b.u8(at, PLOT_TEST, test);
    b.string(at, SCRIPT, script);
    b.u32(at, SCRIPT_PARAMETER, parameter as u32);
    at
}

/// A conversation of four elements: an NPC's line with every field, a player's with only a text and children, an
/// NPC's holding its own cut, and a plot check, which is no line; two starts, an end and a voice bank.
fn four_elements() -> Vec<u8> {
    let mut b = Builder::new(*b"CONV", *b"V0.1");
    let k = shapes(&mut b);
    let root = b.add(k.top);
    let first = b.add(k.full);
    let reply = b.add(k.bare_reply);
    let third = b.add(k.cut_only);
    let stray = check(&mut b, &k, "", 0, 1, "", 0);
    b.generic_list(root, LINE_LIST, &[first, reply, third, stray]);
    b.list(root, STARTING_LIST, &[0, 2]);
    let end = check(&mut b, &k, "ABCDEF", 9, 0, "", 0);
    b.u32(root, END, end.offset);
    b.string(root, VOICE_BANK, "bhm600_mouse");

    b.tlk(first, LINE_TEXT, 390_762);
    b.string(first, LINE_SPEAKER, "OWNER");
    b.string(first, LINE_LISTENER, "PLAYER");
    b.u32(first, LINE_ICON, 3);
    b.u32(first, LINE_VISIBILITY, 2);
    b.u8(first, LINE_AMBIENT, 255);
    let condition = check(&mut b, &k, "7F0D8B7B630644D3BB8DC50023550AB7", 5, 0, "", 0);
    b.u32(first, LINE_CONDITION, condition.offset);
    let action = check(&mut b, &k, "", 0, 1, "gen00pt_party", -4);
    b.u32(first, LINE_ACTION, action.offset);
    let cut = b.add(k.named);
    b.string(cut, LINE_CUT_RES_REF, "390762");
    b.generic(first, LINE_CUT, cut);
    b.u32(first, LINE_ANIMATION, 820);
    b.u8(first, LINE_SKIP, 255);
    b.u8(first, LINE_FAST_PATH, 1);
    b.u8(first, LINE_NO_VO_IN_GAME, 255);
    b.u8(first, LINE_REVERT_ANIMATION, 255);
    b.string(first, LINE_SLIDE_SHOW_TEXTURE, "ss_shield.dds");
    b.string(first, STAGE_NAME, "stage_a");
    b.u8(first, STAGE_AT_CURRENT_LOCATION, 1);
    b.list(first, LINE_CHILDREN, &[1]);
    let on = b.add(k.switch);
    b.string(on, SWITCH_TAG, "bhm600cr_mouse_human");
    b.u32(on, SWITCH_VALUE, 1);
    let left = b.add(k.switch);
    b.string(left, SWITCH_TAG, "");
    b.u32(left, SWITCH_VALUE, 0);
    b.list(first, LINE_ACTIVE, &[on.offset, left.offset]);

    b.tlk(reply, LINE_TEXT, gff4::NULL);
    b.list(reply, LINE_CHILDREN, &[2]);

    let own = b.add(k.own);
    b.string(own, LINE_CUT_RES_REF, "");
    b.generic(third, LINE_CUT, own);
    b.bytes()
}

/// A line shall give every field as the file has it: who says it and to whom, its text, icon, visibility and
/// play flags, its condition and action, its cut by name, its stage, the lines that may follow and the objects it
/// switches, a switch of 0 among them.
#[test]
fn a_line_gives_every_field_as_the_file_has_it() {
    let c = Conversation::parse(&four_elements()).unwrap();
    let line = c.lines[0].as_ref().unwrap();
    assert_eq!(line.kind, Kind::Npc);
    assert_eq!(line.text.as_ref().map(|t| t.strref), Some(390_762));
    assert_eq!(
        (
            line.speaker.as_deref(),
            line.listener.as_deref(),
            line.icon,
            line.visibility,
            line.ambient
        ),
        (Some("OWNER"), Some("PLAYER"), Some(3), Some(2), Some(255))
    );
    assert_eq!(
        line.condition,
        Some(PlotCheck {
            plot: Some("7F0D8B7B630644D3BB8DC50023550AB7".into()),
            flag: Some(5),
            test: Some(0),
            script: Some(String::new()),
            parameter: Some(0),
        })
    );
    let action = line.action.as_ref().unwrap();
    assert_eq!(
        (action.script.as_deref(), action.parameter, action.test),
        (Some("gen00pt_party"), Some(-4), Some(1))
    );
    assert_eq!(line.cut, Some(Cut::Named(Some("390762".into()))));
    assert_eq!(
        (
            line.animation,
            line.skip,
            line.fast_path,
            line.no_vo_in_game,
            line.revert_animation
        ),
        (Some(820), Some(255), Some(1), Some(255), Some(255))
    );
    assert_eq!(
        (
            line.slide_show_texture.as_deref(),
            line.stage_name.as_deref(),
            line.stage_at_current_location
        ),
        (Some("ss_shield.dds"), Some("stage_a"), Some(1))
    );
    assert_eq!(line.children, [1]);
    assert_eq!(
        line.switches
            .iter()
            .map(|s| (s.tag.as_deref(), s.value.and_then(Switch::of)))
            .collect::<Vec<_>>(),
        [
            (Some("bhm600cr_mouse_human"), Some(Switch::ActivateAtStart)),
            (Some(""), None)
        ]
    );
}

/// A field a line lacks shall be none, a struct it lacks no check and no cut, and a list it lacks empty: the exe
/// then takes its own defaults, which the fields' docs name.
#[test]
fn a_field_a_line_lacks_is_none_and_a_list_it_lacks_is_empty() {
    let c = Conversation::parse(&four_elements()).unwrap();
    let reply = c.lines[1].as_ref().unwrap();
    assert_eq!(reply.kind, Kind::Player);
    assert_eq!(reply.text.as_ref().map(|t| t.strref), Some(gff4::NULL));
    assert_eq!(
        (reply.speaker.as_deref(), reply.icon, reply.animation, reply.skip),
        (None, None, None, None)
    );
    assert!(reply.condition.is_none() && reply.action.is_none() && reply.cut.is_none());
    assert_eq!(reply.children, [2]);
    assert!(reply.switches.is_empty());
}

/// A cut held in the line shall be told apart from one named by its template, and given as its struct; an element
/// of the line list that is no line shall be none while the others keep the file's indices.
#[test]
fn a_cut_held_in_the_line_is_given_as_its_struct_and_an_element_that_is_no_line_is_none() {
    let bytes = four_elements();
    let c = Conversation::parse(&bytes).unwrap();
    assert_eq!(c.lines.len(), 4);
    assert_eq!(c.lines[2].as_ref().and_then(|l| l.cut.clone()), Some(Cut::InLine));
    assert!(c.lines[3].is_none());
    let file = gff4::File::parse(&bytes).unwrap();
    assert_eq!(line_cut(&file, 2).map(|s| s.label()), Some("CUT"));
    assert!(line_cut(&file, 0).is_none() && line_cut(&file, 1).is_none() && line_cut(&file, 9).is_none());
}

#[test]
fn a_generic_string_element_keeps_its_index_without_becoming_a_line() {
    let mut bytes = four_elements();
    let file = gff4::File::parse(&bytes).unwrap();
    let root = file.root().unwrap();
    let data = file.data_offset();
    let first = data + slot_word(&bytes, &root, LINE_LIST).unwrap() as usize + 4;
    let voice_bank = slot_word(&bytes, &root, VOICE_BANK).unwrap();
    let second = first + 8;
    bytes[second..second + 4].copy_from_slice(&u32::from(STRING).to_le_bytes());
    bytes[second + 4..second + 8].copy_from_slice(&voice_bank.to_le_bytes());

    let file = gff4::File::parse(&bytes).unwrap();
    let list = file.root().unwrap().list(LINE_LIST).unwrap();
    assert!(matches!(list.get(1), Some(gff4::Value::String(s)) if s == "bhm600_mouse"));
    let conversation = Conversation::of(&file);
    assert_eq!(conversation.lines.len(), 4);
    assert!(conversation.lines[1].is_none());
    assert!(line_cut(&file, 1).is_none());
    assert_eq!(line_cut(&file, 2).map(|s| s.label()), Some("CUT"));
}

/// A line shall have a cut where its cut field names a struct, whatever the struct holds (`LineHasCut` 0x007EFC30
/// tests the reference alone), each line by its own reference's type word (`Gff4::BlockRef::ReadDword` 0x004DB360):
/// a CUTR whose name is a null string is a cut of the empty name (`GetLineCutResRef` 0x007EFD80); a cut field whose
/// reference is null is no cut. A string field whose reference is null, a speaker's or a switch's tag, is the empty
/// string (`GetLineSpeakerTag` 0x007F03D0, `GetLineActiveKeyTag` 0x007EFEF0), a switch's value is its whole word
/// (`GetLineActiveValueTag` 0x007EFF80), and a conversation whose end struct is null has no end (`EndPlotGuid`
/// 0x007EEF90).
#[test]
fn a_cut_is_its_fields_reference_and_a_null_string_is_empty() {
    let mut b = Builder::new(*b"CONV", *b"V0.1");
    let k = shapes(&mut b);
    let root = b.add(k.top);
    let unnamed = b.add(k.full);
    let held = b.add(k.cut_only);
    let named = b.add(k.cut_only);
    let none = b.add(k.cut_only);
    b.generic_list(root, LINE_LIST, &[unnamed, held, named, none]);
    b.u32(root, END, gff4::NULL);

    let cut = b.add(k.named);
    b.u32(cut, LINE_CUT_RES_REF, gff4::NULL);
    b.generic(unnamed, LINE_CUT, cut);
    b.u32(unnamed, LINE_SPEAKER, gff4::NULL);
    let switch = b.add(k.switch);
    b.u32(switch, SWITCH_TAG, gff4::NULL);
    b.u32(switch, SWITCH_VALUE, u32::MAX);
    b.list(unnamed, LINE_ACTIVE, &[switch.offset]);

    let own = b.add(k.own);
    b.generic(held, LINE_CUT, own);
    let by_name = b.add(k.named);
    b.string(by_name, LINE_CUT_RES_REF, "cs_a");
    b.generic(named, LINE_CUT, by_name);
    let mut nowhere = b.add(k.named);
    nowhere.offset = gff4::NULL;
    b.generic(none, LINE_CUT, nowhere);

    let c = Conversation::parse(&b.bytes()).unwrap();
    let cut_of = |i: usize| c.lines[i].as_ref().and_then(|l| l.cut.clone());
    assert_eq!(
        (cut_of(0), cut_of(1), cut_of(2), cut_of(3)),
        (
            Some(Cut::Named(Some(String::new()))),
            Some(Cut::InLine),
            Some(Cut::Named(Some("cs_a".into()))),
            None
        )
    );
    let line = c.lines[0].as_ref().unwrap();
    assert_eq!(line.speaker.as_deref(), Some(""));
    assert_eq!(
        line.switches,
        [LineSwitch {
            tag: Some(String::new()),
            value: Some(-1)
        }]
    );
    assert_eq!(c.end, None);
}

/// The conversation shall give the lines it opens with, first to last, its end action with the value its flag is
/// set to, and its voice bank.
#[test]
fn the_starts_the_end_and_the_voice_bank_are_read() {
    let c = Conversation::parse(&four_elements()).unwrap();
    assert_eq!(c.starts, [0, 2]);
    let end = c.end.unwrap();
    assert_eq!(
        (end.plot.as_deref(), end.flag, end.test),
        (Some("ABCDEF"), Some(9), Some(0))
    );
    assert_eq!(c.voice_bank.as_deref(), Some("bhm600_mouse"));
}

/// A switch's value shall name when and which way its object is switched, 0 and an unknown value naming none.
#[test]
fn a_switch_value_names_when_and_which_way() {
    assert_eq!(
        (1..=4).map(Switch::of).collect::<Vec<_>>(),
        [
            Some(Switch::ActivateAtStart),
            Some(Switch::ActivateAfter),
            Some(Switch::DeactivateAtStart),
            Some(Switch::DeactivateAfter)
        ]
    );
    assert_eq!((Switch::of(0), Switch::of(5), Switch::of(-1)), (None, None, None));
}

/// The reader shall refuse what the exe would not open, another type or type version, with an error and no
/// panic, and a file cut short anywhere shall be refused or read without panicking.
#[test]
fn another_type_or_version_is_refused_and_a_file_cut_short_does_not_panic() {
    let good = four_elements();
    let mut other = good.clone();
    other[12..16].copy_from_slice(b"PLTS");
    assert!(Conversation::parse(&other).is_err());
    let mut later = good.clone();
    later[16..20].copy_from_slice(b"V0.2");
    assert!(Conversation::parse(&later).is_err());
    assert!(Conversation::parse(b"GFF V3.2UTC ").is_err());
    for cut in 0..good.len() {
        let _ = Conversation::parse(&good[..cut]);
    }
}
