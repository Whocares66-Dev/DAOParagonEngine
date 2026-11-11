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

use super::{ObjectType, World};

/// A pool's slot not yet filled (`CCArea::CreatePool` writes -1).
pub const EMPTY_SLOT: u32 = u32::MAX;

/// Where `CreatePoolCreatures` makes its creatures (65505, 65505, 0): away from every area.
pub const PARKING: [f32; 3] = [65505.0, 65505.0, 0.0];

/// A creature's pool reference (`CCCreature` +0xB60, a `CreaturePool`): its pool's name, the resource as `CreatePool` was given it
/// (`arl101cr_undead.utc`; a save keeps it, 0x405E, and so does `GetResRef` of a pooled creature, whose +0x1CC is the resref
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
    /// The pool's key ([`pool_key`]).
    name: String,
    /// The resource as given.
    resource: String,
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

impl World {
    /// `CCArea::CreatePool` (0x00687410): the pool of the template in the area, `size` slots empty. Refused (false) outside the
    /// loading mode, for a size outside 1 to 50 and for a template that already has a pool there.
    pub fn create_pool(&mut self, area: u32, name: &str, size: i32) -> bool {
        let key = pool_key(name);
        if self.interface.game_mode != crate::interface::GameMode::Loading
            || !(1..=50).contains(&size)
            || self.pool(area, &key).is_some()
        {
            return false;
        }
        self.pools.push(AreaPool {
            area,
            name: key,
            resource: name.to_owned(),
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
                    resource: name,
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

    /// The slots `CreatePoolCreatures` fills for an area, in the order it walks them: each pool of the area (in the order they
    /// were opened; the exe's hash map order is unread, INFERRED) with its empty slots' indices.
    pub(crate) fn empty_pool_slots(&self, area: u32) -> Vec<(String, Vec<usize>)> {
        self.pools
            .iter()
            .filter(|p| p.area == area)
            .map(|p| {
                (
                    p.resource.clone(),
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
