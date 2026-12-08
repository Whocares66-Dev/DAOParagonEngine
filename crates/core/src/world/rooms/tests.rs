use std::collections::HashMap;

use super::*;

/// `IAreaLayout::Load` 0x005D1290 leaves EnvAreaCutoffHeight's dword at +0x78, 0 where the file has none
/// (0x005D15C1, 0x005D15E4), and `GetRoofCutoffHeight` 0x0076FD30 reads it unsigned: a level of rooms with no such
/// field takes the first height, 3 m; a negative one is past the table; a chunked level has the default.
#[test]
fn area_layout_load_cutoff_height_is_the_dword_the_roof_cutoff_reads() {
    use crate::camera::{ROOF_CUTOFF_DEFAULT, ROOF_CUTOFF_HEIGHTS, get_roof_cutoff_height};
    assert_eq!(area_layout_load_cutoff_height(None), 0);
    assert_eq!(area_layout_load_cutoff_height(Some(1)), 1);
    assert_eq!(area_layout_load_cutoff_height(Some(-1)), 0xFFFF_FFFF);
    let height =
        |rooms: bool, stored: Option<i32>| get_roof_cutoff_height(rooms, area_layout_load_cutoff_height(stored));
    assert_eq!(height(true, None), 3.0);
    assert_eq!(height(true, None), ROOF_CUTOFF_HEIGHTS[0]);
    assert_eq!(height(true, Some(1)), 4.0);
    assert_eq!(height(true, Some(-1)), ROOF_CUTOFF_DEFAULT);
    assert_eq!(height(false, None), ROOF_CUTOFF_DEFAULT);
}

/// `IAreaLayout::Load` 0x005D1290 maps each element of the room list by its place, from 0 in file order, to its
/// room number (0x005D1AD0-0x005D1BEC): a room's index is its place, whatever its number. A layout with no room
/// list, or an empty one, maps no rooms (0x005D1A8B-0x005D1ABC).
#[test]
fn area_layout_load_gives_a_room_its_place_in_the_list() {
    let places = area_layout_load_room_places([7, 2, 40]);
    assert_eq!(places, HashMap::from([(7, 0), (2, 1), (40, 2)]));
    assert!(area_layout_load_room_places([]).is_empty());
}

/// The cutoff system is on for a level of rooms and off for a chunked area (0x005D162D), unless the file has
/// EnvAreaCutoffSystemEnabled, which decides either way (0x005D163C-0x005D1673).
#[test]
fn area_layout_load_cutoff_is_on_for_rooms_unless_the_file_says() {
    // (chunked, the file's field, on)
    let cases = [
        (false, None, true),
        (true, None, false),
        (false, Some(false), false),
        (true, Some(true), true),
        (false, Some(true), true),
        (true, Some(false), false),
    ];
    for (chunked, stored, on) in cases {
        assert_eq!(
            area_layout_load_cutoff_enabled(chunked, stored),
            on,
            "{chunked} {stored:?}"
        );
    }
}

/// The sun's colour on figures is the file's EnvAreaSunlightColorChar where it has the field, even a black one
/// (0x005D14F7-0x005D1542), else a copy of the sun's colour (0x005D154A-0x005D1574).
#[test]
fn area_layout_load_figures_take_the_suns_colour_where_the_file_gives_none() {
    let sun = [0.9, 0.8, 0.7, 1.0];
    assert_eq!(area_layout_load_sunlight_color_char(sun, None), sun);
    let figures = [0.1, 0.2, 0.3, 0.5];
    assert_eq!(area_layout_load_sunlight_color_char(sun, Some(figures)), figures);
    assert_eq!(area_layout_load_sunlight_color_char(sun, Some([0.0; 4])), [0.0; 4]);
}

/// `LoadInteriorRooms` 0x005C8F90 reads each room from its name lowercased with `.rml` after it (0x005C9089).
#[test]
fn load_interior_rooms_reads_a_room_from_its_lowercased_name() {
    assert_eq!(interior_room_file("ABC100d_1_2_0"), "abc100d_1_2_0.rml");
    assert_eq!(
        interior_room_file("abc100d_7"),
        "abc100d_7.rml",
        "a lowercase name is kept"
    );
}

/// `CCArea::RoomAt` 0x0067B3C4: an area with no layout answers no room, and an object with no room has no room
/// darkness to ask in an area with rooms hidden.
#[test]
fn room_at_0x0067b3a0_no_layout_is_no_room() {
    let vis = RoomVisibility {
        engaged: true,
        ..Default::default()
    };
    assert_eq!(vis.darkness_of_room(None), None);
}

/// 0x0067B3BE, the layout's slot +8 (`IAreaLayout::RoomAt` 0x005D1E00): the first hit whose room the list holds
/// (`GetRoomById` 0x005CFAF0), though a hit before it is not one. A layout always answers a room: no hit, or none
/// the list holds, is the layout chunk (`GetLayoutChunk` 0x005CA100), not none.
#[test]
fn room_at_0x0067b3a0_takes_the_first_hit_the_room_list_holds_else_the_layout_chunk() {
    let known = |room: i32| [4, 5].contains(&room);
    // (the hits, the room)
    let cases: [(&[i32], i32); 4] = [
        (&[8, 5, 4], 5),
        (&[4, 5], 4),
        (&[], LAYOUT_CHUNK),
        (&[8, 9], LAYOUT_CHUNK),
    ];
    for (hits, room) in cases {
        assert_eq!(room_from_hits(hits, &known), room, "{hits:?}");
    }
}

/// A level whose room list is empty (`GetRoomById` 0x005CFAF0 walks no room) has every point in the layout chunk,
/// whatever its hits.
#[test]
fn room_at_0x0067b3a0_an_empty_room_list_is_the_layout_chunk() {
    let rooms = build_room_masks(&[], |_| None, false);
    assert_eq!(room_from_hits(&[8, 9], &|room| rooms.contains_key(&room)), LAYOUT_CHUNK);
}

/// `LoadExteriorChunks` 0x005C8E50: a chunked area's list makes a chunk of each number not negative,
/// each built with no layout (0x005C8EFE), every bit on both halves; `LoadInteriorRooms` 0x005C8F90 makes a room of
/// every number, a negative one too, its own bit its place.
#[test]
fn the_layouts_list_makes_the_chunks_and_rooms_room_at_finds() {
    let chunks = build_room_masks(&[65546, -2, 65547], |_| None, true);
    assert_eq!(
        chunks,
        HashMap::from([(65546, RoomMasks::ALL), (65547, RoomMasks::ALL)])
    );
    let rooms = build_room_masks(&[1101, -2], |_| None, false);
    assert_eq!(rooms[&-2].own, RoomMask::from_index(1));
    assert_eq!(RoomMasks::of(&rooms, LAYOUT_CHUNK), RoomMasks::ALL);
    assert_eq!(
        RoomMasks::of(&rooms, 1400),
        RoomMasks::default(),
        "a room the layout lacks"
    );
}

/// The masks a load builds ([`build_room_masks`]) of a room, by [`RoomMasks::of`]: `list` the layout's room list in
/// order, `read` the visibility list of each room whose `.rml` was read.
fn masks(chunked: bool, list: &[i32], read: &[(i32, &[i32])]) -> impl Fn(i32) -> RoomMasks + use<> {
    let rooms = build_room_masks(
        list,
        |room| read.iter().find(|(r, _)| *r == room).map(|(_, s)| *s),
        chunked,
    );
    move |room| RoomMasks::of(&rooms, room)
}

/// An interior's masks ([`masks`]) whose list is the rooms of `sees` in its order, each with its list read.
fn interior(sees: &[(i32, &[i32])]) -> impl Fn(i32) -> RoomMasks + use<> {
    let list: Vec<i32> = sees.iter().map(|(r, _)| *r).collect();
    masks(false, &list, sees)
}

/// The mask of the bits of `indices`.
fn bits(indices: &[i32]) -> RoomMask {
    RoomMask(indices.iter().fold(0, |mask, &i| mask | RoomMask::from_index(i).0))
}

/// `BuildRoomMasks` (0x005C87F0) builds every room of the layout (0x00A28FC0 for each): each room's own mask is its
/// own bit, the bit of its index (`RoomMask::SetOwn`), and no other.
#[test]
fn build_room_masks_gives_every_room_its_own_bit() {
    let m = interior(&[(1101, &[]), (1103, &[]), (1325, &[])]);
    assert_eq!(m(1101).own, RoomMask::from_index(0));
    assert_eq!(m(1103).own, RoomMask::from_index(1));
    assert_eq!(m(1325).own, RoomMask::from_index(2));
    assert_eq!(
        m(1325).seen,
        RoomMask::from_index(2),
        "a room listing none sees only itself"
    );
}

/// A room's visible mask is its own bit with the bit of each listed room the layout holds (0x00A29050); a listed
/// room the layout lacks adds nothing.
#[test]
fn build_room_masks_adds_the_listed_rooms_the_layout_holds() {
    let m = interior(&[(1101, &[1325, 1200]), (1103, &[]), (1325, &[])]);
    assert_eq!(m(1101).seen, bits(&[0, 2]));
    assert!(!m(1101).seen.intersects(m(1103).own), "1103 is not listed");
}

/// A slot with no room is skipped (0x005C881B): a room the layout does not hold has no masks, so it sees no room
/// and no room sees it.
#[test]
fn build_room_masks_skips_a_room_the_layout_lacks() {
    let m = interior(&[(1101, &[1200]), (1103, &[])]);
    assert_eq!(m(1200).own, RoomMask::default());
    assert_eq!(m(1200).seen, RoomMask::default());
    assert!(!m(1101).seen.intersects(m(1200).own));
    assert!(!m(1200).seen.intersects(m(1103).own));
}

/// Room `key` is made with the number the list holds at place `key` (0x005C9045-0x005C9053): a room's bit is its
/// place in the list, whatever its number.
#[test]
fn load_interior_rooms_gives_each_room_its_place_in_the_list() {
    let m = interior(&[(1325, &[]), (1101, &[]), (1103, &[])]);
    assert_eq!(m(1325).own, RoomMask::from_index(0));
    assert_eq!(m(1101).own, RoomMask::from_index(1));
    assert_eq!(m(1103).own, RoomMask::from_index(2));
}

/// The masks are built after every room is made (0x005C9127): a room sees a room it lists that comes later in the
/// list as it does one that comes earlier.
#[test]
fn load_interior_rooms_builds_the_masks_after_every_room() {
    let m = interior(&[(1101, &[1325]), (1103, &[]), (1325, &[1101])]);
    assert_eq!(m(1101).seen, bits(&[0, 2]), "the first lists the last");
    assert_eq!(m(1325).seen, bits(&[0, 2]), "the last lists the first");
}

/// 0x00A2902B-0x00A29030: the own half (+0x278) is `RoomMask::SetOwn` of the room's index, its one bit; a room the
/// layout gives no index (SetOwn of -1) has none.
#[test]
fn build_visibility_masks_own_half_is_the_rooms_bit_alone() {
    let m = interior(&[(1325, &[1101]), (1101, &[1325])]);
    assert_eq!(
        m(1325).own,
        RoomMask::from_index(0),
        "a listed room adds nothing to the own half"
    );
    assert_eq!(m(1101).own, RoomMask::from_index(1));
    assert_eq!(m(1400).own, RoomMask::default());
}

/// SetOwn writes the own bit into the seen half (+0x288) too, before the list is walked: a room with an empty list,
/// or none at all (the loop is skipped for a count of 0, 0x00A29037), sees itself alone.
#[test]
fn build_visibility_masks_seen_half_starts_as_the_own_bit() {
    let m = masks(false, &[1101, 1200], &[(1101, &[])]);
    assert_eq!(m(1101).seen, RoomMask::from_index(0), "an empty list");
    assert_eq!(m(1200).seen, RoomMask::from_index(1), "no list");
    assert_eq!(m(1400).seen, RoomMask::default(), "no index, nothing listed");
}

/// Each listed id is looked up in the layout (slot +0x10, 0x00A2904E) and its `RoomMask::FromIndex` bit ORed into
/// the seen half (0x00A2906E-0x00A29083); an id the layout does not hold (null, 0x00A29052) is skipped and the walk
/// goes on to the entries after it.
#[test]
fn build_visibility_masks_ors_the_bit_of_each_listed_room_the_layout_holds() {
    let m = interior(&[(1101, &[1400, 1325, 1500, 1103]), (1103, &[]), (1325, &[])]);
    assert_eq!(m(1101).seen, bits(&[0, 1, 2]));
}

/// The seen half holds the own bit and the listed rooms' bits and nothing else: a room not on the list is not seen,
/// though it lists the viewer (the masks are one-way).
#[test]
fn build_visibility_masks_sees_no_room_off_the_list() {
    let m = interior(&[(1101, &[1325]), (1103, &[1101]), (1325, &[])]);
    assert_eq!(m(1101).seen, bits(&[0, 2]));
    assert!(!m(1101).seen.intersects(m(1103).own));
    assert!(m(1103).seen.intersects(m(1101).own));
}
