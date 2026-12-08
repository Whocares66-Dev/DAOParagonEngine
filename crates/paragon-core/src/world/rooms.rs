//! What the party sees of an area's rooms. The area keeps what outlives its layout ([`AreaRooms`]: the rooms ever seen,
//! the party's rooms at the last update, the byte that asks for the rooms to be worked out again, its doors by pair of
//! rooms); the layout's rooms hold each room's seen state and darkness ([`RoomVisibility`]).
//!
//! In order, each frame of the area shown ([`World::update_area_rooms`](crate::world::World::update_area_rooms),
//! `CCArea::Update` 0x0068AF30): nothing while a cut has the area suspended; the party's rooms gathered, and where they
//! changed or the byte is set `RoomsSeen` (0x006886F0) finds the rooms in view through the doors as they stand (the
//! walk 0x00686A70), adds them to the rooms ever seen and gives every room its state and a fade toward its darkness;
//! then each room's fade steps on (0x005D2DF0). The app draws the states and darkness; the doors' BlockVis comes from
//! the install through `Data`.

mod area_rooms;
mod doors;
mod fade;
mod graph;
mod layout;
mod visibility;

pub use area_rooms::{AreaRooms, gather_member_rooms};
pub use doors::{Door, collect_doors, door_of, pair_blocked};
pub use fade::{
    DARK_HIDDEN, DARK_SEEN_BEFORE, FADE_SECONDS, ROOM_1, ROOM_2, RoomSeen, SineFade, dark_target, is_room_in_view,
    placeable_room_in_view, room_seen_state, room_shown,
};
pub use graph::{RoomGraph, room_test, rooms_in_view};
pub use layout::{
    LAYOUT_CHUNK, RoomMask, RoomMasks, area_layout_load_cutoff_enabled, area_layout_load_cutoff_height,
    area_layout_load_room_places, area_layout_load_sunlight_color_char, build_room_masks, interior_room_file,
    room_from_hits,
};
pub use visibility::{RoomVisibility, update_room_visibility};

#[cfg(test)]
mod tests;
