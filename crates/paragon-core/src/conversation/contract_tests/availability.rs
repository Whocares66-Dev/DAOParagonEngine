//! The conversation's requirements: a line tested (`IsLineAvailable` 0x007F0D30: its condition script, its plot flag,
//! its visibility and the count of lines passed over), lines marked as played, and a list searched for its first
//! available line (`FirstAvailable` 0x007F1100, `FirstAvailableReply` 0x007F11F0) as the walk does from a reply to the
//! line below.

use super::*;
use crate::conversation::globals::ConversationGlobals;
use crate::conversation::line_rules::{
    PASS_LIMIT, Spoken, first_available, is_line_available, plot_holds, script_holds, spoken,
};
use crate::conversation::walk::{Answer, advance};

/// The conversation's owner in these tests.
const OWNER: u32 = 7;

/// Scripts that answer by name ("yes" 1, "no" 0, "minus" -1, "large" 0x10000, "void" no int, "set" 1 after setting flag
/// 1 of plot "p"; any other cannot be run), and log each run (`run <name>`) and each plot flag asked (`ask <plot>
/// <flag> <owner>`) in order. A flag reads as set where `set` holds it.
#[derive(Default)]
struct Probe {
    log: Vec<String>,
    /// Each run: its name, OBJECT_SELF and the two globals it saw.
    runs: Vec<(String, u32, ConversationGlobals)>,
    set: Vec<(&'static str, i32)>,
}

impl Scripts for Probe {
    fn run(&mut self, world: &mut World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        self.log.push(format!("run {name}"));
        self.runs
            .push((name.to_owned(), owner, world.conversation_state().globals));
        match name {
            "yes" => Ok(Some(1)),
            "no" => Ok(Some(0)),
            "minus" => Ok(Some(-1)),
            "large" => Ok(Some(0x0001_0000)),
            "void" => Ok(None),
            "set" => {
                self.set.push(("p", 1));
                Ok(Some(1))
            }
            _ => Err("no such script".into()),
        }
    }

    fn plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, owner: u32) -> bool {
        self.log.push(format!("ask {plot} {flag} {owner}"));
        self.set.iter().any(|&(p, f)| p == plot && f == flag)
    }

    fn set_plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: bool, _: u32) {}

    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }

    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

impl Probe {
    fn ran(&self) -> Vec<&str> {
        self.runs.iter().map(|r| r.0.as_str()).collect()
    }
}

/// What the walk has said: the once-a-conversation lines used, by index, and the lines passed over in a row.
fn said(used: &[u32], passed: u32) -> Spoken {
    Spoken {
        used: used.iter().copied().collect(),
        passed,
    }
}

/// A line whose condition runs `script` and tests flag 1 of plot "p" against `test` (no plot where `test` is None).
fn conditioned(script: &str, test: Option<u8>) -> FileLine {
    FileLine {
        condition: Check {
            script: script.into(),
            plot: if test.is_some() { "p".into() } else { String::new() },
            flag: 1,
            test: test.unwrap_or(0),
            ..Check::default()
        },
        ..FileLine::default()
    }
}

fn g((parameter, ambient): (i32, bool)) -> ConversationGlobals {
    ConversationGlobals { parameter, ambient }
}

/// When the take tests the starting lines, the conversation shall immediately test them in file order, each its
/// condition script with its parameter, then its plot flag, and take the first available. [IsLineAvailable 0x007F0D30,
/// RunLineConditionScript 0x007F0420, FirstAvailable 0x007F1100]
#[test]
fn starting_lines_are_tried_in_order_each_script_then_plot() {
    let tested = |text, name: &str, plot: &str, parameter| {
        let mut l = Some(npc(text, &[]));
        l.as_mut().unwrap().condition = Check {
            script: name.into(),
            plot: plot.into(),
            flag: 1,
            test: 1,
            parameter,
        };
        l
    };
    let lines = vec![tested(10, "no", "p", 7), tested(11, "yes", "q", 8), Some(npc(12, &[]))];
    let mut s = Stage::new(file(lines, &[0, 1, 2]));
    s.book.returns.insert("no", 0);
    s.book.returns.insert("yes", 1);
    s.begin();
    assert_eq!(s.book.calls[..4], ["run no", "get p 1", "run yes", "get q 1"]);
    assert_eq!((s.book.ran[0].parameter, s.book.ran[1].parameter), (7, 8));
    assert!(!s.book.ran[0].ambient);
    assert_eq!(
        s.mode.shown_line(),
        Some(2),
        "the first line whose script and plot both hold"
    );
}

/// When a line is tested, the conversation shall in this order run its condition script and ask its plot flag, both
/// whatever the other or its visibility and pass count answer. [IsLineAvailable 0x007F0D30: 0x007F0D79, 0x007F0DC0, the
/// ANDs at 0x007F0DF9..0x007F0E07]
#[test]
fn a_line_tested_runs_its_script_then_asks_its_plot_without_short_circuit() {
    // (case, its condition script, its plot test, its visibility, lines passed over, available); the line is index 0 of
    // text 20, the conversation has used index 0 and the party has seen text 20.
    const CASES: [(&str, &str, u8, i32, u32, bool); 6] = [
        ("a script answering 0", "no", 0, 0, 0, false),
        ("a script that cannot run", "missing", 0, 0, 0, false),
        ("a script that sets the flag its plot then reads", "set", 1, 0, 0, true),
        ("past the pass limit", "yes", 0, 0, PASS_LIMIT, false),
        ("a once-a-game line seen", "yes", 0, 2, 0, false),
        ("a once-a-conversation line used", "yes", 0, 1, 0, false),
    ];
    for (case, script, test, visibility, passed, available) in CASES {
        let mut world = World::default();
        world.conversation_state_mut().lines_spoken = vec![20];
        let mut probe = Probe::default();
        let l = FileLine {
            visibility,
            text: 20,
            ..conditioned(script, Some(test))
        };
        assert_eq!(
            is_line_available(&mut world, &mut probe, OWNER, &said(&[0], passed), 0, &l),
            available,
            "{case}"
        );
        assert_eq!(
            probe.log,
            [format!("run {script}"), format!("ask p 1 {OWNER}")],
            "{case}"
        );
    }
}

/// When a line's condition script runs for the owner, the conversation shall immediately count it met only if it ran
/// and answered an int other than 0; with no script, met unrun. [RunLineConditionScript 0x007F0420: 0x007F04E7,
/// 0x007F04F2, 0x007F0502, 0x007F051D, 0x007F0528; GetLineConditionScript 0x007EF850]
#[test]
fn a_condition_script_holds_on_a_non_zero_int() {
    // (case, the script, met)
    const CASES: [(&str, &str, bool); 7] = [
        ("1", "yes", true),
        ("-1", "minus", true),
        ("an int past 16 bits", "large", true),
        ("0", "no", false),
        ("no int", "void", false),
        ("a script that cannot run", "missing", false),
        ("no script", "", true),
    ];
    for (case, script, met) in CASES {
        let mut world = World::default();
        let mut probe = Probe::default();
        let l = conditioned(script, None);
        assert_eq!(script_holds(&mut world, &mut probe, 42, &l), met, "{case}");
        let expected: Vec<(&str, u32)> = if script.is_empty() { vec![] } else { vec![(script, 42)] };
        let runs: Vec<(&str, u32)> = probe.runs.iter().map(|r| (r.0.as_str(), r.1)).collect();
        assert_eq!(runs, expected, "{case}: run once, for the owner");
        let mut probe = Probe::default();
        assert_eq!(
            is_line_available(&mut world, &mut probe, 42, &said(&[], 0), 0, &l),
            met,
            "{case}"
        );
    }
}

/// A case of the two globals a condition leaves: those before, the line's ambient byte, its script and parameter, what
/// the script saw (none: no script) and what is left after.
type Globals = (
    &'static str,
    (i32, bool),
    bool,
    &'static str,
    i32,
    Option<(i32, bool)>,
    (i32, bool),
);

/// When a line's condition is tested, the conversation shall immediately set GetConversationEntryParameter to its
/// parameter and DialogIsAmbient to the line's ambient byte, before its script, left after.
/// [RunLineConditionScript 0x007F0420: 0x007F0486, 0x007F04C7, 0x007F04CA; GetLineConditionScriptParameter 0x007EF8E0:
/// 0x007EF920, 0x007EF930, 0x004EBCF8; IsLineAmbient 0x007EF660]
#[test]
fn a_condition_sets_the_parameter_and_the_ambient_flag_its_script_reads() {
    const CASES: [Globals; 9] = [
        (
            "a script sees its parameter",
            (0, false),
            false,
            "yes",
            7,
            Some((7, false)),
            (7, false),
        ),
        (
            "a parameter past 16 bits",
            (0, false),
            false,
            "yes",
            0x0001_0005,
            Some((0x0001_0005, false)),
            (0x0001_0005, false),
        ),
        (
            "a negative parameter",
            (0, false),
            false,
            "yes",
            -2,
            Some((-2, false)),
            (-2, false),
        ),
        ("set with no script", (0, false), true, "", 9, None, (9, true)),
        (
            "a negative parameter with no script",
            (0, false),
            false,
            "",
            -7,
            None,
            (-7, false),
        ),
        (
            "the line's own ambient byte",
            (0, false),
            true,
            "yes",
            0,
            Some((0, true)),
            (0, true),
        ),
        (
            "a line without the byte clears what one left",
            (0, true),
            false,
            "",
            0,
            None,
            (0, false),
        ),
        (
            "no parameter writes 0 over one left",
            (9, false),
            false,
            "yes",
            0,
            Some((0, false)),
            (0, false),
        ),
        (
            "a script that cannot run sees them too",
            (0, false),
            false,
            "missing",
            4,
            Some((4, false)),
            (4, false),
        ),
    ];
    for (case, before, ambient, script, parameter, seen, after) in CASES {
        let mut world = World::default();
        world.conversation_state_mut().globals = g(before);
        let mut probe = Probe::default();
        let l = FileLine {
            ambient,
            condition: Check {
                script: script.into(),
                parameter,
                ..Check::default()
            },
            ..FileLine::default()
        };
        script_holds(&mut world, &mut probe, OWNER, &l);
        assert_eq!(probe.runs.first().map(|r| r.2), seen.map(g), "{case}");
        assert_eq!(world.conversation_state().globals, g(after), "{case}");
    }
    let mut world = World::default();
    world.conversation_state_mut().globals = g((9, true));
    script_holds(&mut world, &mut Probe::default(), OWNER, &FileLine::default());
    assert_eq!(
        world.conversation_state().globals,
        g((0, false)),
        "a line with no condition at all"
    );
}

/// A case of a plot condition: the line's plot, flag and test, the flag the plots hold set, met, and whether it was
/// asked.
type Plotted = (
    &'static str,
    &'static str,
    i32,
    u8,
    Option<(&'static str, i32)>,
    bool,
    bool,
);

/// When a line's condition names a plot, the conversation shall immediately ask the owner's flag of it and count the
/// condition met when the flag equals the test made a bool; with no plot, met unasked. [PlotConditionHolds
/// 0x007EF090: 0x007EF095, 0x007EF0C6, 0x007EF0D7; IsLineAvailable 0x007F0D30: 0x007F0DAA; LineCondPlotGuid 0x007EF6B0,
/// LineCondPlotFlag 0x007EF740, LineCondPlotTest 0x007EF7D0]
#[test]
fn a_plot_condition_holds_when_the_flag_meets_its_test() {
    const CASES: [Plotted; 15] = [
        ("a set flag meets test 1", "p", 3, 1, Some(("p", 3)), true, true),
        ("a clear flag fails test 1", "p", 3, 1, None, false, true),
        ("a set flag fails test 0", "p", 3, 0, Some(("p", 3)), false, true),
        ("a clear flag meets test 0", "p", 3, 0, None, true, true),
        ("test 2 is as 1", "p", 3, 2, Some(("p", 3)), true, true),
        ("test 255 on a set flag", "p", 3, 255, Some(("p", 3)), true, true),
        ("test 255 on a clear flag", "p", 3, 255, None, false, true),
        ("flag 0 asked as any other", "p", 0, 1, Some(("p", 0)), true, true),
        ("flag 0 clear", "p", 0, 1, None, false, true),
        ("flag -1 asked as any other", "p", -1, 1, Some(("p", -1)), true, true),
        ("another plot's flag set", "p", 3, 1, Some(("q", 3)), false, true),
        ("another flag of the plot set", "p", 7, 1, Some(("p", 6)), false, true),
        ("no plot, test 1", "", 3, 1, None, true, false),
        ("no plot, test 0", "", 3, 0, None, true, false),
        ("no plot, flag 0 of no plot set", "", 0, 0, Some(("", 0)), true, false),
    ];
    for (case, plot, flag, test, set, met, asked) in CASES {
        let line = FileLine {
            condition: Check {
                plot: plot.into(),
                flag,
                test,
                ..Check::default()
            },
            ..FileLine::default()
        };
        let mut world = World::default();
        let mut probe = Probe {
            set: set.into_iter().collect(),
            ..Probe::default()
        };
        assert_eq!(plot_holds(&mut world, &mut probe, OWNER, &line), met, "{case}");
        let expected: Vec<String> = asked
            .then(|| format!("ask {plot} {flag} {OWNER}"))
            .into_iter()
            .collect();
        assert_eq!(probe.log, expected, "{case}: asked once, for the owner");
        probe.log.clear();
        assert_eq!(
            is_line_available(&mut world, &mut probe, OWNER, &said(&[], 0), 0, &line),
            met,
            "{case}"
        );
    }
}

/// When a line is tested, the conversation shall immediately refuse a once-a-conversation line whose index it used and
/// a once-a-game line whose text the party has seen. [WasLineUsedThisConversation 0x007F05B0: 0x007F05F8, 0x007F0605;
/// WasLineSeenInGame 0x007F0C80: 0x007F0CC9, 0x007F0CEC, 0x007F0CF8; IsLineAvailable 0x007F0D30: 0x007F0DEA,
/// 0x007F0DF6]
#[test]
fn a_once_line_is_refused_once_used_or_seen() {
    // (case, visibility, text, index, the indices this conversation used, the texts the party saw, available)
    const CASES: [(&str, i32, u32, u32, &[u32], &[u32], bool); 13] = [
        ("an unused once-a-conversation line", 1, 0, 3, &[], &[], true),
        ("other indices used", 1, 0, 3, &[2, 4], &[], true),
        ("a used once-a-conversation line", 1, 50, 3, &[3], &[], false),
        ("another index of the same text", 1, 50, 4, &[3], &[], true),
        ("an always line, its index used", 0, 50, 3, &[3], &[], true),
        ("a once-a-game line, its index used", 2, 50, 3, &[3], &[], true),
        ("an unseen once-a-game line", 2, 20, 3, &[], &[10, 30], true),
        (
            "a seen once-a-game line, in a new conversation",
            2,
            20,
            3,
            &[],
            &[20],
            false,
        ),
        ("the seen text at another index", 2, 20, 7, &[], &[20], false),
        ("other text at the seen line's index", 2, 21, 3, &[], &[20], true),
        ("an always line of a seen text", 0, 20, 3, &[], &[20], true),
        ("a once-a-conversation line of a seen text", 1, 20, 3, &[], &[20], true),
        ("a visibility the file uses for none", 5, 20, 3, &[3], &[20], true),
    ];
    for (case, visibility, text, index, used, seen, available) in CASES {
        let mut world = World::default();
        world.conversation_state_mut().lines_spoken = seen.to_vec();
        let l = FileLine {
            visibility,
            text,
            ..FileLine::default()
        };
        let mut probe = Probe::default();
        assert_eq!(
            is_line_available(&mut world, &mut probe, OWNER, &said(used, 0), index, &l),
            available,
            "{case}"
        );
    }
    let mut once = Some(npc(10, &[]));
    once.as_mut().unwrap().visibility = 2;
    let mut s = Stage::new(file(vec![once, Some(npc(11, &[]))], &[0, 1]));
    s.world.conversation_state_mut().lines_spoken.push(10);
    s.begin();
    assert_eq!(
        s.mode.shown_line(),
        Some(1),
        "a dialogue's start passes over a line seen in the game"
    );
}

/// When a line is played, the conversation shall immediately record it by its visibility: a once-a-game line's text in
/// the party's seen list once, first spoken first; a once-a-conversation line's index. [MarkLineSeenInGame 0x007F1700,
/// MarkLineUsedThisConversation 0x007F1640: 0x007F1695; CCParty::WriteToSave 0x006343A0]
#[test]
fn a_line_played_is_recorded_by_its_visibility() {
    // (case, visibility, each line played as (index, text), the indices used after, the party's seen texts after)
    const CASES: [(&str, i32, &[(u32, u32)], &[u32], &[u32]); 5] = [
        ("unknown positive", 3, &[(4, 40)], &[], &[]),
        ("negative", -1, &[(4, 40)], &[], &[]),
        (
            "once a game: each text once, in order",
            2,
            &[(0, 30), (1, 10), (2, 30), (3, 20), (4, 10)],
            &[],
            &[30, 10, 20],
        ),
        (
            "once a conversation: the index",
            1,
            &[(3, 50), (3, 50), (5, 50)],
            &[3, 5],
            &[],
        ),
        ("always: recorded nowhere", 0, &[(3, 50), (3, 50), (3, 50)], &[], &[]),
    ];
    for (case, visibility, played, used, seen) in CASES {
        let mut world = World::default();
        let mut once = std::collections::HashSet::new();
        for &(index, text) in played {
            let l = FileLine {
                visibility,
                text,
                ..FileLine::default()
            };
            spoken(&mut world, &mut once, index, &l);
        }
        let mut marked: Vec<u32> = once.into_iter().collect();
        marked.sort_unstable();
        assert_eq!(marked, used, "{case}");
        assert_eq!(world.conversation_state().lines_spoken, seen, "{case}");
        assert_eq!(
            crate::game::party::membership::write_to_save(&world).seen_lines,
            seen,
            "{case}: the save"
        );
    }
}

/// If 1000 or more lines have been passed over in a row, then the conversation shall immediately hold no line
/// available. [IsLineAvailable 0x007F0D30: `CMP 0x3E8; SETC BL` at 0x007F0D6B; Conversation +0x90]
#[test]
fn no_line_is_available_from_the_pass_limit_on() {
    // (case, lines passed over, a plain line available)
    const CASES: [(&str, u32, bool); 4] = [
        ("none passed over", 0, true),
        ("one under the limit", PASS_LIMIT - 1, true),
        ("at the limit", PASS_LIMIT, false),
        ("past the limit", PASS_LIMIT + 1, false),
    ];
    for (case, passed, available) in CASES {
        let mut world = World::default();
        let mut probe = Probe::default();
        let ok = is_line_available(
            &mut world,
            &mut probe,
            OWNER,
            &said(&[], passed),
            0,
            &FileLine::default(),
        );
        assert_eq!(ok, available, "{case}");
        assert!(
            probe.log.is_empty(),
            "{case}: a line with no condition runs and asks nothing"
        );
    }
}

/// A line of a list as a case writes it: "-" no line, "n" an NPC line, "r" a reply, "n1" an NPC line once a
/// conversation, and "n?<script>" or "r?<script>" one whose condition runs that script.
fn ln(spec: &str) -> Option<FileLine> {
    if spec == "-" {
        return None;
    }
    let (kind, script) = spec.split_once('?').unwrap_or((spec, ""));
    Some(FileLine {
        player: kind.starts_with('r'),
        text: 1,
        visibility: i32::from(kind.ends_with('1')),
        condition: Check {
            script: script.into(),
            ..Check::default()
        },
        ..FileLine::default()
    })
}

/// A case of a search: the lines, the candidates in their list's order, a reply wanted (else an NPC line), the indices
/// used, the line found and the scripts run.
type Search = (
    &'static str,
    &'static [&'static str],
    &'static [u32],
    bool,
    &'static [u32],
    Option<u32>,
    &'static [&'static str],
);

/// When the conversation searches a list for a line of a kind, it shall immediately answer the first available one of
/// that kind in list order, testing none after it or of the other kind. [FirstAvailable 0x007F1100: 0x007F11B5,
/// 0x007F11C8, 0x007F11CA, 0x007F11DA; FirstAvailableReply 0x007F11F0: 0x007F12A5, 0x007F12B8, 0x007F12CA; GetLine
/// 0x0068D840]
#[test]
fn a_search_answers_the_first_available_line_of_its_kind_in_list_order() {
    const NPC: bool = false;
    const REPLY: bool = true;
    const CASES: [Search; 13] = [
        (
            "the first available NPC line",
            &["n?no", "n?yes", "n?yes"],
            &[0, 1, 2],
            NPC,
            &[],
            Some(1),
            &["no", "yes"],
        ),
        (
            "the list's order, not the index",
            &["n?no", "n?yes", "n?yes"],
            &[2, 1],
            NPC,
            &[],
            Some(2),
            &["yes"],
        ),
        (
            "a reply passed over unasked",
            &["r?yes", "n"],
            &[0, 1],
            NPC,
            &[],
            Some(1),
            &[],
        ),
        (
            "a reply alone in an NPC search",
            &["r?yes", "n"],
            &[0],
            NPC,
            &[],
            None,
            &[],
        ),
        (
            "no line at an index passed over",
            &["n", "-", "n"],
            &[1, 2],
            NPC,
            &[],
            Some(2),
            &[],
        ),
        (
            "an NPC line passed over unasked",
            &["n?yes", "r"],
            &[0, 1],
            REPLY,
            &[],
            Some(1),
            &[],
        ),
        (
            "an NPC line alone in a reply search",
            &["n?yes", "r"],
            &[0],
            REPLY,
            &[],
            None,
            &[],
        ),
        (
            "a reply search in the list's order",
            &["r?no", "r?yes", "r?yes"],
            &[2, 1],
            REPLY,
            &[],
            Some(2),
            &["yes"],
        ),
        (
            "a reply search stops at the one found",
            &["r?no", "r?yes", "r?no"],
            &[0, 1, 2],
            REPLY,
            &[],
            Some(1),
            &["no", "yes"],
        ),
        (
            "no NPC line available",
            &["n?no", "n?missing"],
            &[0, 1],
            NPC,
            &[],
            None,
            &["no", "missing"],
        ),
        (
            "no reply available",
            &["r?no", "r?missing"],
            &[0, 1],
            REPLY,
            &[],
            None,
            &["no", "missing"],
        ),
        ("no candidates", &["n?no"], &[], NPC, &[], None, &[]),
        (
            "a candidate tested at its own index",
            &["n1", "n1"],
            &[0, 1],
            NPC,
            &[0],
            Some(1),
            &[],
        ),
    ];
    for (case, lines, candidates, reply, used, found, ran) in CASES {
        let lines: Vec<Option<FileLine>> = lines.iter().copied().map(ln).collect();
        let mut world = World::default();
        let mut probe = Probe::default();
        let at = first_available(&mut world, &mut probe, OWNER, &lines, candidates, reply, &said(used, 0));
        assert_eq!(at, found, "{case}");
        assert_eq!(probe.ran(), ran, "{case}");
    }
    // A bark's walk takes a reply below its line by itself, passing over an NPC child whose condition holds.
    let mut lines: Vec<Option<FileLine>> = ["n", "n?yes", "r", "n"].iter().copied().map(ln).collect();
    lines[0].as_mut().unwrap().children = vec![1, 2];
    lines[2].as_mut().unwrap().children = vec![3];
    let mut world = World::default();
    let mut probe = Probe::default();
    let next = advance(
        &mut world,
        &mut probe,
        OWNER,
        &lines,
        &mut said(&[], 0),
        0,
        Answer::ByItself,
    );
    assert_eq!(next, Some(3), "the reply's child");
    assert!(probe.ran().is_empty(), "the NPC child's condition not run");
}

/// An NPC line with `children`; with `fails`, its plot condition fails (flag 1 of plot "p" tested set, which no case
/// sets).
fn npc_below(children: &[u32], fails: bool) -> Option<FileLine> {
    let mut l = Some(npc(1, children));
    if fails {
        l.as_mut().unwrap().condition = Check {
            plot: "p".into(),
            flag: 1,
            test: 1,
            ..Check::default()
        };
    }
    l
}

/// When the walk leaves an NPC line by a reply, the conversation shall immediately go on to the first available NPC
/// child of that reply in its listed order, every child searched; with none, to no line. [Advance 0x007F1910:
/// 0x007F197E, 0x007F19B9; LineChildCount 0x007EF5B0: 0x007EF5F1, 0x007EF5FC; LineChildren 0x007EF610: 0x007EF652]
#[test]
fn a_reply_leads_to_its_first_available_npc_child_in_listed_order() {
    let r = |children: &[u32]| Some(reply(1, children));
    // (case, the lines, the reply taken from line 0 (none: the continue), the line gone on to)
    let cases: [(&str, Vec<Option<FileLine>>, Option<u32>, Option<u32>); 6] = [
        (
            "the last child when those before fail",
            vec![
                npc_below(&[4], false),
                npc_below(&[], true),
                npc_below(&[], true),
                npc_below(&[], false),
                r(&[1, 2, 3]),
            ],
            Some(4),
            Some(3),
        ),
        (
            "the first listed, not the lowest index",
            vec![
                npc_below(&[3], false),
                npc_below(&[], false),
                npc_below(&[], false),
                r(&[2, 1]),
            ],
            Some(3),
            Some(2),
        ),
        (
            "a child shared, from the first reply",
            vec![npc_below(&[1, 2], false), r(&[3]), r(&[3]), npc_below(&[], false)],
            Some(1),
            Some(3),
        ),
        (
            "a child shared, from the second reply",
            vec![npc_below(&[1, 2], false), r(&[3]), r(&[3]), npc_below(&[], false)],
            Some(2),
            Some(3),
        ),
        (
            "a reply with no children",
            vec![npc_below(&[1], false), r(&[])],
            Some(1),
            None,
        ),
        (
            "a continue from a line with no children",
            vec![npc_below(&[], false)],
            None,
            None,
        ),
    ];
    for (case, lines, taken, next) in cases {
        let mut world = World::default();
        let mut probe = Probe::default();
        let answer = taken.map_or(Answer::Continue, Answer::Reply);
        assert_eq!(
            advance(&mut world, &mut probe, OWNER, &lines, &mut said(&[], 0), 0, answer),
            next,
            "{case}"
        );
    }
}
