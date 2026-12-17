use super::{Door, RoomVisibility, collect_doors, door_of, update_room_visibility};
use crate::world::World;
use crate::world::game::Data;

/// What an area keeps of its rooms (`CCArea`'s), for as long as the area is in memory, its layout loaded or not: the
/// rooms the party has ever seen in it (+0x460, which its save writes and its read from a save restores, field 0x3E92),
/// the rooms the party stood in at the last update (+0x60C), the byte that says the rooms must be worked out again
/// (+0x608), and its doors by the pair of rooms each stands between (`RegisterDoorBetweenRooms` 0x0068C190).
///
/// The byte is set where the exe sets it: by the area's making (`CCArea::CCArea` 0x00688CB0, at 0x0068934A), a door's
/// registration (0x0068C190), a state set on a placeable naming a room (`ForScript_SetPlaceableState` 0x0074F9D0, at
/// 0x0074FAF7), a cut's suspension (`SuspendForCutscene` 0x0067C980) and the update's own finding that the party's
/// rooms changed (0x0068AFB1); `RoomsSeen` clears it ([`RoomVisibility::rooms_seen`]).
#[derive(Clone, Debug)]
pub struct AreaRooms {
    pub(super) ever_seen: Vec<i32>,
    pub(super) party_rooms: Vec<i32>,
    pub(super) changed: bool,
    doors: std::collections::BTreeMap<(i32, i32), Vec<u32>>,
}

impl Default for AreaRooms {
    /// An area as it is made: nothing seen, the rooms to be worked out (0x0068934A).
    fn default() -> Self {
        Self {
            ever_seen: Vec::new(),
            party_rooms: Vec::new(),
            changed: true,
            doors: Default::default(),
        }
    }
}

impl AreaRooms {
    /// The rooms the party has ever seen in the area, in the order first seen (+0x460).
    pub fn ever_seen(&self) -> &[i32] {
        &self.ever_seen
    }

    /// `CCArea::RegisterDoorBetweenRooms` (0x0068C190): the door kept under its pair of rooms, the lower first, after
    /// any door the pair has; the rooms to be worked out again.
    fn register_door(&mut self, door: u32, a: i32, b: i32) {
        self.doors.entry((a.min(b), a.max(b))).or_default().push(door);
        self.changed = true;
    }

    /// Total number of registered door entries across all room pairs.
    pub(super) fn door_count(&self) -> usize {
        self.doors.values().map(Vec::len).sum()
    }

    /// The registered doors in pair order, with each pair's doors in registration order.
    pub fn registered_doors(&self) -> impl Iterator<Item = ((i32, i32), u32)> + '_ {
        self.doors
            .iter()
            .flat_map(|(&pair, ids)| ids.iter().map(move |&id| (pair, id)))
    }

    /// The registered ids for this pair, in registration order.
    pub fn doors_between(&self, a: i32, b: i32) -> &[u32] {
        self.doors.get(&(a.min(b), a.max(b))).map_or(&[], Vec::as_slice)
    }

    /// Whether `object` is registered as a door of the area (`CCPlaceable` +0x610 cleared by its registration,
    /// 0x00750C47).
    pub fn is_door(&self, object: u32) -> bool {
        self.doors.values().any(|ids| ids.contains(&object))
    }
}

impl crate::world::resources::AreaObjects {
    /// The rooms kept for this area.
    pub fn rooms(&self, area: u32) -> Option<&AreaRooms> {
        self.0.get(&area).map(|a| &a.rooms)
    }

    /// The rooms kept for a known area, initialized if its list has no entry yet.
    pub fn rooms_mut(&mut self, area: u32) -> &mut AreaRooms {
        &mut self.0.entry(area).or_default().rooms
    }
}

impl World {
    /// What `area` keeps of its rooms; none for an id that is no area in memory.
    pub fn area_rooms(&self, area: u32) -> Option<&AreaRooms> {
        self.area_objects().rooms(area)
    }

    /// The rooms the party has ever seen in `area` (+0x460), which its save writes (`CCArea::WriteToSave` 0x00683C80,
    /// field 0x3E92); none for an area not in memory.
    pub fn rooms_ever_seen(&self, area: u32) -> &[i32] {
        self.area_rooms(area).map_or(&[], AreaRooms::ever_seen)
    }

    /// The rooms ever seen read back with an area built from a save's struct (`CCArea::Load` 0x0068B1B0, field 0x3E92).
    pub fn restore_rooms_ever_seen(&mut self, area: u32, rooms: Vec<i32>) {
        self.area_entry(area).rooms.ever_seen = rooms;
    }

    /// The area's +0x608 set: its rooms are worked out again at its next update. The writes not made inside the area's
    /// own flows: a placeable's state set (0x0074FAF7), and the load steps' last step, which works the arrival's rooms
    /// out as its layout is shown (`RoomsSeen` at 0x006C947D).
    pub fn mark_rooms_changed(&mut self, area: u32) {
        if self
            .get(area)
            .is_some_and(|a| a.kind == crate::world::state::object::ObjectType::Area)
        {
            self.area_entry(area).rooms.changed = true;
        }
    }

    /// Part of `CCPlaceable::SetLocation` (0x00750B10), its registration: a placeable entering `area` whose state table has a
    /// state with BlockVis (the walk over the table's states, 0x00750BE5) and whose RoomIDs are not both -1 and not
    /// equal (0x00750C19) is registered as a door between them ([`door_of`] says which). `data` answers the state
    /// table.
    pub fn register_placeable_door(&mut self, area: u32, placeable: u32, data: &dyn Data) {
        let Some((a, b)) = self.get(placeable).and(self.model_state(placeable)).and_then(|model| {
            let count = data.placeable_state_count(model.appearance).unwrap_or(0);
            door_of(self.placeable(placeable), model, |appearance, state| {
                (state < count).then(|| {
                    data.placeable_state(appearance, state).is_some_and(|cells| {
                        crate::world::objects::placeable::StateRow::from_cells(cells).blocks_sight()
                    })
                })
            })
        }) else {
            return;
        };
        self.area_entry(area).rooms.register_door(placeable, a, b);
    }

    /// The doors registered in `area`, each with whether it blocks sight now (`CCPlaceable::DoorBlocks` 0x0074BCC0,
    /// asked live, [`crate::world::objects::door::door_blocks`]); an id that names no object now is left out, as
    /// `GetDoorsBetweenRooms` (0x00685100) leaves it.
    pub fn area_doors(&self, area: u32, data: &dyn Data) -> Vec<Door> {
        let mut doors = Vec::new();
        collect_doors(self.area_rooms(area), &mut doors, |id| {
            let entity = self.entity_of(id)?;
            let ecs = self.ecs();
            ecs.get::<crate::world::state::object::Object>(entity)?;
            Some(crate::world::objects::door::door_blocks_sight(
                ecs.get(entity),
                ecs.get(entity),
                ecs.get(entity),
                data,
            ))
        });
        doors
    }

    /// The rooms' part of the area's update (`CCArea::Update` 0x0068AF30) for the area shown, `vis` its layout's rooms:
    /// nothing while a cut has the area suspended (the suspension made once as the cut starts,
    /// [`RoomVisibility::suspended_for_cut`], the test of +0x3FC at 0x0068AF68); else `RoomsSeen` where the party's
    /// rooms (`party`, `CCParty::GatherMemberRooms` 0x00635FD0 at 0x0068AF97) changed or +0x608 is set, through the
    /// area's doors as they stand ([`RoomVisibility::rooms_seen`]). The rooms in view, where it ran.
    pub fn update_area_rooms(
        &mut self,
        area: u32,
        vis: &mut RoomVisibility,
        party: &[i32],
        cut: bool,
        data: &dyn Data,
    ) -> Option<Vec<i32>> {
        self.get(area)
            .filter(|a| a.kind == crate::world::state::object::ObjectType::Area)?;
        if cut {
            let rooms = self.area_objects_mut().rooms_mut(area);
            vis.suspended_for_cut(true, rooms);
            return None;
        }
        let needs_doors = !vis.sees.is_empty()
            && self
                .area_rooms(area)
                .is_some_and(|r| !r.doors.is_empty() && (r.changed || r.party_rooms != party));
        let doors = if needs_doors {
            self.area_doors(area, data)
        } else {
            Vec::new()
        };
        let loading = self.game_mode_controller().mode() == crate::gui::GameMode::Loading;
        let rooms = self.area_objects_mut().rooms_mut(area);
        update_room_visibility(rooms, vis, party, &doors, false, loading)
    }
}

/// `CCParty::GatherMemberRooms` (0x00635FD0): each member's room (+0x150) in the party's order, once, a member in no
/// room (-1, `None` here) adding none. Every member counts, a dead or inactive one too: the function tests nothing
/// else.
pub fn gather_member_rooms(members: &[u32], room_of: impl Fn(u32) -> Option<i32>) -> Vec<i32> {
    let mut rooms = Vec::new();
    for &m in members {
        if let Some(r) = room_of(m)
            && !rooms.contains(&r)
        {
            rooms.push(r);
        }
    }
    rooms
}
