//! `WorldDatabase` with its `IdPool`s and `CGameObjectArray`: an object made, found by its id, given another id,
//! destroyed.
//!
//! Each object is an entity of the Bevy world under [`World`]: its [`ObjectId`], its [`Kind`], its [`Object`], and the
//! groups that have left `Object` as components of their own: the [`Effects`](super::effects_holder::Effects) it holds,
//! where it is ([`Place`](super::object::place::Place)), its
//! [`Activity`](super::activity::Activity), its commands ([`Orders`](crate::game::commands::queue::Orders)), its script
//! state ([`ScriptState`](super::script_variables::ScriptState)), its model's
//! ([`ModelState`](super::object::model_state::ModelState)), what it
//! holds and wears ([`Holdings`](crate::game::items::list_item_location::Holdings)), its
//! [`Standing`](super::standing::Standing), and what the exe keeps on several of its classes: its
//! [`Abilities`](crate::game::abilities::held::Abilities), its properties
//! ([`CreatureProperties`](crate::world::properties::set::CreatureProperties)), a creature's sub-action progress
//! ([`SubActionProgress`](crate::game::cast::SubActionProgress)) and its
//! loaded shots ([`LoadedShots`](crate::game::end_shared::LoadedShots)); and its kind's own part where its kind has one
//! ([`kind_parts`](crate::world::state::object::kind_parts)). The id is the exe's (the pools of
//! [`WorldIds`](crate::world::area_index::WorldIds)), the one a script, a save or a test sees; the entity is never seen
//! outside. [`Objects`] finds an entity by its id in O(1) via a direct-mixed hash table while keeping ascending id
//! order for every pass over the objects, maintained by the id's own hooks.

use crate::world::World;
use crate::world::state::object::{Object, ObjectType};
use bevy_ecs::entity::Entity;
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hasher};

mod destroy;
mod lifecycle;

#[cfg(test)]
mod tests;

/// Deterministic non-cryptographic hasher tuned for 32-bit DAO object IDs across all three ID pools
/// (`1..`, `0x4000_0000..`, `0x8000_0000..`).
#[derive(Clone, Copy, Debug, Default)]
struct IdBuildHasher;

struct IdHasher(u64);

impl BuildHasher for IdBuildHasher {
    type Hasher = IdHasher;

    #[inline]
    fn build_hasher(&self) -> Self::Hasher {
        IdHasher(0)
    }
}

impl Hasher for IdHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.rotate_left(5) ^ u64::from(byte);
            self.0 = self.0.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        // Fold high pool bits into low bits before golden-ratio mixing so pool-aligned bases
        // (0x4000_0000, 0x8000_0000) and sequential IDs spread evenly across SwissTable H1 and H2 bits.
        let mut x = u64::from(i);
        x = (x ^ (x >> 16)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = x ^ (x >> 32);
    }
}

/// An object's id (`CGameObject`'s id, what `CGameObjectArray` finds it by): the component that makes an entity one of
/// the world's objects. Immutable, so its hooks see every change: an insert lists the entity under the id in
/// [`Objects`], a discard (a re-insert under another id, a despawn) takes it off.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(immutable)]
#[component(on_insert = ObjectId::listed, on_discard = ObjectId::unlisted)]
pub struct ObjectId(pub u32);

impl ObjectId {
    fn listed(mut world: DeferredWorld, context: HookContext) {
        let Some(&Self(id)) = world.get::<Self>(context.entity) else {
            return;
        };
        let mut objects = world.resource_mut::<Objects>();
        let replaced = objects.by_id.insert(id, context.entity);
        objects.ordered.insert(id, context.entity);
        debug_assert!(
            replaced.is_none_or(|e| e == context.entity),
            "object {id} listed for two entities"
        );
    }

    fn unlisted(mut world: DeferredWorld, context: HookContext) {
        let Some(&Self(id)) = world.get::<Self>(context.entity) else {
            return;
        };
        let mut objects = world.resource_mut::<Objects>();
        if let std::collections::hash_map::Entry::Occupied(entry) = objects.by_id.entry(id)
            && *entry.get() == context.entity
        {
            entry.remove();
            objects.ordered.remove(&id);
        }
    }
}

/// An object's type as it was made (`CGameObject`'s type byte, what `GetObjectType` answers), beside its [`ObjectId`]:
/// what a query over one kind of object filters by. The rules read [`Object::kind`], which a test may change on an
/// object made; this is the kind the object was made as.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable)]
pub struct Kind(pub ObjectType);

/// The world database (`WorldDatabase`, DAOLib dev/SAVES.md): every object's entity by its id, in ascending id order,
/// kept by [`ObjectId`]'s hooks, and the id pools every object's id comes from.
#[derive(bevy_ecs::resource::Resource, Debug, Default)]
pub struct Objects {
    /// O(1) lookup table for hot per-frame entity resolution by DAO id.
    by_id: HashMap<u32, Entity, IdBuildHasher>,
    /// Ascending id order mirror for deterministic iteration over all objects.
    ordered: BTreeMap<u32, Entity>,
    /// The first pool begins at 1 (`WorldDatabase::CreateIdPools` 0x004D59A0). The compiler's constants 0 and 1 are the
    /// bytecode's alone: the VM's CONST of an object translates them (`RunScriptChunk` 0x00A301B0, case 4), so no id is
    /// kept back for them; OBJECT_INVALID is -1, in no pool.
    ids: crate::world::area_index::WorldIds,
}

impl Objects {
    /// The entity of the object of id `id`.
    #[inline]
    pub fn entity(&self, id: u32) -> Option<Entity> {
        self.by_id.get(&id).copied()
    }

    /// Every object's id and entity, in ascending id order: what a pass that keeps the world's order walks a query by
    /// (`Query::iter_many`), never the query's own order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, Entity)> + '_ {
        self.ordered.iter().map(|(&id, &entity)| (id, entity))
    }
}

impl World {
    /// An object as `CClientExoApp::GetObjectById` (0x005D5BE0) finds it: none for an id naming no object (0x005D5C03,
    /// 0x005D5C0A) and for the module, an area, the party, a world map or a pin (`ObjectType::is_object`).
    pub fn object(&self, id: u32) -> Option<&Object> {
        self.get(id).filter(|o| o.kind.is_object())
    }

    /// [`World::object`], to change it.
    pub fn object_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.get_mut(id).filter(|o| o.kind.is_object())
    }

    /// A creature's own fields as `CClientExoApp::GetCreatureById` (0x005D58C0) finds them: none alike for an id naming
    /// no object (`CGameObjectArray::GetGameObject` failing) and for an object that is not a creature (its type byte,
    /// +0x14, not 6). The one lookup a rule that reads a creature's fields by id makes; the answer it gives for none is
    /// its own.
    pub fn creature(&self, id: u32) -> Option<&crate::game::combat::CreatureData> {
        self.part(id)
    }

    /// [`World::creature`], to change it.
    pub fn creature_mut(&mut self, id: u32) -> Option<&mut crate::game::combat::CreatureData> {
        self.part_mut(id)
    }

    /// The facing a script asked of a creature's movement controller and its controller has not been handed yet
    /// ([`crate::game::combat::CreatureData::facing_asked`]).
    pub fn facing_asked(&self, id: u32) -> Option<crate::math::Vec3> {
        self.creature(id).and_then(|c| c.facing_asked)
    }

    /// [`Self::facing_asked`] taken for the creature's controller (the host's walker, at its update's head): the ask is
    /// made of the controller once.
    pub fn take_facing_asked(&mut self, id: u32) -> Option<crate::math::Vec3> {
        self.creature_mut(id).and_then(|c| c.facing_asked.take())
    }

    /// Puts the first id pool's cursor to the save's, where the game numbered its last object (`IdPool::Load`
    /// 0x004D5CD0).
    pub fn number_from(&mut self, id: u32) {
        self.0.resource_mut::<Objects>().ids.load(0, id.saturating_sub(1));
    }

    /// The id pools' cursors as a save writes them (`WorldDatabase::WriteToSave` 0x004D5AD0), pools 0 to 2.
    pub fn id_cursors(&self) -> [u32; 3] {
        self.0.resource::<Objects>().ids.cursors()
    }

    /// The save's id pool list (`WorldDatabase::WriteToSave` 0x004D5AD0): three entries, each a pool's number and its
    /// cursor, in the exe's order: pool 1, pool 0, pool 2.
    pub fn world_database_write_to_save(&self) -> [(u32, u32); 3] {
        self.0.resource::<Objects>().ids.write_to_save()
    }

    /// A save's id pool put back (`WorldDatabase::ReadFromSave` 0x004D5D00).
    pub fn load_id_pool(&mut self, pool: u32, cursor: u32) {
        self.0.resource_mut::<Objects>().ids.load(pool, cursor);
    }

    /// Every object's id, in ascending order: [`Objects`] keeps them ordered, so every pass over them takes the same
    /// order each run, whatever order their entities were made in.
    pub fn ids(&self) -> Vec<u32> {
        self.0.resource::<Objects>().ordered.keys().copied().collect()
    }

    /// Every object, in ascending id order (as [`World::ids`]).
    pub fn objects(&self) -> impl Iterator<Item = &Object> + '_ {
        let ecs = &self.0;
        ecs.resource::<Objects>()
            .ordered
            .values()
            .filter_map(move |&e| ecs.get::<Object>(e))
    }

    /// The entity of the object of id `id`: what a host that keeps its own components on an object's entity reaches it
    /// by.
    #[inline]
    pub fn entity_of(&self, id: u32) -> Option<Entity> {
        self.0.resource::<Objects>().entity(id)
    }

    #[inline]
    pub fn get(&self, id: u32) -> Option<&Object> {
        self.part(id)
    }

    #[inline]
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.part_mut(id)
    }
}
