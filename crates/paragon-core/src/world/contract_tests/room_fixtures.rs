//! Room visibility, doors, and room membership.

use super::functions;
use crate::math::Vec3;
use crate::world::World;
use crate::world::objects::placeable::for_script_set_placeable_state;
use crate::world::state::object::ObjectType;

/// The layout of rooms 1, 2 and 3, each seeing the others; 1 and 2 joined, 2 and 3 joined, and with `round`, 1 and 3
/// joined too.
pub(super) fn three_rooms(round: bool) -> crate::world::rooms::RoomVisibility {
    use std::collections::HashMap;
    let sees = HashMap::from([(1, vec![2, 3]), (2, vec![1, 3]), (3, vec![1, 2])]);
    let connects = if round {
        HashMap::from([(1, vec![2, 3]), (2, vec![1, 3]), (3, vec![2, 1])])
    } else {
        HashMap::from([(1, vec![2]), (2, vec![1, 3]), (3, vec![2])])
    };
    crate::world::rooms::RoomVisibility::for_level("level".into(), sees, connects)
}

/// A door's state table (`placeable_states`): state [`OPEN`], and state [`SHUT`], which blocks sight (BlockVis, the
/// row's last cell).
pub(super) struct Doors;

impl crate::world::game::Data for Doors {
    fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
        match state {
            OPEN => Some([0; 7]),
            SHUT => Some([0, 0, 0, 0, 0, 0, 1]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(2)
    }
}

/// The door's open state and its shut one.
pub(super) const OPEN: i32 = 0;

pub(super) const SHUT: i32 = 1;

/// A door between rooms 2 and 3 of `area`, standing in `state`, made by the area's read and entered with its
/// placeables.
pub(super) fn door(w: &mut World, area: u32, state: i32) -> u32 {
    let id = w.add_waiting(None, ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.model_state_mut(id).unwrap().appearance = 1;
    w.get_mut(id).expect("the door");
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_1 = 2;
    }
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_2 = 3;
    }
    w.placeable_mut(id).expect("a placeable's").load(state);
    w.enter_waiting_objects(&[area], &Doors);
    id
}

/// One frame of the area's rooms (`CCArea::Update` 0x0068AF30): the seen states worked out where due, then each room's
/// fade stepped by `dt` (`CRoom::UpdateDarkness` 0x005D2DF0). Whether the states were worked out.
pub(super) fn rooms_frame(
    w: &mut World,
    area: u32,
    rooms: &mut crate::world::rooms::RoomVisibility,
    party: &[i32],
    dt: f32,
) -> bool {
    let worked = w.update_area_rooms(area, rooms, party, false, &Doors).is_some();
    rooms.advance_fades(dt);
    worked
}

/// The seen state of rooms 1, 2 and 3.
pub(super) fn seen_states(rooms: &crate::world::rooms::RoomVisibility) -> [Option<crate::world::rooms::RoomSeen>; 3] {
    [1, 2, 3].map(|room| rooms.state_of(room))
}

/// `door`'s state set by the script command SetPlaceableState (`CCPlaceable::ForScript_SetPlaceableState`).
pub(super) fn set_door_state(w: &mut World, door: u32, state: i32) {
    let mut f = functions(w);
    f.game.tables = Some(&Doors);
    for_script_set_placeable_state(&mut f.game, door, state, false);
}

/// A level's rooms as its layout gives them: each room's visibility list and its connections.
pub(super) fn layout(sees: &[(i32, &[i32])], connects: &[(i32, &[i32])]) -> crate::world::rooms::RoomVisibility {
    let list = |pairs: &[(i32, &[i32])]| pairs.iter().map(|&(r, l)| (r, l.to_vec())).collect();
    crate::world::rooms::RoomVisibility::for_level("level".into(), list(sees), list(connects))
}

/// The rooms' part of `area`'s update with the party in `party` and a cut under way or not (`CCArea::Update`
/// 0x0068AF30), the doors' states answered by [`Doors`]: the rooms in view, where they were worked out.
pub(super) fn rooms_update(
    w: &mut World,
    area: u32,
    rooms: &mut crate::world::rooms::RoomVisibility,
    party: &[i32],
    cut: bool,
) -> Option<Vec<i32>> {
    w.update_area_rooms(area, rooms, party, cut, &Doors)
}

/// The rooms' fades stepped by `seconds` (`CRoom::UpdateDarkness` 0x005D2DF0 over each room).
pub(super) fn fades(rooms: &mut crate::world::rooms::RoomVisibility, seconds: f32) {
    rooms.advance_fades(seconds);
}

/// `room`'s fade as it stands: (from, to, elapsed, level).
pub(super) fn fade_of(rooms: &crate::world::rooms::RoomVisibility, room: i32) -> (f32, f32, f32, f32) {
    let f = rooms.dark[&room];
    (f.from, f.to, f.elapsed, f.level)
}

/// `room`'s darkness as the host shows it.
pub(super) fn darkness(rooms: &crate::world::rooms::RoomVisibility, room: i32) -> f32 {
    rooms.dark_of(room)
}

/// Whether the host shows a room at `darkness` (`CRoom::Show` 0x005D2360).
pub(super) fn room_shown(darkness: f32) -> bool {
    crate::world::rooms::room_shown(darkness)
}

/// The objects the host hides as standing in a room never seen.
pub(super) fn hidden_objects(rooms: &crate::world::rooms::RoomVisibility) -> usize {
    rooms.hidden.len()
}

/// An object hidden by the rooms (its room never seen), as the client update leaves it.
pub(super) fn hide_object(rooms: &mut crate::world::rooms::RoomVisibility, object: u32) {
    rooms.hidden.insert(object);
}

/// A placeable of `area` standing between `pair`'s rooms in `state`, made by the area's read and entered with its
/// placeables (`CCPlaceable::SetLocation` 0x00750B10's registration over [`Doors`]: state [`SHUT`] blocks sight).
pub(super) fn door_in(w: &mut World, area: u32, pair: (i32, i32), state: i32) -> u32 {
    let id = w.add_waiting(None, ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    w.model_state_mut(id).unwrap().appearance = 1;
    w.get_mut(id).expect("the door");
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_1 = pair.0;
    }
    if let Some(h) = w.placeable_mut(id) {
        h.rooms.room_2 = pair.1;
    }
    w.placeable_mut(id).expect("a placeable's").load(state);
    w.enter_waiting_objects(&[area], &Doors);
    id
}

/// The doors `area` has registered, each its pair of rooms (the lower first) and whether it blocks sight now
/// (`CCArea::GetDoorsBetweenRooms` 0x00685100, `CCPlaceable::DoorBlocks` 0x0074BCC0).
pub(super) fn doors_of(w: &World, area: u32) -> Vec<((i32, i32), bool)> {
    w.area_doors(area, &Doors)
        .into_iter()
        .map(|d| (d.pair, d.blocks))
        .collect()
}

/// Whether the step between rooms `a` and `b` is blocked by `area`'s doors (every door of the pair blocking).
pub(super) fn step_blocked(w: &World, area: u32, a: i32, b: i32) -> bool {
    crate::world::rooms::pair_blocked(&w.area_doors(area, &Doors), a, b)
}

/// Whether sight reaches room `to` from room `from` over `rooms`' layout, the steps blocked where `blocked` says
/// (`CCArea::RoomsConnectedForSight` 0x00687EC0 over `WalkRoomsForSight` 0x00686A70), as perception asks it.
pub(super) fn sight_reaches(
    rooms: &crate::world::rooms::RoomVisibility,
    blocked: &dyn Fn(i32, i32) -> bool,
    from: i32,
    to: i32,
) -> bool {
    struct Graph<'a>(&'a crate::world::rooms::RoomVisibility);
    impl crate::world::rooms::RoomGraph for Graph<'_> {
        fn sees(&self, room: i32) -> Option<&[i32]> {
            self.0.sees.get(&room).map(Vec::as_slice)
        }
        fn connects(&self, room: i32) -> Option<&[i32]> {
            self.0.connects.get(&room).map(Vec::as_slice)
        }
    }
    crate::world::rooms::room_test(&Graph(rooms), blocked, from, to)
}

/// The party's rooms as the area gathers them (`CCParty::GatherMemberRooms` 0x00635FD0) from the members' rooms in the
/// party's order, none for a member in no room.
pub(super) fn members_rooms(rooms: &[Option<i32>]) -> Vec<i32> {
    let members: Vec<u32> = (0..rooms.len() as u32).collect();
    crate::world::rooms::gather_member_rooms(&members, |m| rooms[m as usize])
}

/// The seen state the area last gave each of `rooms` (`CRoom` +0x278 through `SetSeen` 0x005D2210), shown or not yet.
pub(super) fn seen_of(
    vis: &crate::world::rooms::RoomVisibility,
    rooms: &[i32],
) -> Vec<Option<crate::world::rooms::RoomSeen>> {
    rooms.iter().map(|&r| vis.state.get(&r).copied()).collect()
}

/// The room mask of room `n` (`RoomMask::FromIndex` 0x0067A440).
pub(super) fn room_bit(n: i32) -> crate::world::rooms::RoomMask {
    crate::world::rooms::RoomMask::from_index(n)
}
