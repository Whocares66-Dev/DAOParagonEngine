//! What a flag set TRUE tells the player: a quest filed, updated or completed with its alerts, the story text, the map's
//! destinations, a codex article unlocked, a tutorial page queued; and what a repeated or a FALSE set tells nobody.

use super::*;
use crate::gui::GameMode;
use crate::test_support::{ANY, Fixture, Strings, TableRows};
use crate::world::codex::{Codex, CodexAlert};
use crate::world::plots::plot::{JOB_BOARD_TYPE, QUEST_TYPE};

/// `jobboardplots`, the table SetPlotFlag asks for a board quest's VisibleFlag (0x0075FD41).
const JOB_BOARD_PLOTS: i32 = 116;
/// The tutorial type of the quests' plottypes.
const TUTORIAL_KIND: i32 = 40;
/// The string ids of the quests' talk table: a flag's text, an empty string and one the table lacks.
const FOUND_TEXT: u32 = 9;
const EMPTY_TEXT: u32 = 8;
const MISSING_TEXT: u32 = 7;
/// A defined flag every quest lists, with text and an assist.
const DEFINED: i32 = 200;

/// The quests' install: plottypes (40 a tutorial type), jobboardplots' one row (`plot_ref`'s flag 5 the one it shows),
/// and the talk table: 9 "Find the bandits.", 8 empty, 7 missing, every flag text and name 10 to 60 "text <id>".
fn quest_tables(plot_ref: &str) -> Fixture {
    let rows = TableRows::default()
        .int(JOB_BOARD_PLOTS, "VisibleFlag", ANY, 5)
        .text(JOB_BOARD_PLOTS, "PlotRef", ANY, plot_ref)
        .ids(JOB_BOARD_PLOTS, &[0])
        .int(PLOT_TYPES, "IsTutorial", TUTORIAL_KIND, 1);
    let texts = (10..=60).fold(Strings::default(), |s, id| s.string(id, &format!("text {id}")));
    let strings = texts
        .string(FOUND_TEXT as i32, "Find the bandits.")
        .string(EMPTY_TEXT as i32, "");
    Fixture::default().tables(rows).strings(strings)
}

/// The quests (resref, entry type, parent, priority, name), each GUID its resref in capitals, its name its own string, with
/// flags 0 text 10; 1 text 11, ending; 2 text 12; 3 no text, ending; 5 text 15; [`DEFINED`] text 20 pointing at "door";
/// each flag's area tag "area<id>" and offer "offer<id>".
const QUESTS: [(&str, i32, &str, i32, u32); 10] = [
    ("top1", 1, "grp", 0, 50),
    ("top2", 1, "", 2, 51),
    ("sub", 1, "top1", 0, 52),
    ("nolist", 1, "", 5, 53),
    ("orphan", 1, "nolist", 0, 54),
    ("board_top", JOB_BOARD_TYPE, "", 0, 55),
    ("grp", 14, "", 0, 56),
    ("bare", 1, "", 1, 57),
    ("story", 2, "", 0, 58),
    ("tut", TUTORIAL_KIND, "", 5, 59),
];

/// The name of the quest of `resref` in [`QUESTS`].
fn name_of(resref: &str) -> u32 {
    QUESTS.iter().find(|q| q.0 == resref).map(|q| q.4).unwrap()
}

/// A quest's flag of `id` with this journal text.
fn quest_flag(id: i32, journal: u32, ends_plot: bool) -> PlotFlagData {
    PlotFlagData {
        name: format!("F{id}"),
        journal,
        ends_plot,
        area_location_tag: format!("area{id}"),
        offer_id: format!("offer{id}"),
        ..bare_flag(id)
    }
}

/// The world of [`QUESTS`], with "texts" (type 1, priority 5, name 60: 0 text 9, 1 text 8, 2 text 7, 3 none), "nameless" (type 1,
/// priority 5, no name) and "assisting" (0 points at "npc", 1 stops pointing at it, 2 at "foo", "Foo", "bar", "foo").
fn quests() -> World {
    let flags = || {
        let defined = PlotFlagData {
            assists: vec![("door".into(), true)],
            ..quest_flag(DEFINED, 20, false)
        };
        let ids = [
            (0, 10, false),
            (1, 11, true),
            (2, 12, false),
            (3, u32::MAX, true),
            (5, 15, false),
        ];
        ids.map(|(id, text, ends)| quest_flag(id, text, ends))
            .into_iter()
            .chain([defined])
            .collect()
    };
    let mut plots: Vec<PlotData> = QUESTS
        .iter()
        .map(|&(resref, entry_type, parent, priority, name)| {
            let of = PlotOf {
                guid: &resref.to_ascii_uppercase(),
                resref,
                name,
                entry_type,
                parent,
                script: "",
            };
            PlotData {
                priority,
                ..plot(of, flags())
            }
        })
        .collect();
    let texts = [(0, FOUND_TEXT), (1, EMPTY_TEXT), (2, MISSING_TEXT), (3, u32::MAX)];
    let texts = texts.map(|(id, text)| quest_flag(id, text, false)).into();
    plots.push(PlotData {
        priority: 5,
        ..quest_plot("TEXTS", "texts", 60, texts)
    });
    plots.push(PlotData {
        priority: 5,
        ..quest_plot("NAMELESS", "nameless", u32::MAX, flags())
    });
    let points = |id, tags: &[(&str, bool)]| PlotFlagData {
        assists: tags.iter().map(|&(t, a)| (t.to_owned(), a)).collect(),
        ..bare_flag(id)
    };
    let assisting = vec![
        points(0, &[("npc", true)]),
        points(1, &[("npc", false)]),
        points(2, &[("foo", true), ("Foo", true), ("bar", true), ("foo", true)]),
    ];
    plots.push(quest_plot("ASSISTING", "assisting", u32::MAX, assisting));
    plot_world(plots)
}

/// Each (key, flag) set TRUE in turn over the quests' install.
fn set_all(w: &mut World, sets: &[(&str, i32)]) {
    for &(key, flag) in sets {
        set_by(w, &quest_tables("board_top"), key, flag, true);
    }
}

/// What the player has been told: the banners, the alerts, the three lists, the completions, the codex's alerts and the
/// tutorial pages.
fn told(w: &World) -> String {
    let codex = w.told::<crate::world::codex::CodexUpdate>().len();
    let lists = (listed(w), done(w), waiting(w));
    format!(
        "{:?} {:?} {lists:?} {:?} {codex} {}",
        banners(w),
        notices(w),
        completions(w),
        pages(w)
    )
}

/// If a flag already TRUE is set TRUE, then the plot manager shall immediately file, alert, complete, unlock and queue
/// nothing more, and leave the entry's Updated as it is. [SetPlotFlag 0x0075F7E0: the gate at 0x0075FC78]
#[test]
fn a_flag_already_true_tells_nothing_again() {
    struct Case {
        name: &'static str,
        before: &'static [(&'static str, i32)],
        key: &'static str,
        flag: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a quest's first flag", before: &[], key: QUEST, flag: 0 },
        Case { name: "an ending flag", before: &[(QUEST, 0)], key: QUEST, flag: 1 },
        Case { name: "a codex flag", before: &[], key: CODEX, flag: 0 },
        Case { name: "a tutorial flag", before: &[], key: TUTORIAL, flag: 0 },
    ];
    for case in cases {
        let (mut w, _) = game();
        for &(key, flag) in case.before {
            set(&mut w, key, flag, true);
        }
        set(&mut w, case.key, case.flag, true);
        w.plots_mut()
            .journal
            .in_progress
            .iter_mut()
            .for_each(|e| e.updated = false);
        let before = (told(&w), queued(&w, crate::world::codex::CODEX_UPDATED_EVENT).len());
        set(&mut w, case.key, case.flag, true);
        let after = (told(&w), queued(&w, crate::world::codex::CODEX_UPDATED_EVENT).len());
        assert_eq!(after, before, "{}", case.name);
        assert!(
            w.plots().journal.in_progress.iter().all(|e| !e.updated),
            "{}",
            case.name
        );
    }
}

/// When a flag is set FALSE, the plot manager shall immediately tell the journal, the codex, the tutorials and the map
/// nothing. [SetPlotFlag 0x0075F7E0: 0x0075FBA9, the assist walk at 0x0075FAB2 for a non-zero value only]
#[test]
fn a_flag_set_false_tells_nothing() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "an ending flag of a listed quest", key: QUEST, flag: 1 },
        Case { name: "a flag that points the map", key: QUEST, flag: 5 },
        Case { name: "a flag that stops pointing it", key: QUEST, flag: 6 },
        Case { name: "a codex flag", key: CODEX, flag: 0 },
        Case { name: "a tutorial flag", key: TUTORIAL, flag: 0 },
    ];
    for case in cases {
        let (mut w, _) = game();
        set(&mut w, QUEST, 0, true);
        set(&mut w, QUEST, 5, true);
        let before = (
            told(&w),
            destinations(&w),
            queued(&w, crate::world::codex::CODEX_UPDATED_EVENT).len(),
        );
        set(&mut w, case.key, case.flag, false);
        let after = (
            told(&w),
            destinations(&w),
            queued(&w, crate::world::codex::CODEX_UPDATED_EVENT).len(),
        );
        assert_eq!(after, before, "{}", case.name);
    }
}

/// When a top quest not in PlotList gets a flag with text that does not end it, the plot manager shall immediately raise
/// the quest banner if its priority is 0 or 1. [SetPlotFlag 0x0075F7E0: 0x0075FEFD, AddUberQuestAlert 0x00628FE0 at
/// 0x0075FF59; IsInPlotList 0x006EBB70 exact; IsInPlotGroups 0x006EBAC0]
#[test]
fn a_new_top_quest_of_priority_0_or_1_gets_the_banner() {
    struct Case {
        name: &'static str,
        before: &'static [(&'static str, i32)],
        listed: Option<&'static str>,
        completed: Option<&'static str>,
        key: &'static str,
        flag: i32,
        banner: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "priority 0, under a heading", before: &[], listed: None, completed: None, key: "top1", flag: 0, banner: true },
        Case { name: "priority 1", before: &[], listed: None, completed: None, key: "bare", flag: 0, banner: true },
        Case { name: "priority 2", before: &[], listed: None, completed: None, key: "top2", flag: 0, banner: false },
        Case { name: "a board quest", before: &[], listed: None, completed: None, key: "board_top", flag: 0, banner: false },
        Case { name: "listed in another case", before: &[], listed: Some("TOP1"), completed: None, key: "top1", flag: 0, banner: true },
        Case { name: "completed: PlotList alone is asked", before: &[], listed: None, completed: Some("top1"), key: "top1", flag: 0, banner: true },
        Case { name: "already listed", before: &[("top1", 0)], listed: None, completed: None, key: "top1", flag: 2, banner: false },
        Case { name: "a part, not top", before: &[("top1", 0)], listed: None, completed: None, key: "sub", flag: 0, banner: false },
        Case { name: "an ending flag", before: &[], listed: None, completed: None, key: "top1", flag: 1, banner: false },
    ];
    for case in cases {
        let mut w = quests();
        set_all(&mut w, case.before);
        w.plots_mut()
            .journal
            .in_progress
            .extend(case.listed.map(|r| entry(r, "")));
        w.plots_mut()
            .journal
            .completed
            .extend(case.completed.map(|r| entry(r, "")));
        w.forget_told::<crate::gui::QuestBanner>();
        set_all(&mut w, &[(case.key, case.flag)]);
        let want: Vec<&str> = case.banner.then_some(case.key).into_iter().collect();
        assert_eq!(banners(&w), want, "{}", case.name);
    }
}

/// When a quest flag with text files or updates an entry with no banner, the plot manager shall immediately raise the
/// alert "updated", named by the plot or its resref, unless it is in CompletedPlots.
/// [SetPlotFlag 0x0075F7E0: 0x0075FE83, 0x007600A0, IsInCompletedPlots 0x006EBBF0 exact; AddJournalAlert 0x00629CA0]
#[test]
fn a_quest_flag_filed_without_a_banner_says_updated() {
    struct Case {
        name: &'static str,
        before: &'static [(&'static str, i32)],
        completed: Option<&'static str>,
        key: &'static str,
        flag: i32,
        notices: &'static [(&'static str, &'static str, bool)],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a banner instead", before: &[], completed: None, key: "top1", flag: 0, notices: &[] },
        Case { name: "a later flag after the banner", before: &[("top1", 0)], completed: None, key: "top1", flag: 2, notices: &[("top1", "text 50", false)] },
        Case { name: "a new quest of priority 2", before: &[], completed: None, key: "top2", flag: 0, notices: &[("top2", "text 51", false)] },
        Case { name: "a completed quest", before: &[], completed: Some("top2"), key: "top2", flag: 0, notices: &[] },
        Case { name: "completed in another case", before: &[], completed: Some("TOP2"), key: "top2", flag: 0, notices: &[("top2", "text 51", false)] },
        Case { name: "a board quest's other flag", before: &[], completed: None, key: "board_top", flag: 0, notices: &[("board_top", "text 55", false)] },
        Case { name: "a plot with no name", before: &[], completed: None, key: "nameless", flag: 0, notices: &[("nameless", "nameless", false)] },
        Case { name: "a part held back", before: &[], completed: None, key: "orphan", flag: 0, notices: &[] },
        Case { name: "a story plot", before: &[], completed: None, key: "story", flag: 0, notices: &[] },
    ];
    for case in cases {
        let mut w = quests();
        set_all(&mut w, case.before);
        w.plots_mut()
            .journal
            .completed
            .extend(case.completed.map(|r| entry(r, "")));
        w.forget_told::<crate::gui::QuestNotice>();
        set_all(&mut w, &[(case.key, case.flag)]);
        assert_eq!(notices(&w), case.notices, "{}", case.name);
    }
}

/// When an ending flag of a quest in PlotList is set TRUE, the plot manager shall in this order: raise the alert, saying
/// completed for a top quest and updated for a part, then complete the plot. [SetPlotFlag 0x0075F7E0: 0x0075FFD9,
/// 0x007600F0, CompletePlot 0x006F5380 at 0x00760101]
#[test]
fn an_ending_flag_of_a_listed_quest_alerts_then_completes_it() {
    struct Case {
        name: &'static str,
        before: &'static [(&'static str, i32)],
        key: &'static str,
        flag: i32,
        notices: &'static [(&'static str, bool)],
        listed: &'static [&'static str],
        done: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a part: updated, marked, kept", before: &[("top1", 0), ("sub", 0)], key: "sub", flag: 1, notices: &[("sub", false)], listed: &["top1", "sub"], done: &[] },
        Case { name: "a top quest: completed, its part with it", before: &[("top1", 0), ("sub", 0)], key: "top1", flag: 1, notices: &[("top1", true)], listed: &[], done: &["top1", "sub"] },
        Case { name: "an ending flag with no text", before: &[("top2", 0)], key: "top2", flag: 3, notices: &[("top2", true)], listed: &[], done: &["top2"] },
        Case { name: "a quest not listed", before: &[], key: "top2", flag: 3, notices: &[], listed: &[], done: &[] },
        Case { name: "a part held back", before: &[("orphan", 0)], key: "orphan", flag: 1, notices: &[], listed: &[], done: &[] },
    ];
    for case in cases {
        let mut w = quests();
        set_all(&mut w, case.before);
        w.forget_told::<crate::gui::QuestNotice>();
        set_all(&mut w, &[(case.key, case.flag)]);
        let got: Vec<(&str, bool)> = notices(&w).into_iter().map(|(r, _, c)| (r, c)).collect();
        assert_eq!(got, case.notices, "{}", case.name);
        assert_eq!(
            (listed(&w), done(&w)),
            (case.listed.to_vec(), case.done.to_vec()),
            "{}",
            case.name
        );
    }
}

/// When a quest's flag with text files it, the plot manager shall immediately file it with its resref and name, the
/// flag's text, area tag and offer, Updated set, under the heading or quest its parent names.
/// [SetPlotFlag 0x0075F7E0: 0x0075FE83, 0x00760006, 0x0076000E, UpdateEntry 0x006F5040 at 0x0076003D]
#[test]
fn a_quests_flag_with_text_files_its_entry() {
    struct Case {
        name: &'static str,
        before: &'static [(&'static str, i32)],
        key: &'static str,
        flag: i32,
        parent: &'static str,
        group: &'static str,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a top quest", before: &[], key: "top2", flag: 2, parent: "", group: "" },
        Case { name: "a quest under a heading", before: &[], key: "top1", flag: 0, parent: "", group: "grp" },
        Case { name: "a part under its listed quest", before: &[("top1", 0)], key: "sub", flag: 5, parent: "top1", group: "" },
        Case { name: "by the GUID in capitals", before: &[], key: "TOP2", flag: 2, parent: "", group: "" },
    ];
    for case in cases {
        let mut w = quests();
        set_all(&mut w, case.before);
        set_all(&mut w, &[(case.key, case.flag)]);
        let resref = case.key.to_ascii_lowercase();
        let filed = w
            .plots()
            .journal
            .in_progress
            .iter()
            .find(|e| e.resref == resref)
            .cloned();
        let want = JournalEntry {
            resref,
            parent: case.parent.into(),
            group: case.group.into(),
            title: Some(name_of(&case.key.to_ascii_lowercase())),
            text: Some(10 + case.flag as u32),
            updated: true,
            area: format!("area{}", case.flag),
            offer_id: format!("offer{}", case.flag),
            ..Default::default()
        };
        assert_eq!(filed, Some(want), "{}", case.name);
    }
    // A Chanter's quest (type 12) under the board's quest (type 1) under a heading, and its own part.
    let chanter = |resref: &str, entry_type, parent: &str| PlotData {
        entry_type,
        parent: parent.into(),
        ..quest_plot(resref, resref, u32::MAX, vec![quest_flag(0, FOUND_TEXT, false)])
    };
    let mut w = plot_world([
        chanter("lot100pt_chanter", 1, "lot_plot_group"),
        chanter("lot100pt_bandits2", JOB_BOARD_TYPE, "lot100pt_chanter"),
        chanter("lot100pt_bandits2_sub", JOB_BOARD_TYPE, "lot100pt_bandits2"),
        chanter("lot_plot_group", 14, ""),
    ]);
    let order = [
        "lot100pt_chanter",
        "lot100pt_bandits2",
        "lot100pt_bandits2_sub",
        "lot_plot_group",
    ];
    set_all(&mut w, &order.map(|key| (key, 0)));
    let filed: Vec<_> = w
        .plots()
        .journal
        .in_progress
        .iter()
        .map(|e| (&*e.resref, &*e.parent, &*e.group))
        .collect();
    #[rustfmt::skip]
    assert_eq!(filed, [("lot100pt_chanter", "", "lot_plot_group"), ("lot100pt_bandits2", "lot100pt_chanter", ""), ("lot100pt_bandits2_sub", "lot100pt_bandits2", "")]);
}

/// If a quest flag's journal text does not resolve or is empty, then the plot manager shall immediately file nothing for
/// it and leave a listed entry's text as it was. [SetPlotFlag 0x0075F7E0's gate; LocString::HasText 0x004D1ED0:
/// 0x004D1EDA, 0x004D1EE3, 0x004D1EE9]
#[test]
fn a_quest_flag_without_text_files_nothing() {
    struct Case {
        name: &'static str,
        before: &'static [(&'static str, i32)],
        flag: i32,
        listed: &'static [(&'static str, Option<u32>)],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a text the talk table lacks", before: &[], flag: 2, listed: &[] },
        Case { name: "no text", before: &[], flag: 3, listed: &[] },
        Case { name: "an empty text", before: &[], flag: 1, listed: &[] },
        Case { name: "an empty text on a listed quest", before: &[("texts", 0)], flag: 1, listed: &[("texts", Some(FOUND_TEXT))] },
        Case { name: "a text that resolves", before: &[], flag: 0, listed: &[("texts", Some(FOUND_TEXT))] },
    ];
    for case in cases {
        let mut w = quests();
        set_all(&mut w, case.before);
        set_all(&mut w, &[("texts", case.flag)]);
        let got: Vec<_> = w
            .plots()
            .journal
            .in_progress
            .iter()
            .map(|e| (e.resref.as_str(), e.text))
            .collect();
        assert_eq!(got, case.listed, "{}", case.name);
    }
}

/// When a part whose parent is not in PlotList gets a flag with text, the plot manager shall immediately make it wait
/// with its resref, name, text, parent, area tag and offer, Updated clear, no alert.
/// [SetPlotFlag 0x0075F7E0: 0x0075FF92..0x0075FFC1; AddEntry 0x006F1CF0, 0x006F1DAB, 0x006F1DC1]
#[test]
fn a_part_of_a_quest_not_listed_waits_unseen() {
    let mut w = quests();
    set_all(&mut w, &[("orphan", 2)]);
    let waits = JournalEntry {
        resref: "orphan".into(),
        parent: "nolist".into(),
        title: Some(name_of("orphan")),
        text: Some(12),
        area: "area2".into(),
        offer_id: "offer2".into(),
        ..Default::default()
    };
    assert_eq!(w.plots().journal.orphans, [waits]);
    assert!(listed(&w).is_empty() && banners(&w).is_empty() && notices(&w).is_empty());
}

/// If a board quest's flag is the VisibleFlag of the jobboardplots row whose PlotRef is its resref exactly, then the plot
/// manager shall immediately file nothing for it. [SetPlotFlag 0x0075F7E0: 0x0075FD41, std::operator== 0x004C0DE0]
#[test]
fn a_board_quests_visible_flag_files_nothing() {
    struct Case {
        name: &'static str,
        plot_ref: &'static str,
        flag: i32,
        listed: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the row's flag", plot_ref: "board_top", flag: 5, listed: &[] },
        Case { name: "another flag", plot_ref: "board_top", flag: 0, listed: &["board_top"] },
        Case { name: "a PlotRef in another case names no plot", plot_ref: "BOARD_TOP", flag: 5, listed: &["board_top"] },
    ];
    for case in cases {
        let mut w = quests();
        set_by(&mut w, &quest_tables(case.plot_ref), "board_top", case.flag, true);
        assert_eq!(listed(&w), case.listed, "{}", case.name);
    }
}

/// If a plot is neither a quest, a board quest nor of a codex type, then the plot manager shall immediately file, alert
/// and unlock nothing for its flag, and keep the flag. [SetPlotFlag 0x0075F7E0: 0x0075FE23..0x0075FE28; IsCodexType
/// 0x0075BCB0]
#[test]
fn a_plot_of_no_quest_or_codex_type_tells_nothing() {
    let mut w = quests();
    set_all(&mut w, &[("story", 0)]);
    assert!(listed(&w).is_empty() && waiting(&w).is_empty() && notices(&w).is_empty() && banners(&w).is_empty());
    assert!(w.told::<crate::world::codex::CodexUpdate>().is_empty());
    assert!(read_by(&mut w, &quest_tables("board_top"), "story", 0));
}

/// When a quest alert is raised, the plot manager shall immediately give it the game mode of that moment, kept after the
/// mode changes. [AddJournalAlert 0x00629CA0: the loading test at 0x00629CAE, from SetPlotFlag 0x0075F7E0]
#[test]
fn a_quest_alert_keeps_the_mode_it_was_raised_in() {
    let mut w = quests();
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    set_all(&mut w, &[("top2", 0)]);
    w.enter_mode(GameMode::Explore);
    let modes: Vec<GameMode> = w.told::<crate::gui::QuestNotice>().iter().map(|n| n.mode).collect();
    assert_eq!(modes, [GameMode::Loading]);
}

/// When a flag of the journal's story plot is set TRUE, the plot manager shall immediately make its journal text the story
/// text, changed or not. [SetPlotFlag 0x0075F7E0: 0x0075FBB7..0x0075FC40, GetStoryPlotResRef at 0x0075FBEA]
#[test]
fn a_story_plot_flag_sets_the_story_text() {
    struct Case {
        name: &'static str,
        key: &'static str,
        flag: i32,
        story: u32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "another plot's flag", key: "top1", flag: 0, story: u32::MAX },
        Case { name: "the story plot's flag", key: "story", flag: 0, story: 10 },
        Case { name: "by its GUID in capitals", key: "STORY", flag: 1, story: 11 },
        Case { name: "a flag already TRUE, written again", key: "story", flag: 2, story: 12 },
    ];
    let mut w = quests();
    w.plots_mut().journal.story_plot = "story".into();
    set_all(&mut w, &[("story", 2)]);
    for case in cases {
        w.plots_mut().journal.story_text = u32::MAX;
        set_all(&mut w, &[(case.key, case.flag)]);
        assert_eq!(w.plots().journal.story_text, case.story, "{}", case.name);
    }
}

/// When a defined flag with text is set TRUE, the plot manager shall immediately tell the journal again at every such set,
/// and point the map at none of its assist tags. [SetPlotFlag 0x0075F7E0: GetStoredFlag of a flag past 127 is 0, the gate
/// 0x0075FC78; the branch at 0x0075F94B passes the assists]
#[test]
fn a_defined_flags_set_tells_the_journal_every_time_and_points_the_map_nowhere() {
    let mut w = quests();
    set_all(&mut w, &[("top2", DEFINED)]);
    assert_eq!(notices(&w).len(), 1);
    set_all(&mut w, &[("top2", DEFINED)]);
    assert_eq!(notices(&w).len(), 2);
    assert_eq!(listed(&w), ["top2"]);
    assert!(destinations(&w).is_empty());
}

/// When a stored flag is set TRUE, the plot manager shall immediately add the plot's own GUID to each assist tag that
/// advances the plot, at every such set, and take it off each that does not. [SetPlotFlag 0x0075F7E0:
/// 0x0075FAB2..0x0075FB89, GetPlotGuid 0x0075C390 at 0x0075FB00; AddPlotDestination 0x006F6130, 0x006F58E0]
#[test]
fn an_assist_tag_is_pointed_at_or_cleared_by_the_plots_guid() {
    struct Case {
        name: &'static str,
        saved: &'static [&'static str],
        sets: &'static [i32],
        npc: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "an advancing assist", saved: &[], sets: &[0], npc: &["ASSISTING"] },
        Case { name: "pointed again at each set", saved: &[], sets: &[0, 0], npc: &["ASSISTING", "ASSISTING"] },
        Case { name: "a clear assist takes it off", saved: &[], sets: &[0, 1], npc: &[] },
        Case { name: "a saved GUID of another plot stays", saved: &["ASSISTING", "OTHER"], sets: &[1], npc: &["OTHER"] },
    ];
    for case in cases {
        let mut w = quests();
        if !case.saved.is_empty() {
            w.plots_mut().journal.destinations =
                vec![("npc".into(), case.saved.iter().map(|g| (*g).to_owned()).collect())];
        }
        for &flag in case.sets {
            set_all(&mut w, &[("assisting", flag)]);
        }
        let npc = destinations(&w)
            .into_iter()
            .find(|(t, _)| t == "npc")
            .map(|(_, g)| g)
            .unwrap_or_default();
        assert_eq!(npc, case.npc, "{}", case.name);
    }
}

/// When a destination is added, the journal shall immediately keep it under its tag compared exactly, the tags in their
/// sorted order. [AddPlotDestination 0x006F6130: std::map::lower_bound 0x006EE3E0 at 0x006F6175, the insert 0x006F61D4]
#[test]
fn the_destinations_are_keyed_by_the_exact_tag_in_sorted_order() {
    let mut w = quests();
    set_all(&mut w, &[("assisting", 2)]);
    let tags: Vec<(String, usize)> = destinations(&w).into_iter().map(|(t, g)| (t, g.len())).collect();
    assert_eq!(
        tags,
        [("Foo".to_owned(), 1), ("bar".to_owned(), 1), ("foo".to_owned(), 2)]
    );
}

/// A plottypes row that is a codex type (IsCodex), a tutorial type too or not.
const CODEX_TUTORIAL: i32 = 30;
const CODEX_PLAIN: i32 = 31;

/// The codex plots' install: plottypes 30 and 31 codex types, 30 a tutorial type too; every string "text".
fn codex_tables() -> Fixture {
    let rows = TableRows::default()
        .int(PLOT_TYPES, "IsCodex", CODEX_TUTORIAL, 1)
        .int(PLOT_TYPES, "IsCodex", CODEX_PLAIN, 1)
        .int(PLOT_TYPES, "IsTutorial", CODEX_TUTORIAL, 1);
    Fixture::default()
        .tables(rows)
        .strings(Strings::default().string(7, "text"))
}

/// A world of one codex plot of `entry_type`, priority 0, resref "cod_a", its flag 2 of text 7, with its locked article.
fn one_article(entry_type: i32) -> World {
    let flags = vec![PlotFlagData {
        journal: 7,
        ..bare_flag(2)
    }];
    let mut w = plot_world([PlotData {
        entry_type,
        ..quest_plot("abc", "cod_a", u32::MAX, flags)
    }]);
    w.plots_mut().journal.codex = Codex::with_groups([entry_type]);
    w.plots_mut().journal.codex.add_codex_entry(entry_type, "cod_a", 1);
    w
}

/// When a codex plot's flag with text is set TRUE, the codex shall immediately unlock its article with that text at the
/// flag's index and mark it unread; a flag with no text leaves it locked. [SetPlotFlag 0x0075F7E0 at 0x0075FE19;
/// UpdateCodexEntry 0x006F42D0, 0x006F2C50]
#[test]
fn a_codex_flag_with_text_unlocks_its_article_unread() {
    let (mut w, _) = game();
    set(&mut w, CODEX, 3, true);
    assert!(article(&w, "codex_art").locked, "a flag with no text");
    set(&mut w, CODEX, 1, true);
    set(&mut w, CODEX, 0, true);
    let unlocked = article(&w, "codex_art");
    assert!(!unlocked.locked && unlocked.updated);
    assert_eq!(unlocked.descriptions[..2], [400, 401]);
    assert_eq!(w.plots().journal.codex.get_unread_codex_entry_names(), ["codex_art"]);
}

/// When a codex article is updated by a set of a plot not of a tutorial type, the codex shall immediately queue event 100
/// to the module, string 0 the resref, int 0 = 1 when the article was locked. [UpdateCodexEntry 0x006F42D0, notify from
/// SetPlotFlag 0x0075F7E0: !IsTutorialType 0x0075BCF0]
#[test]
fn a_codex_update_queues_event_100_to_the_module() {
    let (mut w, _) = game();
    set(&mut w, CODEX, 1, true);
    set(&mut w, CODEX, 0, true);
    let events = queued(&w, crate::world::codex::CODEX_UPDATED_EVENT);
    let got: Vec<(&str, i32, u32)> = events
        .iter()
        .map(|e| (&*e.data.strings()[0], e.data.ints()[0], e.target))
        .collect();
    assert_eq!(got, [("codex_art", 1, w.module()), ("codex_art", 0, w.module())]);
    let mut w = one_article(CODEX_TUTORIAL);
    set_by(&mut w, &codex_tables(), "cod_a", 2, true);
    assert!(
        !article(&w, "cod_a").locked,
        "a tutorial codex plot unlocks its article"
    );
    assert!(queued(&w, crate::world::codex::CODEX_UPDATED_EVENT).is_empty());
}

/// When a codex article that was locked is unlocked by a set of a plot of priority 0 or 1 and not of a tutorial type, the
/// codex shall immediately raise the codex banner. [UpdateCodexEntry 0x006F42D0, AddUberCodexAlert]
#[test]
fn a_newly_unlocked_article_raises_the_codex_banner() {
    struct Case {
        name: &'static str,
        entry_type: i32,
        alerts: &'static [Option<CodexAlert>],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a codex plot", entry_type: CODEX_PLAIN, alerts: &[Some(CodexAlert::Banner)] },
        Case { name: "a tutorial codex plot", entry_type: CODEX_TUTORIAL, alerts: &[] },
    ];
    for case in cases {
        let mut w = one_article(case.entry_type);
        set_by(&mut w, &codex_tables(), "cod_a", 2, true);
        let alerts: Vec<_> = w
            .told::<crate::world::codex::CodexUpdate>()
            .iter()
            .map(|u| u.alert)
            .collect();
        assert_eq!(alerts, case.alerts, "{}", case.name);
    }
}

/// When a flag of a plot whose plottypes IsTutorial cell is not 0 is set TRUE, the plot manager shall immediately queue a
/// tutorial page, with the ShowTutorials option on. [SetPlotFlag 0x0075F7E0: 0x0076014A, 0x00760162; IsTutorialType
/// 0x0075BCF0, SETNZ at 0x0075BD27]
#[test]
fn a_tutorial_types_flag_queues_a_page() {
    struct Case {
        name: &'static str,
        cell: Option<i32>,
        show: bool,
        pages: usize,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "IsTutorial 2", cell: Some(2), show: true, pages: 1 },
        Case { name: "IsTutorial 1", cell: Some(1), show: true, pages: 1 },
        Case { name: "IsTutorial 0", cell: Some(0), show: true, pages: 0 },
        Case { name: "no plottypes row", cell: None, show: true, pages: 0 },
        Case { name: "ShowTutorials off", cell: Some(1), show: false, pages: 0 },
    ];
    for case in cases {
        const KIND: i32 = 20;
        let rows = TableRows::default().int(PLOT_TYPES, "IsTutorial", KIND, case.cell.unwrap_or_default());
        let rows = if case.cell.is_some() {
            rows
        } else {
            TableRows::default()
        };
        let data = Fixture::default()
            .tables(rows)
            .strings(Strings::default().string(9, "text"));
        let flags = vec![PlotFlagData {
            journal: 9,
            ..bare_flag(0)
        }];
        let mut w = plot_world([PlotData {
            entry_type: KIND,
            ..quest_plot("t", "t", 7, flags)
        }]);
        w.interface_mut().tutorials.show = case.show;
        set_by(&mut w, &data, "t", 0, true);
        assert_eq!(pages(&w), case.pages, "{}", case.name);
    }
}

/// When a tutorial plot's flag n is set TRUE, the plot manager shall immediately set flag n + 1 TRUE through the same set
/// and key while the plot lists it, ShowTutorials on or off. [SetPlotFlag 0x0075F7E0: 0x007601AB..0x007601C5, the key
/// passed on at 0x007601AE; HasFlag 0x0075F640, 0x0075F67E]
#[test]
fn a_tutorial_flag_sets_the_next_while_the_plot_lists_it() {
    struct Case {
        name: &'static str,
        key: &'static str,
        show: bool,
        pages: usize,
        set: [bool; 5],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "flags 0, 1, 2, 4: up to the first missing", key: "chain", show: true, pages: 3, set: [true, true, true, false, false] },
        Case { name: "by its GUID in capitals", key: "CHAIN", show: true, pages: 3, set: [true, true, true, false, false] },
        Case { name: "flags 0, 2: the next missing", key: "gap", show: true, pages: 1, set: [true, false, false, false, false] },
        Case { name: "flags 2, 0, 1: listed anywhere", key: "shuffled", show: true, pages: 3, set: [true, true, true, false, false] },
        Case { name: "ShowTutorials off: set, no pages", key: "chain", show: false, pages: 0, set: [true, true, true, false, false] },
        Case { name: "a plot it lacks", key: "nowhere", show: true, pages: 0, set: [false; 5] },
        Case { name: "a save-only plot", key: "unloaded", show: true, pages: 0, set: [false; 5] },
    ];
    let tutorial = |guid: &str, resref: &str, ids: &[i32]| PlotData {
        entry_type: TUTORIAL_KIND,
        ..quest_plot(
            guid,
            resref,
            7,
            ids.iter().map(|&id| quest_flag(id, 10, false)).collect(),
        )
    };
    for case in cases {
        let mut w = plot_world([
            tutorial("CHAIN", "chain", &[0, 1, 2, 4]),
            tutorial("GAP", "gap", &[0, 2]),
            tutorial("SHUFFLED", "shuffled", &[2, 0, 1]),
        ]);
        w.plots_mut().manager.load(&[("unloaded".to_owned(), [0; 4])]);
        w.interface_mut().tutorials.show = case.show;
        let data = quest_tables("board_top");
        set_by(&mut w, &data, case.key, 0, true);
        let set: Vec<bool> = (0..5).map(|flag| read_by(&mut w, &data, case.key, flag)).collect();
        assert_eq!((pages(&w), set), (case.pages, case.set.to_vec()), "{}", case.name);
    }
}

/// When a flag of a quest or a board quest whose plottypes row marks IsTutorial is set TRUE, the plot manager shall
/// immediately file it the journal way and then also queue its tutorial page and set its next flag. [SetPlotFlag
/// 0x0075F7E0: the tutorial step at 0x0076014A follows the journal/codex if/else (decomp PlotManager.cpp:857-864)]
#[test]
fn a_journal_way_plot_of_a_tutorial_type_still_queues_its_page() {
    struct Case {
        name: &'static str,
        entry_type: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a quest", entry_type: QUEST_TYPE },
        Case { name: "a board quest", entry_type: JOB_BOARD_TYPE },
    ];
    for case in cases {
        let rows = TableRows::default().int(PLOT_TYPES, "IsTutorial", case.entry_type, 1);
        let data = Fixture::default()
            .tables(rows)
            .strings(Strings::default().string(FOUND_TEXT as i32, "Find the bandits."));
        let flags = vec![quest_flag(0, FOUND_TEXT, false), quest_flag(1, FOUND_TEXT, false)];
        let mut w = plot_world([PlotData {
            entry_type: case.entry_type,
            priority: 5,
            ..quest_plot("Q", "q", u32::MAX, flags)
        }]);
        w.interface_mut().tutorials.show = true;
        set_by(&mut w, &data, "q", 0, true);
        let next = read_by(&mut w, &data, "q", 1);
        assert_eq!((listed(&w), pages(&w), next), (vec!["q"], 2, true), "{}", case.name);
    }
}
