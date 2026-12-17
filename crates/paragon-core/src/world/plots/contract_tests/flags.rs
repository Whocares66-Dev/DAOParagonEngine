//! A plot flag read and set: which sets are refused, how a stored flag is kept, what a read answers, and when the plot
//! script hears a read or a set. The game is the helper file's: [`game`], its plots and its scripts.

use super::*;
use crate::world::plots::flags::plot_flag;
use crate::world::plots::flags::set_plot_flag;

/// What `plot_script` printed of the event it heard, its first `N` lines: its type, int 1 (the flag), int 2 (the new
/// value), int 3 (the old) and int 4 (whether the flag is defined).
fn heard<const N: usize>(printed: &[String]) -> Option<[&str; N]> {
    (!printed.is_empty()).then(|| std::array::from_fn(|i| printed[i].as_str()))
}

/// If a set names no plot, a plot known only from a save, or a flag its file does not list, then the plot manager shall
/// immediately change nothing: no bit, no script, no journal entry. [SetPlotFlag 0x0075F7E0's head: FindPlot
/// 0x0075E850, the save-only test, FindFlagStruct 0x0075C250]
#[test]
fn a_set_of_no_plot_or_an_unlisted_flag_changes_nothing() {
    struct Case<'a> {
        name: &'static str,
        key: &'a str,
        flag: i32,
    }
    let lower = QUEST.to_ascii_lowercase();
    #[rustfmt::skip]
    let cases = [
        Case { name: "a key of no plot", key: "nothing", flag: 2 },
        Case { name: "a resref in another case", key: "QUEST", flag: 2 },
        Case { name: "a GUID in another case", key: &lower, flag: 2 },
        Case { name: "a stored flag the file does not list", key: QUEST, flag: 4 },
        Case { name: "a defined flag the file does not list", key: QUEST, flag: 301 },
        Case { name: "a plot known only from a save", key: "SAVED", flag: 1 },
    ];
    for case in cases {
        let (mut w, mut scripts) = game();
        w.plots_mut().manager.load(&[("SAVED".to_owned(), [1, 0, 0, 0])]);
        let state = |w: &World| (w.plots().manager.write_to_save(), w.plots().journal.in_progress.clone());
        let before = state(&w);
        let mut f = plot_game(&mut w, Some(&mut scripts));
        set_plot_flag(&mut f.game, case.key, case.flag, true, OBJECT_INVALID, true);
        assert!(f.game.printed().is_empty(), "{}: {:?}", case.name, f.game.printed());
        assert_eq!(state(&w), before, "{}", case.name);
    }
}

/// When a stored flag n is set, the plot manager shall immediately make bit n mod 32 of word n div 32 the value and
/// leave every other bit as it was. [Plots::SetStoredFlag 0x0075BC40: 0x0075BC5E for TRUE, 0x0075BC64 for FALSE]
#[test]
fn a_stored_flag_is_its_own_bit_of_the_four_words() {
    struct Case {
        name: &'static str,
        file: [u32; 4],
        sets: &'static [(i32, bool)],
        after: [u32; 4],
    }
    const MIXED: [u32; 4] = [0x1234_5678, 0x9ABC_DEF0, 0x0F0F_0F0F, 0xF0F0_F0F0];
    const ALL: [u32; 4] = [u32::MAX; 4];
    #[rustfmt::skip]
    let cases = [
        Case { name: "flag 0 is bit 0 of word 0", file: [0; 4], sets: &[(0, true)], after: [1, 0, 0, 0] },
        Case { name: "flag 37 is bit 5 of word 1", file: [0; 4], sets: &[(37, true)], after: [0, 0x20, 0, 0] },
        Case { name: "flag 127 is bit 31 of word 3", file: [0; 4], sets: &[(127, true)], after: [0, 0, 0, 0x8000_0000] },
        Case { name: "FALSE clears flag 127 alone", file: ALL, sets: &[(127, false)], after: [u32::MAX, u32::MAX, u32::MAX, 0x7FFF_FFFF] },
        Case { name: "FALSE clears flag 64 alone", file: ALL, sets: &[(64, false)], after: [u32::MAX, u32::MAX, 0xFFFF_FFFE, u32::MAX] },
        Case { name: "flag 40 set, bit 8 of word 1", file: MIXED, sets: &[(40, true)], after: [0x1234_5678, 0x9ABC_DFF0, 0x0F0F_0F0F, 0xF0F0_F0F0] },
        Case { name: "flag 66 cleared, bit 2 of word 2", file: MIXED, sets: &[(66, false)], after: [0x1234_5678, 0x9ABC_DEF0, 0x0F0F_0F0B, 0xF0F0_F0F0] },
        Case { name: "a set bit set again stays", file: MIXED, sets: &[(3, true), (3, true)], after: MIXED },
        Case { name: "a clear bit cleared again stays", file: MIXED, sets: &[(96, false), (96, false)], after: MIXED },
    ];
    for case in cases {
        let mut w = plot_world([PlotData {
            stored: case.file,
            ..quest_plot("words", "words", u32::MAX, (0..128).map(bare_flag).collect())
        }]);
        for &(flag, value) in case.sets {
            set_by(&mut w, &Install, "words", flag, value);
        }
        assert_eq!(flag_words(&w, "words"), Some(case.after), "{}", case.name);
    }
}

/// When a stored flag is read, the plot manager shall immediately answer its bit as the party holds it: the file's
/// until a set, a save's after a load, FALSE for a plot it lacks. [GetPlotFlag 0x0075EA60: 0x0075EAA8, 0x0075EB5A
/// signed, 0x0075ED3D; LoadPlotResources 0x0075E005]
#[test]
fn a_stored_flag_reads_its_bit() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        answer: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a flag its file sets", key: PLAIN, flag: 0, answer: true },
        Case { name: "a flag its file sets, by resref", key: "plain", flag: 0, answer: true },
        Case { name: "a flag never set", key: QUEST, flag: 2, answer: false },
        Case { name: "a flag set by resref, read by GUID", key: QUEST, flag: 3, answer: true },
        Case { name: "a negative flag is a stored one, never set", key: QUEST, flag: -1, answer: false },
        Case { name: "a save-only plot's set bit", key: "SAVED", flag: 0, answer: true },
        Case { name: "a save-only plot's clear bit", key: "SAVED", flag: 1, answer: false },
        Case { name: "a plot it lacks", key: "nothing", flag: 0, answer: false },
    ];
    let (mut w, _) = game();
    set(&mut w, "quest", 3, true);
    w.plots_mut().manager.load(&[("SAVED".to_owned(), [1, 0, 0, 0])]);
    for case in cases {
        assert_eq!(read(&mut w, case.key, case.flag), case.answer, "{}", case.name);
    }
}

/// When a stored flag is read with the script asked, the plot manager shall in this order: run the plot's script with
/// EVENT_TYPE_GET_PLOT (28), value and old value 0, then read the bit. [GetPlotFlag 0x0075EA60: 0x0075ECD0, 0x0075ECF8,
/// 0x0075ED3D]
#[test]
fn a_stored_read_runs_the_script_first_only_when_asked() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        asked: bool,
        heard: Option<[&'static str; 4]>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "asked: the old value 0 though the flag is set", key: QUEST, flag: 3, asked: true, heard: Some(["28", "3", "0", "0"]) },
        Case { name: "asked, a negative flag", key: QUEST, flag: -1, asked: true, heard: Some(["28", "-1", "0", "0"]) },
        Case { name: "not asked", key: QUEST, flag: 3, asked: false, heard: None },
        Case { name: "a plot with no script", key: PLAIN, flag: 0, asked: true, heard: None },
        Case { name: "a save-only plot", key: "SAVED", flag: 0, asked: true, heard: None },
        Case { name: "a plot it lacks", key: "nothing", flag: 0, asked: true, heard: None },
    ];
    for case in cases {
        let (mut w, mut scripts) = game();
        set(&mut w, QUEST, 3, true);
        w.plots_mut().manager.load(&[("SAVED".to_owned(), [1, 0, 0, 0])]);
        let mut f = plot_game(&mut w, Some(&mut scripts));
        plot_flag(&mut f.game, case.key, case.flag, OBJECT_INVALID, case.asked);
        assert_eq!(heard(f.game.printed()), case.heard, "{}", case.name);
    }
    // The order: a GET script that sets the flag makes the read answer TRUE.
    let (mut w, mut scripts) = game();
    let setter = PlotData {
        script: "setter_script".into(),
        ..(**w.plots().manager.plot(SILENT).unwrap()).clone()
    };
    w.plots_mut().manager.load_plot_resources([PlotFile {
        resource: "silent.plo".into(),
        plot: Arc::new(setter),
    }]);
    assert!(plot_flag(
        &mut plot_game(&mut w, Some(&mut scripts)).game,
        SILENT,
        7,
        OBJECT_INVALID,
        true
    ));
}

/// When a defined flag (128 and up) is read, the plot manager shall immediately answer the integer its plot's script
/// returns, not 0, TRUE when it returns none or leaves more than one cell, FALSE for a plot with no script.
/// [GetPlotFlag 0x0075EA60 at 0x0075EBE2; RunPlotScript 0x0075BEA0, 0x0075BFD9; GetReturnInteger 0x00A2D1B0; RunScript
/// 0x00A31E70: the return value is set only for exactly one int cell more than at entry]
#[test]
fn a_defined_flag_reads_the_integer_its_script_returns() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        asked: bool,
        answer: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "1 returned, not asked", key: QUEST, flag: 256, asked: false, answer: true },
        Case { name: "0 returned, for a flag the file does not list", key: QUEST, flag: 257, asked: false, answer: false },
        Case { name: "0 returned, not asked", key: "ret0", flag: 256, asked: false, answer: false },
        Case { name: "0 returned, asked", key: "ret0", flag: 256, asked: true, answer: false },
        Case { name: "5 returned", key: "ret5", flag: 256, asked: false, answer: true },
        Case { name: "nothing returned", key: SILENT, flag: 256, asked: false, answer: true },
        Case { name: "a float returned", key: "retfloat", flag: 256, asked: false, answer: true },
        Case { name: "two cells left, the first 0", key: "ret0twice", flag: 256, asked: false, answer: true },
        Case { name: "a script the install lacks", key: "missing", flag: 256, asked: false, answer: true },
        Case { name: "a plot with no script", key: PLAIN, flag: 200, asked: true, answer: false },
        Case { name: "the first defined flag returns 0", key: "ret0", flag: 128, asked: false, answer: false },
        Case { name: "the first defined flag returns 5", key: "ret5", flag: 128, asked: false, answer: true },
    ];
    let (mut w, mut scripts) = game();
    let answering = ["ret0", "ret5", "retfloat", "ret0twice", "missing"];
    w.plots_mut()
        .manager
        .load_plot_resources(answering.map(|name| PlotFile {
            resource: format!("{name}.plo"),
            plot: Arc::new(PlotData {
                script: name.into(),
                ..quest_plot(name, name, u32::MAX, vec![bare_flag(256)])
            }),
        }));
    let returning = [
        ("ret0", Value::Int(0)),
        ("ret5", Value::Int(5)),
        ("retfloat", Value::Float(0.0)),
    ];
    for (name, value) in returning {
        scripts.0.insert(
            name.to_owned(),
            Arc::new(Script::assemble(name, vec![Op::Const(value), Op::Retn])),
        );
    }
    let two = vec![Op::Const(Value::Int(0)), Op::Const(Value::Int(0)), Op::Retn];
    scripts
        .0
        .insert("ret0twice".to_owned(), Arc::new(Script::assemble("ret0twice", two)));
    for case in cases {
        let answer = plot_flag(
            &mut plot_game(&mut w, Some(&mut scripts)).game,
            case.key,
            case.flag,
            OBJECT_INVALID,
            case.asked,
        );
        assert_eq!(answer, case.answer, "{}", case.name);
    }
}

/// When a stored flag is set with the script asked, the plot manager shall in this order: run the plot's script with
/// event 27, the new and the old value, then store the bit, whatever the script answers. [SetPlotFlag
/// 0x0075F7E0: 0x0075FA03, 0x0075FA43, 0x0075FA72, 0x0075FBA0; SetPartyPlotFlag 0x0065FBC9]
#[test]
fn a_stored_set_runs_the_script_first_only_when_asked() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        before: bool,
        value: bool,
        asked: bool,
        heard: Option<[&'static str; 4]>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "asked, FALSE to TRUE, the script answering FALSE", key: QUEST, flag: 3, before: false, value: true, asked: true, heard: Some(["27", "3", "1", "0"]) },
        Case { name: "asked, TRUE to FALSE", key: QUEST, flag: 3, before: true, value: false, asked: true, heard: Some(["27", "3", "0", "1"]) },
        Case { name: "not asked", key: QUEST, flag: 3, before: false, value: true, asked: false, heard: None },
        Case { name: "a plot with no script, asked", key: PLAIN, flag: 0, before: true, value: false, asked: true, heard: None },
    ];
    for case in cases {
        let (mut w, mut scripts) = game();
        set(&mut w, case.key, case.flag, case.before);
        let mut f = plot_game(&mut w, Some(&mut scripts));
        set_plot_flag(&mut f.game, case.key, case.flag, case.value, OBJECT_INVALID, case.asked);
        assert_eq!(heard(f.game.printed()), case.heard, "{}", case.name);
        assert_eq!(read(&mut w, case.key, case.flag), case.value, "{}: stored", case.name);
    }
}

/// When a defined flag is set, the plot manager shall immediately run the plot's script with event 27, the old value 0
/// and int 4 = 1, asked or not, and store nothing. [SetPlotFlag 0x0075F7E0: 0x0075F94B, 0x0075F995, 0x0075F9C1]
#[test]
fn a_defined_set_runs_the_script_always_and_stores_nothing() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        asked: bool,
        heard: Option<[&'static str; 5]>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "not asked", key: QUEST, flag: 256, asked: false, heard: Some(["27", "256", "1", "0", "1"]) },
        Case { name: "asked", key: QUEST, flag: 256, asked: true, heard: Some(["27", "256", "1", "0", "1"]) },
        Case { name: "a plot with no script", key: PLAIN, flag: 200, asked: true, heard: None },
    ];
    for case in cases {
        let (mut w, mut scripts) = game();
        let before = w.plots().manager.write_to_save();
        let mut f = plot_game(&mut w, Some(&mut scripts));
        set_plot_flag(&mut f.game, case.key, case.flag, true, OBJECT_INVALID, case.asked);
        assert_eq!(heard(&f.game.take_printed()), case.heard, "{}", case.name);
        assert_eq!(
            w.plots().manager.write_to_save(),
            before,
            "{}: nothing stored",
            case.name
        );
    }
}
