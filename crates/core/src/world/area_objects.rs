//! The objects in an area: what an area keeps of them, and the one place where an object enters an area, leaves it, and
//! joins its area's team, so that the area's lists follow every change of
//! [`Object::area`](crate::world::state::object::Object::area).
//!
//! What an area keeps ([`Area`], `CCArea`'s): its static objects (stores, triggers, placeables, areas of effect,
//! waypoints, sounds) and its mobile ones (creatures and items) each in the order they entered, every one of them in
//! ascending x (the list the searches walk outward from a point), its teams by object type in the order their members
//! joined, and its creature tree ([`crate::world::area::creature_tree`]). The ids only: an object's place, team and area
//! are its own.
//!
//! What happens, in order:
//! - **Enters** ([`World::add_object`], `CCArea::AddObject` 0x0068BF90, reached from `CCObject::SetLocation` 0x00696F90 once
//!   the object has left where it was): it joins the area's lists (`AddToObjectLists` 0x00682450: the x list before the
//!   first object whose x is not below its own); if it is the controlled creature, the area hears ENTER (8) from it, queued
//!   with no delay, unless the entry is a re-add or the area has ENTER switched off, and the area becomes the current one.
//! - **Joins its team** ([`World::add_to_team`], `CCArea::AddObjectToTeam` 0x00687980): at every SetLocation into an area,
//!   moved or not, the object goes to the back of its team's list, so one placed again in the area it is in is listed twice;
//!   GetTeam answers the list in that order.
//! - **Moves** within its area: its x entry is carried past each neighbour whose x is strictly beyond its own
//!   (`CCObject::OnPositionChanged` 0x00697AE0 -> `CCArea::ResortObjectByX` 0x0067F660), so an object landing on another's
//!   x stays on the side it came from. Positions are written in many places here, so the list is carried to the current
//!   positions where it is read ([`World::objects_by_x`]) and kept so once a frame ([`World::carry_areas_by_x`]).
//! - **Leaves** ([`World::remove_object`], `CCObject::RemoveFromArea` 0x00697060 -> `CCArea::RemoveObject` 0x0068B050): a
//!   creature first leaves the creature tree's leaf (0x006B6E60); it is in no area after, out of its team (every entry,
//!   `RemoveObjectFromTeam` 0x00687A50) and the area's lists; if it is the controlled creature and alive, the area hears
//!   EXIT (9) from it unless switched off, and stops being the current one.
//! - **Is spawned** ([`World::add_to_area`]): a creature's, placeable's or trigger's first entry into any area queues SPAWN
//!   (3) to itself, once in its life; one restored from a save is marked spawned ([`World::mark_spawned`]) and gets none.
//! - **Waits** ([`World::add_waiting`], [`World::enter_waiting_objects`]): an area's read makes its placeables and
//!   creatures and keeps them waiting; once every area of the list has been read, each area in the list's order enters
//!   its waiting placeables, then its waiting creatures, each with its SPAWN and its team (`CCArea::AddWaitingObjects`
//!   0x0067F420 from `GameModeLoading::IsAnyObjectLoading` 0x006C6EE0). The area's waypoints, triggers, sounds, stores
//!   and areas of effect enter as they are read.
//!
//! The area's own load and the party's placement put objects in an area's lists with no event ([`World::put_in_area`]).
//! A projectile carries an area's id and is in none of its lists: `CProjectile::Start` (0x007E8700) writes its +0x254 and
//! puts its model in the area's scene, and never calls `CCArea::AddObject`.

use crate::scripting::events::EventData;
use crate::scripting::events::Queued;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::area::creature_tree::CreatureTree;
use crate::world::area_index::{TeamMaps, find_index_by_x};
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

/// The object state that holds an object's team (`CCObject` +0x3C4), which SetTeamId writes and the area's team lists
/// follow.
pub const TEAM: &str = "team";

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

/// Which of an area's two lists an object of a kind is kept in (`CCArea::AddToObjectLists` 0x00682450's switch on the type
/// byte: 5, 8, 10, 12, 13 and 15 static, 6, 7 and 9 mobile); every kind that enters is in the x list too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Static,
    Mobile,
}

impl Kept {
    fn of(kind: ObjectType) -> Option<Kept> {
        match kind {
            ObjectType::Store
            | ObjectType::Trigger
            | ObjectType::Placeable
            | ObjectType::AreaOfEffect
            | ObjectType::Waypoint
            | ObjectType::Sound => Some(Kept::Static),
            ObjectType::Creature | ObjectType::Item | ObjectType::Projectile => Some(Kept::Mobile),
            ObjectType::Module | ObjectType::Area | ObjectType::Party | ObjectType::Map | ObjectType::MapPatch => None,
        }
    }
}

/// What an area keeps of the objects in it (`CCArea`): their ids in three lists, its teams and its creature tree.
#[derive(Clone, Debug, Default)]
pub struct Area {
    /// The static objects in the order they entered (`AddToStaticObjectList`).
    statics: Vec<u32>,
    /// The mobile objects in the order they entered (+0x680, `AddToMobileObjectList` 0x00682420): the creature tree's
    /// members and an area of effect's creatures are taken in this order.
    mobiles: Vec<u32>,
    /// Every object of the area in ascending x (+0x690), as of the last carry ([`World::objects_by_x`]).
    by_x: Vec<u32>,
    /// The teams, by object type then team id, each in the order of its joins (`GetTeamMapForType` 0x006863C0).
    teams: TeamMaps,
    /// The creature tree as the controlled creature's last frame here built it (+0x584).
    pub(crate) tree: Option<CreatureTree>,
    /// The placeables the area's read made, waiting to enter (+0x244, `CCArea::ReadPlaceableList` 0x00683380).
    waiting_placeables: Vec<u32>,
    /// The creatures the area's read made, waiting to enter after its placeables (+0x254, `CCArea::ReadCreatureList`
    /// 0x00683820).
    waiting_creatures: Vec<u32>,
    /// What the party has seen of the area's rooms, and the doors between them ([`crate::world::rooms::AreaRooms`]).
    pub(crate) rooms: crate::world::rooms::AreaRooms,
}

impl Area {
    /// `object` of `kind` at `x` put in: at the back of its own list where it is not there (0x00682420 tests for it), and
    /// before the first x-list entry whose x is not below its own (`FindObjectIndexByX` 0x0067CD00), at the back for none.
    /// The x list is carried to the current places first.
    fn join(&mut self, object: u32, kind: ObjectType, x: f32, x_of: &dyn Fn(u32) -> Option<f32>) {
        let list = match Kept::of(kind) {
            Some(Kept::Static) => &mut self.statics,
            Some(Kept::Mobile) => &mut self.mobiles,
            None => return,
        };
        if !list.contains(&object) {
            list.push(object);
        }
        if self.by_x.contains(&object) {
            return;
        }
        carry_by_x(&mut self.by_x, x_of);
        match find_index_by_x(&self.by_x, x, x_of) {
            Some(at) => self.by_x.insert(at, object),
            None => self.by_x.push(object),
        }
    }

    /// `object` taken out of the three lists (`CCArea::RemoveFromObjectLists` 0x0067FC10).
    fn leave(&mut self, object: u32) {
        for list in [&mut self.statics, &mut self.mobiles, &mut self.by_x] {
            list.retain(|&o| o != object);
        }
    }

    /// The mobile objects in the order they entered.
    pub fn mobiles(&self) -> &[u32] {
        &self.mobiles
    }

    /// The static objects in the order they entered.
    pub fn statics(&self) -> &[u32] {
        &self.statics
    }

    /// The members of `team` whose type byte is `type_byte` ([`ObjectType::type_byte`]), in the order of their joins.
    pub fn team(&self, type_byte: u8, team: i32) -> &[u32] {
        self.teams.members(type_byte, team)
    }

    /// An id the load gave another: each list's entry follows.
    fn rekey(&mut self, old: u32, new: u32) {
        for list in [&mut self.statics, &mut self.mobiles, &mut self.by_x] {
            for id in list.iter_mut().filter(|id| **id == old) {
                *id = new;
            }
        }
        self.teams.rekey(old, new);
    }
}

/// The x list carried to the objects' current places: each entry moved past every neighbour whose x is strictly beyond its
/// own, an equal x never passed (`ResortObjectByX` 0x0067F660, one object's move; a stable sort by x gives the same order
/// when one object moved). An id no object answers keeps its place.
fn carry_by_x(ids: &mut [u32], x_of: &dyn Fn(u32) -> Option<f32>) {
    ids.sort_by(|&a, &b| match (x_of(a), x_of(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => std::cmp::Ordering::Equal,
    });
}

impl World {
    /// What `area` keeps of its objects, none for an area nothing ever entered.
    pub fn area_lists(&self, area: u32) -> Option<&Area> {
        self.areas.get(&area)
    }

    /// What `area` keeps, made empty where nothing entered it yet.
    pub(crate) fn area_entry(&mut self, area: u32) -> &mut Area {
        self.areas.entry(area).or_default()
    }

    /// The area's objects in ascending x (+0x690), carried to where each stands now: the list the searches walk outward
    /// from a point (GetNearestObject, the objects in a shape), an area being made current, and the effects applied over an
    /// area. Of equal x, the one that entered later comes first; one moved onto another's x stays on the side it came from.
    pub fn objects_by_x(&self, area: u32) -> Vec<u32> {
        let Some(a) = self.areas.get(&area) else {
            return Vec::new();
        };
        let mut ids = a.by_x.clone();
        carry_by_x(&mut ids, &|id| self.get(id).map(|o| o.position.x));
        ids
    }

    /// The area's mobile objects in the order they entered (+0x680).
    pub fn mobile_objects(&self, area: u32) -> &[u32] {
        self.areas.get(&area).map_or(&[], Area::mobiles)
    }

    /// Each area's x list carried to its objects' places as they stand, once a frame (the exe carries one object at each
    /// of its moves), so that an object later moved onto another's x is compared from where it was here.
    pub fn carry_areas_by_x(&mut self) {
        let objects = &self.objects;
        for a in self.areas.values_mut() {
            carry_by_x(&mut a.by_x, &|id| objects.get(&id).map(|o| o.position.x));
        }
    }

    /// `object` taken out of the area it is in and put in `area`'s lists and team, with no event and no SPAWN: what the
    /// area's own load and the party's placement do (`CCArea::RemoveFromObjectLists` 0x0067FC10, `AddToObjectLists`
    /// 0x00682450, `AddObjectToTeam` 0x00687980). Into the area it is in, nothing changes; [`OBJECT_INVALID`] leaves it in
    /// none.
    pub fn put_in_area(&mut self, object: u32, area: u32) {
        let Some(from) = self.get(object).map(|o| o.area) else {
            return;
        };
        if from == area {
            return;
        }
        self.leave_lists(object, from);
        if let Some(o) = self.objects.get_mut(&object) {
            o.area = area;
        }
        self.join_lists(object, area);
        self.add_to_team(object);
    }

    /// `object`'s id put in `area`'s lists (`AddToObjectLists` 0x00682450); a projectile never is, and an object in no area
    /// is in no list.
    pub(crate) fn join_lists(&mut self, object: u32, area: u32) {
        let Some((kind, x)) = self.get(object).map(|o| (o.kind, o.position.x)) else {
            return;
        };
        if area == OBJECT_INVALID || kind == ObjectType::Projectile {
            return;
        }
        let objects = &self.objects;
        self.areas
            .entry(area)
            .or_default()
            .join(object, kind, x, &|id| objects.get(&id).map(|o| o.position.x));
    }

    /// `object` taken off `area`'s lists, its team and, a creature, the creature tree's leaf (`CCCreature::RemoveFromArea`
    /// 0x006B6E60's `KDCreatureTree::RemoveCreature`, `RemoveObjectFromTeam` 0x00687A50, `RemoveFromObjectLists`
    /// 0x0067FC10).
    fn leave_lists(&mut self, object: u32, area: u32) {
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Creature) {
            self.remove_from_creature_tree(object, area);
        }
        self.remove_from_team(object, area);
        if let Some(a) = self.areas.get_mut(&area) {
            a.leave(object);
        }
    }

    /// An object destroyed leaves its area's lists and team; an area destroyed takes what it kept with it.
    pub(crate) fn forget_in_area(&mut self, object: u32) {
        if let Some(area) = self.get(object).map(|o| o.area) {
            self.leave_lists(object, area);
        }
        self.areas.remove(&object);
    }

    /// An object given another id (a load's rekey): the lists that hold it, and the area's own where it is one, follow.
    pub(crate) fn rekey_in_area(&mut self, old: u32, new: u32) {
        for a in self.areas.values_mut() {
            a.rekey(old, new);
        }
        if let Some(a) = self.areas.remove(&old) {
            self.areas.insert(new, a);
        }
    }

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
        if let Some(o) = self.objects.get_mut(&object) {
            o.area = area;
        }
        self.join_lists(object, area);
        // `CCPlaceable::SetLocation` (0x00750B10) after `CCObject::SetLocation`: an active placeable stamps its patch.
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.placeable_entered(object);
        }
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
        // `CCPlaceable::RemoveFromArea` (0x00750A60), the class's slot 0xFC before `CCObject::RemoveFromArea`: its patch
        // lifted from the grid of the area it leaves (0x00750AB9).
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.apply_current_walk_patch(object, crate::world::objects::walk_patch::PatchWrite::Lift);
        }
        self.leave_lists(object, area);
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
        self.put_in_area(aoe, OBJECT_INVALID);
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

    /// An object's team (+0x3C4), [`NO_TEAM`] for one never given one.
    pub fn team_of(&self, object: u32) -> i32 {
        self.get(object)
            .and_then(|o| o.state.get(TEAM).copied())
            .unwrap_or(NO_TEAM)
    }

    /// `CCArea::AddObjectToTeam` (0x00687980, called from `CCObject::SetLocation` at 0x0069703B whether or not the object
    /// moved, and by SetTeamId and a pooled creature's reset): an object of a team other than [`NO_TEAM`] goes to the back
    /// of its team's list in its area (`push_back` at 0x00687A2A, with no test for the id already there), so GetTeam lists
    /// it after those that joined before, and twice where it joined twice.
    pub fn add_to_team(&mut self, object: u32) {
        let team = self.team_of(object);
        let Some((kind, area)) = self.get(object).map(|o| (o.kind, o.area)) else {
            return;
        };
        if area != OBJECT_INVALID {
            self.area_entry(area).teams.add(kind.type_byte(), team, object);
        }
    }

    /// `CCArea::RemoveObjectFromTeam` (0x00687A50): every entry of `object` in its team's list in `area` goes, the team
    /// dropped once empty.
    pub(crate) fn remove_from_team(&mut self, object: u32, area: u32) {
        let team = self.team_of(object);
        let Some(kind) = self.get(object).map(|o| o.kind) else {
            return;
        };
        if let Some(a) = self.areas.get_mut(&area) {
            a.teams.remove(kind.type_byte(), team, object);
        }
    }

    /// An object's team changed (SetTeamId 0x0065BC30, a pooled creature's reset 0x006AB900): out of its old team's list in
    /// its area, the team written, at the back of the new one's.
    pub(crate) fn change_team(&mut self, object: u32, team: i32) {
        let Some(area) = self.get(object).map(|o| o.area) else {
            return;
        };
        self.remove_from_team(object, area);
        if let Some(o) = self.get_mut(object) {
            o.state.insert(TEAM, team);
        }
        self.add_to_team(object);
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
        if first && !o.disabled_events.contains(&crate::scripting::events::SPAWN) {
            let mut spawn = EventData::new(crate::scripting::events::SPAWN);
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

    /// An object an area's read makes that enters the area later, with the rest of its list (`CCArea::ReadPlaceableList`
    /// 0x00683380 and `ReadCreatureList` 0x00683820 put each one they make on the area's waiting lists, +0x244 and +0x254):
    /// its id taken (the one `wanted` where free, [`World::add_as`]) and registered under its tag, its area named, and in
    /// none of the area's lists, no team and no SPAWN until [`World::enter_waiting_objects`]. A placeable or a creature.
    pub fn add_waiting(
        &mut self,
        wanted: Option<u32>,
        kind: ObjectType,
        tag: &str,
        resref: &str,
        area: u32,
        position: crate::math::Vec3,
    ) -> u32 {
        let id = self.add_as(wanted, kind, tag, resref, OBJECT_INVALID, position);
        if let Some(o) = self.objects.get_mut(&id) {
            o.area = area;
        }
        let waiting = self.area_entry(area);
        if kind == ObjectType::Creature {
            waiting.waiting_creatures.push(id);
        } else {
            waiting.waiting_placeables.push(id);
        }
        id
    }

    /// The waiting objects of `areas` entered, each area in the order given (the list's: `IsAnyObjectLoading` 0x006C6EE0
    /// calls `CCArea::AddWaitingObjects` 0x0067F420 for each area of the list): in each, its placeables in the order read,
    /// then its creatures, each by its class's add-to-area (slot +0xF8): its SPAWN where it is new ([`World::add_to_area`];
    /// none for one restored, already marked), then its `SetLocation`'s entry into the area's lists and team (0x00696F90),
    /// a creature into the area's scene with its AI level reconsidered. One destroyed meanwhile is passed over. A
    /// placeable's `SetLocation` (`CCPlaceable::SetLocation` 0x00750B10) registers it as a door between its two rooms where
    /// its state table makes it one ([`World::register_placeable_door`], which `data` answers).
    pub fn enter_waiting_objects(&mut self, areas: &[u32], data: Option<&dyn crate::world::game::Data>) {
        for &area in areas {
            let Some(a) = self.areas.get_mut(&area) else {
                continue;
            };
            let placeables = std::mem::take(&mut a.waiting_placeables);
            let creatures = std::mem::take(&mut a.waiting_creatures);
            for object in placeables.into_iter().chain(creatures) {
                let Some(kind) = self.get(object).map(|o| o.kind) else {
                    continue;
                };
                self.add_to_area(object);
                if kind == ObjectType::Placeable {
                    self.register_placeable_door(area, object, data);
                }
                self.join_lists(object, area);
                self.add_to_team(object);
                if kind == ObjectType::Creature {
                    self.scene_creatures.join(area, object);
                    crate::ai::ai_level::update_ai_level(self, object);
                }
            }
        }
    }

    /// An object restored from save data: its first-entry flag set (vtable +0x88 sets it to 1), so being added to its
    /// area sends no SPAWN (DAOLib dev/LOAD_EVENTS.md "Never resent").
    pub fn mark_spawned(&mut self, object: u32) {
        if let Some(o) = self.objects.get_mut(&object) {
            o.state.insert(SPAWNED, 1);
        }
    }

    /// An object the area's load made, its fields and any save's over them read, entering its area as the load's
    /// `SetLocation` does: its SPAWN where it is new ([`World::add_to_area`]) or none where a save restored it
    /// ([`World::mark_spawned`]), then its team joined (`AddObjectToTeam` 0x00687980 at 0x0069703B).
    pub fn enter_loaded(&mut self, object: u32, restored: bool) {
        if restored {
            self.mark_spawned(object);
        } else {
            self.add_to_area(object);
        }
        self.add_to_team(object);
        // `CCPlaceable::SetLocation` (0x00750B10): an active placeable stamps its patch where the area's grid is read.
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.placeable_entered(object);
        }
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
        w.put_in_area(id, area);
        id
    }

    /// The area's x-sorted list (+0x690) of the ids given, in its order.
    fn by_x(w: &World, area: u32, ids: &[u32]) -> Vec<u32> {
        w.objects_by_x(area).into_iter().filter(|id| ids.contains(id)).collect()
    }

    /// FindObjectIndexByX (0x0067CD00) and InsertAt at 0x006824C4: an object added goes in before the first one whose x is
    /// not below its own.
    #[test]
    fn an_object_entering_goes_before_the_first_whose_x_is_not_below_its_own() {
        let (mut w, area) = crate::test_support::world();
        let a = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let c = joined(&mut w, ObjectType::Placeable, 3.0, area);
        let b = joined(&mut w, ObjectType::Placeable, 2.0, area);
        assert_eq!(w.get(b).unwrap().area, area);
        assert_eq!(by_x(&w, area, &[a, b, c]), [a, b, c]);
    }

    /// The lower bound of 0x0067CD00: of equal x, the one added last comes first.
    #[test]
    fn of_equal_x_the_latest_to_enter_comes_first() {
        let (mut w, area) = crate::test_support::world();
        let first = joined(&mut w, ObjectType::Placeable, 2.0, area);
        let second = joined(&mut w, ObjectType::Creature, 2.0, area);
        let third = joined(&mut w, ObjectType::Placeable, 2.0, area);
        assert_eq!(by_x(&w, area, &[first, second, third]), [third, second, first]);
    }

    /// FindObjectIndexByX answering none, push_back at 0x006824DB: an x above every listed one goes at the end.
    #[test]
    fn an_x_above_every_other_goes_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let a = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let b = joined(&mut w, ObjectType::Placeable, 5.0, area);
        let far = joined(&mut w, ObjectType::Placeable, 50.0, area);
        assert_eq!(by_x(&w, area, &[a, b, far]), [a, b, far]);
    }

    /// AddToMobileObjectList (0x00682420, at 0x00682483): a creature goes at the end of the area's creature list, which
    /// GetCreaturesInAOE walks, whatever its x.
    #[test]
    fn a_creature_entering_goes_at_the_end_of_the_areas_creatures_whatever_its_x() {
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
    fn a_creature_put_again_in_its_own_area_keeps_its_place() {
        let (mut w, area) = crate::test_support::world();
        let early = joined(&mut w, ObjectType::Creature, 0.0, area);
        let late = joined(&mut w, ObjectType::Creature, 0.0, area);
        w.put_in_area(early, area);
        let aoe = aoe_over(&mut w, area, &[early, late]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [early, late]);
    }

    /// A creature taken off the area's lists as it leaves (`CCObject::RemoveFromArea` 0x00697060: its area -1 at 0x00697079,
    /// `RemoveFromObjectLists` at 0x0068B07B) is absent again: put back, it is pushed at the end (0x0068243F), behind those
    /// that stayed.
    #[test]
    fn a_creature_that_left_and_came_back_is_behind_those_that_stayed() {
        let (mut w, area) = crate::test_support::world();
        let first = joined(&mut w, ObjectType::Creature, 0.0, area);
        let second = joined(&mut w, ObjectType::Creature, 0.0, area);
        w.put_in_area(first, OBJECT_INVALID);
        w.put_in_area(first, area);
        let aoe = aoe_over(&mut w, area, &[first, second]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [second, first]);
    }

    /// A creature coming from another area is absent from this one's list (the other area's `RemoveFromObjectLists`
    /// leaves it in none here): it joins at the end, though its id is older.
    #[test]
    fn a_creature_from_another_area_joins_at_the_end_though_its_id_is_older() {
        let (mut w, area) = crate::test_support::world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", OBJECT_INVALID, Vec3::ZERO);
        let mover = joined(&mut w, ObjectType::Creature, 0.0, elsewhere);
        let here = joined(&mut w, ObjectType::Creature, 0.0, area);
        w.put_in_area(mover, area);
        let aoe = aoe_over(&mut w, area, &[mover, here]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [here, mover]);
    }

    /// The switch at 0x00682470 falls through to 0x00682492 for every type: a placeable, a waypoint and a creature all join
    /// the x-sorted list.
    #[test]
    fn every_kind_that_enters_is_in_the_x_list() {
        let (mut w, area) = crate::test_support::world();
        let wp = joined(&mut w, ObjectType::Waypoint, 3.0, area);
        let p = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let c = joined(&mut w, ObjectType::Creature, 2.0, area);
        assert_eq!(by_x(&w, area, &[wp, p, c]), [p, c, wp]);
    }

    /// `CCArea::ResortObjectByX` (0x0067F660) carries a moved object past neighbours whose x is strictly beyond its own
    /// and never past an equal one: moved onto another's x, it stays on the side it came from, even after a frame keeps the
    /// list so and it moves away and back.
    #[test]
    fn an_object_moved_onto_anothers_x_stays_on_the_side_it_came_from() {
        let (mut w, area) = crate::test_support::world();
        let left = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let right = joined(&mut w, ObjectType::Placeable, 2.0, area);
        w.get_mut(left).unwrap().position.x = 2.0;
        assert_eq!(
            by_x(&w, area, &[left, right]),
            [left, right],
            "from the left, it stays left"
        );
        w.get_mut(left).unwrap().position.x = 3.0;
        w.carry_areas_by_x();
        assert_eq!(by_x(&w, area, &[left, right]), [right, left]);
        w.get_mut(left).unwrap().position.x = 2.0;
        assert_eq!(
            by_x(&w, area, &[left, right]),
            [right, left],
            "from the right, it stays right"
        );
    }

    /// `CCArea::RemoveFromObjectLists` (0x0067FC10) as an object leaves (`CCObject::RemoveFromArea` 0x00697060): it is in
    /// none of the area's lists after, and its team (`RemoveObjectFromTeam` 0x00687A50) no longer holds it.
    #[test]
    fn an_object_that_leaves_is_in_none_of_the_areas_lists_nor_its_team() {
        let (mut w, area) = crate::test_support::world();
        let c = joined(&mut w, ObjectType::Creature, 1.0, area);
        w.change_team(c, 4);
        assert_eq!(
            w.area_lists(area).unwrap().team(ObjectType::Creature.type_byte(), 4),
            [c]
        );
        w.remove_object(c);
        assert!(!w.objects_by_x(area).contains(&c));
        assert!(!w.mobile_objects(area).contains(&c));
        assert!(
            w.area_lists(area)
                .unwrap()
                .team(ObjectType::Creature.type_byte(), 4)
                .is_empty()
        );
    }
}
