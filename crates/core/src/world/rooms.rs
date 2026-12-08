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

use crate::math::ease::sine_ease;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeable::Placeable;
use std::collections::{HashMap, HashSet};

/// The script object state keys of a placeable's RoomIDs (-1 for none).
pub const ROOM_1: &str = "placeable.rooms.room_1";
pub const ROOM_2: &str = "placeable.rooms.room_2";

/// A room's seen state for its area (`CRoom` +0x100, set by `CRoom::SetSeen` 0x005D2210 from `CCArea::RoomsSeen`
/// 0x006886F0): what the party has of it. A placeable keeps its rooms' state (`CCPlaceable` +0x6E4, its `Rooms::seen`)
/// as the number: 0 never seen, 1 in view, 2 seen before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RoomSeen {
    /// Never seen by the party: hidden, fading to black.
    #[default]
    NeverSeen,
    /// Seen from a room a party member stands in now: lit.
    InView,
    /// Seen before and out of view now: shown, dimmed.
    SeenBefore,
}

impl RoomSeen {
    /// The state as a placeable keeps it (+0x6E4).
    pub fn number(self) -> i32 {
        match self {
            Self::NeverSeen => 0,
            Self::InView => 1,
            Self::SeenBefore => 2,
        }
    }

    /// The state a placeable's number names; never seen for any other.
    pub fn of_number(n: i32) -> Self {
        match n {
            1 => Self::InView,
            2 => Self::SeenBefore,
            _ => Self::NeverSeen,
        }
    }
}

use RoomSeen::{InView, NeverSeen, SeenBefore};

/// `CCPlaceable::IsRoomInView` (0x0074CA70), a placeable's slot 0x1A4: its rooms' state (+0x6E4) is [`InView`]. A room
/// seen before but out of view now is not.
pub fn is_room_in_view(state: RoomSeen) -> bool {
    state == InView
}

/// A placeable's rooms' state (+0x6E4) as its last update stored it: [`NeverSeen`] before its first.
pub fn room_seen_state(placeable: Option<&Placeable>) -> RoomSeen {
    placeable.map_or(NeverSeen, |h| h.rooms.seen)
}

/// A placeable's slot 0x1A4 (`IsRoomInView` 0x0074CA70, [`is_room_in_view`]) of the state its update stored
/// ([`room_seen_state`]).
pub fn placeable_room_in_view(placeable: Option<&Placeable>) -> bool {
    is_room_in_view(room_seen_state(placeable))
}

/// A room's darkness once seen before (0xB58750) and the time it takes to fade (0xAFFFAC).
pub const DARK_SEEN_BEFORE: f32 = 0.7;
pub const FADE_SECONDS: f32 = 0.7;

/// A room's darkness fade, `Math::SineFade` (CRoom +0x328): from +0, to +4, `Advance` (0x005CC4D0) adds the time to
/// the elapsed (+0x14) up to the length (+8) and sets the level (+0xC) to `SineEase` (0x005CBC90) of t = elapsed over
/// length: from + (to - from) * (sin(pi t - pi/2) + 1) * 0.5, that is (1 - cos(pi t)) / 2 along the way.
#[derive(Clone, Copy)]
pub struct SineFade {
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
    /// The level now (+0xC).
    pub level: f32,
}

impl SineFade {
    /// A fade that has arrived at `level`.
    pub fn settled(level: f32) -> Self {
        Self {
            from: level,
            to: level,
            elapsed: FADE_SECONDS,
            level,
        }
    }

    /// `CRoom::StartDarknessFade` (0x005D2150), reached through `CRoom::SetSeen` (0x005D2210): the fade starts again
    /// toward `seen`'s darkness ([`dark_target`]) from the level it has reached (+0x334 into +0x328), its elapsed 0
    /// (+0x33C), even to the target it already had. Its length (+0x330) is [`FADE_SECONDS`], or 0 when `immediate` (the
    /// caller's flag, or the game mode loading, 9, at 0x005D21A4): then the level is the target at once and `Advance`
    /// never moves it (0x005D21DE), which an elapsed at the length stands for here. The room's darkness (+0x364) is the
    /// level.
    pub fn start_darkness_fade(&mut self, seen: RoomSeen, immediate: bool) {
        let to = dark_target(Some(seen));
        *self = Self {
            from: self.level,
            to,
            elapsed: if immediate { FADE_SECONDS } else { 0.0 },
            level: if immediate { to } else { self.level },
        };
    }

    /// Advance by `dt` seconds (0x005CC4D0, as `CRoom::UpdateDarkness` 0x005D2DF0 does each frame for a loaded room):
    /// nothing once the elapsed has reached the length.
    pub fn advance(&mut self, dt: f32) {
        if self.elapsed < FADE_SECONDS {
            self.elapsed = (self.elapsed + dt).min(FADE_SECONDS);
            self.level = sine_ease(self.from, self.to, self.elapsed / FADE_SECONDS);
        }
    }
}

/// The darkness at which a room is hidden: fully dark (`CRoom::ApplyDarknessLevel` 0x005D2800, the FLD1 at 0x005D2843).
pub const DARK_HIDDEN: f32 = 1.0;

/// Whether a room is drawn at `darkness`: `CRoom::UpdateDarkness` (0x005D2DF0), each frame for a loaded room, advances
/// the fade ([`SineFade::advance`]) and, when its level differs from the one last applied (+0x36C), gives it to
/// `CRoom::ApplyDarknessLevel` (0x005D2800), which keeps it as the room's darkness (+0x364) and calls `Show` (slot
/// +0x7C, 0x005D2360) with it not [`DARK_HIDDEN`]. So a room is hidden only once its darkness is exactly 1: a
/// never-seen room fading toward black stays drawn until the fade ends, and one fading out of black is drawn from its
/// first step. The room's fade switch (+0x2F4, 0 making the applied darkness 0 whatever the fade holds, 0x005D2DF0) is
/// set by the constructor (0x005D370B), cleared for every room as a cut suspends the area (`CCArea::SuspendForCutscene`
/// 0x0067C980, `CRoom::SetFadeEnabled(false)` 0x005D2100) and set again as the area resumes (`ResumeAfterCutscene`
/// 0x0067CAD0). It is not kept: the suspension also puts each room in view with its fade settled at 0
/// ([`RoomVisibility::suspend_rooms_for_cutscene`]), so a room's darkness is 0 through the cut either way, and the
/// fade's own level is what shows after it.
pub fn room_shown(darkness: f32) -> bool {
    darkness != DARK_HIDDEN
}

/// A room's darkness it fades toward by its state: black never seen, [`DARK_SEEN_BEFORE`] seen before, none in view.
pub fn dark_target(state: Option<RoomSeen>) -> f32 {
    match state {
        Some(NeverSeen) => 1.0,
        Some(SeenBefore) => DARK_SEEN_BEFORE,
        _ => 0.0,
    }
}

/// The level's room graph: for each room, the rooms it sees and the rooms it connects to (none for a room the level
/// does not have).
pub trait RoomGraph {
    fn sees(&self, room: i32) -> Option<&[i32]>;
    fn connects(&self, room: i32) -> Option<&[i32]>;

    /// CRoom slot 21 (0x005D22E0): the room itself or one in its `sees`.
    fn can_see(&self, origin: i32, id: i32) -> bool {
        origin == id || self.sees(origin).is_some_and(|s| s.contains(&id))
    }
}

/// The test of two rooms (0x00687EC0): `blocked(a, b)` says every door registered between them blocks sight.
pub fn room_test(graph: &dyn RoomGraph, blocked: &dyn Fn(i32, i32) -> bool, origin: i32, target: i32) -> bool {
    if graph.sees(target).is_some()
        && graph.connects(target).is_none_or(<[i32]>::is_empty)
        && graph.can_see(origin, target)
    {
        return true;
    }
    let mut visited = Vec::new();
    walk(graph, blocked, &mut visited, origin, origin, target)
}

/// The walk (0x00686A70): depth first over `connects`, every room passed through one the origin sees.
fn walk(
    graph: &dyn RoomGraph,
    blocked: &dyn Fn(i32, i32) -> bool,
    visited: &mut Vec<i32>,
    room: i32,
    origin: i32,
    target: i32,
) -> bool {
    visited.push(room);
    if room != origin && !graph.can_see(origin, room) {
        return false;
    }
    for &next in graph.connects(room).into_iter().flatten() {
        if visited.contains(&next) || blocked(room, next) {
            continue;
        }
        if next == target {
            return true;
        }
        if graph.sees(next).is_some() && walk(graph, blocked, visited, next, origin, target) {
            return true;
        }
    }
    false
}

/// RoomsSeen's first half (0x006886F0): the rooms in view of the party's rooms, in the order they are met.
pub fn rooms_in_view(graph: &dyn RoomGraph, blocked: &dyn Fn(i32, i32) -> bool, party: &[i32]) -> Vec<i32> {
    let mut view: Vec<i32> = Vec::new();
    for &p in party {
        let Some(sees) = graph.sees(p) else { continue };
        if !view.contains(&p) {
            view.push(p);
        }
        for &n in sees {
            if room_test(graph, blocked, p, n) && !view.contains(&n) {
                view.push(n);
            }
        }
    }
    view
}

/// A door of the area: the pair of rooms it stands between, and whether it blocks sight now.
pub struct Door {
    pub pair: (i32, i32),
    pub blocks: bool,
}

/// The pair of rooms a placeable is registered as a door between, if it is one (`CCPlaceable::SetLocation`
/// 0x00750B10 into `CCArea::RegisterDoorBetweenRooms`, 0x0068C190): RoomIDs (+0x6A8, +0x6AC; -1 where unset) that
/// are not both -1 and not equal (0x00750C19: one of them may be -1), and a state of the controller with BlockVis
/// (DAOLib dev/COMBAT.md), found by the walk over all the table's states (0x00750BE5 `index < [table + 0x20]`), the
/// lower room first. `blocks_in(appearance, state)` is that state's BlockVis, none past the table's last state.
/// Whether the door blocks is asked live ([`crate::world::objects::door::door_blocks`]).
pub fn door_of(
    placeable: Option<&Placeable>,
    model: &crate::world::state::object::model_state::ModelState,
    mut blocks_in: impl FnMut(i32, i32) -> Option<bool>,
) -> Option<(i32, i32)> {
    let a = placeable.map_or(-1, |h| h.rooms.room_1);
    let b = placeable.map_or(-1, |h| h.rooms.room_2);
    if (a == -1 && b == -1) || a == b || model.appearance <= 0 {
        return None;
    }
    let mut registered = false;
    for s in 0.. {
        match blocks_in(model.appearance, s) {
            Some(true) => {
                registered = true;
                break;
            }
            Some(false) => {}
            None => break,
        }
    }
    registered.then_some((a.min(b), a.max(b)))
}

/// Whether the doors registered between rooms `a` and `b` all block (0x00686A70's step: taken when no door is
/// registered for the pair, or when any registered door does not block). The doors between the pair are
/// `CCArea::GetDoorsBetweenRooms` (0x00685100, called at 0x00686B48): keyed on the lower room then the higher, so
/// either order asks the same, and an id that names no placeable now is left out, here by `doors` holding the
/// placeables there are.
pub fn pair_blocked(doors: &[Door], a: i32, b: i32) -> bool {
    let pair = (a.min(b), a.max(b));
    let mut between = doors.iter().filter(|d| d.pair == pair).peekable();
    between.peek().is_some() && between.all(|d| d.blocks)
}

/// Replaces the output with the area's live doors, reusing its storage. The callback returns
/// the blocking state for an existing door object, or `None` for a missing object.
pub fn collect_doors(rooms: Option<&AreaRooms>, out: &mut Vec<Door>, mut blocks: impl FnMut(u32) -> Option<bool>) {
    out.clear();
    if let Some(rooms) = rooms {
        out.extend(
            rooms
                .registered_doors()
                .filter_map(|(pair, id)| blocks(id).map(|blocks| Door { pair, blocks })),
        );
    }
}

/// Runs an area's room-visibility update over its state and the doors' live blocking flags.
pub fn update_room_visibility(
    rooms: &mut AreaRooms,
    vis: &mut RoomVisibility,
    party: &[i32],
    doors: &[Door],
    cut: bool,
    loading: bool,
) -> Option<Vec<i32>> {
    if vis.suspended_for_cut(cut, rooms) {
        return None;
    }
    vis.rooms_seen(rooms, party, doors, loading)
}

/// The layout chunk's room id: the `CExteriorChunk` `LoadLayoutChunk` (0x005C83C8) makes with id 0xFFFFFFFD (-3), which
/// `IAreaLayout::RoomAt` answers for a place over no room's static geometry (0x005D1F76).
pub const LAYOUT_CHUNK: i32 = -3;

/// The file `EC::ChunkManager::LoadInteriorRooms` (0x005C8F90) reads a room from: the room's name as the layout gives
/// it (`GetRoomName` 0x005D0E00) with `.rml` after it (the string at 0x00AFFDE0, joined at 0x005C90A0), which the
/// `CResRef` made of it (0x005C90BC) holds lowercased.
pub fn interior_room_file(name: &str) -> String {
    format!("{}.rml", name.to_ascii_lowercase())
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

/// A level's room graph as two lists by room: the rooms each sees (its `.rml`'s EnvRoomVisibilityList) and the rooms
/// each connects to (EnvRoomConnectivityList).
struct Lists<'a> {
    sees: &'a HashMap<i32, Vec<i32>>,
    connects: &'a HashMap<i32, Vec<i32>>,
}

impl RoomGraph for Lists<'_> {
    fn sees(&self, room: i32) -> Option<&[i32]> {
        self.sees.get(&room).map(Vec::as_slice)
    }

    fn connects(&self, room: i32) -> Option<&[i32]> {
        self.connects.get(&room).map(Vec::as_slice)
    }
}

/// The rooms of the level shown (`CRoom`, owned by the area's layout): each room's seen state and darkness as
/// `RoomsSeen` (0x006886F0) last set them, the graph they are worked out over, and whether the area is suspended for a
/// cut. What the party has seen is the area's ([`AreaRooms`]), which outlives the layout. The app's rooms.rs holds it
/// as a resource and draws it; [`crate::world::World::update_area_rooms`] works it out each frame.
#[derive(Default)]
pub struct RoomVisibility {
    /// Rooms are hidden and dimmed in this area (a room level with a party).
    pub engaged: bool,
    pub level: String,
    pub sees: HashMap<i32, Vec<i32>>,
    pub connects: HashMap<i32, Vec<i32>>,
    /// Each room's state: [`NeverSeen`], [`InView`], [`SeenBefore`].
    pub state: HashMap<i32, RoomSeen>,
    /// Each room's darkness now.
    pub dark: HashMap<i32, SineFade>,
    /// The first run is instant: it stands for the area load step's `RoomsSeen` (`GameModeLoading::AreaLoadSteps`
    /// 0x006C8EF0, made in game mode 9).
    pub first: bool,
    /// Area +0x3FC cleared: the cut has suspended the area (`SuspendForCutscene` 0x0067C980 writes 0 at 0x0067C9F9;
    /// `ResumeAfterCutscene` 0x0067CAD0 writes 1 at 0x0067CADE; `CCArea::CCArea` 1 at 0x006891B9). While it is, the
    /// area's update skips the rooms (the test at 0x0068AF68).
    pub suspended: bool,
    /// The objects not drawn: those other than creatures in a never-seen room (a creature goes by its shown-in-room
    /// flag, [`crate::world::creature::room_visibility::shown_in_room`]).
    pub hidden: HashSet<u32>,
}

impl RoomVisibility {
    /// A level's rooms as its layout is read: its graph, no room given a state yet, and the first run instant.
    pub fn for_level(level: String, sees: HashMap<i32, Vec<i32>>, connects: HashMap<i32, Vec<i32>>) -> Self {
        Self {
            engaged: false,
            level,
            sees,
            connects,
            first: true,
            ..Default::default()
        }
    }

    /// Nothing hidden or dimmed: a terrain area, a level with no room list, or a level shown with no party.
    pub fn disengage(&mut self) {
        self.engaged = false;
        self.hidden.clear();
    }

    /// A room's state, none where the area has no rooms hidden.
    pub fn state_of(&self, room: i32) -> Option<RoomSeen> {
        self.engaged.then(|| self.state.get(&room).copied()).flatten()
    }

    /// A room's darkness now.
    pub fn dark_of(&self, room: i32) -> f32 {
        if self.engaged {
            self.dark.get(&room).map_or(0.0, |f| f.level)
        } else {
            0.0
        }
    }

    /// The darkness of the room an object stands in, as the client update asks it of the object's room (`CCObject`
    /// +0x41C, `CRoom::GetDarknessLevel` 0x005D33E0 through the room's vtable +0x6C,
    /// [`crate::world::creature::room_visibility::refresh_shown_in_room`]); none for an object with no room. The exe's
    /// room of a place is `CCArea::RoomAt` (0x0067B3A0), the layout's `IAreaLayout::RoomAt` (0x005D1E00): a
    /// physics-scene ray (mask 0x20) from above the place, the first hit that carries a room the area holds, else the
    /// layout chunk (`GetLayoutChunk` 0x005CA100, [`LAYOUT_CHUNK`], the app's `Ground::room_at`), whose darkness is the
    /// `CExteriorChunk`'s own slot +0x6C: `Stub::ReturnZeroFloat` (0x0083A430, vtable 0x00AFFEF4), 0 always. Rooms are
    /// hidden here only while `engaged`: an area that is not (outdoors, or no party in a room) has its objects in view,
    /// and each has a room at darkness 0 there.
    pub fn darkness_of_room(&self, room: Option<i32>) -> Option<f32> {
        if self.engaged {
            room.map(|r| if r == LAYOUT_CHUNK { 0.0 } else { self.dark_of(r) })
        } else {
            Some(0.0)
        }
    }

    /// Part of `CCArea::SuspendForCutscene`: SuspendForCutscene's rooms (0x0067C980): each in view with no darkness,
    /// nothing hidden, and the area's +0x608 set, so the update after the cut works the rooms out again.
    pub fn suspend_rooms_for_cutscene(&mut self, area: &mut AreaRooms) {
        let rooms: Vec<i32> = self.sees.keys().copied().collect();
        for room in rooms {
            self.state.insert(room, InView);
            self.dark.insert(room, SineFade::settled(0.0));
        }
        area.changed = true;
        self.first = false;
        self.engaged = true;
        self.hidden.clear();
    }

    /// The area's +0x3FC as the cut moves it: cleared once as a cut starts (`SuspendForCutscene` 0x0067C980, at
    /// 0x0067C9F9), its rooms then all in view ([`Self::suspend_rooms_for_cutscene`]), and set again as it is let go
    /// (`ResumeAfterCutscene` 0x0067CAD0, at 0x0067CADE). Whether the area is suspended now, so its update skips the
    /// rooms (0x0068AF68).
    pub fn suspended_for_cut(&mut self, cut: bool, area: &mut AreaRooms) -> bool {
        if cut != self.suspended {
            self.suspended = cut;
            if cut {
                self.suspend_rooms_for_cutscene(area);
            }
        }
        self.suspended
    }

    /// `RoomsSeen` (0x006886F0) where the party's rooms changed or the area's +0x608 is set: the rooms in view worked
    /// out ([`rooms_in_view`], the doors' blocks between pairs), each added to the area's rooms ever seen, and every
    /// room's state made and its fade started again (slot +0x58, `CRoom::SetSeen` 0x005D2210, at 0x00688944 and
    /// 0x0068897D/0x00688985, for every room whether its state changed or not: [`SineFade::start_darkness_fade`]), at
    /// once on the first run (the load step's) and in game mode 9 (`loading`: `StartDarknessFade` 0x005D2150 asks
    /// `GetGameMode() == 9`; RoomsSeen's own flag is 0). The rooms in view, where it ran. A changed list sets +0x608
    /// and is kept (`CCArea::Update` 0x0068AFB1/0x0068AFB8); an area with no rooms (`GetRoomCount` 0 at 0x00688724) is
    /// then left as it is, +0x608 set.
    pub fn rooms_seen(
        &mut self,
        area: &mut AreaRooms,
        party: &[i32],
        doors: &[Door],
        loading: bool,
    ) -> Option<Vec<i32>> {
        if area.party_rooms != party {
            area.changed = true;
            area.party_rooms = party.to_vec();
        }
        if area.changed && !self.sees.is_empty() {
            area.changed = false;
            let blocked = |a: i32, b: i32| pair_blocked(doors, a, b);
            let view = {
                let graph = Lists {
                    sees: &self.sees,
                    connects: &self.connects,
                };
                rooms_in_view(&graph, &blocked, party)
            };
            for r in &view {
                if !area.ever_seen.contains(r) {
                    area.ever_seen.push(*r);
                }
            }
            let rooms: Vec<i32> = self.sees.keys().copied().collect();
            for room in rooms {
                let state = if view.contains(&room) {
                    InView
                } else if area.ever_seen.contains(&room) {
                    SeenBefore
                } else {
                    NeverSeen
                };
                self.state.insert(room, state);
                self.dark
                    .entry(room)
                    .or_insert_with(|| SineFade::settled(DARK_HIDDEN))
                    .start_darkness_fade(state, self.first || loading);
            }
            Some(view)
        } else {
            None
        }
    }

    /// The frame's step of each room's fade (`CRoom::UpdateDarkness` 0x005D2DF0), the fades [`Self::rooms_seen`]
    /// started; the first run (loading) is over after it.
    pub fn advance_fades(&mut self, dt: f32) {
        for fade in self.dark.values_mut() {
            fade.advance(dt);
        }
        self.first = false;
        self.engaged = true;
    }

    /// Whether an object is in a never-seen room, so not drawn. A placeable with two RoomIDs (`rooms`, a door between
    /// rooms) stands in both: it is hidden only while neither has been seen, not by the one room its place casts into
    /// (inferred, #169: Castle Cousland's main hall door, cast into the unseen hall, was neither drawn nor clickable
    /// from the corridor); any other object by the room its place casts into (`room_of`, asked only then).
    pub fn unseen(&self, rooms: Option<(i32, i32)>, room_of: impl FnOnce() -> Option<i32>) -> bool {
        let never = |room: i32| self.state.get(&room) == Some(&NeverSeen);
        match rooms {
            Some((a, b)) => never(a) && never(b),
            None => room_of().is_some_and(never),
        }
    }
}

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
    ever_seen: Vec<i32>,
    party_rooms: Vec<i32>,
    changed: bool,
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

    /// `CCPlaceable::SetLocation` (0x00750B10)'s registration: a placeable entering `area` whose state table has a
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
                Some(data),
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
        let doors = self.area_doors(area, data);
        let loading = self.game_mode_controller().mode() == crate::gui::GameMode::Loading;
        let rooms = self.area_objects_mut().rooms_mut(area);
        update_room_visibility(rooms, vis, party, &doors, cut, loading)
    }
}

/// `CCParty::GatherMemberRooms` (0x00635FD0): each member's room (+0x150) in the party's order, once, a member in no
/// room (-1, `None` here) adding none. Every member counts, a dead or inactive one too: the function tests nothing
/// else.
pub fn gather_member_rooms(members: &[u32], room_of: impl Fn(u32) -> Option<i32>) -> Vec<i32> {
    members.iter().filter_map(|&m| room_of(m)).fold(Vec::new(), |mut v, r| {
        if !v.contains(&r) {
            v.push(r);
        }
        v
    })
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

#[cfg(test)]
mod tests {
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
}
