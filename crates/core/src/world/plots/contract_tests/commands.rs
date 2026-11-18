//! The plot script commands' own pops and pushes: a flag read and set by a script, a plot's names, its GUID by its resref,
//! and a flag's reward.

use super::*;
use crate::scripting::commands::names::{
    GET_PARTY_PLOT_FLAG, GET_PLOT_ENTRY_NAME, GET_PLOT_FLAG_NAME, GET_PLOT_FLAG_REWARD_ID, GET_PLOT_GUID,
    GET_PLOT_RES_REF, SET_PARTY_PLOT_FLAG,
};
use crate::scripting::value::Value::{Int as I, Object as O};

fn s(text: &str) -> Value {
    Value::String(Arc::from(text))
}

/// Who a command's object argument names in [`get_party_plot_flag_answers_the_party_plot_managers_flag`].
#[derive(Clone, Copy, Debug)]
enum Named {
    Party,
    Hero,
    Nobody,
}

/// When GetPartyPlotFlag runs, the script command shall pop the object, the plot, the flag and, past three arguments, the
/// call-script int, and push the plot manager's answer, whatever the object. [GetPartyPlotFlag
/// 0x00660200: 0x00660255, 0x00660280, 0x006602BB, 0x006602C4, 0x006602D6, 0x0066030D, 0x00660337, 0x00660346]
#[test]
fn get_party_plot_flag_answers_the_party_plot_managers_flag() {
    struct Case {
        name: &'static str,
        object: Named,
        key: &'static str,
        flag: i32,
        call: Option<i32>,
        answer: i32,
        heard: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a set stored flag, no script", object: Named::Party, key: QUEST, flag: 3, call: Some(0), answer: 1, heard: false },
        Case { name: "three arguments: no script", object: Named::Party, key: QUEST, flag: 3, call: None, answer: 1, heard: false },
        Case { name: "the script asked, its answer not taken", object: Named::Party, key: QUEST, flag: 3, call: Some(1), answer: 1, heard: true },
        Case { name: "any non-zero asks the script", object: Named::Party, key: QUEST, flag: 2, call: Some(5), answer: 0, heard: true },
        Case { name: "a defined flag: the script's answer", object: Named::Party, key: QUEST, flag: 256, call: Some(0), answer: 1, heard: true },
        Case { name: "a defined flag answered FALSE", object: Named::Party, key: QUEST, flag: 257, call: Some(0), answer: 0, heard: true },
        Case { name: "a plot not known, stored", object: Named::Party, key: "nope", flag: 3, call: Some(1), answer: 0, heard: false },
        Case { name: "a plot not known, defined", object: Named::Party, key: "nope", flag: 256, call: Some(1), answer: 0, heard: false },
        Case { name: "the hero named", object: Named::Hero, key: QUEST, flag: 3, call: Some(0), answer: 1, heard: false },
        Case { name: "no object named", object: Named::Nobody, key: QUEST, flag: 256, call: Some(0), answer: 1, heard: true },
    ];
    for case in cases {
        let (mut w, mut scripts) = game();
        set(&mut w, QUEST, 3, true);
        let (hero, party) = (w.hero(), w.party());
        let object = match case.object {
            Named::Party => party,
            Named::Hero => hero,
            Named::Nobody => OBJECT_INVALID,
        };
        let mut args = vec![O(object), s(case.key), I(case.flag)];
        args.extend(case.call.map(I));
        let mut f = plot_game(&mut w, Some(&mut scripts));
        let stack = run_command(&mut f, hero, GET_PARTY_PLOT_FLAG, &args);
        assert_eq!(stack, [I(case.answer)], "{}", case.name);
        assert_eq!(
            !f.game.printed().is_empty(),
            case.heard,
            "{}: {:?}",
            case.name,
            f.game.printed()
        );
    }
}

/// If the client has no party, then the script command GetPartyPlotFlag shall immediately push FALSE and run no plot script.
/// [GetPartyPlotFlag 0x00660200: GetParty 0x005D57C0, the JZs at 0x00660300 and 0x0066030B, ESI zeroed at 0x00660233]
#[test]
fn get_party_plot_flag_with_no_party_answers_false() {
    for (flag, call) in [(0, 0), (0, 1), (256, 1)] {
        let (mut w, mut scripts) = game();
        set(&mut w, QUEST, 0, true);
        let (hero, party) = (w.hero(), w.party());
        w.destroy(party);
        let mut f = plot_game(&mut w, Some(&mut scripts));
        let stack = run_command(
            &mut f,
            hero,
            GET_PARTY_PLOT_FLAG,
            &[O(party), s(QUEST), I(flag), I(call)],
        );
        assert_eq!(stack, [I(0)], "flag {flag}");
        assert!(f.game.printed().is_empty(), "{:?}", f.game.printed());
    }
}

/// If GetPartyPlotFlag pops a value of the wrong type, then the script command shall fail the script and run no plot
/// script. [GetPartyPlotFlag 0x00660200: -639 at 0x0066026F and 0x0066029A]
#[test]
fn get_party_plot_flag_fails_on_a_wrong_pop() {
    let (mut w, mut scripts) = game();
    let (hero, party) = (w.hero(), w.party());
    for args in [[s("x"), s(QUEST), I(256), I(1)], [O(party), I(5), I(256), I(1)]] {
        let mut f = plot_game(&mut w, Some(&mut scripts));
        assert!(command_fails(&mut f, hero, GET_PARTY_PLOT_FLAG, &args), "{args:?}");
        assert!(f.game.printed().is_empty());
    }
}

/// When GetPartyPlotFlag asks a plot script, the script command shall give the running script's caller as the owner, the
/// event's object 0. [GetPartyPlotFlag 0x00660200: MOV EDX,[EDI+0x8] at 0x00660323, pushed at 0x00660329]
#[test]
fn get_party_plot_flag_gives_the_caller_as_the_owner() {
    let (mut w, mut scripts) = game();
    let party = w.party();
    let owner = w.add(
        ObjectType::Creature,
        "who",
        "who",
        OBJECT_INVALID,
        crate::math::Vec3::ZERO,
    );
    let mut f = plot_game(&mut w, Some(&mut scripts));
    run_command(&mut f, owner, GET_PARTY_PLOT_FLAG, &[O(party), s(QUEST), I(256), I(0)]);
    assert_eq!(f.game.printed()[7], owner.to_string());
}

/// When a script sets a flag or asks a plot's names, the script command shall pop its arguments and push the plot's flag
/// name, its name's string id or its resref, SetPartyPlotFlag nothing. [SetPartyPlotFlag 0x0065FB90; GetPlotFlagName
/// 0x0065FFB0 over GetFlagName 0x0075F420; GetPlotEntryName 0x00660390; GetPlotResRef 0x0065FD30 over 0x0075F070]
#[test]
fn the_plot_commands_set_a_flag_and_answer_a_plots_names() {
    struct Case {
        name: &'static str,
        command: u16,
        args: Vec<Value>,
        stack: Vec<Value>,
    }
    let (mut w, mut scripts) = game();
    let (hero, party) = (w.hero(), w.party());
    let cases = [
        Case {
            name: "SetPartyPlotFlag",
            command: SET_PARTY_PLOT_FLAG,
            args: vec![O(party), s(QUEST), I(0), I(1), I(0)],
            stack: vec![],
        },
        Case {
            name: "GetPlotFlagName",
            command: GET_PLOT_FLAG_NAME,
            args: vec![s(QUEST), I(256)],
            stack: vec![s("FLAG_256")],
        },
        Case {
            name: "GetPlotEntryName",
            command: GET_PLOT_ENTRY_NAME,
            args: vec![s(QUEST)],
            stack: vec![I(10)],
        },
        Case {
            name: "GetPlotResRef",
            command: GET_PLOT_RES_REF,
            args: vec![s(QUEST)],
            stack: vec![s("quest")],
        },
    ];
    for case in cases {
        let stack = run_command(
            &mut plot_game(&mut w, Some(&mut scripts)),
            hero,
            case.command,
            &case.args,
        );
        assert_eq!(stack, case.stack, "{}", case.name);
    }
    assert!(read(&mut w, QUEST, 0), "SetPartyPlotFlag set the flag");
    let mut f = plot_game(&mut w, Some(&mut scripts));
    run_command(
        &mut f,
        hero,
        SET_PARTY_PLOT_FLAG,
        &[O(OBJECT_INVALID), s("nope"), I(6), I(1), I(0)],
    );
    assert!(
        f.game.printed().is_empty() && !read(&mut w, "nope", 6),
        "a plot not known: nothing"
    );
}

/// When GetPlotGUID runs with a party, the script command shall pop one string and push the GUID of the plot whose resref
/// is that string exactly, "" for any other string. [GetPlotGUID 0x0065FE60: 0x0065FEAA, 0x0065FF08, 0x0065FF44;
/// ForScript_GetPlotGUID 0x0075CB30: field 3 compared at 0x0075CBF4, 0x0075CC2A]
#[test]
fn get_plot_guid_answers_the_guid_of_the_exact_resref() {
    struct Case {
        name: &'static str,
        arg: &'static str,
        guid: &'static str,
    }
    const GUID: &str = "0123ABCD";
    #[rustfmt::skip]
    let cases = [
        Case { name: "its resref", arg: "plt_bears", guid: GUID },
        Case { name: "another plot's resref", arg: "plt_two", guid: "BBBB" },
        Case { name: "its resref in capitals", arg: "PLT_BEARS", guid: "" },
        Case { name: "its GUID", arg: GUID, guid: "" },
        Case { name: "a resref of no plot", arg: "plt_wolves", guid: "" },
        Case { name: "a shorter resref", arg: "plt_bear", guid: "" },
        Case { name: "with .plo", arg: "plt_bears.plo", guid: "" },
        Case { name: "the empty string", arg: "", guid: "" },
    ];
    let named = |guid: &str, resref: &str| quest_plot(guid, resref, u32::MAX, Vec::new());
    let mut w = plot_world([named(GUID, "plt_bears"), named("BBBB", "plt_two")]);
    for case in cases {
        let stack = run_command(
            &mut functions(&mut w, &Install, None),
            OBJECT_INVALID,
            GET_PLOT_GUID,
            &[s(case.arg)],
        );
        assert_eq!(stack, [s(case.guid)], "{}", case.name);
    }
    assert!(command_fails(
        &mut functions(&mut w, &Install, None),
        OBJECT_INVALID,
        GET_PLOT_GUID,
        &[I(3)]
    ));
    let party = w.party();
    w.destroy(party);
    let stack = run_command(
        &mut functions(&mut w, &Install, None),
        OBJECT_INVALID,
        GET_PLOT_GUID,
        &[s("plt_bears")],
    );
    assert_eq!(stack, [s("")], "no party: the empty string");
}

/// When GetPlotFlagRewardID runs, the script command shall pop the plot then the flag and push the reward of the first
/// flag of that id the plot lists, 0 for a plot or flag not found. [GetPlotFlagRewardID 0x00660100: 0x00660149,
/// 0x00660175, 0x006601AF; FindPlot 0x0075E850, the JZ at 0x0075F749; FindFlagStruct 0x0075C250: 0x0075C2DC, 0x0075C30D]
#[test]
fn get_plot_flag_reward_id_answers_the_listed_flags_reward() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        reward: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "by GUID", key: "aaaa", flag: 3, reward: 41 },
        Case { name: "a defined flag", key: "aaaa", flag: 200, reward: 7 },
        Case { name: "each plot its own", key: "bbbb", flag: 3, reward: 99 },
        Case { name: "by resref", key: "quest_a", flag: 3, reward: 41 },
        Case { name: "a flag rewarding nothing", key: "aaaa", flag: 4, reward: 0 },
        Case { name: "a flag the plot lacks, another has", key: "bbbb", flag: 200, reward: 0 },
        Case { name: "a resref in capitals", key: "QUEST_A", flag: 3, reward: 0 },
        Case { name: "a GUID in capitals", key: "AAAA", flag: 3, reward: 0 },
        Case { name: "a plot not known", key: "quest_c", flag: 3, reward: 0 },
        Case { name: "the empty name", key: "", flag: 3, reward: 0 },
        Case { name: "found wherever it is listed", key: "listing", flag: 4, reward: 40 },
        Case { name: "the first of two of one id", key: "listing", flag: 7, reward: 71 },
        Case { name: "the last stored id", key: "listing", flag: 127, reward: 1 },
        Case { name: "the first defined id", key: "listing", flag: 128, reward: 2 },
        Case { name: "a negative id listed", key: "listing", flag: -1, reward: 3 },
        Case { name: "a negative id not listed", key: "listing", flag: -2, reward: 0 },
    ];
    let rewarding = |guid: &str, resref: &str, flags: &[(i32, i32)]| {
        let flags = flags
            .iter()
            .map(|&(id, reward)| PlotFlagData {
                reward,
                ..bare_flag(id)
            })
            .collect();
        quest_plot(guid, resref, u32::MAX, flags)
    };
    let mut w = plot_world([
        rewarding("aaaa", "quest_a", &[(3, 41), (200, 7), (4, 0)]),
        rewarding("bbbb", "quest_b", &[(3, 99)]),
        rewarding(
            "cccc",
            "listing",
            &[(3, 30), (7, 71), (4, 40), (7, 72), (127, 1), (128, 2), (-1, 3)],
        ),
    ]);
    for case in cases {
        let args = [s(case.key), I(case.flag)];
        let stack = run_command(
            &mut functions(&mut w, &Install, None),
            OBJECT_INVALID,
            GET_PLOT_FLAG_REWARD_ID,
            &args,
        );
        assert_eq!(stack, [I(case.reward)], "{}", case.name);
    }
}
