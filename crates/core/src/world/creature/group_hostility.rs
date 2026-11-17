//! `GroupHostility`: which groups are hostile to which, and its save.

use crate::world::World;

impl World {
    /// Whether two groups are hostile (`GetGroupHostility`, 0x0064B9A0: DAOLib
    /// dev/script_commands/reaction.md): as scripts set them; a group never to itself. The exe's
    /// matrix starts empty and module_core's MODULE_LOAD makes GROUP_HOSTILE (1) hostile to the
    /// player's (0) and to GROUP_FRIENDLY (2); those two pairs are hostile here until a script
    /// says otherwise, so a world with no module loaded has them too.
    pub fn hostile(&self, a: i32, b: i32) -> bool {
        let key = (a.min(b), a.max(b));
        a != b
            && self
                .hostile
                .get(&key)
                .copied()
                .unwrap_or(key == (0, 1) || key == (1, 2))
    }

    /// The groups a script has set hostile to one another or not (`SetGroupHostility`), each the higher of its pair, in
    /// order, for a save to write: an original's keeps a row for a group with the lower groups it is hostile to (issue
    /// #186: the Wilds' darkspawn, group 18; #373: a file lists 0, 1, 2 and the higher member of each pair set). The table
    /// holds one row a group, in the order `AIMaster::FindOrCreateHostilityRow` (0x0064BF00) files a new one: a binary search
    /// of the groups as unsigned (JNC/JBE at 0x0064BFD6 and 0x0064BFDC), the row pushed after the last (0x0064C00A) or
    /// inserted before the first greater one (0x0064C041), so a negative group sorts after every other.
    pub fn groups_set(&self) -> Vec<i32> {
        let mut groups: Vec<i32> = self.hostile.keys().map(|(_, b)| *b).collect();
        groups.sort_unstable_by_key(|&g| g as u32);
        groups.dedup();
        groups
    }

    /// The groups' hostilities as the save keeps them (SavegameGroupList): the first nine and every group a script has set
    /// (`SetGroupHostility`), each with the groups it is hostile to. The matrix is over all groups, not the first nine: the
    /// Wilds' darkspawn (group 18) were not hostile to the party after a load (#186). The list is `GroupHostility::Save` 0x0064C260
    /// (a template of `HostilityRow::DefineSaveStruct` 0x0064BDA0, fields 0x4043 and 0x4044, under 0x4042). One row is the engine's `HostilityRow::Save`
    /// (0x0064B690: the group as 0x4043, the groups it lists as the list 0x4044), here in the model the writers lay over their
    /// format.
    pub fn saved_hostility_rows(&self) -> Vec<(i32, Vec<i32>)> {
        let mut ids: Vec<i32> = vec![0, 1, 2];
        ids.extend(self.groups_set());
        ids.sort_unstable_by_key(|&g| g as u32); // the table's order (`FindOrCreateHostilityRow` 0x0064BF00)
        ids.dedup();
        // A row holds the lower groups a group is hostile to, as an original's does (group 1: [0], 2: [1], 15: [0, 2, 9]):
        // `SetGroupHostility` (0x0064C060) files a pair in the row of the higher group, made at the first set of it whether hostile
        // or not (`FindOrCreateHostilityRow` 0x0064BF00), and the load reads only that row (`World::restore_hostility`). A new
        // matrix starts with group 0's row, empty (`AIMaster::InitHostilityTable` 0x0064BDE0).
        ids.iter()
            .map(|&a| (a, (0..a).filter(|b| self.hostile(a, *b)).collect()))
            .collect()
    }

    /// Sets two groups hostile or not (`SetGroupHostility`); a group with itself is left be. The exe keeps a sorted row of the
    /// lower groups per group: `HostilityRow::FindGroupIndex` 0x0064B5B0 is a binary search of it and `RemoveHostileGroup`
    /// 0x0064BB10 (a not-hostile set, 0x0064C0DA) takes a group out; the map's insert of `false` and `true` is the same answer.
    pub fn set_hostile(&mut self, a: i32, b: i32, hostile: bool) {
        if a != b {
            self.hostile.insert((a.min(b), a.max(b)), hostile);
        }
    }

    /// The matrix a save keeps (`GroupHostility::Load` 0x0064C310, each row by `HostilityRow::Load` 0x0064BD20: the group raw
    /// from 0x4043, then every element of the list 0x4044 by `AddHostileGroup`): emptied (`AIMaster::ClearHostility` 0x0064BE80),
    /// then made of the saved rows alone, each a group (16451) and the groups listed hostile to it (16452, each by
    /// `HostilityRow::AddHostileGroup` 0x0064BC00). The engine asks the row of the higher group whether it lists the lower
    /// (`AIMaster::IsCreatureHostileToGroup` 0x0064B9E0, `HostilityRow::IsHostileTo` 0x0064B810), so a row's listing of a
    /// higher group is never consulted, and no pair the rows do not hold is hostile after the load, the new matrix's two
    /// pairs (`hostile`) included. Every saved row becomes a row of the table (a new `HostilityRow` pushed for each element,
    /// 0x0064C3AA), one holding no group too, so a game loaded and saved again keeps it: the group paired with itself, which
    /// `hostile` never answers, files the row (`groups_set`).
    pub fn restore_hostility(&mut self, rows: &[(i32, Vec<i32>)]) {
        self.hostile.clear();
        for key in [(0, 1), (1, 2)] {
            self.hostile.insert(key, false);
        }
        for (group, listed) in rows {
            self.hostile.insert((*group, *group), false); // 0x0064C3AA
            for &lower in listed.iter().filter(|&&l| l < *group) {
                self.hostile.insert((lower, *group), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GroupHostility::Save` (0x0064C260): a row per group of the first three and every group set, each listing the lower groups it
    /// is hostile to (#186: the Wilds' darkspawn, group 18, hostile to 0 and 4); a group set only as the lower of its pairs has no row.
    #[test]
    fn the_saved_hostility_rows_list_the_lower_groups_of_each_group_set() {
        let mut world = World::default();
        world.set_hostile(18, 0, true);
        world.set_hostile(4, 18, true);
        world.set_hostile(18, 7, false);
        let rows = world.saved_hostility_rows();
        assert_eq!(rows.iter().map(|(g, _)| *g).collect::<Vec<_>>(), vec![0, 1, 2, 18]);
        let hostile_to = |a: i32| rows.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(18), vec![0, 4]);
        assert!(!hostile_to(0).contains(&18));
    }

    /// `AIMaster::InitHostilityTable` (0x0064BDE0) makes a table whose one row is group 0's (0x0064BE4E, pushed at 0x0064BE5F):
    /// a new world's saved rows begin with group 0's.
    #[test]
    fn init_hostility_table_0x0064bde0_makes_group_0s_row() {
        let rows = World::default().saved_hostility_rows();
        assert_eq!(rows.first().map(|(g, _)| *g), Some(0));
    }

    /// `AIMaster::InitHostilityTable` (0x0064BDE0): group 0's new row holds no group (`HostilityRow::HostilityRow` 0x0064B570),
    /// so the table makes no pair hostile; the pairs a new world has hostile, (0, 1) and (1, 2), are module_core's MODULE_LOAD
    /// script's, filed in the rows of groups 1 and 2, not in group 0's.
    #[test]
    fn init_hostility_table_0x0064bde0_makes_group_0s_row_empty() {
        let world = World::default();
        let rows = world.saved_hostility_rows();
        assert_eq!(rows[0], (0, vec![]));
        for a in 0..10 {
            for b in 0..10 {
                let key = (a.min(b), a.max(b));
                if key != (0, 1) && key != (1, 2) {
                    assert!(!world.hostile(a, b), "{a} {b}");
                }
            }
        }
    }

    /// `HostilityRow::Save` (0x0064B690) writes the row's own group id (this+0) as 0x4043, unchanged (0x0064B6A4).
    #[test]
    fn hostility_row_save_0x0064b690_writes_the_rows_group_as_it_is() {
        let mut world = World::default();
        world.set_hostile(0, 250, true);
        let rows = world.saved_hostility_rows();
        assert!(rows.iter().any(|(g, h)| *g == 250 && *h == vec![0]));
    }

    /// `HostilityRow::Save` (0x0064B690) sizes the list 0x4044 to the row's hostile groups (0x0064B6E3 to 0x0064B6F4): one
    /// element for each, and none for group 0's row, which has no lower group.
    #[test]
    fn hostility_row_save_0x0064b690_lists_as_many_as_the_row_holds() {
        let mut world = World::default();
        world.set_hostile(20, 3, true);
        world.set_hostile(20, 5, true);
        world.set_hostile(20, 11, true);
        let rows = world.saved_hostility_rows();
        let hostile_to = |a: i32| rows.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(20).len(), 3);
        assert!(hostile_to(0).is_empty());
    }

    /// `HostilityRow::Save` (0x0064B690) writes element i of 0x4044 as the row's group at i (0x0064B718), in the row's own
    /// order: sorted ascending (`HostilityRow::FindGroupIndex` 0x0064B5B0), whatever order the pairs were set in.
    #[test]
    fn hostility_row_save_0x0064b690_writes_the_groups_in_the_rows_order() {
        let mut world = World::default();
        world.set_hostile(30, 12, true);
        world.set_hostile(4, 30, true);
        world.set_hostile(30, 7, true);
        let rows = world.saved_hostility_rows();
        let hostile_to = |a: i32| rows.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(30), vec![4, 7, 12]);
    }

    /// `HostilityRow::Save` (0x0064B690) writes a row that holds nothing too: its group as 0x4043 and an empty list (0x0064B6FD
    /// skips only the loop). A group set not hostile (`SetGroupHostility` 0x0064C060 makes its row anyway) is saved so.
    #[test]
    fn hostility_row_save_0x0064b690_writes_an_empty_row() {
        let mut world = World::default();
        world.set_hostile(9, 3, false);
        let rows = world.saved_hostility_rows();
        assert!(rows.contains(&(9, vec![])));
    }

    /// What `HostilityRow::Save` (0x0064B690) writes, `HostilityRow::Load` (0x0064BD20) reads back: the saved rows make the
    /// same matrix again, the pairs set not hostile included.
    #[test]
    fn hostility_row_save_0x0064b690_is_read_back_by_the_load() {
        let mut world = World::default();
        world.set_hostile(18, 0, true);
        world.set_hostile(4, 18, true);
        world.set_hostile(1, 2, false);
        world.set_hostile(9, 3, false);
        let rows = world.saved_hostility_rows();
        let mut loaded = World::default();
        loaded.restore_hostility(&rows);
        for a in 0..20 {
            for b in 0..20 {
                assert_eq!(loaded.hostile(a, b), world.hostile(a, b), "{a} {b}");
            }
        }
    }

    /// `HostilityRow::FindGroupIndex` (0x0064B5B0) finds a group its row holds wherever it sits, first, between or last
    /// (the binary search's last compare, 0x0064B669), the row built by `AddHostileGroup` (0x0064BC00) whatever order the
    /// save listed it in (`HostilityRow::Load` 0x0064BD20), so `IsHostileTo` (0x0064B810) answers true, either way round.
    #[test]
    fn find_group_index_0x0064b5b0_finds_a_held_group_anywhere_in_the_row() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![7, 3, 5])]);
        for lower in [3, 5, 7] {
            assert!(w.hostile(10, lower), "{lower} held");
            assert!(w.hostile(lower, 10), "{lower} held, asked the other way");
        }
        w.set_hostile(20, 12, true);
        assert!(w.hostile(12, 20));
        assert!(w.hostile(20, 12));
    }

    /// A group the row does not hold answers -1 (the compare at 0x0064B669 fails, 0x0064B67C): not hostile, one between
    /// two held groups, one below the first and one above the last alike.
    #[test]
    fn find_group_index_0x0064b5b0_misses_a_group_the_row_does_not_hold() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 5, 7])]);
        for missing in [4, 6, 2, 8, 9] {
            assert!(!w.hostile(10, missing), "{missing} not held");
        }
        w.set_hostile(20, 12, true);
        assert!(!w.hostile(20, 13));
        assert!(!w.hostile(20, 11));
    }

    /// A row with no groups answers -1 at once (the empty vector's test at 0x0064B5D8, 0x0064B686): none set after a load
    /// that held none, and a pair set and then taken out (`RemoveHostileGroup` 0x0064BB10), read as not hostile.
    #[test]
    fn find_group_index_0x0064b5b0_answers_none_for_an_empty_row() {
        let mut w = World::default();
        w.restore_hostility(&[]);
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 2));
        assert!(!w.hostile(10, 3));
        w.restore_hostility(&[(10, Vec::new())]);
        assert!(!w.hostile(10, 3));
        w.set_hostile(10, 3, true);
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
    }

    /// `HostilityRow::IsHostileTo` (0x0064B810) answers false for a group its row does not hold (`FindGroupIndex` -1,
    /// 0x0064B81F): one lower than, between and higher than the row's groups alike.
    #[test]
    fn is_hostile_to_0x0064b810_answers_false_for_a_group_not_held() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 7])]);
        for lower in [1, 5, 9] {
            assert!(!w.hostile(10, lower), "{lower} not held");
        }
    }

    /// Its callers (`GetGroupHostility` 0x0064B9A0) ask the row of the higher group whether it holds the lower: a row's
    /// listing of a higher group is never asked, so a save's row listing one leaves the pair not hostile.
    #[test]
    fn is_hostile_to_0x0064b810_is_asked_of_the_higher_groups_row() {
        let mut w = World::default();
        w.restore_hostility(&[(3, vec![10])]);
        assert!(!w.hostile(3, 10));
        assert!(!w.hostile(10, 3));
    }

    /// `GetGroupHostility` (0x0064B9A0): a group asked of itself answers false before any row is looked up (`JZ` at
    /// 0x0064B9AC), whatever its row holds or a save listed.
    #[test]
    fn get_group_hostility_0x0064b9a0_a_group_is_never_hostile_to_itself() {
        let mut w = World::default();
        for g in [0, 1, 2, 7] {
            assert!(!w.hostile(g, g), "{g}");
        }
        w.set_hostile(7, 3, true);
        w.set_hostile(7, 7, true);
        assert!(!w.hostile(7, 7));
        w.restore_hostility(&[(5, vec![5, 2])]);
        assert!(w.hostile(5, 2));
        assert!(!w.hostile(5, 5));
    }

    /// `GetGroupHostility` (0x0064B9A0): the higher group's row is asked about the lower (0x0064B9AE..0x0064B9C2), so the
    /// order of the two groups never changes the answer, a pair set either way round reading hostile both ways.
    #[test]
    fn get_group_hostility_0x0064b9a0_answers_the_same_either_way_round() {
        let mut w = World::default();
        w.set_hostile(4, 9, true);
        w.set_hostile(15, 6, true);
        for (a, b) in [(4, 9), (6, 15)] {
            assert!(w.hostile(a, b), "{a} {b}");
            assert!(w.hostile(b, a), "{b} {a}");
        }
        assert!(!w.hostile(4, 6));
        assert!(!w.hostile(6, 4));
    }

    /// `GetGroupHostility` (0x0064B9A0): where the higher group has no row (`FindHostilityRow` 0x0064B830 null, `JZ` at
    /// 0x0064B9BC) the answer is false: a load whose rows do not hold the higher group leaves its pairs not hostile.
    #[test]
    fn get_group_hostility_0x0064b9a0_answers_false_without_the_higher_groups_row() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3])]);
        assert!(w.hostile(3, 10));
        assert!(!w.hostile(3, 11));
        assert!(!w.hostile(11, 3));
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(2, 1));
    }

    /// `GetGroupHostility` (0x0064B9A0): with the higher group's row found, the answer is whether it holds the lower
    /// (`IsHostileTo` 0x0064B810): set hostile reads true, set not hostile again reads false, the row kept.
    #[test]
    fn get_group_hostility_0x0064b9a0_answers_whether_the_row_holds_the_lower() {
        let mut w = World::default();
        w.set_hostile(12, 4, true);
        w.set_hostile(12, 5, true);
        assert!(w.hostile(4, 12));
        assert!(w.hostile(5, 12));
        w.set_hostile(4, 12, false);
        assert!(!w.hostile(12, 4));
        assert!(w.hostile(12, 5));
    }

    /// `RemoveHostileGroup` (0x0064BB10) takes a held group out of the row (found at 0x0064BB1E, removed at 0x0064BB2C), so
    /// `SetGroupHostility`'s not-hostile set (0x0064C0DA) leaves the pair not hostile, asked either way round.
    #[test]
    fn remove_hostile_group_0x0064bb10_takes_a_held_group_out() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3])]);
        assert!(w.hostile(10, 3));
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
        w.set_hostile(20, 12, true);
        w.set_hostile(12, 20, false);
        assert!(!w.hostile(20, 12));
        assert!(!w.hostile(12, 20));
    }

    /// Only the index `FindGroupIndex` found is removed (0x0064BB2C): the row's other groups, before and after it, stay
    /// hostile to the row's group, and other rows are untouched.
    #[test]
    fn remove_hostile_group_0x0064bb10_leaves_the_rest_of_the_row() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 5, 7]), (20, vec![5])]);
        w.set_hostile(10, 5, false);
        assert!(!w.hostile(10, 5));
        assert!(w.hostile(10, 3));
        assert!(w.hostile(10, 7));
        assert!(w.hostile(20, 5));
    }

    /// A group the row does not hold answers -1 and the row is left as it was (0x0064BB23 to 0x0064BB3A): the pair stays
    /// not hostile and the row's held groups stay hostile.
    #[test]
    fn remove_hostile_group_0x0064bb10_leaves_the_row_for_a_group_it_does_not_hold() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 7])]);
        w.set_hostile(10, 5, false);
        assert!(!w.hostile(10, 5));
        assert!(w.hostile(10, 3));
        assert!(w.hostile(10, 7));
        w.set_hostile(30, 4, false);
        assert!(!w.hostile(30, 4));
        assert!(w.hostile(10, 3));
    }

    /// The pairs module_core's MODULE_LOAD sets hostile (GROUP_HOSTILE 1 to the player's 0 and to GROUP_FRIENDLY 2) are
    /// row entries like any other, so a not-hostile set takes them out.
    #[test]
    fn remove_hostile_group_0x0064bb10_takes_out_the_module_load_pairs() {
        let mut w = World::default();
        assert!(w.hostile(0, 1));
        assert!(w.hostile(1, 2));
        w.set_hostile(0, 1, false);
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 0));
        assert!(w.hostile(1, 2));
        w.set_hostile(2, 1, false);
        assert!(!w.hostile(1, 2));
        assert!(!w.hostile(2, 1));
    }

    /// Only the entry goes, not the row (RemoveAt at 0x0064BB2C), so `AddHostileGroup` (0x0064BC00) puts the group back:
    /// hostile, then not, then hostile again reads hostile.
    #[test]
    fn remove_hostile_group_0x0064bb10_lets_the_group_be_added_again() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3])]);
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        w.set_hostile(3, 10, true);
        assert!(w.hostile(10, 3));
        assert!(w.hostile(3, 10));
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(3, 10));
    }

    /// `AddHostileGroup` (0x0064BC00) lists the group whether it goes before a held one (InsertAt 0x0064BCEC) or after
    /// them all (push_back 0x0064BCFA): hostile, asked either way round.
    #[test]
    fn add_hostile_group_0x0064bc00_lists_the_group_before_or_after_the_rest() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![5])]);
        w.set_hostile(10, 3, true);
        w.set_hostile(7, 10, true);
        for lower in [3, 5, 7] {
            assert!(w.hostile(10, lower), "{lower} added");
            assert!(w.hostile(lower, 10), "{lower} added, asked the other way");
        }
    }

    /// A row with no list, or an empty one, gets a list and the group (0x0064BC2E, then push_back at 0x0064BCFA).
    #[test]
    fn add_hostile_group_0x0064bc00_starts_a_row_with_none() {
        let mut w = World::default();
        w.restore_hostility(&[(10, Vec::new())]);
        w.set_hostile(10, 3, true);
        assert!(w.hostile(10, 3));
        w.set_hostile(30, 20, true);
        assert!(w.hostile(20, 30));
        assert!(w.hostile(30, 20));
    }

    /// A group already listed is left as it is (the match at 0x0064BCB2 leaves at 0x0064BCDF): still hostile, and one
    /// `RemoveHostileGroup` (0x0064BB10) takes it out, no second copy left behind.
    #[test]
    fn add_hostile_group_0x0064bc00_adds_a_held_group_once() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 3])]);
        w.set_hostile(10, 3, true);
        w.set_hostile(3, 10, true);
        assert!(w.hostile(10, 3));
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
    }

    /// Each group goes to its sorted place (0x0064BCD8) whatever order a save lists them in (`HostilityRow::Load` 0x0064BD80)
    /// or scripts set them, so `FindGroupIndex`'s binary search (0x0064B5B0) finds every one.
    #[test]
    fn add_hostile_group_0x0064bc00_holds_groups_added_in_any_order() {
        let mut w = World::default();
        w.restore_hostility(&[(20, vec![9, 2, 15, 4, 11, 0])]);
        for lower in [0, 2, 4, 9, 11, 15] {
            assert!(w.hostile(20, lower), "{lower} loaded");
        }
        for lower in [8, 1, 6] {
            w.set_hostile(30, lower, true);
        }
        for lower in [1, 6, 8] {
            assert!(w.hostile(lower, 30), "{lower} set");
        }
        assert!(!w.hostile(30, 7));
    }

    /// Only the one entry is inserted: the row's other groups, other rows and module_core's MODULE_LOAD pairs (GROUP_HOSTILE
    /// 1 with 0 and with 2) are as they were.
    #[test]
    fn add_hostile_group_0x0064bc00_changes_nothing_else() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        assert!(w.hostile(0, 1));
        assert!(w.hostile(1, 2));
        assert!(!w.hostile(10, 4));
        assert!(!w.hostile(11, 3));
        w.restore_hostility(&[(10, vec![5]), (20, vec![5])]);
        w.set_hostile(10, 3, true);
        assert!(w.hostile(10, 5));
        assert!(w.hostile(20, 5));
        assert!(!w.hostile(20, 3));
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 2));
    }

    /// `HostilityRow::Load` (0x0064BD20) takes the row's group from 0x4043 (0x0064BD53) and adds every group of the list
    /// 0x4044 to it (`AddHostileGroup` at 0x0064BD80): each is hostile to the row's group, either way round.
    #[test]
    fn hostility_row_load_0x0064bd20_adds_every_listed_group_to_the_rows_group() {
        let mut w = World::default();
        w.restore_hostility(&[(12, vec![1, 4, 9])]);
        for lower in [1, 4, 9] {
            assert!(w.hostile(12, lower), "{lower} loaded");
            assert!(w.hostile(lower, 12), "{lower} loaded, asked the other way");
        }
        assert!(!w.hostile(12, 5));
    }

    /// A row without the list 0x4044, or with it empty, adds nothing (0x0064BD5F, the zero count at 0x0064BD71): its
    /// group is hostile to none.
    #[test]
    fn hostility_row_load_0x0064bd20_with_no_list_adds_nothing() {
        let mut w = World::default();
        w.restore_hostility(&[(12, Vec::new())]);
        for other in [0, 1, 2, 11, 13] {
            assert!(!w.hostile(12, other), "{other}");
        }
    }

    /// The list is added element by element in its order (0x0064BD73 to 0x0064BD8A), each by `AddHostileGroup`: out of
    /// order or repeated, every group is held once, so one not-hostile set takes a repeated one out.
    #[test]
    fn hostility_row_load_0x0064bd20_holds_an_unordered_list_with_repeats_once_each() {
        let mut w = World::default();
        w.restore_hostility(&[(12, vec![9, 4, 9, 1, 4])]);
        for lower in [1, 4, 9] {
            assert!(w.hostile(12, lower), "{lower} loaded");
        }
        w.set_hostile(12, 9, false);
        assert!(!w.hostile(12, 9));
        assert!(w.hostile(12, 4));
        assert!(w.hostile(12, 1));
    }

    /// Each saved row is loaded into its own new row (`GroupHostility::Load` 0x0064C310): what one row lists is hostile
    /// to its group alone, not to another row's.
    #[test]
    fn hostility_row_load_0x0064bd20_loads_each_row_on_its_own() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3]), (20, vec![5])]);
        assert!(w.hostile(10, 3));
        assert!(w.hostile(20, 5));
        assert!(!w.hostile(20, 3));
        assert!(!w.hostile(10, 5));
    }

    /// `AIMaster::ClearHostility` (0x0064BE80) frees and removes every row (0x0064BEA5 to 0x0064BEE7) and sizes the table to
    /// none (0x0064BEEE), as `GroupHostility::Load` does first: every pair set hostile before is not hostile, either way round.
    #[test]
    fn clear_hostility_0x0064be80_takes_out_every_row() {
        let mut w = World::default();
        w.set_hostile(18, 0, true);
        w.set_hostile(4, 18, true);
        w.set_hostile(10, 3, true);
        w.restore_hostility(&[]);
        for (a, b) in [(18, 0), (18, 4), (10, 3)] {
            assert!(!w.hostile(a, b), "{a} {b}");
            assert!(!w.hostile(b, a), "{b} {a}");
        }
    }

    /// The clear adds nothing back: the pairs a new matrix has hostile (GROUP_HOSTILE 1 to the player's 0 and to
    /// GROUP_FRIENDLY 2) are not hostile after it.
    #[test]
    fn clear_hostility_0x0064be80_leaves_the_new_matrix_pairs_not_hostile() {
        let mut w = World::default();
        assert!(w.hostile(0, 1));
        assert!(w.hostile(1, 2));
        w.restore_hostility(&[]);
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 0));
        assert!(!w.hostile(1, 2));
        assert!(!w.hostile(2, 1));
    }

    /// With no rows the loop does not run (0x0064BEA0) and the table stays empty: a clear of a cleared table holds no pair.
    #[test]
    fn clear_hostility_0x0064be80_of_an_empty_table_leaves_it_empty() {
        let mut w = World::default();
        w.restore_hostility(&[]);
        w.restore_hostility(&[]);
        for a in 0..12 {
            for b in 0..12 {
                assert!(!w.hostile(a, b), "{a} {b}");
            }
        }
    }

    /// After the clear the load's rows and a script's sets are filed as into a new table: what is added is hostile, and
    /// nothing held before the clear comes back.
    #[test]
    fn clear_hostility_0x0064be80_then_adds_into_the_emptied_table() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(20, 5, true);
        w.restore_hostility(&[(10, vec![7])]);
        assert!(w.hostile(10, 7));
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(20, 5));
        w.set_hostile(30, 4, true);
        assert!(w.hostile(4, 30));
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(0, 1));
    }

    /// `AIMaster::FindOrCreateHostilityRow` (0x0064BF00) makes a group with no row a new one, empty (HostilityRow's
    /// constructor 0x0064B570, the group stored at 0x0064BF58): a pair set and then set not hostile leaves the higher group's
    /// row, holding no group.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_makes_an_empty_row() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(10, 3, false);
        let rows = w.saved_hostility_rows();
        let row: Vec<_> = rows.iter().filter(|(g, _)| *g == 10).collect();
        assert_eq!(row.len(), 1);
        assert!(row[0].1.is_empty());
    }

    /// The rows are in ascending order of their group read as unsigned (JNC/JBE at 0x0064BFD6 and 0x0064BFDC, a new row pushed
    /// after the last at 0x0064C00A or inserted before the first greater at 0x0064C041), whatever order the groups were set
    /// in: a negative group's row comes after every other.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_keeps_the_rows_in_unsigned_order() {
        let mut w = World::default();
        w.set_hostile(30, 4, true);
        w.set_hostile(-5, -2, true);
        w.set_hostile(9, 7, true);
        w.set_hostile(20, 3, true);
        let groups: Vec<i32> = w.saved_hostility_rows().iter().map(|(g, _)| *g).collect();
        assert_eq!(groups, vec![0, 1, 2, 9, 20, 30, -2]);
    }

    /// A group that has a row keeps that one (found at 0x0064BFDC, the new one freed at 0x0064C01B): another pair set in it
    /// joins the groups the row holds, and no second row is made.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_returns_the_row_a_group_has() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(5, 10, true);
        w.set_hostile(10, 7, false);
        let rows = w.saved_hostility_rows();
        let row: Vec<_> = rows.iter().filter(|(g, _)| *g == 10).collect();
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].1, vec![3, 5]);
    }

    /// A row made in an emptied table (the push_back at 0x0064BF72) is its only row: after a clear and a set the save lists
    /// the set group's row and the rows it always writes (0, 1, 2), those holding nothing.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_makes_the_first_row_of_an_empty_table() {
        let mut w = World::default();
        w.set_hostile(18, 4, true);
        w.restore_hostility(&[]);
        w.set_hostile(12, 6, true);
        assert_eq!(
            w.saved_hostility_rows(),
            vec![(0, vec![]), (1, vec![]), (2, vec![]), (12, vec![6])]
        );
    }

    /// Its caller `ForScript_SetGroupHostility` (0x0064C060) asks for the row of the higher group of the pair, so a pair set
    /// either way round lands in that row and makes no row for the lower group.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_is_asked_for_the_higher_groups_row() {
        let mut w = World::default();
        w.set_hostile(3, 40, true);
        let rows = w.saved_hostility_rows();
        assert!(rows.contains(&(40, vec![3])));
        assert!(!rows.iter().any(|(g, _)| *g == 3));
    }

    /// `GroupHostility::Load` (0x0064C310) clears the matrix before the rows (`ClearHostility` at 0x0064C343): a pair set
    /// before the load is hostile after it only where a saved row lists it, the new matrix's (0, 1) and (1, 2) included.
    #[test]
    fn group_hostility_load_0x0064c310_clears_the_matrix_first() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(20, 5, true);
        w.restore_hostility(&[(20, vec![5])]);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
        assert!(w.hostile(20, 5));
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 2));
    }

    /// Each element of the list is a new row of its own (pushed at 0x0064C3AA): its listed lower groups are hostile to its
    /// group either way round, and to no other row's group.
    #[test]
    fn group_hostility_load_0x0064c310_makes_a_row_of_each_element() {
        let mut w = World::default();
        w.restore_hostility(&[(8, vec![2, 6]), (15, vec![0, 9])]);
        for (a, b) in [(8, 2), (8, 6), (15, 0), (15, 9)] {
            assert!(w.hostile(a, b), "{a} {b}");
            assert!(w.hostile(b, a), "{b} {a}");
        }
        assert!(!w.hostile(8, 9));
        assert!(!w.hostile(15, 6));
        let groups: Vec<i32> = w.saved_hostility_rows().iter().map(|(g, _)| *g).collect();
        assert!(groups.contains(&8) && groups.contains(&15));
    }

    /// A saved row holding no group is pushed like any other (0x0064C3AA), so the save written after the load has it again,
    /// holding nothing.
    #[test]
    fn group_hostility_load_0x0064c310_keeps_a_row_holding_no_group() {
        let mut w = World::default();
        w.restore_hostility(&[(9, vec![]), (14, vec![4])]);
        let rows = w.saved_hostility_rows();
        assert!(rows.contains(&(9, vec![])));
        assert!(rows.contains(&(14, vec![4])));
        for b in 0..9 {
            assert!(!w.hostile(9, b), "{b}");
        }
    }

    /// A list with no element (the loop skipped at 0x0064C357) leaves the cleared matrix: no pair hostile, and no row
    /// of the next save lists a group.
    #[test]
    fn group_hostility_load_0x0064c310_with_no_rows_leaves_the_matrix_empty() {
        let mut w = World::default();
        w.set_hostile(18, 4, true);
        w.restore_hostility(&[]);
        for a in 0..20 {
            for b in 0..20 {
                assert!(!w.hostile(a, b), "{a} {b}");
            }
        }
        assert!(w.saved_hostility_rows().iter().all(|(_, listed)| listed.is_empty()));
    }

    /// A game saved, loaded and saved again writes the same rows: the load makes the table the rows were saved from,
    /// rows holding no group included (a pair set and then set not hostile, `RemoveHostileGroup` 0x0064BB10).
    #[test]
    fn group_hostility_load_0x0064c310_reads_back_what_the_save_wrote() {
        let mut w = World::default();
        w.set_hostile(18, 0, true);
        w.set_hostile(4, 18, true);
        w.set_hostile(11, 6, true);
        w.set_hostile(11, 6, false);
        let rows = w.saved_hostility_rows();
        let mut loaded = World::default();
        loaded.restore_hostility(&rows);
        assert_eq!(loaded.saved_hostility_rows(), rows);
    }
}
