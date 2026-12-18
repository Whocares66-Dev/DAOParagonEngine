use std::collections::HashMap;

use super::*;

/// `IAreaLayout::Load` 0x005D1290 leaves EnvAreaCutoffHeight's dword at +0x78, 0 where the file has none
/// (0x005D15C1, 0x005D15E4), and `GetRoofCutoffHeight` 0x0076FD30 reads it unsigned: a level of rooms with no such
/// field takes the first height, 3 m; a negative one is past the table; a chunked level has the default.
#[test]
fn area_layout_load_cutoff_height_is_the_dword_the_roof_cutoff_reads() {
    use crate::camera::get_roof_cutoff_height;
    assert_eq!(area_layout_load_cutoff_height(None), 0);
    assert_eq!(area_layout_load_cutoff_height(Some(1)), 1);
    assert_eq!(area_layout_load_cutoff_height(Some(-1)), 0xFFFF_FFFF);
    let height =
        |rooms: bool, stored: Option<i32>| get_roof_cutoff_height(rooms, area_layout_load_cutoff_height(stored));
    assert_eq!(height(true, None), 3.0);
    assert_eq!(height(true, Some(1)), 4.0);
    assert_eq!(height(true, Some(-1)), 5.5);
    assert_eq!(height(false, None), 5.5);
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

/// Only exterior layouts have a layout chunk (0x005CA5B2).
#[test]
fn room_at_takes_the_first_known_hit_or_the_exterior_chunk() {
    for chunked in [false, true] {
        let layout = build_room_masks(&[4, 5], |_| None, chunked);
        let miss = chunked.then_some(LAYOUT_CHUNK);
        for (hits, expected) in [
            (&[8, 5, 4][..], Some(5)),
            (&[4, 5], Some(4)),
            (&[], miss),
            (&[8, 9], miss),
        ] {
            assert_eq!(
                room_from_hits(hits.iter().copied(), |room| layout.contains_key(&room), chunked),
                expected,
                "{chunked:?}, {hits:?}"
            );
        }
    }
}

#[test]
fn a_known_nearest_room_needs_no_second_cast() {
    let rest = std::iter::once_with(|| panic!("requested a second room cast"));
    assert_eq!(
        room_from_hits(std::iter::once(4).chain(rest), |room| room == 4, false),
        Some(4)
    );
}

/// `LoadExteriorChunks` 0x005C8E50: a chunked area's list makes a chunk of each number not negative,
/// each built with no layout (0x005C8EFE), every bit on both halves; `LoadInteriorRooms` 0x005C8F90 makes a room of
/// every number, a negative one too, its own bit its place.
#[test]
fn the_layouts_list_makes_the_chunks_and_rooms_room_at_finds() {
    let chunks = build_room_masks(&[65546, -2, 65547], |_| None, true);
    let all = RoomMasks {
        own: RoomMask(u128::MAX),
        seen: RoomMask(u128::MAX),
    };
    assert_eq!(chunks, HashMap::from([(65546, all), (65547, all)]));
    let rooms = build_room_masks(&[1101, -2], |_| None, false);
    assert_eq!(rooms[&-2].own, RoomMask(0b10));
    assert_eq!(RoomMasks::of(&rooms, LAYOUT_CHUNK), all);
}

/// `LoadInteriorRooms` (0x005C8F90) numbers rooms by file position. `BuildRoomMasks` (0x005C87F0)
/// runs after the whole list has loaded. `BuildVisibilityMasks` (0x00A28FC0) sets each room's
/// own bit in both masks, then adds only known, listed rooms to its visibility mask.
#[test]
fn interior_visibility_uses_file_order_and_one_way_room_lists() {
    let rooms = build_room_masks(
        &[1325, 1101, 1103, 1200, 1201],
        |room| match room {
            1325 => Some(&[1400, 1103, 1500, 1101][..]), // unknown ids interleaved with forward references
            1101 => Some(&[1325]),                       // back reference
            1103 => Some(&[]),                           // listed by 1325, but sees only itself
            1200 => Some(&[1400]),                       // only an unknown id
            _ => None,                                   // room file missing
        },
        false,
    );
    for (room, own, seen) in [
        (1325, 0b00001, 0b00111),
        (1101, 0b00010, 0b00011),
        (1103, 0b00100, 0b00100),
        (1200, 0b01000, 0b01000),
        (1201, 0b10000, 0b10000),
        (1400, 0, 0),
    ] {
        assert_eq!(
            RoomMasks::of(&rooms, room),
            RoomMasks {
                own: RoomMask(own),
                seen: RoomMask(seen)
            },
            "room {room}"
        );
    }
    assert!(rooms[&1325].seen.intersects(rooms[&1103].own));
    assert!(!rooms[&1103].seen.intersects(rooms[&1325].own));
}
