//! The script commands for reading and setting a party plot flag, finding a GUID by resref and looking up
//! a reward. The name getters are covered by world/game/data_tests.rs.

use super::*;
use crate::scripting::commands::names::{
    GET_PARTY_PLOT_FLAG, GET_PLOT_FLAG_REWARD_ID, GET_PLOT_GUID, SET_PARTY_PLOT_FLAG,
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

/// When GetPartyPlotFlag runs, the script command shall pop the object, the plot, the flag and, past three arguments,
/// the call-script int, and push the plot manager's answer, whatever the object. The script hears the caller as
/// owner (0x00660323, 0x00660329). [GetPartyPlotFlag 0x00660200:
/// 0x00660255, 0x00660280, 0x006602BB, 0x006602C4, 0x006602D6, 0x0066030D, 0x00660337, 0x00660346]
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
        let caller = w.add(ObjectType::Creature, "who", "who", OBJECT_INVALID, Vec3::ZERO);
        let mut f = plot_game(&mut w, Some(&mut scripts));
        let stack = run_command(&mut f, caller, GET_PARTY_PLOT_FLAG, &args);
        assert_eq!(stack, [I(case.answer)], "{}", case.name);
        if case.heard {
            assert_eq!(f.game.printed()[7], caller.to_string(), "{}", case.name);
        } else {
            assert!(f.game.printed().is_empty(), "{}: {:?}", case.name, f.game.printed());
        }
    }
}

/// If the client has no party, then the script command GetPartyPlotFlag shall immediately push FALSE and run no plot
/// script. [GetPartyPlotFlag 0x00660200: GetParty 0x005D57C0, the JZs at 0x00660300 and 0x0066030B, ESI zeroed at
/// 0x00660233]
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

/// SetPartyPlotFlag (0x0065FB90) pops the optional fifth argument only when present and
/// asks the party's manager to set the flag (0x0075F7E0). It pushes no result.
#[test]
fn set_party_plot_flag_stores_nonzero_as_true_and_pushes_nothing() {
    for (key, flag, value, call, stored, heard) in [
        (QUEST, 0, 1, Some(0), true, false),
        (QUEST, 0, 5, None, true, false),
        (QUEST, 0, -1, Some(1), true, true),
        ("nope", 6, 1, Some(0), false, false),
    ] {
        let (mut w, mut scripts) = game();
        let hero = w.hero();
        let object = if key == QUEST { w.party() } else { OBJECT_INVALID };
        let mut args = vec![O(object), s(key), I(flag), I(value)];
        args.extend(call.map(I));
        let mut f = plot_game(&mut w, Some(&mut scripts));
        let stack = run_command(&mut f, hero, SET_PARTY_PLOT_FLAG, &args);
        assert!(stack.is_empty(), "{args:?}");
        assert_eq!(!f.game.printed().is_empty(), heard, "{args:?}");
        assert_eq!(read(&mut w, key, flag), stored, "{args:?}");
    }
}

/// When GetPlotGUID runs with a party, the script command shall pop one string and push the GUID of the plot whose
/// resref is that string exactly, "" for any other string. [GetPlotGUID 0x0065FE60: 0x0065FEAA, 0x0065FF08, 0x0065FF44;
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
    let guid_of = |w: &mut World, arg| {
        run_command(
            &mut functions(w, &Install, None),
            OBJECT_INVALID,
            GET_PLOT_GUID,
            &[s(arg)],
        )
    };
    for case in cases {
        assert_eq!(guid_of(&mut w, case.arg), [s(case.guid)], "{}", case.name);
    }
    assert!(command_fails(
        &mut functions(&mut w, &Install, None),
        OBJECT_INVALID,
        GET_PLOT_GUID,
        &[I(3)]
    ));
    let party = w.party();
    w.destroy(party);
    assert_eq!(guid_of(&mut w, "plt_bears"), [s("")], "no party: the empty string");
}

/// When GetPlotFlagRewardID runs, the script command shall pop the plot then the flag and push the reward of the first
/// flag of that id the plot lists, 0 for a plot or flag not found. [GetPlotFlagRewardID 0x00660100: 0x00660149,
/// 0x00660175, 0x006601AF; FindPlot 0x0075E850, the JZ at 0x0075F749; FindFlagStruct 0x0075C250: 0x0075C2DC,
/// 0x0075C30D]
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
