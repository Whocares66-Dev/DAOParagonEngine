//! `GroupHostility`: which groups are hostile to which, and its save. The exe keeps a table of rows sorted by group,
//! each row a group and the sorted list of the groups it is hostile to (`HostilityRow`, its +0 the group and +4 the
//! list): a pair is filed in the row of its higher group, the groups compared unsigned, so a negative group, the -1 an
//! object is made with, is above every other.

use crate::game::combat::perception;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::collections::{BTreeMap, BTreeSet};

/// script.ldf's GROUP_PC, GROUP_HOSTILE and GROUP_FRIENDLY: the pairs module_core's MODULE_LOAD makes hostile.
const GROUP_PC: u32 = 0;
const GROUP_HOSTILE: u32 = 1;
const GROUP_FRIENDLY: u32 = 2;

/// The group table (`AIMaster`'s `GroupHostility`, its rows at +0): each row by its group, the rows and each row's list
/// in ascending order of the groups as unsigned (`FindOrCreateHostilityRow` 0x0064BF00 files a row by a binary search,
/// `HostilityRow::AddHostileGroup` 0x0064BC00 a group by its place in the sorted list, a group held already left).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct GroupHostility {
    rows: BTreeMap<u32, BTreeSet<u32>>,
}

impl Default for GroupHostility {
    /// The table as a new game holds it once module_core's MODULE_LOAD has run: the constructor's row of group 0, empty
    /// (`GroupHostility::GroupHostility` 0x0064BDE0), and the two pairs the script sets through
    /// `ForScript_SetGroupHostility` (0x0064C060), GROUP_HOSTILE hostile to the player's group and to GROUP_FRIENDLY,
    /// each in GROUP_HOSTILE's or GROUP_FRIENDLY's row. The world is made with it, so a world no module script has run
    /// in (a test's) answers as a new game; the script's own sets then find the pairs held and change nothing, and a
    /// save's load replaces the whole table.
    fn default() -> Self {
        let mut table = Self {
            rows: BTreeMap::from([(GROUP_PC, BTreeSet::new())]),
        };
        table.set(GROUP_HOSTILE, GROUP_PC, 1);
        table.set(GROUP_FRIENDLY, GROUP_HOSTILE, 1);
        table
    }
}

impl GroupHostility {
    /// `GroupHostility::ForScript_GetGroupHostility` (0x0064B9A0), which `IsCreatureHostileToGroup` (0x0064B9E0) and
    /// `IsCreatureHostile` (0x0064B900) ask the same way: two different groups are hostile where the row of the higher
    /// (`FindHostilityRow` 0x0064B830) holds the lower (`HostilityRow::IsHostileTo` 0x0064B810); a group with no row is
    /// hostile to none of the lower, and a group is never hostile to itself.
    pub fn hostile(&self, a: u32, b: u32) -> bool {
        a != b && self.rows.get(&a.max(b)).is_some_and(|row| row.contains(&a.min(b)))
    }

    /// `GroupHostility::ForScript_SetGroupHostility` (0x0064C060): nothing for a group with itself, nor where `value`
    /// is the hostility held (the raw int against GetGroupHostility's 0 or 1, 0x0064C085); else the higher group's row,
    /// made where there is none (`FindOrCreateHostilityRow` 0x0064BF00), takes the lower for a value of 1
    /// (`AddHostileGroup` 0x0064BC00) and lets it go for any other (`RemoveHostileGroup` 0x0064BB10), the row kept
    /// however empty. True where it went past those tests, as the exe then refreshes perception for the two groups
    /// (`RefreshPerceptionForGroupChange` 0x0064B750).
    fn set(&mut self, a: u32, b: u32, value: i32) -> bool {
        if a == b || i32::from(self.hostile(a, b)) == value {
            return false;
        }
        let row = self.rows.entry(a.max(b)).or_default();
        if value == 1 {
            row.insert(a.min(b));
        } else {
            row.remove(&a.min(b));
        }
        true
    }
}

impl World {
    /// Whether two groups are hostile ([`GroupHostility::hostile`], `GetGroupHostility` 0x0064B9A0).
    pub fn hostile(&self, a: i32, b: i32) -> bool {
        self.group_hostility().hostile(a as u32, b as u32)
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) and `CCObject::ForScript_SetGroupId` (0x00699FF0).
    /// Only a creature changing groups refreshes its cached hostility and perception (0x006B8466).
    pub fn set_group_id(&mut self, id: u32, group: i32) {
        let Some(object) = self.object(id) else { return };
        let creature = object.kind == ObjectType::Creature;
        let Some(standing) = self.standing_mut(id) else { return };
        let old = standing.allegiance.group;
        if old == group {
            return;
        }
        standing.allegiance.group = group;
        if creature {
            perception::group_changed(self, id, old);
        }
    }

    /// Refresh perception on every accepted write (0x0064C0E3), including a raw value other than 0 or 1.
    pub fn set_group_hostility(&mut self, a: i32, b: i32, value: i32) -> bool {
        let changed = self.group_hostility_mut().set(a as u32, b as u32, value);
        if changed {
            perception::group_hostility_changed(self, a, b);
        }
        changed
    }

    /// The table as the save keeps it (SavegameGroupList, `GroupHostility::SaveHostility`, its template `Save`
    /// 0x0064C260): every row in the table's order, each written whole by `HostilityRow::Save` (0x0064B690: the group
    /// as 0x4043, every group of its list as the list 0x4044, an empty row too), here in the model the writers lay over
    /// their format. A row a load gave a group not below its own keeps it and writes it.
    pub fn saved_hostility_rows(&self) -> Vec<(i32, Vec<i32>)> {
        self.group_hostility()
            .rows
            .iter()
            .map(|(&group, row)| (group as i32, row.iter().map(|&g| g as i32).collect()))
            .collect()
    }

    /// The table a save keeps made again (`GroupHostility::Load` 0x0064C310): every row let go (`ClearHostility`
    /// 0x0064BE80, group 0's too), then a row for each saved one, its group raw from 0x4043 and each element of the
    /// list 0x4044 added by `HostilityRow::AddHostileGroup` (0x0064BC00, from `HostilityRow::Load` 0x0064BD20), sorted
    /// and once, whatever its group: a row holding nothing is kept, and one listing a group not below its own keeps
    /// that group, which no hostility test asks of it. The exe pushes each row at the end (0x0064C3AA), in the save's
    /// order, which its writer made ascending; two saved rows of one group are one row here.
    pub fn restore_hostility(&mut self, rows: &[(i32, Vec<i32>)]) {
        self.group_hostility_mut().rows.clear();
        for (group, listed) in rows {
            let row = self.group_hostility_mut().rows.entry(*group as u32).or_default();
            row.extend(listed.iter().map(|&g| g as u32));
        }
    }
}
