//! `CCModule`'s tag index: objects found by tag; and the module's own id.

use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;

/// The units of a tag the module's tag index holds (`CCModule::GetObjectsInAreaByTag` 0x00601860: `ECString::Left(tag, 0x40)` at
/// 0x00601893; `ForScript_GetObjectByTag` 0x005FF450 cuts the same).
pub const TAG_INDEX_UNITS: usize = 64;

impl World {
    /// An object's tag set as `SetTag` (0x006693E0) sets it: taken out of the module's tag index
    /// and put back with the tag, so it is the latest of its tag (`register`).
    pub fn retag(&mut self, id: u32, tag: &str) {
        if let Some(o) = self.objects.get_mut(&id) {
            o.tag = tag.to_owned();
        }
        self.register(id);
    }

    /// The module made under the save's campaign id: `CCModule::CCModule` (0x00604410), with a save game whose campaign struct
    /// is there (0x0060472D not taken), reads the struct's ObjectID (field 23, `GetRawDword`) and sets the module's id to it
    /// through the attribute's slot 0x54 (0x0060478C) before `AddObject` registers it (CALL 0x0060477E). The save's writer
    /// keeps the module's id there (`capture`), so a game saved and loaded keeps its module's id.
    pub fn restore_module_id(&mut self, campaign_id: u32) {
        let module = self.module();
        self.rekey(module, campaign_id); // 0x0060478C
    }

    /// The `nth` object (from 0) with a tag, as GetObjectByTag (211) finds it in the module's tag
    /// index (+0x198), read by lib-agent-2 (2026-10-18): the index is sorted by an ordinal,
    /// case-sensitive compare of the tag, and an object is inserted at the lower bound of its tag
    /// (0x005FF370, 0x00602650), before every entry of the same tag; the search answers entry
    /// [lower bound + nth] (checked). So among equal tags the newest registration comes first:
    /// one is made when an object is added and again at every SetTag, even to the same tag
    /// (`Object::registered`). No active test and no type filter.
    ///
    /// The index holds the current area list's areas and their objects (a swap builds every area
    /// of the new list, 0x006FABB0, and deletes the old list's, 0x006FBEE0, each object and area
    /// leaving the index as it goes: checked for areas and creatures), and what outlives a swap:
    /// the party pool's creatures and the items they hold (dev/PARTY.md, "A list swap"), and the
    /// module. The host builds every area of the list at its load (`transition::areas_to_build`) and lets them all go at a
    /// swap (`transition::areas_to_let_go`, then `unload`), so an object of an area of the list the party has not entered is
    /// found as in the exe; the index is this filter over the objects there are: `in_index`. Where no list is known
    /// (`current_list` none: a level shown alone, the tests) every object is searched.
    pub fn by_tag(&self, tag: &str, nth: usize) -> Option<u32> {
        self.tagged(tag).get(nth).copied()
    }

    /// Every object `by_tag` finds with a tag, in its order.
    /// The tag is compared exactly, case and all, each side cut to its first 64 UTF-16 units as
    /// the index holds them, and the party is never found: it is not in the index
    /// (`CCModule::ForScript_GetObjectByTag` 0x005FF450, DAOLib dev/script_commands/objects.md).
    pub fn tagged(&self, tag: &str) -> Vec<u32> {
        // Compared in place, with no copy of each object's tag: this runs over every object at each call (#333).
        fn cut(t: &str) -> impl Iterator<Item = u16> + '_ {
            t.encode_utf16().take(TAG_INDEX_UNITS)
        }
        let matching: Vec<&Object> = self
            .objects
            .values()
            .filter(|o| o.kind != ObjectType::Party && cut(&o.tag).eq(cut(tag)))
            .collect();
        // The pool, a walk over every object too, only for a tag something has.
        let pool = match &self.current_list {
            Some(_) if !matching.is_empty() => crate::game::party::membership::pool(self),
            _ => Vec::new(),
        };
        let mut found: Vec<(u64, u32)> = matching
            .into_iter()
            .filter(|o| self.in_index(o, &pool))
            .map(|o| (o.registered, o.id))
            .collect();
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.into_iter().map(|(_, id)| id).collect()
    }

    /// Whether the exe's tag index would hold an object (`by_tag`): the module (and the party, which
    /// `tagged` leaves out all the same); an
    /// area of the current list; a creature of the party pool; an item by whoever holds it; any
    /// other object by its area.
    fn in_index(&self, o: &Object, pool: &[u32]) -> bool {
        let Some(list) = &self.current_list else { return true };
        let mut o = o;
        // Bounded: an item held by an item is not expected, a cycle never.
        for _ in 0..8 {
            match o.kind {
                ObjectType::Module | ObjectType::Party => return true,
                ObjectType::Area => return o.list == *list,
                _ if pool.contains(&o.id) => return true,
                _ => {}
            }
            let holder = o.item.as_ref().map_or(OBJECT_INVALID, |i| i.owner);
            let next = if holder != OBJECT_INVALID { holder } else { o.area };
            match self.get(next) {
                Some(n) => o = n,
                None => return false,
            }
        }
        false
    }

    /// `CCModule::GetObjectIdByTag` (0x005FF580): the `skip`th object (from 0) of type `kind` found by its tag without case
    /// in the module's tag index (the objects `in_index` holds, sorted as `SetNamedSlot` 0x00602650 keeps them: by the cut
    /// tag's units, case-sensitively, and of equal tags the newest registration first). The asked tag is cut as the index's
    /// are (`ECString::Left` at 0x005FF5BF); the walk starts at its case-sensitive lower bound (`FindTagIndex`, 0x005FF5DC)
    /// and stops at the first entry whose tag differs from it without case (`EqualsNoCase`, JZ at 0x005FF662), so an entry
    /// that differs by case and sorts before the key is never reached, nor one past an entry of another tag. An entry of
    /// another type is passed over and the walk goes on (0x005FF6CC); one of the type counts `skip` down (0x005FF6D5).
    pub fn get_object_id_by_tag(&self, tag: &str, kind: ObjectType, skip: usize) -> Option<u32> {
        use crate::world::transition::{tag_units, units_equal_no_case};
        let pool = match &self.current_list {
            Some(_) => crate::game::party::membership::pool(self),
            None => Vec::new(),
        };
        let mut index: Vec<(Vec<u16>, u64, u32, ObjectType)> = self
            .objects
            .values()
            .filter(|o| o.kind != ObjectType::Party && self.in_index(o, &pool))
            .map(|o| (tag_units(&o.tag), o.registered, o.id, o.kind))
            .collect();
        index.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let key = tag_units(tag);
        let lower = index.partition_point(|e| e.0 < key);
        index[lower..]
            .iter()
            .take_while(|e| units_equal_no_case(&e.0, &key))
            .filter(|e| e.3 == kind)
            .nth(skip)
            .map(|e| e.2)
    }

    /// `CCModule::GetWaypointIdByTag` (0x005FF890): the first waypoint of a tag ([`World::get_object_id_by_tag`] with the
    /// waypoint type pushed from 0x00B59402, none skipped).
    pub fn get_waypoint_id_by_tag(&self, tag: &str) -> Option<u32> {
        self.get_object_id_by_tag(tag, ObjectType::Waypoint, 0)
    }

    /// A tag registered again (SetTag, 0x00602650's insert after a removal): the object goes before
    /// every other of its tag.
    pub fn register(&mut self, id: u32) {
        self.registrations += 1;
        let at = self.registrations;
        if let Some(o) = self.objects.get_mut(&id) {
            o.registered = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// `CCModule::CCModule` (0x00604410): a loaded game's module takes the save's campaign ObjectID as its id (0x0060478C),
    /// and the world's module handle and the object under it follow.
    #[test]
    fn module_constructor_0x00604410_takes_the_saves_campaign_id() {
        /// Fixture: a campaign ObjectID a save kept, not one the new world has given out.
        const SAVED_MODULE_ID: u32 = 4321;
        let mut world = World::default();
        let before = world.module();
        world.restore_module_id(SAVED_MODULE_ID);
        assert_eq!(world.module(), SAVED_MODULE_ID);
        assert!(world.get(SAVED_MODULE_ID).is_some_and(|o| o.kind == ObjectType::Module));
        assert!(world.get(before).is_none());
    }

    /// `CCModule::CCModule` (0x00604410): the module registers under the saved id (`AddObject` 0x0060477E after the set at
    /// 0x00604758), so an object made after the load is never given the module's id, even one the new world would have
    /// given out next.
    #[test]
    fn module_constructor_0x00604410_keeps_the_saved_id_from_later_objects() {
        let mut world = World::default();
        let probe = world.add(ObjectType::Placeable, "probe", "probe", OBJECT_INVALID, Vec3::ZERO);
        let saved = probe + 1;
        world.restore_module_id(saved);
        for _ in 0..4 {
            let id = world.add(ObjectType::Placeable, "later", "later", OBJECT_INVALID, Vec3::ZERO);
            assert_ne!(id, saved);
        }
        assert_eq!(world.module(), saved);
        assert!(world.get(saved).is_some_and(|o| o.kind == ObjectType::Module));
    }

    /// `CCModule::CCModule` (0x00604410) with no campaign struct (the jump to 0x0060475A): the module keeps the id
    /// `AddObject` gave it (0x0060477E), and that id holds the module.
    #[test]
    fn module_constructor_0x00604410_without_a_save_keeps_its_own_id() {
        let world = World::default();
        let module = world.module();
        assert!(world.get(module).is_some_and(|o| o.kind == ObjectType::Module));
    }

    /// `CCModule::CCModule` (0x00604410) makes the module empty: no event switched off (+0x178, size 0 at 0x006044D0), no
    /// listener (+0x184), no stage (+0x388 at 0x0060479E) and a fresh tutorial control (0x00604873: no entries, off,
    /// nothing waited for). The shared character area and table names (+0x350, +0x36C) the constructor leaves empty are
    /// not asked here: `CCModule::Load` (0x00605430) fills them with their defaults (0x006057F3, 0x00605803) before anything
    /// reads them, and the world stands for the module as its load leaves them.
    #[test]
    fn module_constructor_0x00604410_starts_the_module_empty() {
        let world = World::default();
        let module = world.module();
        assert!(world.get(module).is_some_and(|o| o.disabled_events.is_empty()));
        assert!((0..64).all(|kind| world.listeners_of(module, kind).is_empty()));
        assert_eq!(world.stage_area, None);
        let tutorials = &world.interface.tutorials;
        assert!(tutorials.entries.is_empty());
        assert!(!tutorials.enabled);
        assert_eq!(tutorials.waiting, None);
        assert_eq!(tutorials.training_step(), 0);
    }

    /// `CCModule::FindTagIndex` 0x005FF370 compares the tag unit by unit, an exact `CMP DX, word ptr [ECX]` (0x005FF3FB):
    /// a tag in another case is another tag.
    #[test]
    fn find_tag_index_0x005ff370_the_tag_is_compared_case_sensitively() {
        let mut w = World::default();
        let m = w.module();
        let o = w.add(ObjectType::Placeable, "Chest", "", m, Vec3::ZERO);
        assert_eq!(w.by_tag("Chest", 0), Some(o));
        assert_eq!(w.by_tag("chest", 0), None);
        assert_eq!(w.by_tag("CHEST", 0), None);
    }

    /// `CCModule::FindTagIndex` 0x005FF370 answers the lower bound of the tag: the callers' walk from it finds every object of
    /// the tag and no other.
    #[test]
    fn find_tag_index_0x005ff370_every_object_of_the_tag_is_found_and_no_other() {
        let mut w = World::default();
        let m = w.module();
        let a = w.add(ObjectType::Placeable, "b", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "a", "", m, Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "b", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "c", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "bb", "", m, Vec3::ZERO);
        let mut found = w.tagged("b");
        found.sort_unstable();
        let mut want = vec![a, b];
        want.sort_unstable();
        assert_eq!(found, want);
    }

    /// `CCModule::SetNamedSlot` 0x00602650 inserts at `FindTagIndex`'s (0x005FF370) lower bound, before every entry of the
    /// same tag: the newest registration comes first, and a SetTag to the same tag brings an object to the front.
    #[test]
    fn find_tag_index_0x005ff370_the_newest_registration_of_a_tag_comes_first() {
        let mut w = World::default();
        let m = w.module();
        let first = w.add(ObjectType::Placeable, "same", "", m, Vec3::ZERO);
        let second = w.add(ObjectType::Placeable, "same", "", m, Vec3::ZERO);
        assert_eq!(w.tagged("same"), vec![second, first]);
        w.retag(first, "same");
        assert_eq!(w.tagged("same"), vec![first, second]);
        assert_eq!(w.by_tag("same", 0), Some(first));
        assert_eq!(w.by_tag("same", 1), Some(second));
        assert_eq!(w.by_tag("same", 2), None);
    }

    /// `CCModule::FindTagIndex` 0x005FF370 over an index with no entry of the tag (or an empty one, answered 0 at
    /// 0x005FF3AD): the walk finds nothing.
    #[test]
    fn find_tag_index_0x005ff370_a_tag_no_entry_has_finds_nothing() {
        let mut w = World::default();
        assert!(w.tagged("nobody").is_empty());
        let m = w.module();
        w.add(ObjectType::Placeable, "somebody", "", m, Vec3::ZERO);
        assert!(w.tagged("nobody").is_empty());
        assert_eq!(w.by_tag("nobody", 0), None);
    }

    /// EqualsNoCase at 0x005FF65B, the type at 0x005FF6C8, the entry's id at 0x005FF6F0: an object of the tag in another
    /// case and of the type asked is found. The asked tag sorts just before the waypoint's, no other tag between them (the
    /// world's hero, "player", sorts before both), so the walk reaches it (0x005FF662).
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_finds_the_tag_without_case_and_the_type() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "wp_gate", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("wp_gate", ObjectType::Waypoint, 0), Some(wp));
        assert_eq!(w.get_object_id_by_tag("wp_GATE", ObjectType::Waypoint, 0), Some(wp));
    }

    /// OR EAX, -1 at 0x005FF71C: a tag no object has, or one only another type has, finds none.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_nothing_of_the_tag_and_type_is_none() {
        let mut w = World::default();
        let m = w.module();
        w.add(ObjectType::Placeable, "chest", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("nobody", ObjectType::Placeable, 0), None);
        assert_eq!(w.get_object_id_by_tag("chest", ObjectType::Waypoint, 0), None);
    }

    /// FindTagIndex at 0x005FF5DC: the walk starts at the asked tag's case-sensitive lower bound, so 'AB', which sorts
    /// before 'ab', is not reached by 'ab'; 'ab' sorts after 'AB' and is reached by it.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_starts_at_the_case_sensitive_lower_bound() {
        let mut w = World::default();
        let m = w.module();
        w.add(ObjectType::Waypoint, "AB", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("ab", ObjectType::Waypoint, 0), None);
        let mut w = World::default();
        let m = w.module();
        let low = w.add(ObjectType::Waypoint, "ab", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("AB", ObjectType::Waypoint, 0), Some(low));
    }

    /// JZ at 0x005FF662: the walk stops at the first tag that differs without case, of whatever type. A placeable 'Ac' sorts
    /// between 'Ab' and the waypoint 'aB', so 'Ab' does not reach the waypoint.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_stops_at_the_first_other_tag() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "aB", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("Ab", ObjectType::Waypoint, 0), Some(wp));
        w.add(ObjectType::Placeable, "Ac", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("Ab", ObjectType::Waypoint, 0), None);
    }

    /// JNZ at 0x005FF6CC: an object of the tag but another type is passed over and the walk goes on to the next.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_passes_over_another_type() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "same", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "same", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("same", ObjectType::Waypoint, 0), Some(wp));
    }

    /// SUB at 0x005FF6D5: `skip` counts down over the matches of the type only; the one reached at 0 is answered.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_skip_counts_matches_of_the_type() {
        let mut w = World::default();
        let m = w.module();
        let oldest = w.add(ObjectType::Waypoint, "t", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "t", "", m, Vec3::ZERO);
        let newest = w.add(ObjectType::Waypoint, "t", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("t", ObjectType::Waypoint, 0), Some(newest));
        assert_eq!(w.get_object_id_by_tag("t", ObjectType::Waypoint, 1), Some(oldest));
        assert_eq!(w.get_object_id_by_tag("t", ObjectType::Waypoint, 2), None);
    }

    /// SetNamedSlot 0x00602650 inserts at the lower bound: of equal tags the newest registration is found, and a SetTag to
    /// the same tag brings an object to the front.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_the_newest_of_a_tag_comes_first() {
        let mut w = World::default();
        let m = w.module();
        let first = w.add(ObjectType::Waypoint, "same", "", m, Vec3::ZERO);
        let second = w.add(ObjectType::Waypoint, "same", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("same", ObjectType::Waypoint, 0), Some(second));
        w.retag(first, "same");
        assert_eq!(w.get_object_id_by_tag("same", ObjectType::Waypoint, 0), Some(first));
    }

    /// ECString::Left with 0x40 at 0x005FF5BF: tags agreeing in their first `TAG_INDEX_UNITS` units match.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_only_the_first_units_are_compared() {
        let mut w = World::default();
        let m = w.module();
        let stem = "x".repeat(TAG_INDEX_UNITS);
        let o = w.add(ObjectType::Waypoint, &format!("{stem}a"), "", m, Vec3::ZERO);
        assert_eq!(
            w.get_object_id_by_tag(&format!("{stem}B"), ObjectType::Waypoint, 0),
            Some(o)
        );
        assert_eq!(w.get_object_id_by_tag(&stem[1..], ObjectType::Waypoint, 0), None);
    }

    /// EqualsNoCase 0x004C0AA0 at 0x005FF65B: the lengths must be equal (0x004C0AC6) and only A to Z are folded
    /// (WideEqualNoCase 0x004C0350, 0x004C037C .. 0x004C0391). The walk reaches the entry in each case here (the asked tag
    /// sorts before it), and it is another tag: a letter outside ASCII in its other case, and a tag the asked one begins.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_folds_ascii_letters_only_and_needs_the_whole_tag() {
        let mut w = World::default();
        let m = w.module();
        let accented = w.add(ObjectType::Waypoint, "\u{e9}t\u{e9}", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("\u{c9}t\u{e9}", ObjectType::Waypoint, 0), None);
        assert_eq!(
            w.get_object_id_by_tag("\u{e9}T\u{e9}", ObjectType::Waypoint, 0),
            Some(accented)
        );
        let mut w = World::default();
        let m = w.module();
        let whole = w.add(ObjectType::Waypoint, "gate_north", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("gate", ObjectType::Waypoint, 0), None);
        assert_eq!(
            w.get_object_id_by_tag("GATE_NORTH", ObjectType::Waypoint, 0),
            Some(whole)
        );
    }

    /// PUSH 0x0 at 0x005FF89B: none skipped, so of the waypoints of a tag (matched without case) the newest registered is
    /// answered, and a SetTag to the same tag makes an older one the newest.
    #[test]
    fn cc_module_get_waypoint_id_by_tag_0x005ff890_finds_the_newest_waypoint_of_the_tag() {
        let mut w = World::default();
        let m = w.module();
        let older = w.add(ObjectType::Waypoint, "wp", "", m, Vec3::ZERO);
        let newest = w.add(ObjectType::Waypoint, "wp", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("wP"), Some(newest));
        assert_eq!(w.get_waypoint_id_by_tag("wp"), Some(newest));
        w.retag(older, "wp");
        assert_eq!(w.get_waypoint_id_by_tag("wp"), Some(older));
    }

    /// The type byte from 0x00B59402 at 0x005FF890: only a waypoint is answered; a newer object of another type with the
    /// tag is passed over, and a tag only other types have finds none.
    #[test]
    fn cc_module_get_waypoint_id_by_tag_0x005ff890_only_a_waypoint_is_answered() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "spot", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "spot", "", m, Vec3::ZERO);
        w.add(ObjectType::Trigger, "spot", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("spot"), Some(wp));
        w.add(ObjectType::Placeable, "chest", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("chest"), None);
    }

    /// CALL 0x005FF580 then RET 0x4: GetObjectIdByTag's none is passed through for a tag no waypoint has.
    #[test]
    fn cc_module_get_waypoint_id_by_tag_0x005ff890_no_waypoint_of_the_tag_is_none() {
        let mut w = World::default();
        assert_eq!(w.get_waypoint_id_by_tag("wp_gate"), None);
        let m = w.module();
        w.add(ObjectType::Waypoint, "wp_other", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("wp_gate"), None);
    }

    /// The index holds a tag cut to its first `TAG_INDEX_UNITS` units and GetObjectByTag (0x005FF450) cuts the asked one the
    /// same before `FindTagIndex` (0x005FF370): tags agreeing in those units find the same objects.
    #[test]
    fn find_tag_index_0x005ff370_only_the_first_64_units_are_compared() {
        let mut w = World::default();
        let m = w.module();
        let stem = "x".repeat(TAG_INDEX_UNITS);
        let o = w.add(ObjectType::Placeable, &format!("{stem}a"), "", m, Vec3::ZERO);
        assert_eq!(w.by_tag(&format!("{stem}b"), 0), Some(o));
        assert_eq!(w.by_tag(&stem, 0), Some(o));
        assert_eq!(w.by_tag(&stem[1..], 0), None);
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;
    use crate::math::Vec3;

    /// `CCModule::SetNamedSlot` (0x00602650): the entry holds the tag and the object's id (0x006026CC), so the object is
    /// found by its tag once its tag is set.
    #[test]
    fn set_named_slot_0x00602650_lists_the_object_under_its_tag() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "first", "p", w.module(), Vec3::ZERO);
        w.retag(a, "chest");
        assert_eq!(w.by_tag("chest", 0), Some(a));
        assert_eq!(w.tagged("chest"), vec![a]);
    }

    /// The entry goes in at its tag's lower bound (`FindTagIndex` 0x005FF370, inserted at 0x00602724): before every entry
    /// of the same tag, so the newest is found first and the older after it.
    #[test]
    fn set_named_slot_0x00602650_puts_the_newest_first_among_equal_tags() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "guard", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "guard", "b", w.module(), Vec3::ZERO);
        assert_eq!(w.tagged("guard"), vec![b, a]);
        w.retag(a, "guard");
        assert_eq!(w.by_tag("guard", 0), Some(a));
        assert_eq!(w.by_tag("guard", 1), Some(b));
        assert_eq!(w.by_tag("guard", 2), None);
    }

    /// `ECString::Left` with 0x40 (0x00602689..0x00602699): only the tag's first 64 units are kept, so two tags agreeing
    /// in them are one key, the newer first, and a longer tag is found by its first 64 units.
    #[test]
    fn set_named_slot_0x00602650_keeps_the_first_64_units_of_the_tag() {
        let mut w = World::default();
        let base = "t".repeat(TAG_INDEX_UNITS);
        let a = w.add(ObjectType::Placeable, &format!("{base}x"), "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, &format!("{base}yz"), "b", w.module(), Vec3::ZERO);
        assert_eq!(w.tagged(&base), vec![b, a]);
        assert_eq!(w.by_tag(&format!("{base}x"), 0), Some(b));
        assert_eq!(w.by_tag(&"t".repeat(TAG_INDEX_UNITS - 1), 0), None);
    }

    /// `FindTagIndex` (0x005FF370) compares the raw units: a tag that differs only by case is another key.
    #[test]
    fn set_named_slot_0x00602650_files_the_tag_with_its_case() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "p", "a", w.module(), Vec3::ZERO);
        w.retag(a, "Chest");
        assert_eq!(w.by_tag("Chest", 0), Some(a));
        assert_eq!(w.by_tag("chest", 0), None);
        assert_eq!(w.by_tag("CHEST", 0), None);
    }

    /// A tag no entry has (the lower bound at the count, pushed at the end, 0x0060271C..0x00602730) is still listed, and
    /// the entries already there keep their place.
    #[test]
    fn set_named_slot_0x00602650_lists_a_tag_no_entry_has() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "aaa", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "p", "b", w.module(), Vec3::ZERO);
        w.retag(b, "zzz");
        assert_eq!(w.by_tag("zzz", 0), Some(b));
        assert_eq!(w.by_tag("aaa", 0), Some(a));
    }
}
