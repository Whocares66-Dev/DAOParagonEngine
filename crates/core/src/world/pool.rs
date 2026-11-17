//! The areas' creature pools: creatures made once, kept out of the world, and lent out by `CreateObject` (#417).
//!
//! What the exe has (GOG, read 2026-11-05):
//! - `CCArea::CreatePool` (0x00687410, over the script's `CreatePool` 0x006598D0): in the loading mode (9) only, for a size of 1 to
//!   50 and a template that has no pool in the area yet, a vector of `size` slots, each -1, in the area's map at +0x1D0 by the
//!   template's name (the resource's string, with its extension).
//! - `CCArea::CreatePoolCreatures` (0x00687570), at the area load's step 5 (0x006C9186, `GameModeLoading::AreaLoadSteps`, for the
//!   controlled creature's area, after the step's world update): for each pool, each slot still -1 gets a creature made from the
//!   template at (65505, 65505, 0), its id put in the slot, its pool reference ensured (`CreaturePoolRef::Ensure` 0x0069FCC0: a
//!   `CreaturePool`, 0x20 bytes, name and the available byte at +0x1C, true from its constructor 0x0069F870), tagged
//!   `pool_<resref without extension><index>`, and `SetActive(false)` (slot 0x140), which makes it available
//!   ([`World::set_active`]).
//! - `CCArea::AddPooledObject` (0x00687360, from `SetLocation` 0x006B6E0B): with a pool name, the id is appended to the pool's vector
//!   unless it is in it (`FindOrAppend` 0x0076B540 = `VectorIndexOf`, else `push_back`), the vector made empty when the name has none.
//!   It never fills a -1 slot: a save's pool members are appended in the order the area's creatures load, and a pool already open
//!   makes `CreatePool` refuse.
//!
//! Slots are compared as the exe does: ids, -1 for none.

use super::World;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// A pool's slot not yet filled (`CCArea::CreatePool` writes -1).
pub const EMPTY_SLOT: u32 = u32::MAX;

/// Where `CCArea::CreatePoolCreatures` (0x00687570) makes its creatures (65505, 65505, 0): away from every area.
pub const PARKING: Vec3 = Vec3::new(65505.0, 65505.0, 0.0);

/// A creature's pool reference (`CCCreature` +0xB60, a `CreaturePool`): its pool's name, the pool's key as `CreatePool` made it
/// ([`pool_key`], `arl101cr_undead.utc`; a save keeps it, 0x405E, and so does `GetResRef` of a pooled creature, whose +0x1CC is the resref
/// `CreatePoolCreatures` made it from, 0x006A27B0), and whether it may be taken (+0x1C).
#[derive(Clone, Debug, PartialEq)]
pub struct PoolRef {
    pub name: String,
    pub available: bool,
}

/// One area's pool of a template (`CCArea` +0x1D0's map entry).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AreaPool {
    area: u32,
    /// The pool's key ([`pool_key`]): the map's text, which `CreatePoolCreatures` (0x00687570) makes its creatures from, names
    /// their pool references with and cuts their tags from.
    name: String,
    slots: Vec<u32>,
}

/// The longest a resource name is kept (`CResRef::SetFromWString` 0x00A2A220 copies at most 0x20 characters).
pub const RESREF_LEN: usize = 0x20;

/// A template's name as the pools key it: the script's string made a `CResRef` (`CResRef::FromWString` 0x00A2A2B0, called by
/// `CREATEPOOL` 0x006598D0 and the script's CreateObject) and turned back to text (`ResRef::ToString` 0x00A29EE0): lower case,
/// at most [`RESREF_LEN`] characters, its extension kept. The pool map (+0x1D0) keys that exact text (`CCArea::CreatePool` 0x00687410
/// at 0x0068749B, and `CreateObject`'s lookup), so `wolf` and `wolf.utc` are two pools.
pub fn pool_key(name: &str) -> String {
    name.chars().take(RESREF_LEN).map(|c| c.to_ascii_lowercase()).collect()
}

/// `Crc32Wide`'s start value and the reflected polynomial of its table (0x00AF07E0, whose entry 1 is 0x77073096): `OR EAX,-1` at 0x004CA9A4.
const CRC_START: u32 = u32::MAX;
const CRC_POLYNOMIAL: u32 = -306_674_912_i32 as u32; // entry 0x80 of the table at 0x00AF09E0 (0x00AF07E0 + 0x80 * 4), 0xEDB88320
/// An insert grows the map when `maxidx <= size / 4` (0x004C6A5B: `maxidx <= (size) >> 2`).
const MAP_LOAD_SHIFT: u32 = 2; // 0x004C6A50
/// The mask doubles as `2 mask + 1` (0x004C6A8F).
const MASK_GROWTH_FACTOR: u32 = 2; // 0x004C6A8F

/// `Crc32Wide` (0x004CA9A0): the standard CRC-32 (the table at 0x00AF07E0 starts 0, 0x77073096) over the characters' two bytes each,
/// low byte first, which `StringMap` hashes its keys with.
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

/// The order a `StringMap` (`stdext::hash_map<wstring, void*>`, `CCArea` +0x1D0) lists its keys in, which `CreatePoolCreatures`
/// (0x00687570) walks: the keys given in the order they were inserted (`CCArea::CreatePool`). The map is MSVC 8's: one list, the nodes
/// grouped by bucket, a bucket's in the order of the key's characters (the loop at 0x004C6E40), the bucket the key's CRC masked
/// (`& mask`, +0x20; an index from `maxidx`, +0x24, up folded by `- 1 - (mask >> 1)`). The constructor (0x00849EA0) starts both at 1.
/// An insert (`FUN_004C6A50`) first grows the table when `maxidx <= size / 4` (0x004C6A5B): the mask doubles (`2 mask + 1`) when
/// below `maxidx`, the bucket `maxidx - 1 - (mask >> 1)` has the nodes whose masked CRC is no longer its own moved to the list's end,
/// in order, and `maxidx` rises by one. Returns the indices of `keys`. (The table's vector, 9 entries at the start, is not grown
/// past `maxidx` 7, 28 keys; a map of more is ordered as if it could be.)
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
    /// `CCArea::CreatePool` (0x00687410): the pool of the template in the area, `size` slots empty. Refused (false) outside the
    /// loading mode, for a size outside 1 to 50 and for a template that already has a pool there.
    pub fn create_pool(&mut self, area: u32, name: &str, size: i32) -> bool {
        let key = pool_key(name);
        if self.game_mode_controller.mode() != crate::gui::GameMode::Loading
            || !(1..=50).contains(&size)
            || self.pool(area, &key).is_some()
        {
            return false;
        }
        self.pools.push(AreaPool {
            area,
            name: key,
            slots: vec![EMPTY_SLOT; size as usize],
        });
        true
    }

    /// The area's pool of a template: its slots in order (empty ones are [`EMPTY_SLOT`]), none when the area has no pool of it.
    pub fn pool(&self, area: u32, name: &str) -> Option<&[u32]> {
        let key = pool_key(name);
        self.pools
            .iter()
            .find(|p| p.area == area && p.name == key)
            .map(|p| p.slots.as_slice())
    }

    /// `CreaturePoolRef::Ensure` (0x0069FCC0): a creature without a pool reference gets one, available (0x0069F870).
    pub fn ensure_pool_ref(&mut self, id: u32, name: &str) {
        if let Some(o) = self.get_mut(id)
            && o.creature.pool.is_none()
        {
            o.creature.pool = Some(PoolRef {
                name: name.to_owned(),
                available: true,
            });
        }
    }

    /// `CreaturePoolRef::SetAvailable` (0x0069E300): nothing for a creature without a pool reference.
    pub fn set_pool_available(&mut self, id: u32, available: bool) {
        if let Some(p) = self.get_mut(id).and_then(|o| o.creature.pool.as_mut()) {
            p.available = available;
        }
    }

    /// Part of `CreaturePoolRef::GetAvailable`: `CreaturePoolRef::GetAvailable` (0x0069E310): false for a creature without one.
    pub fn get_pool_available(&self, id: u32) -> bool {
        self.get(id)
            .and_then(|o| o.creature.pool.as_ref())
            .is_some_and(|p| p.available)
    }

    /// `CCArea::AddPooledObject` (0x00687360): the creature, through its pool reference's name, joins the area's pool of it (made
    /// empty where the area has none), appended unless already in it. Nothing for a creature with no pool or a nameless one.
    pub fn add_pooled_object(&mut self, area: u32, id: u32) {
        let Some(name) = self
            .get(id)
            .and_then(|o| o.creature.pool.as_ref())
            .map(|p| p.name.clone())
            .filter(|n| !n.is_empty())
        else {
            return;
        };
        let key = pool_key(&name);
        let at = match self.pools.iter().position(|p| p.area == area && p.name == key) {
            Some(at) => at,
            None => {
                self.pools.push(AreaPool {
                    area,
                    name: key,
                    slots: Vec::new(),
                });
                self.pools.len() - 1
            }
        };
        let slots = &mut self.pools[at].slots;
        if !slots.contains(&id) {
            slots.push(id);
        }
    }

    /// The first creature of the area's pool of the template that exists and is available (`CCArea::CreateObject` 0x00687830's
    /// loop over the slots, `GetCreatureById` non-null and `GetAvailable`).
    pub fn first_available_pooled(&self, area: u32, name: &str) -> Option<u32> {
        self.pool(area, name)?.iter().copied().find(|&id| {
            self.get(id).is_some_and(|o| {
                o.kind == ObjectType::Creature && o.creature.pool.as_ref().is_some_and(|p| p.available)
            })
        })
    }

    /// The slots `CreatePoolCreatures` fills for an area, in the order it walks them: each pool of the area, in the order
    /// the area's `StringMap` lists them ([`string_map_order`]), by its key (the node's string at +0x8, copied at 0x0068762A),
    /// with its empty slots' indices.
    pub(crate) fn empty_pool_slots(&self, area: u32) -> Vec<(String, Vec<usize>)> {
        let pools: Vec<&AreaPool> = self.pools.iter().filter(|p| p.area == area).collect();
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

    /// `CResRef::FromWString` (0x00A2A2B0) lowers each character it copies (`tolower` at 0x00A2A283), so names that differ
    /// only in case are one resref.
    #[test]
    fn from_wstring_0x00a2a2b0_lowers_every_character() {
        assert_eq!(pool_key("Arl101Cr_Undead"), "arl101cr_undead");
        assert_eq!(pool_key("WOLF"), pool_key("wolf"));
        assert_eq!(pool_key("a_B-9"), "a_b-9");
    }

    /// `CResRef::FromWString` (0x00A2A2B0) copies at most 0x20 characters (the loop's bound at 0x00A2A250..0x00A2A25E):
    /// a longer name is cut to its first [`RESREF_LEN`], and one of exactly that length is kept whole.
    #[test]
    fn from_wstring_0x00a2a2b0_keeps_at_most_resref_len_characters() {
        let long = format!("{}{}", "B".repeat(RESREF_LEN), "XYZ");
        assert_eq!(pool_key(&long), "b".repeat(RESREF_LEN));
        let exact = "c".repeat(RESREF_LEN);
        assert_eq!(pool_key(&exact), exact);
        let one_short = "d".repeat(RESREF_LEN - 1);
        assert_eq!(pool_key(&one_short), one_short);
    }

    /// `CResRef::FromWString` (0x00A2A2B0) of an empty string is the empty resref: the name is zeroed (0x00A2A230..0x00A2A246)
    /// and no character copied (JBE 0x00A2A249).
    #[test]
    fn from_wstring_0x00a2a2b0_of_empty_text_is_empty() {
        assert_eq!(pool_key(""), "");
    }

    /// `CResRef::FromWString` (0x00A2A2B0) copies an extension like any other character, so `wolf` and `wolf.utc` are
    /// two resrefs; text within [`RESREF_LEN`] keeps its whole length.
    #[test]
    fn from_wstring_0x00a2a2b0_keeps_the_extension() {
        assert_eq!(pool_key("Wolf.UTC"), "wolf.utc");
        assert_ne!(pool_key("wolf.utc"), pool_key("wolf"));
    }

    /// `Crc32Wide` (0x004CA9A0): a length of 0 reads no byte (JZ 0x004CA9F9), so the start value 0xFFFFFFFF is inverted to 0.
    #[test]
    fn crc_32_wide_of_an_empty_string_is_0() {
        assert_eq!(crc_32_wide(&[]), 0);
    }

    /// `Crc32Wide` (0x004CA9A0) is the standard CRC-32 (table 0x00AF07E0) over two bytes per character: one U+0000 is the
    /// CRC-32 of two zero bytes, 0x41D912FF; the lowered `Spider` is the literal 0x9378FA6A compared at 0x006B6445, which
    /// only the low byte first (0x004CA9C0, then 0x004CA9CE) gives.
    #[test]
    fn crc_32_wide_is_the_crc_32_of_each_characters_two_bytes_low_first() {
        assert_eq!(crc_32_wide(&[0]), 0x41D9_12FF);
        assert_eq!(crc_32_wide(&wide("spider")), 0x9378_FA6A);
        let swapped: Vec<u16> = wide("spider").iter().map(|c| c.swap_bytes()).collect();
        assert_ne!(crc_32_wide(&swapped), 0x9378_FA6A);
    }

    /// `Crc32Wide` (0x004CA9A0): the high byte of each character is hashed (0x004CA9CE), so U+0041 and U+0141 differ.
    #[test]
    fn crc_32_wide_hashes_a_characters_high_byte() {
        assert_ne!(crc_32_wide(&[0x0041]), crc_32_wide(&[0x0141]));
        assert_ne!(crc_32_wide(&[0x0141]), crc_32_wide(&[0x4101]));
    }

    /// `Crc32Wide` (0x004CA9A0) folds no case: `Spider` is not the lowered name's 0x9378FA6A.
    #[test]
    fn crc_32_wide_keeps_case() {
        assert_ne!(crc_32_wide(&wide("Spider")), 0x9378_FA6A);
        assert_ne!(crc_32_wide(&wide("Spider")), crc_32_wide(&wide("spider")));
    }

    /// `Crc32Wide` (0x004CA9A0) counts characters, not stopping at a NUL (0x004CA9C0..0x004CA9F5): an embedded or trailing
    /// U+0000 changes the hash.
    #[test]
    fn crc_32_wide_hashes_every_character_up_to_the_length_nuls_too() {
        let a = crc_32_wide(&wide("ab"));
        assert_ne!(crc_32_wide(&[0x61, 0, 0x62]), a);
        assert_ne!(crc_32_wide(&[0x61, 0x62, 0]), a);
        assert_ne!(crc_32_wide(&[0x61, 0]), crc_32_wide(&[0x61]));
    }

    /// A pooled creature: made, then given its pool reference (`CreaturePoolRef::Ensure` 0x0069FCC0, available).
    fn pooled_creature(w: &mut World) -> u32 {
        let id = w.add(ObjectType::Creature, "pool_hurlock0", "hurlock", 0, PARKING);
        w.ensure_pool_ref(id, "hurlock");
        id
    }

    /// `CreaturePoolRef::SetAvailable` (0x0069E300): with a pool reference, its available byte (+0x1C) is set to the value
    /// given, false and back to true; the reference's name is untouched.
    #[test]
    fn set_pool_available_sets_the_references_available_byte() {
        let mut w = World::default();
        let id = pooled_creature(&mut w);
        assert!(w.get_pool_available(id));
        w.set_pool_available(id, false);
        assert!(!w.get_pool_available(id));
        assert_eq!(
            w.get(id).unwrap().creature.pool,
            Some(PoolRef {
                name: "hurlock".to_owned(),
                available: false
            })
        );
        w.set_pool_available(id, true);
        assert!(w.get_pool_available(id));
        w.set_pool_available(id, true);
        assert!(w.get_pool_available(id), "setting it again keeps it");
    }

    /// `CreaturePoolRef::SetAvailable` (0x0069E300): a null pool reference (the JZ at 0x0069E304) writes nothing, and none is made.
    #[test]
    fn set_pool_available_without_a_pool_reference_does_nothing() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "hurlock", "hurlock", 0, Vec3::ZERO);
        w.set_pool_available(id, true);
        assert_eq!(w.get(id).unwrap().creature.pool, None);
        assert!(!w.get_pool_available(id));
        w.set_pool_available(id, false);
        assert_eq!(w.get(id).unwrap().creature.pool, None);
    }

    /// `CreaturePoolRef::GetAvailable` (0x0069E310): with a pool reference, the result is its available byte (+0x1C): true as
    /// `Ensure` made it (0x0069F870), false once made unavailable, true again once made available.
    #[test]
    fn get_pool_available_reads_the_references_available_byte() {
        let mut w = World::default();
        let id = pooled_creature(&mut w);
        assert!(w.get_pool_available(id));
        w.set_pool_available(id, false);
        assert!(!w.get_pool_available(id));
        w.set_pool_available(id, true);
        assert!(w.get_pool_available(id));
    }

    /// `CreaturePoolRef::GetAvailable` (0x0069E310): a creature without a pool reference reads false (`XOR AL,AL` at 0x0069E312),
    /// active or not.
    #[test]
    fn get_pool_available_without_a_pool_reference_is_false() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "hurlock", "hurlock", 0, Vec3::ZERO);
        assert!(w.get(id).unwrap().active);
        assert!(!w.get_pool_available(id));
        w.get_mut(id).unwrap().active = false;
        assert!(!w.get_pool_available(id));
    }

    /// `CreaturePoolRef::Ensure` (0x0069FCC0): a creature without a pool reference gets one, named as given and available
    /// (`CreaturePool::CreaturePool` 0x0069F870 writes 1 at +0x1C).
    #[test]
    fn ensure_pool_ref_makes_a_named_available_reference() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "hurlock", "hurlock", 0, Vec3::ZERO);
        assert_eq!(w.get(id).unwrap().creature.pool, None);
        w.ensure_pool_ref(id, "arl101cr_undead.utc");
        assert_eq!(
            w.get(id).unwrap().creature.pool,
            Some(PoolRef {
                name: "arl101cr_undead.utc".to_owned(),
                available: true
            })
        );
    }

    /// `CreaturePoolRef::Ensure` (0x0069FCC0): a creature that has a pool reference keeps it (the JNZ at 0x0069FCE7): another
    /// name does not replace its name, and an unavailable reference is not made available again.
    #[test]
    fn ensure_pool_ref_keeps_an_existing_reference() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "hurlock", "hurlock", 0, Vec3::ZERO);
        w.ensure_pool_ref(id, "hurlock");
        w.set_pool_available(id, false);
        w.ensure_pool_ref(id, "genlock");
        assert_eq!(
            w.get(id).unwrap().creature.pool,
            Some(PoolRef {
                name: "hurlock".to_owned(),
                available: false
            })
        );
        assert!(!w.get_pool_available(id));
    }

    /// A creature made unavailable is skipped by `CCArea::CreateObject`'s loop (0x00687830, `GetAvailable` 0x0069E310) and one made
    /// available again is found: the byte `SetAvailable` writes is the one the pool reads.
    #[test]
    fn the_pool_skips_what_set_pool_available_made_unavailable() {
        let mut w = World::default();
        let first = pooled_creature(&mut w);
        let second = pooled_creature(&mut w);
        w.add_pooled_object(0, first);
        w.add_pooled_object(0, second);
        assert_eq!(w.first_available_pooled(0, "hurlock"), Some(first));
        w.set_pool_available(first, false);
        assert_eq!(w.first_available_pooled(0, "hurlock"), Some(second));
        w.set_pool_available(second, false);
        assert_eq!(w.first_available_pooled(0, "hurlock"), None);
        w.set_pool_available(first, true);
        assert_eq!(w.first_available_pooled(0, "hurlock"), Some(first));
    }

    /// A creature in a new area with a pool reference of `name`; returns (area, creature).
    fn pooled_in_area(w: &mut World, name: &str) -> (u32, u32) {
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.ensure_pool_ref(c, name);
        (area, c)
    }

    /// `CCArea::AddPooledObject` (0x00687360): an empty name (the length at +0x14 is 0, JZ at 0x0068738A) changes nothing.
    #[test]
    fn add_pooled_object_0x00687360_with_an_empty_name_does_nothing() {
        let mut w = World::default();
        let (area, c) = pooled_in_area(&mut w, "");
        w.add_pooled_object(area, c);
        assert_eq!(w.pool(area, ""), None);
        assert_eq!(w.first_available_pooled(area, ""), None);
    }

    /// `CCArea::AddPooledObject` (0x00687360): a creature with no pool reference (the caller's check of +0xB60 at 0x006B6DF7)
    /// joins no pool.
    #[test]
    fn add_pooled_object_0x00687360_without_a_pool_reference_does_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "hurlock", "hurlock", area, Vec3::ZERO);
        w.add_pooled_object(area, c);
        assert_eq!(w.pool(area, "hurlock"), None);
    }

    /// `CCArea::AddPooledObject` (0x00687360): a pool the area lacks (`count` 0x005066E0 false) is made empty (`vector(0)`
    /// 0x00519A40, `Insert` 0x005CB460) and the id is its only member.
    #[test]
    fn add_pooled_object_0x00687360_opens_a_missing_pool_with_the_id() {
        let mut w = World::default();
        let (area, c) = pooled_in_area(&mut w, "hurlock");
        assert_eq!(w.pool(area, "hurlock"), None);
        w.add_pooled_object(area, c);
        assert_eq!(w.pool(area, "hurlock"), Some(&[c][..]));
    }

    /// `CCArea::AddPooledObject` (0x00687360): an existing pool gets the id at its end (`FindOrAppend` 0x0076B540); its members
    /// keep their order and its empty slots stay empty where they are.
    #[test]
    fn add_pooled_object_0x00687360_appends_after_the_pools_slots() {
        let mut w = World::default();
        let (area, c) = pooled_in_area(&mut w, "hurlock");
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
        assert!(w.create_pool(area, "hurlock", 2));
        w.add_pooled_object(area, c);
        assert_eq!(w.pool(area, "hurlock"), Some(&[EMPTY_SLOT, EMPTY_SLOT, c][..]));
        let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        w.ensure_pool_ref(d, "hurlock");
        w.add_pooled_object(area, d);
        assert_eq!(w.pool(area, "hurlock"), Some(&[EMPTY_SLOT, EMPTY_SLOT, c, d][..]));
    }

    /// `CCArea::AddPooledObject` (0x00687360): an id already in the pool is not added again (`FindOrAppend` 0x0076B540 finds it).
    #[test]
    fn add_pooled_object_0x00687360_adds_an_id_once() {
        let mut w = World::default();
        let (area, c) = pooled_in_area(&mut w, "hurlock");
        let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        w.ensure_pool_ref(d, "hurlock");
        w.add_pooled_object(area, c);
        w.add_pooled_object(area, d);
        w.add_pooled_object(area, c);
        assert_eq!(w.pool(area, "hurlock"), Some(&[c, d][..]));
    }

    /// `CCArea::AddPooledObject` (0x00687360): only the given area's map (`this`+0x1D0, 0x0068738C) and only the pool of the
    /// creature's name change.
    #[test]
    fn add_pooled_object_0x00687360_changes_only_that_areas_pool_of_the_name() {
        let mut w = World::default();
        let (here, c) = pooled_in_area(&mut w, "hurlock");
        let there = w.add(ObjectType::Area, "there", "there", w.module(), Vec3::ZERO);
        let d = w.add(ObjectType::Creature, "d", "d", there, Vec3::ZERO);
        w.ensure_pool_ref(d, "hurlock");
        let e = w.add(ObjectType::Creature, "e", "e", here, Vec3::ZERO);
        w.ensure_pool_ref(e, "genlock");
        w.add_pooled_object(there, d);
        w.add_pooled_object(here, e);
        w.add_pooled_object(here, c);
        assert_eq!(w.pool(here, "hurlock"), Some(&[c][..]));
        assert_eq!(w.pool(there, "hurlock"), Some(&[d][..]));
        assert_eq!(w.pool(here, "genlock"), Some(&[e][..]));
        assert_eq!(w.pool(there, "genlock"), None);
    }

    /// A world in the loading mode with one area.
    fn loading_area(w: &mut World) -> u32 {
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
        w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO)
    }

    /// `CCArea::CreatePool` (0x00687410): outside the loading mode (9, `CMP EAX,9` / `JNZ` at 0x00687453) no pool is made and
    /// the answer is false.
    #[test]
    fn create_pool_0x00687410_refuses_outside_the_loading_mode() {
        let mut w = World::default();
        let area = loading_area(&mut w);
        w.enter_mode(crate::gui::GameMode::Explore);
        assert!(!w.create_pool(area, "wolf.utc", 3));
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }

    /// `CCArea::CreatePool` (0x00687410): a size of 0 (`JZ` at 0x00687462) makes no pool.
    #[test]
    fn create_pool_0x00687410_refuses_a_size_of_0() {
        let mut w = World::default();
        let area = loading_area(&mut w);
        assert!(!w.create_pool(area, "wolf.utc", 0));
        assert_eq!(w.pool(area, "wolf.utc"), None);
    }

    /// `CCArea::CreatePool` (0x00687410): a size above 50, compared unsigned (`CMP EBP,0x32` / `JA` at 0x00687468), so a
    /// negative one too, makes no pool; 1 and 50 are made.
    #[test]
    fn create_pool_0x00687410_takes_sizes_1_to_50_only() {
        let mut w = World::default();
        let area = loading_area(&mut w);
        assert!(!w.create_pool(area, "wolf.utc", 51));
        assert!(!w.create_pool(area, "wolf.utc", -1));
        assert_eq!(w.pool(area, "wolf.utc"), None);
        assert!(w.create_pool(area, "wolf.utc", 50));
        assert_eq!(w.pool(area, "wolf.utc"), Some(&[EMPTY_SLOT; 50][..]));
        assert!(w.create_pool(area, "bear.utc", 1));
        assert_eq!(w.pool(area, "bear.utc"), Some(&[EMPTY_SLOT][..]));
    }

    /// `CCArea::CreatePool` (0x00687410): a key the area's map has (`count` at 0x0068749B, the resource's lower-case text of
    /// `ResRef::ToString` 0x00A29EE0) refuses, the pool kept as it was; a key without the extension is another pool.
    #[test]
    fn create_pool_0x00687410_refuses_a_pooled_template_by_its_lower_case_key() {
        let mut w = World::default();
        let area = loading_area(&mut w);
        assert!(w.create_pool(area, "wolf.utc", 2));
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.ensure_pool_ref(c, "wolf.utc");
        w.add_pooled_object(area, c);
        assert!(!w.create_pool(area, "Wolf.UTC", 5));
        assert!(!w.create_pool(area, "wolf.utc", 1));
        assert_eq!(w.pool(area, "wolf.utc"), Some(&[EMPTY_SLOT, EMPTY_SLOT, c][..]));
        assert!(w.create_pool(area, "wolf", 1));
        assert_eq!(w.pool(area, "wolf"), Some(&[EMPTY_SLOT][..]));
    }

    /// `CCArea::CreatePool` (0x00687410): otherwise `size` slots, each -1 (the loop 0x006874E3..0x00687514), under the key
    /// (`Insert` at 0x00687522), and true (`MOV AL,1` at 0x00687538).
    #[test]
    fn create_pool_0x00687410_opens_size_empty_slots() {
        let mut w = World::default();
        let area = loading_area(&mut w);
        assert!(w.create_pool(area, "Hurlock.UTC", 4));
        assert_eq!(w.pool(area, "hurlock.utc"), Some(&[EMPTY_SLOT; 4][..]));
        assert_eq!(w.first_available_pooled(area, "hurlock.utc"), None);
    }

    /// `CCArea::CreatePool` (0x00687410): only this area's map (`this`+0x1D0, 0x00687492) changes; another area may pool the
    /// same template, and the area's other pools are kept.
    #[test]
    fn create_pool_0x00687410_changes_only_that_areas_map() {
        let mut w = World::default();
        let here = loading_area(&mut w);
        let there = w.add(ObjectType::Area, "there", "there", w.module(), Vec3::ZERO);
        assert!(w.create_pool(here, "bear.utc", 1));
        assert!(w.create_pool(here, "wolf.utc", 3));
        assert_eq!(w.pool(there, "wolf.utc"), None);
        assert!(w.create_pool(there, "wolf.utc", 2));
        assert_eq!(w.pool(here, "wolf.utc"), Some(&[EMPTY_SLOT; 3][..]));
        assert_eq!(w.pool(there, "wolf.utc"), Some(&[EMPTY_SLOT; 2][..]));
        assert_eq!(w.pool(here, "bear.utc"), Some(&[EMPTY_SLOT][..]));
        assert_eq!(w.pool(there, "bear.utc"), None);
    }

    fn creature(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        w.add(ObjectType::Creature, "ghoul", "ghoul", area, Vec3::new(1.0, 1.0, 0.0))
    }

    /// `CreaturePool::CreaturePool` (0x0069F870) copies the name it is given into the reference (0x0069F8AC), unchanged.
    #[test]
    fn a_new_pool_reference_holds_the_name_given() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.ensure_pool_ref(c, "arl101cr_Undead.utc");
        let pool = w.get(c).unwrap().creature.pool.as_ref().unwrap();
        assert_eq!(pool.name, "arl101cr_Undead.utc");
    }

    /// `CreaturePool::CreaturePool` (0x0069F870) sets the available byte (+0x1C) to 1 (0x0069F8B1).
    #[test]
    fn a_new_pool_reference_is_available() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(!w.get_pool_available(c), "no reference yet");
        w.ensure_pool_ref(c, "ghoul");
        assert!(w.get_pool_available(c));
        assert!(w.get(c).unwrap().creature.pool.as_ref().unwrap().available);
    }

    /// `CreaturePoolRef::Ensure` (0x0069FCC0) builds a fresh reference only where there is none: an existing one keeps its
    /// name and its availability.
    #[test]
    fn ensuring_an_existing_pool_reference_keeps_it() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.ensure_pool_ref(c, "ghoul");
        w.set_pool_available(c, false);
        w.ensure_pool_ref(c, "wolf");
        let pool = w.get(c).unwrap().creature.pool.as_ref().unwrap();
        assert_eq!(
            pool,
            &PoolRef {
                name: "ghoul".to_owned(),
                available: false
            }
        );
    }
}
