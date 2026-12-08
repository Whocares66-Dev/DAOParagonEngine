//! The module's tag index: every object in memory found by its tag, the latest registered first (GetObjectByTag, a
//! transition's arrival waypoint); and the module's own id.

use crate::world::World;
use crate::world::state::object::ObjectType;

/// The units of a tag the module's tag index holds (`CCModule::GetObjectsInAreaByTag` 0x00601860: `ECString::Left(tag,
/// 0x40)` at 0x00601893; `ForScript_GetObjectByTag` 0x005FF450 cuts the same).
pub const TAG_INDEX_UNITS: usize = 64;

/// A tag as the index keeps it: its first [`TAG_INDEX_UNITS`] UTF-16 units.
pub(crate) fn tag_units(tag: &str) -> Vec<u16> {
    tag.encode_utf16().take(TAG_INDEX_UNITS).collect()
}

/// `ECString::EqualsNoCase` (0x004C0AA0) over two cut tags.
pub(crate) fn units_equal_no_case(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(&x, &y)| {
            let fold = |u: u16| u8::try_from(u).map_or(u, |b| u16::from(b.to_ascii_lowercase()));
            fold(x) == fold(y)
        })
}

/// The module's tag index (`CCModule` +0x198): every object's tag, cut to its first 64 UTF-16 units, with its id, kept
/// sorted by tag with an ordinal, case-sensitive compare. An object is put in at the lower bound of its tag
/// (`CCModule::SetNamedSlot` 0x00602650 through `FindTagIndex` 0x005FF370), so of equal tags the latest registered
/// comes first. An object is registered as it is made or loaded (`CGameObjectArray::AddObject`), again at each SetTag
/// (taken out, 0x00600270, and put back), and taken out as it is destroyed; a list swap destroys the old list's areas
/// and objects, so the index holds what is in memory: the current list's areas and their objects, the party pool and
/// what it holds, the module. The party object is never in it (`ForScript_GetObjectByTag` 0x005FF450 never answers it).
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct TagIndex {
    entries: Vec<(Vec<u16>, u32)>,
}

impl TagIndex {
    /// The first entry whose tag is not below `key`'s.
    fn lower_bound(&self, key: &[u16]) -> usize {
        self.entries.partition_point(|e| e.0.as_slice() < key)
    }

    /// `object` put in under `tag`, ahead of every other of that tag.
    fn insert(&mut self, tag: &str, object: u32) {
        let key = tag_units(tag);
        let at = self.lower_bound(&key);
        self.entries.insert(at, (key, object));
    }

    /// `object` taken out (`CCModule::RemoveObjectFromTagIndex`, 0x00600270's first half).
    fn remove(&mut self, object: u32) {
        self.entries.retain(|e| e.1 != object);
    }

    /// The objects registered under exactly `tag`, cut as the index holds it, in the index's order.
    fn under(&self, tag: &str) -> impl Iterator<Item = u32> + '_ {
        let key = tag_units(tag);
        let at = self.lower_bound(&key);
        self.entries[at..].iter().take_while(move |e| e.0 == key).map(|e| e.1)
    }

    /// The entries from the lower bound of `tag` on, as (tag units, id): the walk `GetObjectIdByTag` makes.
    fn from(&self, tag: &str) -> (Vec<u16>, &[(Vec<u16>, u32)]) {
        let key = tag_units(tag);
        let at = self.lower_bound(&key);
        (key, &self.entries[at..])
    }

    /// An object given another id (a load's rekey): its entry follows.
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        for e in &mut self.entries {
            if e.1 == old {
                e.1 = new;
            }
        }
    }
}

impl World {
    /// An object's tag set as `SetTag` (0x006693E0) sets it: taken out of the module's tag index and put back with the
    /// tag, so it is the latest of its tag ([`World::register`]).
    pub fn retag(&mut self, id: u32, tag: &str) {
        if let Some(o) = self.get_mut(id) {
            o.tag = tag.to_owned();
        }
        self.register(id);
    }

    /// The module made under the save's campaign id: `CCModule::CCModule` (0x00604410), with a save game whose campaign
    /// struct is there (0x0060472D not taken), reads the struct's ObjectID (field 23, `GetRawDword`) and sets the
    /// module's id to it through the attribute's slot 0x54 (0x0060478C) before `AddObject` registers it (CALL
    /// 0x0060477E). The save's writer keeps the module's id there (`capture`), so a game saved and loaded keeps its
    /// module's id.
    pub fn restore_module_id(&mut self, campaign_id: u32) {
        let module = self.module();
        self.rekey(module, campaign_id); // 0x0060478C
    }

    /// The `nth` object (from 0) with a tag, as GetObjectByTag (211) finds it: entry [lower bound + nth] of the
    /// module's tag index (`CCModule::ForScript_GetObjectByTag` 0x005FF450), so the latest registered first, whatever
    /// its type, area or activity; none past the last of the tag.
    pub fn by_tag(&self, tag: &str, nth: usize) -> Option<u32> {
        self.tag_index().under(tag).nth(nth)
    }

    /// Every object [`World::by_tag`] finds with a tag, in its order.
    pub fn tagged(&self, tag: &str) -> Vec<u32> {
        self.tag_index().under(tag).collect()
    }

    /// `CCModule::GetObjectIdByTag` (0x005FF580): the `skip`th object (from 0) of type `kind` found by its tag without
    /// case in the module's tag index. The asked tag is cut as the index's are (`ECString::Left` at 0x005FF5BF); the
    /// walk starts at its case-sensitive lower bound (`FindTagIndex`, 0x005FF5DC) and stops at the first entry whose
    /// tag differs from it without case (`EqualsNoCase`, JZ at 0x005FF662), so an entry that differs by case and sorts
    /// before the key is never reached, nor one past an entry of another tag. An entry of another type is passed over
    /// and the walk goes on (0x005FF6CC); one of the type counts `skip` down (0x005FF6D5).
    pub fn get_object_id_by_tag(&self, tag: &str, kind: ObjectType, skip: usize) -> Option<u32> {
        let (key, entries) = self.tag_index().from(tag);
        entries
            .iter()
            .take_while(|e| units_equal_no_case(&e.0, &key))
            .filter(|e| self.get(e.1).is_some_and(|o| o.kind == kind))
            .nth(skip)
            .map(|e| e.1)
    }

    /// `CCModule::GetWaypointIdByTag` (0x005FF890): the first waypoint of a tag ([`World::get_object_id_by_tag`] with
    /// the waypoint type pushed from 0x00B59402, none skipped).
    pub fn get_waypoint_id_by_tag(&self, tag: &str) -> Option<u32> {
        self.get_object_id_by_tag(tag, ObjectType::Waypoint, 0)
    }

    /// An object registered under its tag as it stands (`CCModule::AddObjectToTagIndex`, 0x00600270's second half):
    /// taken out where it was and put in ahead of every other of its tag. The party is never registered.
    pub fn register(&mut self, id: u32) {
        // The index is taken out for the call, so the object's tag is read where it stands.
        let mut index = std::mem::take(self.tag_index_mut());
        index.remove(id);
        if let Some(o) = self.get(id).filter(|o| o.kind != ObjectType::Party) {
            index.insert(&o.tag, id);
        }
        *self.tag_index_mut() = index;
    }

    /// An object destroyed leaves the tag index.
    pub(crate) fn unregister(&mut self, id: u32) {
        self.tag_index_mut().remove(id);
    }
}
