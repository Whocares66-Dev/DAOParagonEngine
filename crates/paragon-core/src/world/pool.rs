//! The areas' creature pools: creatures made once, kept out of the world, and lent out by `CreateObject` (#417).
//!
//! What the exe has (GOG, read 2026-11-05):
//! - `CCArea::CreatePool` (0x00687410, over the script's `CreatePool` 0x006598D0): in the loading mode (9) only, for a
//!   size of 1 to 50 and a template that has no pool in the area yet, a vector of `size` slots, each -1, in the area's
//!   map at +0x1D0 by the template's name (the resource's string, with its extension).
//! - `CCArea::CreatePoolCreatures` (0x00687570), at the area load's step 5 (0x006C9186,
//!   `GameModeLoading::AreaLoadSteps`, for the controlled creature's area, after the step's world update): for each
//!   pool, each slot still -1 gets a creature made from the template at (65505, 65505, 0), its id put in the slot, its
//!   pool reference ensured (`CreaturePoolRef::Ensure` 0x0069FCC0: a `CreaturePool`, 0x20 bytes, name and the available
//!   byte at +0x1C, true from its constructor 0x0069F870), tagged `pool_<resref without extension><index>`, and
//!   `SetActive(false)` (slot 0x140), which makes it available
//!   ([`set_active`](crate::world::objects::script_commands::set_active)).
//! - `CCArea::AddPooledObject` (0x00687360, from `SetLocation` 0x006B6E0B): with a pool name, the id is appended to the
//!   pool's vector unless it is in it (`FindOrAppend` 0x0076B540 = `VectorIndexOf`, else `push_back`), the vector made
//!   empty when the name has none. It never fills a -1 slot: a save's pool members are appended in the order the area's
//!   creatures load, and a pool already open makes `CreatePool` refuse.
//!
//! Slots are compared as the exe does: ids, -1 for none.

use super::World;
use crate::math::Vec3;

/// A pool's slot not yet filled (`CCArea::CreatePool` writes -1).
pub const EMPTY_SLOT: u32 = u32::MAX;

/// Where `CCArea::CreatePoolCreatures` (0x00687570) makes its creatures (65505, 65505, 0): away from every area.
pub const PARKING: Vec3 = Vec3::new(65505.0, 65505.0, 0.0);

/// A creature's pool reference (`CCCreature` +0xB60, a `CreaturePool`): its pool's name, the pool's key as `CreatePool`
/// made it ([`pool_key`], `arl101cr_undead.utc`; a save keeps it, 0x405E, and so does `GetResRef` of a pooled creature,
/// whose +0x1CC is the resref `CreatePoolCreatures` made it from, 0x006A27B0), and whether it may be taken (+0x1C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolRef {
    pub name: String,
    pub available: bool,
}

/// One area's pool of a template (`CCArea` +0x1D0's map entry).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AreaPool {
    pub(crate) area: u32,
    /// The pool's key ([`pool_key`]): the map's text, which `CreatePoolCreatures` (0x00687570) makes its creatures
    /// from, names their pool references with and cuts their tags from.
    name: String,
    slots: Vec<u32>,
}

/// The longest a resource name is kept (`CResRef::SetFromWString` 0x00A2A220 copies at most 0x20 characters).
pub const RESREF_LEN: usize = 0x20;

/// A template's name as the pools key it: the script's string made a `CResRef` (`CResRef::FromWString` 0x00A2A2B0,
/// called by `CREATEPOOL` 0x006598D0 and the script's CreateObject) and turned back to text (`ResRef::ToString`
/// 0x00A29EE0): lower case, at most [`RESREF_LEN`] characters, its extension kept. The pool map (+0x1D0) keys that
/// exact text (`CCArea::CreatePool` 0x00687410 at 0x0068749B, and `CreateObject`'s lookup), so `wolf` and `wolf.utc`
/// are two pools.
pub fn pool_key(name: &str) -> String {
    name.chars().take(RESREF_LEN).map(|c| c.to_ascii_lowercase()).collect()
}

/// `Crc32Wide`'s start value and the reflected polynomial of its table (0x00AF07E0, whose entry 1 is 0x77073096): `OR
/// EAX,-1` at 0x004CA9A4.
pub(crate) const CRC_START: u32 = u32::MAX;
pub(crate) const CRC_POLYNOMIAL: u32 = -306_674_912_i32 as u32; // entry 0x80 of the table at 0x00AF09E0 (0x00AF07E0 + 0x80 * 4), 0xEDB88320
/// An insert grows the map when `maxidx <= size / 4` (0x004C6A5B: `maxidx <= (size) >> 2`).
const MAP_LOAD_SHIFT: u32 = 2; // 0x004C6A50
/// The mask doubles as `2 mask + 1` (0x004C6A8F).
const MASK_GROWTH_FACTOR: u32 = 2; // 0x004C6A8F

/// `Crc32Wide` (0x004CA9A0): the standard CRC-32 (the table at 0x00AF07E0 starts 0, 0x77073096) over the characters'
/// two bytes each, low byte first, which `StringMap` hashes its keys with.
pub(crate) fn crc_32_wide(key: &[u16]) -> u32 {
    let mut crc = CRC_START;
    for byte in key.iter().flat_map(|c| c.to_le_bytes()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ CRC_POLYNOMIAL
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// The order a `StringMap` (`stdext::hash_map<wstring, void*>`, `CCArea` +0x1D0) lists its keys in, which
/// `CreatePoolCreatures` (0x00687570) walks: the keys given in the order they were inserted (`CCArea::CreatePool`). The
/// map is MSVC 8's: one list, the nodes grouped by bucket, a bucket's in the order of the key's characters (the loop at
/// 0x004C6E40), the bucket the key's CRC masked (`& mask`, +0x20; an index from `maxidx`, +0x24, up folded by `- 1 -
/// (mask >> 1)`). The constructor (0x00849EA0) starts both at 1. An insert (`FUN_004C6A50`) first grows the table when
/// `maxidx <= size / 4` (0x004C6A5B): the mask doubles (`2 mask + 1`) when below `maxidx`, the bucket `maxidx - 1 -
/// (mask >> 1)` has the nodes whose masked CRC is no longer its own moved to the list's end, in order, and `maxidx`
/// rises by one. Returns the indices of `keys`. (The table's vector, 9 entries at the start, is not grown past `maxidx`
/// 7, 28 keys; a map of more is ordered as if it could be.)
pub fn string_map_order(keys: &[String]) -> Vec<usize> {
    let units: Vec<Vec<u16>> = keys.iter().map(|k| k.encode_utf16().collect()).collect();
    let crcs: Vec<u32> = units.iter().map(|k| crc_32_wide(k)).collect();
    let (mut mask, mut maxidx) = (1u32, 1u32);
    let bucket = |crc: u32, mask: u32, maxidx: u32| {
        let b = crc & mask;
        if maxidx <= b { b - 1 - (mask >> 1) } else { b }
    };
    let mut list: Vec<usize> = Vec::new();
    for i in 0..keys.len() {
        if maxidx as usize <= list.len() >> MAP_LOAD_SHIFT {
            let old = (mask, maxidx);
            if mask < maxidx {
                mask = mask * MASK_GROWTH_FACTOR + 1;
            }
            let split = maxidx - 1 - (mask >> 1);
            let in_split = |j: usize| bucket(crcs[j], old.0, old.1) == split;
            let (keep, moved): (Vec<usize>, Vec<usize>) = list
                .iter()
                .copied()
                .partition(|&j| !in_split(j) || crcs[j] & mask == split);
            list = keep;
            list.extend(moved);
            maxidx += 1;
        }
        let b = bucket(crcs[i], mask, maxidx);
        let at = list
            .iter()
            .position(|&j| (bucket(crcs[j], mask, maxidx), &units[j]) > (b, &units[i]))
            .unwrap_or(list.len());
        list.insert(at, i);
    }
    list
}

impl World {
    /// `CCArea::CreatePool` (0x00687410): the pool of the template in the area, `size` slots empty. Refused (false)
    /// outside the loading mode, for a size outside 1 to 50 and for a template that already has a pool there.
    pub fn create_pool(&mut self, area: u32, name: &str, size: i32) -> bool {
        let key = pool_key(name);
        if self.game_mode_controller().mode() != crate::gui::GameMode::Loading
            || !(1..=50).contains(&size)
            || self.pool(area, &key).is_some()
        {
            return false;
        }
        self.creature_pools_mut().pools.push(AreaPool {
            area,
            name: key,
            slots: vec![EMPTY_SLOT; size as usize],
        });
        true
    }

    /// The area's pool of a template: its slots in order (empty ones are [`EMPTY_SLOT`]), none when the area has no
    /// pool of it.
    pub fn pool(&self, area: u32, name: &str) -> Option<&[u32]> {
        let key = pool_key(name);
        self.creature_pools()
            .pools
            .iter()
            .find(|p| p.area == area && p.name == key)
            .map(|p| p.slots.as_slice())
    }

    /// `CreaturePoolRef::Ensure` (0x0069FCC0): a creature without a pool reference gets one, available (0x0069F870).
    pub fn ensure_pool_ref(&mut self, id: u32, name: &str) {
        if let Some(c) = self.creature_mut(id)
            && c.pool.is_none()
        {
            c.pool = Some(PoolRef {
                name: name.to_owned(),
                available: true,
            });
        }
    }

    /// `CreaturePoolRef::SetAvailable` (0x0069E300): nothing for a creature without a pool reference.
    pub fn set_pool_available(&mut self, id: u32, available: bool) {
        if let Some(p) = self.creature_mut(id).and_then(|c| c.pool.as_mut()) {
            p.available = available;
        }
    }

    /// Part of `CreaturePoolRef::GetAvailable`: `CreaturePoolRef::GetAvailable` (0x0069E310): false for a creature
    /// without one.
    pub fn get_pool_available(&self, id: u32) -> bool {
        self.creature(id)
            .and_then(|c| c.pool.as_ref())
            .is_some_and(|p| p.available)
    }

    /// `CCArea::AddPooledObject` (0x00687360): the creature, through its pool reference's name, joins the area's pool
    /// of it (made empty where the area has none), appended unless already in it. Nothing for a creature with no pool
    /// or a nameless one.
    pub fn add_pooled_object(&mut self, area: u32, id: u32) {
        let Some(name) = self
            .creature(id)
            .and_then(|c| c.pool.as_ref())
            .map(|p| p.name.clone())
            .filter(|n| !n.is_empty())
        else {
            return;
        };
        let key = pool_key(&name);
        let at = if let Some(at) = self
            .creature_pools()
            .pools
            .iter()
            .position(|p| p.area == area && p.name == key)
        {
            at
        } else {
            self.creature_pools_mut().pools.push(AreaPool {
                area,
                name: key,
                slots: Vec::new(),
            });
            self.creature_pools().pools.len() - 1
        };
        let slots = &mut self.creature_pools_mut().pools[at].slots;
        if !slots.contains(&id) {
            slots.push(id);
        }
    }

    /// Removes `id` from any creature pool belonging to `area` (e.g. when a pooled creature leaves that area).
    pub fn remove_pooled_object(&mut self, area: u32, id: u32) {
        for pool in &mut self.creature_pools_mut().pools {
            if pool.area == area {
                pool.slots.retain(|&slot| slot != id);
            }
        }
    }

    /// The first creature of the area's pool of the template that exists, is still in `area`, and is available
    /// (`CCArea::CreateObject` 0x00687830's loop over the slots, `GetCreatureById` non-null and `GetAvailable`).
    pub fn first_available_pooled(&self, area: u32, name: &str) -> Option<u32> {
        self.pool(area, name)?.iter().copied().find(|&id| {
            self.place(id).is_some_and(|p| p.area == area)
                && self
                    .creature(id)
                    .and_then(|c| c.pool.as_ref())
                    .is_some_and(|p| p.available)
        })
    }

    /// The slots `CreatePoolCreatures` fills for an area, in the order it walks them: each pool of the area, in the
    /// order the area's `StringMap` lists them ([`string_map_order`]), by its key (the node's string at +0x8, copied at
    /// 0x0068762A), with its empty slots' indices.
    pub(crate) fn empty_pool_slots(&self, area: u32) -> Vec<(String, Vec<usize>)> {
        let pools: Vec<&AreaPool> = self.creature_pools().pools.iter().filter(|p| p.area == area).collect();
        let keys: Vec<String> = pools.iter().map(|p| p.name.clone()).collect();
        string_map_order(&keys) // CALL 0x005CB4B3 in 0x005CB460 (`StringMap::Insert`) is the insert it models
            .into_iter()
            .map(|i| pools[i])
            .map(|p| {
                (
                    p.name.clone(),
                    p.slots
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| **s == EMPTY_SLOT)
                        .map(|(i, _)| i)
                        .collect(),
                )
            })
            .collect()
    }

    /// A slot filled with the creature made for it.
    pub(crate) fn fill_pool_slot(&mut self, area: u32, name: &str, index: usize, id: u32) {
        let key = pool_key(name);
        if let Some(slot) = self
            .creature_pools_mut()
            .pools
            .iter_mut()
            .find(|p| p.area == area && p.name == key)
            .and_then(|p| p.slots.get_mut(index))
        {
            *slot = id;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// `CResRef::FromWString` (0x00A2A2B0) as the pools key a name.
    #[test]
    fn from_wstring_0x00a2a2b0_lowers_and_cuts_the_name() {
        let long = format!("{}{}", "B".repeat(RESREF_LEN), "XYZ");
        let exact = "c".repeat(RESREF_LEN);
        let one_short = "d".repeat(RESREF_LEN - 1);
        // (case, the name, its key)
        let cases = [
            // It lowers each character it copies (`tolower` at 0x00A2A283), so names that differ only in case are one
            // resref.
            ("lowered", "Arl101Cr_Undead", "arl101cr_undead".to_owned()),
            ("lowered, all capitals", "WOLF", "wolf".to_owned()),
            ("lowered, other characters kept", "a_B-9", "a_b-9".to_owned()),
            // It copies at most 0x20 characters (the loop's bound at 0x00A2A250..0x00A2A25E): a longer name is cut to
            // its first [`RESREF_LEN`], and one of exactly that length is kept whole.
            ("cut to RESREF_LEN", long.as_str(), "b".repeat(RESREF_LEN)),
            ("RESREF_LEN kept whole", exact.as_str(), exact.clone()),
            ("one short kept whole", one_short.as_str(), one_short.clone()),
            // Of an empty string it is the empty resref: the name is zeroed (0x00A2A230..0x00A2A246) and no character
            // copied (JBE 0x00A2A249).
            ("empty", "", String::new()),
            // An extension is copied like any other character, so `wolf` and `wolf.utc` are two resrefs.
            ("the extension kept", "Wolf.UTC", "wolf.utc".to_owned()),
        ];
        for (case, name, key) in cases {
            assert_eq!(pool_key(name), key, "{case}");
        }
        assert_ne!(pool_key("wolf.utc"), pool_key("wolf"));
    }

    /// `Crc32Wide` (0x004CA9A0) is the standard CRC-32 (table 0x00AF07E0) over two bytes per character: a length of 0
    /// reads no byte (JZ 0x004CA9F9), so the start value 0xFFFFFFFF is inverted to 0; one U+0000 is the CRC-32 of two
    /// zero bytes, 0x41D912FF; the lowered `Spider` is the literal 0x9378FA6A compared at 0x006B6445, which only the
    /// low byte first (0x004CA9C0, then 0x004CA9CE) gives, and no case is folded: `Spider` is not it.
    #[test]
    fn crc_32_wide_is_the_crc_32_of_each_characters_two_bytes_low_first() {
        assert_eq!(crc_32_wide(&[]), 0);
        assert_eq!(crc_32_wide(&[0]), 0x41D9_12FF);
        assert_eq!(crc_32_wide(&wide("spider")), 0x9378_FA6A);
        let swapped: Vec<u16> = wide("spider").iter().map(|c| c.swap_bytes()).collect();
        assert_ne!(crc_32_wide(&swapped), 0x9378_FA6A);
        assert_ne!(crc_32_wide(&wide("Spider")), 0x9378_FA6A);
        assert_ne!(crc_32_wide(&wide("Spider")), crc_32_wide(&wide("spider")));
    }

    /// `Crc32Wide` (0x004CA9A0): the high byte of each character is hashed (0x004CA9CE), so U+0041 and U+0141 differ;
    /// it counts characters, not stopping at a NUL (0x004CA9C0..0x004CA9F5): an embedded or trailing U+0000 changes the
    /// hash.
    #[test]
    fn crc_32_wide_hashes_every_byte_of_every_character_nuls_too() {
        assert_ne!(crc_32_wide(&[0x0041]), crc_32_wide(&[0x0141]));
        assert_ne!(crc_32_wide(&[0x0141]), crc_32_wide(&[0x4101]));
        let a = crc_32_wide(&wide("ab"));
        assert_ne!(crc_32_wide(&[0x61, 0, 0x62]), a);
        assert_ne!(crc_32_wide(&[0x61, 0x62, 0]), a);
        assert_ne!(crc_32_wide(&[0x61, 0]), crc_32_wide(&[0x61]));
    }

    /// Moving a pooled creature out of area A into area B removes its slot from area A's pool, and
    /// `first_available_pooled` never hands out a creature whose current area differs from the queried area.
    #[test]
    fn pooled_creature_transferred_to_another_area_is_not_reused_by_old_area() {
        use crate::game::Game;
        use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, class_set_location};
        use crate::world::state::object::ObjectType;

        let mut world = World::default();
        let area_a = world.add(ObjectType::Area, "area_a", "area_a", world.module(), Vec3::ZERO);
        let area_b = world.add(ObjectType::Area, "area_b", "area_b", world.module(), Vec3::ZERO);
        let wolf = world.add(ObjectType::Creature, "wolf", "wolf", area_a, Vec3::ZERO);
        world.ensure_pool_ref(wolf, "wolf.utc");
        world.add_pooled_object(area_a, wolf);
        assert_eq!(world.first_available_pooled(area_a, "wolf.utc"), Some(wolf));

        // Transferring the pooled creature to area B removes it from area A's pool and adds it to area B's.
        {
            let mut game = Game::bare(&mut world);
            class_set_location(&mut game, wolf, area_b, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
        }
        assert_eq!(world.first_available_pooled(area_a, "wolf.utc"), None);
        assert!(
            !world.pool(area_a, "wolf.utc").unwrap_or(&[]).contains(&wolf),
            "old area's pool must drop departed creature"
        );
        assert_eq!(world.first_available_pooled(area_b, "wolf.utc"), Some(wolf));

        // Even if a stale slot remains in area A (e.g. from a save), area mismatch rejects it.
        world.add_pooled_object(area_a, wolf);
        assert_eq!(world.first_available_pooled(area_a, "wolf.utc"), None);
    }
}
