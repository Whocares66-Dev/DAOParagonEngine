//! The scripting page's requirements of the list scripts: the add-ins' `PRCSCR_*` rows an area list collects
//! (`CollectPrcScripts` 0x006FBA00) and runs once when it is made (`RunPrcScripts` 0x006FA480, from `CSAreaList`
//! 0x006FBE50 and its step 0x006FA700).

use super::*;
use crate::scripting::list_scripts::{list_scripts_of, run_due};

/// The memory band's script, run only in the single player module (0x00B14F70).
const MEMORY_BAND: &str = "mem000_additem";
/// The single player module's name (0x00B14F54).
const SINGLE_PLAYER: &str = "Single Player";
/// The type RunScript is given for a list script's log (0x006FA50F), as a drain's run names it.
const LIST_SCRIPT: i32 = 0x50;
/// The module's shared character stage (0x00C35E00), an area of no list.
const SHARED_STAGE: &str = "char_stage";
/// The area's load events in their order: PRELOADEXIT, then the area's load, then POSTLOADEXIT (40, 38, 39).
const LOAD_EVENTS: [i32; 3] = [40, 38, 39];

/// A PRCSCR row: (id, AreaListName, Script).
type Prc = (i32, &'static str, &'static str);

/// The scripts `list` collects from `rows` in `module`.
fn collect(rows: &[Prc], list: &str, module: &str) -> Vec<String> {
    let rows: Vec<(i32, String, String)> = rows.iter().map(|&(i, a, s)| (i, a.to_owned(), s.to_owned())).collect();
    list_scripts_of(&rows, list, module)
}

/// When a list is made, the list scripts shall immediately collect, in the table's row order, the script of each row
/// whose AreaListName is "any" or the list's name, in any ASCII case, an empty script dropped. [CollectPrcScripts
/// 0x006FBA00: the rows by index 0x006FBBB2..0x006FBCB6, "any" at 0x006FBBD4 (0x004C0AA0), the list's name at
/// 0x006FBBE9 (0x004C0A50)]
#[test]
fn a_list_collects_the_rows_of_any_and_of_its_name_in_table_order() {
    struct Row {
        case: &'static str,
        rows: &'static [Prc],
        list: &'static str,
        collected: &'static [&'static str],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "any, in any case, to every list", rows: &[(1, "any", "a"), (2, "AnY", "b")], list: "l1", collected: &["a", "b"] },
        Row { case: "any, to another list", rows: &[(1, "any", "a"), (2, "AnY", "b")], list: "any_other", collected: &["a", "b"] },
        Row { case: "the list's own name, in any case", rows: &[(1, "CAM100AR", "mine"), (2, "cam100", "short"), (3, "cam100ar_x", "long")], list: "cam100ar", collected: &["mine"] },
        Row { case: "a list no row names", rows: &[(1, "CAM100AR", "mine"), (2, "cam100", "short")], list: "pre01al", collected: &[] },
        Row { case: "any and named rows in the table's order", rows: &[(1, "l", "first"), (2, "any", "second"), (3, "other", "x"), (4, "l", "third"), (5, "any", "fourth")], list: "l", collected: &["first", "second", "third", "fourth"] },
        Row { case: "no rows", rows: &[], list: "l", collected: &[] },
        Row { case: "an empty script dropped", rows: &[(50, "any", "mem000_additem"), (52, "ANY", "prm000_add_wolfcharm"), (71, "cam100ar_camp_plains", "prm000_add_bodahn2"), (10101, "Orz06al_Orzammar_Mines", "orz510_shale_open_cadash"), (10105, "any", "")], list: "orz06al_orzammar_mines", collected: &["mem000_additem", "prm000_add_wolfcharm", "orz510_shale_open_cadash"] },
    ];
    for Row {
        case,
        rows,
        list,
        collected,
    } in rows
    {
        assert_eq!(collect(rows, list, SINGLE_PLAYER), collected, "{case}");
    }
}

/// When a list collects its scripts, the list scripts shall take the memory band's script, in any ASCII case, only
/// while the module's name is "Single Player" in any ASCII case, and every other script in any module.
/// [CollectPrcScripts 0x006FBA00: 0x006FBC27..0x006FBC72, 0x006FBC3A]
#[test]
fn the_memory_band_is_collected_only_in_single_player() {
    struct Row {
        case: &'static str,
        module: &'static str,
        collected: &'static [&'static str],
    }
    const ROWS: &[Prc] = &[
        (1, "any", MEMORY_BAND),
        (2, "any", "MEM000_AddItem"),
        (3, "any", "prm000_add_x"),
        (4, "l", "mem000_additem_2"),
    ];
    #[rustfmt::skip]
    let rows = [
        Row { case: "Single Player", module: SINGLE_PLAYER, collected: &[MEMORY_BAND, "MEM000_AddItem", "prm000_add_x", "mem000_additem_2"] },
        Row { case: "in capitals", module: "SINGLE PLAYER", collected: &[MEMORY_BAND, "MEM000_AddItem", "prm000_add_x", "mem000_additem_2"] },
        Row { case: "Awakening", module: "Awakening", collected: &["prm000_add_x", "mem000_additem_2"] },
        Row { case: "a longer name", module: "Single Player 2", collected: &["prm000_add_x", "mem000_additem_2"] },
        Row { case: "no name", module: "", collected: &["prm000_add_x", "mem000_additem_2"] },
    ];
    for Row {
        case,
        module,
        collected,
    } in rows
    {
        assert_eq!(collect(ROWS, "l", module), collected, "{case}");
    }
}

/// When a row's AreaListName is compared with a list's name, the list scripts shall take them as equal exactly when
/// they are of one length and each unit matches with A to Z folded to a to z alone. [`WideEqualNoCase` 0x004C0350:
/// the lengths, the fold, one unit differing at 0x004C0397, all matching at 0x004C03A6; 0x004C0AA0, 0x004C0A50]
#[test]
fn list_names_are_equal_folding_ascii_letters_alone() {
    struct Row {
        case: &'static str,
        row: &'static str,
        list: &'static str,
        taken: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a prefix of the list", row: "orz06", list: "orz06al", taken: false },
        Row { case: "the list a prefix of it", row: "orz06al", list: "orz06", taken: false },
        Row { case: "any as a prefix", row: "anyway", list: "pre01al", taken: false },
        Row { case: "a prefix of any", row: "an", list: "pre01al", taken: false },
        Row { case: "letters in another case", row: "ORZ06AL_Orzammar_MINES", list: "orz06al_orzammar_mines", taken: true },
        Row { case: "mixed case", row: "orz06al", list: "OrZ06Al", taken: true },
        Row { case: "any in mixed case", row: "aNy", list: "pre01al", taken: true },
        Row { case: "an underscore against a dash", row: "orz_06", list: "orz-06", taken: false },
        Row { case: "a letter past ASCII in another case", row: "\u{c9}lan", list: "\u{e9}lan", taken: false },
        Row { case: "a letter past ASCII the same", row: "\u{e9}LAN_1", list: "\u{e9}lan_1", taken: true },
        Row { case: "@ against `", row: "@", list: "`", taken: false },
        Row { case: "[ against {", row: "[", list: "{", taken: false },
        Row { case: "x@ against x`", row: "x@", list: "x`", taken: false },
        Row { case: "x[ against x{", row: "x[", list: "x{", taken: false },
        Row { case: "all matching", row: "abcde", list: "ABCDE", taken: true },
        Row { case: "the first differing", row: "xbcde", list: "ABCDE", taken: false },
        Row { case: "the middle differing", row: "abxde", list: "ABCDE", taken: false },
        Row { case: "the last differing", row: "abcdx", list: "ABCDE", taken: false },
        Row { case: "an empty list name", row: "cam100ar", list: "", taken: false },
        Row { case: "an empty row name", row: "", list: "cam100ar", taken: false },
        Row { case: "two empty names", row: "", list: "", taken: true },
    ];
    for Row { case, row, list, taken } in rows {
        assert_eq!(collect(&[(1, row, "s")], list, SINGLE_PLAYER) == ["s"], taken, "{case}");
    }
}

/// The add-ins' table as the install gives it.
struct PrcTable(Vec<(i32, String, String)>);

impl crate::world::game::Data for PrcTable {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        self.0.clone()
    }
}

fn prc(rows: &[Prc]) -> PrcTable {
    PrcTable(rows.iter().map(|&(i, a, s)| (i, a.to_owned(), s.to_owned())).collect())
}

/// Scripts by name, each a bare return.
fn bare(names: &[&str]) -> Book {
    names.iter().fold(Book::default(), |b, n| b.with(n, vec![Op::Retn]))
}

/// Enters `area` and delivers its load events: what ran, in order.
fn load_area(w: &mut World, area: u32, book: &mut Book, table: &PrcTable) -> Vec<(String, u32, i32)> {
    w.enter(area);
    for kind in LOAD_EVENTS {
        queue(w, area, 0, EventData::new(kind));
    }
    let done = drain_with(w, book, table);
    assert!(done.ran.iter().all(|r| r.3.is_ok()));
    ran(&done)
        .into_iter()
        .map(|(name, by, kind)| (name.to_owned(), by, kind))
        .collect()
}

/// The list scripts a load ran.
fn listed(ran: &[(String, u32, i32)]) -> Vec<&str> {
    ran.iter()
        .filter(|r| r.2 == LIST_SCRIPT)
        .map(|r| r.0.as_str())
        .collect()
}

/// When an area of a list not current is loaded, the list scripts shall run its scripts in this order: PRELOADEXIT, the
/// area's load, the list's scripts, POSTLOADEXIT; for another area of it, never. [RunPrcScripts 0x006FA480 from
/// `UpdateStep` 0x006FA700, its flag +0xDC; `CCModule::CreateAreaList` 0x005FE170; the stage built as a
/// `SharedCharacterStage` 0x007072E0 at 0x00707346, not a `CSAreaList` 0x006FBE50]
#[test]
fn a_new_list_runs_its_scripts_once_after_preloadexit_before_postloadexit() {
    let mut w = world();
    w.module_lists_mut().module_name = "single player".into();
    let [a, b, c] = [("a", "list_one"), ("b", "list_one"), ("c", "list_two")].map(|(tag, list)| {
        let o = w.add(ObjectType::Area, tag, tag, 0, Vec3::ZERO);
        w.get_mut(o).unwrap().list = list.into();
        w.script_state_mut(o).unwrap().script = "area_script".into();
        o
    });
    let stage = w.add(ObjectType::Area, SHARED_STAGE, SHARED_STAGE, 0, Vec3::ZERO);
    w.get_mut(stage).unwrap().list = SHARED_STAGE.into();
    w.script_state_mut(stage).unwrap().script = "area_script".into();
    let hero = w.hero();
    crate::game::party::membership::join_new_game(&mut w);
    let mut book = bare(&["area_script", MEMORY_BAND, "only_two"]);
    let table = prc(&[(50, "any", MEMORY_BAND), (60, "list_two", "only_two")]);
    let area_ran = |k| ("area_script".to_owned(), a, k);
    assert_eq!(
        load_area(&mut w, a, &mut book, &table),
        [
            area_ran(40),
            area_ran(38),
            (MEMORY_BAND.to_owned(), hero, LIST_SCRIPT),
            area_ran(39)
        ]
    );
    let stage_ran = load_area(&mut w, stage, &mut book, &table);
    assert_eq!(
        stage_ran.iter().map(|r| r.2).collect::<Vec<_>>(),
        LOAD_EVENTS,
        "the stage: its load events, no list"
    );
    assert!(
        listed(&load_area(&mut w, a, &mut book, &table)).is_empty(),
        "back from the stage: nothing again"
    );
    assert!(
        listed(&load_area(&mut w, b, &mut book, &table)).is_empty(),
        "a door within the list"
    );
    assert_eq!(
        listed(&load_area(&mut w, c, &mut book, &table)),
        [MEMORY_BAND, "only_two"],
        "another list"
    );
    // The stage entered before any list: the first list entered after still runs its scripts.
    let mut w = world();
    w.module_lists_mut().module_name = SINGLE_PLAYER.into();
    let stage = w.add(ObjectType::Area, SHARED_STAGE, SHARED_STAGE, 0, Vec3::ZERO);
    w.get_mut(stage).unwrap().list = SHARED_STAGE.into();
    let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    w.get_mut(a).unwrap().list = "list_one".into();
    crate::game::party::membership::join_new_game(&mut w);
    let mut book = bare(&["rec"]);
    let table = prc(&[(1, "any", "rec")]);
    assert!(listed(&load_area(&mut w, stage, &mut book, &table)).is_empty());
    assert_eq!(listed(&load_area(&mut w, a, &mut book, &table)), ["rec"]);
}

/// `list` made the current list and brought to its run (the area step at 0x006FA700), then `run_due` once: who ran
/// what.
fn run_list(w: &mut World, book: &mut Book, table: &PrcTable, list: &str) -> Dispatched {
    w.module_lists_mut().list_scripts.entered(Some(list.to_owned()));
    w.module_lists_mut().list_scripts.preload_ran();
    run_again(w, book, table)
}

/// `run_due` once more, the list as it stands.
fn run_again(w: &mut World, book: &mut Book, table: &PrcTable) -> Dispatched {
    let mut done = Dispatched::default();
    run_due(w, book, Some(table), &mut done);
    done
}

/// When a list's scripts run, the list scripts shall run each once, in the table's order, on the controlled creature
/// read once before the first, a missing one passed over. [RunPrcScripts 0x006FA480: 0x006FA4B7, 0x006FA4C1, the walk
/// 0x006FA4D3..0x006FA528, the plain run at 0x006FA50F, 0x006FA520..0x006FA528, an empty list 0x006FA4CE;
/// `GetControlledCreatureId` 0x005D5CAE; UpdateStep 0x006FA700 +0xDC]
#[test]
fn a_lists_scripts_run_once_in_order_on_the_controlled_creature() {
    #[derive(Clone, Copy, Debug)]
    enum Controlled {
        Hero,
        Nobody,
    }
    struct Row {
        case: &'static str,
        rows: &'static [Prc],
        controlled: Controlled,
        ran: &'static [&'static str],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "every script of the list once, in order", rows: &[(1, "any", "s1"), (2, "other", "x"), (3, "l", "s2"), (4, "any", "s3")], controlled: Controlled::Hero, ran: &["s1", "s2", "s3"] },
        Row { case: "with no controlled creature, on OBJECT_INVALID", rows: &[(1, "any", "s1")], controlled: Controlled::Nobody, ran: &["s1"] },
        Row { case: "a missing script does not stop those after it", rows: &[(1, "any", "missing"), (2, "any", "s2")], controlled: Controlled::Hero, ran: &["s2"] },
        Row { case: "a list of no scripts", rows: &[(1, "other", "x")], controlled: Controlled::Hero, ran: &[] },
    ];
    for Row {
        case,
        rows,
        controlled,
        ran: names,
    } in rows
    {
        let mut w = world();
        crate::game::party::membership::join_new_game(&mut w);
        let caller = match controlled {
            Controlled::Hero => w.hero(),
            Controlled::Nobody => {
                w.party_state_mut().selection.put(&[]);
                OBJECT_INVALID
            }
        };
        let mut book = bare(&["s1", "s2", "s3", "x"]);
        let table = prc(rows);
        let done = run_list(&mut w, &mut book, &table, "l");
        let want: Vec<(&str, u32, i32)> = names.iter().map(|n| (*n, caller, LIST_SCRIPT)).collect();
        assert_eq!(ran(&done), want, "{case}");
        assert!(
            ran(&run_again(&mut w, &mut book, &table)).is_empty(),
            "{case}: not again on the next step"
        );
    }
    // A script that hands control to another creature does not change the caller of those after it.
    let mut w = world();
    crate::game::party::membership::join_new_game(&mut w);
    let hero = w.hero();
    let module = w.module();
    let f = w.add(ObjectType::Creature, "f", "f", module, Vec3::ZERO);
    let switch = [
        calling(crate::scripting::commands::names::SET_PRIMARY_CONTROLLED, 1, &[O(f)]),
        vec![Op::Retn],
    ]
    .concat();
    let mut book = bare(&["after"]).with("switch", switch);
    let done = run_list(
        &mut w,
        &mut book,
        &prc(&[(1, "any", "switch"), (2, "any", "after")]),
        "l",
    );
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), f);
    assert_eq!(
        ran(&done),
        [("switch", hero, LIST_SCRIPT), ("after", hero, LIST_SCRIPT)]
    );
}

/// When a new list is made, the list scripts shall start it with its scripts not run, its step cursor at its first
/// entry and only its own scripts collected; another area of the current list makes none. [CSAreaList 0x006FBE50:
/// +0xC4 at 0x006FBEA7, +0xCC at 0x006FBEB3, +0xDC at 0x006FBEB8; `CCModule::CreateAreaList` 0x005FE170]
#[test]
fn a_new_list_starts_unrun_at_its_first_entry_with_its_own_scripts() {
    let mut w = world();
    let [a, b, c] = ["list_one", "list_one", "list_two"].map(|list| {
        let o = w.add(ObjectType::Area, list, list, 0, Vec3::ZERO);
        w.get_mut(o).unwrap().list = list.into();
        o
    });
    crate::game::party::membership::join_new_game(&mut w);
    let mut book = bare(&["one", "two", "s"]);
    let table = prc(&[(1, "list_one", "one"), (2, "list_two", "two"), (3, "any", "s")]);
    let mut enter_and_step = |w: &mut World, area: u32| {
        w.enter(area);
        w.module_lists_mut().list_scripts.preload_ran();
        ran(&run_again(w, &mut book, &table))
            .into_iter()
            .map(|r| r.0.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(enter_and_step(&mut w, a), ["one", "s"]);
    w.module_lists_mut().area_cursor = 1;
    assert!(
        enter_and_step(&mut w, b).is_empty(),
        "another area of the same list: none"
    );
    assert_eq!(w.module_lists().area_cursor, 1, "its cursor where it was");
    w.module_lists_mut().area_cursor = 3;
    assert_eq!(
        enter_and_step(&mut w, c),
        ["two", "s"],
        "a new list: its own, not the previous one's"
    );
    assert_eq!(
        w.module_lists().area_cursor,
        0,
        "a new list's cursor at its first entry"
    );
}
