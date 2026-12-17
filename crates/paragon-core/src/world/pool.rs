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
use paragon_formats::gda::crc32_wide;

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

/// An insert grows the map when `maxidx <= size / 4` (0x004C6A5B: `maxidx <= (size) >> 2`).
const MAP_LOAD_SHIFT: u32 = 2; // 0x004C6A50
/// The mask doubles as `2 mask + 1` (0x004C6A8F).
const MASK_GROWTH_FACTOR: u32 = 2; // 0x004C6A8F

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
    let crcs: Vec<u32> = units.iter().map(|k| crc32_wide(k.iter().copied())).collect();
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

    /// The first creature of the area's pool of the template that exists and is available (`CCArea::CreateObject`
    /// 0x00687830's loop over the slots, `GetCreatureById` non-null and `GetAvailable`), wherever it stands: a member
    /// moved to another area keeps its slot (`CCArea::RemoveObject` 0x0068B050 leaves the pools).
    pub fn first_available_pooled(&self, area: u32, name: &str) -> Option<u32> {
        self.pool(area, name)?
            .iter()
            .copied()
            .find(|&id| self.get_pool_available(id))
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

    /// `CResRef::FromWString` (0x00A2A2B0) as the pools key a name.
    #[test]
    fn from_wstring_0x00a2a2b0_lowers_and_cuts_the_name() {
        // SetFromWString (0x00A2A220) has a 32-character limit.
        let long = format!("{}XYZ", "B".repeat(32));
        let exact = "c".repeat(32);
        let one_short = "d".repeat(31);
        // (case, the name, its key)
        let cases = [
            // It lowers each character it copies (`tolower` at 0x00A2A283), so names that differ only in case are one
            // resref.
            ("lowered", "Arl101Cr_Undead", "arl101cr_undead".to_owned()),
            ("lowered, all capitals", "WOLF", "wolf".to_owned()),
            ("lowered, other characters kept", "a_B-9", "a_b-9".to_owned()),
            // It copies at most 0x20 characters (the loop's bound at 0x00A2A250..0x00A2A25E): a longer name is cut to
            // its first [`RESREF_LEN`], and one of exactly that length is kept whole.
            ("cut to RESREF_LEN", long.as_str(), "b".repeat(32)),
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

    /// A key's units through [`crc32_wide`].
    fn crc_32_wide(key: &[u16]) -> u32 {
        crc32_wide(key.iter().copied())
    }

    /// Crc32Wide (0x004CA9A0) hashes exactly two bytes per unit, low byte first, including NULs.
    /// "spider" is compared at 0x006B6445. The other vectors use zlib CRC-32 over UTF-16LE.
    #[test]
    fn crc_32_wide_hashes_both_bytes_without_folding_case_or_stopping_at_nul() {
        for (input, expected) in [
            ("", 0),
            ("\0", 0x41D9_12FF),
            ("spider", 0x9378_FA6A),
            ("Spider", 0x8B49_2192),
            ("A", 0xA8BB_6CBB),
            ("\u{141}", 0xDFBC_5C2D),
            ("\u{4101}", 0x5919_52B8),
            ("ab", 0xF515_465F),
            ("a\0b", 0x25A1_7479),
            ("ab\0", 0xE345_42D4),
            ("a", 0x3D3F_4819),
            ("a\0", 0xA2DE_4F7A),
        ] {
            let wide: Vec<_> = input.encode_utf16().collect();
            assert_eq!(crc_32_wide(&wide), expected, "{input:?}");
        }
        let swapped: Vec<_> = "spider".encode_utf16().map(u16::swap_bytes).collect();
        assert_eq!(crc_32_wide(&swapped), 0x6E3D_F028);
    }

    fn transfer() -> (World, u32, u32, u32) {
        use crate::game::Game;
        use crate::game::commands::script_commands::{SET_LOCATION_MODE_MOVE, class_set_location};
        use crate::world::state::object::ObjectType;

        let mut world = World::default();
        let area_a = world.add(ObjectType::Area, "area_a", "area_a", world.module(), Vec3::ZERO);
        let area_b = world.add(ObjectType::Area, "area_b", "area_b", world.module(), Vec3::ZERO);
        let wolf = world.add(ObjectType::Creature, "wolf", "wolf", area_a, Vec3::ZERO);
        world.ensure_pool_ref(wolf, "wolf.utc");
        world.add_pooled_object(area_a, wolf);
        let mut game = Game::bare(&mut world);
        class_set_location(&mut game, wolf, area_b, Vec3::ZERO, SET_LOCATION_MODE_MOVE);
        (world, area_a, area_b, wolf)
    }

    /// CCCreature::SetLocation (0x006B6BC0) calls AddPooledObject (0x00687360) on the destination.
    #[test]
    fn moving_a_creature_adds_it_to_the_destination_pool() {
        let (world, _, area_b, wolf) = transfer();
        assert_eq!(world.area(wolf), Some(area_b));
        assert_eq!(world.first_available_pooled(area_b, "wolf.utc"), Some(wolf));
    }

    /// CCArea::RemoveObject (0x0068B050) removes ordinary object list entries (0x0067FC10).
    /// The pool still holds the id until the area unloads.
    #[test]
    fn moving_a_creature_keeps_its_old_pool_slot() {
        let (world, area_a, _, wolf) = transfer();
        assert_eq!(world.pool(area_a, "wolf.utc"), Some([wolf].as_slice()));
    }

    /// CCArea::CreateObject (0x00687830) tests only GetCreatureById and GetAvailable for each slot.
    #[test]
    fn a_pool_can_lend_an_available_member_in_another_area() {
        let (world, area_a, _, wolf) = transfer();
        assert_eq!(world.first_available_pooled(area_a, "wolf.utc"), Some(wolf));
    }
}
