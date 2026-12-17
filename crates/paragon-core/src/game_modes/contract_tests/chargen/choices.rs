//! Character creation's requirements: the screen's choices as script events (`GUICharGen`, `GUICharGenBase`, the
//! level-up screen's `GUILevelUp`): each message's event run at once on the module, what it carries, and what the
//! screen does after it; and the made character's order of events (`Chargen`, the screen's order as a script world
//! plays it).

use super::*;
use crate::game_modes::chargen::Chargen;
use crate::game_modes::chargen::gui_char_gen::{
    AppearanceAndSoundSetStep, CharGenStartStep, SelectAppearanceAndSoundSet, SelectNameStep,
    handle_message_char_gen_select_appearance_and_sound_set, handle_message_char_gen_select_name_message,
    handle_message_char_gen_start_message,
};
use crate::game_modes::chargen::gui_char_gen_base::{
    AssignAbility, AssignAttribute, CharGenEnd, Select, SelectKind, SelectStep, handle_message_auto_level_up_message,
};
use crate::game_modes::chargen::gui_level_up::{
    level_up_handle_message_char_gen_select_levelup_class_message, level_up_handle_message_char_gen_start_message,
};
use crate::scripting::events::EventData;

// script.ldf event numbers delivered to module_core. Keep these independent of the handlers.
const CHARGEN_START: i32 = 44;
const CHARGEN_RACE: i32 = 46;
const CHARGEN_CLASS: i32 = 47;
const CHARGEN_VOICE: i32 = 48;
const CHARGEN_NAME: i32 = 49;
const CHARGEN_ASSIGN_ATTRIBUTES: i32 = 50;
const CHARGEN_ASSIGN_ABILITIES: i32 = 51;
const CHARGEN_SPECIALIZATION: i32 = 52;
const CHARGEN_GENDER: i32 = 54;
const CHARGEN_BACKGROUND: i32 = 55;
const CHARGEN_AUTOLEVEL: i32 = 56;

/// Fixture: the module's id a handler that takes it is given.
const MODULE: u32 = 9;

/// The events a select message's steps deliver, each as (event, ints), in order.
fn delivered(steps: &[SelectStep]) -> Vec<(i32, Vec<i32>)> {
    steps
        .iter()
        .filter_map(|s| match s {
            SelectStep::DeliverNow(e) => Some((e.kind, e.data.ints().to_vec())),
            _ => None,
        })
        .collect()
}

/// The steps of a select message after its events.
fn after_events(steps: &[SelectStep]) -> Vec<SelectStep> {
    steps
        .iter()
        .filter(|s| !matches!(s, SelectStep::DeliverNow(_)))
        .cloned()
        .collect()
}

/// A select message's case: its name, the message's name, its words, the event, the ints of each one it delivers.
struct SelectCase {
    case: &'static str,
    message: &'static str,
    words: &'static [&'static str],
    kind: i32,
    ints: &'static [&'static [i32]],
}

const fn select(
    case: &'static str,
    message: &'static str,
    words: &'static [&'static str],
    kind: i32,
    ints: &'static [&'static [i32]],
) -> SelectCase {
    SelectCase {
        case,
        message,
        words,
        kind,
        ints,
    }
}

/// When a CharGenSelect message comes, the character creation screen shall immediately deliver to the module the old
/// choice unselected (int 1 0), then the new selected (1), each only if nonzero. [GUICharGen: gender 0x00736760, race
/// 0x00736860, class 0x007369F0, specialization 0x00736B80, background 0x00736C80]
#[test]
fn a_choice_delivers_the_old_value_unselected_then_the_new_selected() {
    // The messages, by the names the movie sends.
    const RACE: &str = "CharGenSelectRace";
    const CLASS: &str = "CharGenSelectClass";
    const BACKGROUND: &str = "CharGenSelectBackground";
    const GENDER: &str = "CharGenSelectGender";
    const SPECIALIZATION: &str = "CharGenSelectSpecialization";
    #[rustfmt::skip]
    const CASES: [SelectCase; 17] = [
        select("a race changed", RACE, &["130", "3", "4", "0"], CHARGEN_RACE, &[&[3, 0], &[4, 1]]),
        select("the same race again", RACE, &["130", "4", "4", "0"], CHARGEN_RACE, &[&[4, 0], &[4, 1]]),
        select("a first race", RACE, &["130", "0", "4", "0"], CHARGEN_RACE, &[&[4, 1]]),
        select("a race taken away", RACE, &["130", "3", "0", "0"], CHARGEN_RACE, &[&[3, 0]]),
        select("no race either way", RACE, &["130", "0", "0", "1"], CHARGEN_RACE, &[]),
        select("a class changed", CLASS, &["130", "2", "3", "0"], CHARGEN_CLASS, &[&[2, 0], &[3, 1]]),
        select("the same class again", CLASS, &["130", "3", "3", "0"], CHARGEN_CLASS, &[&[3, 0], &[3, 1]]),
        select("a first class", CLASS, &["130", "0", "3", "0"], CHARGEN_CLASS, &[&[3, 1]]),
        select("no class either way", CLASS, &["130", "0", "0", "0"], CHARGEN_CLASS, &[]),
        select("a background changed", BACKGROUND, &["130", "4", "5", "0"], CHARGEN_BACKGROUND, &[&[4, 0], &[5, 1]]),
        select("a background taken away", BACKGROUND, &["130", "2", "0", "0"], CHARGEN_BACKGROUND, &[&[2, 0]]),
        select("no background either way", BACKGROUND, &["130", "0", "0", "1"], CHARGEN_BACKGROUND, &[]),
        select("a gender: the new alone", GENDER, &["130", "2", "1", "0"], CHARGEN_GENDER, &[&[1]]),
        select("a gender of 0", GENDER, &["5", "0", "0", "0"], CHARGEN_GENDER, &[&[0]]),
        select("a gender with no words", GENDER, &[], CHARGEN_GENDER, &[&[0]]),
        select("a specialization alone", SPECIALIZATION, &["130", "7", "0"], CHARGEN_SPECIALIZATION, &[&[7]]),
        select("no specialization", SPECIALIZATION, &["130", "0", "0"], CHARGEN_SPECIALIZATION, &[]),
    ];
    for SelectCase {
        case,
        message,
        words,
        kind: event,
        ints,
    } in CASES
    {
        let kind = SelectKind::from_name(message).unwrap_or_else(|| panic!("{case}: {message} is a select"));
        let steps = Select::parse(kind, words).handle_message(MODULE, true);
        let want: Vec<(i32, Vec<i32>)> = ints.iter().map(|ints| (event, ints.to_vec())).collect();
        assert_eq!(delivered(&steps), want, "{case}");
        for step in &steps {
            if let SelectStep::DeliverNow(e) = step {
                assert_eq!((e.creator, e.target), (MODULE, OBJECT_INVALID), "{case}: on the module");
            }
        }
    }
}

/// When a choice's update word is nonzero, the character creation screen shall immediately, after its events, remake
/// the paper creature by its kind, then, with a paperdoll, load the first head preset. [0x00736815, 0x0073681B,
/// 0x0073682A, 0x00736838; 0x007369A0, 0x00736B30, 0x00736C39, 0x00736DC0; RebuildPaperCreature 0x007356F0,
/// LoadHeadPreset 0x0080AC50]
#[test]
fn a_choices_update_word_remakes_the_paper_creature_then_loads_the_first_preset() {
    /// An update's case: its name, the choice, the message's words, the paperdoll there, the steps after the events.
    struct Update {
        case: &'static str,
        kind: SelectKind,
        words: &'static [&'static str],
        doll: Doll,
        after: Vec<SelectStep>,
    }
    fn row(
        case: &'static str,
        kind: SelectKind,
        words: &'static [&'static str],
        doll: Doll,
        after: Vec<SelectStep>,
    ) -> Update {
        Update {
            case,
            kind,
            words,
            doll,
            after,
        }
    }
    use Doll::{With, Without};
    #[rustfmt::skip]
    let cases = [
        row("a gender, update 1", SelectKind::Gender, &["130", "1", "2", "1"], With, rebuilt(0, With)),
        row("a gender, update 2", SelectKind::Gender, &["130", "1", "2", "2"], With, rebuilt(0, With)),
        row("a gender, update -1", SelectKind::Gender, &["130", "1", "2", "-1"], With, rebuilt(0, With)),
        row("a gender, update 0", SelectKind::Gender, &["130", "1", "2", "0"], With, vec![]),
        row("a gender, no update word", SelectKind::Gender, &["130", "1", "2"], With, vec![]),
        row("a gender without a paperdoll", SelectKind::Gender, &["130", "1", "2", "1"], Without, rebuilt(0, Without)),
        row("a race", SelectKind::Race, &["130", "3", "4", "1"], With, rebuilt(1, With)),
        row("a class", SelectKind::Class, &["130", "2", "3", "1"], With, rebuilt(2, With)),
        row("a background with no event", SelectKind::Background, &["130", "0", "0", "1"], Without, rebuilt(3, Without)),
        row("a specialization: its third word", SelectKind::Specialization, &["130", "7", "1"], With, rebuilt(4, With)),
        row("a specialization's fourth word is no update", SelectKind::Specialization, &["130", "7", "0", "1"], With, vec![]),
    ];
    for Update {
        case,
        kind,
        words,
        doll,
        after,
    } in cases
    {
        let steps = Select::parse(kind, words).handle_message(MODULE, doll.is_there());
        assert_eq!(after_events(&steps), after, "{case}");
        let first_other = steps.iter().position(|s| !matches!(s, SelectStep::DeliverNow(_)));
        let last_event = steps.iter().rposition(|s| matches!(s, SelectStep::DeliverNow(_)));
        if let (Some(other), Some(event)) = (first_other, last_event) {
            assert!(event < other, "{case}: the events first");
        }
    }
}

/// The steps an update makes for a choice of `kind`, with or without the paperdoll's preset.
fn rebuilt(kind: i32, doll: Doll) -> Vec<SelectStep> {
    let mut steps = vec![SelectStep::RebuildPaperCreature(kind)];
    if doll.is_there() {
        steps.push(SelectStep::LoadHeadPreset);
    }
    steps
}

/// When a message's event is raised, the character creation screen shall immediately make object 0 the message's
/// creature, its first word passed on as a 32-bit word, a missing or unreadable one 0. [0x007367D6, 0x00736956,
/// 0x00736A6C, 0x00736BFA, 0x00736CFC, 0x00736E86, 0x007FCDF7, 0x007FCEE2, 0x007FCBD4]
#[test]
fn every_event_is_for_the_messages_creature_as_its_word() {
    struct Word {
        case: &'static str,
        word: &'static str,
        object: u32,
    }
    const fn row(case: &'static str, word: &'static str, object: u32) -> Word {
        Word { case, word, object }
    }
    const WORDS: [Word; 4] = [
        row("an id", "130", 130),
        row("above i32's range", "4294967295", u32::MAX),
        row("-1", "-1", u32::MAX),
        row("-2", "-2", u32::MAX - 1),
    ];
    struct End {
        case: &'static str,
        words: &'static [&'static str],
        creature: u32,
        mode: i32,
        exit: i32,
    }
    const fn end_row(case: &'static str, words: &'static [&'static str], creature: u32, mode: i32, exit: i32) -> End {
        End {
            case,
            words,
            creature,
            mode,
            exit,
        }
    }
    const ENDS: [End; 4] = [
        end_row("whole", &["130", "1", "1"], 130, 1, 1),
        end_row("its exit missing", &["130"], 130, 0, 0),
        end_row("its mode unreadable", &["130", "x", "3"], 130, 0, 3),
        end_row("no words", &[], 0, 0, 0),
    ];

    let w = world();
    let objects = |message: &str, words: &[&str]| -> Vec<u32> {
        match message {
            "gender" => match &Select::parse(SelectKind::Gender, words).handle_message(MODULE, true)[0] {
                SelectStep::DeliverNow(e) => e.data.objects().to_vec(),
                other => panic!("{other:?}"),
            },
            "background" => match &Select::parse(SelectKind::Background, words).handle_message(MODULE, true)[0] {
                SelectStep::DeliverNow(e) => e.data.objects().to_vec(),
                other => panic!("{other:?}"),
            },
            "attribute" => AssignAttribute::parse(words)
                .handle_message(MODULE)
                .data
                .objects()
                .to_vec(),
            "ability" => AssignAbility::parse(words)
                .handle_message(&w)
                .unwrap()
                .data
                .objects()
                .to_vec(),
            "voice" => voice(&w, words, Doll::Without).data.objects().to_vec(),
            "end" => end_event(&mut world(), &CharGenEnd::parse(words))
                .data
                .objects()
                .to_vec(),
            other => panic!("{other}"),
        }
    };
    for message in ["gender", "background", "attribute", "ability", "voice", "end"] {
        for Word { case, word, object } in WORDS {
            assert_eq!(objects(message, &[word, "4", "5", "0"]), [object], "{message}: {case}");
        }
    }
    for message in ["gender", "attribute", "ability", "voice"] {
        assert_eq!(objects(message, &[]), [0], "{message}: no words");
    }
    // A missing or unreadable number in a word after the creature is 0 as well.
    assert_eq!(
        AssignAttribute::parse(&["130", "x"]).handle_message(MODULE).data.ints(),
        [0, 0]
    );
    assert_eq!(
        AssignAbility::parse(&["130", "x"])
            .handle_message(&w)
            .unwrap()
            .data
            .ints(),
        [0, 0]
    );
    for End {
        case,
        words,
        creature,
        mode,
        exit,
    } in ENDS
    {
        assert_eq!(
            CharGenEnd::parse(words),
            CharGenEnd { creature, mode, exit },
            "an end, {case}"
        );
    }
}

/// When an attribute is assigned, the character creation screen shall immediately deliver ASSIGN_ATTRIBUTES (0x32) on
/// the module, object 0 the creature, ints the attribute and points as given. [GUICharGenBase
/// HandleMessage_CharGenAssignAttributeMessage 0x007FCD90: 0x007FCE07, 0x007FCE0C, 0x007FCE1B, 0x007FCE28, 0x007FCE3D]
#[test]
fn an_attribute_assigned_delivers_assign_attributes_with_the_points_as_given() {
    struct Case {
        case: &'static str,
        words: [&'static str; 3],
        ints: [i32; 2],
    }
    const fn row(case: &'static str, words: [&'static str; 3], ints: [i32; 2]) -> Case {
        Case { case, words, ints }
    }
    const CASES: [Case; 3] = [
        row("points", ["130", "4", "2"], [4, 2]),
        row("a refund", ["130", "4", "-1"], [4, -1]),
        row("no points", ["130", "4", "0"], [4, 0]),
    ];
    for Case { case, words, ints } in CASES {
        let mut want = EventData::new(CHARGEN_ASSIGN_ATTRIBUTES);
        want.creator = MODULE;
        want.data.set_objects(vec![130]);
        want.data.set_ints(ints.to_vec());
        assert_eq!(AssignAttribute::parse(&words).handle_message(MODULE), want, "{case}");
    }
}

/// When an ability is assigned, the character creation screen shall immediately deliver ASSIGN_ABILITIES (0x33) on the
/// module, object 0 the creature, ints the ability and flag; none without a module.
/// [HandleMessage_CharGenAssignAbilityMessage 0x007FCE60: 0x007FCE99, 0x007FCEF2, 0x007FCEF7, 0x007FCF06, 0x007FCF13,
/// 0x007FCF28, 0x007FCF44]
#[test]
fn an_ability_assigned_delivers_assign_abilities_where_there_is_a_module() {
    struct Case {
        case: &'static str,
        words: [&'static str; 3],
        ints: [i32; 2],
    }
    const fn row(case: &'static str, words: [&'static str; 3], ints: [i32; 2]) -> Case {
        Case { case, words, ints }
    }
    const CASES: [Case; 3] = [
        row("a specialization", ["130", "5", "1"], [5, 1]),
        row("taken back", ["130", "-5", "0"], [-5, 0]),
        row("ability 0", ["130", "0", "0"], [0, 0]),
    ];

    let w = world();
    for Case { case, words, ints } in CASES {
        let mut want = EventData::new(CHARGEN_ASSIGN_ABILITIES);
        want.creator = w.module();
        want.data.set_objects(vec![130]);
        want.data.set_ints(ints.to_vec());
        assert_eq!(AssignAbility::parse(&words).handle_message(&w), Some(want), "{case}");
    }
    let mut w = world();
    let module = w.module();
    w.destroy(module);
    assert_eq!(
        AssignAbility::parse(&["130", "5", "0"]).handle_message(&w),
        None,
        "no module: unhandled"
    );
}

/// When a member is levelled up automatically, the character creation screen shall immediately deliver
/// CHARGEN_AUTOLEVEL (56) from the module to it, object 0 the creature, with no ints, floats or strings.
/// [HandleMessage_AutoLevelUpMessage 0x007FCF60: 0x007FCFB4, 0x007FCFDE, 0x007FCFF3]
#[test]
fn an_auto_level_up_delivers_chargen_autolevel_for_the_creature() {
    let e = handle_message_auto_level_up_message(7, 42);
    assert_eq!((e.kind, e.creator, e.target), (CHARGEN_AUTOLEVEL, 7, OBJECT_INVALID));
    assert_eq!(e.data.objects(), [42]);
    assert!(e.data.ints().is_empty() && e.data.floats().is_empty() && e.data.strings().is_empty());
}

/// When the level-up screen starts or its class is chosen, the level-up screen shall immediately make CHARGEN_START
/// (0x2C) or CHARGEN_SPECIALIZATION (0x34) for the creature, int 0 the second word. [GUILevelUp 0x00733D10, 0x00733DD0]
#[test]
fn the_level_up_screens_start_and_class_are_one_event_each() {
    let start = level_up_handle_message_char_gen_start_message(7, 42, 1);
    assert_eq!(
        (start.kind, start.creator, start.target),
        (CHARGEN_START, 7, OBJECT_INVALID)
    );
    assert_eq!((start.data.objects(), start.data.ints()), (&[42][..], &[1][..]));
    let class = level_up_handle_message_char_gen_select_levelup_class_message(7, 42, 3);
    assert_eq!(
        (class.kind, class.data.objects(), class.data.ints()),
        (CHARGEN_SPECIALIZATION, &[42][..], &[3][..])
    );
}

/// The voice page's event for `words`, with or without the paperdoll.
fn voice(w: &World, words: &[&str], doll: Doll) -> EventData {
    let steps = handle_message_char_gen_select_appearance_and_sound_set(
        w,
        &SelectAppearanceAndSoundSet::parse(words),
        doll.is_there(),
    );
    match steps.first() {
        Some(AppearanceAndSoundSetStep::DeliverNow(e)) => (**e).clone(),
        other => panic!("the first step is not the event: {other:?}"),
    }
}

/// When creation starts, a name or a voice is chosen, the character creation screen shall immediately deliver its event
/// on the module, or on OBJECT_INVALID with no module. [CharGenStart 0x00736680, 0x007366B9; CharGenSelectName
/// 0x00736F00, 0x00736F2F; CharGenSelectAppearanceAndSoundSet 0x00736E10, 0x00736E3D]
#[test]
fn creations_events_are_on_the_module_or_on_object_invalid_without_one() {
    for (case, module_kept) in [("a module", Is::Yes), ("no module", Is::No)] {
        let mut w = world();
        let module = w.module();
        if !module_kept.yes() {
            w.destroy(module);
        }
        let on = if module_kept.yes() { module } else { OBJECT_INVALID };
        let start = match &handle_message_char_gen_start_message(&w, 42, 0, false)[..] {
            [CharGenStartStep::DeliverNow(e)] => (**e).clone(),
            other => panic!("{other:?}"),
        };
        let name = match &handle_message_char_gen_select_name_message(&w, 42, "Ana")[..] {
            [SelectNameStep::DeliverNow(e), SelectNameStep::SetHero(42)] => (**e).clone(),
            other => panic!("{other:?}"),
        };
        let voice = voice(&w, &["130", "0", "pc_f_a"], Doll::With);
        for (what, e, kind) in [
            ("start", start, CHARGEN_START),
            ("name", name, CHARGEN_NAME),
            ("voice", voice, CHARGEN_VOICE),
        ] {
            assert_eq!(
                (e.kind, e.creator, e.target),
                (kind, on, OBJECT_INVALID),
                "{case}: {what}"
            );
        }
    }
}

/// When creation starts, the character creation screen shall immediately refresh a paperdoll's source creature, then
/// deliver CHARGEN_START (0x2C), object 0 the creature, int 0 the mode. [CharGenStart 0x00736680: 0x007366AE,
/// 0x00736708, 0x0073671D, 0x00736724, 0x00736742]
#[test]
fn creations_start_refreshes_the_paperdoll_then_delivers_chargen_start() {
    let w = world();
    let mut e = EventData::new(CHARGEN_START);
    e.creator = w.module();
    e.data.set_objects(vec![42]);
    e.data.set_ints(vec![0]);
    assert_eq!(
        handle_message_char_gen_start_message(&w, 42, 0, true),
        [
            CharGenStartStep::RefreshSourceCreature,
            CharGenStartStep::DeliverNow(Box::new(e.clone()))
        ]
    );
    assert_eq!(
        handle_message_char_gen_start_message(&w, 42, 0, false),
        [CharGenStartStep::DeliverNow(Box::new(e))]
    );
}

/// When a name is chosen, the character creation screen shall immediately, in this order: write an empty one back as
/// "Hero", deliver SELECT_NAME (0x31) with it, make the creature the hero. [CharGenSelectName 0x00736F00: 0x00736F64,
/// 0x00736F9F, 0x00736FDE, 0x00736FEF, 0x00737005, 0x00737025; 0x00B1B250]
#[test]
fn a_name_chosen_is_delivered_then_its_creature_made_the_hero() {
    struct Case<'a> {
        case: &'a str,
        name: &'a str,
        steps: Vec<SelectNameStep>,
    }
    fn row<'a>(case: &'a str, name: &'a str, steps: Vec<SelectNameStep>) -> Case<'a> {
        Case { case, name, steps }
    }

    let w = world();
    let event = |name: &str| {
        let mut e = EventData::new(CHARGEN_NAME);
        e.creator = w.module();
        e.data.set_objects(vec![42]);
        e.data.set_strings(vec![name.into()]);
        SelectNameStep::DeliverNow(Box::new(e))
    };

    #[rustfmt::skip]
    let cases = [
        row("a name given", "Ana", vec![event("Ana"), SelectNameStep::SetHero(42)]),
        row("an empty name", "", vec![SelectNameStep::WriteTempCharName("Hero".into()), event("Hero"), SelectNameStep::SetHero(42)]),
    ];
    for Case { case, name, steps } in cases {
        assert_eq!(
            handle_message_char_gen_select_name_message(&w, 42, name),
            steps,
            "{case}"
        );
    }
}

/// When a voice is chosen, the character creation screen shall immediately deliver SELECT_SOUNDSET (0x30), the set its
/// string, no ints, then with a paperdoll save the portrait and commit the head. [0x00736E10: 0x00736E9B, 0x00736EA3,
/// 0x00736EC0, 0x00736ECB, 0x00736ECF, 0x00736EDA, 0x00736EDF]
#[test]
fn a_voice_chosen_is_delivered_then_the_portrait_saved_and_the_head_committed() {
    let w = world();
    for (case, doll) in [("with a paperdoll", Doll::With), ("without a paperdoll", Doll::Without)] {
        for second in ["0", "7"] {
            let m = SelectAppearanceAndSoundSet::parse(&["130", second, "pc_m_b"]);
            let steps = handle_message_char_gen_select_appearance_and_sound_set(&w, &m, doll.is_there());
            let mut after = vec![];
            if doll.is_there() {
                after = vec![
                    AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar,
                    AppearanceAndSoundSetStep::CommitHeadMorph,
                ];
            }
            let AppearanceAndSoundSetStep::DeliverNow(e) = &steps[0] else {
                panic!("{case}: {steps:?}")
            };
            assert_eq!(e.kind, CHARGEN_VOICE, "{case}");
            assert_eq!(e.data.strings(), ["pc_m_b"], "{case}");
            assert!(e.data.ints().is_empty(), "{case}: the second word goes nowhere");
            assert_eq!(steps[1..], after, "{case}");
        }
    }
    assert_eq!(
        voice(&w, &[], Doll::Without).data.strings(),
        [String::new()],
        "no words: an empty set, still delivered"
    );
}

/// A character's choices, as the app's new game gives them.
fn made(attributes: &[(i32, i32)], abilities: &[i32], sound_set: &str, name: &str) -> Chargen {
    Chargen {
        gender: 1,
        race: 3,
        class: 2,
        background: 4,
        sound_set: sound_set.into(),
        attributes: attributes.to_vec(),
        abilities: abilities.to_vec(),
        name: name.into(),
        exit: None,
    }
}

/// When a made character is finished, the character creation screen shall send in this order: its voice if any, each
/// attribute, each ability (int 1 0), its name ("Hero" if empty). [DAOLib dev/CHARGEN.md; 0x007FCD90, 0x007FCE60,
/// 0x00736F00]
#[test]
fn open_10_a_made_character_sends_voice_attributes_abilities_then_name() {
    // (case, the character, the events as (event, ints, strings))
    struct Case<'a> {
        case: &'a str,
        character: Chargen,
        events: Vec<(i32, Vec<i32>, Vec<String>)>,
    }
    fn row<'a>(case: &'a str, character: Chargen, events: Vec<(i32, Vec<i32>, Vec<String>)>) -> Case<'a> {
        Case {
            case,
            character,
            events,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("a voice and a name", made(&[(1, 2), (4, 3)], &[100011, 100012], "voice", "Tester"), vec![(CHARGEN_VOICE, vec![], vec!["voice".into()]), (CHARGEN_ASSIGN_ATTRIBUTES, vec![1, 2], vec![]), (CHARGEN_ASSIGN_ATTRIBUTES, vec![4, 3], vec![]), (CHARGEN_ASSIGN_ABILITIES, vec![100011, 0], vec![]), (CHARGEN_ASSIGN_ABILITIES, vec![100012, 0], vec![]), (CHARGEN_NAME, vec![], vec!["Tester".into()])]),
        row("no voice, no name", made(&[], &[], "", ""), vec![(CHARGEN_NAME, vec![], vec!["Hero".into()])]),
    ];
    for Case {
        case,
        character,
        events,
    } in cases
    {
        assert_eq!(character.finishing(), events, "{case}");
    }
}

/// When a made character ends creation, the character creation screen shall immediately give exit point 1 (the Quick
/// Play) where nothing was spent, and 2 where anything was. [DAOLib dev/CHARGEN.md, CharGenEnd's int 1]
#[test]
fn open_10_a_made_character_ends_at_exit_1_only_with_nothing_spent() {
    struct Case {
        case: &'static str,
        attributes: &'static [(i32, i32)],
        abilities: &'static [i32],
        exit: i32,
    }
    const fn row(case: &'static str, attributes: &'static [(i32, i32)], abilities: &'static [i32], exit: i32) -> Case {
        Case {
            case,
            attributes,
            abilities,
            exit,
        }
    }
    const CASES: [Case; 3] = [
        row("nothing spent", &[], &[], 1),
        row("points spent", &[(4, 5)], &[], 2),
        row("an ability taken", &[], &[100011], 2),
    ];
    for Case {
        case,
        attributes,
        abilities,
        exit,
    } in CASES
    {
        assert_eq!(made(attributes, abilities, "", "Tester").exit_point(), exit, "{case}");
    }
}
