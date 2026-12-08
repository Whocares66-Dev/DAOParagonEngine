use std::collections::HashMap;

/// The layout chunk's room id: the `CExteriorChunk` `LoadLayoutChunk` (0x005C83C8) makes with id 0xFFFFFFFD (-3), which
/// `IAreaLayout::RoomAt` answers for a place over no room's static geometry (0x005D1F76).
pub const LAYOUT_CHUNK: i32 = -3;

/// The file `EC::ChunkManager::LoadInteriorRooms` (0x005C8F90) reads a room from: the room's name as the layout gives
/// it (`GetRoomName` 0x005D0E00) with `.rml` after it (the string at 0x00AFFDE0, joined at 0x005C90A0), which the
/// `CResRef` made of it (0x005C90BC) holds lowercased.
pub fn interior_room_file(name: &str) -> String {
    let mut file = String::with_capacity(name.len() + 4);
    file.push_str(name);
    file.make_ascii_lowercase();
    file.push_str(".rml");
    file
}

/// Each room's place in the layout's room list, by room number, as `IAreaLayout::Load` (0x005D1290) reads a level of
/// rooms: it walks the `.arl`'s room list (field 0xBC8) in order and maps each element's place to its room number
/// (0xBD7) in the map at +0x448 (0x005D1BEC; a chunked area's at 0x005D1899), from which `LoadInteriorRooms`
/// (0x005C8F90) makes room `place` with that number. `numbers` are the list's room numbers in file order.
pub fn area_layout_load_room_places(numbers: impl IntoIterator<Item = i32>) -> HashMap<i32, i32> {
    numbers.into_iter().zip(0..).collect()
}

/// Whether the area's cutoff system is on as `IAreaLayout::Load` (0x005D1290) leaves it at +0x74: on for a level of
/// rooms and off for a chunked area (the `.arl`'s EnvAreaChunkIsChunk 0xC32, stored inverted at 0x005D162D), unless the
/// file has EnvAreaCutoffSystemEnabled (0xC3E, `stored`), which then decides (0x005D163C-0x005D1673).
pub fn area_layout_load_cutoff_enabled(chunked: bool, stored: Option<bool>) -> bool {
    stored.unwrap_or(!chunked)
}

/// The area's cutoff height as `IAreaLayout::Load` (0x005D1290) leaves it at +0x78: the `.arl`'s EnvAreaCutoffHeight
/// (0xC39, `stored`) as a dword, or 0 where the file has no such field (the default set at 0x005D15C1, which
/// `ReadDword` 0x004E4300 gives back for a missing field; stored at 0x005D15E4). `GetRoofCutoffHeight`
/// ([`get_roof_cutoff_height`](crate::camera::get_roof_cutoff_height)) compares it unsigned, so a negative value keeps
/// its bits.
pub fn area_layout_load_cutoff_height(stored: Option<i32>) -> u32 {
    stored.unwrap_or(0) as u32
}

/// The sun's colour on figures as `IAreaLayout::Load` (0x005D1290) leaves it at +0xC4: the `.arl`'s
/// EnvAreaSunlightColorChar (0xC4D, `stored`) where the file has the field (0x005D14F7-0x005D1542), else a copy of the
/// sun's colour (EnvAreaSunlightColor 0xC50 at +0xB4, copied at 0x005D154A-0x005D1574).
pub fn area_layout_load_sunlight_color_char(sunlight: [f32; 4], stored: Option<[f32; 4]>) -> [f32; 4] {
    stored.unwrap_or(sunlight)
}

/// The room a point's hits give (`IAreaLayout::RoomAt` 0x005D1E00): the first hit the area's room list holds
/// (`GetRoomById` 0x005CFAF0 over the rooms or chunks its load made, [`build_room_masks`]' keys), else the layout chunk
/// (`GetLayoutChunk` 0x005CA100). A level whose list is empty has every point in the layout chunk.
pub fn room_from_hits(hits: &[i32], known: &dyn Fn(i32) -> bool) -> i32 {
    hits.iter().copied().find(|room| known(*room)).unwrap_or(LAYOUT_CHUNK)
}

/// A set of up to 128 rooms (`RoomMask`: four u32, bit `index` of the whole). An area holds rooms numbered from 0; an
/// index of -1 (no room) or 128 and over is no bit (`RoomMask::FromIndex` 0x0067A440).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomMask(pub u128);

impl RoomMask {
    /// Every room: what `IRoomLayout::BuildVisibilityMasks` (0x00A28FC0) writes for a room with no layout to look its
    /// list up in (-1 over the whole mask, 0x00A29097), a terrain chunk's and the layout chunk's.
    pub const ALL: Self = Self(u128::MAX);

    /// `RoomMask::FromIndex` (0x0067A440): the one room's bit; none for -1 or an index outside 0..128.
    pub fn from_index(index: i32) -> Self {
        if (0..128).contains(&index) {
            Self(1u128 << index)
        } else {
            Self(0)
        }
    }

    /// The pair `RoomMask::SetOwn` (0x0067B890) makes: the object's own room (+0x0) and the rooms it counts as in
    /// (+0x10), which start as the own room and are zero for -1 (the exe ORs the own mask into a cleared pair).
    pub fn set_own(index: i32) -> (Self, Self) {
        let own = Self::from_index(index);
        (own, if index == -1 { Self(0) } else { own })
    }

    /// `RoomMask::Intersects` (0x0067A3C0): whether `self`, the rooms a room sees (its pair's second half, +0x10 of the
    /// room's +0x278), shares a room with `other` (a whole mask, as `CRoom::SeesRoom` 0x00A285D0 hands it the other
    /// room's own half, +0x278). The exe ANDs the two four words a pair of words at a time and answers at the first
    /// overlap; any shared bit of the 128 is the same answer.
    pub fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

/// A room's two masks (`IRoomLayout` +0x278): its own room (the half `CRoom::SeesRoom` 0x00A285D0 tests of the room
/// seen) and the rooms it sees (+0x288, the half a viewer's room tests with).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomMasks {
    pub own: RoomMask,
    pub seen: RoomMask,
}

impl RoomMasks {
    /// What `IRoomLayout::BuildVisibilityMasks` (0x00A28FC0) writes with no layout to look a list up in: -1 over both
    /// halves (0x00A29097), a terrain chunk's (`LoadExteriorChunks` 0x005C8E50, at 0x005C8EFE) and the layout chunk's
    /// (`LoadLayoutChunk` 0x005C82C0).
    pub const ALL: Self = Self {
        own: RoomMask::ALL,
        seen: RoomMask::ALL,
    };

    /// The layout chunk's masks, or a room's as `rooms` holds them ([`build_room_masks`]); none for a room the layout
    /// does not hold.
    pub fn of(rooms: &HashMap<i32, Self>, room: i32) -> Self {
        if room == LAYOUT_CHUNK {
            Self::ALL
        } else {
            rooms.get(&room).copied().unwrap_or_default()
        }
    }
}

/// The rooms an area's load makes from its layout's room list (`list`, the `.arl`'s numbers in file order), each with
/// its masks, built once when every room is made:
/// - a chunked area (`LoadExteriorChunks` 0x005C8E50): a chunk for each number that is not negative (its cell's room id
///   tested at the loop's head), its masks every bit (`BuildVisibilityMasks(0)` at 0x005C8EFE, [`RoomMasks::ALL`]);
/// - an interior (`LoadInteriorRooms` 0x005C8F90): a room for every number, its bit its place in the list
///   ([`area_layout_load_room_places`]), whether or not its `.rml` was read; then `BuildRoomMasks` (0x005C87F0) gives
///   each `BuildVisibilityMasks` (0x00A28FC0) with the layout: its own bit on both halves (`RoomMask::SetOwn`
///   0x00A29030), and on the seen half the bit of each room of its visibility list (`sees`) that the layout holds
///   (0x00A29050; one it does not hold is skipped).
///
/// Left: the exe makes chunks for the grid's cells alone (EnvAreaChunkRows by EnvAreaChunkColumns, 0xC33 and 0xC34),
/// so a list longer than the grid would have numbers it never makes; the layout's reader here gives the list, not the
/// grid.
pub fn build_room_masks<'a>(
    list: &[i32],
    sees: impl Fn(i32) -> Option<&'a [i32]>,
    chunked: bool,
) -> HashMap<i32, RoomMasks> {
    if chunked {
        return list
            .iter()
            .filter(|&&number| number >= 0)
            .map(|&number| (number, RoomMasks::ALL))
            .collect();
    }
    let places = area_layout_load_room_places(list.iter().copied());
    places
        .iter()
        .map(|(&number, &place)| {
            let (own, seen) = RoomMask::set_own(place);
            let listed = sees(number).unwrap_or_default().iter().filter_map(|n| places.get(n));
            let seen = listed.fold(seen, |mask, &i| RoomMask(mask.0 | RoomMask::from_index(i).0));
            (number, RoomMasks { own, seen })
        })
        .collect()
}
