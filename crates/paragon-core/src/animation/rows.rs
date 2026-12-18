//! The Animations table's (worksheet 0) columns the engine reads by row: `State`, `Replacement` and the name, and the
//! fallback `CCObject::Play` takes where a creature lacks the row asked for.

use crate::tables::anim_base;
use crate::world::game::Data;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The `State` a row has while a creature lies dying, asleep or otherwise down (the tilt's test, 0x006A7598): rows 2,
/// 3, 250, 254, 268 to 270 and 274 (sleep) of anim_base have it.
pub const STATE_LYING: i32 = 1;

/// `GdaTables::GetAnimState` (0x005CA710): the row's `State` (column 0xE991BD51), -1 where the row or the cell is
/// missing.
pub fn get_anim_state(data: &dyn Data, row: i32) -> i32 {
    anim_base::state(data, row)
}

/// Whether a creature playing this row lies down: the tilt then allows its lying limits (0x006A7520 tests the current
/// animation's `GetAnimState` == 1).
pub fn is_lying(data: &dyn Data, row: i32) -> bool {
    get_anim_state(data, row) == STATE_LYING
}

/// `GdaTables::GetAnimReplacement` (0x005CA6E0): the row's `Replacement` (column 0xC47761F2), 0 where none.
pub fn get_anim_replacement(data: &dyn Data, row: i32) -> i32 {
    anim_base::replacement(data, row)
}

/// The characters `GdaTables::LoadAnimNames` (0x005CB4F0) trims off each `AnimName` before keeping it (`ECString::Trim`
/// at 0x005CB5C2 with the set at 0x00ADEE0C): a space and a tab.
pub const ANIM_NAME_TRIM: [char; 2] = [' ', '\t'];

/// `GdaTables::GetAnimNameOrEmpty` (0x005CB810, over `GetAnimName` 0x005CB720): the row's `AnimName` (column
/// 0x7A398AF9) as `LoadAnimNames` (0x005CB4F0) keeps it, trimmed of [`ANIM_NAME_TRIM`] at both ends; empty where the
/// row has none. The name a `SetCurrentAnimation` (0x00A5FCC0) keeps for the clip, and what a PlayAnimation tests to
/// take a row as valid.
pub fn name_or_empty(data: &dyn Data, row: i32) -> String {
    get_anim_name(data, row).unwrap_or_default()
}

/// `GdaTables::GetAnimName` (0x005CB720): the row's `AnimName` as `LoadAnimNames` (0x005CB4F0) files it by the row's
/// ID, trimmed of [`ANIM_NAME_TRIM`] at both ends (0x005CB5C2), with the found flag (0x005CB767) as `Some`. `None`
/// where no name is filed under the row (0x005CB75B): a row the table lacks, or one whose cell cannot be read
/// (`M2DA::GetStringByIndices` 0x004EC250 answers false only past the rows or the row's fields). An empty name, or one
/// of only spaces and tabs, is filed and found, empty: `ECString::Trim` (0x004C3310) hands its `npos` to
/// `CheckedSubstring` (0x004C3250), whose guard (`offset <= size()`, the `JA` at 0x004C32A2) answers an empty string.
///
/// Left: the load on first ask (0x005CB731) with its empty answer where the table is missing (0x005CB73A), and the
/// null rules (0x005CB741): the cell is read through [`Data`] each time, and the install always has the table.
pub fn get_anim_name(data: &dyn Data, row: i32) -> Option<String> {
    let name = anim_base::anim_name(data, row)?;
    let trimmed = name.trim_matches(ANIM_NAME_TRIM);
    Some(if trimmed.len() == name.len() {
        name
    } else {
        trimmed.to_owned()
    })
}

/// `GdaTables::LoadAnimNames` (0x005CB4F0), the name side: each row's `AnimName` trimmed of [`ANIM_NAME_TRIM`] at both
/// ends (0x005CB5FA) and lowercased A to Z (`String::ToLowerAscii` 0x004C3970, at 0x005CB60E), filed to the row's ID;
/// the first row of a name keeps it (`StringMap::Insert` 0x005CB460 leaves an existing key). `rows` are the table's
/// rows in order, each with its ID and its `AnimName` where it has one.
pub fn load_anim_names(rows: impl IntoIterator<Item = (i32, Option<String>)>) -> HashMap<String, i32> {
    let mut names = HashMap::new();
    for (id, name) in rows {
        if let Some(name) = name {
            names
                .entry(name.trim_matches(ANIM_NAME_TRIM).to_ascii_lowercase())
                .or_insert(id);
        }
    }
    names
}

/// `GdaTables::GetAnimId` (0x005CB780): the Animations row of an animation's name, 0 for none. The names are loaded
/// once ([`load_anim_names`] over the rows `load` reads); where `load` cannot read the table the answer is 0 and the
/// load is tried again on the next ask (0x005CB7B6, the loaded flag 0x00C32700 left clear). The name asked is
/// lowercased A to Z, not trimmed (0x005CB7D2), and a name not kept answers the map's default 0
/// (`StringMap::FindOrDefault` 0x00680000).
pub fn get_anim_id<R: IntoIterator<Item = (i32, Option<String>)>>(
    names: &OnceLock<HashMap<String, i32>>,
    load: impl FnOnce() -> Option<R>,
    name: &str,
) -> i32 {
    let names = if let Some(names) = names.get() {
        names
    } else {
        let Some(rows) = load() else {
            return 0;
        };
        names.get_or_init(|| load_anim_names(rows))
    };
    names.get(&name.to_ascii_lowercase()).copied().unwrap_or(0)
}

/// `AnimationEvent::GetAnimationId` (0x00694C40): the row an animation event of the clip played for `row` names:
/// `GetAnimId` (0x005CB780, `anim_id`: [`get_anim_id`] over the table's names) of the event's clip name (+0x18), which
/// is the name the play kept for its clip ([`name_or_empty`], `SetCurrentAnimation` 0x00A5FCC0). So the answer is the
/// first row filed under that name, not the row played where a later row shares an earlier one's name, and 0 for a row
/// with no name.
///
/// Left: of its callers only `OnAnimEventAnimationDone` (0x00696C50) is handed this id. The two
/// `FadeOutFinishedAnimation` (0x00694E90, 0x006AA8F0) and `OnAnimEventBlendStart` (0x00696BD0) use it only to find the
/// clip again by its name (`SetWeightById` 0x00A5C840, `StopAnimationById` 0x00A5D2E0), which the first row of a name
/// shares: the host holds that clip by its node. `RaiseAbilityImpact` (0x006AF430) tests it against the current
/// animation, which its own port (`animation_impact`, combat/ability.rs) leaves to the host raising only the shown
/// clip's events.
pub fn get_animation_id(data: &dyn Data, row: i32, anim_id: impl FnOnce(&str) -> i32) -> i32 {
    anim_id(&name_or_empty(data, row))
}

/// The row `CCObject::Play` (0x0069B3D0) shows for a row asked: the row itself where the creature has it
/// (`HasAnimation` 0x00694E70), else, for a creature, its `Replacement` taken once (the row masked to 16 bits first)
/// where the creature has that; nothing otherwise. The replacement's own replacement is not followed. `is_creature` is
/// the object's vtable +0x10, called at 0x0069B52A: `Stub::ReturnThis` (0x0079AF30) on `CCCreature`, `Stub::ReturnZero`
/// (0x004137B0) on `CCObject`, `CCPlaceable`, `CCItem`, `CCArea`, `CCTrigger` and `CProjectile`, so it reads "as a
/// creature" (DAOLib dev/ANIMATION.md).
pub fn play_target(data: &dyn Data, row: i32, is_creature: bool, has: impl Fn(i32) -> bool) -> Option<i32> {
    play_lookup(data, row, is_creature, |r| has(r).then_some(r))
}

/// Resolve the node as well as its row, so callers can keep the matching file from the active tree list.
pub fn play_lookup<T>(data: &dyn Data, row: i32, is_creature: bool, lookup: impl Fn(i32) -> Option<T>) -> Option<T> {
    if let Some(node) = lookup(row) {
        return Some(node);
    }
    if !is_creature {
        return None;
    }
    lookup(get_anim_replacement(data, row & 0xffff))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Animations table (and one row of table 1) as the tests below read it.
    const ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (crate::tables::anim_base::ID, "State", 250, 1),
            (crate::tables::anim_base::ID, "State", 1, 0),
            (crate::tables::anim_base::ID, "Replacement", 100, 110),
            (crate::tables::anim_base::ID, "Replacement", 110, 120),
            (crate::tables::anim_base::ID, "Replacement", 130, 0),
            (1, "Replacement", 140, 150),
            (crate::tables::anim_base::ID, "State", 260, -1),
            (1, "State", 140, 1),
            (
                crate::tables::anim_base::ID,
                "Type",
                100,
                crate::animation::ANIM_TYPE_LOOPS,
            ),
            (
                crate::tables::anim_base::ID,
                "Type",
                250,
                crate::animation::ANIM_TYPE_LOOPS,
            ),
            (
                crate::tables::anim_base::ID,
                "Type",
                252,
                crate::animation::ANIM_TYPE_LOOPS,
            ),
            (
                crate::tables::anim_base::ID,
                "Type",
                254,
                crate::animation::ANIM_TYPE_LOOPS,
            ),
        ],
        strings: &[
            (crate::tables::anim_base::ID, "AnimName", 250, "die"),
            (crate::tables::anim_base::ID, "AnimName", 251, " 	Die Slow 	"),
            (crate::tables::anim_base::ID, "AnimName", 252, " 	 "),
            (
                crate::tables::anim_base::ID,
                "AnimName",
                253,
                "
die
",
            ),
            (crate::tables::anim_base::ID, "AnimName", 254, ""),
            (1, "AnimName", 140, "other"),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// CCObject::Play (0x0069B3D0) falls back at most once, and only on creatures.
    #[test]
    fn a_missing_row_falls_back_one_replacement_only() {
        let has = |r: i32| r == 100 || r == 120;
        assert_eq!(play_target(&ROWS, 100, true, has), Some(100));
        // 110 is lacking and its replacement 120 is there, but 110 is asked for: its one hop reaches 120.
        assert_eq!(play_target(&ROWS, 110, true, has), Some(120));
        // 100 lacking: its replacement 110 is lacking too, and 110's own replacement is not followed.
        assert_eq!(play_target(&ROWS, 100, true, |r| r == 120), None);
        assert_eq!(play_target(&ROWS, 110, false, |r| r == 120), None);
        for row in [100, 250] {
            assert_eq!(play_target(&ROWS, row, false, |r| r == row), Some(row));
        }
    }

    /// The null stub 0x004137B0 at vtable +0x10 answers "not a creature" for any non-creature object, whatever row it
    /// is asked: `CCObject::Play` (0x0069B3D0) then never reads the row's Replacement nor asks whether the object has
    /// it.
    #[test]
    fn a_non_creature_never_asks_for_a_replacement() {
        let asked = std::cell::RefCell::new(Vec::new());
        let has = |r: i32| {
            asked.borrow_mut().push(r);
            r == 110 || r == 120
        };
        for row in [100, 0x1_0064, 7] {
            asked.borrow_mut().clear();
            assert_eq!(play_target(&ROWS, row, false, has), None);
            assert_eq!(*asked.borrow(), [row], "only the row itself is asked");
        }
        // A creature (Stub::ReturnThis 0x0079AF30) lacking the same row does take its replacement, the row masked to 16
        // bits.
        assert_eq!(play_target(&ROWS, 100, true, |r| r == 110), Some(110));
        assert_eq!(play_target(&ROWS, 0x1_0064, true, |r| r == 110), Some(110));
    }

    /// LoadAnimNames (0x005CB4F0) trims spaces and tabs only. GetAnimName (0x005CB720) distinguishes
    /// an absent cell from a filed name. GetAnimNameOrEmpty (0x005CB810) drops that distinction.
    #[test]
    fn get_anim_name_0x005cb720() {
        for (row, name) in [
            (250, Some("die")),
            (251, Some("Die Slow")),
            (253, Some("\ndie\n")),
            (7, None),
            (9999, None),
            (100, None),
            (140, None),
        ] {
            assert_eq!(get_anim_name(&ROWS, row).as_deref(), name, "{row}");
            assert_eq!(name_or_empty(&ROWS, row), name.unwrap_or(""), "{row}");
        }
    }

    /// M2DA::GetStringByIndices (0x004EC250) succeeds even for an empty string. Trim (0x004C3310)
    /// passes npos to CheckedSubstring (0x004C3250), whose unsigned guard returns an empty string.
    /// LoadAnimNames (0x005CB4F0) still files that name, so GetAnimName reports it found.
    #[test]
    fn get_anim_name_finds_empty_and_whitespace_only_cells() {
        for row in [252, 254] {
            assert_eq!(get_anim_name(&ROWS, row).as_deref(), Some(""), "{row}");
        }
    }

    /// IsAnimationLooping (0x00A5E966) branches on the found flag, even for a trimmed empty name.
    #[test]
    fn blank_anim_names_still_use_the_node_or_type_loop_flag() {
        use crate::animation::is_animation_looping;
        for row in [252, 254] {
            assert!(is_animation_looping(&ROWS, row, Some(None)), "{row}");
            assert!(is_animation_looping(&ROWS, row, Some(Some(true))), "{row}");
            assert!(!is_animation_looping(&ROWS, row, Some(Some(false))), "{row}");
        }
    }

    /// A missing name stops the lookup at 0x00A5E966. A found name proceeds to the node (0x00A5E998)
    /// or the Type flag (0x00A5E9AA).
    #[test]
    fn get_anim_name_0x005cb720_its_found_flag_decides_is_animation_looping() {
        use crate::animation::is_animation_looping;
        assert!(!is_animation_looping(&ROWS, 100, Some(None)));
        assert!(!is_animation_looping(&ROWS, 100, Some(Some(true))));
        assert!(is_animation_looping(&ROWS, 250, Some(None)));
        assert!(!is_animation_looping(&ROWS, 250, Some(Some(false))));
        assert!(
            is_animation_looping(&ROWS, 251, Some(Some(true))),
            "no Type bit, the node loops"
        );
        assert!(!is_animation_looping(&ROWS, 251, Some(None)));
        assert!(
            is_animation_looping(&ROWS, 100, None),
            "no model asks only the Type bit"
        );
    }

    /// GetAnimState (0x005CA710) answers the row's State cell from the Animations table, a stored 0 as 0; a row with no
    /// State, a row the table lacks, a cell only another table has, or a stored -1 answers -1 (0x005CA735). The row is
    /// looked up as given, not masked (0x005CA71E pushes it unchanged).
    #[test]
    fn get_anim_state_0x005ca710() {
        for (row, state, lying) in [
            (250, 1, true),
            (1, 0, false),
            (100, -1, false),
            (9999, -1, false),
            (140, -1, false),
            (260, -1, false),
            (0x1_0000 | 250, -1, false),
        ] {
            assert_eq!(get_anim_state(&ROWS, row), state, "{row}");
            assert_eq!(is_lying(&ROWS, row), lying, "{row}");
        }
    }

    /// GetAnimReplacement (0x005CA6E0) answers the row's Replacement cell from the Animations table (table 0); a row
    /// with no Replacement, a row the table lacks, a cell only another table has, or a stored 0 answers 0, never a
    /// failure (GetInt's false masked to 0 at 0x005CA6FC). The row is looked up as given, not masked to 16 bits
    /// (0x005CA6EE pushes it unchanged); CCObject::Play masks it before asking.
    #[test]
    fn get_anim_replacement_0x005ca6e0() {
        for (row, replacement) in [
            (100, 110),
            (110, 120),
            (250, 0),
            (9999, 0),
            (140, 0),
            (130, 0),
            (0x1_0064, 0),
        ] {
            assert_eq!(get_anim_replacement(&ROWS, row), replacement, "{row}");
        }
        assert_eq!(play_target(&ROWS, 0x1_0064, true, |r| r == 110), Some(110));
    }

    fn named(rows: &[(i32, Option<&str>)]) -> Vec<(i32, Option<String>)> {
        rows.iter().map(|(id, n)| (*id, n.map(str::to_owned))).collect()
    }

    /// LoadAnimNames (0x005CB4F0) trims stored names and keeps the first row of a duplicate
    /// (Insert 0x005CB460). GetAnimId (0x005CB780) folds ASCII case without trimming the query.
    #[test]
    fn get_anim_id_matches_the_first_trimmed_row_by_ascii_case() {
        let names = OnceLock::new();
        let rows = || {
            Some(named(&[
                (7, Some("walk")),
                (250, Some("die")),
                (9, None),
                (3, Some("RunPauseFL")),
                (4, Some("ÉLAN")),
                (5, Some(" \tDie Slow\t ")),
                (6, Some("\nfall\n")),
                (20, Some("Pause")),
                (10, Some(" pause ")),
                (30, Some("pause")),
            ]))
        };
        for (query, expected) in [
            ("die", 250),
            ("walk", 7),
            ("runpausefl", 3),
            ("RUNPAUSEFL", 3),
            ("Élan", 4),
            ("élan", 0),
            ("die slow", 5),
            ("fall", 0),
            ("\nfall\n", 6),
            (" die", 0),
            ("die\t", 0),
            ("pause", 20),
            ("missing", 0),
            ("", 0),
        ] {
            assert_eq!(get_anim_id(&names, rows, query), expected, "{query:?}");
        }
    }

    /// A table that cannot be read answers 0 and leaves the names unloaded (0x005CB7B6), so the next ask loads again;
    /// once loaded they are never read again (0x005CB7A4).
    #[test]
    fn a_failed_load_answers_zero_and_is_tried_again() {
        let names = OnceLock::new();
        let loads = std::cell::Cell::new(0);
        let failing = || {
            loads.set(loads.get() + 1);
            None::<Vec<(i32, Option<String>)>>
        };
        assert_eq!(get_anim_id(&names, failing, "die"), 0);
        let reading = || {
            loads.set(loads.get() + 1);
            Some(named(&[(5, Some("die"))]))
        };
        assert_eq!(get_anim_id(&names, reading, "die"), 5);
        let changed = || {
            loads.set(loads.get() + 1);
            Some(named(&[(9, Some("die"))]))
        };
        assert_eq!(get_anim_id(&names, changed, "die"), 5);
        assert_eq!(loads.get(), 2);
    }

    /// An Animations table of its own for GetAnimationId: rows 10 and 20 share a name once trimmed and lowercased, row
    /// 30 has its own and row 40 none.
    const SHARED: crate::test_support::Tables = crate::test_support::Tables {
        strings: &[
            (crate::tables::anim_base::ID, "AnimName", 10, "Pause"),
            (crate::tables::anim_base::ID, "AnimName", 20, " pause	"),
            (crate::tables::anim_base::ID, "AnimName", 30, "walk"),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// The event's id as GetAnimationId (0x00694C40) makes it for the clip played for `row`: GetAnimId over
    /// [`SHARED`]'s rows.
    fn event_id(row: i32) -> i32 {
        let names = OnceLock::new();
        let load = || Some([10, 20, 30, 40].map(|r| (r, anim_base::anim_name(&SHARED, r))));
        get_animation_id(&SHARED, row, |name| get_anim_id(&names, load, name))
    }

    /// AnimationEvent::GetAnimationId 0x00694C40: GetAnimId 0x005CB780 of the event's clip name (+0x18), which for the
    /// clip played for a row of its own name is that row. The clip name is the row's AnimName as the play kept it;
    /// GetAnimId files a name under the first row of it (trimmed, A to Z lowercased): a later row sharing it answers
    /// the earlier one, not itself. A row with no AnimName, or one the table lacks, has an empty clip name, which
    /// GetAnimId answers 0 for.
    #[test]
    fn get_animation_id_0x00694c40_is_the_first_row_of_the_clips_name() {
        for (row, id) in [(30, 30), (10, 10), (20, 10), (40, 0), (99, 0)] {
            assert_eq!(event_id(row), id, "{row}");
        }
    }

    /// OnAnimEventAnimationDone 0x00696C50 compares the event's id with the row played (+0x13C, 0x00696CB2): the end of
    /// a row whose name an earlier row holds is not the current animation's, handled with nothing done; a row of its
    /// own name plays its next.
    #[test]
    fn get_animation_id_0x00694c40_done_of_a_shared_name_row_does_nothing() {
        use crate::animation::clip_end::{AnimationDone, EndedClip, clip_done};
        use crate::animation::clip_set::Sampling;
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::ZERO);
        let done = |w: &mut crate::world::World, played: i32| {
            let clip = EndedClip {
                row: event_id(played),
                looping: false,
                sampling: Sampling::Normal,
            };
            clip_done(&mut crate::scripting::delivery::functions(w).game, c, clip, played)
        };
        assert_eq!(done(&mut w, 20), AnimationDone::Handled);
        assert_eq!(done(&mut w, 30), AnimationDone::PlayNext);
    }

    /// GetAnimId and GetAnimNameOrEmpty (0x005CB810) keep the same trim: a padded row's name, as GetAnimNameOrEmpty
    /// answers it, finds that row back.
    #[test]
    fn a_rows_trimmed_name_finds_the_row_back() {
        let names = OnceLock::new();
        let load = || Some((250..254).map(|r| (r, anim_base::anim_name(&ROWS, r))));
        assert_eq!(get_anim_id(&names, load, &name_or_empty(&ROWS, 251)), 251);
        assert_eq!(get_anim_id(&names, load, &name_or_empty(&ROWS, 250)), 250);
        assert_eq!(get_anim_id(&names, load, &name_or_empty(&ROWS, 253)), 253);
    }
}
