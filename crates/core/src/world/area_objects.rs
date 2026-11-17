//! An object in an area: the one place where an object enters an area, leaves it, and joins its area's team, so that every
//! change of [`Object::area`](crate::world::state::object::Object::area) passes here and in the exe's order.
//!
//! An object's area is its own (`CCObject` +0x254); the area keeps the object's id in its lists, which follow the object
//! through the calls it makes. In order:
//! - **Enters** ([`World::add_object`], `CCArea::AddObject` 0x0068BF90, reached from `CCObject::SetLocation` 0x00696F90 once
//!   the object has left where it was): it joins the area's lists ([`add_to_object_lists`], 0x00682450); if it is the
//!   controlled creature, the area hears ENTER (8) from it, queued with no delay, unless the entry is a re-add or the area has
//!   ENTER switched off, and the area becomes the current one.
//! - **Leaves** ([`World::remove_object`], `CCObject::RemoveFromArea` 0x00697060 -> `CCArea::RemoveObject` 0x0068B050): it is
//!   in no area after; if it is the controlled creature and alive, the area hears EXIT (9) from it unless switched off, and
//!   stops being the current one; its AI level is asked again.
//! - **Joins its team** ([`World::add_to_team`], `CCArea::AddObjectToTeam` 0x00687980): at every SetLocation into an area,
//!   moved or not, the object goes to the back of its team's list, which GetTeam answers in that order.
//! - **Is spawned** ([`World::add_to_area`]): a creature's, placeable's or trigger's first entry into any area queues SPAWN
//!   (3) to itself, once in its life; one restored from a save is marked spawned ([`World::mark_spawned`]) and gets none.
//!
//! What each list holds is derived from the objects' own fields where it is read: the area's objects by x
//! ([`crate::world::creature::nearest::area_by_x`]) from their positions and the order they joined ([`Object::area_joined`](crate::world::state::object::Object::area_joined)),
//! a team from each object's team and the number its last join took (`team_seq`). So an object moved within its area needs
//! no call here (`CCObject::OnPositionChanged` 0x00697AE0's `CCArea::ResortObjectByX` 0x0067F660 is the x order read again).
//!
//! The host is told of a placed object's entry and leaving through the same two calls: a placeable's walk-grid patch is
//! stamped as it enters and taken back as it leaves.

use crate::scripting::events::EventData;
use crate::scripting::events::Queued;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// An object's first-entry flag, in its `state`: 1 once it has been added to an area or restored from save data, after
/// which no SPAWN is sent ([`World::add_to_area`]; a creature's +0xC54, a placeable's +0x6D0, a trigger's +0x500).
pub const SPAWNED: &str = "spawned";

/// script.ldf's `EVENT_TYPE_ENTER`: the type `CCArea::AddObject` writes at +0x20 of its event (0x0068C0A4).
pub const ENTER: i32 = 8;
/// script.ldf's `EVENT_TYPE_EXIT`: the type `CCArea::RemoveObject` writes at +0x20 of its event (0x0068B14C).
pub const EXIT: i32 = 9;

/// The team id that is no team: `CCArea::AddObjectToTeam` (0x00687980) returns at once for it (0x006879AE), so team -1 has
/// no members.
pub const NO_TEAM: i32 = -1;

/// Whether an object's entry into an area tells the area's script: `CCArea::AddObject`'s flag (0x0068C061), which
/// `CCObject::SetLocation` passes as `mode != 1` (the script's command and the LOCATION event pass mode 0, 0x0065B446 and
/// 0x006A26AF; mode 1 takes the object out and puts it back in the same area).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// An arrival: the controlled creature's ENTER is queued to the area.
    Arrival,
    /// The object put back into the area it was taken out of: no ENTER, the area still made current.
    ReAdd,
}

impl World {
    /// `CCArea::AddObject` (0x0068BF90): `object` joins `area`'s lists, and where it is the controlled creature (its id against
    /// `GetControlledCreature`'s, 0x0068C05A) the area hears ENTER from it, due now (`AIMaster::AddEventDeltaTime(0, 0, ..)`,
    /// 0x0068C0C5), for an [`Entry::Arrival`] into an area with ENTER on (`IsEventTypeEnabled` 0x006800F0 at 0x0068C067), and
    /// the area is made current either way (`CCArea::SetCurrent(true)` 0x006880E0 at 0x0068C0CE: its objects asked their AI
    /// level). Any other object tells the area's script nothing. Whether ENTER was queued.
    ///
    /// The exe takes an object it finds already in the area's id list out first (0x0068BFD8); the one caller that adds an
    /// object again, `CCObject::SetLocation`, has always taken it out by then, so no such case reaches here. The room the
    /// object is given at its place (`RoomAt` and `CCObject::SetRoom`, 0x0068C0E0) is the host's, which finds each object's
    /// room from its position.
    pub fn add_object(&mut self, object: u32, area: u32, entry: Entry) -> bool {
        if !self.get(area).is_some_and(|a| a.kind == ObjectType::Area) {
            return false;
        }
        add_to_object_lists(self, object, area);
        let controlled = crate::game::party::selection::controlled(self);
        if object != controlled || !self.get(object).is_some_and(|o| o.kind == ObjectType::Creature) {
            return false;
        }
        let queued = entry == Entry::Arrival && !crate::scripting::events::gated(self, area, ENTER);
        if queued {
            self.queue_area_event(area, ENTER, object);
        }
        crate::ai::ai_level::set_current(self, area);
        queued
    }

    /// `CCObject::RemoveFromArea` (0x00697060): an object in an area is in none after (its area id -1 at 0x00697079), out of
    /// its team and the area's lists (`RemoveObjectFromTeam`, `CCArea::RemoveObject` 0x0068B050: [`Self::area_hears_exit`]),
    /// and its AI level asked again (slot 0x154, 0x006970B0). An object in no area is left as it is. Whether EXIT was queued.
    pub fn remove_object(&mut self, object: u32) -> bool {
        let Some(area) = self.area(object) else {
            return false;
        };
        if let Some(o) = self.get_mut(object) {
            o.area = OBJECT_INVALID;
        }
        let queued = self.area_hears_exit(object, area);
        crate::ai::ai_level::request_ai_level_update(self, object);
        queued
    }

    /// An area of effect's leaving (`CCAreaOfEffectObject::RemoveFromArea` 0x007E5670): [`Self::remove_object`] where its
    /// area is one (0x0068B050 at 0x007E569B), and its area id -1 either way (0x007E5742, 0x007E5751, 0x007E575F), unlike
    /// `CCObject::RemoveFromArea`, which leaves an id naming no area as it is.
    pub(crate) fn remove_area_of_effect_object(&mut self, aoe: u32) {
        self.remove_object(aoe);
        if let Some(o) = self.get_mut(aoe) {
            o.area = OBJECT_INVALID;
        }
    }

    /// The script's part of `CCArea::RemoveObject` (0x0068B050) as `object` leaves `area`: the controlled creature (its id
    /// against `GetControlledCreature`'s, 0x0068B115), alive (a creature that `IsDead`, slot 0x1D0 at 0x0068B0DC, sends
    /// none), makes the area hear EXIT from it, due now (0x0068B187), unless the area has EXIT switched off
    /// (`IsEventTypeEnabled(9)` at 0x0068B11B), and the area stops being current either way (`SetCurrent(false)` 0x006880E0
    /// at 0x0068B190). Any other object tells the area nothing. Whether EXIT was queued.
    pub(crate) fn area_hears_exit(&mut self, object: u32, area: u32) -> bool {
        if object != crate::game::party::selection::controlled(self)
            || self.creature_dead(object)
            || !self.get(area).is_some_and(|a| a.kind == ObjectType::Area)
        {
            return false;
        }
        let queued = !crate::scripting::events::gated(self, area, EXIT);
        if queued {
            self.queue_area_event(area, EXIT, object);
        }
        crate::ai::ai_level::set_current(self, area);
        queued
    }

    /// ENTER or EXIT queued to `area` from `creature`, due now, as `CCArea::AddObject` and `RemoveObject` make them: the type
    /// and the creator written, the event queued with no delay (`AIMaster::AddEventDeltaTime(0, 0, creature, area, ..)`), so
    /// the area's script hears it at the next drain, never inside the call that moved the creature.
    fn queue_area_event(&mut self, area: u32, kind: i32, creature: u32) {
        let mut event = EventData::new(kind);
        (event.creator, event.target) = (creature, area);
        let at = self.now;
        self.queue_delayed(Queued {
            at,
            event,
            script: None,
        });
    }

    /// `CCArea::AddObjectToTeam` (0x00687980, called from `CCObject::SetLocation` at 0x0069703B whether or not the object
    /// moved, and by SetTeamId and a pooled creature's reset): an object of a team other than [`NO_TEAM`] goes to the back of
    /// its team's list (`push_back` at 0x00687A2A), so GetTeam lists it after those that joined before.
    pub(crate) fn add_to_team(&mut self, object: u32) {
        let in_a_team = self
            .get(object)
            .and_then(|o| o.state.get("team"))
            .is_some_and(|&team| team != NO_TEAM);
        if in_a_team {
            let seq = self.next_team_seq();
            if let Some(o) = self.get_mut(object) {
                o.state.insert("team_seq", seq);
            }
        }
    }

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
    fn next_team_seq(&self) -> i32 {
        self.ids()
            .into_iter()
            .filter_map(|id| self.get(id).and_then(|o| o.state.get("team_seq")).copied())
            .max()
            .map_or(1, |n| n + 1)
    }
}

/// `CCArea::AddToObjectLists` (0x00682450) for an object put in `area`: where it is another area than it was in, it joins
/// the new one's lists at the end (`CCArea::AddToMobileObjectList` 0x00682420, a push at the back where the id is absent),
/// so [`Object::area_joined`](crate::world::state::object::Object::area_joined) is the next join's number; into the area it is in, nothing changes. [`World::add_object`] is
/// its caller for every arrival; the area's own load and a party's placement call it alone, as the exe's
/// `CCArea::AddObject` without a controlled creature among them does.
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
