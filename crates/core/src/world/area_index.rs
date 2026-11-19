//! An area's own indexes as rules on plain data (the exe's CCArea and WorldDatabase): the search of the X-sorted object list that
//! spatial queries walk, the team maps, the door pairs between rooms, the importance filter, and a world database's id pool. The host keeps the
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

/// An area's creature filter (`CCArea`): what the importance of the creatures it takes from its file and a save is held to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreatureFilter {
    /// The minimum importance (+0x23C): set by the area's choice of its creatures (`CCArea::ReadCreatureList` 0x00683820,
    /// [`CreatureSelection::area_min`]); none before it. A save writes it as `AreaMinImportance` (`CCArea::WriteToSave`
    /// 0x00683C80, the field 0x3E94 at 0x00684092).
    pub min_importance: Option<i32>,
}

crate::record! { CreatureFilter {
    min_importance: MaybeInt, save AREA_MIN_CREATURE_IMPORTANCE I32;
} }

impl crate::world::World {
    /// `area`'s creature filter, as made where its lists hold nothing yet.
    pub fn creature_filter(&self, area: u32) -> CreatureFilter {
        self.area_lists(area).map(|a| a.creature_filter).unwrap_or_default()
    }

    /// `area`'s minimum importance set, as its choice of its creatures leaves it (`CCArea::ReadCreatureList` 0x00683820).
    pub fn set_min_importance(&mut self, area: u32, min: i32) {
        self.area_entry(area).creature_filter.min_importance = Some(min);
    }
}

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
#[derive(Clone, Default, Debug)]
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

    /// An object given another id (a load's rekey): its entries follow.
    pub fn rekey(&mut self, old: u32, new: u32) {
        for id in self.teams.values_mut().flatten().filter(|id| **id == old) {
            *id = new;
        }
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
    /// when the pool is full (the exe's -1). An id of -1 ([`crate::vm::value::OBJECT_INVALID`](crate::scripting::value::OBJECT_INVALID)) is none asked for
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
