//! An area's own indexes as rules on plain data (the exe's CCArea and WorldDatabase): the X-sorted object list that spatial queries
//! walk, the team maps, the door pairs between rooms, the importance filter, and a world database's id pool. The host keeps the
//! objects; these take what they need to read of them (an object's X, whether an id still names one) as closures.

use crate::math::Vec3;
use std::collections::HashMap;

/// The first index whose object's X is not below `x` (`CCArea::FindObjectIndexByX` 0x0067CD00): a binary search over the list
/// at +0x690 between 0 and the last index, both inclusive, probing the middle `(lo + hi) / 2`. An object the probe finds missing
/// from the world (`GetCCObjectById` 0x0067AE90 null, 0x0067CD70) ends it with none. An `x` at or below the probed X keeps
/// that index as the upper end; an `x` above it, or one unordered with it (`TEST AH,0x41` / `JP` at 0x0067CD80), moves past
/// it. `None` when the list is empty, or when every object is below `x` (the last one is compared, 0x0067CD34, and passed).
pub fn find_index_by_x(ids: &[u32], x: f32, x_of: impl Fn(u32) -> Option<f32>) -> Option<usize> {
    let last = ids.len().checked_sub(1)?; // an empty list: the upper end -1 is below 0, and lo != hi (0x0067CD92)
    let (mut lo, mut hi) = (0usize, last);
    loop {
        if lo >= hi && lo != last {
            return (lo == hi).then_some(lo); // 0x0067CD92
        }
        let mid = (lo + hi) / 2;
        let ox = x_of(ids[mid])?;
        if x <= ox {
            if mid == hi {
                return Some(mid); // 0x0067CDB3
            }
            hi = mid;
        } else {
            lo = mid + 1; // 0x0067CD8D
        }
    }
}

/// An object whose X changed put back in order (`CCArea::ResortObjectByX` 0x0067F660): it moves one step at a time toward its place,
/// and stops at an object the world no longer has (`GetCCObjectById` 0x0067AE90 null, 0x0067F74C and 0x0067F887). The first
/// neighbour picks the side, and only one side is walked: where there is a next object and it is missing or its X is below the
/// object's (0x0067F6FB to 0x0067F70C), the object goes right while the next one's X is below its own (0x0067F75C to 0x0067F763),
/// and so a missing next one leaves it where it is; else it goes left while the previous one's X is above its own (0x0067F810 to
/// 0x0067F89E). An equal X is never passed. Nothing if the id is not in the list (`VectorIndexOf` 0x0063C4B0, 0x0067F6AC).
pub fn resort_by_x(ids: &mut [u32], id: u32, x_of: impl Fn(u32) -> Option<f32>) {
    let Some(mut at) = ids.iter().position(|&i| i == id) else {
        return;
    };
    let Some(x) = x_of(id) else { return };
    let rightward = ids
        .get(at + 1)
        .is_some_and(|&next| x_of(next).is_none_or(|next| x > next));
    if rightward {
        while at + 1 < ids.len() {
            match x_of(ids[at + 1]) {
                Some(next) if x > next => {
                    ids.swap(at, at + 1);
                    at += 1;
                }
                _ => break,
            }
        }
        return;
    }
    while at > 0 {
        match x_of(ids[at - 1]) {
            Some(prev) if prev > x => {
                ids.swap(at, at - 1);
                at -= 1;
            }
            _ => break,
        }
    }
}

/// What a nearest-objects query reads of an object.
#[derive(Clone, Copy, Debug)]
pub struct Spatial {
    /// The object's type number (+0x14), 1-based: the mask has bit `type - 1`.
    pub kind: u8,
    pub pos: Vec3,
}

/// The objects of the kinds in `mask` nearest `at`, nearest first (`CCArea::GetNearestObjectsToLocation` 0x00684DD0, read whole):
/// from the index where `at`'s X falls (`FindObjectIndexByX` 0x0067CD00; none gives nothing), the X-sorted list is walked by an
/// offset from it that goes 1, -1, -2, 2, 3, -3, -4, 4 ... (0x006850A0-0x006850CA: it flips side while the offset's parity is the
/// side's, else steps outward; once a side has ended it only steps outward on the other), the index itself never visited. An
/// offset below the list's start ends the left side and goes to the same offset to the right (0x00684ED9), one past its end ends
/// the right side and goes to the same to the left (0x00684F01); an object already in the result is skipped (`VectorContains`
/// on it, 0x00684F33), one that does not exist or is not of a wanted kind (bit `kind - 1` of the mask) is stepped
/// past. Of a wanted object, once `count` are held and its X offset squared is above the `count`th's squared distance, its
/// side ends (the object is still inserted, so more than `count` can come back), and it is inserted by its squared distance in
/// three axes, after those at the same distance.
pub fn nearest_objects(
    sorted: &[u32],
    at: Vec3,
    mask: u32,
    count: usize,
    info: impl Fn(u32) -> Option<Spatial>,
    x_of: impl Fn(u32) -> Option<f32>,
) -> Vec<u32> {
    let Some(start) = find_index_by_x(sorted, at.x, x_of) else {
        return Vec::new();
    };
    let wanted = |id: u32| {
        info(id)
            .filter(|s| mask & (1u32 << ((s.kind as u32).wrapping_sub(1) % u32::BITS)) != 0)
            .map(|s| s.pos)
    };
    walk_nearest(sorted, start, at, count, Vec::new(), wanted)
        .into_iter()
        .map(|(_, id)| id)
        .collect()
}

/// The outward walk of `GetNearestObjectsToLocation` (0x00684DD0, 0x006850A0-0x006850CA) and `GetNearestObjects` (0x006849C0,
/// 0x00684D71-0x00684DA3), one code: from `start` in the X-sorted list (the index itself never visited) by an offset that goes 1,
/// -1, -2, 2, 3, -3, -4, 4 ... (it flips side while the offset's parity is the side's, else steps outward; once a side has ended
/// it only steps outward on the other). An offset below the list's start ends the left side and goes to the same offset to the
/// right (0x00684ED9, 0x00684B8F), one past its end ends the right side and goes to the same to the left (0x00684F01,
/// 0x00684BB7). An id already in `held` is skipped (0x00684F33), one `wanted` gives nothing for is stepped past. Of a wanted
/// object, at `wanted`'s position, once `count` are held and its X offset squared is above the `count`th's squared distance, its
/// side ends (0x00684CAD; the object is still inserted, so more than `count` can come back), and it is inserted by its squared
/// distance in three axes, after those at the same distance (0x00684D2F). `held` is what the result begins with (the source
/// itself at distance 0, for `GetNearestObjects` with include-self); the result is (squared distance, id), nearest first.
pub fn walk_nearest(
    sorted: &[u32],
    start: usize,
    at: Vec3,
    count: usize,
    mut out: Vec<(f32, u32)>,
    wanted: impl Fn(u32) -> Option<Vec3>,
) -> Vec<(f32, u32)> {
    let (mut left_done, mut right_done) = (false, false);
    let mut offset: i64 = 1;
    while !(left_done && right_done) {
        let index = offset + start as i64;
        if index < 0 {
            offset = offset.abs(); // 0x00684ED9
            left_done = true;
            continue;
        }
        if index >= sorted.len() as i64 {
            offset = -offset.abs(); // 0x00684F01
            right_done = true;
            continue;
        }
        let id = sorted[index as usize];
        let mut next = offset;
        if !out.iter().any(|&(_, o)| o == id)
            && let Some(pos) = wanted(id)
        {
            let Vec3 { x: ax, y: ay, z: az } = at;
            let Vec3 { x: px, y: py, z: pz } = pos;
            let (dx, dy, dz) = (px - ax, py - ay, pz - az);
            let d = dx * dx + dy * dy + dz * dz;
            if out.len() >= count && count > 0 && f64::from(out[count - 1].0) < f64::from(dx) * f64::from(dx) {
                if offset < 1 {
                    left_done = true;
                    next = offset.abs();
                } else {
                    right_done = true;
                    next = -offset.abs();
                }
            }
            let place = out.iter().position(|&(e, _)| e > d).unwrap_or(out.len());
            out.insert(place, (d, id));
        }
        // 0x00685090-0x006850CA: outward on the same side when the offset's parity differs from its side or a side has ended,
        // else the other side at the same distance.
        let side_positive = next > 0;
        let odd = next.abs() & 1 == 1;
        offset = if odd != side_positive || left_done || right_done {
            next + next.signum()
        } else {
            -next
        };
    }
    out
}

/// Whether an object of `importance` (0 or 1) passes an area's filter (`CCArea::ImportanceFilterMatches` 0x0067A170): an area at
/// importance 1 takes both in mode 0 and only importance 1 in mode 1; an area at 0 takes only importance 0, in mode 0; any other
/// importance or mode matches nothing.
pub fn importance_filter_matches(importance: i32, area_min_importance: i32, mode: i32) -> bool {
    if importance != 0 && importance != 1 {
        return false;
    }
    match (area_min_importance, mode) {
        (1, 0) => true,
        (1, 1) => importance == 1,
        (0, 0) => importance == 0,
        _ => false,
    }
}

/// The area object's state key for its minimum creature importance (`CCArea` +0x23C, saved as `AreaMinImportance`, field 0x3E94).
pub const AREA_MIN_IMPORTANCE: &str = "area_min_importance";

/// A creature's state key for its own importance (`CCCreature` +0xCF8): read from its struct by `CCCreature::ReadFields`
/// (0x006C06F0, the store at 0x006C076A, the current value the default) and by the save's `LoadFromStruct` (0x006BE980, field
/// 0x3F87 at 0x006BEA00), and written back as 0x3F87 by `CCCreature::SaveToStruct` (0x006B2470, 0x006B24CB). Absent is 0.
pub const CREATURE_IMPORTANCE: &str = "importance";

/// Which creatures an area takes from its file and from a save (`CCArea::ReadCreatureList` 0x00683820): the area's minimum
/// importance (+0x23C) is 1 when the graphics detail (`VideoOptions.GraphicsDetailLevel`, client options +0x4F0, read at the
/// function's head) is 2 or more, else 0, and a creature of importance 1 is one the higher details add, such as the Korcari Wilds'
/// squirrels (an area at 0 takes only importance 0). +0x4F0 is GraphicsDetailLevel: `CClientOptions::CClientOptions`
/// (0x005E7DD0) registers it there at 0x005EBDEC under the name at 0x00B0105C, default 3 (0x005EBE00); the difficulty is +0x68
/// (0x005E8836, the name at 0x00B01458). #438.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureSelection {
    /// The filter of the creatures a save keeps, as (area minimum, mode) for [`importance_filter_matches`]; none where the save
    /// holds no creature list. A saved creature with no importance of its own passes.
    pub saved: Option<(i32, i32)>,
    /// The filter of the creatures the area's file adds (those with an importance: one without is not made); none where the file
    /// is not read.
    pub file: Option<(i32, i32)>,
    /// The area's minimum importance afterwards (+0x23C, which a save writes as `AreaMinImportance`, 16020).
    pub area_min: i32,
}

impl CreatureSelection {
    /// The rule for an area loaded at the graphics detail `detail`; `saved` is the save's area, if the area comes from one:
    /// the save's `AreaMinImportance` (none where the field is missing or unset). A new area (no save) reads its file with the area's
    /// minimum; a save made with no minimum, or at -1, keeps every creature it holds and reads no file; one made at 1 keeps what the
    /// area's minimum lets by and reads no file; one made at 0 (importance 0 only) keeps those, and where the detail is now one
    /// that adds creatures (1) reads the file for the importance-1 creatures it lacks. Any other value keeps nothing and reads the
    /// file as a new area does.
    pub fn of(detail: i32, saved: Option<Option<i32>>) -> Self {
        // ReadCreatureList 0x00683820: +0x23C is 0 below detail 2, else 1.
        let min = i32::from(detail >= 2);
        let new_area = Self {
            saved: None,
            file: Some((min, 0)),
            area_min: min,
        };
        let Some(marker) = saved else { return new_area };
        match marker {
            None | Some(-1) => Self {
                saved: Some((1, 0)),
                file: None,
                area_min: -1,
            },
            Some(1) => Self {
                saved: Some((min, 0)),
                file: None,
                area_min: min,
            },
            Some(0) => Self {
                saved: Some((0, 0)),
                file: (min == 1).then_some((1, 1)),
                area_min: min,
            },
            Some(_) => Self {
                saved: Some((-1, -1)),
                ..new_area
            },
        }
    }

    /// Whether a saved creature is kept (a creature with no importance field always is: 0x00683A24 `CMP EAX,-0x1` on the
    /// read's default, `JZ 0x00683a41` past the filter).
    ///
    /// Left: a field that holds -1 itself, which the exe cannot tell from a missing one. No save holds it: a creature's
    /// importance is 0 from `CCCreature::CCCreature` (0x006B9ED0, the store at 0x006BA73D) or its file's 0 or 1, and
    /// `CCCreature::SaveToStruct` (0x006B2470) writes that.
    pub fn keeps_saved(&self, importance: Option<i32>) -> bool {
        match (self.saved, importance) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some((min, mode)), Some(i)) => importance_filter_matches(i, min, mode),
        }
    }

    /// Whether a creature of the area's file is made (one with no importance field is not).
    pub fn makes_from_file(&self, importance: Option<i32>) -> bool {
        match (self.file, importance) {
            (Some((min, mode)), Some(i)) => importance_filter_matches(i, min, mode),
            _ => false,
        }
    }

    /// The area's creatures in the order `CCArea::ReadCreatureList` (0x00683820) adds them to its list (+0x250): the save's it
    /// keeps, in the save's order (its loop at 0x006839B0), then the file's it makes, in the file's (its loop at 0x00683B30,
    /// after). `importance` gives a creature's Importance, none where it has no field.
    pub fn choose<T>(
        &self,
        saved: impl IntoIterator<Item = T>,
        file: impl IntoIterator<Item = T>,
        importance: impl Fn(&T) -> Option<i32>,
    ) -> Vec<T> {
        let kept = saved.into_iter().filter(|c| self.keeps_saved(importance(c)));
        let made = file.into_iter().filter(|c| self.makes_from_file(importance(c)));
        kept.chain(made).collect()
    }
}

/// Whether a saved creature of `id` is made as its area loads (`CCArea::ReadCreatureList` 0x00683820: 0x006839FC
/// `CALL 0x005d58c0`, GetCreatureById, then 0x00683A03 `JNZ 0x00683ad4` past the creature): not where the world already holds
/// it (a party member, made before the areas).
///
/// Left: the function's second check, `CCParty::IsInPartyPool` at 0x00683AB7, which keeps a loaded creature of the party's
/// pool off the area's list. A pool member is made with the party, before the areas, so this check has already passed it by.
pub fn saved_creature_is_made(world: &crate::world::World, id: u32) -> bool {
    world.get(id).is_none()
}

/// An area's team maps, one per object type: a team number to the objects on it (`CCArea::GetTeamMapForType` 0x006863C0,
/// `AddObjectToTeam` 0x00687980, `RemoveObjectFromTeam` 0x00687A50). Team -1 is none and is never kept.
#[derive(Default, Debug)]
pub struct TeamMaps {
    teams: HashMap<(u8, i32), Vec<u32>>,
}

impl TeamMaps {
    pub fn add(&mut self, kind: u8, team: i32, id: u32) {
        if team != -1 {
            self.teams.entry((kind, team)).or_default().push(id);
        }
    }

    /// `CCArea::RemoveObjectFromTeam` (0x00687A50): team -1 is none and nothing is done (0x00687A55); else every entry of the
    /// object on its type's team goes (`VectorRemoveValue` 0x004E9640, a `std::remove` and erase), and a team left empty is
    /// dropped (0x00687A9D, 0x00680DE0). A team the map lacks is left as it is (0x00687A7A).
    pub fn remove(&mut self, kind: u8, team: i32, id: u32) {
        if team == -1 {
            return;
        }
        if let Some(list) = self.teams.get_mut(&(kind, team)) {
            list.retain(|&o| o != id);
            if list.is_empty() {
                self.teams.remove(&(kind, team));
            }
        }
    }

    pub fn members(&self, kind: u8, team: i32) -> &[u32] {
        self.teams.get(&(kind, team)).map_or(&[], Vec::as_slice)
    }
}

/// One of a world database's id pools (`WorldDatabase::TakeNextId` 0x004D5DC0; the pool is `IdPool`, saved by 0x004D5A20 (its fields declared by 0x004D64C0) and
/// loaded by 0x004D5CD0): ids run from `base` up to `limit`; after the limit the pool has wrapped, and from then on each id is
/// looked up and the next free one taken, none (-1) after a full circle.
#[derive(Clone, Copy, Debug)]
pub struct IdPool {
    pub base: u32,
    pub limit: u32,
    pub cursor: u32,
    pub wrapped: bool,
}

impl IdPool {
    pub fn new(base: u32, limit: u32) -> Self {
        Self {
            base,
            limit,
            cursor: base.wrapping_sub(1),
            wrapped: false,
        }
    }

    pub fn take_next(&mut self, taken: impl Fn(u32) -> bool) -> Option<u32> {
        self.cursor = self.cursor.wrapping_add(1);
        if self.limit <= self.cursor {
            self.wrapped = true;
            self.cursor = self.base.wrapping_sub(1);
        }
        if !self.wrapped {
            return Some(self.cursor);
        }
        let start = self.cursor;
        let mut id = start;
        while taken(id) {
            id = id.wrapping_add(1);
            if id == u32::MAX {
                id = self.base.wrapping_sub(1);
            }
            if id == start {
                return None;
            }
            self.cursor = id;
        }
        Some(id)
    }

    /// An id asked for (`WorldDatabase::TakeId` 0x004D5E60): refused when the world already has an object under it (checked
    /// while the id is not above the cursor or the pool has wrapped, the only times one can be there), else granted, the
    /// cursor moved up to it when it is beyond.
    pub fn take_id(&mut self, id: u32, exists: impl Fn(u32) -> bool) -> bool {
        if (id <= self.cursor || self.wrapped) && exists(id) {
            return false;
        }
        if self.cursor < id {
            self.cursor = id;
        }
        true
    }

    /// A save's cursor put back (`IdPool::Load` 0x004D5CD0): kept only when it lies in the pool's range.
    pub fn load(&mut self, saved: u32) {
        if self.base <= saved && saved < self.limit {
            self.cursor = saved;
        }
    }
}

/// The world database's three id pools (`WorldDatabase::CreateIdPools` 0x004D59A0: 1 to 0x3FFFFFFF, 0x40000000 to 0x7FFFFFFF and
/// 0x80000000 to 0xFFFFFFFE), which an object takes its id from.
#[derive(Clone, Copy, Debug)]
pub struct WorldIds {
    pools: [IdPool; 3],
}

impl Default for WorldIds {
    fn default() -> Self {
        Self {
            pools: [
                IdPool::new(1, 0x3FFF_FFFF),
                IdPool::new(0x4000_0000, 0x7FFF_FFFF),
                IdPool::new(0x8000_0000, 0xFFFF_FFFE),
            ],
        }
    }
}

impl WorldIds {
    /// The pool an id asked for belongs to (`WorldDatabase::AddObjectWithId` 0x004D6610): the first's range, else the third's,
    /// else the second.
    pub fn pool_of(&self, id: u32) -> usize {
        let within = |p: &IdPool| p.base <= id && id <= p.limit;
        if within(&self.pools[0]) {
            0
        } else if within(&self.pools[2]) {
            2
        } else {
            1
        }
    }

    /// The id a new object is given (`AddObjectWithId`, `AddObject` 0x004D6760): the one asked for when its pool grants it
    /// (`TakeId`), else the pool's next free one (`TakeNextId` 0x004D5DC0); an unasked one takes the first pool's next. `None`
    /// when the pool is full (the exe's -1). An id of -1 ([`crate::vm::value::OBJECT_INVALID`]) is none asked for
    /// (`CMP EAX, -0x1` at 0x004D6626), as `AddObject` passes its caller's id through to `AddObjectWithId` unchanged.
    pub fn take(&mut self, asked: Option<u32>, exists: impl Fn(u32) -> bool) -> Option<u32> {
        let asked = asked.filter(|&id| id != crate::scripting::value::OBJECT_INVALID);
        let pool = match asked {
            Some(id) => {
                let pool = self.pool_of(id);
                if self.pools[pool].take_id(id, &exists) {
                    return Some(id);
                }
                pool
            }
            None => 0,
        };
        self.pools[pool].take_next(exists)
    }

    /// An id that exists already, made known to its pool (what `take` does for one asked for, with the world's check left out).
    pub fn reserve(&mut self, id: u32) {
        let pool = self.pool_of(id);
        self.pools[pool].take_id(id, |_| false);
    }

    /// A save's pool put back (`WorldDatabase::ReadFromSave` 0x004D5D00: the entry's pool number 0 to 2, its cursor
    /// `IdPool::Load`); another pool number is ignored.
    pub fn load(&mut self, pool: u32, saved: u32) {
        if let Some(p) = self.pools.get_mut(pool as usize) {
            p.load(saved);
        }
    }

    /// The cursors a save writes (`WriteToSave` 0x004D5AD0, `IdPool::Save` 0x004D5A20): the pools in order 0, 1, 2.
    pub fn cursors(&self) -> [u32; 3] {
        self.pools.map(|p| p.cursor)
    }

    /// The save's id pool list (`WorldDatabase::WriteToSave` 0x004D5AD0): the list (0x4074) sized to three entries, each a
    /// pool's number (0x4075) and its cursor (0x4076) as `IdPool::Save` (0x004D5A20) writes them, in
    /// [`SAVE_POOL_ORDER`].
    pub fn write_to_save(&self) -> [(u32, u32); 3] {
        SAVE_POOL_ORDER.map(|pool| (pool, self.pools[pool as usize].cursor))
    }
}

/// The pool numbers in the order `WorldDatabase::WriteToSave` (0x004D5AD0) writes the list's entries: entry 0 is pool 1
/// (the database's +0x34, `PUSH 0x1` at 0x004D5B1B), entry 1 is pool 0 (+0x30, `PUSH 0x0` at 0x004D5B40) and entry 2 is
/// pool 2 (+0x38, `PUSH 0x2` at 0x004D5B73).
pub const SAVE_POOL_ORDER: [u32; 3] = [1, 0, 2];

#[cfg(test)]
mod tests {
    use super::*;

    fn xs(table: &[(u32, f32)]) -> impl Fn(u32) -> Option<f32> + '_ {
        move |id| table.iter().find(|(i, _)| *i == id).map(|(_, x)| *x)
    }

    /// 0x0067CD7C..0x0067CD89: an X equal to `x` holds the upper end, so of several at `x` the first listed is found.
    #[test]
    fn find_object_index_by_x_0x0067cd00_finds_the_first_of_equal_x() {
        let table = [(1, 0.0), (2, 2.0), (3, 2.0), (4, 2.0), (5, 3.0)];
        let ids = [1, 2, 3, 4, 5];
        assert_eq!(find_index_by_x(&ids, 2.0, xs(&table)), Some(1));
        assert_eq!(find_index_by_x(&ids, 3.0, xs(&table)), Some(4));
    }

    /// An `x` below every X answers the start; one between two X answers the greater one's index.
    #[test]
    fn find_object_index_by_x_0x0067cd00_answers_the_first_not_below() {
        let table = [(1, 0.0), (2, 1.0), (3, 2.0), (4, 3.0)];
        let ids = [1, 2, 3, 4];
        assert_eq!(find_index_by_x(&ids, -5.0, xs(&table)), Some(0));
        assert_eq!(find_index_by_x(&ids, 1.5, xs(&table)), Some(2));
        assert_eq!(find_index_by_x(&ids, 2.5, xs(&table)), Some(3));
    }

    /// 0x0067CD92: every X below `x` answers none, not the list's length.
    #[test]
    fn find_object_index_by_x_0x0067cd00_every_x_below_answers_none() {
        let table = [(1, 0.0), (2, 1.0), (3, 2.0)];
        assert_eq!(find_index_by_x(&[1, 2, 3], 2.5, xs(&table)), None);
    }

    /// An empty list (count 0, upper end -1) answers none.
    #[test]
    fn find_object_index_by_x_0x0067cd00_an_empty_list_answers_none() {
        assert_eq!(find_index_by_x(&[], 0.0, xs(&[])), None);
    }

    /// `GetCCObjectById` null at 0x0067CD70: a missing object the search probes ends it with none, even where the answer
    /// lies elsewhere; one it never probes changes nothing. The first probe is (0 + last) / 2.
    #[test]
    fn find_object_index_by_x_0x0067cd00_a_probed_missing_object_answers_none() {
        let table = [(1, 0.0), (3, 2.0)];
        assert_eq!(find_index_by_x(&[1, 2, 3], -1.0, xs(&table)), None);
        // Of two, the first probe is index 0: the missing second is never reached.
        assert_eq!(find_index_by_x(&[1, 2], -1.0, xs(&table)), Some(0));
    }

    /// 0x0067CD34: a one-object list compares its object: index 0 where its X is not below `x`, none where it is.
    #[test]
    fn find_object_index_by_x_0x0067cd00_compares_a_lone_object() {
        let table = [(1, 1.0)];
        assert_eq!(find_index_by_x(&[1], 1.0, xs(&table)), Some(0));
        assert_eq!(find_index_by_x(&[1], 0.5, xs(&table)), Some(0));
        assert_eq!(find_index_by_x(&[1], 1.5, xs(&table)), None);
    }

    // The X-sorted list is what spatial queries binary-search: resorting one moved object keeps it sorted.
    #[test]
    fn resort_restores_order_and_search_finds_first_not_below() {
        let mut table = vec![(1, 0.0), (2, 1.0), (3, 2.0), (4, 3.0)];
        let mut ids = vec![1, 2, 3, 4];
        table[0].1 = 2.5;
        resort_by_x(&mut ids, 1, xs(&table));
        assert_eq!(ids, vec![2, 3, 1, 4]);
        table[3].1 = -1.0;
        resort_by_x(&mut ids, 4, xs(&table));
        assert_eq!(ids, vec![4, 2, 3, 1]);
        assert_eq!(find_index_by_x(&ids, 1.0, xs(&table)), Some(1));
        assert_eq!(find_index_by_x(&ids, 9.0, xs(&table)), None);
        assert_eq!(find_index_by_x(&[], 0.0, xs(&table)), None);
    }

    /// 0x0067F75C-0x0067F7F9: an object whose x grew moves right past each next one whose x is below its own, one swap at a
    /// time, the others keeping their order.
    #[test]
    fn resort_object_by_x_0x0067f660_moves_right_past_smaller_x() {
        let table = [(1, 5.0), (2, 1.0), (3, 2.0), (4, 3.0), (5, 6.0)];
        let mut ids = vec![1, 2, 3, 4, 5];
        resort_by_x(&mut ids, 1, xs(&table));
        assert_eq!(ids, [2, 3, 4, 1, 5]);
    }

    /// 0x0067F893-0x0067F943: an object whose x shrank moves left past each previous one whose x is above its own.
    #[test]
    fn resort_object_by_x_0x0067f660_moves_left_past_greater_x() {
        let table = [(1, 0.0), (2, 2.0), (3, 3.0), (4, 4.0), (5, 1.0)];
        let mut ids = vec![1, 2, 3, 4, 5];
        resort_by_x(&mut ids, 5, xs(&table));
        assert_eq!(ids, [1, 5, 2, 3, 4]);
    }

    /// The strict compares at 0x0067F763 and 0x0067F89E: an equal x is not passed, so the object stays on the side it came from.
    #[test]
    fn resort_object_by_x_0x0067f660_never_passes_an_equal_x() {
        let table = [(1, 3.0), (2, 1.0), (3, 3.0), (4, 5.0)];
        let mut ids = vec![1, 2, 3, 4];
        resort_by_x(&mut ids, 1, xs(&table));
        assert_eq!(ids, [2, 1, 3, 4], "from the left: before the equal one");
        let table = [(1, 1.0), (2, 3.0), (3, 5.0), (4, 3.0)];
        let mut ids = vec![1, 2, 3, 4];
        resort_by_x(&mut ids, 4, xs(&table));
        assert_eq!(ids, [1, 2, 4, 3], "from the right: after the equal one");
    }

    /// 0x0067F6DF-0x0067F70C: the first neighbour picks one side. A missing next object sends the walk right, where it stops at
    /// once (0x0067F74C), so the object does not go left even past a previous x above its own; with a next object at or above
    /// it, it goes left.
    #[test]
    fn resort_object_by_x_0x0067f660_walks_the_side_its_next_neighbour_picks() {
        let table = [(1, 0.0), (2, 4.0), (3, 2.0)];
        let mut ids = vec![1, 2, 3, 99];
        resort_by_x(&mut ids, 3, xs(&table));
        assert_eq!(ids, [1, 2, 3, 99], "next missing: no move left");
        let table = [(1, 0.0), (2, 4.0), (3, 2.0), (4, 7.0)];
        let mut ids = vec![1, 2, 3, 4];
        resort_by_x(&mut ids, 3, xs(&table));
        assert_eq!(ids, [1, 3, 2, 4], "next above: left");
    }

    /// GetCCObjectById null at 0x0067F74C and 0x0067F887: the walk stops before an id the world no longer has, on either side.
    #[test]
    fn resort_object_by_x_0x0067f660_stops_at_a_missing_object() {
        let table = [(1, 9.0), (2, 1.0), (4, 2.0)];
        let mut ids = vec![1, 2, 99, 4];
        resort_by_x(&mut ids, 1, xs(&table));
        assert_eq!(ids, [2, 1, 99, 4], "right");
        let table = [(1, 5.0), (3, 6.0), (4, 0.0), (5, 9.0)];
        let mut ids = vec![1, 99, 3, 4, 5];
        resort_by_x(&mut ids, 4, xs(&table));
        assert_eq!(ids, [1, 99, 4, 3, 5], "left");
    }

    /// VectorIndexOf -1 (0x0067F6AC): an id not in the list leaves it as it is, whatever the x of the object it names.
    #[test]
    fn resort_object_by_x_0x0067f660_leaves_the_list_for_an_unlisted_id() {
        let table = [(1, 0.0), (2, 9.0), (3, 2.0), (7, -5.0)];
        let mut ids = vec![1, 2, 3];
        resort_by_x(&mut ids, 7, xs(&table));
        assert_eq!(ids, [1, 2, 3]);
    }

    /// 0x0067F70C then 0x0067F842: an object between a previous x below its own and a next x above it stays; 0x0067F6DF then
    /// 0x0067F812: so does one alone in the list.
    #[test]
    fn resort_object_by_x_0x0067f660_leaves_a_placed_or_lone_object() {
        let table = [(1, 0.0), (2, 9.0), (3, 2.0)];
        let mut sorted = vec![1, 3, 2];
        resort_by_x(&mut sorted, 3, xs(&table));
        assert_eq!(sorted, [1, 3, 2]);
        let mut alone = vec![2];
        resort_by_x(&mut alone, 2, xs(&table));
        assert_eq!(alone, [2]);
    }

    // A nearest-objects query returns the wanted kinds only, nearest first, and stops early without missing a nearer one.
    #[test]
    fn nearest_is_sorted_filtered_and_complete() {
        let objs: Vec<(u32, Spatial)> = (0..20)
            .map(|i| {
                (
                    i,
                    Spatial {
                        kind: if i % 2 == 0 { 5 } else { 9 },
                        pos: Vec3::new(i as f32, (i * 7 % 5) as f32, 0.0),
                    },
                )
            })
            .collect();
        let info = |id: u32| objs.iter().find(|(i, _)| *i == id).map(|(_, s)| *s);
        let x_of = |id: u32| info(id).map(|s| s.pos.x);
        let sorted: Vec<u32> = (0..20).collect();
        let at = Vec3::new(10.2, 0.0, 0.0);
        let got = nearest_objects(&sorted, at, 1 << 4, 3, info, x_of);
        let d = |id: u32| {
            let p = info(id).unwrap().pos;
            (p.x - at.x).powi(2) + (p.y - at.y).powi(2) + p.z.powi(2)
        };
        assert!(got.iter().all(|&i| info(i).unwrap().kind == 5));
        assert!(got.windows(2).all(|w| d(w[0]) <= d(w[1])));
        let mut all: Vec<u32> = (0..20).filter(|i| i % 2 == 0).collect();
        all.sort_by(|&a, &b| d(a).total_cmp(&d(b)));
        assert_eq!(&got[..3], &all[..3]);
    }

    /// `CCArea::ImportanceFilterMatches` (0x0067A170), 0x0067A174-0x0067A17B: an importance other than 0 or 1 matches
    /// nothing, whatever the area and the mode.
    #[test]
    fn importance_filter_matches_0x0067a170_only_importance_0_or_1_can_match() {
        for importance in [-1, 2, 3, i32::MIN, i32::MAX] {
            for area in -1..=2 {
                for mode in -1..=2 {
                    assert!(
                        !importance_filter_matches(importance, area, mode),
                        "importance {importance}, area {area}, mode {mode}"
                    );
                }
            }
        }
    }

    /// 0x0067A186-0x0067A19C: an area at importance 1 in mode 0 takes importance 0 and 1 alike.
    #[test]
    fn importance_filter_matches_0x0067a170_area_1_mode_0_takes_both() {
        assert!(importance_filter_matches(0, 1, 0));
        assert!(importance_filter_matches(1, 1, 0));
    }

    /// 0x0067A1B8-0x0067A1C4: an area at importance 1 in mode 1 takes only importance 1.
    #[test]
    fn importance_filter_matches_0x0067a170_area_1_mode_1_takes_only_1() {
        assert!(importance_filter_matches(1, 1, 1));
        assert!(!importance_filter_matches(0, 1, 1));
    }

    /// JNZ at 0x0067A1BB: an area at importance 1 in any other mode takes nothing.
    #[test]
    fn importance_filter_matches_0x0067a170_area_1_other_modes_take_nothing() {
        for mode in [-1, 2, 3, i32::MAX] {
            assert!(!importance_filter_matches(0, 1, mode), "mode {mode}");
            assert!(!importance_filter_matches(1, 1, mode), "mode {mode}");
        }
    }

    /// 0x0067A1A8-0x0067A1B3, JNZ at 0x0067A1AC: an area at importance 0 takes only importance 0, and only in mode 0.
    #[test]
    fn importance_filter_matches_0x0067a170_area_0_takes_only_0_in_mode_0() {
        assert!(importance_filter_matches(0, 0, 0));
        assert!(!importance_filter_matches(1, 0, 0));
        for mode in [-1, 1, 2] {
            assert!(!importance_filter_matches(0, 0, mode), "mode {mode}");
            assert!(!importance_filter_matches(1, 0, mode), "mode {mode}");
        }
    }

    /// JNZ at 0x0067A1A6: an area at an importance other than 0 or 1 takes nothing in any mode.
    #[test]
    fn importance_filter_matches_0x0067a170_other_area_importances_take_nothing() {
        for area in [-1, 2, 3, i32::MAX] {
            for mode in -1..=2 {
                assert!(!importance_filter_matches(0, area, mode), "area {area}, mode {mode}");
                assert!(!importance_filter_matches(1, area, mode), "area {area}, mode {mode}");
            }
        }
    }

    #[test]
    fn team_left_empty_is_dropped_and_none_is_never_kept() {
        let mut t = TeamMaps::default();
        t.add(5, -1, 1);
        assert!(t.members(5, -1).is_empty());
        t.add(5, 2, 1);
        t.add(5, 2, 2);
        t.remove(5, 2, 1);
        assert_eq!(t.members(5, 2), &[2]);
        t.remove(5, 2, 2);
        assert!(t.teams.is_empty());
    }

    /// `CCArea::RemoveObjectFromTeam` (0x00687A50, 0x00687A55): team -1 is none, and a removal from it changes nothing.
    #[test]
    fn remove_object_from_team_0x00687a55_does_nothing_for_team_none() {
        let mut t = TeamMaps::default();
        t.add(5, 2, 1);
        t.remove(5, -1, 1);
        assert_eq!(t.members(5, 2), &[1]);
    }

    /// 0x00687A5C-0x00687A63: the team map is the object's type's; the same team number of another type keeps its members.
    #[test]
    fn remove_object_from_team_0x00687a63_takes_only_its_types_team() {
        let mut t = TeamMaps::default();
        t.add(5, 2, 1);
        t.add(6, 2, 1);
        t.remove(5, 2, 1);
        assert!(t.members(5, 2).is_empty());
        assert_eq!(t.members(6, 2), &[1]);
    }

    /// `VectorRemoveValue` (0x004E9640, CALL at 0x00687A8F): a `std::remove` and erase, so every entry of the object goes, and
    /// the others keep their order.
    #[test]
    fn remove_object_from_team_0x00687a8f_takes_every_entry_and_keeps_the_order() {
        let mut t = TeamMaps::default();
        for id in [1, 2, 1, 3, 1] {
            t.add(5, 2, id);
        }
        t.remove(5, 2, 1);
        assert_eq!(t.members(5, 2), &[2, 3]);
    }

    /// 0x00687A9D and 0x00680DE0: a team left empty is dropped from the map; one with members left stays.
    #[test]
    fn remove_object_from_team_0x00687a9d_drops_a_team_left_empty() {
        let mut t = TeamMaps::default();
        t.add(5, 2, 1);
        t.add(5, 2, 2);
        t.remove(5, 2, 1);
        assert!(t.teams.contains_key(&(5, 2)));
        t.remove(5, 2, 2);
        assert!(!t.teams.contains_key(&(5, 2)));
    }

    /// 0x00687A7A: a team the map does not hold is left alone, and an object not on a held team changes nothing.
    #[test]
    fn remove_object_from_team_0x00687a7a_leaves_a_team_not_held() {
        let mut t = TeamMaps::default();
        t.add(5, 2, 1);
        t.remove(5, 3, 1);
        assert!(!t.teams.contains_key(&(5, 3)));
        t.remove(5, 2, 9);
        assert_eq!(t.members(5, 2), &[1]);
    }

    /// `CCArea::GetTeamMapForType` (0x006863C0, lookup by the type at 0x006863F2): each object type has its own map, so
    /// the same team number of two types is two teams.
    #[test]
    fn get_team_map_for_type_0x006863c0_keeps_one_map_per_type() {
        let mut t = TeamMaps::default();
        t.add(5, 2, 1);
        t.add(6, 2, 2);
        assert_eq!(t.members(5, 2), &[1]);
        assert_eq!(t.members(6, 2), &[2]);
        assert!(t.members(7, 2).is_empty());
    }

    /// 0x006863FB-0x0068646A: a type with no map gets a new empty one; a team read from it is empty, and an add fills it.
    #[test]
    fn get_team_map_for_type_0x006863fb_makes_an_empty_map_for_a_new_type() {
        let mut t = TeamMaps::default();
        assert!(t.members(5, 2).is_empty());
        t.add(5, 2, 1);
        assert_eq!(t.members(5, 2), &[1]);
    }

    /// 0x006863FB `JNZ 0x00686471`: a type's map, once made, is the one returned after; members added stay and add up in
    /// order, and a removal finds them there.
    #[test]
    fn get_team_map_for_type_0x006863fb_returns_the_same_map_again() {
        let mut t = TeamMaps::default();
        t.add(5, 2, 1);
        t.add(5, 3, 4);
        t.add(5, 2, 2);
        assert_eq!(t.members(5, 2), &[1, 2]);
        assert_eq!(t.members(5, 3), &[4]);
        t.remove(5, 2, 1);
        assert_eq!(t.members(5, 2), &[2]);
        assert_eq!(t.members(5, 3), &[4]);
    }

    // An id is never handed out twice while the pool has a free one, and a full pool says so.
    #[test]
    fn id_pool_skips_taken_after_wrap_and_reports_full() {
        let base = u32::MAX - 3;
        let mut p = IdPool::new(base, u32::MAX);
        let used: Vec<u32> = (0..3).map(|_| p.take_next(|_| false).unwrap()).collect();
        assert_eq!(used, vec![base, base + 1, base + 2]);
        assert!(!p.wrapped);
        let free = p.take_next(|id| used.contains(&id)).unwrap();
        assert!(p.wrapped && !used.contains(&free));
        assert_eq!(p.take_next(|_| true), None);
    }

    /// A pool whose last ids, from `base`, are handed out unwrapped and checked by nothing: the cursor left at `limit - 1`.
    fn pool_at_its_limit(base: u32, limit: u32) -> IdPool {
        let mut p = IdPool::new(base, limit);
        p.load(limit - 1);
        assert!(!p.wrapped);
        p
    }

    /// `WorldDatabase::TakeNextId` (0x004D5DC0), JZ at 0x004D5DEF: an unwrapped pool hands out its cursor plus one, in order
    /// from the base, without asking the world: even an id the world holds is given.
    #[test]
    fn take_next_id_0x004d5dc0_an_unwrapped_pool_counts_up_unchecked() {
        let mut p = IdPool::new(10, 20);
        let given: Vec<_> = (0..3).map(|_| p.take_next(|_| true)).collect();
        assert_eq!(given, [Some(10), Some(11), Some(12)]);
        assert_eq!(p.cursor, 12);
        assert!(!p.wrapped);
    }

    /// 0x004D5DDA-0x004D5DE8: the cursor plus one reaching the limit (JC, unsigned) wraps the pool for good, the cursor at
    /// base-1, and base-1 itself is the first id tried, now looked up.
    #[test]
    fn take_next_id_0x004d5dc0_reaching_the_limit_wraps_to_base_minus_one() {
        let mut p = pool_at_its_limit(10, 13);
        assert_eq!(p.take_next(|_| false), Some(9));
        assert!(p.wrapped);
        assert_eq!(p.cursor, 9);
        // The limit itself is never handed out before the wrap: 12 is the last unwrapped id.
        let mut p = IdPool::new(10, 13);
        let given: Vec<_> = (0..4).map(|_| p.take_next(|_| false)).collect();
        assert_eq!(given, [Some(10), Some(11), Some(12), Some(9)]);
        // Once wrapped, base-1 is looked up: held, the next free id is given instead.
        let mut p = pool_at_its_limit(10, 13);
        assert_eq!(p.take_next(|id| id == 9), Some(10));
    }

    /// 0x004D5E13 to 0x004D5E42: a wrapped pool hands out the cursor's id when the world has nothing under it, the cursor
    /// left on it.
    #[test]
    fn take_next_id_0x004d5dc0_a_wrapped_pool_gives_a_free_cursor_id() {
        let mut p = pool_at_its_limit(10, 13);
        p.take_next(|_| false);
        assert_eq!(p.take_next(|id| id == 11), Some(10));
        assert_eq!(p.cursor, 10);
        assert!(p.wrapped, "the pool stays wrapped");
    }

    /// 0x004D5E15-0x004D5E40: a wrapped pool whose cursor id is held tries each next id, keeping each as the cursor, and
    /// gives the first free one.
    #[test]
    fn take_next_id_0x004d5dc0_a_wrapped_pool_skips_held_ids() {
        let mut p = pool_at_its_limit(10, 20);
        p.take_next(|_| false);
        assert_eq!(p.take_next(|id| id == 10 || id == 11), Some(12));
        assert_eq!(p.cursor, 12);
        // The next id goes on from there.
        assert_eq!(p.take_next(|_| false), Some(13));
    }

    /// CMP ESI,-1 / JC at 0x004D5E18: the search checks no limit, so it runs past the pool's limit, and goes back to base-1
    /// only where the next id would be 0xFFFFFFFF, which is never handed out.
    #[test]
    fn take_next_id_0x004d5dc0_the_search_passes_the_limit_and_wraps_only_at_minus_one() {
        let mut p = pool_at_its_limit(10, 13);
        p.take_next(|_| false);
        assert_eq!(p.take_next(|id| id <= 14), Some(15), "past the limit 13");
        assert_eq!(p.cursor, 15);

        let (base, limit) = (0xFFFF_FFF0, 0xFFFF_FFF2);
        let mut p = pool_at_its_limit(base, limit);
        assert_eq!(p.take_next(|_| false), Some(base - 1));
        assert_eq!(p.take_next(|_| false), Some(base));
        // From the base every id up to 0xFFFFFFFE is held: the search skips 0xFFFFFFFF for base-1.
        assert_eq!(p.take_next(|id| id != base - 1), Some(base - 1));
        assert_eq!(p.cursor, base - 1);
    }

    /// 0x004D5E2A-0x004D5E4E: back at the id the search began from, every id is held: none (the exe's -1), the cursor on
    /// the last id tried.
    #[test]
    fn take_next_id_0x004d5dc0_a_full_circle_gives_none() {
        let (base, limit) = (0xFFFF_FFF0, 0xFFFF_FFF2);
        let mut p = pool_at_its_limit(base, limit);
        assert_eq!(p.take_next(|_| true), None);
        assert!(p.wrapped);
        assert_eq!(
            p.cursor, 0xFFFF_FFFE,
            "the last id tried before 0xFFFFFFFF went back to base-1"
        );
    }

    /// A pool wrapped once (through `TakeNextId` 0x004D5DC0), its cursor then moved to `cursor` by an id taken free.
    fn wrapped_pool_at(cursor: u32) -> IdPool {
        let mut p = pool_at_its_limit(10, 20);
        assert_eq!(p.take_next(|_| false), Some(9));
        assert!(p.wrapped);
        assert!(p.take_id(cursor, |_| false));
        assert_eq!(p.cursor, cursor);
        p
    }

    /// `WorldDatabase::TakeId` (0x004D5E60), JBE at 0x004D5E78 then JZ at 0x004D5E7D: in an unwrapped pool an id above the
    /// cursor is granted unasked of the world, even one it holds, and the cursor moves up to it (0x004D5E93).
    #[test]
    fn take_id_0x004d5e60_above_the_cursor_unwrapped_is_granted_unchecked() {
        let mut p = IdPool::new(10, 20);
        let asked = std::cell::Cell::new(false);
        assert!(p.take_id(15, |_| {
            asked.set(true);
            true
        }));
        assert!(!asked.get(), "the world is not asked");
        assert_eq!(p.cursor, 15);
    }

    /// 0x004D5E84-0x004D5E8C: an id at or below the cursor is looked up, and refused when the world holds it; the cursor
    /// stays.
    #[test]
    fn take_id_0x004d5e60_a_held_id_at_or_below_the_cursor_is_refused() {
        let mut p = IdPool::new(10, 20);
        p.load(15);
        assert!(!p.take_id(15, |id| id == 15), "at the cursor");
        assert!(!p.take_id(12, |id| id == 12), "below the cursor");
        assert_eq!(p.cursor, 15);
        assert!(!p.wrapped);
    }

    /// CMP byte [ESI+0xC] at 0x004D5E7A: in a wrapped pool even an id above the cursor is looked up, and refused when held.
    #[test]
    fn take_id_0x004d5e60_a_wrapped_pool_checks_ids_above_the_cursor() {
        let mut p = wrapped_pool_at(12);
        assert!(!p.take_id(17, |id| id == 17));
        assert_eq!(p.cursor, 12);
    }

    /// JBE at 0x004D5E91: a looked-up id found free is granted, and one at or below the cursor leaves the cursor where it is.
    #[test]
    fn take_id_0x004d5e60_a_free_id_at_or_below_the_cursor_keeps_the_cursor() {
        let mut p = IdPool::new(10, 20);
        p.load(15);
        assert!(p.take_id(15, |_| false));
        assert!(p.take_id(11, |id| id == 15));
        assert_eq!(p.cursor, 15, "the cursor never moves down");
        let mut p = wrapped_pool_at(12);
        assert!(p.take_id(5, |_| false));
        assert_eq!(p.cursor, 12);
    }

    /// 0x004D5E91 falling to 0x004D5E93: in a wrapped pool a free id above the cursor is granted and the cursor moves up.
    #[test]
    fn take_id_0x004d5e60_a_wrapped_pools_free_id_above_moves_the_cursor() {
        let mut p = wrapped_pool_at(12);
        let asked = std::cell::Cell::new(false);
        assert!(p.take_id(17, |_| {
            asked.set(true);
            false
        }));
        assert!(asked.get(), "the world is asked");
        assert_eq!(p.cursor, 17);
        // TakeNextId goes on from the cursor it was moved to.
        assert_eq!(p.take_next(|_| false), Some(18));
    }

    // An id asked for is kept unless the world has it; then the pool's next takes its place. A save's cursor puts new ids after it.
    #[test]
    fn world_ids_grant_an_asked_id_else_the_next_free_and_resume_from_a_save() {
        let mut ids = WorldIds::default();
        let taken = std::cell::RefCell::new(vec![]);
        let take = |ids: &mut WorldIds, asked| {
            let id = ids.take(asked, |i| taken.borrow().contains(&i)).unwrap();
            taken.borrow_mut().push(id);
            id
        };
        assert_eq!(take(&mut ids, None), 1);
        assert_eq!(take(&mut ids, Some(500)), 500);
        assert_eq!(take(&mut ids, None), 501, "the cursor moved up to the id asked for");
        assert_eq!(take(&mut ids, Some(500)), 502, "an id the world has is not given twice");
        assert_eq!(take(&mut ids, Some(0x4000_0010)), 0x4000_0010);
        assert_eq!(ids.pool_of(0x9000_0000), 2);
        assert_eq!(ids.pool_of(0x4000_0000), 1);
        ids.load(0, 9_000);
        assert_eq!(take(&mut ids, None), 9_001);
        ids.load(0, 0x4000_0000);
        assert_eq!(
            ids.cursors()[0],
            9_001,
            "a cursor outside the pool's range is not taken"
        );
    }

    /// A pool's range read back through `IdPool::Load` (0x004D5CD0), which keeps a cursor only from the base up to below the
    /// limit: whether each of `lowest`, `lowest - 1`, `highest` and `highest + 1` is kept. The pool's cursor is first moved
    /// into the middle of its range, since a fresh pool's cursor already sits at `lowest - 1`.
    fn range_kept(pool: u32, lowest: u32, highest: u32) -> [bool; 4] {
        let middle = lowest + (highest - lowest) / 2;
        [lowest, lowest - 1, highest, highest + 1].map(|cursor| {
            let mut ids = WorldIds::default();
            ids.load(pool, middle);
            assert_eq!(ids.cursors()[pool as usize], middle);
            ids.load(pool, cursor);
            ids.cursors()[pool as usize] == cursor
        })
    }

    /// 0x004D5CE9-0x004D5CEF: a saved cursor from the base up to one below the limit replaces the pool's cursor, and the
    /// pool's next id follows it.
    #[test]
    fn id_pool_load_0x004d5cd0_keeps_a_cursor_within_the_range() {
        for saved in [10, 15, 19] {
            let mut pool = IdPool::new(10, 20);
            pool.load(saved);
            assert_eq!(pool.cursor, saved);
        }
        let mut pool = IdPool::new(10, 20);
        pool.load(14);
        assert_eq!(pool.take_next(|_| false), Some(15));
    }

    /// JNC at 0x004D5CE9: a saved cursor at or above the limit is dropped, compared unsigned, so the cursor stays.
    #[test]
    fn id_pool_load_0x004d5cd0_drops_a_cursor_at_or_past_the_limit() {
        for saved in [20, 21, u32::MAX] {
            let mut pool = IdPool::new(10, 20);
            pool.load(13);
            pool.load(saved);
            assert_eq!(pool.cursor, 13, "saved {saved:#x}");
        }
    }

    /// JC at 0x004D5CED: a saved cursor below the base is dropped, so a fresh pool keeps its cursor one below its base.
    #[test]
    fn id_pool_load_0x004d5cd0_drops_a_cursor_below_the_base() {
        for saved in [0, 9] {
            let mut pool = IdPool::new(10, 20);
            pool.load(saved);
            assert_eq!(pool.cursor, 9, "saved {saved}");
            assert_eq!(pool.take_next(|_| false), Some(10));
        }
    }

    /// 0x004D5CDB: the cursor is GetRawDword's default, so a save lacking the field hands the cursor back and it stays;
    /// the same as loading the cursor already there.
    #[test]
    fn id_pool_load_0x004d5cd0_a_missing_field_keeps_the_cursor() {
        let mut pool = IdPool::new(10, 20);
        pool.load(16);
        let before = pool.cursor;
        pool.load(before);
        assert_eq!(pool.cursor, 16);
        assert!(!pool.wrapped, "a load does not touch the wrapped flag");
    }

    /// 0x004D59B1: the first pool runs from 1 to 0x3FFFFFFF, so a fresh world's first id is 1, and an id asked for in that
    /// range is the first pool's.
    #[test]
    fn create_id_pools_0x004d59a0_first_pool_is_1_to_0x3fffffff() {
        assert_eq!(range_kept(0, 1, 0x3FFF_FFFE), [true, false, true, false]);
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(None, |_| false), Some(1));
        assert_eq!(ids.pool_of(1), 0);
        assert_eq!(ids.pool_of(0x3FFF_FFFF), 0);
        assert_eq!(ids.pool_of(0x4000_0000), 1);
    }

    /// 0x004D59D4: the second pool runs from 0x40000000 to 0x7FFFFFFF.
    #[test]
    fn create_id_pools_0x004d59a0_second_pool_is_0x40000000_to_0x7fffffff() {
        assert_eq!(range_kept(1, 0x4000_0000, 0x7FFF_FFFE), [true, false, true, false]);
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(0x4000_0000), |_| false), Some(0x4000_0000));
        assert_eq!(
            ids.cursors(),
            [0, 0x4000_0000, 0x7FFF_FFFF],
            "the id asked for moved the second pool's cursor"
        );
    }

    /// 0x004D59FA: the third pool runs from 0x80000000 to 0xFFFFFFFE (the -2 pushed), never reaching OBJECT_INVALID's 0xFFFFFFFF.
    #[test]
    fn create_id_pools_0x004d59a0_third_pool_is_0x80000000_to_0xfffffffe() {
        assert_eq!(range_kept(2, 0x8000_0000, 0xFFFF_FFFD), [true, false, true, false]);
        let ids = WorldIds::default();
        assert_eq!(ids.pool_of(0x8000_0000), 2);
        assert_eq!(ids.pool_of(0xFFFF_FFFE), 2);
        assert_ne!(ids.pool_of(crate::scripting::value::OBJECT_INVALID), 2);
    }

    /// `IdPool::IdPool` (0x004D5920): each pool starts unwrapped with its cursor one below its base, so the first id it hands
    /// out is its base.
    #[test]
    fn create_id_pools_0x004d59a0_each_pool_starts_one_below_its_base() {
        let ids = WorldIds::default();
        assert_eq!(ids.cursors(), [0, 0x3FFF_FFFF, 0x7FFF_FFFF]);
        let mut pool = IdPool::new(0x4000_0000, 0x7FFF_FFFF);
        assert!(!pool.wrapped);
        assert_eq!(pool.take_next(|_| false), Some(0x4000_0000));
        let mut pool = IdPool::new(0x8000_0000, 0xFFFF_FFFE);
        assert_eq!(pool.take_next(|_| false), Some(0x8000_0000));
    }

    /// CMP EAX, -0x1 at 0x004D6626 (AddObject passes its id through, PUSH EDI at 0x004D67C0): -1 is none asked for, so it
    /// takes the first pool's next free id like `None`, and no pool's cursor moves to -1.
    #[test]
    fn world_database_add_object_0x004d6760_minus_one_asks_for_no_id() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(invalid), |_| false), Some(1));
        assert_eq!(ids.take(Some(invalid), |_| false), Some(2));
        assert_eq!(
            ids.cursors(),
            [2, 0x3FFF_FFFF, 0x7FFF_FFFF],
            "the second and third pools are untouched"
        );
        assert_eq!(ids.take(None, |_| false), Some(3));
    }

    /// TakeId (0x004D5E60) at 0x004D6659, JNZ at 0x004D6660: a free asked id is granted, and the cursor moves up to it.
    #[test]
    fn world_database_add_object_0x004d6760_grants_a_free_asked_id() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(500), |_| false), Some(500));
        assert_eq!(ids.cursors()[0], 500);
        assert_eq!(ids.take(None, |_| false), Some(501));
        assert_eq!(
            ids.take(Some(20), |_| false),
            Some(20),
            "a free id below the cursor is granted too"
        );
        assert_eq!(ids.cursors()[0], 501, "the cursor does not move down");
    }

    /// PUSH EBX at 0x004D6662 then TakeNextId (0x004D5DC0): a refused id gives the next free id of its own pool.
    #[test]
    fn world_database_add_object_0x004d6760_a_taken_id_gives_its_pools_next() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(0x4000_0005), |_| false), Some(0x4000_0005));
        let held = |i: u32| i == 0x4000_0005;
        assert_eq!(ids.take(Some(0x4000_0005), held), Some(0x4000_0006));
        assert_eq!(ids.cursors()[0], 0, "the first pool hands out nothing");
        assert_eq!(ids.take(Some(0x8000_0000), |_| false), Some(0x8000_0000));
        assert_eq!(ids.take(Some(0x8000_0000), |i| i == 0x8000_0000), Some(0x8000_0001));
    }

    /// 0x004D662D to 0x004D6650: the first pool for 1 to 0x3FFFFFFF, the third for 0x80000000 to 0xFFFFFFFE, the second
    /// for everything else, 0 among them.
    #[test]
    fn world_database_add_object_0x004d6760_picks_the_asked_ids_pool() {
        let ids = WorldIds::default();
        for (id, pool) in [
            (1, 0),
            (0x3FFF_FFFF, 0),
            (0x4000_0000, 1),
            (0x7FFF_FFFF, 1),
            (0x8000_0000, 2),
            (0xFFFF_FFFE, 2),
            (0, 1),
        ] {
            assert_eq!(ids.pool_of(id), pool, "id {id:#x}");
        }
    }

    /// TakeNextId's none (-1) is what AddObject returns (MOV EDI, EAX at 0x004D666E, MOV EAX, EDI at 0x004D6694): a pool
    /// whose every id is held has none to give, and no other pool is asked. The third pool, whose circle is the shortest.
    #[test]
    fn world_database_add_object_0x004d6760_a_full_pool_gives_none() {
        let mut ids = WorldIds::default();
        ids.load(2, 0xFFFF_FFFD);
        assert_eq!(ids.take(Some(0x8000_0000), |_| true), None);
        let cursors = ids.cursors();
        assert_eq!(
            (cursors[0], cursors[1]),
            (0, 0x3FFF_FFFF),
            "the other pools hand out nothing"
        );
    }

    /// PUSH 0 at 0x004D6667: ids with none asked for come from the first pool one after another.
    #[test]
    fn world_database_add_object_0x004d6760_unasked_ids_run_in_order() {
        let mut ids = WorldIds::default();
        let got: Vec<_> = (0..4).map(|_| ids.take(None, |_| false).unwrap()).collect();
        assert_eq!(got, [1, 2, 3, 4]);
    }

    /// CMP EAX, -0x1 at 0x004D6626 then PUSH 0 at 0x004D6667: no id asked takes the first pool's next, the others untouched.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_no_id_asked_takes_the_first_pools_next() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(None, |_| false), Some(1));
        assert_eq!(
            ids.take(Some(crate::scripting::value::OBJECT_INVALID), |_| false),
            Some(2)
        );
        assert_eq!(ids.cursors(), [2, 0x3FFF_FFFF, 0x7FFF_FFFF]);
    }

    /// XOR EBX, EBX at 0x004D6640, TakeId at 0x004D6659: an id in the first pool's range is granted from the first pool.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_an_id_in_the_first_range_is_the_first_pools() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(42), |_| false), Some(42));
        assert_eq!(ids.cursors(), [42, 0x3FFF_FFFF, 0x7FFF_FFFF]);
    }

    /// MOV EBX, 2 at 0x004D6650, the default 1 at 0x004D6634: an id in the third pool's range is the third's, any other the
    /// second's, so each one's cursor moves and the rest stay.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_other_ids_go_to_the_third_else_the_second_pool() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(0x9000_0000), |_| false), Some(0x9000_0000));
        assert_eq!(ids.cursors(), [0, 0x3FFF_FFFF, 0x9000_0000]);
        assert_eq!(ids.take(Some(0x5000_0000), |_| false), Some(0x5000_0000));
        assert_eq!(ids.cursors(), [0, 0x5000_0000, 0x9000_0000]);
        assert_eq!(
            ids.take(Some(0), |_| false),
            Some(0),
            "0 is in no range: the second pool's"
        );
        assert_eq!(
            ids.cursors(),
            [0, 0x5000_0000, 0x9000_0000],
            "below the cursor, it stays"
        );
    }

    /// JNZ at 0x004D6660 not taken, PUSH EBX at 0x004D6662: a held id gives the next free id of the same pool, never the
    /// first pool's.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_a_held_id_gives_its_own_pools_next() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(0x8000_0010), |_| false), Some(0x8000_0010));
        assert_eq!(ids.take(Some(0x8000_0010), |i| i == 0x8000_0010), Some(0x8000_0011));
        assert_eq!(ids.take(Some(10), |_| false), Some(10));
        assert_eq!(ids.take(Some(10), |i| i == 10), Some(11));
        assert_eq!(ids.cursors(), [11, 0x3FFF_FFFF, 0x8000_0011]);
    }

    /// TakeId (0x004D5E60) reached at 0x004D6659: a granted id beyond the cursor moves it up, so the next unasked id follows
    /// it and is never the same id.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_a_granted_id_moves_the_cursor_past_it() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(Some(300), |_| false), Some(300));
        assert_eq!(ids.take(None, |_| false), Some(301));
        assert_eq!(ids.take(Some(5), |_| false), Some(5));
        assert_eq!(ids.take(None, |_| false), Some(302), "an id below the cursor leaves it");
    }

    /// Applies a save's (pool number, cursor) entries to a fresh world's pools in order, as `WorldDatabase::ReadFromSave`
    /// (0x004D5D00) walks its list, and answers the cursors.
    fn read_from_save(entries: &[(u32, u32)]) -> [u32; 3] {
        let mut ids = WorldIds::default();
        for &(pool, cursor) in entries {
            ids.load(pool, cursor);
        }
        ids.cursors()
    }

    /// 0x004D5D8F-0x004D5D91: pool number 0 loads the first pool (this+0x30), and the rest are left alone.
    #[test]
    fn world_database_read_from_save_0x004d5d00_pool_0_loads_the_first_pool() {
        assert_eq!(read_from_save(&[(0, 500)]), [500, 0x3FFF_FFFF, 0x7FFF_FFFF]);
    }

    /// 0x004D5D7E-0x004D5D88: pool number 1 loads the second pool (this+0x34).
    #[test]
    fn world_database_read_from_save_0x004d5d00_pool_1_loads_the_second_pool() {
        assert_eq!(read_from_save(&[(1, 0x4000_0010)]), [0, 0x4000_0010, 0x7FFF_FFFF]);
    }

    /// 0x004D5D9B-0x004D5DA0: pool number 2 loads the third pool (this+0x38).
    #[test]
    fn world_database_read_from_save_0x004d5d00_pool_2_loads_the_third_pool() {
        assert_eq!(read_from_save(&[(2, 0x8000_0020)]), [0, 0x3FFF_FFFF, 0x8000_0020]);
    }

    /// 0x004D5D9E to 0x004D5DAD: any other pool number, the missing field's default 0xFFFFFFFF (0x004D5D40) among them, skips
    /// the load, and the walk goes on to the next entry.
    #[test]
    fn world_database_read_from_save_0x004d5d00_another_pool_number_is_skipped() {
        let fresh = WorldIds::default().cursors();
        for pool in [3, 4, 0x7FFF_FFFF, u32::MAX] {
            assert_eq!(read_from_save(&[(pool, 500)]), fresh, "pool {pool:#x}");
        }
        assert_eq!(
            read_from_save(&[(u32::MAX, 500), (0, 600)]),
            [600, 0x3FFF_FFFF, 0x7FFF_FFFF],
            "the entry after a skipped one is still loaded"
        );
    }

    /// 0x004D5DAD-0x004D5DB2: every entry is applied in file order, so all three pools are loaded and, where a pool comes
    /// twice, the later entry is the one left.
    #[test]
    fn world_database_read_from_save_0x004d5d00_applies_every_entry_in_order() {
        assert_eq!(
            read_from_save(&[(2, 0x8000_0002), (0, 7), (1, 0x4000_0001)]),
            [7, 0x4000_0001, 0x8000_0002]
        );
        assert_eq!(read_from_save(&[(0, 7), (0, 9)])[0], 9);
        assert_eq!(
            read_from_save(&[(0, 9), (0, 7)])[0],
            7,
            "a later lower cursor still replaces"
        );
    }

    /// CALL 0x004D5CD0 at 0x004D5DA8: the chosen pool's own `IdPool::Load` range applies, so a cursor in another pool's range
    /// is dropped and the chosen pool keeps its own.
    #[test]
    fn world_database_read_from_save_0x004d5d00_a_cursor_outside_the_chosen_pool_is_dropped() {
        let fresh = WorldIds::default().cursors();
        assert_eq!(read_from_save(&[(0, 0x4000_0000)]), fresh);
        assert_eq!(read_from_save(&[(1, 500)]), fresh);
        assert_eq!(read_from_save(&[(2, 0x7FFF_FFFE)]), fresh);
        assert_eq!(
            read_from_save(&[(2, 0xFFFF_FFFE)]),
            fresh,
            "the third pool's limit is not kept"
        );
        assert_eq!(
            read_from_save(&[(0, 500), (0, 0x4000_0000)])[0],
            500,
            "an out-of-range entry leaves an earlier load in place"
        );
    }

    /// JZ at 0x004D5D27 / JBE at 0x004D5D3E: a save with no list, or an empty one, leaves every pool's cursor as it was.
    #[test]
    fn world_database_read_from_save_0x004d5d00_no_entries_leave_the_pools() {
        assert_eq!(read_from_save(&[]), WorldIds::default().cursors());
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0): the walk's offsets go 1, -1, -2, 2, 3 ... from the index where X falls (that
    /// index itself never visited); the object that trips a side's stop rule is still inserted, and the side's end then skips the
    /// offset the other side was owed (0x006850A0-0x006850CA), so more than `count` come back.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_walks_one_minus_one_minus_two_and_inserts_the_stopper() {
        use crate::world::area_index::{Spatial, nearest_objects};
        let sorted: Vec<u32> = (0..10).collect();
        let info = |id: u32| {
            Some(Spatial {
                kind: 1,
                pos: Vec3::new(id as f32, 0.0, 0.0),
            })
        };
        let x_of = |id: u32| Some(id as f32);
        // X 4.5 falls at index 5: offset 1 is id 6, -1 is id 4, -2 is id 3 (stopper on the left), then 3 skips id 7 for id 8.
        let got = nearest_objects(&sorted, Vec3::new(4.5, 0.0, 0.0), 1, 1, info, x_of);
        assert_eq!(got, [4, 6, 3, 8]);
        // A kind the mask lacks is stepped past without tripping the stop rule.
        let got = nearest_objects(&sorted, Vec3::new(4.5, 0.0, 0.0), 2, 1, info, x_of);
        assert!(got.is_empty());
    }

    /// Objects of kind 1, id `i` at `points[i]`, in id order (the X-sorted list where the points' X ascend).
    fn kind_1_at(points: &[(f32, f32, f32)]) -> impl Fn(u32) -> Option<Spatial> + Copy + '_ {
        move |id| {
            points.get(id as usize).map(|&(x, y, z)| Spatial {
                kind: 1,
                pos: Vec3::new(x, y, z),
            })
        }
    }

    /// The X of id `i` at `points[i]`.
    fn x_at(points: &[(f32, f32, f32)]) -> impl Fn(u32) -> Option<f32> + Copy + '_ {
        move |id| points.get(id as usize).map(|p| p.0)
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0, 0x00684E98 `JZ`): where `FindObjectIndexByX` finds no index (an empty list, or
    /// every X below the location's) nothing comes back.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_no_start_index_gives_nothing() {
        let none: [(f32, f32, f32); 0] = [];
        assert!(nearest_objects(&[], Vec3::new(0.0, 0.0, 0.0), 1, 5, kind_1_at(&none), x_at(&none)).is_empty());
        let points = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 0.0)];
        let got = nearest_objects(
            &[0, 1, 2],
            Vec3::new(2.5, 0.0, 0.0),
            1,
            5,
            kind_1_at(&points),
            x_at(&points),
        );
        assert!(got.is_empty(), "every X is below 2.5");
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0): offsets 1, -1, -2, 2, 3, -3 from the start index (EBX 1 at 0x00684EA0,
    /// next at 0x0068508E-0x006850CA), shown by objects all at one distance, which are kept in the order they are visited.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_visits_one_minus_one_minus_two_two_three() {
        // All 5 from the origin; X ascends with the id. X 0 falls at index 3 (id 3), which is never visited.
        let points = [
            (-5.0, 0.0, 0.0),
            (-4.0, 3.0, 0.0),
            (-3.0, 4.0, 0.0),
            (0.0, 5.0, 0.0),
            (3.0, 4.0, 0.0),
            (4.0, 3.0, 0.0),
            (5.0, 0.0, 0.0),
        ];
        let sorted: Vec<u32> = (0..7).collect();
        let got = nearest_objects(
            &sorted,
            Vec3::new(0.0, 0.0, 0.0),
            1,
            100,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [4, 2, 1, 5, 6, 0]);
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0, 0x00684F67-0x00684F7A): an object is wanted where bit `kind - 1` of the mask is
    /// set (the shift's count taken to 5 bits, so kind 0 is bit 31); one of another kind, or an id that names no object
    /// (`GetGameObject` 0x00684F4A), is stepped past and trips no stop.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_keeps_the_masks_kinds_and_steps_past_the_rest() {
        let kinds = [3u8, 4, 0, 3];
        let info = |id: u32| {
            kinds.get(id as usize).map(|&kind| Spatial {
                kind,
                pos: Vec3::new(id as f32, 0.0, 0.0),
            })
        };
        let x_of = |id: u32| Some(id as f32);
        // Id 9 names no object; X -0.5 falls at index 0, which is never visited.
        let sorted = [0, 1, 9, 2, 3];
        let at = Vec3::new(-0.5, 0.0, 0.0);
        assert_eq!(nearest_objects(&sorted, at, 1 << 2, 1, info, x_of), [3]);
        assert_eq!(nearest_objects(&sorted, at, 1 << 3, 1, info, x_of), [1]);
        assert_eq!(nearest_objects(&sorted, at, 1 << 31, 1, info, x_of), [2]);
        assert!(nearest_objects(&sorted, at, 1 << 0, 1, info, x_of).is_empty());
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0, the insert at 0x00685038-0x0068506E): nearest first by the squared distance in
    /// X, Y and Z, not by X alone.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_orders_by_three_axis_distance() {
        // X 0 falls at index 1 (id 1, never visited). Id 2 is nearest in X but far in Z.
        let points = [(-2.0, 0.0, 0.0), (0.0, 0.0, 0.0), (1.0, 0.0, 10.0), (3.0, 0.0, 0.0)];
        let got = nearest_objects(
            &[0, 1, 2, 3],
            Vec3::new(0.0, 0.0, 0.0),
            1,
            100,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [0, 3, 2]);
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0): running off the list's start ends the left side and goes on to the right
    /// (0x00684ED2-0x00684EE3), off its end ends the right and goes on to the left (0x00684EF8-0x00684F0B), until both end.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_walks_on_past_either_end() {
        let points: Vec<(f32, f32, f32)> = (0..6).map(|i| (i as f32, 0.0, 0.0)).collect();
        let sorted: Vec<u32> = (0..6).collect();
        // X 0.5 falls at index 1: the left ends at once and the right is walked to its end.
        let got = nearest_objects(
            &sorted,
            Vec3::new(0.5, 0.0, 0.0),
            1,
            100,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [0, 2, 3, 4, 5]);
        // X 4.5 falls at index 5: the right ends at once and the left is walked to its start.
        let got = nearest_objects(
            &sorted,
            Vec3::new(4.5, 0.0, 0.0),
            1,
            100,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [4, 3, 2, 1, 0]);
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0, 0x00684FD7-0x00685027): with `count` held, an object whose X offset squared
    /// equals the `count`th's squared distance does not stop its side (the compare is strict); once a side has stopped, the walk
    /// only steps outward on the other, so the turn owed there is skipped (0x006850B0/0x006850B7 to 0x006850C5).
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_after_a_stop_steps_only_outward() {
        // X 0 falls at index 2 (id 2). Offset 1 is id 3 (d 1); -1 is id 1 (X offset squared 1, equal: no stop); -2 is id 0
        // (4 above 1: the left stops, still inserted); then the right's offset 2 (id 4) is skipped for 3, past the end.
        let points = [
            (-2.0, 0.0, 0.0),
            (-1.0, 0.0, 0.0),
            (0.5, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (3.0, 0.0, 0.0),
        ];
        let got = nearest_objects(
            &[0, 1, 2, 3, 4],
            Vec3::new(0.0, 0.0, 0.0),
            1,
            1,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [3, 1, 0]);
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0, `VectorContains` at 0x00684F33): an id already in the result is not taken
    /// again, whether the list holds it twice or the result began with it.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_takes_an_id_once() {
        let points = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 0.0), (3.0, 0.0, 0.0)];
        let got = nearest_objects(
            &[0, 1, 2, 2, 3],
            Vec3::new(0.5, 0.0, 0.0),
            1,
            100,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [0, 2, 3]);
        let wanted = |id: u32| kind_1_at(&points)(id).map(|s| s.pos);
        let got = walk_nearest(&[0, 1, 2, 3], 1, Vec3::new(0.5, 0.0, 0.0), 100, vec![(0.0, 2)], wanted);
        let ids: Vec<u32> = got.into_iter().map(|(_, id)| id).collect();
        assert_eq!(ids, [2, 0, 3]);
    }

    /// `GetNearestObjectsToLocation` (0x00684DD0): the object at the index where the location's X falls is never visited (the
    /// offset starts at 1, 0x00684EA0, and never reaches 0), even one standing on the location.
    #[test]
    fn get_nearest_objects_to_location_0x00684dd0_never_returns_the_start_index() {
        let points = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 0.0)];
        let got = nearest_objects(
            &[0, 1, 2],
            Vec3::new(1.0, 0.0, 0.0),
            1,
            100,
            kind_1_at(&points),
            x_at(&points),
        );
        assert_eq!(got, [2, 0]);
    }

    /// Three pools with a cursor each inside its own range (`IdPool::Load` 0x004D5CD0 keeps one only there), by pool number.
    fn ids_with_cursors(cursors: [u32; 3]) -> WorldIds {
        let mut ids = WorldIds::default();
        for (pool, cursor) in cursors.into_iter().enumerate() {
            ids.load(pool as u32, cursor);
        }
        ids
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0): `ResizeList(3)` (`PUSH 0x3` at 0x004D5AFD), so the list has three entries
    /// however many ids the pools have handed out.
    #[test]
    fn world_database_write_to_save_0x004d5ad0_writes_three_entries() {
        assert_eq!(WorldIds::default().write_to_save().len(), 3);
        let mut ids = WorldIds::default();
        for _ in 0..5 {
            ids.take(None, |_| false);
        }
        assert_eq!(ids.write_to_save().len(), 3);
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0): the entries' pool numbers are 1, 0, 2 (`PUSH 0x1` at 0x004D5B1B, `PUSH 0x0`
    /// at 0x004D5B40, `PUSH 0x2` at 0x004D5B73).
    #[test]
    fn world_database_write_to_save_0x004d5ad0_orders_the_pools_1_0_2() {
        let written = ids_with_cursors([700, 0x4000_0050, 0x8000_0009]).write_to_save();
        assert_eq!(written.map(|(pool, _)| pool), [1, 0, 2]);
        assert_eq!(SAVE_POOL_ORDER, [1, 0, 2]);
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0): each entry's cursor is the pool's its number names (pool 1 is the database's
    /// +0x34, pool 0 its +0x30, pool 2 its +0x38), as `IdPool::Save` (0x004D5A20) writes it from the pool's +8.
    #[test]
    fn world_database_write_to_save_0x004d5ad0_gives_each_entry_its_own_pools_cursor() {
        let written = ids_with_cursors([700, 0x4000_0050, 0x8000_0009]).write_to_save();
        assert_eq!(written, [(1, 0x4000_0050), (0, 700), (2, 0x8000_0009)]);
        // An id handed out from the first pool moves only pool 0's entry.
        let mut ids = ids_with_cursors([700, 0x4000_0050, 0x8000_0009]);
        assert_eq!(ids.take(None, |_| false), Some(701));
        assert_eq!(ids.write_to_save(), [(1, 0x4000_0050), (0, 701), (2, 0x8000_0009)]);
        // An id asked for in the third pool's range moves only pool 2's entry.
        assert_eq!(ids.take(Some(0x8000_0100), |_| false), Some(0x8000_0100));
        assert_eq!(ids.write_to_save(), [(1, 0x4000_0050), (0, 701), (2, 0x8000_0100)]);
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0) over the pools `CreateIdPools` (0x004D59A0) makes: each cursor one below its
    /// pool's base (`IdPool::IdPool` 0x004D5920).
    #[test]
    fn world_database_write_to_save_0x004d5ad0_writes_a_fresh_databases_starting_cursors() {
        assert_eq!(
            WorldIds::default().write_to_save(),
            [(1, 0x3FFF_FFFF), (0, 0), (2, 0x7FFF_FFFF)]
        );
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0) only reads the pools, and what it writes goes back through `ReadFromSave`
    /// (0x004D5D00) into the same three cursors, the list's order notwithstanding.
    #[test]
    fn world_database_write_to_save_0x004d5ad0_leaves_the_pools_and_reads_back() {
        let cursors = [700, 0x4000_0050, 0x8000_0009];
        let ids = ids_with_cursors(cursors);
        let written = ids.write_to_save();
        assert_eq!(ids.cursors(), cursors);
        assert_eq!(ids.write_to_save(), written);
        let mut back = WorldIds::default();
        for (pool, cursor) in written {
            back.load(pool, cursor);
        }
        assert_eq!(back.cursors(), cursors);
    }

    /// `IdPool::Save` (0x004D5A20), 0x004D5A26-0x004D5A34: the entry's pool number (0x4075) is the group its caller passes,
    /// here each of [`SAVE_POOL_ORDER`], so the entry's number names the pool whose cursor sits beside it.
    #[test]
    fn id_pool_save_0x004d5a20_writes_the_callers_group_as_the_pool_number() {
        let ids = ids_with_cursors([5, 0x4000_0007, 0x8000_0003]);
        for (entry, (pool, cursor)) in ids.write_to_save().into_iter().enumerate() {
            assert_eq!(pool, SAVE_POOL_ORDER[entry], "entry {entry}");
            assert_eq!(cursor, ids.cursors()[pool as usize], "entry {entry}");
        }
    }

    /// `IdPool::Save` (0x004D5A20), 0x004D5A39-0x004D5A44: the entry's cursor (0x4076) is the pool's +8 as it stands, the
    /// last id the pool handed out or was moved up to, and saving moves no cursor.
    #[test]
    fn id_pool_save_0x004d5a20_writes_the_pools_current_cursor() {
        let mut ids = WorldIds::default();
        assert_eq!(ids.take(None, |_| false), Some(1));
        assert_eq!(ids.take(None, |_| false), Some(2));
        assert_eq!(ids.take(Some(0x4000_0020), |_| false), Some(0x4000_0020));
        let written = ids.write_to_save();
        assert_eq!(written, [(1, 0x4000_0020), (0, 2), (2, 0x7FFF_FFFF)]);
        assert_eq!(ids.cursors(), [2, 0x4000_0020, 0x7FFF_FFFF], "saving moves no cursor");
        // The next id after the save follows on from the cursor written.
        assert_eq!(ids.take(None, |_| false), Some(3));
        assert_eq!(ids.write_to_save()[1], (0, 3));
    }

    /// `IdPool::DefineSaveStruct` (0x004D64C0): a saved pool entry is two fields and no more, declared pool number first
    /// (0x4075, `AddField` at 0x004D6522) and cursor second (0x4076, `AddField` at 0x004D6539). The pool's range is not in
    /// it: pools of different ranges write entries of the same shape, told apart only by number and cursor.
    #[test]
    fn id_pool_define_save_struct_0x004d64c0_an_entry_is_the_pool_number_then_the_cursor() {
        let cursors = [700, 0x4000_0050, 0x8000_0009];
        let written = ids_with_cursors(cursors).write_to_save();
        for (entry, saved) in written.into_iter().enumerate() {
            let (number, cursor): (u32, u32) = saved;
            assert_eq!(
                number, SAVE_POOL_ORDER[entry],
                "entry {entry}: the first field is the pool number"
            );
            assert_eq!(
                cursor, cursors[number as usize],
                "entry {entry}: the second field is the cursor"
            );
        }
        // The two fields are all a pool needs back: read in that order, they restore every cursor.
        let mut back = WorldIds::default();
        for (number, cursor) in written {
            back.load(number, cursor);
        }
        assert_eq!(back.cursors(), cursors);
    }

    /// `IdPool::DefineSaveStruct` (0x004D64C0): both fields are type 4, a 4-byte unsigned (`MOV dword ptr [EAX], 0x4` at
    /// 0x004D651C and 0x004D6533), so a cursor above the signed range goes through the save whole, up to the last id the
    /// third pool can hold a cursor at (one below its limit 0xFFFFFFFE, `IdPool::Load` 0x004D5CD0).
    #[test]
    fn id_pool_define_save_struct_0x004d64c0_both_fields_are_whole_unsigned_32_bit() {
        let top = 0xFFFF_FFFD_u32;
        let ids = ids_with_cursors([0x3FFF_FFFE, 0x7FFF_FFFE, top]);
        let written = ids.write_to_save();
        assert_eq!(written, [(1, 0x7FFF_FFFE), (0, 0x3FFF_FFFE), (2, top)]);
        assert!(
            written[2].1 > i32::MAX as u32,
            "the cursor is unsigned, not a negative number"
        );
        let mut back = WorldIds::default();
        for (number, cursor) in written {
            back.load(number, cursor);
        }
        assert_eq!(back.cursors(), [0x3FFF_FFFE, 0x7FFF_FFFE, top]);
    }
}

/// Contracts of an area's creatures as a saved game brings them back (`CCArea::ReadFromSave` 0x006882C0), through core's
/// public API alone (#438).
#[cfg(test)]
mod area_load_tests {
    use crate::world::area::names;
    use crate::world::area_index::CreatureSelection;

    /// `CCArea::ReadCreatureList` (0x00683820): the area's minimum importance comes from the graphics detail
    /// (ClientOptions +0x4F0, `VideoOptions.GraphicsDetailLevel`, default 3), not the difficulty. A save made at 1, the
    /// Korcari Wilds' with its importance-1 squirrels, keeps them at the default detail and drops them at a low one, reading no
    /// file either way.
    #[test]
    fn read_creature_list_0x00683820_keeps_a_saves_detail_creatures_at_high_graphics_detail() {
        let default_detail = CreatureSelection::of(3, Some(Some(1)));
        assert!(default_detail.keeps_saved(Some(1)) && default_detail.keeps_saved(Some(0)));
        assert!(
            default_detail.file.is_none(),
            "a save made at 1 reads none of the file's creatures"
        );
        let low = CreatureSelection::of(1, Some(Some(1)));
        assert!(!low.keeps_saved(Some(1)) && low.keeps_saved(Some(0)) && low.file.is_none());
    }

    /// `CCArea::ReadCreatureList` (0x00683820): a new area makes its importance-1 creatures only at detail 2 or more; a save made
    /// at 0 loaded at a high detail keeps its own and takes only the importance-1 ones from the file, so none is made twice; a
    /// save with no minimum keeps everything it holds.
    #[test]
    fn read_creature_list_0x00683820_never_makes_a_saved_creature_twice() {
        let (low, high) = (CreatureSelection::of(1, None), CreatureSelection::of(2, None));
        assert!(low.makes_from_file(Some(0)) && !low.makes_from_file(Some(1)));
        assert!(high.makes_from_file(Some(0)) && high.makes_from_file(Some(1)));
        assert!(
            !high.makes_from_file(None),
            "a file's creature with no importance is not made"
        );
        let up = CreatureSelection::of(3, Some(Some(0)));
        assert!(up.keeps_saved(Some(0)) && !up.keeps_saved(Some(1)) && up.keeps_saved(None));
        assert!(up.makes_from_file(Some(1)) && !up.makes_from_file(Some(0)));
        assert!(CreatureSelection::of(1, Some(Some(0))).file.is_none());
        let old = CreatureSelection::of(1, Some(None));
        assert!(old.keeps_saved(Some(1)) && old.file.is_none() && old.area_min == -1);
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x0068389C-0x006838B2): the area's minimum importance (+0x23C) is 1 at graphics
    /// detail 2 or more, else 0.
    #[test]
    fn read_creature_list_0x00683820_area_minimum_is_1_from_detail_2() {
        for (detail, min) in [(0, 0), (1, 0), (2, 1), (3, 1)] {
            assert_eq!(CreatureSelection::of(detail, None).area_min, min, "detail {detail}");
        }
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x006838CF): an area with no save struct keeps no saved creature and reads its
    /// file with (area minimum, mode 0).
    #[test]
    fn read_creature_list_0x00683820_new_area_reads_its_file_at_its_minimum() {
        let low = CreatureSelection::of(1, None);
        assert_eq!((low.saved, low.file, low.area_min), (None, Some((0, 0)), 0));
        let high = CreatureSelection::of(3, None);
        assert_eq!((high.saved, high.file, high.area_min), (None, Some((1, 0)), 1));
        assert!(!high.keeps_saved(Some(0)) && !high.keeps_saved(None));
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x00683B7F): a file's creature whose Importance field is missing is not made,
    /// whatever the filter.
    #[test]
    fn read_creature_list_0x00683820_file_creature_without_importance_is_not_made() {
        for sel in [
            CreatureSelection::of(1, None),
            CreatureSelection::of(3, None),
            CreatureSelection::of(3, Some(Some(0))),
            CreatureSelection::of(3, Some(Some(7))),
        ] {
            assert!(!sel.makes_from_file(None), "{sel:?}");
        }
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x0068396F-0x00683985): a save with no AreaMinImportance, or one at -1, keeps
    /// every creature through (1, 0), reads no file, and leaves the area's minimum at -1, at any detail.
    #[test]
    fn read_creature_list_0x00683820_save_without_minimum_keeps_everything() {
        for marker in [None, Some(-1)] {
            for detail in [1, 3] {
                let sel = CreatureSelection::of(detail, Some(marker));
                assert_eq!(
                    (sel.saved, sel.file, sel.area_min),
                    (Some((1, 0)), None, -1),
                    "{marker:?} at {detail}"
                );
                assert!(sel.keeps_saved(Some(0)) && sel.keeps_saved(Some(1)));
                assert!(!sel.makes_from_file(Some(0)) && !sel.makes_from_file(Some(1)));
            }
        }
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x00683938-0x00683985): a save made at 1 keeps what the area's minimum now
    /// lets by, (min, 0), and reads no file.
    #[test]
    fn read_creature_list_0x00683820_save_at_1_filters_by_the_current_minimum() {
        let high = CreatureSelection::of(2, Some(Some(1)));
        assert_eq!((high.saved, high.file, high.area_min), (Some((1, 0)), None, 1));
        let low = CreatureSelection::of(1, Some(Some(1)));
        assert_eq!((low.saved, low.file, low.area_min), (Some((0, 0)), None, 0));
        assert!(low.keeps_saved(Some(0)) && !low.keeps_saved(Some(1)));
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x00683947-0x00683968): a save made at 0 keeps its importance-0 creatures; at
    /// minimum 1 it takes the file's importance-1 ones through (1, 1), at minimum 0 none of the file's.
    #[test]
    fn read_creature_list_0x00683820_save_at_0_adds_only_the_files_importance_1() {
        let high = CreatureSelection::of(3, Some(Some(0)));
        assert_eq!((high.saved, high.file, high.area_min), (Some((0, 0)), Some((1, 1)), 1));
        assert!(high.keeps_saved(Some(0)) && !high.keeps_saved(Some(1)));
        assert!(high.makes_from_file(Some(1)) && !high.makes_from_file(Some(0)));
        let low = CreatureSelection::of(1, Some(Some(0)));
        assert_eq!((low.saved, low.file, low.area_min), (Some((0, 0)), None, 0));
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x0068396A to 0x00683989): a save made at any other value keeps none of its
    /// importance-0 or -1 creatures, (-1, -1), and reads the file as a new area does.
    #[test]
    fn read_creature_list_0x00683820_save_at_another_value_reads_the_file_as_new() {
        for marker in [2, 5, -2] {
            for detail in [1, 3] {
                let sel = CreatureSelection::of(detail, Some(Some(marker)));
                let new = CreatureSelection::of(detail, None);
                assert_eq!(sel.saved, Some((-1, -1)));
                assert_eq!((sel.file, sel.area_min), (new.file, new.area_min));
                assert!(!sel.keeps_saved(Some(0)) && !sel.keeps_saved(Some(1)));
            }
        }
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x00683A24 `JZ 0x00683a41`): a saved creature with no importance (the -1 default)
    /// skips the filter and is kept, whatever the save's marker.
    #[test]
    fn read_creature_list_0x00683820_saved_creature_without_importance_is_kept() {
        for marker in [None, Some(-1), Some(0), Some(1), Some(4)] {
            for detail in [1, 3] {
                assert!(
                    CreatureSelection::of(detail, Some(marker)).keeps_saved(None),
                    "{marker:?} at {detail}"
                );
            }
        }
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x006839FC-0x00683A03): a saved creature whose id the world already holds (a
    /// party member) is not made again; one it does not hold is.
    #[test]
    fn read_creature_list_0x00683820_skips_a_saved_creature_the_world_holds() {
        let mut world = crate::world::World::default();
        let member = world.add(
            crate::world::state::object::ObjectType::Creature,
            "alistair",
            "gen00fl_alistair",
            0,
            crate::math::Vec3::new(0.0, 0.0, 0.0),
        );
        assert!(!crate::world::area_index::saved_creature_is_made(&world, member));
        assert!(crate::world::area_index::saved_creature_is_made(&world, member + 1000));
    }

    /// `CCArea::ReadCreatureList` (0x00683820): the area's list holds the save's kept creatures first, in the save's order (the
    /// loop at 0x006839B0), then the file's made ones, in the file's (0x00683B30).
    #[test]
    fn read_creature_list_0x00683820_lists_saved_creatures_before_the_files() {
        let sel = CreatureSelection::of(3, Some(Some(0)));
        let saved = [("s1", Some(0)), ("s2", Some(1)), ("s3", None), ("s4", Some(0))];
        let file = [("f1", Some(1)), ("f2", Some(0)), ("f3", Some(1)), ("f4", None)];
        let names: Vec<&str> = sel.choose(saved, file, |c| c.1).into_iter().map(|c| c.0).collect();
        assert_eq!(names, ["s1", "s3", "s4", "f1", "f3"]);
    }

    /// `CCArea::ReadCreatureList` (0x00683820, 0x00683B9A-0x00683BA1): a file's creature is made only where
    /// `ImportanceFilterMatches` passes its Importance with the file's filter, and none is where the function jumps past the
    /// file's loop (the minimum's local at -1: 0x00683AE5 `CMP dword ptr [ESP + 0x1c],-0x1`, 0x00683AEA `JZ 0x00683c4b`).
    #[test]
    fn read_creature_list_0x00683820_makes_the_files_creatures_the_filter_passes() {
        let file = [("f0", Some(0)), ("f1", Some(1)), ("f2", Some(2)), ("f3", Some(-1))];
        let made = |sel: CreatureSelection| -> Vec<&str> {
            let none: [(&str, Option<i32>); 0] = [];
            sel.choose(none, file, |c| c.1).into_iter().map(|c| c.0).collect()
        };
        assert_eq!(made(CreatureSelection::of(1, None)), ["f0"]);
        assert_eq!(made(CreatureSelection::of(2, None)), ["f0", "f1"]);
        assert_eq!(made(CreatureSelection::of(2, Some(Some(0)))), ["f1"]);
        for unread in [
            CreatureSelection::of(3, Some(None)),
            CreatureSelection::of(3, Some(Some(-1))),
            CreatureSelection::of(3, Some(Some(1))),
            CreatureSelection::of(1, Some(Some(0))),
        ] {
            assert!(made(unread).is_empty(), "{unread:?}");
        }
    }

    /// `CCObject::LoadFromStruct` (0x00698ED0, 0x00699366-0x0069939D): a saved object's tag is the save's, and where the save
    /// wrote none, its saved TemplateResRef; no tag from the area's file ever stands in.
    #[test]
    fn load_from_struct_0x00698ed0_tags_an_untagged_saved_object_by_its_template() {
        assert_eq!(names("pre200cr_wolf", "").1, "pre200cr_wolf");
        assert_eq!(names("pre200cr_wolf", "pre200cr_wolf_t12").1, "pre200cr_wolf_t12");
    }
}
