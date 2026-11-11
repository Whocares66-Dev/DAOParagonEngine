//! The level-up screen's ability lists: `AbilityChains::Walk` (0x0062DCD0) and what it files in each `AbilityGUIInfo`.

mod common;

use common::world;
use paragon_core::{Data, Functions, ability_chains};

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
