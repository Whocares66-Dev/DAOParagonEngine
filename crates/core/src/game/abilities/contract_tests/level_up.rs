//! Lodged here until the interface's rollout: the level-up's ability records (`GuiAbilityRecords::Find`,
//! `FindPrereqRoot`), the ability chains' trees and depths (`AbilityChains::Build`, `AddNodeRecursive`), and whether an
//! ability may be learnt (`CCCreatureStats::IsAbilityAvailable`, its script command, `HasAbilityPreRequisites`). Their
//! subject is `the level-up's ability records`. The rules are asked through the pure functions the interface calls
//! (`crate::game::combat::ability_open` and its siblings) with each case's own tables, or through the script command.

use super::*;
use crate::game::combat::{ability_open, gui_ability_record_exists, gui_ability_record_use_type, prereq_root};
use crate::scripting::commands::names::{IS_ABILITY_AVAILABLE, SET_CREATURE_PROPERTY};
use crate::test_support::ANY_COLUMN;
use crate::world::game::Data;

/// The GUIType whose guitypes row has CombatTraining, one whose row has it 0, one hidden (12, not counted in a depth,
/// `AddNodeRecursive` 0x0062DC64), and one with no guitypes row (so no GUI record).
const TRAINED: i32 = 20;
const UNTRAINED: i32 = 5;
const HIDDEN: i32 = 12;
const NO_RECORD_GUI: i32 = 7;
/// The combat-training rank skills: 100100 to 100103 give ranks 1 to 4 (0x0071C024..0x0071C057).
const RANK_1: i32 = 100_100;
const RANK_2: i32 = 100_101;
const RANK_3: i32 = 100_102;
const RANK_4: i32 = 100_103;
/// The level (property 15) and the first attribute (STR, property 1).
const LEVEL: i32 = 15;
const STR: i32 = 1;

/// An abi_base row of the ability trees: (id, AbilityType, UseType, GUIType, PrereqAbility).
type ChainRow = (i32, i32, i32, i32, i32);

/// Rows whose depths the tests read: a line 10 > 11 > 12; a hidden 20 under 10 with 21 under it; a hidden root 22 with
/// 23 under it; rows outside every tree (UseType 0: 30, 31 under it; no record: 32, 33 under it; AbilityType 4: 34, 35
/// under it); a parent of another type (41 under the spell 40) and one with no row (42 under 99); loops (50 and 51
/// under each other, 52 under itself, 53 under the loop); the root 399 of a run of hidden rows.
const CHAIN_ROWS: &[ChainRow] = &[
    (10, 1, 1, TRAINED, 0),
    (11, 1, 1, TRAINED, 10),
    (12, 1, 1, TRAINED, 11),
    (20, 1, 1, HIDDEN, 10),
    (21, 1, 1, TRAINED, 20),
    (22, 1, 1, HIDDEN, 0),
    (23, 1, 1, TRAINED, 22),
    (30, 1, 0, TRAINED, 0),
    (31, 1, 1, TRAINED, 30),
    (32, 1, 1, NO_RECORD_GUI, 0),
    (33, 1, 1, TRAINED, 32),
    (34, 4, 1, TRAINED, 0),
    (35, 1, 1, TRAINED, 34),
    (40, 2, 1, TRAINED, 0),
    (41, 1, 1, TRAINED, 40),
    (42, 1, 1, TRAINED, 99),
    (50, 1, 1, TRAINED, 51),
    (51, 1, 1, TRAINED, 50),
    (52, 1, 1, TRAINED, 52),
    (53, 1, 1, TRAINED, 50),
    (399, 1, 1, TRAINED, 0),
];
/// The run of hidden rows under 399: 400 to 417 hidden, 418 its trained leaf.
const HIDDEN_RUN: i32 = 18;

/// guitypes' rows: CombatTraining 1 for [`TRAINED`], 0 for [`UNTRAINED`] and [`HIDDEN`], no row for any other.
fn gui_types(rows: TableRows) -> TableRows {
    rows.int(guitypes::ID, "CombatTraining", TRAINED, 1)
        .int(guitypes::ID, "CombatTraining", UNTRAINED, 0)
        .int(guitypes::ID, "CombatTraining", HIDDEN, 0)
}

/// abi_base as `AbilityChains::Build` (0x0062E050) reads it, rows in the order given, every other column 0.
fn chain_rows_of(rows: &[ChainRow]) -> TableRows {
    let ids: Vec<i32> = rows.iter().map(|r| r.0).collect();
    rows.iter()
        .fold(
            gui_types(TableRows::default()),
            |t, &(id, kind, use_type, gui, prereq)| {
                t.int(abi_base::ID, "AbilityType", id, kind)
                    .int(abi_base::ID, "UseType", id, use_type)
                    .int(abi_base::ID, "GUIType", id, gui)
                    .int(abi_base::ID, "PrereqAbility", id, prereq)
                    .int(abi_base::ID, ANY_COLUMN, id, 0)
            },
        )
        .ids(abi_base::ID, &ids)
}

/// [`CHAIN_ROWS`] then the hidden run.
fn chain_rows() -> TableRows {
    let mut rows = CHAIN_ROWS.to_vec();
    for r in 400..=400 + HIDDEN_RUN {
        let gui = if r == 400 + HIDDEN_RUN { TRAINED } else { HIDDEN };
        rows.push((r, 1, 1, gui, r - 1));
    }
    chain_rows_of(&rows)
}

/// The lowest combat-training rank (0 to 4) at which `IsAbilityAvailable`'s rank test passes for `ability` of `d`: its
/// tree depth (+0x1F8) when at most 4. The creature has every prerequisite and no rank skill but the one asked.
fn rank_needed(d: &dyn Data, ability: i32) -> Option<i32> {
    (0..=4).find(|&rank| {
        let has = |id: i32| match id {
            RANK_1..=RANK_4 => id - RANK_1 + 1 == rank,
            _ => true,
        };
        ability_open(d, 100.0, has, |_| 0.0, ability)
    })
}

/// A row of [`Scan`]: (id, AbilityType, UseType, GUIType, PrereqAbility), a `None` cell one the read answers false for.
type ScanRow = (i32, i32, Option<i32>, Option<i32>, i32);

/// An abi_base read in the order given; guitypes as [`gui_types`].
struct Scan(&'static [ScanRow]);

impl Data for Scan {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        if table == guitypes::ID {
            return gui_types(TableRows::default()).m2da_int(table, column, row, file);
        }
        if table != abi_base::ID {
            return None;
        }
        let &(_, kind, use_type, gui, prereq) = self.0.iter().find(|r| r.0 == row)?;
        match column {
            "AbilityType" => Some(kind),
            "UseType" => use_type,
            "GUIType" => gui,
            "PrereqAbility" => Some(prereq),
            _ => Some(0),
        }
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == abi_base::ID).then_some(self.0.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == abi_base::ID)
            .then(|| self.0.get(usize::try_from(index).ok()?).map(|r| r.0))
            .flatten()
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

const T: i32 = TRAINED;
/// A root 5 and 6 under it.
const ROOT_AND_CHILD: &[ScanRow] = &[(5, 1, Some(1), Some(T), 0), (6, 1, Some(1), Some(T), 5)];
const USE_TYPE_0: &[ScanRow] = &[(5, 1, Some(0), Some(T), 0), (6, 1, Some(1), Some(T), 5)];
const ID_NOT_ABOVE_0: &[ScanRow] = &[(-3, 1, Some(1), Some(T), 0), (6, 1, Some(1), Some(T), -3)];
const NO_RECORD: &[ScanRow] = &[(5, 1, Some(1), Some(NO_RECORD_GUI), 0), (6, 1, Some(1), Some(T), 5)];
const TYPE_0: &[ScanRow] = &[(5, 0, Some(1), Some(T), 0), (6, 1, Some(1), Some(T), 5)];
const TYPE_4: &[ScanRow] = &[(5, 4, Some(1), Some(T), 0), (6, 1, Some(1), Some(T), 5)];
/// A talent 6 under the skill 5, and 8 under the talent 7.
const TWO_TREES: &[ScanRow] = &[
    (5, 3, Some(1), Some(T), 0),
    (6, 1, Some(1), Some(T), 5),
    (7, 1, Some(1), Some(T), 0),
    (8, 1, Some(1), Some(T), 7),
];
/// Four rows left out, then a root 5 and 6 under it.
const LEFT_OUT_FIRST: &[ScanRow] = &[
    (4, 1, Some(0), Some(T), 0),
    (-3, 1, Some(1), Some(T), 0),
    (9, 1, Some(1), Some(NO_RECORD_GUI), 0),
    (8, 4, Some(1), Some(T), 0),
    (5, 1, Some(1), Some(T), 0),
    (6, 1, Some(1), Some(T), 5),
];
/// A root 5, an unread UseType at 6, then a root 7 and 8 under 5.
const NO_USE_TYPE: &[ScanRow] = &[
    (5, 1, Some(1), Some(T), 0),
    (6, 1, None, Some(T), 0),
    (7, 1, Some(1), Some(T), 0),
    (8, 1, Some(1), Some(T), 5),
];
/// A root 5, an unread GUIType at 6, then a root 7.
const NO_GUI_TYPE: &[ScanRow] = &[
    (5, 1, Some(1), Some(T), 0),
    (6, 1, Some(1), None, 0),
    (7, 1, Some(1), Some(T), 0),
];

/// A case of the scan: the rows read, the ability asked, its depth.
struct ScanCase {
    name: &'static str,
    rows: &'static [ScanRow],
    ability: i32,
    depth: i32,
}

/// When the ability chains are built, the level-up's ability records shall immediately put a row in its type's tree
/// only if it qualifies, a row left out not stopping the scan. [`AbilityChains::Build` 0x0062E050:
/// 0x0062E170..0x0062E1CC, 0x0062E176, 0x0062E17F, 0x0062E190, 0x0062E1A7; walked at 0x0062E1DC]
#[test]
fn a_row_is_in_its_types_tree_only_when_it_qualifies() {
    #[rustfmt::skip]
    let cases = [
        ScanCase { name: "a qualifying root is depth 1", rows: ROOT_AND_CHILD, ability: 5, depth: 1 },
        ScanCase { name: "a row under it is depth 2", rows: ROOT_AND_CHILD, ability: 6, depth: 2 },
        ScanCase { name: "UseType 0: in no tree", rows: USE_TYPE_0, ability: 5, depth: 0 },
        ScanCase { name: "under a UseType 0: never reached", rows: USE_TYPE_0, ability: 6, depth: 0 },
        ScanCase { name: "an ID not above 0: in no tree", rows: ID_NOT_ABOVE_0, ability: -3, depth: 0 },
        ScanCase { name: "under an ID not above 0", rows: ID_NOT_ABOVE_0, ability: 6, depth: 0 },
        ScanCase { name: "under a row with no GUI record", rows: NO_RECORD, ability: 6, depth: 0 },
        ScanCase { name: "under an AbilityType 0", rows: TYPE_0, ability: 6, depth: 0 },
        ScanCase { name: "under an AbilityType 4", rows: TYPE_4, ability: 6, depth: 0 },
        ScanCase { name: "a talent under a skill: another type's tree", rows: TWO_TREES, ability: 6, depth: 0 },
        ScanCase { name: "a talent under a talent", rows: TWO_TREES, ability: 8, depth: 2 },
        ScanCase { name: "rows left out do not stop the scan", rows: LEFT_OUT_FIRST, ability: 6, depth: 2 },
    ];
    for c in cases {
        assert_eq!(rank_needed(&Scan(c.rows), c.ability), Some(c.depth), "{}", c.name);
    }
}

/// If a row's UseType or GUIType read fails, then the level-up's ability records shall immediately end the scan
/// there, that row and every one after it in no tree. [`AbilityChains::Build` 0x0062E050: 0x0062E1B4, 0x0062E120]
#[test]
fn the_scan_ends_at_the_first_row_that_does_not_read() {
    #[rustfmt::skip]
    let cases = [
        ScanCase { name: "a row before the stop is built", rows: NO_USE_TYPE, ability: 5, depth: 1 },
        ScanCase { name: "a root after an unread UseType", rows: NO_USE_TYPE, ability: 7, depth: 0 },
        ScanCase { name: "a row after it under a built one", rows: NO_USE_TYPE, ability: 8, depth: 0 },
        ScanCase { name: "before an unread GUIType", rows: NO_GUI_TYPE, ability: 5, depth: 1 },
        ScanCase { name: "a root after an unread GUIType", rows: NO_GUI_TYPE, ability: 7, depth: 0 },
    ];
    for c in cases {
        assert_eq!(rank_needed(&Scan(c.rows), c.ability), Some(c.depth), "{}", c.name);
    }
}

/// When the ability chains are built, the level-up's ability records shall immediately give a record its parent's depth
/// plus 1, a hidden parent adding nothing, an unreached record 0. [`AbilityChains::AddNodeRecursive` 0x0062DB40:
/// 0x0062DBD1..0x0062DBE0, 0x0062DC3F, 0x0062DC64..0x0062DC69, 0x0062DCAC; `Build` 0x0062E1DC; `Ability::Ability`
/// 0x0075AF9B]
#[test]
fn a_records_depth_is_its_parents_plus_one() {
    struct Case {
        name: &'static str,
        ability: i32,
        depth: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a root record", ability: 10, depth: 1 },
        Case { name: "a shown parent adds one", ability: 11, depth: 2 },
        Case { name: "and again", ability: 12, depth: 3 },
        Case { name: "under a hidden parent under the root", ability: 21, depth: 2 },
        Case { name: "under a hidden root", ability: 23, depth: 1 },
        Case { name: "eighteen hidden rows up, the shown root counts", ability: 400 + HIDDEN_RUN, depth: 2 },
        Case { name: "UseType 0: in no tree", ability: 30, depth: 0 },
        Case { name: "under a UseType 0", ability: 31, depth: 0 },
        Case { name: "under a row with no record", ability: 33, depth: 0 },
        Case { name: "under an AbilityType 4", ability: 35, depth: 0 },
        Case { name: "under another type's row", ability: 41, depth: 0 },
        Case { name: "under a row abi_base lacks", ability: 42, depth: 0 },
        Case { name: "a loop of two", ability: 50, depth: 0 },
        Case { name: "its other half", ability: 51, depth: 0 },
        Case { name: "a row under itself", ability: 52, depth: 0 },
        Case { name: "under the loop", ability: 53, depth: 0 },
    ];
    for c in cases {
        assert_eq!(rank_needed(&chain_rows(), c.ability), Some(c.depth), "{}", c.name);
    }
}

/// abi_base rows for `IsAbilityAvailable`: (id, AbilityType, GUIType, PrereqLevel, PrereqAbility, PrereqAttribute,
/// PrereqAttValue), UseType 1. A trained talent line 1 > 5 > 6 (depths 1, 2, 3); a spell 2 of the trained GUIType;
/// a talent 3 with no GUI record; a talent 4 of level 3, ability 9 and attribute 1 at 12; a talent 9 asking nothing.
const AVAILABLE_ROWS: &[(i32, i32, i32, i32, i32, i32, i32)] = &[
    (1, 1, TRAINED, 0, 0, 0, 0),
    (5, 1, TRAINED, 0, 1, 0, 0),
    (6, 1, TRAINED, 0, 5, 0, 0),
    (2, 2, TRAINED, 0, 0, 0, 0),
    (3, 1, NO_RECORD_GUI, 0, 0, 0, 0),
    (4, 1, UNTRAINED, 3, 9, STR, 12),
    (9, 1, UNTRAINED, 0, 0, 0, 0),
];

fn available_rows() -> TableRows {
    let ids: Vec<i32> = AVAILABLE_ROWS.iter().map(|r| r.0).collect();
    AVAILABLE_ROWS
        .iter()
        .fold(
            gui_types(TableRows::default()),
            |t, &(id, kind, gui, level, prereq, attribute, value)| {
                t.int(abi_base::ID, "AbilityType", id, kind)
                    .int(abi_base::ID, "GUIType", id, gui)
                    .int(abi_base::ID, "PrereqLevel", id, level)
                    .int(abi_base::ID, "PrereqAbility", id, prereq)
                    .int(abi_base::ID, "PrereqAttribute", id, attribute)
                    .int(abi_base::ID, "PrereqAttValue", id, value)
                    .int(abi_base::ID, "UseType", id, 1)
                    .int(abi_base::ID, ANY_COLUMN, id, 0)
            },
        )
        .ids(abi_base::ID, &ids)
}

/// When asked whether a creature may learn an ability, the level-up's ability records shall immediately answer true
/// only when every prerequisite of its row holds. [`CCCreatureStats::IsAbilityAvailable` 0x0071BEF0: 0x0071BF09,
/// 0x0071BF2F, 0x0071BF49, 0x0071BF99..0x0071BFA2, 0x0071BFB9, 0x0071C019, 0x0071C024..0x0071C057]
#[test]
fn an_ability_is_available_when_every_prerequisite_holds() {
    struct Case {
        name: &'static str,
        ability: i32,
        level: f32,
        held: &'static [i32],
        str_base: f32,
        open: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a row with a record asking nothing", ability: 9, level: 0.0, held: &[], str_base: 0.0, open: true },
        Case { name: "no GUI record, every rank held", ability: 3, level: 100.0, held: &[RANK_1, RANK_2, RANK_3, RANK_4], str_base: 100.0, open: false },
        Case { name: "no abi_base row", ability: 99, level: 100.0, held: &[RANK_4], str_base: 100.0, open: false },
        Case { name: "every prerequisite met", ability: 4, level: 3.0, held: &[9], str_base: 12.0, open: true },
        Case { name: "a level above", ability: 4, level: 10.0, held: &[9], str_base: 12.0, open: true },
        Case { name: "a level below", ability: 4, level: 2.0, held: &[9], str_base: 12.0, open: false },
        Case { name: "the prerequisite ability not held", ability: 4, level: 3.0, held: &[], str_base: 12.0, open: false },
        Case { name: "other abilities do not stand in", ability: 4, level: 3.0, held: &[1, 5], str_base: 12.0, open: false },
        Case { name: "the attribute above", ability: 4, level: 3.0, held: &[9], str_base: 13.0, open: true },
        Case { name: "the attribute just under", ability: 4, level: 3.0, held: &[9], str_base: 11.5, open: false },
        Case { name: "held already: the same tests pass", ability: 4, level: 3.0, held: &[9, 4], str_base: 12.0, open: true },
        Case { name: "held already: the same tests fail", ability: 4, level: 2.0, held: &[9, 4], str_base: 12.0, open: false },
        Case { name: "a trained depth 3 at rank 0", ability: 6, level: 0.0, held: &[5], str_base: 0.0, open: false },
        Case { name: "a trained depth 3 at rank 2", ability: 6, level: 0.0, held: &[5, RANK_1, RANK_2], str_base: 0.0, open: false },
        Case { name: "a trained depth 3 at rank 3", ability: 6, level: 0.0, held: &[5, RANK_3], str_base: 0.0, open: true },
        Case { name: "the highest rank held counts", ability: 6, level: 0.0, held: &[5, RANK_1, RANK_4], str_base: 0.0, open: true },
        Case { name: "a trained root at rank 0", ability: 1, level: 0.0, held: &[], str_base: 0.0, open: false },
        Case { name: "a trained root at rank 1", ability: 1, level: 0.0, held: &[RANK_1], str_base: 0.0, open: true },
        Case { name: "a spell of the trained GUIType: no rank asked", ability: 2, level: 0.0, held: &[], str_base: 0.0, open: true },
    ];
    for c in cases {
        let open = ability_open(
            &available_rows(),
            c.level,
            |id| c.held.contains(&id),
            |a| if a == STR { c.str_base } else { 0.0 },
            c.ability,
        );
        assert_eq!(open, c.open, "{}", c.name);
    }
    let other_attribute = ability_open(
        &available_rows(),
        3.0,
        |id| id == 9,
        |a| if a == 2 { 50.0 } else { 0.0 },
        4,
    );
    assert!(!other_attribute, "another attribute's base does not count");
    let has_none = |id: i32| !(RANK_1..=RANK_4).contains(&id);
    assert!(
        !ability_open(&chain_rows(), 100.0, has_none, |_| 0.0, 10),
        "depth 1 with rank 0"
    );
    assert!(
        ability_open(&chain_rows(), 100.0, has_none, |_| 0.0, 30),
        "depth 0 with rank 0"
    );
}

/// abi_base rows (id, UseType, GUIType, PrereqAbility, PrereqLevel), AbilityType 2, every other column 0; guitypes as
/// [`gui_types`].
const RECORD_ROWS: &[(i32, i32, i32, i32, i32)] = &[
    (1, 1, TRAINED, 0, 0),
    (2, 2, TRAINED, 0, 0),
    (3, 3, TRAINED, 0, 0),
    (4, 4, TRAINED, 0, 0),
    (5, 0, TRAINED, 0, 0),
    (6, -1, TRAINED, 0, 0),
    (7, 5, TRAINED, 0, 0),
    (8, 3, UNTRAINED, 0, 0),
    (9, 3, NO_RECORD_GUI, 0, 0),
    (10, 2, TRAINED, 0, 0),
    (11, 2, TRAINED, 10, 6),
];
/// A row with no UseType cell.
const NO_USE_TYPE_CELL: i32 = 12;

fn record_rows() -> TableRows {
    let rows = RECORD_ROWS.iter().fold(
        gui_types(TableRows::default()),
        |t, &(id, use_type, gui, prereq, level)| {
            t.int(abi_base::ID, "AbilityType", id, 2)
                .int(abi_base::ID, "UseType", id, use_type)
                .int(abi_base::ID, "GUIType", id, gui)
                .int(abi_base::ID, "PrereqAbility", id, prereq)
                .int(abi_base::ID, "PrereqLevel", id, level)
                .int(abi_base::ID, ANY_COLUMN, id, 0)
        },
    );
    rows.int(abi_base::ID, "AbilityType", NO_USE_TYPE_CELL, 2)
        .int(abi_base::ID, "GUIType", NO_USE_TYPE_CELL, TRAINED)
}

/// When an ability's record is asked for, the level-up's ability records shall immediately find one only for a row
/// whose GUIType has a guitypes row, its UseType 1 to 4 kept, else 1. [`GuiAbilityRecords::Find` 0x0062C730:
/// 0x0062C852, 0x0062C871, 0x0062CA4A, 0x0062CC1F, 0x0062CC25..0x0062CC35]
#[test]
fn a_record_is_found_for_a_row_with_a_gui_type_row() {
    struct Case {
        name: &'static str,
        ability: i32,
        record: bool,
        use_type: Option<i32>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "no abi_base row", ability: 99, record: false, use_type: None },
        Case { name: "a GUIType with no guitypes row", ability: 9, record: false, use_type: None },
        Case { name: "CombatTraining 1", ability: 3, record: true, use_type: Some(3) },
        Case { name: "CombatTraining 0 makes one too", ability: 8, record: true, use_type: Some(3) },
        Case { name: "UseType 1 kept", ability: 1, record: true, use_type: Some(1) },
        Case { name: "UseType 2 kept", ability: 2, record: true, use_type: Some(2) },
        Case { name: "UseType 4 kept", ability: 4, record: true, use_type: Some(4) },
        Case { name: "UseType 0 held to 1", ability: 5, record: true, use_type: Some(1) },
        Case { name: "UseType -1 held to 1", ability: 6, record: true, use_type: Some(1) },
        Case { name: "UseType 5 held to 1", ability: 7, record: true, use_type: Some(1) },
        Case { name: "a UseType whose read fails: no record's", ability: NO_USE_TYPE_CELL, record: true, use_type: None },
    ];
    for c in cases {
        assert_eq!(
            gui_ability_record_exists(&record_rows(), c.ability),
            c.record,
            "{}",
            c.name
        );
        assert_eq!(
            gui_ability_record_use_type(&record_rows(), c.ability),
            c.use_type,
            "{}",
            c.name
        );
    }
    assert_eq!(
        prereq_root(&record_rows(), 11, 20),
        10,
        "the record's PrereqAbility is the row's"
    );
    let has = |id: i32| id == 10;
    assert!(
        ability_open(&record_rows(), 6.0, has, |_| 0.0, 11),
        "its PrereqLevel 6 met"
    );
    assert!(
        !ability_open(&record_rows(), 5.0, has, |_| 0.0, 11),
        "its PrereqLevel 6 not met"
    );
}

/// abi_base and guitypes for `FindPrereqRoot`: a line 12 > 11 > 10 (the root); 13 under 99, which has no row; 14 under
/// 10 with no record (GUIType 7); 15 under 14; a long line 200 to 225, 200 the root.
fn prereq_lines() -> TableRows {
    let listed = [
        (10, TRAINED, 0),
        (11, TRAINED, 10),
        (12, TRAINED, 11),
        (13, TRAINED, 99),
        (14, NO_RECORD_GUI, 10),
        (15, TRAINED, 14),
        (200, TRAINED, 0),
    ];
    let long_line = (201..=225).map(|row| (row, TRAINED, row - 1));
    listed.into_iter().chain(long_line).fold(
        TableRows::default().int(guitypes::ID, "CombatTraining", TRAINED, 0),
        |rows, (row, gui, prereq)| {
            rows.int(abi_base::ID, "GUIType", row, gui)
                .int(abi_base::ID, "PrereqAbility", row, prereq)
                .int(abi_base::ID, ANY_COLUMN, row, 0)
        },
    )
}

/// When a line's first prerequisite is asked, the level-up's ability records shall immediately follow each record's
/// PrereqAbility a step at a time to the id whose PrereqAbility is 0. [`GuiAbilityRecords::FindPrereqRoot` 0x0062CD20:
/// 0x0062CD30, 0x0062CD38, 0x0062CD4B, 0x0062CD4F, 0x0062CD62; `GuiFSCommand::FirstPrereqOf` 0x00715F70 with 20 steps]
#[test]
fn a_lines_root_is_followed_one_step_a_prerequisite() {
    struct Case {
        name: &'static str,
        ability: u32,
        steps: i32,
        root: u32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "no record: itself", ability: 99, steps: 20, root: 99 },
        Case { name: "no record, no steps: itself", ability: 99, steps: 0, root: 99 },
        Case { name: "no steps: itself", ability: 12, steps: 0, root: 12 },
        Case { name: "no prerequisite: itself", ability: 10, steps: 20, root: 10 },
        Case { name: "steps enough: the root", ability: 12, steps: 20, root: 10 },
        Case { name: "exactly the steps needed", ability: 12, steps: 2, root: 10 },
        Case { name: "out of steps: the last reached", ability: 12, steps: 1, root: 11 },
        Case { name: "a prerequisite with no row ends the line at it", ability: 13, steps: 20, root: 99 },
        Case { name: "a prerequisite with no record ends the line at it", ability: 15, steps: 20, root: 14 },
        Case { name: "a row with no record is not followed", ability: 14, steps: 20, root: 14 },
        Case { name: "FirstPrereqOf's 20 steps stop a long line short", ability: 225, steps: 20, root: 205 },
        Case { name: "a line of exactly 20", ability: 220, steps: 20, root: 200 },
    ];
    for c in cases {
        assert_eq!(prereq_root(&prereq_lines(), c.ability, c.steps), c.root, "{}", c.name);
    }
}

/// abi_base for the script command and `HasAbilityPreRequisites`: 100 a talent of level 3 and STR 12; 101 a spell after
/// 100; the combat-training line 110 > 111 > 112 (GUIType [`TRAINED`]) and 113 under 110 of another GUIType; every
/// GUIType with a guitypes row; with `row_zero`, a row 0 too, a talent asking nothing. The ids and properties.gda's
/// rows as `AbilityChains::Build` and the class read walk them.
fn learning_rows(row_zero: bool) -> TableRows {
    let mut rows = TableRows::default()
        .int(guitypes::ID, "CombatTraining", TRAINED, 1)
        .int(guitypes::ID, "CombatTraining", crate::test_support::ANY, 0);
    // (id, AbilityType, UseType, GUIType, PrereqAbility, PrereqLevel, PrereqAttValue of STR)
    let learnt: &[(i32, i32, i32, i32, i32, i32, i32)] = &[
        (100, 1, 0, UNTRAINED, 0, 3, 12),
        (101, 2, 0, 6, 100, 0, 0),
        (110, 1, 1, TRAINED, 0, 0, 0),
        (111, 1, 1, TRAINED, 110, 0, 0),
        (112, 1, 1, TRAINED, 111, 0, 0),
        (113, 1, 1, UNTRAINED, 110, 0, 0),
    ];
    for &(id, kind, use_type, gui, prereq, level, value) in learnt {
        rows = rows
            .int(abi_base::ID, "AbilityType", id, kind)
            .int(abi_base::ID, "UseType", id, use_type)
            .int(abi_base::ID, "GUIType", id, gui)
            .int(abi_base::ID, "PrereqAbility", id, prereq)
            .int(abi_base::ID, "PrereqLevel", id, level)
            .int(abi_base::ID, "PrereqAttribute", id, if value > 0 { STR } else { 0 })
            .int(abi_base::ID, "PrereqAttValue", id, value)
            .int(abi_base::ID, ANY_COLUMN, id, 0);
    }
    if row_zero {
        rows = rows
            .int(abi_base::ID, "AbilityType", 0, 1)
            .int(abi_base::ID, ANY_COLUMN, 0, 0);
    }
    let class = crate::game::abilities::gate::CURRENT_CLASS;
    rows.ids(abi_base::ID, &[100, 101, 110, 111, 112, 113]).ids(
        crate::world::properties::PROPERTIES_TABLE,
        &(0..=class).collect::<Vec<_>>(),
    )
}

/// Property `p`'s base set to `v`, as a script's SetCreatureProperty writes it.
fn base(w: &mut World, c: u32, p: i32, v: f32) {
    crate::test_support::call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(p), F(v), I(BASE.number())]);
}

/// A creature at `level` with STR's base `str_base`, with party data or not.
fn learner(w: &mut World, area: u32, level: f32, str_base: f32, with_party_data: bool) -> u32 {
    let c = creature(w, area);
    if with_party_data {
        party_data(w, c);
    }
    base(w, c, LEVEL, level);
    base(w, c, STR, str_base);
    c
}

/// When a script asks IsAbilityAvailable, the level-up's ability records shall immediately push one int, the creature's
/// stats' answer as 1 or 0, and 0 for no creature or one without party data. [`IsAbilityAvailable` 0x0065A690:
/// 0x0065A6A5, 0x0065A6CC, 0x0065A6F1, 0x0065A705, 0x0065A716; `GetStats` 0x0069FE20; 0x0071BEF0]
#[test]
fn is_ability_available_answers_the_stats_for_a_creature_with_party_data() {
    /// What the creature is asked of.
    #[derive(Clone, Copy)]
    enum Who {
        Learner { level: f32, str_base: f32, party: bool },
        NoObject,
        Unused,
        Placeable,
    }
    struct Case {
        name: &'static str,
        who: Who,
        ability: i32,
        held: &'static [i32],
        answer: i32,
    }
    let lv3 = |str_base| Who::Learner {
        level: 3.0,
        str_base,
        party: true,
    };
    let no_party = Who::Learner {
        level: 3.0,
        str_base: 12.0,
        party: false,
    };
    let level_0 = Who::Learner {
        level: 0.0,
        str_base: 12.0,
        party: true,
    };
    #[rustfmt::skip]
    let cases = [
        Case { name: "every prerequisite met", who: lv3(12.0), ability: 100, held: &[], answer: 1 },
        Case { name: "STR 11 short of 12", who: lv3(11.0), ability: 100, held: &[], answer: 0 },
        Case { name: "STR 13", who: lv3(13.0), ability: 100, held: &[], answer: 1 },
        Case { name: "level 0", who: level_0, ability: 100, held: &[], answer: 0 },
        Case { name: "no party data", who: no_party, ability: 100, held: &[], answer: 0 },
        Case { name: "a prerequisite ability not held", who: lv3(0.0), ability: 101, held: &[], answer: 0 },
        Case { name: "a prerequisite ability held", who: lv3(0.0), ability: 101, held: &[100], answer: 1 },
        Case { name: "an ability with no row", who: lv3(12.0), ability: 103, held: &[], answer: 0 },
        Case { name: "a trained root at rank 0", who: lv3(0.0), ability: 110, held: &[], answer: 0 },
        Case { name: "a trained root at rank 1", who: lv3(0.0), ability: 110, held: &[RANK_1], answer: 1 },
        Case { name: "depth 2 at rank 1", who: lv3(0.0), ability: 111, held: &[110, RANK_1], answer: 0 },
        Case { name: "depth 2 at rank 2", who: lv3(0.0), ability: 111, held: &[110, RANK_1, RANK_2], answer: 1 },
        Case { name: "depth 3 at rank 2", who: lv3(0.0), ability: 112, held: &[111, RANK_2], answer: 0 },
        Case { name: "depth 3 at rank 3", who: lv3(0.0), ability: 112, held: &[111, RANK_3], answer: 1 },
        Case { name: "its prerequisite not held", who: lv3(0.0), ability: 113, held: &[], answer: 0 },
        Case { name: "another GUIType asks no rank", who: lv3(0.0), ability: 113, held: &[110], answer: 1 },
        Case { name: "no object", who: Who::NoObject, ability: 100, held: &[], answer: 0 },
        Case { name: "an unused id", who: Who::Unused, ability: 100, held: &[], answer: 0 },
        Case { name: "a placeable", who: Who::Placeable, ability: 100, held: &[], answer: 0 },
    ];
    for c in cases {
        let (mut w, area) = world();
        let o = match c.who {
            Who::Learner { level, str_base, party } => learner(&mut w, area, level, str_base, party),
            Who::NoObject => OBJECT_INVALID,
            Who::Unused => creature(&mut w, area) + 1000,
            Who::Placeable => placeable(&mut w, area),
        };
        for &a in c.held {
            let kind = if a >= RANK_1 {
                AbilityType::Skill
            } else {
                AbilityType::Talent
            };
            listed(&mut w, o, kind, a);
        }
        let answer = run_with(
            &mut w,
            &learning_rows(false),
            OBJECT_INVALID,
            IS_ABILITY_AVAILABLE,
            &[O(o), I(c.ability)],
        );
        assert_eq!(answer, [I(c.answer)], "{}", c.name);
    }
}

/// When IsAbilityAvailable reads a prerequisite attribute, the level-up's ability records shall immediately compare its
/// base, not its total, with PrereqAttValue. [`CCCreature::GetAttributeBase` 0x0071A230: 0x0071A261;
/// `IsAbilityAvailable` 0x0071BF99..0x0071BFA2]
#[test]
fn a_prerequisite_attribute_is_its_base() {
    struct Case {
        name: &'static str,
        str_base: f32,
        str_modifier: f32,
        other_base: f32,
        answer: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "base 10 raised to a total of 15", str_base: 10.0, str_modifier: 5.0, other_base: 0.0, answer: 0 },
        Case { name: "base 12 lowered to a total of 7", str_base: 12.0, str_modifier: -5.0, other_base: 0.0, answer: 1 },
        Case { name: "another attribute at 20", str_base: 0.0, str_modifier: 0.0, other_base: 20.0, answer: 0 },
    ];
    for c in cases {
        let (mut w, area) = world();
        let l = learner(&mut w, area, 3.0, c.str_base, true);
        let modifier = [O(l), I(STR), F(c.str_modifier), I(MODIFIER.number())];
        crate::test_support::call(&mut w, l, SET_CREATURE_PROPERTY, &modifier);
        base(&mut w, l, 2, c.other_base);
        let answer = run_with(
            &mut w,
            &learning_rows(false),
            OBJECT_INVALID,
            IS_ABILITY_AVAILABLE,
            &[O(l), I(100)],
        );
        assert_eq!(answer, [I(c.answer)], "{}", c.name);
    }
}

/// If IsAbilityAvailable's object or ability does not pop, then the level-up's ability records shall immediately abort
/// the script. [`IsAbilityAvailable` 0x0065A690: 0x0065A6AE, 0x0065A6D3]
#[test]
fn is_ability_available_aborts_on_a_failed_pop() {
    let (mut w, area) = world();
    let l = learner(&mut w, area, 3.0, 12.0, true);
    for (name, args) in [("no object", [I(5), I(100)]), ("no ability", [O(l), F(100.0)])] {
        assert!(
            attempt(&mut w, &learning_rows(false), IS_ABILITY_AVAILABLE, &args).is_err(),
            "{name}"
        );
    }
}

/// When the interface asks HasAbilityPreRequisites of "<creature> <ability>", the level-up's ability records shall
/// immediately answer the stats' IsAbilityAvailable, none for no creature. [`GuiFSCommand::HasAbilityPreRequisites`
/// 0x00715E10: 0x00715EB1, 0x00715EBD, 0x00715ECB, 0x00715ECF, 0x00715EDF, 0x00715EE6, 0x00715F02..0x00715F1A; the
/// unsigned read 0x00454190]
#[test]
fn has_ability_pre_requisites_reads_the_creature_then_the_ability() {
    /// The arguments' text, given the creature's id.
    type Args = fn(u32) -> String;
    struct Case {
        name: &'static str,
        level_three: bool,
        row_zero: bool,
        args: Args,
        answer: Option<bool>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "prerequisites met", level_three: true, row_zero: false, args: |c| format!("{c} 100"), answer: Some(true) },
        Case { name: "prerequisites not met: false", level_three: false, row_zero: false, args: |c| format!("{c} 100"), answer: Some(false) },
        Case { name: "the ability needed not held", level_three: false, row_zero: false, args: |c| format!("{c} 101"), answer: Some(false) },
        Case { name: "no object of that id", level_three: true, row_zero: false, args: |_| "999999 100".to_owned(), answer: None },
        Case { name: "whitespace skipped", level_three: true, row_zero: false, args: |c| format!(" \t{c}  \t100 "), answer: Some(true) },
        Case { name: "each read up to its first non-digit", level_three: true, row_zero: false, args: |c| format!("{c} 100xyz"), answer: Some(true) },
        Case { name: "the creature first", level_three: true, row_zero: false, args: |c| format!("100 {c}"), answer: None },
        Case { name: "no number after the creature: ability 0, a row", level_three: true, row_zero: true, args: |c| format!("{c}x100"), answer: Some(true) },
        Case { name: "no number after the creature: ability 0, no row", level_three: true, row_zero: false, args: |c| format!("{c}x100"), answer: Some(false) },
        Case { name: "a first argument with no number", level_three: true, row_zero: false, args: |c| format!("abc {c} 100"), answer: None },
        Case { name: "nothing at all", level_three: true, row_zero: false, args: |_| String::new(), answer: None },
        Case { name: "no object's id", level_three: true, row_zero: false, args: |_| format!("{OBJECT_INVALID} 100"), answer: None },
        Case { name: "no ability: 0, a row", level_three: false, row_zero: true, args: |c| format!("{c}"), answer: Some(true) },
        Case { name: "an ability with no number: 0", level_three: false, row_zero: true, args: |c| format!("{c} abc"), answer: Some(true) },
        Case { name: "no ability: 0, no row", level_three: false, row_zero: false, args: |c| format!("{c}"), answer: Some(false) },
        Case { name: "a minus wraps", level_three: true, row_zero: false, args: |c| format!("-{} 100", c.wrapping_neg()), answer: Some(true) },
        Case { name: "-1 is no creature", level_three: true, row_zero: false, args: |_| "-1 100".to_owned(), answer: None },
    ];
    for c in cases {
        let (mut w, area) = world();
        let l = if c.level_three {
            learner(&mut w, area, 3.0, 12.0, false)
        } else {
            creature(&mut w, area)
        };
        let args = (c.args)(l);
        let answer = rule_with(&mut w, &learning_rows(c.row_zero), |f| {
            crate::game::combat::has_ability_pre_requisites(f.game.world, f.game.tables(), &args)
        });
        assert_eq!(answer, c.answer, "{}", c.name);
    }
    let (mut w, area) = world();
    let p = placeable(&mut w, area);
    let asked = format!("{p} 100");
    let answer = rule_with(&mut w, &learning_rows(false), |f| {
        crate::game::combat::has_ability_pre_requisites(f.game.world, f.game.tables(), &asked)
    });
    assert_eq!(answer, None, "a placeable");
    let l = learner(&mut w, area, 3.0, 12.0, false);
    let script = run_with(
        &mut w,
        &learning_rows(false),
        OBJECT_INVALID,
        IS_ABILITY_AVAILABLE,
        &[O(l), I(100)],
    );
    assert_eq!(
        script,
        [I(0)],
        "the script's answer for the same creature, without party data"
    );
}
