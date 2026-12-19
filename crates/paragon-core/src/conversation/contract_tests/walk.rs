//! The conversation's requirements: the walk, what playing a line or taking a reply does (its record, its action, its
//! switches) and which line comes next (`Conversation::PlayLine` 0x007F1EF0, `Advance` 0x007F1910, `RunAction`
//! 0x007EEDC0, `ApplyLineActiveSwitches` 0x007F0620).

use super::*;
use crate::conversation::globals::ConversationGlobals;
use crate::conversation::line_rules::{Spoken, first_available, passed_over, run_action, switch};

/// Fixture: the conversation's owner where the test needs no object for it.
const OWNER: u32 = 7;

/// What a script or a plot write saw, in the order they came.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// A script run: its name, its OBJECT_SELF, the two globals then, the game's seen lines then, and whether each
    /// watched creature was active then.
    Ran {
        name: String,
        owner: u32,
        globals: ConversationGlobals,
        seen: Vec<u32>,
        active: Vec<bool>,
    },
    /// A plot flag set: the plot, the flag, the value, the owner.
    Set(String, i32, bool, u32),
}

/// The scripts of these tests, logging each step: "missing" cannot be run, "no" and "zero" answer 0, "revive" activates
/// every watched creature and answers 1, any other answers 1. Every plot flag reads clear.
#[derive(Default)]
struct Log {
    steps: Vec<Step>,
    watched: Vec<u32>,
}

impl Scripts for Log {
    fn run(&mut self, world: &mut World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        let active = self
            .watched
            .iter()
            .map(|&i| world.activity(i).is_some_and(|o| o.active))
            .collect();
        self.steps.push(Step::Ran {
            name: name.into(),
            owner,
            globals: world.conversation_state().globals,
            seen: world.conversation_state().lines_spoken.clone(),
            active,
        });
        match name {
            "missing" => Err("no such script".into()),
            "no" | "zero" => Ok(Some(0)),
            "revive" => {
                for &i in &self.watched {
                    world.activity_mut(i).unwrap().active = true;
                }
                Ok(Some(1))
            }
            _ => Ok(Some(1)),
        }
    }

    fn plot_flag(&mut self, _: &mut World, _: &str, _: i32, _: u32) -> bool {
        false
    }

    fn set_plot_flag(&mut self, _: &mut World, plot: &str, flag: i32, value: bool, owner: u32) {
        self.steps.push(Step::Set(plot.into(), flag, value, owner));
    }

    fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
        None
    }

    fn deliver_now(&mut self, _: &mut World, _: u32, _: crate::scripting::events::EventData) {}
}

impl Log {
    /// The scripts run, by name.
    fn ran(&self) -> Vec<&str> {
        self.steps
            .iter()
            .filter_map(|s| match s {
                Step::Ran { name, .. } => Some(name.as_str()),
                Step::Set(..) => None,
            })
            .collect()
    }

    /// The flags set, each (plot, flag, value).
    fn set(&self) -> Vec<(&str, i32, bool)> {
        self.steps
            .iter()
            .filter_map(|s| match s {
                Step::Set(plot, flag, value, _) => Some((plot.as_str(), *flag, *value)),
                Step::Ran { .. } => None,
            })
            .collect()
    }
}

/// An NPC line with no text and these children.
fn n(children: &[u32]) -> FileLine {
    FileLine {
        children: children.to_vec(),
        ..FileLine::default()
    }
}

/// A reply with text and these children.
fn r(children: &[u32]) -> FileLine {
    FileLine {
        player: true,
        text: 1,
        children: children.to_vec(),
        ..FileLine::default()
    }
}

/// `l` with the condition script `name`.
fn when(l: FileLine, name: &str) -> FileLine {
    FileLine {
        condition: script(name),
        ..l
    }
}

/// `l` with this action.
fn acting(l: FileLine, action: Check) -> FileLine {
    FileLine { action, ..l }
}

/// An action of the script `name` (none where empty) that sets `flag` of `plot` (none where empty) to `test`.
fn plotted(name: &str, plot: &str, flag: i32, test: u8) -> Check {
    Check {
        script: name.into(),
        plot: plot.into(),
        flag,
        test,
        parameter: 0,
    }
}

/// An NPC line 0 whose one child is the reply 1 given (made a reply), with nothing below it.
fn taking(reply: FileLine) -> Vec<Option<FileLine>> {
    vec![Some(n(&[1])), Some(FileLine { player: true, ..reply })]
}

/// A line with these switches.
fn switching(switches: &[(&str, i32)]) -> FileLine {
    FileLine {
        switches: switches.iter().map(|&(t, v)| (t.to_string(), v)).collect(),
        ..FileLine::default()
    }
}

/// Whether each of `ids` is active.
fn actives(world: &World, ids: &[u32]) -> Vec<bool> {
    ids.iter().map(|&i| world.activity(i).unwrap().active).collect()
}

/// The once-a-conversation lines recorded, in order.
fn used(said: &Spoken) -> Vec<u32> {
    let mut used: Vec<u32> = said.used.iter().copied().collect();
    used.sort_unstable();
    used
}

// ---- The record.

#[test]
fn a_failed_shown_line_keeps_its_record_and_the_previous_lines_replies() {
    use crate::conversation::{dialogue_mode::Screen, walk::Played};

    let mut file = line_reply_line();
    let line = file.lines[2].as_mut().unwrap();
    line.action = script("missing");
    line.visibility = 2;
    let mut s = Stage::new(file);
    s.book.fails.insert("missing");
    let mut conversation = Conversation::open(s.library.open("talk").unwrap(), s.owner, OBJECT_INVALID);
    let mut screen = Screen::default();
    s.with(|_, barks, talk| {
        assert!(conversation.start(talk, barks, StartAt::FirstAvailable));
        assert_eq!(
            conversation.play_start_line(talk, Some(&mut screen), barks),
            Played::GoesOn
        );
        conversation.offer_replies(talk, 0, Some(&mut screen));
        assert_eq!(conversation.play(talk, 2, Some(&mut screen), barks), Played::Ends);
    });
    assert_eq!(s.book.ran("missing")[0].seen, [12]);
    assert_eq!(s.world.conversation_state().lines_spoken, [12]);
    assert_eq!(conversation.current_line(), Some(2));
    assert_eq!(screen.reply_state(), (Some(0), [Reply::Line(1)].as_slice()));
}

/// When a line is played or a reply taken, the conversation shall immediately record it seen before its action runs,
/// the record kept where the action cannot be run. [PlayLine 0x007F1EF0: 0x007F215A; Advance 0x007F1910: 0x007F1983,
/// 0x007F1996, 0x007F199B]
#[test]
fn a_line_is_recorded_before_its_action_runs() {
    /// (case, visibility, the action's script, what the action saw of the game's list, the conversation's list after,
    /// the line Advance goes on to)
    struct Case(
        &'static str,
        i32,
        &'static str,
        &'static [u32],
        &'static [u32],
        Option<u32>,
    );
    const CASES: [Case; 4] = [
        Case(
            "a reply once a game: the action sees its text",
            2,
            "look",
            &[40],
            &[],
            Some(2),
        ),
        Case("a reply once a conversation: its index", 1, "look", &[], &[1], Some(2)),
        Case("once a game, its action not run: kept", 2, "missing", &[40], &[], None),
        Case(
            "once a conversation, its action not run: kept",
            1,
            "missing",
            &[],
            &[1],
            None,
        ),
    ];

    // A shown line, as the dialogue plays it.
    let mut first = Some(npc(10, &[]));
    let l = first.as_mut().unwrap();
    l.visibility = 2;
    l.action = script("act");
    let mut s = Stage::new(file(vec![first], &[0]));
    s.begin();
    assert_eq!(
        s.book.ran("act")[0].seen,
        [10],
        "a shown line: recorded before its action"
    );

    for Case(case, visibility, action, seen, recorded, goes_to) in CASES {
        let mut world = World::default();
        let mut log = Log::default();
        let reply = FileLine {
            visibility,
            text: 40,
            action: script(action),
            ..r(&[2])
        };
        let lines = vec![Some(n(&[1])), Some(reply), Some(n(&[]))];
        let (next, said) = walk_on(&mut world, &mut log, OWNER, &lines, Answer::Reply(1));
        assert_eq!(next, goes_to, "{case}");
        assert!(
            matches!(&log.steps[0], Step::Ran { seen: s, .. } if s == seen),
            "{case}: {:?}",
            log.steps
        );
        assert_eq!(used(&said), recorded, "{case}");
        assert_eq!(
            world.conversation_state().lines_spoken.contains(&40),
            visibility == 2,
            "{case}"
        );
        assert_eq!(
            first_available(&mut world, &mut log, OWNER, &lines, &[1], true, &said),
            None,
            "{case}: not offered again"
        );
    }
}

// ---- The action.

/// When an action runs, the conversation shall immediately set the conversation parameter to the action's own and
/// DialogIsAmbient to whether the conversation is a bark, before its script, and leave them so. [RunAction 0x007EEDC0:
/// 0x007EEDF1, 0x007EEE00; GetLineActionScriptParameter 0x007EFBA0]
#[test]
fn an_action_sets_the_two_globals_before_its_script() {
    /// (case, the action's script, its parameter, a bark's, the globals its script saw (none with no script run), left)
    struct Case(&'static str, &'static str, i32, bool, Option<(i32, bool)>, (i32, bool));
    const CASES: [Case; 7] = [
        Case("its script sees both", "s", 7, true, Some((7, true)), (7, true)),
        Case(
            "a dialogue's action: DialogIsAmbient 0",
            "s",
            3,
            false,
            Some((3, false)),
            (3, false),
        ),
        Case("an empty action sets them all the same", "", 0, false, None, (0, false)),
        Case(
            "a parameter past 16 bits, whole",
            "s",
            0x0001_0005,
            false,
            Some((0x0001_0005, false)),
            (0x0001_0005, false),
        ),
        Case("a negative parameter", "s", -2, false, Some((-2, false)), (-2, false)),
        Case("a parameter with no script", "", -7, false, None, (-7, false)),
        Case(
            "a script that cannot run saw them",
            "missing",
            4,
            false,
            Some((4, false)),
            (4, false),
        ),
    ];
    for Case(case, name, parameter, bark, seen, left) in CASES {
        let mut world = World::default();
        // What an earlier line left, overwritten.
        world.conversation_state_mut().globals = ConversationGlobals {
            parameter: 9,
            ambient: !bark,
        };
        let mut log = Log::default();
        let action = Check {
            script: name.into(),
            parameter,
            ..Check::default()
        };
        run_action(&mut world, &mut log, OWNER, &action, bark);
        let saw: Vec<(i32, bool)> = log
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Ran { globals, .. } => Some((globals.parameter, globals.ambient)),
                Step::Set(..) => None,
            })
            .collect();
        assert_eq!(saw, seen.into_iter().collect::<Vec<_>>(), "{case}");
        let g = world.conversation_state().globals;
        assert_eq!((g.parameter, g.ambient), left, "{case}: not put back");
    }

    // The reply's action, not its condition, gives the parameter.
    let mut world = World::default();
    let mut log = Log::default();
    let reply = FileLine {
        condition: Check {
            parameter: 5,
            ..Check::default()
        },
        action: Check {
            script: "act".into(),
            parameter: 42,
            ..Check::default()
        },
        ..FileLine::default()
    };
    walk_on(&mut world, &mut log, OWNER, &taking(reply), Answer::Reply(1));
    assert!(matches!(&log.steps[..], [Step::Ran { globals, .. }] if globals.parameter == 42));
    assert_eq!(world.conversation_state().globals.parameter, 42);

    // A bark's walk acts the reply it takes with DialogIsAmbient 1.
    let mut world = World::default();
    let lines = taking(acting(FileLine::default(), script("yes")));
    let (next, _) = walk_on(&mut world, &mut log, OWNER, &lines, Answer::ByItself);
    assert_eq!(next, None, "no NPC child");
    assert!(world.conversation_state().globals.ambient);
}

/// When an action names a script, the conversation shall immediately run it on the owner and answer whether it could be
/// run, whatever it returned; with no script it shall run none and answer true. [RunAction 0x007EEDC0: 0x007EEE0A,
/// 0x007EEE0E, 0x007EEE3E; GetLineActionScript 0x007EFB10]
#[test]
fn an_actions_script_runs_on_the_owner_and_answers_whether_it_ran() {
    /// (case, the script, the scripts run, the answer)
    struct Case(&'static str, &'static str, &'static [&'static str], bool);
    const CASES: [Case; 4] = [
        Case("no script: none run, true", "", &[], true),
        Case("a script answering 0 ran: true", "zero", &["zero"], true),
        Case("a script that cannot run: false", "missing", &["missing"], false),
        Case("a named script", "den200_act", &["den200_act"], true),
    ];
    for Case(case, name, ran, answer) in CASES {
        let mut world = World::default();
        let mut log = Log::default();
        assert_eq!(
            run_action(&mut world, &mut log, 3, &script(name), false),
            answer,
            "{case}"
        );
        assert_eq!(log.ran(), ran, "{case}");
        assert!(
            log.steps.iter().all(|s| matches!(s, Step::Ran { owner: 3, .. })),
            "{case}: OBJECT_SELF the owner"
        );
    }

    // Taking a reply runs its action's script alone: not its condition's, not the NPC line's nor a sibling reply's.
    let mut world = World::default();
    let mut log = Log::default();
    let lines = taking(acting(when(FileLine::default(), "cond"), script("act")));
    walk_on(&mut world, &mut log, OWNER, &lines, Answer::Reply(1));
    assert_eq!(log.ran(), ["act"]);
    let mut log = Log::default();
    walk_on(
        &mut world,
        &mut log,
        OWNER,
        &taking(when(FileLine::default(), "cond")),
        Answer::Reply(1),
    );
    assert!(log.steps.is_empty(), "a condition's script alone runs nothing");
    let lines = vec![
        Some(acting(n(&[1, 2]), script("npc_act"))),
        Some(acting(r(&[]), script("taken"))),
        Some(acting(r(&[]), script("other"))),
    ];
    let mut log = Log::default();
    walk_on(&mut world, &mut log, OWNER, &lines, Answer::Reply(1));
    assert_eq!(log.ran(), ["taken"]);
}

/// When an action names a plot, the conversation shall immediately set that plot's flag to whether the action's test is
/// non-zero, after its script and whatever the script did. [RunAction 0x007EEDC0: 0x007EEE55, 0x007EEE59, 0x007EEE96;
/// GetLineActionPlotGuid 0x007EF970, GetLineActionPlotFlag 0x007EFA00, GetLineActionPlotTest 0x007EFA90]
#[test]
fn an_actions_plot_flag_is_set_to_its_test_after_its_script() {
    /// (case, the script, the plot, the flag, the test, the flag set and its value, none for no write)
    struct Case(&'static str, &'static str, &'static str, i32, u8, Option<(i32, bool)>);
    const CASES: [Case; 12] = [
        Case("test 0 clears", "s", "p", 130, 0, Some((130, false))),
        Case("test 1 sets", "s", "p", 130, 1, Some((130, true))),
        Case("test 2 sets", "s", "p", 3, 2, Some((3, true))),
        Case(
            "test 255, a missing test's default, sets",
            "s",
            "p",
            3,
            0xFF,
            Some((3, true)),
        ),
        Case(
            "a flag past 16 bits, whole",
            "s",
            "p",
            0x0001_0005,
            1,
            Some((0x0001_0005, true)),
        ),
        Case("a missing flag is flag 0", "s", "p", 0, 1, Some((0, true))),
        Case("a flag of -1, as any other", "s", "p", -1, 1, Some((-1, true))),
        Case(
            "a script that cannot run: set all the same",
            "missing",
            "p",
            2,
            1,
            Some((2, true)),
        ),
        Case("no script: set", "", "p", 3, 1, Some((3, true))),
        Case("no plot: none written", "s", "", 2, 1, None),
        Case("no plot, test 0: none written", "", "", 3, 0, None),
        Case("an empty action: none written", "", "", 0, 0, None),
    ];
    for Case(case, name, plot, flag, test, written) in CASES {
        let mut world = World::default();
        let mut log = Log::default();
        run_action(&mut world, &mut log, 3, &plotted(name, plot, flag, test), false);
        let set: Vec<(i32, bool)> = log.set().into_iter().map(|(_, f, v)| (f, v)).collect();
        assert_eq!(set, written.into_iter().collect::<Vec<_>>(), "{case}");
        if !name.is_empty() && written.is_some() {
            assert!(
                matches!(&log.steps[..], [Step::Ran { .. }, Step::Set(_, _, _, 3)]),
                "{case}: after the script"
            );
        }
    }

    // The action's plot, flag and test, not the condition's.
    let condition = |plot: &str, flag, test| Check {
        plot: plot.into(),
        flag,
        test,
        ..Check::default()
    };
    // (case, the condition, the action, the flags set)
    let rows = [
        (
            "a plot in the condition alone: none",
            condition("plt_cond", 5, 0),
            Check::default(),
            vec![],
        ),
        (
            "the action's plot",
            condition("plt_cond", 5, 0),
            plotted("", "plt_act", 2, 1),
            vec![("plt_act", 2, true)],
        ),
        (
            "the action's flag",
            condition("p", 9, 0),
            plotted("", "p", 4, 1),
            vec![("p", 4, true)],
        ),
        (
            "the action's test 1 over the condition's 0",
            condition("p", 3, 0),
            plotted("", "p", 3, 1),
            vec![("p", 3, true)],
        ),
        (
            "the action's test 0 over the condition's 1",
            condition("p", 3, 1),
            plotted("", "p", 3, 0),
            vec![("p", 3, false)],
        ),
    ];
    for (case, condition, action, set) in rows {
        let mut world = World::default();
        let mut log = Log::default();
        let reply = FileLine {
            condition,
            action,
            ..FileLine::default()
        };
        walk_on(&mut world, &mut log, OWNER, &taking(reply), Answer::Reply(1));
        assert_eq!(log.set(), set, "{case}");
        assert!(
            log.steps
                .iter()
                .all(|s| !matches!(s, Step::Set(_, _, _, o) if *o != OWNER)),
            "{case}"
        );
    }

    // A shown line's flag is set after its script runs.
    let mut first = Some(npc(10, &[]));
    first.as_mut().unwrap().action = Check {
        script: "act".into(),
        plot: "p".into(),
        flag: 2,
        test: 1,
        parameter: 5,
    };
    let mut s = Stage::new(file(vec![first], &[0]));
    s.begin();
    let act = s.book.ran("act")[0].clone();
    assert_eq!((act.parameter, act.ambient), (5, false));
    let at = |c: &str| s.book.calls.iter().position(|x| x == c).unwrap();
    assert!(at("run act") < at("set p 2 true"));
}

// ---- The next line.

/// When the player takes a reply, the conversation shall immediately go on to the first available NPC line among the
/// reply's children, in their order, and end where none is available. [Advance 0x007F1910: 0x007F19B9, 0x007F19BE;
/// FirstAvailable 0x007F1100]
#[test]
fn a_reply_goes_on_to_its_first_available_npc_child() {
    // (case, the lines (0 the NPC line, 1 the reply), the line gone on to, the scripts run)
    let rows: [(&str, Vec<Option<FileLine>>, Option<u32>, Vec<&str>); 3] = [
        (
            "a child that fails passed to the next",
            vec![
                Some(n(&[1])),
                Some(acting(r(&[2, 3]), script("yes"))),
                Some(when(n(&[]), "no")),
                Some(n(&[])),
            ],
            Some(3),
            vec!["yes", "no"],
        ),
        (
            "no child available: it ends after the action",
            vec![
                Some(n(&[1])),
                Some(acting(r(&[2]), script("yes"))),
                Some(when(n(&[]), "no")),
            ],
            None,
            vec!["yes", "no"],
        ),
        (
            "a reply that is no line: it ends, nothing run",
            vec![Some(n(&[1])), None, Some(n(&[]))],
            None,
            vec![],
        ),
    ];
    for (case, lines, goes_to, ran) in rows {
        let mut world = World::default();
        let mut log = Log::default();
        let (next, said) = walk_on(&mut world, &mut log, OWNER, &lines, Answer::Reply(1));
        assert_eq!(next, goes_to, "{case}");
        assert_eq!(log.ran(), ran, "{case}");
        assert!(
            said.used.is_empty() && world.conversation_state().lines_spoken.is_empty(),
            "{case}"
        );
    }
}

/// If a taken reply's action cannot be run, then the conversation shall immediately end there, searching none of the
/// reply's children. [Advance 0x007F1910: 0x007F199B, 0x007F199D; RunLineAction 0x007F0560; TakeReply 0x0068D8F0]
#[test]
fn a_reply_whose_action_cannot_run_ends_the_conversation() {
    /// (case, the reply's action script, the line gone on to, the scripts run)
    struct Case(&'static str, &'static str, Option<u32>, &'static [&'static str]);
    const CASES: [Case; 4] = [
        Case("no script: on to the child", "", Some(2), &["yes"]),
        Case("a script that ran: on to the child", "s", Some(2), &["s", "yes"]),
        Case(
            "a script answering 0 ran: on to the child",
            "zero",
            Some(2),
            &["zero", "yes"],
        ),
        Case(
            "a script that cannot run: ends, no child asked",
            "missing",
            None,
            &["missing"],
        ),
    ];
    for Case(case, name, goes_to, ran) in CASES {
        let mut world = World::default();
        let mut log = Log::default();
        let lines = vec![
            Some(n(&[1])),
            Some(acting(r(&[2]), plotted(name, "p", 3, 1))),
            Some(when(n(&[]), "yes")),
        ];
        let (next, _) = walk_on(&mut world, &mut log, OWNER, &lines, Answer::Reply(1));
        assert_eq!(next, goes_to, "{case}");
        assert_eq!(log.ran(), ran, "{case}");
        assert_eq!(log.set(), [("p", 3, true)], "{case}: its flag set whatever");
    }

    // In a dialogue: the conversation ends at the reply, its flag set, its record kept, the line below never shown.
    let mut conversation = line_reply_line();
    let reply = conversation.lines[1].as_mut().unwrap();
    reply.visibility = 2;
    reply.action = Check {
        script: "missing".into(),
        plot: "r".into(),
        flag: 1,
        test: 1,
        parameter: 0,
    };
    let mut s = Stage::new(conversation);
    s.book.fails.insert("missing");
    s.begin();
    s.answer(0);
    assert!(!s.mode.is_playing());
    assert!(s.book.calls.contains(&"set r 1 true".to_owned()));
    assert!(s.world.conversation_state().lines_spoken.contains(&11));
    assert!(!s.journal().iter().any(|l| l[1] == 12), "line 2 never shown");
}

/// When the player takes the continue that has no reply behind it, the conversation shall immediately go on to the
/// current line's own first available NPC child, recording and acting no reply. [Advance 0x007F1910: 0x007F1947,
/// 0x007F197E]
#[test]
fn the_continue_goes_on_to_the_lines_own_npc_child() {
    let mut world = World::default();
    let mut log = Log::default();
    let reply = FileLine {
        visibility: 1,
        ..acting(r(&[2]), script("yes"))
    };
    let lines = vec![Some(n(&[1, 3])), Some(reply), Some(n(&[])), Some(n(&[]))];
    let (next, said) = walk_on(&mut world, &mut log, OWNER, &lines, Answer::Continue);
    assert_eq!(next, Some(3));
    assert!(log.steps.is_empty(), "{:?}", log.steps);
    assert!(said.used.is_empty());
}

/// When a bark's walk goes on by itself, the conversation shall immediately take the line's first available reply,
/// record it and run its action, then go on to that reply's first available NPC child. [Advance 0x007F1910: 0x007F196D,
/// 0x007F1974, 0x007F1983; FirstAvailableReply 0x007F11F0]
#[test]
fn a_barks_walk_takes_its_first_available_reply_by_itself() {
    // (case, the lines, the line gone on to, the conversation's list after, the scripts run)
    let rows: [(&str, Vec<Option<FileLine>>, Option<u32>, Vec<u32>, Vec<&str>); 4] = [
        (
            "a reply that fails passed over",
            vec![Some(n(&[1, 2])), Some(when(r(&[]), "no")), Some(r(&[3])), Some(n(&[]))],
            Some(3),
            vec![],
            vec!["no"],
        ),
        (
            "the reply taken recorded and acted",
            vec![
                Some(n(&[1])),
                Some(FileLine {
                    visibility: 1,
                    ..acting(r(&[2]), script("yes"))
                }),
                Some(n(&[])),
            ],
            Some(2),
            vec![1],
            vec!["yes"],
        ),
        (
            "a reply with no NPC child: it ends",
            vec![Some(n(&[1])), Some(acting(r(&[]), script("yes")))],
            None,
            vec![],
            vec!["yes"],
        ),
        (
            "no reply available: it ends, nothing recorded or acted",
            vec![
                Some(n(&[1, 2])),
                Some(FileLine {
                    visibility: 1,
                    ..acting(when(r(&[3]), "no"), script("yes"))
                }),
                Some(n(&[])),
                Some(n(&[])),
            ],
            None,
            vec![],
            vec!["no"],
        ),
    ];
    for (case, lines, goes_to, recorded, ran) in rows {
        let mut world = World::default();
        let mut log = Log::default();
        let (next, said) = walk_on(&mut world, &mut log, OWNER, &lines, Answer::ByItself);
        assert_eq!(next, goes_to, "{case}");
        assert_eq!(used(&said), recorded, "{case}");
        assert_eq!(log.ran(), ran, "{case}");
        assert!(world.conversation_state().lines_spoken.is_empty(), "{case}");
    }
}

/// When a line is not shown, the conversation shall pass it over where its Skip is set or it has neither text nor cut,
/// and an ambient line only where it has no text; a reply is never passed over. [PlayLine 0x007F1EF0: 0x007F207B,
/// 0x007F20EC..0x007F2107]
#[test]
fn a_line_is_passed_over_by_its_skip_text_and_cut() {
    /// (case, a reply, Skip, ambient, a cut, its text empty, passed over)
    struct Case(&'static str, bool, bool, bool, bool, bool, bool);
    const CASES: [Case; 8] = [
        Case("a blank line", false, false, false, false, true, true),
        Case("a line with text", false, false, false, false, false, false),
        Case("a blank line that plays a cut", false, false, false, true, true, false),
        Case("a Skip line with text", false, true, false, false, false, true),
        Case("a blank reply", true, false, false, false, true, false),
        Case("a blank ambient line", false, false, true, false, true, true),
        Case("an ambient line with text", false, false, true, false, false, false),
        Case("a Skip ambient line with text", false, true, true, false, false, false),
    ];
    for Case(case, player, skip, ambient, cutscene, empty, passed) in CASES {
        let l = FileLine {
            player,
            skip,
            ambient,
            cutscene,
            ..FileLine::default()
        };
        assert_eq!(passed_over(empty, &l), passed, "{case}");
    }
}

/// When a request is taken, the conversation shall run the action of each line passed over ahead of the first shown
/// line before the dialogue mode is entered, and never journal it. [Start 0x007F2210, PlayLine 0x007F1EF0, OfferReplies
/// 0x007F1A40]
#[test]
fn a_line_passed_over_before_the_first_shown_acts_before_the_mode_is_entered() {
    let mut skipped = Some(npc(10, &[1]));
    let l = skipped.as_mut().unwrap();
    l.skip = true;
    l.action = script("passed");
    let mut s = Stage::new(file(vec![skipped, Some(reply(0, &[2])), Some(npc(12, &[]))], &[0]));
    s.begin();
    assert_eq!(s.book.ran("passed")[0].mode, GameMode::Explore);
    assert_eq!(s.mode.shown_line(), Some(2));
    assert_eq!(
        s.journal().iter().map(|l| l[1]).collect::<Vec<_>>(),
        [12],
        "only the line shown"
    );
}

/// When a shown line's continue walks through lines passed over to one whose replies are offered, the dialogue mode
/// shall go on offering that last line's replies, not the shown line's continue, at each later offer of the timer, a
/// Skip or a finished cut, and shall run each passed line's action once. [PlayLine 0x007F1EF0: +0x2C0 written at
/// 0x007F2197; OfferReplies 0x007F1A40: the pass-through at 0x007F1E66; GameModeDialog::Update 0x0068DDD0: the offers
/// on +0x2C0 at 0x0068DE90 and 0x0068E209; HandleMessage_SkipDialogMessage 0x0068DC10: 0x0068DCE4]
#[test]
fn a_continue_walked_through_lines_passed_over_offers_the_last_ones_replies() {
    /// Line `text` passed over (its Skip set), its action the script `name`.
    fn passed(text: u32, children: &[u32], name: &str) -> FileLine {
        let mut l = npc(text, children);
        l.skip = true;
        l.action = script(name);
        l
    }
    // The phylactery's walk (bhm700_phylacteryj, #590): a line shown whose continue leads through one line passed over
    // with no worded reply to a second passed over with two.
    let lines = vec![
        Some(npc(10, &[1])),
        Some(reply(0, &[2])),
        Some(passed(12, &[3], "first")),
        Some(reply(0, &[4])),
        Some(passed(14, &[5, 6], "second")),
        Some(reply(15, &[])),
        Some(reply(16, &[])),
    ];
    let mut s = Stage::new(file(lines, &[0]));
    s.begin();
    s.skip_line();
    let offered = |s: &Stage| s.mode.replies().iter().map(|r| r.line()).collect::<Vec<_>>();
    assert_eq!(
        offered(&s),
        [Some(5), Some(6)],
        "the continue walked to the last line passed over"
    );
    // The timer the pass-through wrote 0 runs out and offers again; then a Skip offers again.
    s.update(0.1);
    assert_eq!(offered(&s), [Some(5), Some(6)], "the timer's offer");
    s.skip();
    s.update(0.0);
    assert_eq!(offered(&s), [Some(5), Some(6)], "a Skip's offer");
    assert_eq!(s.mode.shown_line(), Some(0), "lines passed over are never shown");
    assert_eq!((s.book.ran("first").len(), s.book.ran("second").len()), (1, 1));
}

// ---- The switches.

/// When a line's switches of a phase apply, the conversation shall immediately, in the list's order, switch 1 on and 3
/// off as the line plays, 2 on and 4 off as the walk leaves it. [ApplyLineActiveSwitches 0x007F0620: 0x007F066F,
/// 0x007F0703..0x007F0767, 0x007F072C; GetLineActiveValueTag 0x007EFF80]
#[test]
fn a_switch_acts_by_its_value_and_phase() {
    /// Values no switch has: 0 (an entry without one), 5, -1, and past 16 bits with a low half of 1 to 4.
    const NO_SWITCH: [i32; 7] = [0, 5, -1, 0x0001_0001, 0x0001_0002, 0x0001_0003, 0x0001_0004];

    /// (case, the switches over `a` (inactive) and `b` (active), the line's play (else the walk leaving it), a and b
    /// after)
    struct Case(&'static str, &'static [(&'static str, i32)], bool, [bool; 2]);
    const CASES: [Case; 9] = [
        Case(
            "1 on and 3 off as the line plays",
            &[("a", 1), ("b", 3)],
            true,
            [true, false],
        ),
        Case(
            "2 and 4 wait as the line plays",
            &[("a", 2), ("b", 4)],
            true,
            [false, true],
        ),
        Case(
            "2 on and 4 off as the walk leaves",
            &[("a", 2), ("b", 4)],
            false,
            [true, false],
        ),
        Case(
            "1 and 3 do nothing as the walk leaves",
            &[("a", 1), ("b", 3)],
            false,
            [false, true],
        ),
        Case("no switches, as the line plays", &[], true, [false, true]),
        Case("no switches, as the walk leaves", &[], false, [false, true]),
        Case(
            "the later of two decides: on",
            &[("a", 3), ("a", 1)],
            true,
            [true, true],
        ),
        Case(
            "the later of two decides: off",
            &[("a", 1), ("a", 3)],
            true,
            [false, true],
        ),
        Case(
            "off at the play, on as the walk leaves: on",
            &[("a", 2), ("a", 3)],
            false,
            [true, true],
        ),
    ];
    for Case(case, switches, at_play, after) in CASES {
        let (mut world, _, owner, a, b) = switch_world();
        switch(&mut world, &mut Log::default(), owner, &switching(switches), at_play);
        assert_eq!(actives(&world, &[a, b]), after, "{case}");
    }
    for value in NO_SWITCH {
        for at_play in [true, false] {
            let (mut world, _, owner, a, b) = switch_world();
            switch(
                &mut world,
                &mut Log::default(),
                owner,
                &switching(&[("a", value), ("b", value)]),
                at_play,
            );
            assert_eq!(
                actives(&world, &[a, b]),
                [false, true],
                "value {value:#x}, at the play {at_play}"
            );
        }
    }
}

/// When a switch names a tag, the conversation shall immediately switch the creature the tag resolves to, inactive ones
/// included, and skip a tag that finds none or no creature. [ApplyLineActiveSwitches 0x007F0620: 0x007F06B6,
/// 0x007F06DB, 0x007F06EE, 0x007F071B]
#[test]
fn a_switch_reaches_the_creature_its_tag_finds() {
    // The nearer of two inactive creatures of the tag.
    let (mut world, area, owner, a, _) = switch_world();
    let far = world.add(ObjectType::Creature, "a", "far", area, Vec3::new(9.0, 0.0, 0.0));
    world.activity_mut(far).unwrap().active = false;
    switch(&mut world, &mut Log::default(), owner, &switching(&[("a", 1)]), true);
    assert_eq!(actives(&world, &[a, far]), [true, false], "the nearer inactive one");

    // A tag found by none and a placeable are skipped; the switches after them act.
    let (mut world, area, owner, a, b) = switch_world();
    let chest = world.add(ObjectType::Placeable, "chest", "c", area, Vec3::new(3.0, 0.0, 0.0));
    switch(
        &mut world,
        &mut Log::default(),
        owner,
        &switching(&[("nobody", 3), ("chest", 3), ("a", 1), ("b", 3)]),
        true,
    );
    assert_eq!(actives(&world, &[chest, a, b]), [true, true, false]);
}

/// When a switch acts on a creature, the conversation shall immediately switch it through the creature's own SetActive,
/// with that call's rules for a member, commands and a pending deactivation. [ApplyLineActiveSwitches 0x007F0620:
/// 0x007F0719; CCCreature::SetActive 0x006B5D90, 0x006B5DCB..0x006B5DDD; CCObject::SetActive 0x00698CD0]
#[test]
fn a_switch_acts_through_the_creatures_set_active() {
    // A party member is not deactivated; a creature deactivated has its waiting commands cleared.
    let (mut world, area, owner, _, b) = switch_world();
    let member = world.add(ObjectType::Creature, "m", "m", area, Vec3::new(4.0, 0.0, 0.0));
    crate::game::party::membership::set_follower_state(&mut world, member, crate::game::party::membership::ACTIVE);
    world
        .orders_mut(b)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData {
            is_static: false,
            ..crate::game::commands::CommandData::default()
        });
    switch(
        &mut world,
        &mut Log::default(),
        owner,
        &switching(&[("m", 3), ("b", 3)]),
        true,
    );
    assert_eq!(actives(&world, &[member, b]), [true, false]);
    assert!(
        world.orders(b).unwrap().commands.is_empty(),
        "the deactivated creature's commands cleared"
    );

    // An activation of a creature with a deactivation pending takes the mark back, its commands left.
    let (mut world, _, owner, _, b) = switch_world();
    world.activity_mut(b).unwrap().deactivating = true;
    world
        .orders_mut(b)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData::default());
    switch(&mut world, &mut Log::default(), owner, &switching(&[("b", 1)]), true);
    let a = world.activity(b).unwrap();
    assert!(a.active && !a.deactivating, "active, the pending deactivation gone");
    assert_eq!(world.orders(b).unwrap().commands.len(), 1, "its commands left");
}

/// When a line is played, the conversation shall apply its phase-0 switches before its speaker is found, so a speaker
/// they wake speaks it. [PlayLine 0x007F1EF0: 0x007F1FC1, 0x007F1FEB; LineSpeaker 0x007F0210]
#[test]
fn a_lines_switches_act_before_its_speaker_is_found() {
    let mut first = Some(npc(10, &[]));
    let l = first.as_mut().unwrap();
    l.speaker = "guard".into();
    l.switches = vec![("guard".into(), 1)];
    let mut s = Stage::new(file(vec![first], &[0]));
    let guard = s.creature("guard", Vec3::new(2.0, 0.0, 0.0));
    s.world.set_active(guard, false);
    s.begin();
    assert_eq!(s.mode.speaker(), Some(guard));
    assert!(s.world.activity(guard).unwrap().is_active());
}

/// When the walk leaves an NPC line, the conversation shall apply that line's phase-1 switches before the taken reply's
/// action runs. [Advance 0x007F1910: 0x007F1934, 0x007F1939; ApplyLineActiveSwitches 0x007F0620]
#[test]
fn a_lines_leaving_switches_act_before_the_replys_action() {
    let (mut world, _, owner, a, b) = switch_world();
    let mut log = Log {
        watched: vec![a, b],
        ..Log::default()
    };
    let lines = vec![
        Some(FileLine {
            children: vec![1],
            ..switching(&[("a", 2), ("b", 3)])
        }),
        Some(acting(r(&[2]), script("look"))),
        Some(n(&[])),
    ];
    let (next, _) = walk_on(&mut world, &mut log, owner, &lines, Answer::Reply(1));
    assert_eq!(next, Some(2));
    assert!(
        matches!(&log.steps[..], [Step::Ran { name, active, .. }] if name == "look" && active == &[true, true]),
        "2 acted, 3 (the play's) not, when the action ran: {:?}",
        log.steps
    );

    // In a dialogue: line 0's 4 deactivates its speaker as the walk leaves it.
    let mut first = Some(npc(10, &[1]));
    let l = first.as_mut().unwrap();
    l.speaker = "guard".into();
    l.switches = vec![("guard".into(), 1), ("guard".into(), 4)];
    let mut s = Stage::new(file(vec![first, Some(reply(11, &[2])), Some(npc(12, &[]))], &[0]));
    let guard = s.creature("guard", Vec3::new(2.0, 0.0, 0.0));
    s.world.set_active(guard, false);
    s.begin();
    assert!(s.world.activity(guard).unwrap().is_active(), "on as line 0 played");
    s.answer(0);
    assert!(
        !s.world.activity(guard).unwrap().is_active(),
        "off as the walk left line 0"
    );
    assert_eq!(s.mode.speaker(), Some(s.owner), "line 2's empty tag is the owner");
}

/// When a bark's walk goes on by itself, the conversation shall apply in this order: the line's phase-1 switches, the
/// replies' conditions, the line's phase-1 switches again. [Advance 0x007F1910: 0x007F1939, 0x007F1974]
#[test]
fn a_barks_walk_applies_the_leaving_switches_before_and_after_choosing() {
    let (mut world, _, owner, _, b) = switch_world();
    let mut log = Log {
        watched: vec![b],
        ..Log::default()
    };
    let lines = vec![
        Some(FileLine {
            children: vec![1],
            ..switching(&[("b", 4)])
        }),
        Some(when(r(&[2]), "revive")),
        Some(n(&[])),
    ];
    let (next, _) = walk_on(&mut world, &mut log, owner, &lines, Answer::ByItself);
    assert_eq!(next, Some(2));
    assert!(
        matches!(&log.steps[..], [Step::Ran { name, active, .. }] if name == "revive" && active == &[false]),
        "off before the reply's condition: {:?}",
        log.steps
    );
    assert_eq!(actives(&world, &[b]), [false], "and off again after it revived b");
}

/// When a reply is taken, the conversation shall never apply the reply's own switches, of either phase. [Advance
/// 0x007F1910: only the current line +0x38 passed to ApplyLineActiveSwitches 0x007F0620]
#[test]
fn a_replys_own_switches_never_act() {
    /// (case, the reply's switches over `a` (inactive) and `b` (active))
    struct Case(&'static str, &'static [(&'static str, i32)]);
    const CASES: [Case; 2] = [
        Case("every value of both phases", &[("a", 1), ("a", 2), ("b", 3), ("b", 4)]),
        Case("both offs of one creature", &[("b", 3), ("b", 4)]),
    ];
    for Case(case, switches) in CASES {
        let (mut world, _, owner, a, b) = switch_world();
        let mut log = Log::default();
        let reply = FileLine {
            switches: switches.iter().map(|&(t, v)| (t.to_string(), v)).collect(),
            ..r(&[2])
        };
        let lines = vec![Some(n(&[1])), Some(reply), Some(n(&[]))];
        let (next, _) = walk_on(&mut world, &mut log, owner, &lines, Answer::Reply(1));
        assert_eq!(next, Some(2), "{case}");
        assert_eq!(actives(&world, &[a, b]), [false, true], "{case}");
    }
}

/// `Conversation::Advance` (0x007F1910): passes `this->ambient != 0` (`Kind::Bark`) to `RunLineAction` even when a
/// specific reply index is given, and writes back `currentLine = startLine` when `currentLine == -1` before advancing.
#[test]
fn advance_0x007f1910_passes_bark_ambient_flag_and_writes_back_current_from_start() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let mut log = Log::default();
    let mut start_line = npc(10, &[1]);
    start_line.ambient = true;
    let mut reply_line = r(&[]);
    reply_line.action = script("bark_reply_action");
    let conv_file = Arc::new(file(vec![Some(start_line), Some(reply_line)], &[0]));
    let library = Library::default();
    let mut barks = AmbientDialogs::default();
    let mut conv = Conversation::open(conv_file, owner, OBJECT_INVALID);
    let mut talk = Talk {
        world: &mut world,
        scripts: &mut log,
        files: &library,
    };
    assert!(!conv.start(&mut talk, &mut barks, StartAt::FirstAvailable));
    assert_eq!(conv.current_line(), None);
    // Turn into a bark without setting `current` yet: `start` is Some(0), `current` is None.
    conv.become_bark(&mut talk);
    // Advance with explicit `Some(1)` reply (which has no NPC children, so `advance` returns `None`).
    let next = conv.advance(&mut talk, Some(1));
    assert_eq!(next, None);
    assert_eq!(
        conv.current_line(),
        Some(0),
        "currentLine written back from startLine even when Advance returns None"
    );
    assert!(
        matches!(
            log.steps.as_slice(),
            [Step::Ran { name, globals, .. }] if name == "bark_reply_action" && globals.ambient
        ),
        "RunLineAction receives DialogIsAmbient == 1 for Kind::Bark even with explicit reply: {:?}",
        log.steps
    );
}
