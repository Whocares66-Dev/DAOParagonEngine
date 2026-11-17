//! `CCArea`'s object lists: an object added to its area, its first entry and its team's order.

use crate::scripting::events::EventData;
use crate::scripting::events::Queued;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// An object's first-entry flag, in its `state`: 1 once it has been added to an area or restored from save data, after
/// which no SPAWN is sent ([`World::add_to_area`]; a creature's +0xC54, a placeable's +0x6D0, a trigger's +0x500).
pub const SPAWNED: &str = "spawned";

impl World {
    /// An object added to its area (the class's add-to-area, vtable +0xF8: a creature's 0x006B6BC0, a placeable's
    /// 0x00750B10, a trigger's 0x0079B6B0; DAOLib dev/LOAD_EVENTS.md "SPAWN at the first entry"): EVENT_TYPE_SPAWN (3)
    /// queued, its creator and target the object itself and no ints, when its first-entry flag ([`SPAWNED`]: +0xC54,
    /// +0x6D0, +0x500) is 0 and the event is not in its disabled set (0x00698490(3), +0x28C); the flag then set to 1 either
    /// way (0x006B6C87), before the object's SetLocation. Any other kind gets none.
    pub fn add_to_area(&mut self, object: u32) {
        let Some(o) = self.objects.get_mut(&object) else { return };
        if !matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Trigger
        ) {
            return;
        }
        let first = o.state.insert(SPAWNED, 1).unwrap_or(0) == 0;
        if first && !o.disabled_events.contains(&3) {
            let mut spawn = EventData::new(3);
            spawn.target = object;
            spawn.creator = object;
            let at = self.now;
            // AIMaster::AddEventDeltaTime(0, 0, self, self, 10, event): CALL 0x006B6C7F, 0x00750BB1, 0x0079B78D.
            self.queue_delayed(Queued {
                at,
                event: spawn,
                script: None,
            });
        }
    }

    /// An object restored from save data: its first-entry flag set (vtable +0x88 sets it to 1), so being added to its
    /// area sends no SPAWN (DAOLib dev/LOAD_EVENTS.md "Never resent").
    pub fn mark_spawned(&mut self, object: u32) {
        if let Some(o) = self.objects.get_mut(&object) {
            o.state.insert(SPAWNED, 1);
        }
    }

    /// The number the next join of a team takes: a team's list is in the order of its joins (`CCArea::AddObjectToTeam`
    /// 0x00687980 pushes at the back), which `GetTeam` answers; an object that never changed team keeps its place by id.
    pub fn next_team_seq(&self) -> i32 {
        self.ids()
            .into_iter()
            .filter_map(|id| self.get(id).and_then(|o| o.state.get("team_seq")).copied())
            .max()
            .map_or(1, |n| n + 1)
    }
}

/// `CCArea::AddToObjectLists` (0x00682450) for an object put in `area`: where it is another area than it was in, it joins the
/// new one's list at the end (`CCArea::AddToMobileObjectList` 0x00682420, called at 0x00682483: a push at the end (0x0068243f, the call of the vector's push_back) where the id is absent, the
/// find at 0x0068242e giving -1, tested at 0x00682436),
/// so [`Object::area_joined`] is the next join's number; into the area it is in, nothing changes. Its caller `CCArea::AddObject`
/// (0x0068BF90, CALL at 0x0068C00E) is where a creature is put in an area.
pub fn add_to_object_lists(world: &mut World, object: u32, area: u32) {
    let next = world.area_joins + 1;
    let Some(o) = world.objects.get_mut(&object) else {
        return;
    };
    if o.area != area {
        o.area = area;
        o.area_joined = next;
        world.area_joins = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;

    /// An object of `kind` at x made in no area, then put in `area` by `AddToObjectLists` (0x00682450).
    fn joined(w: &mut World, kind: ObjectType, x: f32, area: u32) -> u32 {
        let id = w.add(kind, "o", "o", OBJECT_INVALID, Vec3::new(x, 0.0, 0.0));
        add_to_object_lists(w, id, area);
        id
    }

    /// The area's x-sorted list (+0x690) of the ids given, in its order.
    fn by_x(w: &World, area: u32, ids: &[u32]) -> Vec<u32> {
        crate::world::creature::nearest::area_by_x(w, area)
            .into_iter()
            .filter(|id| ids.contains(id))
            .collect()
    }

    /// FindObjectIndexByX (0x0067CD00) and InsertAt at 0x006824C4: an object added goes in before the first one whose x is
    /// not below its own.
    #[test]
    fn add_to_object_lists_0x00682450_inserts_by_x() {
        let (mut w, area) = crate::test_support::world();
        let a = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let c = joined(&mut w, ObjectType::Placeable, 3.0, area);
        let b = joined(&mut w, ObjectType::Placeable, 2.0, area);
        assert_eq!(w.get(b).unwrap().area, area);
        assert_eq!(by_x(&w, area, &[a, b, c]), [a, b, c]);
    }

    /// The lower bound of 0x0067CD00: of equal x, the one added last comes first.
    #[test]
    fn add_to_object_lists_0x00682450_puts_the_latest_first_among_equal_x() {
        let (mut w, area) = crate::test_support::world();
        let first = joined(&mut w, ObjectType::Placeable, 2.0, area);
        let second = joined(&mut w, ObjectType::Creature, 2.0, area);
        let third = joined(&mut w, ObjectType::Placeable, 2.0, area);
        assert_eq!(by_x(&w, area, &[first, second, third]), [third, second, first]);
    }

    /// FindObjectIndexByX answering none, push_back at 0x006824DB: an x above every listed one goes at the end.
    #[test]
    fn add_to_object_lists_0x00682450_pushes_the_greatest_x_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let a = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let b = joined(&mut w, ObjectType::Placeable, 5.0, area);
        let far = joined(&mut w, ObjectType::Placeable, 50.0, area);
        assert_eq!(by_x(&w, area, &[a, b, far]), [a, b, far]);
    }

    /// AddToMobileObjectList (0x00682420, at 0x00682483): a creature goes at the end of the area's creature list, which
    /// GetCreaturesInAOE walks, whatever its x.
    #[test]
    fn add_to_object_lists_0x00682450_appends_a_creature_to_the_areas_creatures() {
        let (mut w, area) = crate::test_support::world();
        let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData::default());
        let early = joined(&mut w, ObjectType::Creature, 9.0, area);
        let late = joined(&mut w, ObjectType::Creature, 1.0, area);
        for c in [early, late] {
            w.get_mut(c).unwrap().creature.regions.push(aoe);
        }
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [early, late]);
    }

    /// An area of effect in `area` that lists each of `creatures` as inside: GetCreaturesInAOE then walks the area's
    /// creature list (+0x680) in its order.
    fn aoe_over(w: &mut World, area: u32, creatures: &[u32]) -> u32 {
        let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData::default());
        for &c in creatures {
            w.get_mut(c).unwrap().creature.regions.push(aoe);
        }
        aoe
    }

    /// AddToMobileObjectList (0x00682420): an id already in the list is found (0x0068242E) and not pushed again (the JNZ
    /// at 0x00682436): a creature put again in the area it is in keeps its place, ahead of one that joined after it.
    #[test]
    fn add_to_mobile_object_list_0x00682420_keeps_the_place_of_one_listed() {
        let (mut w, area) = crate::test_support::world();
        let early = joined(&mut w, ObjectType::Creature, 0.0, area);
        let late = joined(&mut w, ObjectType::Creature, 0.0, area);
        let place = w.get(early).unwrap().area_joined;
        add_to_object_lists(&mut w, early, area);
        assert_eq!(w.get(early).unwrap().area_joined, place);
        let aoe = aoe_over(&mut w, area, &[early, late]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [early, late]);
    }

    /// A creature taken off the area's lists as it leaves (`CCObject::RemoveFromArea` 0x00697060: its area -1 at 0x00697079,
    /// `RemoveFromObjectLists` at 0x0068B07B) is absent again: put back, it is pushed at the end (0x0068243F), behind those
    /// that stayed.
    #[test]
    fn add_to_mobile_object_list_0x00682420_one_that_left_joins_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let first = joined(&mut w, ObjectType::Creature, 0.0, area);
        let second = joined(&mut w, ObjectType::Creature, 0.0, area);
        w.get_mut(first).unwrap().area = OBJECT_INVALID;
        add_to_object_lists(&mut w, first, area);
        assert!(w.get(first).unwrap().area_joined > w.get(second).unwrap().area_joined);
        let aoe = aoe_over(&mut w, area, &[first, second]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [second, first]);
    }

    /// A creature coming from another area is absent from this one's list (the other area's `RemoveFromObjectLists`
    /// leaves it in none here): it joins at the end, though its id is older.
    #[test]
    fn add_to_mobile_object_list_0x00682420_one_from_another_area_joins_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", OBJECT_INVALID, Vec3::ZERO);
        let mover = joined(&mut w, ObjectType::Creature, 0.0, elsewhere);
        let here = joined(&mut w, ObjectType::Creature, 0.0, area);
        add_to_object_lists(&mut w, mover, area);
        let aoe = aoe_over(&mut w, area, &[mover, here]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [here, mover]);
    }

    /// The switch at 0x00682470 falls through to 0x00682492 for every type: a placeable, a waypoint and a creature all join
    /// the x-sorted list.
    #[test]
    fn add_to_object_lists_0x00682450_lists_every_type_by_x() {
        let (mut w, area) = crate::test_support::world();
        let wp = joined(&mut w, ObjectType::Waypoint, 3.0, area);
        let p = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let c = joined(&mut w, ObjectType::Creature, 2.0, area);
        assert_eq!(by_x(&w, area, &[wp, p, c]), [p, c, wp]);
    }
}
