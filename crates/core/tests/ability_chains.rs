//! The level-up screen's ability lists: `AbilityChains::Walk` (0x0062DCD0) and what it files in each `AbilityGUIInfo`.

mod common;

use common::world;
use paragon_core::{Data, Functions, ability_chains, handle_message_find_ability_chains_message};

/// abi_base rows 10 to 13, talents the creature can learn: 11 and 13 hang from 10, 12 from 11.
struct Tree;

const ROWS: [(i32, i32); 4] = [(10, 0), (11, 10), (12, 11), (13, 10)];

impl Data for Tree {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != 1 {
            return Some(0);
        }
        let (_, prereq) = ROWS.iter().copied().find(|r| r.0 == row)?;
        Some(match column {
            "UseType" | "AbilityType" => 1,
            "PrereqAbility" => prereq,
            "ShowInCharGen" => 7,
            _ => 0,
        })
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == 1).then_some(ROWS.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == 1).then(|| ROWS[index as usize].0)
    }
}

/// `AbilityChains::Walk` 0x0062DD74 files the running counter in the attribute the AbilityGUIInfo constructor names "Row" (+0x68)
/// and 0x0062DD84 the depth in "Column" (+0x78): a branch that follows another one starts a new row, and the depth is how far
/// down its own chain the ability is.
#[test]
fn walk_0x0062dcd0_files_the_counter_as_row_and_the_depth_as_column() {
    let (mut w, _) = world();
    let hero = w.hero();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Tree);
    let at: Vec<(i32, i32, i32)> = ability_chains(&mut f, hero, 1, 2)
        .into_iter()
        .map(|e| (e.id, e.row, e.column))
        .collect();
    assert_eq!(at, [(10, 0, 0), (11, 0, 1), (12, 0, 2), (13, 1, 1)]);
}

/// `GameModeGUI::HandleMessage_FindAbilityChainsMessage` 0x00718090 (the null test at 0x007180A9) and the character-generation
/// mode's 0x00719450 (0x00719466): `GetCreatureById` (0x005D58C0) answers null for an id that is no creature, and the handler
/// returns false without making a list, so the lists served stay.
/// Fixture: the talents' type.
const TALENTS: i32 = 1;
/// Fixture: the level-up screen's mode.
const LEVEL_UP: i32 = 2;
/// Fixture: an id no object has.
const NO_SUCH_OBJECT: u32 = 0x7FFF_FFF0;

#[test]
fn find_ability_chains_0x00718090_makes_no_list_for_an_id_that_is_no_creature() {
    let (mut w, _) = world();
    let hero = w.hero();
    let module = w.module();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Tree);
    let listed = handle_message_find_ability_chains_message(&mut f, hero, TALENTS, LEVEL_UP);
    assert_eq!(listed.map(|l| l.len()), Some(ROWS.len()));
    assert!(
        handle_message_find_ability_chains_message(&mut f, module, TALENTS, LEVEL_UP).is_none(),
        "an object of another type"
    );
    assert!(
        handle_message_find_ability_chains_message(&mut f, NO_SUCH_OBJECT, TALENTS, LEVEL_UP).is_none(),
        "no object"
    );
}
