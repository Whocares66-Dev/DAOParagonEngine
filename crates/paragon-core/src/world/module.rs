//! The module's tag index: every object in memory found by its tag, the latest registered first (GetObjectByTag, a
//! transition's arrival waypoint); and the module's own id.

use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;
use std::sync::Arc;

use crate::world::World;
use crate::world::state::object::ObjectType;

/// The units of a tag the module's tag index holds (`CCModule::GetObjectsInAreaByTag` 0x00601860: `ECString::Left(tag,
/// 0x40)` at 0x00601893; `ForScript_GetObjectByTag` 0x005FF450 cuts the same).
pub const TAG_INDEX_UNITS: usize = 64;

/// A tag encoded on the stack to its first [`TAG_INDEX_UNITS`] UTF-16 units, avoiding heap allocation on lookups.
struct TagKey {
    units: [u16; TAG_INDEX_UNITS],
    len: u8,
}

impl TagKey {
    fn from_str(tag: &str) -> Self {
        let mut units = [0u16; TAG_INDEX_UNITS];
        let len = if tag.is_ascii() {
            let bytes = tag.as_bytes();
            let len = bytes.len().min(TAG_INDEX_UNITS);
            for (dst, &b) in units[..len].iter_mut().zip(&bytes[..len]) {
                *dst = u16::from(b);
            }
            len
        } else {
            let mut len = 0;
            for unit in tag.encode_utf16().take(TAG_INDEX_UNITS) {
                units[len] = unit;
                len += 1;
            }
            len
        };
        Self { units, len: len as u8 }
    }

    fn as_slice(&self) -> &[u16] {
        &self.units[..usize::from(self.len)]
    }
}

/// Owned UTF-16 tag units shared between the sorted tag map and the reverse id map.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct TagUnits(Arc<[u16]>);

impl TagUnits {
    fn from_slice(units: &[u16]) -> Self {
        Self(Arc::from(units))
    }

    fn as_slice(&self) -> &[u16] {
        &self.0
    }
}

impl Borrow<[u16]> for TagUnits {
    fn borrow(&self) -> &[u16] {
        &self.0
    }
}

/// `ECString::EqualsNoCase` (0x004C0AA0) over two cut tags.
fn units_equal_no_case(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(&x, &y)| {
            x == y || {
                let fold = |u: u16| {
                    if (u16::from(b'A')..=u16::from(b'Z')).contains(&u) {
                        u | 0x20
                    } else {
                        u
                    }
                };
                fold(x) == fold(y)
            }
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
    /// Objects grouped by cut UTF-16 tag in ascending ordinal order; each `Vec` stores oldest-to-newest so pushing is
    /// O(1) and iterating in reverse yields newest-first.
    by_tag: BTreeMap<TagUnits, Vec<u32>>,
    /// Reverse lookup from object id to its current cut tag, avoiding O(N) scans on remove, retag, and rekey.
    by_id: HashMap<u32, TagUnits>,
    /// Loaded area IDs in ascending ID order so area-by-tag lookups avoid scanning all `Objects` (and include empty
    /// areas that have no entry in `AreaObjects`).
    areas: std::collections::BTreeSet<u32>,
}

impl TagIndex {
    /// `object` registered under `key`, moving it ahead of every other object of that tag.
    fn upsert(&mut self, key: &[u16], object: u32) {
        if let Some(old_key) = self.by_id.get(&object) {
            if old_key.as_slice() == key {
                if let Some(list) = self.by_tag.get_mut(key) {
                    if let Some(pos) = list.iter().rposition(|&id| id == object) {
                        if pos + 1 != list.len() {
                            list.remove(pos);
                            list.push(object);
                        }
                    } else {
                        list.push(object);
                    }
                }
                return;
            }
            self.remove(object);
        }
        if let Some((existing_key, list)) = self
            .by_tag
            .range_mut::<[u16], _>((Bound::Included(key), Bound::Included(key)))
            .next()
        {
            let shared = existing_key.clone();
            list.push(object);
            self.by_id.insert(object, shared);
        } else {
            let shared = TagUnits::from_slice(key);
            self.by_tag.insert(shared.clone(), vec![object]);
            self.by_id.insert(object, shared);
        }
    }

    /// `object` taken out (`CCModule::RemoveObjectFromTagIndex`, 0x00600270's first half).
    fn remove(&mut self, object: u32) {
        self.areas.remove(&object);
        let Some(key) = self.by_id.remove(&object) else {
            return;
        };
        let empty = if let Some(list) = self.by_tag.get_mut(key.as_slice()) {
            list.retain(|&id| id != object);
            list.is_empty()
        } else {
            false
        };
        if empty {
            self.by_tag.remove(key.as_slice());
        }
    }

    /// The `nth` object registered under exactly `tag` (latest first), cut as the index holds it.
    pub fn nth(&self, tag: &str, nth: usize) -> Option<u32> {
        let key = TagKey::from_str(tag);
        let list = self.by_tag.get(key.as_slice())?;
        let index = list.len().checked_sub(1)?.checked_sub(nth)?;
        Some(list[index])
    }

    /// An object given another id (a load's rekey): its entry follows.
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        if old == new {
            return;
        }
        if self.areas.remove(&old) {
            self.areas.insert(new);
        }
        let Some(key) = self.by_id.remove(&old) else {
            return;
        };
        if let Some(list) = self.by_tag.get_mut(key.as_slice()) {
            for slot in list {
                if *slot == old {
                    *slot = new;
                }
            }
        }
        self.by_id.insert(new, key);
    }
}

impl World {
    /// An object's tag set as `SetTag` (0x006693E0) sets it: taken out of the module's tag index and put back with the
    /// tag, so it is the latest of its tag ([`World::register`]).
    pub fn retag(&mut self, id: u32, tag: &str) {
        if let Some(o) = self.get_mut(id) {
            o.tag.clear();
            o.tag.push_str(tag);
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
        self.tag_index().nth(tag, nth)
    }

    /// Every object [`World::by_tag`] finds with a tag, in its order.
    pub fn tagged(&self, tag: &str) -> Vec<u32> {
        self.tagged_iter(tag).collect()
    }

    /// Borrow the matching tag bucket in GetObjectByTag order.
    pub(crate) fn tagged_iter(&self, tag: &str) -> impl Iterator<Item = u32> + '_ {
        let key = TagKey::from_str(tag);
        self.tag_index()
            .by_tag
            .get(key.as_slice())
            .into_iter()
            .flatten()
            .rev()
            .copied()
    }

    /// `CCModule::GetObjectIdByTag` (0x005FF580): the `skip`th object (from 0) of type `kind` found by its tag without
    /// case in the module's tag index. The asked tag is cut as the index's are (`ECString::Left` at 0x005FF5BF); the
    /// walk starts at its case-sensitive lower bound (`FindTagIndex`, 0x005FF5DC) and stops at the first entry whose
    /// tag differs from it without case (`EqualsNoCase`, JZ at 0x005FF662), so an entry that differs by case and sorts
    /// before the key is never reached, nor one past an entry of another tag. An entry of another type is passed over
    /// and the walk goes on (0x005FF6CC); one of the type counts `skip` down (0x005FF6D5).
    pub fn get_object_id_by_tag(&self, tag: &str, kind: ObjectType, skip: usize) -> Option<u32> {
        let key = TagKey::from_str(tag);
        let key = key.as_slice();
        self.tag_index()
            .by_tag
            .range::<[u16], _>((Bound::Included(key), Bound::Unbounded))
            .take_while(|(entry_key, _)| units_equal_no_case(entry_key.as_slice(), key))
            .flat_map(|(_, ids)| ids.iter().rev().copied())
            .filter(|&id| self.get(id).is_some_and(|o| o.kind == kind))
            .nth(skip)
    }

    /// `CCModule::GetWaypointIdByTag` (0x005FF890): the first waypoint of a tag ([`World::get_object_id_by_tag`] with
    /// the waypoint type pushed from 0x00B59402, none skipped).
    pub fn get_waypoint_id_by_tag(&self, tag: &str) -> Option<u32> {
        self.get_object_id_by_tag(tag, ObjectType::Waypoint, 0)
    }

    /// Lowest-ID loaded area whose tag matches `tag` ASCII case-insensitively, including empty areas.
    pub(crate) fn area_by_tag(&self, tag: &str) -> Option<u32> {
        self.tag_index().areas.iter().copied().find(|&id| {
            self.get(id)
                .is_some_and(|o| o.kind == ObjectType::Area && o.tag.eq_ignore_ascii_case(tag))
        })
    }

    /// An object registered under its tag as it stands (`CCModule::AddObjectToTagIndex`, 0x00600270's second half):
    /// taken out where it was and put in ahead of every other of its tag. The party is never registered.
    pub fn register(&mut self, id: u32) {
        let encoded = self
            .get(id)
            .filter(|o| o.kind != ObjectType::Party)
            .map(|o| (TagKey::from_str(&o.tag), o.kind == ObjectType::Area));
        let index = self.tag_index_mut();
        match encoded {
            Some((key, is_area)) => {
                index.upsert(key.as_slice(), id);
                if is_area {
                    index.areas.insert(id);
                } else {
                    index.areas.remove(&id);
                }
            }
            None => index.remove(id),
        }
    }

    /// An object destroyed leaves the tag index.
    pub(crate) fn unregister(&mut self, id: u32) {
        self.tag_index_mut().remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    #[test]
    fn tag_index_preserves_latest_first_retag_rekey_and_utf16_cut() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "ar", "ar", w.module(), Vec3::ZERO);
        let a = w.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
        assert_eq!(w.tagged("guard"), [b, a]);
        assert_eq!(w.by_tag("guard", 0), Some(b));
        assert_eq!(w.by_tag("guard", 1), Some(a));
        assert_eq!(w.by_tag("guard", 2), None);

        // Re-registering an existing object under the same tag moves it to the front.
        w.retag(a, "guard");
        assert_eq!(w.tagged("guard"), [a, b]);

        // Retagging to a new tag moves it out of the old bucket.
        w.retag(b, "Guard");
        assert_eq!(w.tagged("guard"), [a]);
        assert_eq!(w.tagged("Guard"), [b]);
        assert_eq!(w.get_object_id_by_tag("Guard", ObjectType::Creature, 0), Some(b));
        assert_eq!(w.get_object_id_by_tag("GUard", ObjectType::Creature, 0), Some(b));
        assert_eq!(w.get_object_id_by_tag("guard", ObjectType::Creature, 0), Some(a));

        // ECString::Left(tag, 0x40) at 0x00601893 cuts after the high surrogate.
        // The first two characters share that unit, the third has a different one.
        let prefix = "é".repeat(63);
        let long_a = format!("{prefix}😀_one");
        let long_b = format!("{prefix}😁_two");
        let long_c = format!("{prefix}🧭_one");
        let u = w.add(ObjectType::Waypoint, &long_a, "", area, Vec3::ZERO);
        assert_eq!(w.by_tag(&long_b, 0), Some(u));
        assert_eq!(w.get_waypoint_id_by_tag(&long_b), Some(u));
        assert_eq!(w.by_tag(&long_c, 0), None);
        assert_eq!(w.get_waypoint_id_by_tag(&long_c), None);

        // Rekey updates the entry in place.
        w.rekey(a, a + 500);
        assert_eq!(w.tagged("guard"), [a + 500]);
    }
}
