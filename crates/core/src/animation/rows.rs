//! The Animations table's (worksheet 0) columns the engine reads by row: `State`, `Replacement` and the name, and the
//! fallback `CCObject::Play` takes where a creature lacks the row asked for.

use crate::commands::animation::TABLE_ANIMATIONS;
use crate::world::game::Data;

/// The `State` a row has while a creature lies dying, asleep or otherwise down (the tilt's test, 0x006A7598): rows 2, 3, 250,
/// 254, 268 to 270 and 274 (sleep) of anim_base have it.
pub const STATE_LYING: i32 = 1;

/// `GdaTables::GetAnimState` (0x005CA710): the row's `State` (column 0xE991BD51), -1 where the row or the cell is missing.
pub fn get_anim_state(data: &dyn Data, row: i32) -> i32 {
    data.m2da_int(TABLE_ANIMATIONS, "State", row, "").unwrap_or(-1)
}

/// Whether a creature playing this row lies down: the tilt then allows its lying limits (0x006A7520 tests the current
/// animation's `GetAnimState` == 1).
pub fn is_lying(data: &dyn Data, row: i32) -> bool {
    get_anim_state(data, row) == STATE_LYING
}

/// `GdaTables::GetAnimReplacement` (0x005CA6E0): the row's `Replacement` (column 0xC47761F2), 0 where none.
pub fn get_anim_replacement(data: &dyn Data, row: i32) -> i32 {
    data.m2da_int(TABLE_ANIMATIONS, "Replacement", row, "").unwrap_or(0)
}

/// The characters `GdaTables::LoadAnimNames` (0x005CB4F0) trims off each `AnimName` before keeping it (`ECString::Trim`
/// at 0x005CB5C2 with the set at 0x00ADEE0C): a space and a tab.
pub const ANIM_NAME_TRIM: [char; 2] = [' ', '\t'];

/// `GdaTables::GetAnimNameOrEmpty` (0x005CB810, over `GetAnimName` 0x005CB720): the row's `AnimName` (column 0x7A398AF9) as
/// `LoadAnimNames` (0x005CB4F0) keeps it, trimmed of [`ANIM_NAME_TRIM`] at both ends; empty where the row has none. The name
/// a `SetCurrentAnimation` (0x00A5FCC0) keeps for the clip, and what a PlayAnimation tests to take a row as valid.
pub fn name_or_empty(data: &dyn Data, row: i32) -> String {
    data.m2da_string(TABLE_ANIMATIONS, "AnimName", row, "")
        .map(|name| name.trim_matches(ANIM_NAME_TRIM).to_owned())
        .unwrap_or_default()
}

/// The row `CCObject::Play` (0x0069B3D0) shows for a row asked: the row itself where the creature has it (`HasAnimation`
/// 0x00694E70), else, for a creature, its `Replacement` taken once (the row masked to 16 bits first) where the creature has
/// that; nothing otherwise. The replacement's own replacement is not followed. `is_creature` is the object's vtable +0x10, called
/// at 0x0069B52A: `Stub::ReturnThis` (0x0079AF30) on `CCCreature`, `Stub::ReturnZero` (0x004137B0) on `CCObject`,
/// `CCPlaceable`, `CCItem`, `CCArea`, `CCTrigger` and `CProjectile`, so it reads "as a creature" (DAOLib dev/ANIMATION.md).
pub fn play_target(data: &dyn Data, row: i32, is_creature: bool, has: impl Fn(i32) -> bool) -> Option<i32> {
    if has(row) {
        return Some(row);
    }
    if !is_creature {
        return None;
    }
    let replacement = get_anim_replacement(data, row & 0xffff);
    has(replacement).then_some(replacement)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ANIMATIONS, "State", 250) => Some(1),
                (TABLE_ANIMATIONS, "State", 1) => Some(0),
                (TABLE_ANIMATIONS, "Replacement", 100) => Some(110),
                (TABLE_ANIMATIONS, "Replacement", 110) => Some(120),
                (TABLE_ANIMATIONS, "Replacement", 130) => Some(0),
                (1, "Replacement", 140) => Some(150),
                (TABLE_ANIMATIONS, "State", 260) => Some(-1),
                (1, "State", 140) => Some(1),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table, column, row) {
                (TABLE_ANIMATIONS, "AnimName", 250) => Some("die".into()),
                (TABLE_ANIMATIONS, "AnimName", 251) => Some(" \tDie Slow \t".into()),
                (TABLE_ANIMATIONS, "AnimName", 252) => Some(" \t ".into()),
                (TABLE_ANIMATIONS, "AnimName", 253) => Some("\ndie\n".into()),
                (1, "AnimName", 140) => Some("other".into()),
                _ => None,
            }
        }
    }

    /// A creature lies down by its row's State, and a row with no State does not (GetAnimState 0x005CA710 answers -1).
    #[test]
    fn a_row_with_state_one_lies_and_a_row_with_none_does_not() {
        assert!(is_lying(&Rows, 250));
        assert!(!is_lying(&Rows, 1));
        assert_eq!(get_anim_state(&Rows, 999), -1);
    }

    /// A creature without a row plays its replacement once, never the replacement's own; a missing name is empty.
    #[test]
    fn a_missing_row_falls_back_one_replacement_only() {
        let has = |r: i32| r == 100 || r == 120;
        assert_eq!(play_target(&Rows, 100, true, has), Some(100));
        // 110 is lacking and its replacement 120 is there, but 110 is asked for: its one hop reaches 120.
        assert_eq!(play_target(&Rows, 110, true, has), Some(120));
        // 100 lacking: its replacement 110 is lacking too, and 110's own replacement is not followed.
        assert_eq!(play_target(&Rows, 100, true, |r| r == 120), None);
        assert_eq!(play_target(&Rows, 110, false, |r| r == 120), None);
        assert_eq!(name_or_empty(&Rows, 7), "");
        assert_eq!(name_or_empty(&Rows, 250), "die");
    }

    /// The null stub 0x004137B0 at vtable +0x10 answers "not a creature" for any non-creature object, whatever row it is asked:
    /// `CCObject::Play` (0x0069B3D0) then never reads the row's Replacement nor asks whether the object has it.
    #[test]
    fn a_non_creature_never_asks_for_a_replacement() {
        let asked = std::cell::RefCell::new(Vec::new());
        let has = |r: i32| {
            asked.borrow_mut().push(r);
            r == 110 || r == 120
        };
        for row in [100, 0x1_0064, 7] {
            asked.borrow_mut().clear();
            assert_eq!(play_target(&Rows, row, false, has), None);
            assert_eq!(*asked.borrow(), [row], "only the row itself is asked");
        }
        // A creature (Stub::ReturnThis 0x0079AF30) lacking the same row does take its replacement, the row masked to 16 bits.
        assert_eq!(play_target(&Rows, 100, true, |r| r == 110), Some(110));
        assert_eq!(play_target(&Rows, 0x1_0064, true, |r| r == 110), Some(110));
    }

    /// GetAnimNameOrEmpty (0x005CB810) answers the row's AnimName from the Animations table.
    #[test]
    fn a_row_answers_its_anim_name() {
        assert_eq!(name_or_empty(&Rows, 250), "die");
    }

    /// The name is trimmed of spaces and tabs at both ends only (0x005CB5C2 with the set at 0x00ADEE0C); inner spaces and
    /// case are kept, and no other whitespace is trimmed.
    #[test]
    fn the_anim_name_is_trimmed_of_spaces_and_tabs_only() {
        assert_eq!(ANIM_NAME_TRIM, [' ', '\t']);
        assert_eq!(name_or_empty(&Rows, 251), "Die Slow");
        assert_eq!(name_or_empty(&Rows, 253), "\ndie\n");
    }

    /// A row the table lacks, a row with no AnimName, or a name only another table has answers empty (0x005CB73A).
    #[test]
    fn a_missing_anim_name_answers_empty() {
        assert_eq!(name_or_empty(&Rows, 9999), "", "row the table lacks");
        assert_eq!(name_or_empty(&Rows, 100), "", "row with no name");
        assert_eq!(name_or_empty(&Rows, 140), "", "only table 1 has it");
    }

    /// The found flag is dropped (0x005CB815): a name of only spaces and tabs answers the same as no row.
    #[test]
    fn a_blank_anim_name_answers_like_no_row() {
        assert_eq!(name_or_empty(&Rows, 252), name_or_empty(&Rows, 9999));
        assert_eq!(name_or_empty(&Rows, 252), "");
    }

    /// GetAnimState (0x005CA710) answers the row's State cell from the Animations table, a stored 0 as 0.
    #[test]
    fn a_row_answers_its_state_cell() {
        assert_eq!(get_anim_state(&Rows, 250), STATE_LYING);
        assert_eq!(get_anim_state(&Rows, 1), 0);
    }

    /// A row with no State, a row the table lacks, or a cell only another table has answers -1 (0x005CA735).
    #[test]
    fn a_missing_state_answers_minus_one() {
        assert_eq!(get_anim_state(&Rows, 100), -1, "row without the cell");
        assert_eq!(get_anim_state(&Rows, 9999), -1, "row the table lacks");
        assert_eq!(get_anim_state(&Rows, 140), -1, "only table 1 has it");
        assert!(!is_lying(&Rows, 140));
    }

    /// A stored State of -1 answers -1, the same as none.
    #[test]
    fn a_stored_minus_one_state_answers_like_none() {
        assert_eq!(get_anim_state(&Rows, 260), get_anim_state(&Rows, 9999));
        assert_eq!(get_anim_state(&Rows, 260), -1);
    }

    /// The row is looked up as given, not masked (0x005CA71E pushes it unchanged).
    #[test]
    fn the_state_row_is_looked_up_unmasked() {
        assert_eq!(get_anim_state(&Rows, 0x1_0000 | 250), -1);
        assert!(!is_lying(&Rows, 0x1_0000 | 250));
        assert!(is_lying(&Rows, 250));
    }

    /// GetAnimReplacement (0x005CA6E0) answers the row's Replacement cell from the Animations table (table 0).
    #[test]
    fn a_row_answers_its_replacement_cell() {
        assert_eq!(get_anim_replacement(&Rows, 100), 110);
        assert_eq!(get_anim_replacement(&Rows, 110), 120);
    }

    /// A row with no Replacement, a row the table lacks, or a cell only another table has answers 0, never a failure
    /// (GetInt's false masked to 0 at 0x005CA6FC).
    #[test]
    fn a_missing_replacement_answers_zero() {
        assert_eq!(get_anim_replacement(&Rows, 250), 0, "row without the cell");
        assert_eq!(get_anim_replacement(&Rows, 9999), 0, "row the table lacks");
        assert_eq!(get_anim_replacement(&Rows, 140), 0, "only table 1 has it");
    }

    /// A stored Replacement of 0 answers 0, the same as none.
    #[test]
    fn a_stored_zero_replacement_answers_zero_like_none() {
        assert_eq!(get_anim_replacement(&Rows, 130), get_anim_replacement(&Rows, 250));
        assert_eq!(get_anim_replacement(&Rows, 130), 0);
    }

    /// The row is looked up as given, not masked to 16 bits (0x005CA6EE pushes it unchanged); CCObject::Play masks it
    /// before asking.
    #[test]
    fn the_row_is_looked_up_unmasked() {
        assert_eq!(get_anim_replacement(&Rows, 0x1_0064), 0);
        assert_eq!(get_anim_replacement(&Rows, 0x1_0064 & 0xffff), 110);
        assert_eq!(play_target(&Rows, 0x1_0064, true, |r| r == 110), Some(110));
    }

    /// The stub only matters on the fallback: a non-creature that has the row asked plays it.
    #[test]
    fn a_non_creature_plays_a_row_it_has() {
        assert_eq!(play_target(&Rows, 100, false, |r| r == 100), Some(100));
        assert_eq!(play_target(&Rows, 250, false, |r| r == 250), Some(250));
    }
}
