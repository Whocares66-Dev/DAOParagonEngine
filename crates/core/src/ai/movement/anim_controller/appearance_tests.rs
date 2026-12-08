use super::*;
use crate::ai::movement::is_run_speed;
use crate::tables::{apr_base, column_hash};

/// apr_base's `MovementTree` column, as `LoadAppearance` gives its hash to `CRules::GetString` (`PUSH` at
/// 0x00A6B394).
const MOVEMENT_TREE_COLUMN: u32 = 0xEB48_D02A;
/// apr_base's `CombatMoveTree` column (`PUSH` at 0x00A6B3B0).
const COMBAT_MOVE_TREE_COLUMN: u32 = 0x75F4_92EC;
/// apr_base's `Anim_WalkSpeed` column, read into +0x20 (`PUSH` at 0x00A6B533).
const ANIM_WALK_SPEED_COLUMN: u32 = 0xCD9C_C343;
/// apr_base's `Anim_RunSpeed` column, read into +0x24 (`PUSH` at 0x00A6B554).
const ANIM_RUN_SPEED_COLUMN: u32 = 0xBD6D_4446;
/// apr_base's `Anim_CbtStrFSpeed` column, read into +0x28 (`PUSH` at 0x00A6B4F6).
const ANIM_STRAFE_SPEED_COLUMN: u32 = 0x7FB8_C4E9;
/// apr_base's `Anim_CbtSpeed` column, read into +0x2C (`PUSH` at 0x00A6B521).
const ANIM_COMBAT_SPEED_COLUMN: u32 = 0x1072_7878;
/// apr_base's `Game_WalkSpeed` column, read into +0x30 (`PUSH` at 0x00A6B56F; `GetSpeed` 0x00A63120 takes the same
/// hash for a walk, 0x00A63158).
const GAME_WALK_SPEED_COLUMN: u32 = 0x958F_23C8;
/// apr_base's `Game_RunSpeed` column, read into +0x34 (`PUSH` at 0x00A6B584; `GetSpeed`'s for a run, 0x00A6315F).
const GAME_RUN_SPEED_COLUMN: u32 = 0xA0DC_D78C;
/// apr_base's `Game_CbtSpeed` column, read into +0x38 (`PUSH` at 0x00A6B5A5; `GetSpeed`'s in combat with no move
/// target, 0x00A6314C).
const GAME_COMBAT_SPEED_COLUMN: u32 = 0x0DC3_EBB2;

/// The appearance row the `load_appearance` tests read.
const ROW: i32 = 7;

/// An apr_base whose row [`ROW`] has the cells given, found by their columns' hashes as the exe asks; every string
/// lookup's hash is written down.
#[derive(Default)]
struct AppearanceRow {
    strings: Vec<(u32, &'static str)>,
    floats: Vec<(u32, f32)>,
    asked: std::cell::RefCell<Vec<u32>>,
}

impl crate::world::game::Data for AppearanceRow {
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        self.m2da_float_hashed(table, column_hash(column) as i32, row)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        self.m2da_string_hashed(table, column_hash(column) as i32, row)
    }
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        (table == apr_base::ID && row == ROW)
            .then(|| self.floats.iter().find(|c| c.0 == column_hash as u32).map(|c| c.1))
            .flatten()
    }
    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.asked.borrow_mut().push(column_hash as u32);
        (table == apr_base::ID && row == ROW)
            .then(|| {
                self.strings
                    .iter()
                    .find(|c| c.0 == column_hash as u32)
                    .map(|c| c.1.to_owned())
            })
            .flatten()
    }
}

/// A row with both trees: `mh.anb` to move and `cmh.anb` to move in combat.
fn two_trees() -> AppearanceRow {
    AppearanceRow {
        strings: vec![(MOVEMENT_TREE_COLUMN, "mh.anb"), (COMBAT_MOVE_TREE_COLUMN, "cmh.anb")],
        ..Default::default()
    }
}

/// 0x00A6B4C6..0x00A6B4FB: the seven speeds are 1 before any is read, and `GetFloat` leaves a cell not found alone.
#[test]
fn load_appearance_0x00a6b2b0_a_speed_whose_cell_is_missing_is_1() {
    let loaded = load_appearance(&AppearanceRow::default(), ROW, 1, &|_| false);
    assert_eq!(
        [
            loaded.anim_walk_speed,
            loaded.anim_run_speed,
            loaded.anim_strafe_speed,
            loaded.anim_combat_speed,
            loaded.walk_speed,
            loaded.run_speed,
            loaded.combat_speed,
        ],
        [1.0; 7]
    );
    // Another row's cells are not this row's.
    let other = AppearanceRow {
        floats: vec![(GAME_WALK_SPEED_COLUMN, 3.0)],
        ..Default::default()
    };
    assert_eq!(load_appearance(&other, ROW + 1, 1, &|_| false).walk_speed, 1.0);
}

/// 0x00A6B4F6..0x00A6B5AD: each field from its own column, +0x28 0x7FB8C4E9, +0x2C 0x10727878, +0x20 0xCD9CC343,
/// +0x24 0xBD6D4446, +0x30 0x958F23C8, +0x34 0xA0DCD78C, +0x38 0x0DC3EBB2; the hashes are those of apr_base's
/// column names.
#[test]
fn load_appearance_0x00a6b2b0_reads_each_speed_from_its_own_column() {
    let row = AppearanceRow {
        floats: vec![
            (0xCD9C_C343, 2.0),
            (0xBD6D_4446, 3.0),
            (0x7FB8_C4E9, 4.0),
            (0x1072_7878, 5.0),
            (0x958F_23C8, 6.0),
            (0xA0DC_D78C, 7.0),
            (0x0DC3_EBB2, 8.0),
        ],
        ..Default::default()
    };
    let loaded = load_appearance(&row, ROW, 1, &|_| false);
    assert_eq!(loaded.anim_walk_speed, 2.0);
    assert_eq!(loaded.anim_run_speed, 3.0);
    assert_eq!(loaded.anim_strafe_speed, 4.0);
    assert_eq!(loaded.anim_combat_speed, 5.0);
    assert_eq!(loaded.walk_speed, 6.0);
    assert_eq!(loaded.run_speed, 7.0);
    assert_eq!(loaded.combat_speed, 8.0);
    for (name, hash) in [
        ("Anim_WalkSpeed", ANIM_WALK_SPEED_COLUMN),
        ("Anim_RunSpeed", ANIM_RUN_SPEED_COLUMN),
        ("Anim_CbtStrFSpeed", ANIM_STRAFE_SPEED_COLUMN),
        ("Anim_CbtSpeed", ANIM_COMBAT_SPEED_COLUMN),
        ("Game_WalkSpeed", GAME_WALK_SPEED_COLUMN),
        ("Game_RunSpeed", GAME_RUN_SPEED_COLUMN),
        ("Game_CbtSpeed", GAME_COMBAT_SPEED_COLUMN),
        ("MovementTree", MOVEMENT_TREE_COLUMN),
        ("CombatMoveTree", COMBAT_MOVE_TREE_COLUMN),
    ] {
        assert_eq!(column_hash(name), hash, "{name}");
    }
}

/// Nothing follows a `GetFloat` but the next one (0x00A6B513..0x00A6B5B2): a zero or a negative cell stays.
#[test]
fn load_appearance_0x00a6b2b0_keeps_a_zero_or_negative_speed_as_read() {
    let row = AppearanceRow {
        floats: vec![
            (GAME_RUN_SPEED_COLUMN, 0.0),
            (ANIM_RUN_SPEED_COLUMN, -2.0),
            (GAME_WALK_SPEED_COLUMN, 1.5),
        ],
        ..Default::default()
    };
    let loaded = load_appearance(&row, ROW, 1, &|_| false);
    assert_eq!(loaded.run_speed, 0.0);
    assert_eq!(loaded.anim_run_speed, -2.0);
    assert_eq!(loaded.walk_speed, 1.5);
    // The run speed it keeps is the one `IsRunSpeed` (0x00A69C70) reads at +0x34: any speed forward is a run.
    assert!(is_run_speed(0.5, loaded.run_speed));
}

/// 0x00A6B3D7, 0x00A6B3EC: each name is cut to its length less four.
#[test]
fn load_appearance_0x00a6b2b0_names_the_trees_without_their_extension() {
    let loaded = load_appearance(&two_trees(), ROW, 1, &|_| true);
    assert_eq!(loaded.movement_tree, "mh");
    assert_eq!(loaded.combat_move_tree, "cmh");
}

/// 0x00A6B3A3: `MovementTree` not found jumps past the read of `CombatMoveTree`.
#[test]
fn load_appearance_0x00a6b2b0_reads_no_combat_tree_without_a_movement_tree() {
    let row = AppearanceRow {
        strings: vec![(COMBAT_MOVE_TREE_COLUMN, "cmh.anb")],
        ..Default::default()
    };
    let loaded = load_appearance(&row, ROW, 2, &|_| true);
    assert_eq!(loaded.movement_tree, "");
    assert_eq!(loaded.combat_move_tree, "");
    assert_eq!(*row.asked.borrow(), [MOVEMENT_TREE_COLUMN]);
}

/// 0x00A6B42F and 0x00A6B47A: `HasResource` of each name with `_fem.anb`, and `_fem` appended to the one that has
/// it.
#[test]
fn load_appearance_0x00a6b2b0_gives_a_female_each_fem_tree_the_install_has() {
    let both = load_appearance(&two_trees(), ROW, 2, &|_| true);
    assert_eq!(
        (both.movement_tree.as_str(), both.combat_move_tree.as_str()),
        ("mh_fem", "cmh_fem")
    );
    let only_combat = load_appearance(&two_trees(), ROW, 2, &|name| name == "cmh_fem.anb");
    assert_eq!(
        (
            only_combat.movement_tree.as_str(),
            only_combat.combat_move_tree.as_str()
        ),
        ("mh", "cmh_fem")
    );
    let only_movement = load_appearance(&two_trees(), ROW, 2, &|name| name == "mh_fem.anb");
    assert_eq!(
        (
            only_movement.movement_tree.as_str(),
            only_movement.combat_move_tree.as_str()
        ),
        ("mh_fem", "cmh")
    );
}

/// 0x00A6B403: a gender that is not 2 jumps past both `HasResource` calls.
#[test]
fn load_appearance_0x00a6b2b0_gives_no_fem_tree_to_another_gender() {
    for gender in [0, 1, 3] {
        let asked = std::cell::Cell::new(false);
        let loaded = load_appearance(&two_trees(), ROW, gender, &|_| {
            asked.set(true);
            true
        });
        assert_eq!(loaded.movement_tree, "mh", "gender {gender}");
        assert_eq!(loaded.combat_move_tree, "cmh", "gender {gender}");
        assert!(!asked.get(), "gender {gender}");
    }
}

/// 0x00A6B3CB, 0x00A6B3FB: with `CombatMoveTree` not found the female block is skipped, after the cut at
/// 0x00A6B3D7.
#[test]
fn load_appearance_0x00a6b2b0_gives_no_fem_tree_where_only_the_movement_tree_is_found() {
    let row = AppearanceRow {
        strings: vec![(MOVEMENT_TREE_COLUMN, "mh.anb")],
        ..Default::default()
    };
    let loaded = load_appearance(&row, ROW, 2, &|_| true);
    assert_eq!(loaded.movement_tree, "mh");
    assert_eq!(loaded.combat_move_tree, "");
}

/// The tree the strafe leaves are looked up in is the name with its extension back; a row with no combat movement
/// tree has none (`SetCombat` 0x00A6BE40 does nothing for an empty name, 0x00A6BE5E).
#[test]
fn load_appearance_0x00a6b2b0_combat_move_tree_file_is_the_name_with_its_extension() {
    let female = load_appearance(&two_trees(), ROW, 2, &|_| true);
    assert_eq!(female.combat_move_tree_file().as_deref(), Some("cmh_fem.anb"));
    let male = load_appearance(&two_trees(), ROW, 1, &|_| true);
    assert_eq!(male.combat_move_tree_file().as_deref(), Some("cmh.anb"));
    let none = load_appearance(&AppearanceRow::default(), ROW, 2, &|_| true);
    assert_eq!(none.combat_move_tree_file(), None);
}

#[test]
fn appearance_removes_four_characters_without_splitting_utf8() {
    let row = AppearanceRow {
        strings: vec![
            (MOVEMENT_TREE_COLUMN, "équidés.abç"),
            (COMBAT_MOVE_TREE_COLUMN, "猫🚶abc"),
        ],
        ..AppearanceRow::default()
    };
    let trees = load_appearance(&row, ROW, 2, &|name| name == "équidés_fem.anb");
    assert_eq!(trees.movement_tree, "équidés_fem");
    assert_eq!(trees.combat_move_tree, "猫");
}
