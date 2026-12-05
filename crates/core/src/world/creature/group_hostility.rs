//! `GroupHostility`: which groups are hostile to which, and its save.

use crate::world::World;

/// A pair of groups as the matrix keys it: the lower first, the groups compared unsigned as the exe compares them
/// (`IsCreatureHostileToGroup` 0x0064B9E0 and `ForScript_SetGroupHostility` 0x0064C060 take them as unsigned ints and
/// file a pair in the row of the higher), so a negative group, the -1 an object is made with, is above every other.
fn pair(a: i32, b: i32) -> (i32, i32) {
    if (a as u32) <= (b as u32) { (a, b) } else { (b, a) }
}

impl World {
    /// Whether two groups are hostile (`GetGroupHostility`, 0x0064B9A0: DAOLib
    /// dev/script_commands/reaction.md): as scripts set them; a group never to itself. The exe's
    /// matrix starts empty and module_core's MODULE_LOAD makes GROUP_HOSTILE (1) hostile to the
    /// player's (0) and to GROUP_FRIENDLY (2); those two pairs are hostile here until a script
    /// says otherwise, so a world with no module loaded has them too.
    pub fn hostile(&self, a: i32, b: i32) -> bool {
        let key = pair(a, b);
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
        // "Lower" is unsigned, as the rows are filed: the row of a negative group lists every group it is hostile to.
        ids.iter()
            .map(|&a| {
                let mut lower: Vec<i32> = self
                    .hostile
                    .keys()
                    .flat_map(|&(x, y)| [x, y])
                    .chain([0, 1, 2])
                    .filter(|&b| (b as u32) < (a as u32) && self.hostile(a, b))
                    .collect();
                lower.sort_unstable_by_key(|&g| g as u32);
                lower.dedup();
                (a, lower)
            })
            .collect()
    }

    /// Sets two groups hostile or not (`SetGroupHostility`); a group with itself is left be. The exe keeps a sorted row of the
    /// lower groups per group: `HostilityRow::FindGroupIndex` 0x0064B5B0 is a binary search of it and `RemoveHostileGroup`
    /// 0x0064BB10 (a not-hostile set, 0x0064C0DA) takes a group out; the map's insert of `false` and `true` is the same answer.
    pub fn set_hostile(&mut self, a: i32, b: i32, hostile: bool) {
        if a != b {
            self.hostile.insert(pair(a, b), hostile);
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
            for &lower in listed.iter().filter(|&&l| (l as u32) < (*group as u32)) {
                self.hostile.insert((lower, *group), true);
            }
        }
    }
}
