//! The objects in an area: what an area keeps of them, and the one place where an object enters an area, leaves it, and
//! joins its area's team, so that the area's lists follow every change of
//! [`Place::area`](crate::world::state::object::place::Place::area).
//!
//! What an area keeps ([`Area`], `CCArea`'s): its static objects (stores, triggers, placeables, areas of effect,
//! waypoints, sounds) and its mobile ones (creatures and items) each in the order they entered, every one of them in
//! ascending x (the list the searches walk outward from a point), its teams by object type in the order their members
//! joined, and its creature tree ([`crate::world::area::creature_tree`]). The ids only: an object's place, team and
//! area are its own.
//!
//! What happens, in order:
//! - **Enters** ([`World::add_object`], `CCArea::AddObject` 0x0068BF90, reached from `CCObject::SetLocation` 0x00696F90
//!   once the object has left where it was): it joins the area's lists (`AddToObjectLists` 0x00682450: the x list
//!   before the first object whose x is not below its own); if it is the controlled creature, the area hears ENTER (8)
//!   from it, queued with no delay, unless the entry is a re-add or the area has ENTER switched off, and the area
//!   becomes the current one.
//! - **Joins its team** ([`World::add_to_team`], `CCArea::AddObjectToTeam` 0x00687980): at every SetLocation into an
//!   area, moved or not, the object goes to the back of its team's list, so one placed again in the area it is in is
//!   listed twice; GetTeam answers the list in that order.
//! - **Moves** within its area: its x entry is carried past each neighbour whose x is strictly beyond its own
//!   (`CCObject::OnPositionChanged` 0x00697AE0 -> `CCArea::ResortObjectByX` 0x0067F660), so an object landing on
//!   another's x stays on the side it came from. Positions are written in many places here, so the list is carried to
//!   the current positions where it is read ([`World::objects_by_x`]) and kept so once a frame
//!   ([`World::carry_areas_by_x`]).
//! - **Leaves** ([`World::remove_object`], `CCObject::RemoveFromArea` 0x00697060 -> `CCArea::RemoveObject` 0x0068B050):
//!   a creature first leaves the creature tree's leaf (0x006B6E60); it is in no area after, out of its team (every
//!   entry, `RemoveObjectFromTeam` 0x00687A50) and the area's lists; if it is the controlled creature and alive, the
//!   area hears EXIT (9) from it unless switched off, and stops being the current one.
//! - **Is spawned** ([`World::add_to_area`]): a creature's, placeable's or trigger's first entry into any area queues
//!   SPAWN (3) to itself, once in its life; one restored from a save is marked spawned ([`World::mark_spawned`]) and
//!   gets none.
//! - **Waits** ([`World::add_waiting`], [`World::enter_waiting_objects`]): an area's read makes its placeables and
//!   creatures and keeps them waiting; once every area of the list has been read, each area in the list's order enters
//!   its waiting placeables, then its waiting creatures, each with its SPAWN and its team (`CCArea::AddWaitingObjects`
//!   0x0067F420 from `GameModeLoading::IsAnyObjectLoading` 0x006C6EE0). The area's waypoints, triggers, sounds, stores
//!   and areas of effect enter as they are read.
//!
//! The area's own load and the party's placement put objects in an area's lists with no event ([`World::put_in_area`]).
//! A projectile carries an area's id and is in none of its lists: `CProjectile::Start` (0x007E8700) writes its +0x254
//! and puts its model in the area's scene, and never calls `CCArea::AddObject`.

use crate::ai::ai_level;
use crate::game::party::selection;
use crate::scripting::events;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::area::creature_tree::CreatureTree;
use crate::world::area_index::{TeamMaps, find_index_by_x};
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_ENTER`: the type `CCArea::AddObject` writes at +0x20 of its event (0x0068C0A4).
pub const ENTER: i32 = 8;
/// script.ldf's `EVENT_TYPE_EXIT`: the type `CCArea::RemoveObject` writes at +0x20 of its event (0x0068B14C).
pub const EXIT: i32 = 9;

/// The team id that is no team: `CCArea::AddObjectToTeam` (0x00687980) returns at once for it (0x006879AE), so team -1
/// has no members. It is the team every object is made with: `CCObject::CCObject` (0x00699670) copies the -1 at
/// 0x00B0D948 into +0x3C4 (0x00699B45) and +0x3C8 (0x00699B53).
pub const NO_TEAM: i32 = -1;

/// Whether an object's entry into an area tells the area's script: `CCArea::AddObject`'s flag (0x0068C061), which
/// `CCObject::SetLocation` passes as `mode != 1` (the script's command and the LOCATION event pass mode 0, 0x0065B446
/// and 0x006A26AF; mode 1 takes the object out and puts it back in the same area).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// An arrival: the controlled creature's ENTER is queued to the area.
    Arrival,
    /// The object put back into the area it was taken out of: no ENTER, the area still made current.
    ReAdd,
}

/// Which of an area's two lists an object of a kind is kept in (`CCArea::AddToObjectLists` 0x00682450's switch on the
/// type byte: 5, 8, 10, 12, 13 and 15 static, 6, 7 and 9 mobile); every kind that enters is in the x list too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Static,
    Mobile,
}

impl Kept {
    fn of(kind: ObjectType) -> Option<Self> {
        match kind {
            ObjectType::Store
            | ObjectType::Trigger
            | ObjectType::Placeable
            | ObjectType::AreaOfEffect
            | ObjectType::Waypoint
            | ObjectType::Sound => Some(Self::Static),
            ObjectType::Creature | ObjectType::Item | ObjectType::Projectile => Some(Self::Mobile),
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
    /// Its creature filter (+0x23C, [`crate::world::area_index::CreatureFilter`]).
    pub(crate) creature_filter: crate::world::area_index::CreatureFilter,
}

impl Area {
    /// `object` of `kind` at `x` put in: at the back of its own list where it is not there (0x00682420 tests for it),
    /// and before the first x-list entry whose x is not below its own (`FindObjectIndexByX` 0x0067CD00), at the back
    /// for none. The x list is carried to the current places first.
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

/// The x list carried to the objects' current places: each entry moved past every neighbour whose x is strictly beyond
/// its own, an equal x never passed (`ResortObjectByX` 0x0067F660, one object's move; a stable sort by x gives the same
/// order when one object moved). An id no object answers keeps its place.
fn carry_by_x(ids: &mut [u32], x_of: &dyn Fn(u32) -> Option<f32>) {
    // The owned read usually follows the frame's carry. Skip the sort if the positions still agree with it.
    if ids.iter().copied().map(x_of).is_sorted_by(|a, b| match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(b).is_le(),
        _ => false,
    }) {
        return;
    }
    ids.sort_by(|&a, &b| match (x_of(a), x_of(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => std::cmp::Ordering::Equal,
    });
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct XOrderScratch(Vec<XOrderEntry>);

struct XOrderEntry {
    id: u32,
    x: f32,
    original_index: usize,
}

impl XOrderScratch {
    fn carry(&mut self, ids: &mut [u32], x_of: impl Fn(u32) -> Option<f32>) {
        self.0.clear();
        for (original_index, &id) in ids.iter().enumerate() {
            let Some(x) = x_of(id) else {
                // Keep the existing comparator's behavior when an id has no position.
                carry_by_x(ids, &x_of);
                return;
            };
            self.0.push(XOrderEntry { id, x, original_index });
        }
        if self.0.is_sorted_by(|a, b| a.x.total_cmp(&b.x).is_le()) {
            return;
        }
        // The old index breaks ties exactly as a stable sort would.
        self.0.sort_unstable_by(|a, b| {
            a.x.total_cmp(&b.x)
                .then_with(|| a.original_index.cmp(&b.original_index))
        });
        for (id, entry) in ids.iter_mut().zip(&self.0) {
            *id = entry.id;
        }
    }
}

impl World {
    /// What `area` keeps of its objects, none for an area nothing ever entered.
    pub fn area_lists(&self, area: u32) -> Option<&Area> {
        self.area_objects().0.get(&area)
    }

    /// Whether `object` is on its area's waiting lists ([`World::add_waiting`]), made by the area's read and not yet
    /// entered. The exe's such object has no area yet: its area id is the constructor's (`CCObject::CCObject`
    /// 0x00699670, stored at 0x006998D6) until `CCObject::SetLocation` (0x00696F90) gives it the area's.
    pub(crate) fn is_waiting(&self, object: u32) -> bool {
        self.place(object)
            .and_then(|o| self.area_objects().0.get(&o.area))
            .is_some_and(|a| a.waiting_placeables.contains(&object) || a.waiting_creatures.contains(&object))
    }

    /// What `area` keeps, made empty where nothing entered it yet.
    pub(crate) fn area_entry(&mut self, area: u32) -> &mut Area {
        self.area_objects_mut().0.entry(area).or_default()
    }

    /// The area's objects in ascending x (+0x690), carried to where each stands now: the list the searches walk outward
    /// from a point (GetNearestObject, the objects in a shape), an area being made current, and the effects applied
    /// over an area. Of equal x, the one that entered later comes first; one moved onto another's x stays on the side
    /// it came from.
    pub fn objects_by_x(&self, area: u32) -> Vec<u32> {
        let Some(a) = self.area_objects().0.get(&area) else {
            return Vec::new();
        };
        let mut ids = a.by_x.clone();
        carry_by_x(&mut ids, &|id| self.place(id).map(|o| o.position.x));
        ids
    }

    /// The area's mobile objects in the order they entered (+0x680).
    pub fn mobile_objects(&self, area: u32) -> &[u32] {
        self.area_objects().0.get(&area).map_or(&[], Area::mobiles)
    }

    /// Each area's x list carried to its objects' places as they stand, once a frame (the exe carries one object at
    /// each of its moves), so that an object later moved onto another's x is compared from where it was here.
    pub fn carry_areas_by_x(&mut self) {
        let mut scratch = std::mem::take(self.ecs_mut().get_resource_or_init::<XOrderScratch>().into_inner());
        // The lists are taken out for the pass, so the objects' places are read where they stand.
        let mut areas = std::mem::take(&mut self.area_objects_mut().0);
        for a in areas.values_mut() {
            scratch.carry(&mut a.by_x, |id| self.place(id).map(|o| o.position.x));
        }
        self.area_objects_mut().0 = areas;
        *self.ecs_mut().resource_mut::<XOrderScratch>() = scratch;
    }

    /// `object` taken out of the area it is in and put in `area`'s lists and team, with no event and no SPAWN: what the
    /// area's own load and the party's placement do (`CCArea::RemoveFromObjectLists` 0x0067FC10, `AddToObjectLists`
    /// 0x00682450, `AddObjectToTeam` 0x00687980). Into the area it is in, nothing changes; [`OBJECT_INVALID`] leaves it
    /// in none.
    pub fn put_in_area(&mut self, object: u32, area: u32) {
        let Some(from) = self.place(object).map(|o| o.area) else {
            return;
        };
        if from == area {
            return;
        }
        self.leave_lists(object, from);
        if let Some(o) = self.place_mut(object) {
            o.area = area;
        }
        self.join_lists(object, area);
        self.add_to_team(object);
    }

    /// `object`'s id put in `area`'s lists (`AddToObjectLists` 0x00682450); a projectile never is, and an object in no
    /// area is in no list.
    pub(crate) fn join_lists(&mut self, object: u32, area: u32) {
        let Some((kind, x)) = self
            .get(object)
            .zip(self.place(object))
            .map(|(o, place)| (o.kind, place.position.x))
        else {
            return;
        };
        if area == OBJECT_INVALID || kind == ObjectType::Projectile {
            return;
        }
        // The area's lists are taken out for the join, so the objects' places are read where they stand.
        let mut lists = self.area_objects_mut().0.remove(&area).unwrap_or_default();
        lists.join(object, kind, x, &|id| self.place(id).map(|o| o.position.x));
        self.area_objects_mut().0.insert(area, lists);
    }

    /// `object` taken off `area`'s lists, its team and, a creature, the creature tree's leaf
    /// (`CCCreature::RemoveFromArea` 0x006B6E60's `KDCreatureTree::RemoveCreature`, `RemoveObjectFromTeam` 0x00687A50,
    /// `RemoveFromObjectLists` 0x0067FC10).
    fn leave_lists(&mut self, object: u32, area: u32) {
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Creature) {
            self.remove_from_creature_tree(object, area);
        }
        self.remove_from_team(object, area);
        if let Some(a) = self.area_objects_mut().0.get_mut(&area) {
            a.leave(object);
        }
    }

    /// An object destroyed leaves its area's lists and team; an area destroyed takes what it kept with it.
    pub(crate) fn forget_in_area(&mut self, object: u32) {
        if let Some(area) = self.place(object).map(|o| o.area) {
            self.leave_lists(object, area);
        }
        self.area_objects_mut().0.remove(&object);
    }

    /// An object given another id (a load's rekey): the lists that hold it, and the area's own where it is one, follow.
    pub(crate) fn rekey_in_area(&mut self, old: u32, new: u32) {
        for a in self.area_objects_mut().0.values_mut() {
            a.rekey(old, new);
        }
        if let Some(a) = self.area_objects_mut().0.remove(&old) {
            self.area_objects_mut().0.insert(new, a);
        }
    }

    /// `CCArea::AddObject` (0x0068BF90): `object` joins `area`'s lists, and where it is the controlled creature (its id
    /// against `GetControlledCreature`'s, 0x0068C05A) the area hears ENTER from it, due now
    /// (`AIMaster::AddEventDeltaTime(0, 0, ..)`, 0x0068C0C5), for an [`Entry::Arrival`] into an area with ENTER on
    /// (`IsEventTypeEnabled` 0x006800F0 at 0x0068C067), and the area is made current either way
    /// (`CCArea::SetCurrent(true)` 0x006880E0 at 0x0068C0CE: its objects asked their AI level). Any other object tells
    /// the area's script nothing. Whether ENTER was queued.
    ///
    /// The exe takes an object it finds already in the area's id list out first (0x0068BFD8); the one caller that adds
    /// an object again, `CCObject::SetLocation`, has always taken it out by then, so no such case reaches here. The
    /// room the object is given at its place (`RoomAt` and `CCObject::SetRoom`, 0x0068C0E0) is the host's, which finds
    /// each object's room from its position.
    pub fn add_object(&mut self, object: u32, area: u32, entry: Entry) -> bool {
        if !self.get(area).is_some_and(|a| a.kind == ObjectType::Area) {
            return false;
        }
        if let Some(o) = self.place_mut(object) {
            o.area = area;
        }
        self.join_lists(object, area);
        // `CCPlaceable::SetLocation` (0x00750B10) after `CCObject::SetLocation`: an active placeable stamps its patch.
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.placeable_entered(object);
        }
        let controlled = selection::controlled(self.party_state());
        if object != controlled || !self.get(object).is_some_and(|o| o.kind == ObjectType::Creature) {
            return false;
        }
        let queued = entry == Entry::Arrival && !events::gated(self, area, ENTER);
        if queued {
            self.queue_area_event(area, ENTER, object);
        }
        ai_level::set_current(self, area);
        queued
    }

    /// `CCObject::RemoveFromArea` (0x00697060): an object in an area is in none after (its area id -1 at 0x00697079),
    /// out of its team and the area's lists (`RemoveObjectFromTeam`, `CCArea::RemoveObject` 0x0068B050:
    /// [`Self::area_hears_exit`]), and its AI level asked again (slot 0x154, 0x006970B0). An object in no area is left
    /// as it is. Whether EXIT was queued.
    pub fn remove_object(&mut self, object: u32) -> bool {
        let Some(area) = self.area(object) else {
            return false;
        };
        // `CCPlaceable::RemoveFromArea` (0x00750A60), the class's slot 0xFC before `CCObject::RemoveFromArea`: its
        // patch lifted from the grid of the area it leaves (0x00750AB9).
        if self.get(object).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.apply_current_walk_patch(object, crate::world::objects::walk_patch::PatchWrite::Lift);
        }
        self.leave_lists(object, area);
        if let Some(o) = self.place_mut(object) {
            o.area = OBJECT_INVALID;
        }
        let queued = self.area_hears_exit(object, area);
        ai_level::request_ai_level_update(self, object);
        queued
    }

    /// An area of effect's leaving (`CCAreaOfEffectObject::RemoveFromArea` 0x007E5670): [`Self::remove_object`] where
    /// its area is one (0x0068B050 at 0x007E569B), and its area id -1 either way (0x007E5742, 0x007E5751, 0x007E575F),
    /// unlike `CCObject::RemoveFromArea`, which leaves an id naming no area as it is.
    pub(crate) fn remove_area_of_effect_object(&mut self, aoe: u32) {
        self.remove_object(aoe);
        self.put_in_area(aoe, OBJECT_INVALID);
    }

    /// The script's part of `CCArea::RemoveObject` (0x0068B050) as `object` leaves `area`: the controlled creature (its
    /// id against `GetControlledCreature`'s, 0x0068B115), alive (a creature that `IsDead`, slot 0x1D0 at 0x0068B0DC,
    /// sends none), makes the area hear EXIT from it, due now (0x0068B187), unless the area has EXIT switched off
    /// (`IsEventTypeEnabled(9)` at 0x0068B11B), and the area stops being current either way (`SetCurrent(false)`
    /// 0x006880E0 at 0x0068B190). Any other object tells the area nothing, and an id the object array no longer answers
    /// for returns before any of it (the first test, `GetGameObject` at the function's head). Whether EXIT was queued.
    pub(crate) fn area_hears_exit(&mut self, object: u32, area: u32) -> bool {
        if self.get(object).is_none()
            || object != selection::controlled(self.party_state())
            || self.creature_dead(object)
            || !self.get(area).is_some_and(|a| a.kind == ObjectType::Area)
        {
            return false;
        }
        let queued = !events::gated(self, area, EXIT);
        if queued {
            self.queue_area_event(area, EXIT, object);
        }
        ai_level::set_current(self, area);
        queued
    }

    /// ENTER or EXIT queued to `area` from `creature`, due now, as `CCArea::AddObject` (0x0068BF90) and `RemoveObject`
    /// (0x0068B050) make them: the type and the creator written and nothing else, the event queued with no delay
    /// (`AIMaster::AddEventDeltaTime(0, 0, creature, area, 10, event)`), so the area's script hears it at the next
    /// drain, never inside the call that moved the creature.
    ///
    /// The area is the queue entry's target, not the event's: the event's own target is left as its constructor made it
    /// (`CScriptEvent::CScriptEvent` sets creator and target to -1), `AddEventDeltaTime` (0x0064ACE0) writes neither
    /// field, and an area's handler runs its script with the event as it came (`CCArea::EventHandler` 0x0067F180; only
    /// `CCObject::DeliverEventScript` 0x006985F0 gives an untargeted event its object). So GetEventTarget answers
    /// OBJECT_INVALID in an area's ENTER and EXIT.
    fn queue_area_event(&mut self, area: u32, kind: i32, creature: u32) {
        let mut event = EventData::new(kind);
        event.creator = creature;
        self.add_event_now_by(creature, area, event);
    }

    /// An object's team (+0x3C4): what SetTeamId or its template stored, else the constructor's [`NO_TEAM`];
    /// [`NO_TEAM`] for no object.
    pub fn team_of(&self, object: u32) -> i32 {
        self.standing(object).map_or(NO_TEAM, |s| s.allegiance.team)
    }

    /// `CCArea::AddObjectToTeam` (0x00687980, called from `CCObject::SetLocation` at 0x0069703B whether or not the
    /// object moved, and by SetTeamId and a pooled creature's reset): an object of a team other than [`NO_TEAM`] goes
    /// to the back of its team's list in its area (`push_back` at 0x00687A2A, with no test for the id already there),
    /// so GetTeam lists it after those that joined before, and twice where it joined twice.
    pub fn add_to_team(&mut self, object: u32) {
        let team = self.team_of(object);
        let Some((kind, area)) = self
            .get(object)
            .zip(self.place(object))
            .map(|(o, place)| (o.kind, place.area))
        else {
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
        if let Some(a) = self.area_objects_mut().0.get_mut(&area) {
            a.teams.remove(kind.type_byte(), team, object);
        }
    }

    /// An object's team changed (SetTeamId 0x0065BC30, a pooled creature's reset 0x006AB900): out of its old team's
    /// list in its area, the team written, at the back of the new one's.
    pub(crate) fn change_team(&mut self, object: u32, team: i32) {
        let Some(area) = self.place(object).map(|o| o.area) else {
            return;
        };
        self.remove_from_team(object, area);
        if let Some(o) = self.standing_mut(object) {
            o.allegiance.team = team;
        }
        self.add_to_team(object);
    }

    /// An object added to its area (the class's add-to-area, vtable +0xF8: a creature's 0x006B6BC0, a placeable's
    /// 0x00750B10, a trigger's 0x0079B6B0; DAOLib dev/LOAD_EVENTS.md "SPAWN at the first entry"): EVENT_TYPE_SPAWN (3)
    /// queued to the object by the object (the queue entry's two ids), the event itself with its type alone, when its
    /// first-entry flag ([`Lifecycle::spawned`](crate::world::state::object::Lifecycle::spawned): +0xC54, +0x6D0,
    /// +0x500) is 0 and the event is not in its disabled set (0x00698490(3), +0x28C); the flag then set to 1 either way
    /// (0x006B6C87), before the object's SetLocation. Any other kind has no such flag and gets none
    /// ([`World::lifecycle`]).
    ///
    /// The event's creator and target are not written (the three senders set `type` only; `CScriptEvent`'s constructor
    /// leaves both -1, and `AddEventDeltaTime` 0x0064ACE0 keeps its caller and target in the queue's entry): the script
    /// reads OBJECT_INVALID from GetEventCreator, and from GetEventTarget the object, which the delivery gives an
    /// untargeted event (`CCObject::DeliverEventScript` 0x006985F0).
    pub fn add_to_area(&mut self, object: u32) {
        let Some(lifecycle) = self.lifecycle_mut(object) else {
            return;
        };
        let first = !std::mem::replace(&mut lifecycle.spawned, true);
        let off = |s: &crate::world::state::script_variables::ScriptState| {
            s.disabled_events.contains(&crate::scripting::events::SPAWN)
        };
        if first && !self.script_state(object).is_some_and(off) {
            let spawn = EventData::new(crate::scripting::events::SPAWN);
            // AIMaster::AddEventDeltaTime(0, 0, self, self, 10, event): CALL 0x006B6C7F, 0x00750BB1, 0x0079B78D.
            self.add_event_now_by(object, object, spawn);
        }
    }

    /// An object an area's read makes that enters the area later, with the rest of its list
    /// (`CCArea::ReadPlaceableList` 0x00683380 and `ReadCreatureList` 0x00683820 put each one they make on the area's
    /// waiting lists, +0x244 and +0x254): its id taken (the one `wanted` where free, [`World::add_as`]) and registered
    /// under its tag, its area named, and in none of the area's lists, no team and no SPAWN until
    /// [`World::enter_waiting_objects`]. A placeable or a creature.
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
        if let Some(o) = self.place_mut(id) {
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

    /// The waiting objects of `areas` entered, each area in the order given (the list's: `IsAnyObjectLoading`
    /// 0x006C6EE0 calls `CCArea::AddWaitingObjects` 0x0067F420 for each area of the list): in each, its placeables in
    /// the order read, then its creatures, each by its class's add-to-area (slot +0xF8): its SPAWN where it is new
    /// ([`World::add_to_area`]; none for one restored, already marked), then its `SetLocation`'s entry into the area's
    /// lists and team (0x00696F90), a creature into the area's scene with its AI level reconsidered. One destroyed
    /// meanwhile is passed over. A placeable's `SetLocation` (`CCPlaceable::SetLocation` 0x00750B10) registers it as a
    /// door between its two rooms where its state table makes it one ([`World::register_placeable_door`], which `data`
    /// answers).
    pub fn enter_waiting_objects(&mut self, areas: &[u32], data: &dyn Data) {
        for &area in areas {
            let Some(a) = self.area_objects_mut().0.get_mut(&area) else {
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
                    self.scene_creatures_mut().join(area, object);
                    ai_level::update_ai_level(self, object);
                }
            }
        }
    }

    /// An object restored from save data: its first-entry flag set (its class's `LoadFromStruct`, vtable +0x88, sets it
    /// to 1: `CCTrigger::LoadFromStruct` 0x0079A7E0 among them), so being added to its area sends no SPAWN (DAOLib
    /// dev/LOAD_EVENTS.md "Never resent"). An object of another class has no such flag.
    pub fn mark_spawned(&mut self, object: u32) {
        if let Some(lifecycle) = self.lifecycle_mut(object) {
            lifecycle.spawned = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::events::SPAWN;

    #[test]
    fn the_frame_carry_keeps_equal_x_entries_in_their_previous_order() {
        let positions = [f32::NAN, 1.0, 0.0, -0.0, 1.0, f32::NAN, -1.0];
        let mut ids = [0, 4, 2, 3, 1, 5, 6];
        let mut scratch = XOrderScratch::default();
        let x_of = |id| Some(positions[id as usize]);
        scratch.carry(&mut ids, x_of);
        assert_eq!(ids, [6, 3, 2, 4, 1, 0, 5]);
        scratch.carry(&mut ids, x_of);
        assert_eq!(ids, [6, 3, 2, 4, 1, 0, 5]);
    }

    /// The SPAWN events queued, each as (the object it is queued to, the event's creator, the event's target).
    fn spawns(w: &mut World) -> Vec<(u32, u32, u32)> {
        std::iter::from_fn(|| w.next_given_to())
            .filter(|(_, q)| q.event.kind == SPAWN)
            .map(|(to, q)| (to, q.event.creator, q.event.target))
            .collect()
    }

    /// When a creature, a placeable or a trigger is added to an area for the first time, it shall queue one SPAWN to
    /// itself, the event naming no creator and no target of its own, and mark its first entry; a later add, or one
    /// after a save's restore marked it, shall queue none; an object of any other class shall queue none and has no
    /// first-entry flag. [`CCCreature::SetLocation` 0x006B6BC0 (+0xC54 at 0x006B6C0D, set at 0x006B6C87; the event's
    /// type alone written before `AddEventDeltaTime(0, 0, self, self, 10, event)`), `CCPlaceable::SetLocation`
    /// 0x00750B10 (+0x6D0), `CCTrigger::SetLocation` 0x0079B6B0 (+0x500); `CCTrigger::LoadFromStruct` 0x0079A7E0 sets
    /// +0x500; `CScriptEvent::CScriptEvent` leaves creator and target -1]
    #[test]
    fn a_first_entry_spawns_once_for_the_three_classes_alone() {
        use ObjectType::*;
        // (kind, has the flag)
        let cases = [
            (Creature, true),
            (Placeable, true),
            (Trigger, true),
            (Waypoint, false),
            (Sound, false),
            (Store, false),
            (Item, false),
        ];
        for (kind, flagged) in cases {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            let restored = w.add(kind, "r", "r", area, Vec3::ZERO);
            while w.next_given().is_some() {}
            let flag = |w: &World, id: u32| {
                w.get(id).unwrap();
                w.lifecycle(id).map(|l| l.spawned)
            };
            assert_eq!(flag(&w, o), flagged.then_some(false), "{kind:?} as made");
            w.add_to_area(o);
            assert_eq!(
                spawns(&mut w),
                if flagged {
                    vec![(o, OBJECT_INVALID, OBJECT_INVALID)]
                } else {
                    vec![]
                },
                "{kind:?} first"
            );
            assert_eq!(flag(&w, o), flagged.then_some(true), "{kind:?} marked");
            w.add_to_area(o);
            assert_eq!(spawns(&mut w), vec![], "{kind:?} again");
            w.mark_spawned(restored);
            w.add_to_area(restored);
            assert_eq!(spawns(&mut w), vec![], "{kind:?} restored");
        }
    }
}
