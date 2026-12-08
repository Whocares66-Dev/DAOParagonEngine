use super::*;
use crate::world::plots::journal::JournalEntry;

fn entry(resref: &str, parent: &str, group: &str) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        parent: parent.into(),
        group: group.into(),
        ..Default::default()
    }
}

fn journal(active: Vec<JournalEntry>, completed: Vec<JournalEntry>) -> Journal {
    Journal {
        in_progress: active,
        completed,
        ..Default::default()
    }
}

/// `Journal::GetPlotGroup` (0x006EBC70), each row a rule of it: (rule, active plots, completed plots, quest,
/// group).
#[test]
fn get_plot_group_0x006ebc70() {
    let cases = [
        // An active plot with a group gives that group (0x006EBD10, 0x006EBD37).
        (
            "an active quest's group is its own",
            vec![entry("other", "", "x"), entry("own", "", "cir_plot_group")],
            vec![],
            "own",
            "cir_plot_group",
        ),
        // A quest not active is looked up in the completed plots (0x006EBCBD).
        (
            "a completed quest's group is found",
            vec![entry("other", "", "x")],
            vec![entry("done", "", "arl_plot_group")],
            "done",
            "arl_plot_group",
        ),
        // A resref in both lists is the active one's (0x006EBC99: completed only when not active).
        (
            "the active entry wins over a completed one",
            vec![entry("q", "", "active_group")],
            vec![entry("q", "", "completed_group")],
            "q",
            "active_group",
        ),
        // No group but a parent gives the parent's, the parent looked up active then completed, up any number of
        // levels (0x006EBD32 back to 0x006EBC87).
        (
            "a quest without a group takes its parent's",
            vec![entry("child", "middle", ""), entry("top", "", "active_top")],
            vec![entry("middle", "top", ""), entry("top", "", "completed_top")],
            "child",
            "active_top",
        ),
        (
            "a completed quest's parent is still looked up in the active plots first",
            vec![entry("top", "", "active_top")],
            vec![
                entry("middle", "top", ""),
                entry("top", "", "completed_top"),
                entry("leaf", "middle", ""),
            ],
            "leaf",
            "active_top",
        ),
        (
            "the nearest group up the chain is the one given, not the root's",
            vec![entry("child", "middle", ""), entry("middle", "top", "middle_group")],
            vec![entry("top", "", "top_group")],
            "child",
            "middle_group",
        ),
        // Neither group nor parent is the empty group (0x006EBD27); a parent found nowhere is empty (0x006EBD4A).
        (
            "neither group nor parent",
            vec![entry("bare", "", "")],
            vec![],
            "bare",
            "",
        ),
        (
            "a missing parent",
            vec![entry("orphan", "gone", "")],
            vec![],
            "orphan",
            "",
        ),
        // Paragon's guard (the exe has none): a parent chain that loops ends.
        (
            "a parent chain that loops ends",
            vec![entry("a", "b", ""), entry("b", "a", "")],
            vec![],
            "a",
            "",
        ),
    ];
    for (rule, active, completed, quest, group) in cases {
        assert_eq!(plot_group(&journal(active, completed), quest), group, "{rule}");
    }
    // The resref is matched exactly, case and all (0x004C0DE0); not found anywhere is empty.
    let j = journal(vec![entry("child", "", "g")], vec![entry("done", "", "h")]);
    for quest in ["CHILD", "Done", "nowhere", ""] {
        assert_eq!(plot_group(&j, quest), "", "{quest:?}");
    }
    // Only PlotList (+0x58) and CompletedPlots (+0x74) are searched, not the third list (+0x44).
    let mut j = journal(vec![entry("child", "part", "")], vec![]);
    j.orphans = vec![entry("part", "", "bare_group"), entry("loose", "", "loose_group")];
    assert_eq!(plot_group(&j, "loose"), "");
    assert_eq!(plot_group(&j, "child"), "");
}

fn codex(group: i32, resrefs: &[&str]) -> CodexGroupView {
    CodexGroupView {
        group,
        name: String::new(),
        entries: resrefs
            .iter()
            .map(|r| crate::gui::views::CodexView {
                resref: (*r).into(),
                ..Default::default()
            })
            .collect(),
    }
}

/// `Journal::GetCodexGroup` (0x006EE300), each row a rule of it: (rule, groups, entry, group).
#[test]
fn get_codex_group_0x006ee300() {
    let cases = [
        // The holding group's id (+0xB8, 0x006EE3A1), not its place in the list.
        (
            "the second group's id",
            vec![codex(40, &["a"]), codex(12, &["b"])],
            "b",
            12,
        ),
        (
            "the first group's id",
            vec![codex(40, &["a"]), codex(12, &["b"])],
            "a",
            40,
        ),
        // The first group in list order holding the entry (0x006EE370 returns at the first hit).
        (
            "the first holding it",
            vec![codex(3, &["a"]), codex(9, &["b"]), codex(5, &["b"])],
            "b",
            9,
        ),
        // FindEntry (0x006EC7D0) compares exactly (0x004C0DE0); an entry in no group is 0.
        ("another case", vec![codex(3, &["cod_bk_one"])], "COD_BK_ONE", 0),
        ("a prefix", vec![codex(3, &["cod_bk_one"])], "cod_bk", 0),
        ("in no group", vec![codex(3, &["cod_bk_one"])], "nowhere", 0),
        ("the empty resref", vec![codex(3, &["cod_bk_one"])], "", 0),
        // No groups is 0 (0x006EE31D to 0x006EE3CC).
        ("no groups", vec![], "a", 0),
        // Every entry of a group is searched (FindEntry's whole list), an empty group passed over.
        (
            "a group's second entry",
            vec![codex(1, &[]), codex(2, &["x", "y"]), codex(3, &["p", "q", "r"])],
            "y",
            2,
        ),
        (
            "a group's third entry",
            vec![codex(1, &[]), codex(2, &["x", "y"]), codex(3, &["p", "q", "r"])],
            "r",
            3,
        ),
    ];
    for (rule, groups, entry, group) in cases {
        assert_eq!(codex_group(&groups, entry), group, "{rule}");
    }
}

/// `OnShow` (0x00708280) writes the codex group through `ForScript_IntToString` (0x004C2B10): the scene's
/// `NotificationCodexGroup` after showing with the notified entry in a group of each row's number, over the text
/// before.
#[test]
fn int_to_string_0x004c2b10() {
    let cases = [
        // A non-negative int is its plain decimal digits, no sign, padding or separators.
        (0, "", "0"),
        (42, "", "42"),
        (1000000, "", "1000000"),
        // A negative int is '-' then its magnitude.
        (-7, "", "-7"),
        // The 31-character buffer (0x004C2B30) holds every int whole, the extremes included.
        (i32::MIN, "", "-2147483648"),
        (i32::MAX, "", "2147483647"),
        // It assigns (0x004C1F20): the string's old text is replaced, not appended to.
        (5, "old text 99", "5"),
    ];
    for (number, before, text) in cases {
        let mut s = Scene::default();
        s.go_to_codex("c".into());
        s.notification_codex_group = before.into();
        s.on_show(&Journal::default(), &[codex(number, &["c"])]);
        assert_eq!(s.notification_codex_group, text, "{number}");
    }
}

/// A scene with every one of its thirteen attributes set to something not empty.
fn filled() -> Scene {
    Scene {
        notification_quest: "q".into(),
        notification_quest_group: "qg".into(),
        notification_quest_is_completed: true,
        notification_codex: "c".into(),
        notification_codex_group: "4".into(),
        last_selected_quest: "lq".into(),
        last_selected_quest_group: "lqg".into(),
        last_selected_completed_quest: "lc".into(),
        last_selected_completed_quest_group: "lcg".into(),
        last_selected_codex: "lx".into(),
        last_selected_codex_group: 6,
        notification_open_prc_tab: true,
        notification_content_id: "id".into(),
    }
}

/// `Close` (0x00707CB0) sets `NotificationCodex` (+0x120), `NotificationQuest` (+0xC0) and `NotificationContentID`
/// (+0x258) to the empty text, and writes only those three: the groups, the completed flag, the PRC tab and every
/// `LastSelected*` stay.
#[test]
fn close_0x00707cb0_empties_the_three_notices_and_keeps_every_other_attribute() {
    let mut s = filled();
    s.close();
    let expected = Scene {
        notification_quest: String::new(),
        notification_codex: String::new(),
        notification_content_id: String::new(),
        ..filled()
    };
    assert_eq!(s, expected);
}

/// A close then a show (0x00707CB0, 0x00708280): the notices' groups are worked out again from the emptied notices.
#[test]
fn a_show_after_close_finds_no_notice_group() {
    let journal = journal(vec![entry("q", "", "g")], vec![]);
    let mut s = Scene::default();
    s.go_to_quest("q".into(), false);
    s.close();
    s.on_show(&journal, &[]);
    assert_eq!(s.notification_quest_group, "");
    assert_eq!(s.notification_codex_group, "0");
}

/// `GoToQuest` (0x00707DB0) sets `NotificationQuest` (+0xC0) to the quest given and `NotificationQuestIsCompleted`
/// (+0x110) to the flag given, either way; empties `NotificationCodex` (+0x120) and `NotificationContentID`
/// (+0x258); sets `NotificationOpenPRCTab` (+0x248) to 0. It writes only its five attributes: the groups and every
/// `LastSelected*` stay.
#[test]
fn go_to_quest_0x00707db0_writes_its_five_attributes() {
    let mut s = filled();
    s.go_to_quest("new".into(), false);
    let expected = Scene {
        notification_quest: "new".into(),
        notification_quest_is_completed: false,
        notification_codex: String::new(),
        notification_open_prc_tab: false,
        notification_content_id: String::new(),
        ..filled()
    };
    assert_eq!(s, expected);
    s.go_to_quest("q".into(), true);
    assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("1"));
    assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("0"));
}

/// `GoToCodex` (0x00707E30) empties `NotificationQuest` (+0xC0); sets `NotificationQuestIsCompleted` (+0x110) to 0,
/// `NotificationCodex` (+0x120) to the entry given and `NotificationOpenPRCTab` (+0x248) to 0; empties
/// `NotificationContentID` (+0x258), its last set a tail jump (0x00707E9D). It writes only its five attributes: the
/// groups and every `LastSelected*` stay.
#[test]
fn go_to_codex_0x00707e30_writes_its_five_attributes() {
    let mut s = filled();
    s.go_to_codex("c2".into());
    let expected = Scene {
        notification_quest: String::new(),
        notification_quest_is_completed: false,
        notification_codex: "c2".into(),
        notification_open_prc_tab: false,
        notification_content_id: String::new(),
        ..filled()
    };
    assert_eq!(s, expected);
}

/// `GoToJournalPRCTab` (0x00707EA0) empties `NotificationQuest` (+0xC0) and `NotificationCodex` (+0x120); sets
/// `NotificationQuestIsCompleted` (+0x110) to 0 and `NotificationOpenPRCTab` (+0x248) to 1, from a scene where it
/// was 0; sets `NotificationContentID` (+0x258) to the id given, the caller's own argument passed on by the tail
/// jump (0x00707F05), an empty id set as empty. It writes only its five attributes: the groups and every
/// `LastSelected*` stay.
#[test]
fn go_to_journal_prc_tab_0x00707ea0_writes_its_five_attributes() {
    let mut s = filled();
    s.go_to_journal_prc_tab("dlc".into());
    let expected = Scene {
        notification_quest: String::new(),
        notification_quest_is_completed: false,
        notification_codex: String::new(),
        notification_open_prc_tab: true,
        notification_content_id: "dlc".into(),
        ..filled()
    };
    assert_eq!(s, expected);
    s.go_to_journal_prc_tab(String::new());
    assert_eq!(s.get(&["NotificationContentID"]).as_deref(), Some(""));
    let mut s = Scene::default();
    s.go_to_journal_prc_tab("dlc".into());
    assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("1"));
}

/// A journal and codex for `OnShow` (0x00708280): quests q, lq and lc in groups g1, g2 and g3 (lc completed), codex
/// entries c in group 4 and lx in group 6.
fn show_data() -> (Journal, Vec<CodexGroupView>) {
    let journal = journal(
        vec![entry("q", "", "g1"), entry("lq", "", "g2")],
        vec![entry("lc", "", "g3")],
    );
    (journal, vec![codex(4, &["c"]), codex(6, &["lx"])])
}

/// `OnShow` (0x00708280) sets `NotificationQuestGroup` (+0xE8) to the notified quest's plot group, the old text
/// replaced; writes the notified codex entry's group into `NotificationCodexGroup` (+0x148) as decimal text
/// (0x004C2B10), 0 for an entry in no group; sets `LastSelectedQuestGroup` (+0x198) from `LastSelectedQuest`
/// (+0x170) and `LastSelectedCompletedQuestGroup` (+0x1E8) from `LastSelectedCompletedQuest` (+0x1C0); stores
/// `LastSelectedCodexGroup` (+0x238) as the int itself (0x00708351), 0 for no group. It only reads what the groups
/// are of: the notices, the completed flag, the selection, the PRC tab and the content id stay.
#[test]
fn on_show_0x00708280_writes_only_the_five_groups() {
    let (journal, codex) = show_data();
    let mut s = Scene {
        notification_quest: "q".into(),
        notification_codex: "c".into(),
        last_selected_quest: "lq".into(),
        last_selected_completed_quest: "lc".into(),
        last_selected_codex: "lx".into(),
        notification_quest_group: "old".into(),
        notification_codex_group: "old".into(),
        last_selected_quest_group: "old".into(),
        last_selected_completed_quest_group: "old".into(),
        last_selected_codex_group: 99,
        notification_quest_is_completed: true,
        notification_open_prc_tab: true,
        notification_content_id: "id".into(),
    };
    let before = s.clone();
    s.on_show(&journal, &codex);
    let expected = Scene {
        notification_quest_group: "g1".into(),
        notification_codex_group: "4".into(),
        last_selected_quest_group: "g2".into(),
        last_selected_completed_quest_group: "g3".into(),
        last_selected_codex_group: 6,
        ..before
    };
    assert_eq!(s, expected);
    // A quest or entry the journal has not: GetPlotGroup's empty text and group 0, not the old groups.
    s.notification_quest = "nowhere".into();
    s.notification_codex = "nowhere".into();
    s.last_selected_codex = "nowhere".into();
    s.on_show(&journal, &codex);
    assert_eq!(s.notification_quest_group, "");
    assert_eq!(s.notification_codex_group, "0");
    assert_eq!(s.last_selected_codex_group, 0);
}

/// `OnShow` (0x00708280) fills every group in the one call, before the base show (0x00A55820) lets the movie read
/// them: a notice given just before the show has its group at once.
#[test]
fn on_show_has_the_groups_ready_when_it_returns() {
    let (journal, codex) = show_data();
    let mut s = Scene::default();
    s.go_to_codex("lx".into());
    s.on_show(&journal, &codex);
    assert_eq!(s.notification_codex_group, "6");
    s.go_to_quest("lc".into(), true);
    s.on_show(&journal, &codex);
    assert_eq!(s.notification_quest_group, "g3");
}

/// The constructor's ten string members, in the order it names them (0x00708732 to 0x00708BEE).
const TEXT_MEMBERS: [&str; 10] = [
    "NotificationQuest",
    "NotificationQuestGroup",
    "NotificationCodex",
    "NotificationCodexGroup",
    "LastSelectedQuest",
    "LastSelectedQuestGroup",
    "LastSelectedCompletedQuest",
    "LastSelectedCompletedQuestGroup",
    "LastSelectedCodex",
    "NotificationContentID",
];

/// The constructor (0x007083F0) makes the ten strings empty, the two bools false (BL, 0x00708508, 0x0070867A) and
/// `LastSelectedCodexGroup` the int 0 (EBX, 0x00708666).
#[test]
fn gui_journal_0x007083f0_starts_empty_false_and_zero() {
    let s = Scene::default();
    for name in TEXT_MEMBERS {
        assert_eq!(s.get(&[name]).as_deref(), Some(""), "{name}");
    }
    assert!(!s.notification_quest_is_completed);
    assert!(!s.notification_open_prc_tab);
    assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("0"));
    assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("0"));
    assert_eq!(s.last_selected_codex_group, 0);
    assert_eq!(s.get(&["LastSelectedCodexGroup"]).as_deref(), Some("0"));
}

/// The constructor (0x007083F0) names its thirteen members (slots +0xC and +0x14 on +0x1C): each is set and read
/// back by its name; a name it did not give finds nothing and sets nothing.
#[test]
fn gui_journal_0x007083f0_names_its_thirteen_members() {
    let mut s = Scene::default();
    for name in TEXT_MEMBERS {
        assert!(s.set(name, &format!("v{name}")), "{name}");
    }
    assert!(s.set("NotificationQuestIsCompleted", "1"));
    assert!(s.set("NotificationOpenPRCTab", "1"));
    assert!(s.set("LastSelectedCodexGroup", "7"));
    for name in TEXT_MEMBERS {
        assert_eq!(s.get(&[name]), Some(format!("v{name}")), "{name}");
    }
    assert!(s.notification_quest_is_completed && s.notification_open_prc_tab);
    assert_eq!(s.notification_quest, "vNotificationQuest");
    assert_eq!(s.notification_content_id, "vNotificationContentID");
    assert_eq!(s.last_selected_codex_group, 7);
    assert_eq!(s.get(&["LastSelectedCodexGroup"]).as_deref(), Some("7"));
    let before = s.clone();
    assert!(!s.set("NotAMember", "x"));
    assert_eq!(s, before);
    assert_eq!(s.get(&["NotAMember"]), None);
}
