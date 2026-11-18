//! What the party sees of an area's rooms. The area keeps what outlives its layout ([`AreaRooms`]: the rooms ever seen, the
//! party's rooms at the last update, the byte that asks for the rooms to be worked out again, its doors by pair of rooms);
//! the layout's rooms hold each room's seen state and darkness ([`RoomVisibility`]).
//!
//! In order, each frame of the area shown ([`World::update_area_rooms`], `CCArea::Update` 0x0068AF30): nothing while a cut
//! has the area suspended; the party's rooms gathered, and where they changed or the byte is set `RoomsSeen` (0x006886F0)
//! finds the rooms in view through the doors as they stand (the walk 0x00686A70), adds them to the rooms ever seen and
//! gives every room its state and a fade toward its darkness; then each room's fade steps on (0x005D2DF0). The app draws the
//! states and darkness; the doors' BlockVis comes from the install through `Data`.

use crate::math::ease::sine_ease;
use crate::world::state::object::Object;
use std::collections::{HashMap, HashSet};

/// The script object state keys of a placeable's RoomIDs (-1 for none).
pub const ROOM_1: &str = "room_id_1";
pub const ROOM_2: &str = "room_id_2";

/// A room's seen state for its area (`CRoom` +0x100, set by `CRoom::SetSeen` 0x005D2210 from `CCArea::RoomsSeen`
/// 0x006886F0): what the party has of it. A placeable keeps its rooms' state as the number (`CCPlaceable` +0x6E4,
/// [`ROOM_SEEN_STATE`]): 0 never seen, 1 in view, 2 seen before.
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
            RoomSeen::NeverSeen => 0,
            RoomSeen::InView => 1,
            RoomSeen::SeenBefore => 2,
        }
    }

    /// The state a placeable's number names; never seen for any other.
    pub fn of_number(n: i32) -> RoomSeen {
        match n {
            1 => RoomSeen::InView,
            2 => RoomSeen::SeenBefore,
            _ => RoomSeen::NeverSeen,
        }
    }
}

use RoomSeen::{InView, NeverSeen, SeenBefore};

/// `CCPlaceable::IsRoomInView` (0x0074CA70), a placeable's slot 0x1A4: its rooms' state (+0x6E4) is [`InView`]. A room
/// seen before but out of view now is not.
pub fn is_room_in_view(state: RoomSeen) -> bool {
    state == InView
}

/// The script object state key of a placeable's rooms' state (`CCPlaceable` +0x6E4), which its update stores each frame
/// (`CCPlaceable::SetRoomSeenState` 0x0074BDE0, called by `CCPlaceable::AIUpdate` 0x0074D8C0 at 0x0074DA19,
/// [`crate::world::objects::placeables::placeable_ai_update`]).
pub const ROOM_SEEN_STATE: &str = "room_seen_state";

/// A placeable's rooms' state (+0x6E4) as its last update stored it: [`NeverSeen`] before its first.
pub fn room_seen_state(o: &Object) -> RoomSeen {
    o.state
        .get(ROOM_SEEN_STATE)
        .map_or(NeverSeen, |&n| RoomSeen::of_number(n))
}

/// A placeable's slot 0x1A4 (`IsRoomInView` 0x0074CA70, [`is_room_in_view`]) of the state its update stored
/// ([`room_seen_state`]).
pub fn placeable_room_in_view(o: &Object) -> bool {
    is_room_in_view(room_seen_state(o))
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

    /// `CRoom::StartDarknessFade` (0x005D2150), reached through `CRoom::SetSeen` (0x005D2210): the fade starts again toward
    /// `seen`'s darkness ([`dark_target`]) from the level it has reached (+0x334 into +0x328), its elapsed 0 (+0x33C), even
    /// to the target it already had. Its length (+0x330) is [`FADE_SECONDS`], or 0 when `immediate` (the caller's flag, or
    /// the game mode loading, 9, at 0x005D21A4): then the level is the target at once and `Advance` never moves it
    /// (0x005D21DE), which an elapsed at the length stands for here. The room's darkness (+0x364) is the level.
    pub fn start_darkness_fade(&mut self, seen: RoomSeen, immediate: bool) {
        let to = dark_target(Some(seen));
        *self = Self {
            from: self.level,
            to,
            elapsed: if immediate { FADE_SECONDS } else { 0.0 },
            level: if immediate { to } else { self.level },
        };
    }

    /// Advance by `dt` seconds (0x005CC4D0, as `CRoom::UpdateDarkness` 0x005D2DF0 does each frame for a loaded room): nothing once
    /// the elapsed has reached the length.
    pub fn advance(&mut self, dt: f32) {
        if self.elapsed < FADE_SECONDS {
            self.elapsed = (self.elapsed + dt).min(FADE_SECONDS);
            self.level = sine_ease(self.from, self.to, self.elapsed / FADE_SECONDS);
        }
    }
}

/// The darkness at which a room is hidden: fully dark (`CRoom::ApplyDarknessLevel` 0x005D2800, the FLD1 at 0x005D2843).
pub const DARK_HIDDEN: f32 = 1.0;

/// Whether a room is drawn at `darkness`: `CRoom::UpdateDarkness` (0x005D2DF0), each frame for a loaded room, advances the
/// fade ([`SineFade::advance`]) and, when its level differs from the one last applied (+0x36C), gives it to
/// `CRoom::ApplyDarknessLevel` (0x005D2800), which keeps it as the room's darkness (+0x364) and calls `Show` (slot +0x7C,
/// 0x005D2360) with it not [`DARK_HIDDEN`]. So a room is hidden only once its darkness is exactly 1: a never-seen room
/// fading toward black stays drawn until the fade ends, and one fading out of black is drawn from its first step. The
/// room's fade switch (+0x2F4, 0 making the darkness 0) is set by the constructor (0x005D370B) and nothing here clears it.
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

/// The level's room graph: for each room, the rooms it sees and the rooms it connects to (none for a room the level does not have).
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

/// The door a placeable is, if registered (`CCPlaceable::SetLocation` 0x00750B10 into `CCArea::RegisterDoorBetweenRooms`, 0x0068C190):
/// RoomIDs (+0x6A8, +0x6AC; -1 where unset) that are not both -1 and not equal (0x00750C19: one of them may be -1), and a state
/// of the controller with BlockVis (DAOLib dev/COMBAT.md), found by the walk over all the table's states (0x00750BE5 `index <
/// [table + 0x20]`); it blocks while active and its state has BlockVis (0x0074BCC0). `blocks_in(appearance, state)` is that state's
/// BlockVis, none past the table's last state (the app keeps each (appearance, state)'s from the install).
pub fn door_of(o: &Object, mut blocks_in: impl FnMut(i32, i32) -> Option<bool>) -> Option<Door> {
    let a = o.state.get(ROOM_1).copied().unwrap_or(-1);
    let b = o.state.get(ROOM_2).copied().unwrap_or(-1);
    if (a == -1 && b == -1) || a == b || o.appearance <= 0 {
        return None;
    }
    let state = o.placeable.as_ref().map_or(0, |p| p.state());
    let mut registered = false;
    for s in 0.. {
        match blocks_in(o.appearance, s) {
            Some(true) => {
                registered = true;
                break;
            }
            Some(false) => {}
            None => break,
        }
    }
    registered.then(|| Door {
        pair: (a.min(b), a.max(b)),
        blocks: o.active && blocks_in(o.appearance, state) == Some(true),
    })
}

/// Whether the doors registered between rooms `a` and `b` all block (0x00686A70's step: taken when no door is
/// registered for the pair, or when any registered door does not block). The doors between the pair are
/// `CCArea::GetDoorsBetweenRooms` (0x00685100, called at 0x00686B48): keyed on the lower room then the higher, so either order
/// asks the same, and an id that names no placeable now is left out, here by `doors` holding the placeables there are.
pub fn pair_blocked(doors: &[Door], a: i32, b: i32) -> bool {
    let pair = (a.min(b), a.max(b));
    let mut between = doors.iter().filter(|d| d.pair == pair).peekable();
    between.peek().is_some() && between.all(|d| d.blocks)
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
/// (0xC39, `stored`) as a dword, or 0 where the file has no such field (the default set at 0x005D15C1, which `ReadDword`
/// 0x004E4300 gives back for a missing field; stored at 0x005D15E4). `GetRoofCutoffHeight`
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

/// The room a point's hits give (`IAreaLayout::RoomAt` 0x005D1E00): the first hit the room list holds (`GetRoomById`
/// 0x005CFAF0), else the layout chunk (`GetLayoutChunk` 0x005CA100); a level with no room list (`known` none) takes its
/// first hit.
pub fn room_from_hits(hits: &[i32], known: Option<&dyn Fn(i32) -> bool>) -> i32 {
    hits.iter()
        .copied()
        .find(|room| known.is_none_or(|known| known(*room)))
        .unwrap_or(LAYOUT_CHUNK)
}

/// A level's room graph as two lists by room: the rooms each sees (its `.rml`'s EnvRoomVisibilityList) and the rooms each
/// connects to (EnvRoomConnectivityList).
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

/// The rooms of the level shown (`CRoom`, owned by the area's layout): each room's seen state and darkness as `RoomsSeen`
/// (0x006886F0) last set them, the graph they are worked out over, and whether the area is suspended for a cut. What the
/// party has seen is the area's ([`AreaRooms`]), which outlives the layout. The app's rooms.rs holds it as a resource and
/// draws it; [`crate::world::World::update_area_rooms`] works it out each frame.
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
    /// The first run is instant (game mode Loading).
    pub first: bool,
    /// Area +0x3FC cleared: the cut has suspended the area (`SuspendForCutscene` 0x0067C980 writes 0 at 0x0067C9F9;
    /// `ResumeAfterCutscene` 0x0067CAD0 writes 1 at 0x0067CADE; `CCArea::CCArea` 1 at 0x006891B9). While it is, the area's
    /// update skips the rooms (the test at 0x0068AF68).
    pub suspended: bool,
    /// The objects not drawn: those other than creatures in a never-seen room (a creature goes by its shown-in-room flag,
    /// [`crate::world::creature::room_visibility::shown_in_room`]).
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

    /// The darkness of the room an object stands in, as the client update asks it of the object's room (`CCObject` +0x41C,
    /// `CRoom::GetDarknessLevel` 0x005D33E0 through the room's vtable +0x6C, [`crate::world::creature::room_visibility::refresh_shown_in_room`]); none for
    /// an object with no room. The exe's room of a place is `CCArea::RoomAt` (0x0067B3A0), the layout's `IAreaLayout::RoomAt`
    /// (0x005D1E00): a physics-scene ray (mask 0x20) from above the place, the first hit that carries a room the area holds,
    /// else the layout chunk (`GetLayoutChunk` 0x005CA100, [`LAYOUT_CHUNK`], the app's `Ground::room_at`), whose darkness is the
    /// `CExteriorChunk`'s own slot +0x6C: `Stub::ReturnZeroFloat` (0x0083A430, vtable 0x00AFFEF4), 0 always. Rooms are hidden
    /// here only while `engaged`: an area that is not (outdoors, or no party in a room) has its objects in view, and each
    /// has a room at darkness 0 there.
    pub fn darkness_of_room(&self, room: Option<i32>) -> Option<f32> {
        if self.engaged {
            room.map(|r| if r == LAYOUT_CHUNK { 0.0 } else { self.dark_of(r) })
        } else {
            Some(0.0)
        }
    }

    /// Part of `CCArea::SuspendForCutscene`: SuspendForCutscene's rooms (0x0067C980): each in view with no darkness, nothing
    /// hidden, and the area's +0x608 set, so the update after the cut works the rooms out again.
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

    /// The area's +0x3FC as the cut moves it: cleared once as a cut starts (`SuspendForCutscene` 0x0067C980, at 0x0067C9F9), its
    /// rooms then all in view ([`Self::suspend_rooms_for_cutscene`]), and set again as it is let go (`ResumeAfterCutscene` 0x0067CAD0, at
    /// 0x0067CADE). Whether the area is suspended now, so its update skips the rooms (0x0068AF68).
    pub fn suspended_for_cut(&mut self, cut: bool, area: &mut AreaRooms) -> bool {
        if cut != self.suspended {
            self.suspended = cut;
            if cut {
                self.suspend_rooms_for_cutscene(area);
            }
        }
        self.suspended
    }

    /// `RoomsSeen` (0x006886F0) where the party's rooms changed or the area's +0x608 is set: the rooms in view worked out
    /// ([`rooms_in_view`], the doors' blocks between pairs), each added to the area's rooms ever seen, and every room's
    /// state made and its fade started again (slot +0x58, `CRoom::SetSeen` 0x005D2210, at 0x00688944 and
    /// 0x0068897D/0x00688985, for every room whether its state changed or not: [`SineFade::start_darkness_fade`]), at once
    /// on the first run, as the area loads (game mode 9). The rooms in view, where it ran. A changed list sets +0x608 and is
    /// kept (`CCArea::Update` 0x0068AFB1/0x0068AFB8); an area with no rooms (`GetRoomCount` 0 at 0x00688724) is then left as
    /// it is, +0x608 set.
    pub fn rooms_seen(&mut self, area: &mut AreaRooms, party: &[i32], doors: &[Door]) -> Option<Vec<i32>> {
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
                    .start_darkness_fade(state, self.first);
            }
            Some(view)
        } else {
            None
        }
    }

    /// The frame's step of each room's fade (`CRoom::UpdateDarkness` 0x005D2DF0), the fades [`Self::rooms_seen`] started; the
    /// first run (loading) is over after it.
    pub fn advance_fades(&mut self, dt: f32) {
        for fade in self.dark.values_mut() {
            fade.advance(dt);
        }
        self.first = false;
        self.engaged = true;
    }

    /// Whether an object is in a never-seen room, so not drawn. A placeable with two RoomIDs (`rooms`, a door between rooms)
    /// stands in both: it is hidden only while neither has been seen, not by the one room its place casts into (inferred,
    /// #169: Castle Cousland's main hall door, cast into the unseen hall, was neither drawn nor clickable from the corridor);
    /// any other object by the room its place casts into (`room_of`, asked only then).
    pub fn unseen(&self, rooms: Option<(i32, i32)>, room_of: impl FnOnce() -> Option<i32>) -> bool {
        let never = |room: i32| self.state.get(&room) == Some(&NeverSeen);
        match rooms {
            Some((a, b)) => never(a) && never(b),
            None => room_of().is_some_and(never),
        }
    }
}

/// What an area keeps of its rooms (`CCArea`'s), for as long as the area is in memory, its layout loaded or not: the rooms
/// the party has ever seen in it (+0x460, which its save writes and its read from a save restores, field 0x3E92), the rooms
/// the party stood in at the last update (+0x60C), the byte that says the rooms must be worked out again (+0x608), and its
/// doors by the pair of rooms each stands between (`RegisterDoorBetweenRooms` 0x0068C190).
///
/// The byte is set where the exe sets it: by the area's making (`CCArea::CCArea` 0x00688CB0, at 0x0068934A), a door's
/// registration (0x0068C190), a state set on a placeable naming a room (`ForScript_SetPlaceableState` 0x0074F9D0, at
/// 0x0074FAF7), a cut's suspension (`SuspendForCutscene` 0x0067C980) and the update's own finding that the party's rooms
/// changed (0x0068AFB1); `RoomsSeen` clears it ([`RoomVisibility::rooms_seen`]).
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
        AreaRooms {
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

    /// `CCArea::RegisterDoorBetweenRooms` (0x0068C190): the door kept under its pair of rooms, the lower first, after any
    /// door the pair has; the rooms to be worked out again.
    fn register_door(&mut self, door: u32, a: i32, b: i32) {
        self.doors.entry((a.min(b), a.max(b))).or_default().push(door);
        self.changed = true;
    }

    /// Whether `object` is registered as a door of the area (`CCPlaceable` +0x610 cleared by its registration, 0x00750C47).
    pub fn is_door(&self, object: u32) -> bool {
        self.doors.values().any(|ids| ids.contains(&object))
    }
}

impl crate::world::World {
    /// What `area` keeps of its rooms; none for an id that is no area in memory.
    pub fn area_rooms(&self, area: u32) -> Option<&AreaRooms> {
        self.area_lists(area).map(|a| &a.rooms)
    }

    /// The rooms the party has ever seen in `area` (+0x460), which its save writes (`CCArea::WriteToSave` 0x00683C80, field
    /// 0x3E92); none for an area not in memory.
    pub fn rooms_ever_seen(&self, area: u32) -> &[i32] {
        self.area_rooms(area).map_or(&[], AreaRooms::ever_seen)
    }

    /// The rooms ever seen read back with an area built from a save's struct (`CCArea::Load` 0x0068B1B0, field 0x3E92).
    pub fn restore_rooms_ever_seen(&mut self, area: u32, rooms: Vec<i32>) {
        self.area_entry(area).rooms.ever_seen = rooms;
    }

    /// The area's +0x608 set: its rooms are worked out again at its next update. The writes not made inside the area's
    /// own flows: a placeable's state set (0x0074FAF7), and the load steps' last step, which works the arrival's rooms out
    /// as its layout is shown (`RoomsSeen` at 0x006C947D).
    pub fn mark_rooms_changed(&mut self, area: u32) {
        if self
            .get(area)
            .is_some_and(|a| a.kind == crate::world::state::object::ObjectType::Area)
        {
            self.area_entry(area).rooms.changed = true;
        }
    }

    /// `CCPlaceable::SetLocation` (0x00750B10)'s registration: a placeable entering `area` whose state table has a state
    /// with BlockVis (the walk over the table's states, 0x00750BE5) and whose RoomIDs are not both -1 and not equal
    /// (0x00750C19) is registered as a door between them ([`door_of`] says which). `data` answers the state table.
    pub fn register_placeable_door(&mut self, area: u32, placeable: u32, data: Option<&dyn crate::world::game::Data>) {
        let Some(data) = data else {
            return;
        };
        let Some(door) = self.get(placeable).and_then(|o| {
            let count = data.placeable_state_count(o.appearance).unwrap_or(0);
            door_of(o, |appearance, state| {
                (state < count).then(|| {
                    data.placeable_state(appearance, state).is_some_and(|cells| {
                        crate::world::objects::placeable::StateRow::from_cells(cells).blocks_sight()
                    })
                })
            })
        }) else {
            return;
        };
        self.area_entry(area)
            .rooms
            .register_door(placeable, door.pair.0, door.pair.1);
    }

    /// The doors registered in `area`, each with whether it blocks sight now (`CCPlaceable::DoorBlocks` 0x0074BCC0, asked
    /// live, [`crate::world::objects::door::door_blocks`]); an id that names no object now is left out, as
    /// `GetDoorsBetweenRooms` (0x00685100) leaves it.
    pub fn area_doors(&self, area: u32, data: Option<&dyn crate::world::game::Data>) -> Vec<Door> {
        let Some(rooms) = self.area_rooms(area) else {
            return Vec::new();
        };
        rooms
            .doors
            .iter()
            .flat_map(|(&pair, ids)| ids.iter().map(move |&id| (pair, id)))
            .filter(|&(_, id)| self.get(id).is_some())
            .map(|(pair, id)| Door {
                pair,
                blocks: crate::world::objects::door::door_blocks(self, data, id),
            })
            .collect()
    }

    /// The rooms' part of the area's update (`CCArea::Update` 0x0068AF30) for the area shown, `vis` its layout's rooms:
    /// nothing while a cut has the area suspended (the suspension made once as the cut starts, [`RoomVisibility::suspended_for_cut`],
    /// the test of +0x3FC at 0x0068AF68); else `RoomsSeen` where the party's rooms (`party`, `CCParty::GatherMemberRooms`
    /// 0x00635FD0 at 0x0068AF97) changed or +0x608 is set, through the area's doors as they stand
    /// ([`RoomVisibility::rooms_seen`]). The rooms in view, where it ran.
    pub fn update_area_rooms(
        &mut self,
        area: u32,
        vis: &mut RoomVisibility,
        party: &[i32],
        cut: bool,
        data: Option<&dyn crate::world::game::Data>,
    ) -> Option<Vec<i32>> {
        self.get(area)
            .filter(|a| a.kind == crate::world::state::object::ObjectType::Area)?;
        let doors = self.area_doors(area, data);
        let rooms = &mut self.area_entry(area).rooms;
        if vis.suspended_for_cut(cut, rooms) {
            return None;
        }
        vis.rooms_seen(rooms, party, &doors)
    }
}

/// `CCParty::GatherMemberRooms` (0x00635FD0): each member's room (+0x150) in the party's order, once, a member in no room (-1,
/// `None` here) adding none. Every member counts, a dead or inactive one too: the function tests nothing else.
pub fn gather_member_rooms(members: &[u32], room_of: impl Fn(u32) -> Option<i32>) -> Vec<i32> {
    members.iter().filter_map(|&m| room_of(m)).fold(Vec::new(), |mut v, r| {
        if !v.contains(&r) {
            v.push(r);
        }
        v
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout's rooms with the area that keeps what the party has seen, as the area's update hands them to each other.
    #[derive(Default)]
    struct Shown {
        vis: RoomVisibility,
        area: AreaRooms,
    }

    impl Shown {
        /// A level's rooms, its area having seen `ever_seen` before (an area read back from a save).
        fn for_level(
            level: String,
            sees: HashMap<i32, Vec<i32>>,
            connects: HashMap<i32, Vec<i32>>,
            ever_seen: Vec<i32>,
        ) -> Self {
            Shown {
                vis: RoomVisibility::for_level(level, sees, connects),
                area: AreaRooms {
                    ever_seen,
                    ..AreaRooms::default()
                },
            }
        }

        fn rooms_seen(&mut self, party: &[i32], doors: &[Door]) -> Option<Vec<i32>> {
            self.vis.rooms_seen(&mut self.area, party, doors)
        }

        fn suspended_for_cut(&mut self, cut: bool) -> bool {
            self.vis.suspended_for_cut(cut, &mut self.area)
        }

        fn suspend_rooms_for_cutscene(&mut self) {
            self.vis.suspend_rooms_for_cutscene(&mut self.area);
        }
    }

    impl std::ops::Deref for Shown {
        type Target = RoomVisibility;

        fn deref(&self) -> &RoomVisibility {
            &self.vis
        }
    }

    impl std::ops::DerefMut for Shown {
        fn deref_mut(&mut self) -> &mut RoomVisibility {
            &mut self.vis
        }
    }

    /// Fixture: the id of a door registered in a test's area.
    const DOOR: u32 = 77;
    use crate::math::Vec3;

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

    /// `IAreaLayout::Load` 0x005D1290 maps each element of the room list by its place, from 0 in file order, to its room
    /// number (0x005D1AD0-0x005D1BEC): a room's index is its place, whatever its number.
    #[test]
    fn area_layout_load_gives_a_room_its_place_in_the_list() {
        let places = area_layout_load_room_places([7, 2, 40]);
        assert_eq!(places.len(), 3);
        assert_eq!(places[&7], 0);
        assert_eq!(places[&2], 1);
        assert_eq!(places[&40], 2);
    }

    /// A layout with no room list, or an empty one, maps no rooms (0x005D1A8B-0x005D1ABC).
    #[test]
    fn area_layout_load_maps_no_rooms_for_an_empty_list() {
        assert!(area_layout_load_room_places([]).is_empty());
    }

    /// The cutoff system is on for a level of rooms and off for a chunked area (0x005D162D), unless the file has
    /// EnvAreaCutoffSystemEnabled, which decides either way (0x005D163C-0x005D1673).
    #[test]
    fn area_layout_load_cutoff_is_on_for_rooms_unless_the_file_says() {
        assert!(area_layout_load_cutoff_enabled(false, None));
        assert!(!area_layout_load_cutoff_enabled(true, None));
        assert!(!area_layout_load_cutoff_enabled(false, Some(false)));
        assert!(area_layout_load_cutoff_enabled(true, Some(true)));
        assert!(area_layout_load_cutoff_enabled(false, Some(true)));
        assert!(!area_layout_load_cutoff_enabled(true, Some(false)));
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

    /// 0x0074CA70: `CMP [ECX+0x6E4], 1 / SETZ AL`, true for the state in view.
    #[test]
    fn ccplaceable_is_room_in_view_0x0074ca70_in_view_is_true() {
        assert!(is_room_in_view(InView));
    }

    /// Every other state is false: never seen, and seen before but out of view now.
    #[test]
    fn ccplaceable_is_room_in_view_0x0074ca70_other_states_are_false() {
        assert!(!is_room_in_view(NeverSeen));
        assert!(!is_room_in_view(SeenBefore));
    }

    /// A room the area holds as seen before, read through `state_of` in an engaged area, is not in view; one in view is.
    #[test]
    fn ccplaceable_is_room_in_view_0x0074ca70_reads_the_areas_room_state() {
        let mut vis = RoomVisibility {
            engaged: true,
            ..Default::default()
        };
        vis.state.insert(3, SeenBefore);
        vis.state.insert(4, InView);
        assert_eq!(vis.state_of(3).map(is_room_in_view), Some(false));
        assert_eq!(vis.state_of(4).map(is_room_in_view), Some(true));
    }

    /// `CExteriorChunk`'s darkness slot (vtable 0x00AFFEF4 + 0x6C, `Stub::ReturnZeroFloat` 0x0083A430): the layout chunk
    /// `IAreaLayout::RoomAt` (0x005D1E00) falls back to is never dark, where a room's is its fade's.
    #[test]
    fn layout_chunk_darkness_is_zero_and_a_rooms_is_its_own() {
        let mut vis = RoomVisibility {
            engaged: true,
            ..Default::default()
        };
        vis.dark.insert(5, SineFade::settled(0.75));
        assert_eq!(vis.darkness_of_room(Some(LAYOUT_CHUNK)), Some(0.0));
        assert_eq!(vis.darkness_of_room(Some(5)), Some(0.75));
        assert_eq!(vis.darkness_of_room(None), None);
    }

    /// `CCArea::Update` (0x0068AF30): the cut clears +0x3FC once (`SuspendForCutscene` 0x0067C980) and the update then skips the
    /// rooms (0x0068AF68) rather than suspending them again each frame; the cut's end sets it again (`ResumeAfterCutscene`).
    #[test]
    fn update_0x0068af30_suspends_once_for_a_cut_and_skips_the_rooms_until_it_ends() {
        /// Fixture: a room of the area.
        const ROOM: i32 = 1;
        let mut vis = Shown::default();
        vis.sees.insert(ROOM, vec![]);
        assert!(vis.suspended_for_cut(true));
        assert_eq!(vis.state.get(&ROOM), Some(&InView));
        // A state set while suspended is not put back each frame: the suspend ran once.
        vis.state.insert(ROOM, NeverSeen);
        assert!(vis.suspended_for_cut(true));
        assert_eq!(vis.state.get(&ROOM), Some(&NeverSeen));
        assert!(!vis.suspended_for_cut(false));
        assert!(vis.area.changed, "the resume works the rooms out again");
    }

    /// `CCArea::SuspendForCutscene` (0x0067C980, the loop over +0x658 to 0x0067C9F2): every room in view with darkness 0, nothing
    /// hidden, and +0x608 raised so the next update works the rooms out again.
    #[test]
    fn suspend_for_cutscene_0x0067c980_shows_every_room_undarkened_and_raises_the_flag() {
        /// Fixture: two rooms of the area, one never seen and dark, one seen before.
        const ROOMS: [i32; 2] = [1, 2];
        let mut vis = Shown::default();
        for room in ROOMS {
            vis.sees.insert(room, vec![]);
        }
        vis.state.insert(ROOMS[0], NeverSeen);
        vis.state.insert(ROOMS[1], SeenBefore);
        vis.dark.insert(ROOMS[0], SineFade::settled(1.0));
        vis.hidden.insert(9);
        vis.area.changed = false;
        vis.suspend_rooms_for_cutscene();
        for room in ROOMS {
            assert_eq!(vis.state.get(&room), Some(&InView), "room {room}");
            assert_eq!(vis.dark.get(&room).map(|d| d.level), Some(0.0), "room {room}");
        }
        assert!(vis.hidden.is_empty());
        assert!(vis.area.changed);
    }

    /// `CCArea::ResumeAfterCutscene` (0x0067CAD0): fading enabled again (slot +0x70 with 1, `CRoom::SetFadeEnabled` 0x005D2100), a
    /// room's darkness follows its fade from the 0 the suspension left: a new target starts from 0, not from where it stood before.
    #[test]
    fn resume_after_cutscene_0x0067cad0_fades_the_rooms_from_zero() {
        /// Fixture: a room of the area, dark before the cut.
        const ROOM: i32 = 1;
        let mut vis = Shown::default();
        vis.sees.insert(ROOM, vec![]);
        vis.dark.insert(ROOM, SineFade::settled(1.0));
        assert!(vis.suspended_for_cut(true));
        assert!(!vis.suspended_for_cut(false));
        let fade = vis.dark.get_mut(&ROOM).unwrap();
        assert_eq!(fade.level, 0.0);
        fade.start_darkness_fade(NeverSeen, false);
        assert_eq!(fade.from, 0.0);
        fade.advance(FADE_SECONDS / 2.0);
        assert!(fade.level > 0.0 && fade.level < 1.0);
    }

    /// `CCParty::GatherMemberRooms` (0x00635FD0): every member's room, once each in the party's order, a dead or inactive member's
    /// too; a member in no room adds none.
    #[test]
    fn gather_member_rooms_0x00635fd0_takes_every_members_room_once() {
        /// Fixture: three members, the second (dead, say) in the first's room and the third in none.
        const MEMBERS: [u32; 3] = [10, 11, 12];
        /// Fixture: the room the first two stand in.
        const ROOM: i32 = 4;
        let roomless = *MEMBERS.last().unwrap();
        let room_of = |m: u32| (m != roomless).then_some(ROOM);
        assert_eq!(gather_member_rooms(&MEMBERS, room_of), vec![ROOM]);
        assert!(gather_member_rooms(std::slice::from_ref(&roomless), room_of).is_empty());
    }

    #[test]
    fn a_cut_shows_every_room_at_once_and_leaves_the_seen_list_for_the_resume() {
        let mut vis = Shown::default();
        vis.sees.insert(1, vec![]);
        vis.sees.insert(2, vec![]);
        vis.area.ever_seen = vec![1];
        vis.state.insert(1, SeenBefore);
        vis.state.insert(2, NeverSeen);
        vis.dark.insert(1, SineFade::settled(0.7));
        vis.dark.insert(2, SineFade::settled(1.0));
        vis.hidden.insert(9);
        vis.suspend_rooms_for_cutscene();
        for room in [1, 2] {
            assert_eq!(vis.state_of(room), Some(InView));
            assert_eq!(vis.dark_of(room), 0.0);
        }
        assert!(vis.hidden.is_empty());
        assert_eq!(vis.area.ever_seen, vec![1]);
        assert!(vis.area.changed);
    }

    /// `RoomsSeen` (0x006886F0) runs when the party's rooms change or +0x608 is set, and not else: the rooms in view join the seen
    /// list, which none leave; a room out of view it holds is seen before, another never seen.
    #[test]
    fn rooms_seen_0x006886f0_runs_on_a_change_and_keeps_the_seen_list() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![2]), (2, vec![]), (3, vec![])]),
            HashMap::from([(1, vec![2]), (2, vec![1])]),
            vec![],
        );
        assert_eq!(vis.rooms_seen(&[1], &[]), Some(vec![1, 2]));
        assert_eq!(vis.rooms_seen(&[1], &[]), None, "nothing changed");
        // An object in the never-seen room 3 is not drawn; a door between it and a seen room is.
        assert!(vis.unseen(None, || Some(3)) && !vis.unseen(Some((1, 3)), || None));
        assert_eq!(vis.rooms_seen(&[3], &[]), Some(vec![3]));
        assert_eq!(vis.area.ever_seen, vec![1, 2, 3]);
        assert_eq!(
            (vis.state[&1], vis.state[&2], vis.state[&3]),
            (SeenBefore, SeenBefore, InView)
        );
        // A door registered sets +0x608: the rooms are worked out again for the same party.
        vis.area.register_door(DOOR, 1, 2);
        assert_eq!(vis.rooms_seen(&[3], &[]), Some(vec![3]));
    }

    fn two_rooms() -> Shown {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![])]),
            HashMap::new(),
            vec![],
        );
        vis.rooms_seen(&[1], &[]);
        vis.advance_fades(0.0);
        vis
    }

    /// `CCArea::Update` 0x0068AFA5-0x0068AFD0: a party in other rooms than the list kept (+0x60C) sets +0x608, the new list
    /// is kept, and RoomsSeen runs on it at once.
    #[test]
    fn update_0x0068af30_a_change_of_the_partys_rooms_runs_rooms_seen() {
        let mut vis = two_rooms();
        assert!(!vis.area.changed);
        assert_eq!(vis.rooms_seen(&[2], &[]), Some(vec![2]));
        assert_eq!(vis.area.party_rooms, vec![2]);
        assert_eq!((vis.state[&1], vis.state[&2]), (SeenBefore, InView));
        assert_eq!(vis.rooms_seen(&[2], &[]), None, "the new list is the one kept");
    }

    /// FUN_00633160 compares the ordered lists: the same rooms in another member order are a change.
    #[test]
    fn update_0x0068af30_the_member_order_of_the_rooms_is_a_change() {
        let mut vis = two_rooms();
        assert_eq!(vis.rooms_seen(&[1, 2], &[]), Some(vec![1, 2]));
        assert_eq!(vis.rooms_seen(&[2, 1], &[]), Some(vec![2, 1]));
        assert_eq!(vis.area.party_rooms, vec![2, 1]);
    }

    /// 0x0068AFC5: the same rooms and +0x608 clear: RoomsSeen does not run, and no state or fade is touched.
    #[test]
    fn update_0x0068af30_an_unchanged_party_with_the_flag_clear_does_nothing() {
        let mut vis = two_rooms();
        vis.state.insert(2, SeenBefore);
        let fade = vis.dark[&1];
        assert_eq!(vis.rooms_seen(&[1], &[]), None);
        assert_eq!(vis.state[&2], SeenBefore);
        let now = vis.dark[&1];
        assert_eq!(
            (now.from, now.to, now.elapsed, now.level),
            (fade.from, fade.to, fade.elapsed, fade.level)
        );
    }

    /// 0x0068AFBD: +0x608 set (a door's registration, 0x0068C190) runs RoomsSeen for the same party; each registration
    /// sets it, a second door of the same pair too.
    #[test]
    fn update_0x0068af30_the_changed_flag_runs_rooms_seen_for_the_same_party() {
        let mut vis = two_rooms();
        vis.area.register_door(DOOR, 1, 2);
        assert!(vis.area.changed);
        assert_eq!(vis.rooms_seen(&[1], &[]), Some(vec![1]));
        assert!(!vis.area.changed);
        assert_eq!(vis.rooms_seen(&[1], &[]), None, "nothing set since: no run");
        vis.area.register_door(DOOR + 1, 2, 1);
        assert_eq!(vis.rooms_seen(&[1], &[]), Some(vec![1]));
    }

    /// 0x0068AF6F: suspended for a cut (+0x3FC clear), the update skips the rooms; the suspend set +0x608, so the first
    /// update after the cut works them out again for the same party.
    #[test]
    fn update_0x0068af30_a_cut_skips_the_rooms_and_its_end_works_them_out_again() {
        let mut vis = two_rooms();
        assert!(vis.suspended_for_cut(true), "skipped while the cut lasts");
        assert_eq!(vis.state[&2], InView, "the suspend's every room in view");
        assert!(!vis.suspended_for_cut(false));
        assert_eq!(vis.rooms_seen(&[1], &[]), Some(vec![1]));
        assert_eq!((vis.state[&1], vis.state[&2]), (InView, NeverSeen));
    }

    /// 0x0068AFF5-0x0068B023: each room's fade advances by the frame's seconds, after RoomsSeen started it that frame.
    #[test]
    fn update_0x0068af30_the_rooms_fades_advance_after_rooms_seen() {
        let mut vis = two_rooms();
        assert_eq!(vis.rooms_seen(&[2], &[]), Some(vec![2]));
        assert_eq!(vis.dark_of(2), 1.0, "started, not yet advanced");
        vis.advance_fades(FADE_SECONDS / 2.0);
        assert!((vis.dark_of(2) - 0.5).abs() < 1e-6);
        assert!((vis.dark_of(1) - DARK_SEEN_BEFORE / 2.0).abs() < 1e-6);
        vis.advance_fades(FADE_SECONDS / 2.0);
        assert!((vis.dark_of(1) - DARK_SEEN_BEFORE).abs() < 1e-6);
        assert!(vis.dark_of(2).abs() < 1e-6);
    }

    /// 0x0068871D/0x00688724: an area with no rooms (`GetRoomCount` 0x0067B4B0 of 0) is left as it is: no state, no seen
    /// list, and +0x608 stays set.
    #[test]
    fn rooms_seen_0x006886f0_an_area_with_no_rooms_is_left_alone() {
        let mut vis = Shown::for_level("lvl".into(), HashMap::new(), HashMap::new(), vec![]);
        assert!(vis.area.changed);
        assert_eq!(vis.rooms_seen(&[1], &[]), None);
        assert!(vis.area.changed, "+0x608 is cleared only past the room count's test");
        assert!(vis.state.is_empty());
        assert!(vis.area.ever_seen.is_empty());
    }

    /// 0x0068873D: a run clears +0x608, so the same party in the same rooms does not run it again.
    #[test]
    fn rooms_seen_0x006886f0_a_run_clears_the_changed_flag() {
        let mut vis = Shown::for_level("lvl".into(), HashMap::from([(1, vec![])]), HashMap::new(), vec![]);
        vis.area.party_rooms = vec![1];
        assert!(vis.area.changed);
        assert_eq!(
            vis.rooms_seen(&[1], &[]),
            Some(vec![1]),
            "+0x608 set: it runs for the same party"
        );
        assert!(!vis.area.changed);
        assert_eq!(vis.rooms_seen(&[1], &[]), None);
    }

    /// 0x00688790, 0x006887C4-0x006887D7: each party room the area has is in view once, however many members stand in
    /// it; a party room the area lacks adds nothing, not even itself.
    #[test]
    fn rooms_seen_0x006886f0_party_rooms_are_in_view_once_and_unknown_ones_add_nothing() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![])]),
            HashMap::new(),
            vec![],
        );
        assert_eq!(vis.rooms_seen(&[1, 9, 1], &[]), Some(vec![1]));
        assert_eq!(vis.area.ever_seen, vec![1]);
        assert!(!vis.state.contains_key(&9));
        assert!(!vis.area.ever_seen.contains(&9));
        assert_eq!(vis.state[&2], NeverSeen);
    }

    /// 0x0068881B-0x00688857: a room in a party room's visibility list (+0xB0) is in view only when
    /// `RoomsConnectedForSight` (0x00687EC0) passes, once, in the order the party's rooms and their lists are met.
    #[test]
    fn rooms_seen_0x006886f0_a_seen_room_is_in_view_when_connected_for_sight() {
        let lists = HashMap::from([(1, vec![3, 2]), (2, vec![1, 4]), (3, vec![1]), (4, vec![2])]);
        let mut vis = Shown::for_level("lvl".into(), lists.clone(), lists, vec![]);
        let shut = [Door {
            pair: (1, 3),
            blocks: true,
        }];
        assert_eq!(vis.rooms_seen(&[1, 2], &shut), Some(vec![1, 2, 4]));
        assert_eq!(vis.state[&3], NeverSeen);
        // The door open: 3 is met first in 1's list.
        let open = [Door {
            pair: (1, 3),
            blocks: false,
        }];
        vis.area.changed = true;
        assert_eq!(vis.rooms_seen(&[1, 2], &open), Some(vec![1, 3, 2, 4]));
    }

    /// 0x006888CD-0x006888DD: each room in view joins the seen list (+0x460) once, after those it holds; none leave it.
    #[test]
    fn rooms_seen_0x006886f0_the_seen_list_takes_each_room_in_view_once() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![2]), (2, vec![1]), (5, vec![])]),
            HashMap::new(),
            vec![5],
        );
        assert_eq!(vis.rooms_seen(&[1], &[]), Some(vec![1, 2]));
        assert_eq!(vis.area.ever_seen, vec![5, 1, 2]);
        assert_eq!(vis.rooms_seen(&[5], &[]), Some(vec![5]));
        assert_eq!(
            vis.area.ever_seen,
            vec![5, 1, 2],
            "1 and 2 out of view stay; 5 is not added twice"
        );
    }

    /// 0x00688944, 0x0068897D, 0x00688985: every room gets SetSeen of 1 in view, 2 out of view but in the seen list, 0
    /// never seen.
    #[test]
    fn rooms_seen_0x006886f0_sets_every_rooms_state() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![]), (3, vec![])]),
            HashMap::new(),
            vec![3],
        );
        vis.rooms_seen(&[1], &[]);
        assert_eq!(
            (vis.state[&1], vis.state[&2], vis.state[&3]),
            (InView, NeverSeen, SeenBefore)
        );
    }

    /// SetSeen (0x005D2210) restarts every room's fade each run, its state changed or not, and RoomsSeen asks for no
    /// immediate fade (PUSH 0 at 0x0068893E/0x00688975): once loaded, each fade starts again from its level, elapsed 0.
    #[test]
    fn rooms_seen_0x006886f0_restarts_every_rooms_fade() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![]), (3, vec![])]),
            HashMap::new(),
            vec![3],
        );
        vis.rooms_seen(&[1], &[]);
        vis.advance_fades(FADE_SECONDS);
        vis.area.changed = true;
        vis.rooms_seen(&[1], &[]);
        for (room, to) in [(1, 0.0), (2, 1.0), (3, DARK_SEEN_BEFORE)] {
            let fade = vis.dark[&room];
            assert_eq!((fade.to, fade.elapsed), (to, 0.0), "room {room}");
            assert_eq!(fade.from, fade.level, "room {room}");
        }
    }

    /// SetSeen (0x005D2210) stores the state it is given at +0x100 (0x005D2214) each time: a room in view becomes seen
    /// before once the party leaves it, and the room entered becomes in view.
    #[test]
    fn set_seen_0x005d2210_stores_the_seen_state() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![]), (3, vec![])]),
            HashMap::new(),
            vec![],
        );
        vis.rooms_seen(&[1], &[]);
        assert_eq!(
            (vis.state[&1], vis.state[&2], vis.state[&3]),
            (InView, NeverSeen, NeverSeen)
        );
        vis.rooms_seen(&[2], &[]);
        assert_eq!(
            (vis.state[&1], vis.state[&2], vis.state[&3]),
            (SeenBefore, InView, NeverSeen)
        );
    }

    /// SetSeen (0x005D2210) jumps to StartDarknessFade (0x005D221E) with its own `seen` and `immediate`: the fade goes to
    /// that state's darkness, at once on the loading run, then over [`FADE_SECONDS`] from the level reached.
    #[test]
    fn set_seen_0x005d2210_fades_toward_the_states_darkness_with_the_callers_immediate() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![])]),
            HashMap::new(),
            vec![],
        );
        vis.rooms_seen(&[1], &[]);
        assert_eq!((vis.dark[&1].level, vis.dark[&2].level), (0.0, DARK_HIDDEN));
        vis.advance_fades(0.0);
        vis.rooms_seen(&[2], &[]);
        let (one, two) = (vis.dark[&1], vis.dark[&2]);
        assert_eq!(
            (one.from, one.to, one.elapsed, one.level),
            (0.0, DARK_SEEN_BEFORE, 0.0, 0.0)
        );
        assert_eq!(
            (two.from, two.to, two.elapsed, two.level),
            (DARK_HIDDEN, 0.0, 0.0, DARK_HIDDEN)
        );
        vis.advance_fades(FADE_SECONDS);
        assert_eq!((vis.dark_of(1), vis.dark_of(2)), (DARK_SEEN_BEFORE, 0.0));
    }

    /// SetSeen (0x005D2210) has no test of its own: called with the state a room already has, the state stays and the fade
    /// starts again from the level reached, its elapsed back at 0.
    #[test]
    fn set_seen_0x005d2210_restarts_with_the_state_unchanged() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![])]),
            HashMap::new(),
            vec![],
        );
        vis.rooms_seen(&[1], &[]);
        vis.advance_fades(0.0);
        vis.rooms_seen(&[2], &[]);
        vis.advance_fades(FADE_SECONDS / 2.0);
        let level = vis.dark_of(2);
        assert!(level > 0.0 && level < DARK_HIDDEN);
        vis.area.changed = true;
        vis.rooms_seen(&[2], &[]);
        assert_eq!(vis.state[&2], InView);
        let fade = vis.dark[&2];
        assert_eq!((fade.from, fade.to, fade.elapsed, fade.level), (level, 0.0, 0.0, level));
    }
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;

    struct Graph {
        sees: HashMap<i32, Vec<i32>>,
        connects: HashMap<i32, Vec<i32>>,
    }

    impl RoomGraph for Graph {
        fn sees(&self, room: i32) -> Option<&[i32]> {
            self.sees.get(&room).map(Vec::as_slice)
        }
        fn connects(&self, room: i32) -> Option<&[i32]> {
            self.connects.get(&room).map(Vec::as_slice)
        }
    }

    fn graph(sees: &[(i32, &[i32])], connects: &[(i32, &[i32])]) -> Graph {
        Graph {
            sees: sees.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
            connects: connects.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
        }
    }

    #[test]
    fn the_sine_fade_eases_from_one_end_to_the_other() {
        assert_eq!(sine_ease(1.0, 0.0, 0.0), 1.0);
        assert!((sine_ease(1.0, 0.0, 0.5) - 0.5).abs() < 1e-6);
        assert!(sine_ease(1.0, 0.0, 1.0).abs() < 1e-6);
        // Slower at the ends than a straight line.
        assert!(sine_ease(0.0, 1.0, 0.1) < 0.1);
    }

    #[test]
    fn a_fade_retargeted_starts_again_from_its_level_and_ends_on_the_target() {
        let mut fade = SineFade::settled(1.0);
        fade.start_darkness_fade(InView, false);
        fade.advance(FADE_SECONDS / 2.0);
        assert!((fade.level - 0.5).abs() < 1e-6);
        fade.advance(FADE_SECONDS);
        assert_eq!(fade.level, 0.0);
        let level = fade.level;
        fade.advance(1.0);
        assert_eq!(fade.level, level);
    }

    /// 0x005D215D/0x005D21B3: the fade starts from the level it has reached (+0x334 into +0x328).
    #[test]
    fn start_darkness_fade_0x005d2150_starts_from_the_level_reached() {
        let mut fade = SineFade::settled(1.0);
        fade.start_darkness_fade(InView, false);
        fade.advance(FADE_SECONDS / 2.0);
        let level = fade.level;
        fade.start_darkness_fade(SeenBefore, false);
        assert_eq!(fade.from, level);
    }

    /// 0x005D2167-0x005D217E: the target is 1 never seen (FLD1), 0.7 seen before (0xB58750), 0 in view.
    #[test]
    fn start_darkness_fade_0x005d2150_targets_by_the_seen_state() {
        for (seen, to) in [(NeverSeen, 1.0), (SeenBefore, DARK_SEEN_BEFORE), (InView, 0.0)] {
            let mut fade = SineFade::settled(0.5);
            fade.start_darkness_fade(seen, false);
            assert_eq!(fade.to, to, "seen {seen:?}");
        }
    }

    /// 0x005D21E0, 0xAFFFAC into +0x330, 0x005D21CF: not immediate, the level stays, the elapsed is 0, and the fade arrives
    /// after [`FADE_SECONDS`].
    #[test]
    fn start_darkness_fade_0x005d2150_fades_over_its_length_when_not_immediate() {
        let mut fade = SineFade::settled(1.0);
        fade.start_darkness_fade(InView, false);
        assert_eq!((fade.level, fade.elapsed), (1.0, 0.0));
        fade.advance(FADE_SECONDS / 2.0);
        assert!(fade.level > 0.0 && fade.level < 1.0);
        fade.advance(FADE_SECONDS / 2.0);
        assert_eq!(fade.level, 0.0);
    }

    /// 0x005D2182/0x005D21EB: immediate, the length is 0, the level is the target at once and `Advance` (0x005CC4D5) never
    /// moves it.
    #[test]
    fn start_darkness_fade_0x005d2150_immediate_sets_the_target_at_once() {
        let mut fade = SineFade::settled(1.0);
        fade.start_darkness_fade(SeenBefore, true);
        assert_eq!(fade.level, DARK_SEEN_BEFORE);
        fade.advance(1.0);
        assert_eq!(fade.level, DARK_SEEN_BEFORE);
    }

    /// 0x005D21A4: while the game loads (mode 9, the first run) the fade is at once though RoomsSeen (0x006886F0) asks for
    /// none; once loaded, the next run fades.
    #[test]
    fn start_darkness_fade_0x005d2150_is_immediate_while_loading() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![]), (2, vec![])]),
            HashMap::new(),
            vec![],
        );
        vis.rooms_seen(&[1], &[]);
        assert_eq!(vis.dark[&1].level, 0.0);
        assert_eq!(vis.dark[&2].level, 1.0);
        vis.advance_fades(0.0);
        vis.rooms_seen(&[2], &[]);
        assert_eq!(vis.dark[&2].level, 1.0, "not at once once loaded");
        vis.advance_fades(FADE_SECONDS / 2.0);
        assert!(vis.dark_of(2) > 0.0 && vis.dark_of(2) < 1.0);
        assert!(vis.dark_of(1) > 0.0 && vis.dark_of(1) < DARK_SEEN_BEFORE);
    }

    /// RoomsSeen (0x00688944, 0x0068897D, 0x00688985) calls SetSeen for every room each run: a fade half way to the same
    /// target starts again from where it stands, its elapsed back at 0.
    #[test]
    fn start_darkness_fade_0x005d2150_restarts_toward_the_same_target() {
        let mut vis = Shown::for_level("lvl".into(), HashMap::from([(1, vec![])]), HashMap::new(), vec![]);
        vis.first = false;
        vis.dark.insert(1, SineFade::settled(1.0));
        vis.rooms_seen(&[1], &[]);
        vis.advance_fades(FADE_SECONDS / 2.0);
        let level = vis.dark_of(1);
        vis.area.changed = true;
        vis.rooms_seen(&[1], &[]);
        let fade = vis.dark[&1];
        assert_eq!((fade.from, fade.to, fade.elapsed, fade.level), (level, 0.0, 0.0, level));
        vis.advance_fades(FADE_SECONDS / 2.0);
        assert!(vis.dark_of(1) > 0.0, "the restart has half its length still to go");
    }

    /// 0x005D2200: the room's darkness (+0x364) is the fade's new level.
    #[test]
    fn start_darkness_fade_0x005d2150_gives_the_room_its_level() {
        let mut vis = Shown::for_level("lvl".into(), HashMap::from([(1, vec![])]), HashMap::new(), vec![]);
        vis.rooms_seen(&[], &[]);
        vis.advance_fades(0.0);
        assert_eq!(vis.dark_of(1), vis.dark[&1].level);
        assert_eq!(vis.dark_of(1), 1.0);
    }

    /// 0x005D2E0A: a loaded room's fade advances by the frame's seconds, easing toward its target and arriving after
    /// [`FADE_SECONDS`].
    #[test]
    fn update_darkness_advances_the_fade_by_the_frames_seconds() {
        let mut fade = SineFade::settled(0.0);
        fade.start_darkness_fade(SeenBefore, false);
        fade.advance(FADE_SECONDS / 2.0);
        assert!((fade.level - DARK_SEEN_BEFORE / 2.0).abs() < 1e-6);
        fade.advance(FADE_SECONDS / 2.0);
        assert_eq!(fade.level, DARK_SEEN_BEFORE);
    }

    /// 0x005D2E0F, 0x005D2835: the darkness given to the room is the fade's level, and the room is shown by that level.
    #[test]
    fn update_darkness_gives_the_room_its_fades_level() {
        let mut fade = SineFade::settled(0.0);
        fade.start_darkness_fade(NeverSeen, false);
        fade.advance(FADE_SECONDS / 2.0);
        assert!((fade.level - 0.5).abs() < 1e-6);
        assert!(room_shown(fade.level));
    }

    /// 0x005D2843-0x005D285B: Show(darkness != 1.0): a room fully dark is hidden.
    #[test]
    fn update_darkness_hides_a_room_fully_dark() {
        assert!(!room_shown(DARK_HIDDEN));
        assert!(!room_shown(SineFade::settled(1.0).level));
    }

    /// Show(darkness != 1.0): any darkness below 1 is shown, seen before's 0.7 too; a room fading to black is drawn until its
    /// fade ends, and one fading out of black is drawn from its first step.
    #[test]
    fn update_darkness_shows_a_room_below_fully_dark() {
        assert!(room_shown(0.0));
        assert!(room_shown(DARK_SEEN_BEFORE));
        assert!(room_shown(0.999));
        let mut fade = SineFade::settled(0.0);
        fade.start_darkness_fade(NeverSeen, false);
        fade.advance(FADE_SECONDS * 0.99);
        assert!(room_shown(fade.level), "still fading toward black");
        fade.advance(FADE_SECONDS);
        assert!(!room_shown(fade.level), "the fade ended at exactly 1");
        fade.start_darkness_fade(InView, false);
        fade.advance(0.01);
        assert!(room_shown(fade.level), "out of black from the first step");
    }

    /// `CRoom::Show` 0x005D2360, as `ApplyDarknessLevel` (0x005D2800) calls it with darkness != 1: shown (slot +0x9C) below
    /// [`DARK_HIDDEN`], seen before's [`DARK_SEEN_BEFORE`] included; hidden (slot +0xA0) at it.
    #[test]
    fn show_0x005d2360_shows_below_fully_dark_and_hides_at_it() {
        assert!(room_shown(0.0));
        assert!(room_shown(DARK_SEEN_BEFORE));
        assert!(!room_shown(DARK_HIDDEN));
    }

    /// 0x005D23E4: each scene object gets the room's darkness (+0x364), shown or hidden: a hidden room's darkness is still
    /// its fade's level, as one shown is.
    #[test]
    fn show_0x005d2360_gives_the_darkness_whether_shown_or_hidden() {
        let mut vis = RoomVisibility {
            engaged: true,
            ..Default::default()
        };
        vis.dark.insert(1, SineFade::settled(DARK_HIDDEN));
        vis.dark.insert(2, SineFade::settled(DARK_SEEN_BEFORE));
        assert!(!room_shown(vis.dark_of(1)));
        assert_eq!(vis.dark_of(1), DARK_HIDDEN);
        assert!(room_shown(vis.dark_of(2)));
        assert_eq!(vis.dark_of(2), DARK_SEEN_BEFORE);
    }

    /// Hidden only at exactly 1: a room fading toward black is shown until its fade ends, and one fading out of black is
    /// shown from its first step.
    #[test]
    fn show_0x005d2360_hides_only_at_exactly_fully_dark() {
        let mut fade = SineFade::settled(0.0);
        fade.start_darkness_fade(NeverSeen, false);
        fade.advance(FADE_SECONDS * 0.9);
        assert!(room_shown(fade.level));
        fade.advance(FADE_SECONDS);
        assert!(!room_shown(fade.level));
        fade.start_darkness_fade(InView, false);
        fade.advance(0.01);
        assert!(room_shown(fade.level));
    }

    #[test]
    fn a_room_fades_toward_black_unseen_dim_seen_before_and_clear_in_view() {
        assert_eq!(dark_target(Some(NeverSeen)), 1.0);
        assert_eq!(dark_target(Some(SeenBefore)), DARK_SEEN_BEFORE);
        assert_eq!(dark_target(Some(InView)), 0.0);
        assert_eq!(dark_target(None), 0.0);
    }

    /// `CRoom::CanSeeRoom` 0x005D22EB: a room's own id is seen, its visibility list empty or not.
    #[test]
    fn can_see_room_0x005d22e0_a_room_sees_itself() {
        let g = graph(&[(1, &[]), (2, &[3])], &[]);
        assert!(g.can_see(1, 1));
        assert!(g.can_see(2, 2));
    }

    /// 0x005D2340: a number anywhere in the visibility list (+0xB0) is seen.
    #[test]
    fn can_see_room_0x005d22e0_a_room_in_the_list_is_seen_wherever_it_stands() {
        let g = graph(&[(1, &[4, 5, 6])], &[]);
        for n in [4, 5, 6] {
            assert!(g.can_see(1, n), "room {n}");
        }
    }

    /// 0x005D231B: the list's end reached without a match is false.
    #[test]
    fn can_see_room_0x005d22e0_a_room_neither_itself_nor_listed_is_not_seen() {
        let g = graph(&[(1, &[4, 5]), (2, &[])], &[]);
        assert!(!g.can_see(1, 7));
        assert!(!g.can_see(1, 2));
        assert!(!g.can_see(2, 1));
    }

    /// The test reads only the asking room's list: A seeing B says nothing of B seeing A.
    #[test]
    fn can_see_room_0x005d22e0_is_one_way() {
        let g = graph(&[(1, &[2]), (2, &[])], &[]);
        assert!(g.can_see(1, 2));
        assert!(!g.can_see(2, 1));
    }

    #[test]
    fn a_neighbour_without_connections_is_seen_through_any_door() {
        let g = graph(&[(1, &[2]), (2, &[])], &[]);
        assert_eq!(rooms_in_view(&g, &|_, _| true, &[1]), vec![1, 2]);
    }

    #[test]
    fn a_walk_over_connections_stops_at_a_door_that_blocks() {
        // 1 sees 2 and 3; 2 connects to 3 and 1: 3 is behind 2.
        let g = graph(
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        let shut = |a: i32, b: i32| (a.min(b), a.max(b)) == (2, 3);
        assert_eq!(rooms_in_view(&g, &shut, &[1]), vec![1, 2]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1, 2, 3]);
    }

    #[test]
    fn a_room_passed_through_must_be_seen_by_the_origin() {
        // 3 is reached only through 2, which 1 does not see.
        let g = graph(&[(1, &[3]), (2, &[]), (3, &[])], &[(1, &[2]), (2, &[3]), (3, &[2])]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1]);
    }

    /// The perception's room walk (#213): a hostile in a room behind a closed registered door is not reached; the same
    /// door open, or a second door of the pair open, lets the walk through (0x00686A70's step).
    #[test]
    fn a_closed_registered_door_stops_the_hostiles_room_walk() {
        // The tower basement's 1291 and 1278: each sees the other, connected through a door of the pair (1278, 1291).
        let g = graph(&[(1291, &[1278]), (1278, &[1291])], &[(1291, &[1278]), (1278, &[1291])]);
        let closed = [Door {
            pair: (1278, 1291),
            blocks: true,
        }];
        assert!(!room_test(&g, &|a, b| pair_blocked(&closed, a, b), 1291, 1278));
        let open = [Door {
            pair: (1278, 1291),
            blocks: false,
        }];
        assert!(room_test(&g, &|a, b| pair_blocked(&open, a, b), 1291, 1278));
        let one_open = [
            Door {
                pair: (1278, 1291),
                blocks: true,
            },
            Door {
                pair: (1278, 1291),
                blocks: false,
            },
        ];
        assert!(room_test(&g, &|a, b| pair_blocked(&one_open, a, b), 1291, 1278));
        // No door registered for the pair: the step is taken.
        assert!(room_test(&g, &|a, b| pair_blocked(&[], a, b), 1291, 1278));
    }

    fn door(pair: (i32, i32), blocks: bool) -> Door {
        Door { pair, blocks }
    }

    /// `CCArea::GetDoorsBetweenRooms` 0x0068510C-0x00685121: the pair is ordered before the lookup, so either order of
    /// the rooms finds the same doors.
    #[test]
    fn get_doors_between_rooms_0x00685100_either_order_finds_the_same_doors() {
        let doors = [door((3, 7), true)];
        assert!(pair_blocked(&doors, 3, 7));
        assert!(pair_blocked(&doors, 7, 3));
        let open = [door((3, 7), false)];
        assert!(!pair_blocked(&open, 3, 7));
        assert!(!pair_blocked(&open, 7, 3));
    }

    /// 0x00685131: only the doors registered for exactly this pair are found; one sharing a single room, or between
    /// other rooms, is not.
    #[test]
    fn get_doors_between_rooms_0x00685100_finds_only_the_pairs_doors() {
        let others = [door((3, 8), true), door((2, 7), true), door((4, 5), true)];
        assert!(!pair_blocked(&others, 3, 7), "no door of (3, 7): the step is taken");
        let mixed = [door((3, 7), true), door((3, 8), false), door((4, 5), false)];
        assert!(
            pair_blocked(&mixed, 3, 7),
            "open doors of other pairs do not open (3, 7)"
        );
    }

    /// 0x00685140: a pair with no doors registered gives none, and the walk does not take it as blocked.
    #[test]
    fn get_doors_between_rooms_0x00685100_no_doors_registered_is_not_blocked() {
        assert!(!pair_blocked(&[], 3, 7));
        assert!(!pair_blocked(&[], 3, 3));
    }

    /// 0x0068519D/0x006851A3: an id that names no placeable now is left out; it is no door, blocking or not.
    #[test]
    fn get_doors_between_rooms_0x00685100_an_id_naming_no_placeable_is_left_out() {
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.appearance = 90;
        o.state.insert(ROOM_1, 3);
        o.state.insert(ROOM_2, 7);
        o.placeable.as_mut().unwrap().load(2);
        let blocks = |_: i32, s: i32| (s < 12).then_some(s == 2);
        let gone = id + 1000;
        assert!(world.get(gone).is_none());
        let doors_of = |ids: &[u32]| -> Vec<Door> {
            ids.iter()
                .filter_map(|&i| world.get(i))
                .filter_map(|o| door_of(o, blocks))
                .collect()
        };
        assert!(!pair_blocked(&doors_of(&[gone]), 3, 7), "only a gone id: no door");
        assert!(
            pair_blocked(&doors_of(&[gone, id]), 3, 7),
            "the gone id does not count as open"
        );
    }

    /// 0x00685170-0x006851BD: every resolved door is returned, so the pair blocks only while all of them block.
    #[test]
    fn get_doors_between_rooms_0x00685100_blocks_only_while_every_door_blocks() {
        let all_shut = [door((3, 7), true), door((3, 7), true), door((3, 7), true)];
        assert!(pair_blocked(&all_shut, 7, 3));
        let last_open = [door((3, 7), true), door((3, 7), true), door((3, 7), false)];
        assert!(!pair_blocked(&last_open, 7, 3));
        let first_open = [door((3, 7), false), door((3, 7), true)];
        assert!(!pair_blocked(&first_open, 3, 7));
    }

    /// `CCArea::WalkRoomsForSight` 0x00686B48-0x00686B92: a connected target is reached when no door is registered for
    /// the pair, or when any of its doors does not block.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_reaches_through_an_open_or_unregistered_door() {
        let g = graph(&[(1, &[2]), (2, &[1])], &[(1, &[2]), (2, &[1])]);
        assert!(room_test(&g, &|a, b| pair_blocked(&[], a, b), 1, 2));
        let one_open = [door((1, 2), true), door((1, 2), false)];
        assert!(room_test(&g, &|a, b| pair_blocked(&one_open, a, b), 1, 2));
        let other_pair_shut = [door((2, 3), true)];
        assert!(room_test(&g, &|a, b| pair_blocked(&other_pair_shut, a, b), 1, 2));
    }

    /// 0x00686B88/0x00686B8A: a step whose doors all block is not taken; another open route still reaches the target.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_a_step_whose_doors_all_block_is_not_taken() {
        let g = graph(
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
        );
        let shut = [door((1, 2), true), door((1, 2), true), door((2, 3), true)];
        assert!(!room_test(&g, &|a, b| pair_blocked(&shut, a, b), 1, 2));
        // Round by 3, its doors open: reached.
        let round = [door((1, 2), true), door((1, 3), false), door((2, 3), false)];
        assert!(room_test(&g, &|a, b| pair_blocked(&round, a, b), 1, 2));
    }

    /// 0x00686AB8-0x00686AC9: a room passed through must be one the origin sees (`CanSeeRoom` 0x005D22E0); the branch
    /// ends there, though the target lies past it.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_a_room_the_origin_does_not_see_ends_the_branch() {
        // 1 sees 3 but not 2, the only way to it.
        let g = graph(
            &[(1, &[3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        assert!(!room_test(&g, &|_, _| false, 1, 3));
        // 1 seeing 2 opens the way.
        let g = graph(
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        assert!(room_test(&g, &|_, _| false, 1, 3));
    }

    /// 0x00686B90/0x00686B92: the target is reached as a step lands on it, before the origin-sees test: a target the
    /// origin does not see, next to a room it does, is reached.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_the_target_need_not_be_seen_by_the_origin() {
        let g = graph(
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        assert!(!g.can_see(1, 3));
        assert!(room_test(&g, &|_, _| false, 1, 3));
        // The step onto the target still needs a door that lets it through.
        let shut = [door((2, 3), true)];
        assert!(!room_test(&g, &|a, b| pair_blocked(&shut, a, b), 1, 3));
    }

    /// 0x00686B97/0x00686B9E: a connected room the area has no room for is not walked into, yet it is reached as the
    /// target, the target test coming first.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_a_room_the_area_lacks_is_reached_only_as_the_target() {
        // 9 has no room: the target, it is reached.
        let g = graph(&[(1, &[9])], &[(1, &[9])]);
        assert!(g.sees(9).is_none());
        assert!(room_test(&g, &|_, _| false, 1, 9));
        // 4 has no room: 3, past it, is not reached.
        let g = graph(&[(1, &[3, 4]), (3, &[1])], &[(1, &[4]), (4, &[3]), (3, &[4])]);
        assert!(!room_test(&g, &|_, _| false, 1, 3));
    }

    /// 0x00686B18/0x00686B1F: a room visited is not walked again, so a cycle ends; whether the target is reached does not
    /// hang on the order the connections are listed in.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_visited_rooms_end_a_cycle() {
        let sees: &[(i32, &[i32])] = &[(1, &[2, 3, 4]), (2, &[1, 3]), (3, &[1, 2]), (4, &[3])];
        // 1, 2 and 3 in a ring, 4 off nowhere: not reached, and the walk ends.
        let g = graph(sees, &[(1, &[2, 3]), (2, &[3, 1]), (3, &[1, 2]), (4, &[5])]);
        assert!(!room_test(&g, &|_, _| false, 1, 4));
        // 4 off 3: reached whichever way round the ring the walk goes first.
        let g = graph(sees, &[(1, &[2, 3]), (2, &[3, 1]), (3, &[1, 2, 4]), (4, &[3])]);
        assert!(room_test(&g, &|_, _| false, 1, 4));
        let g = graph(sees, &[(1, &[3, 2]), (2, &[1, 3]), (3, &[2, 1, 4]), (4, &[3])]);
        assert!(room_test(&g, &|_, _| false, 1, 4));
    }

    /// 0x00686BA9: a target several steps off is found through rooms the origin sees; a shut door on the last step stops it.
    #[test]
    fn walk_rooms_for_sight_0x00686a70_reaches_a_target_several_rooms_off() {
        let g = graph(
            &[(1, &[2, 3, 4]), (2, &[]), (3, &[]), (4, &[])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2, 4]), (4, &[3])],
        );
        assert!(room_test(&g, &|_, _| false, 1, 4));
        let shut = [door((3, 4), true)];
        assert!(!room_test(&g, &|a, b| pair_blocked(&shut, a, b), 1, 4));
    }

    /// `RoomsConnectedForSight` 0x00687EC0 asks the walk only past its shortcut: a target with no connections the origin
    /// sees passes, doors not asked; one the origin does not see goes to the walk, and its doors count.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_the_walk_runs_only_past_the_shortcut() {
        let shut = [door((1, 2), true), door((2, 3), true)];
        let blocked = |a: i32, b: i32| pair_blocked(&shut, a, b);
        let g = graph(
            &[(1, &[2, 3]), (2, &[1]), (3, &[])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[])],
        );
        assert!(room_test(&g, &blocked, 1, 3), "3 has no connections and 1 sees it");
        assert!(
            !room_test(&g, &blocked, 1, 2),
            "2 has connections: the walk, and its door is shut"
        );
        let g = graph(
            &[(1, &[2]), (2, &[1, 3]), (3, &[])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[])],
        );
        assert!(
            room_test(&g, &|_, _| false, 1, 3),
            "1 does not see 3: the walk reaches it through 2"
        );
        let shut_last = [door((2, 3), true)];
        assert!(!room_test(&g, &|a, b| pair_blocked(&shut_last, a, b), 1, 3));
    }

    /// 0x00687ECA-0x00687EF9: a target that is there, with an empty connection list (+0xD0) and seen by the origin
    /// (slot +0x54), passes though every door blocks and no connection leads to it.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_a_seen_unconnected_target_passes_whatever_the_doors() {
        let g = graph(&[(1, &[3]), (3, &[])], &[(1, &[]), (3, &[])]);
        assert!(room_test(&g, &|_, _| true, 1, 3));
        // No connection list at all is as empty.
        let g = graph(&[(1, &[3]), (3, &[])], &[]);
        assert!(room_test(&g, &|_, _| true, 1, 3));
    }

    /// Slot +0x54 (0x005D22E0) counts the room itself as seen: an unconnected room tested against itself passes.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_an_unconnected_room_passes_against_itself() {
        let g = graph(&[(1, &[])], &[]);
        assert!(room_test(&g, &|_, _| true, 1, 1));
    }

    /// 0x00687EE4: a target with connections gets no shortcut though the origin sees it; the walk alone decides.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_a_connected_target_is_left_to_the_walk() {
        // 1 sees 2, but 2 connects to 5 and nothing leads from 1 to 2.
        let g = graph(&[(1, &[2]), (2, &[1]), (5, &[])], &[(2, &[5]), (5, &[2])]);
        assert!(!room_test(&g, &|_, _| false, 1, 2));
        // A connection from 1 to 2: the walk reaches it, unless its door blocks.
        let g = graph(&[(1, &[2]), (2, &[1]), (5, &[])], &[(1, &[2]), (2, &[5, 1]), (5, &[2])]);
        assert!(room_test(&g, &|_, _| false, 1, 2));
        assert!(!room_test(&g, &|_, _| true, 1, 2));
    }

    /// 0x00687EF2: an unconnected target the origin does not see goes to the walk, and passes only when it reaches it.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_an_unseen_unconnected_target_needs_the_walk() {
        let g = graph(&[(1, &[]), (2, &[])], &[]);
        assert!(!room_test(&g, &|_, _| false, 1, 2));
        // 1 lists 2 among its connections (2 listing none back): the walk's first step lands on it.
        let g = graph(&[(1, &[]), (2, &[])], &[(1, &[2])]);
        assert!(room_test(&g, &|_, _| false, 1, 2));
        assert!(!room_test(&g, &|_, _| true, 1, 2));
    }

    /// 0x00687ED5: an id naming no room gets no shortcut, even seen by the origin; the walk reaches it only as a
    /// connection of a room it walks.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_a_target_the_area_lacks_is_left_to_the_walk() {
        let g = graph(&[(1, &[9])], &[]);
        assert!(g.sees(9).is_none());
        assert!(!room_test(&g, &|_, _| false, 1, 9));
        let g = graph(&[(1, &[9])], &[(1, &[9])]);
        assert!(room_test(&g, &|_, _| false, 1, 9));
        assert!(!room_test(&g, &|_, _| true, 1, 9));
    }

    /// 0x00687EFC-0x00687F04: the visited list is emptied before each walk, so one test's rooms do not end the next's.
    #[test]
    fn rooms_connected_for_sight_0x00687ec0_each_walk_starts_with_nothing_visited() {
        let g = graph(
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        assert!(room_test(&g, &|_, _| false, 1, 3));
        assert!(room_test(&g, &|_, _| false, 1, 2));
        assert!(room_test(&g, &|_, _| false, 1, 3));
        // In the order RoomsSeen asks them, both are in view each time.
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1, 1]), vec![1, 2, 3]);
    }

    /// A door with one room unset (-1, registered at 0x00750C19) is found from either side. The exe orders the pair
    /// unsigned (0x0068510F), so -1 is the higher room; the order only makes one key, so it is found either way round.
    #[test]
    fn get_doors_between_rooms_0x00685100_a_door_to_no_room_is_found_from_either_side() {
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.appearance = 90;
        o.state.insert(ROOM_1, -1);
        o.state.insert(ROOM_2, 7);
        o.placeable.as_mut().unwrap().load(2);
        let blocks = |_: i32, s: i32| (s < 12).then_some(s == 2);
        let doors: Vec<Door> = door_of(world.get(id).unwrap(), blocks).into_iter().collect();
        assert!(pair_blocked(&doors, -1, 7));
        assert!(pair_blocked(&doors, 7, -1));
        assert!(!pair_blocked(&doors, 7, 8));
    }

    /// `CCArea::GetRoomById` (0x0067B430): an area with no room list (+0x658 null, 0x0067B43B) finds no room for any id.
    #[test]
    fn an_area_without_rooms_finds_no_room_for_any_id() {
        let g = graph(&[], &[]);
        assert!(g.sees(1).is_none());
        assert!(g.sees(0).is_none());
        assert!(!room_test(&g, &|_, _| false, 1, 2));
        assert!(rooms_in_view(&g, &|_, _| false, &[1]).is_empty());
    }

    /// 0x0067B48E-0x0067B491: the room whose id (+0x14) is the one asked for is found, and its callers take it as there.
    #[test]
    fn a_room_with_the_id_asked_for_is_found() {
        let g = graph(&[(1, &[2]), (2, &[])], &[]);
        assert_eq!(g.sees(1), Some(&[2][..]));
        assert_eq!(g.sees(2), Some(&[][..]));
        assert!(room_test(&g, &|_, _| false, 1, 2));
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1, 2]);
    }

    /// 0x0067B4A3: an id no room has finds none. A party room with no entry adds nothing to the view, and the walk
    /// (0x00686A70) does not go into a connected room that has no entry, though the target lies past it.
    #[test]
    fn an_id_no_room_has_finds_none() {
        let mut g = graph(&[(1, &[3, 4]), (3, &[1])], &[(1, &[4]), (4, &[3]), (3, &[4])]);
        assert!(g.sees(4).is_none());
        assert!(g.sees(5).is_none());
        assert!(rooms_in_view(&g, &|_, _| false, &[5]).is_empty());
        assert!(!room_test(&g, &|_, _| false, 1, 3));
        // Room 4 there: the walk goes through it to 3.
        g.sees.insert(4, vec![]);
        assert!(room_test(&g, &|_, _| false, 1, 3));
    }

    /// CMP [EAX+0x14],EBX: the id is compared exactly, so -1 (no room) finds a room only where one has that id.
    #[test]
    fn the_id_is_compared_exactly_and_minus_one_finds_no_numbered_room() {
        let g = graph(&[(0, &[1]), (1, &[0])], &[(0, &[1])]);
        assert!(g.sees(-1).is_none());
        assert!(rooms_in_view(&g, &|_, _| false, &[-1]).is_empty());
        assert!(!room_test(&g, &|_, _| false, 0, -1));
        let g = graph(&[(-1, &[0]), (0, &[])], &[]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[-1]), vec![-1, 0]);
    }

    #[test]
    fn a_placeable_between_two_rooms_is_a_door_when_one_of_its_states_blocks_sight() {
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.appearance = 90;
        o.state.insert(ROOM_1, 7);
        o.state.insert(ROOM_2, 3);
        // State 2 blocks (a shut door's); the door stands in state 0.
        let blocks = |_: i32, s: i32| (s < 12).then_some(s == 2);
        let door = door_of(world.get(id).unwrap(), blocks).unwrap();
        assert_eq!((door.pair, door.blocks), ((3, 7), false));
        world.get_mut(id).unwrap().placeable.as_mut().unwrap().load(2);
        assert!(door_of(world.get(id).unwrap(), blocks).unwrap().blocks);
        world.get_mut(id).unwrap().active = false;
        assert!(!door_of(world.get(id).unwrap(), blocks).unwrap().blocks);
        // No state blocks: not a door; a room of -1: not a door.
        assert!(door_of(world.get(id).unwrap(), |_, s| (s < 12).then_some(false)).is_none());
        // One room of -1 still registers (0x00750C19); both -1, or both the same, do not.
        world.get_mut(id).unwrap().state.insert(ROOM_2, -1);
        assert!(door_of(world.get(id).unwrap(), blocks).is_some());
        world.get_mut(id).unwrap().state.insert(ROOM_1, -1);
        assert!(door_of(world.get(id).unwrap(), blocks).is_none());
    }

    /// A door placeable between `room_a` and `room_b` (RoomIDs), standing in `state`, made a door by `door_of` with state 2
    /// the one that blocks sight.
    fn registered(room_a: i32, room_b: i32, state: i32) -> Door {
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.appearance = 90;
        o.state.insert(ROOM_1, room_a);
        o.state.insert(ROOM_2, room_b);
        o.placeable.as_mut().unwrap().load(state);
        door_of(world.get(id).unwrap(), |_, s| (s < 12).then_some(s == 2)).unwrap()
    }

    /// `CCArea::RegisterDoorBetweenRooms` 0x0068C19E-0x0068C1B2: the key is the lower room then the higher, so a door
    /// given its rooms either way round is the same pair's, found from either side.
    #[test]
    fn register_door_between_rooms_0x0068c190_either_order_of_rooms_is_one_pair() {
        let forward = registered(3, 7, 2);
        let backward = registered(7, 3, 2);
        assert_eq!(forward.pair, backward.pair);
        for doors in [[forward], [backward]] {
            assert!(pair_blocked(&doors, 3, 7));
            assert!(pair_blocked(&doors, 7, 3));
        }
    }

    /// 0x0068C1C9: the door is pushed onto the pair's doors, not put in place of them, so a second door between the
    /// same rooms is kept beside the first and the pair blocks only while both block.
    #[test]
    fn register_door_between_rooms_0x0068c190_a_second_door_of_the_pair_is_kept_beside_the_first() {
        let both_shut = [registered(3, 7, 2), registered(7, 3, 2)];
        assert!(pair_blocked(&both_shut, 3, 7));
        let second_open = [registered(3, 7, 2), registered(7, 3, 0)];
        assert!(
            !pair_blocked(&second_open, 3, 7),
            "the open second door is registered too"
        );
        let first_open = [registered(3, 7, 0), registered(7, 3, 2)];
        assert!(
            !pair_blocked(&first_open, 7, 3),
            "the later door does not replace the first"
        );
    }

    /// 0x0068C1A0: a door between a room and no room (-1) is registered; the exe orders the pair unsigned, so -1 is the
    /// higher room, and either side's lookup finds it.
    #[test]
    fn register_door_between_rooms_0x0068c190_a_door_to_no_room_is_found_from_either_side() {
        for (a, b) in [(7, -1), (-1, 7)] {
            let doors = [registered(a, b, 2)];
            assert!(pair_blocked(&doors, 7, -1));
            assert!(pair_blocked(&doors, -1, 7));
            assert!(!pair_blocked(&doors, 7, 8));
        }
    }

    /// 0x0068C1B7: the key is the whole pair, so a door touches only its own: it neither blocks a pair sharing one of
    /// its rooms nor is opened by an open door of another pair.
    #[test]
    fn register_door_between_rooms_0x0068c190_a_door_touches_only_its_own_pair() {
        let doors = [registered(3, 7, 2), registered(3, 8, 0), registered(7, 8, 0)];
        assert!(
            pair_blocked(&doors, 3, 7),
            "open doors of (3, 8) and (7, 8) do not open (3, 7)"
        );
        assert!(!pair_blocked(&doors, 3, 8));
        assert!(!pair_blocked(&doors, 8, 7));
        let only = [registered(3, 7, 2)];
        assert!(!pair_blocked(&only, 3, 8), "(3, 7)'s door is no door of (3, 8)");
        assert!(!pair_blocked(&only, 4, 7));
    }

    /// 0x0068C1CE: registering a door sets +0x608, so the next update works the rooms in view out again for the same
    /// party, now with the door shut between them.
    #[test]
    fn register_door_between_rooms_0x0068c190_sets_the_flag_and_the_rooms_are_worked_out_again() {
        let mut vis = Shown::for_level(
            "lvl".into(),
            HashMap::from([(1, vec![2]), (2, vec![1])]),
            HashMap::from([(1, vec![2]), (2, vec![1])]),
            vec![],
        );
        assert_eq!(vis.rooms_seen(&[1], &[]), Some(vec![1, 2]));
        vis.advance_fades(0.0);
        assert!(!vis.area.changed);
        assert_eq!(vis.rooms_seen(&[1], &[]), None, "nothing changed: no run");
        let doors = [registered(2, 1, 2)];
        vis.area.register_door(DOOR, 1, 2);
        assert!(vis.area.changed, "+0x608 set by the registration");
        assert_eq!(vis.rooms_seen(&[1], &doors), Some(vec![1]));
        assert!(!vis.area.changed);
    }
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

    /// The pair `RoomMask::SetOwn` (0x0067B890) makes: the object's own room (+0x0) and the rooms it counts as in (+0x10),
    /// which start as the own room and are zero for -1 (the exe ORs the own mask into a cleared pair).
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
mod room_mask_tests {
    use super::RoomMask;

    /// A room's bit is its number, across the whole 128; "no room" and numbers past the end are the empty set.
    #[test]
    fn a_room_is_its_own_bit_and_no_room_is_empty() {
        assert_eq!(RoomMask::from_index(0).0, 1);
        assert_eq!(RoomMask::from_index(127).0, 1u128 << 127);
        assert_eq!(RoomMask::from_index(-1), RoomMask::default());
        assert_eq!(RoomMask::from_index(128), RoomMask::default());
        assert_eq!(RoomMask::set_own(5), (RoomMask::from_index(5), RoomMask::from_index(5)));
        assert_eq!(RoomMask::set_own(-1), (RoomMask::default(), RoomMask::default()));
    }

    /// `RoomMask::FromIndex` 0x0067A48C-0x0067A4AC: an index in 0..128 is exactly its own bit of the 128.
    #[test]
    fn from_index_0x0067a440_sets_exactly_the_rooms_bit() {
        for n in [0, 1, 31, 32, 63, 64, 100, 127] {
            let mask = RoomMask::from_index(n);
            assert_eq!(mask.0, 1u128 << n, "room {n}");
            assert_eq!(mask.0.count_ones(), 1, "room {n}");
        }
    }

    /// 0x0067A466/0x0067A4A6: 0..64 in the low half (words 0, 1), 64..128 in the high (words 2, 3).
    #[test]
    fn from_index_0x0067a440_splits_the_halves_at_64() {
        assert_eq!(RoomMask::from_index(63).0 >> 64, 0);
        assert_eq!(RoomMask::from_index(64).0 as u64, 0);
        assert_eq!(RoomMask::from_index(64).0 >> 64, 1);
        assert_eq!(RoomMask::from_index(63).0 & RoomMask::from_index(64).0, 0);
    }

    /// 0x0067A446/0x0067A45A: -1, no room, is the empty mask.
    #[test]
    fn from_index_0x0067a440_no_room_is_empty() {
        assert_eq!(RoomMask::from_index(-1), RoomMask::default());
    }

    /// 0x0067A45C/0x0067A462: 128 and over is the empty mask.
    #[test]
    fn from_index_0x0067a440_past_128_is_empty() {
        assert_eq!(RoomMask::from_index(128), RoomMask::default());
        assert_eq!(RoomMask::from_index(200), RoomMask::default());
        assert_eq!(RoomMask::from_index(i32::MAX), RoomMask::default());
    }

    /// Another negative index passes both tests, but `__allshl` (0x008EA0B0) gives 0 for a count of 64 or more: the layout
    /// chunk's -3 is the empty mask too.
    #[test]
    fn from_index_0x0067a440_other_negatives_are_empty() {
        assert_eq!(RoomMask::from_index(super::LAYOUT_CHUNK), RoomMask::default());
        assert_eq!(RoomMask::from_index(-2), RoomMask::default());
        assert_eq!(RoomMask::from_index(i32::MIN), RoomMask::default());
    }

    /// `RoomMask::SetOwn` 0x0067B8C4-0x0067B8D5: the own mask (+0x0) is `FromIndex` of the index, exactly the room's bit.
    #[test]
    fn set_own_0x0067b890_own_mask_is_the_rooms_bit() {
        for n in [0, 31, 63, 64, 127] {
            let (own, _) = RoomMask::set_own(n);
            assert_eq!(own.0, 1u128 << n, "room {n}");
            assert_eq!(own.0.count_ones(), 1, "room {n}");
        }
    }

    /// 0x0067B8DA-0x0067B8EE: the rooms the object counts as in (+0x10) start as its own room, ORed into a cleared mask.
    #[test]
    fn set_own_0x0067b890_counts_as_in_starts_as_the_own_room() {
        for n in [0, 5, 64, 127] {
            let (own, counts) = RoomMask::set_own(n);
            assert_eq!(counts, own, "room {n}");
            assert_eq!(counts, RoomMask::from_index(n), "room {n}");
        }
    }

    /// 0x0067B8BF/0x0067B8D8: -1, no room, gives an empty pair.
    #[test]
    fn set_own_0x0067b890_no_room_is_an_empty_pair() {
        assert_eq!(RoomMask::set_own(-1), (RoomMask::default(), RoomMask::default()));
    }

    /// 128 and over: `FromIndex` gives nothing (0x0067A45C), and ORing nothing into the cleared +0x10 leaves it empty.
    #[test]
    fn set_own_0x0067b890_past_128_is_an_empty_pair() {
        assert_eq!(RoomMask::set_own(128), (RoomMask::default(), RoomMask::default()));
        assert_eq!(RoomMask::set_own(i32::MAX), (RoomMask::default(), RoomMask::default()));
    }

    /// Only -1 skips the OR (0x0067B8BF), but the layout chunk's -3 takes it with `FromIndex`'s empty mask: both halves
    /// stay empty.
    #[test]
    fn set_own_0x0067b890_the_layout_chunk_is_an_empty_pair() {
        assert_eq!(
            RoomMask::set_own(super::LAYOUT_CHUNK),
            (RoomMask::default(), RoomMask::default())
        );
    }

    /// `RoomMask::Intersects` 0x0067A3C0 ANDs both pairs of words: a shared room in either half of the 128 is an overlap.
    #[test]
    fn a_shared_room_in_either_half_intersects() {
        let seen = RoomMask(RoomMask::from_index(3).0 | RoomMask::from_index(100).0);
        assert!(seen.intersects(RoomMask::from_index(3)));
        assert!(seen.intersects(RoomMask::from_index(100)));
        assert!(RoomMask::from_index(127).intersects(RoomMask::ALL));
    }

    /// Masks with bits set but none in common do not intersect (0x0067A3EC).
    #[test]
    fn masks_sharing_no_room_do_not_intersect() {
        let seen = RoomMask(RoomMask::from_index(0).0 | RoomMask::from_index(64).0);
        assert!(!seen.intersects(RoomMask::from_index(1)));
        assert!(!seen.intersects(RoomMask::from_index(65)));
        assert!(!RoomMask::from_index(63).intersects(RoomMask::from_index(64)));
    }

    /// An empty mask meets nothing, the every-room mask included, on either side.
    #[test]
    fn an_empty_mask_intersects_nothing() {
        assert!(!RoomMask::default().intersects(RoomMask::ALL));
        assert!(!RoomMask::ALL.intersects(RoomMask::default()));
        assert!(!RoomMask::default().intersects(RoomMask::default()));
    }

    /// `CCArea::RoomAt` 0x0067B3C4: an area with no layout answers no room, and an object with no room has no room
    /// darkness to ask in an area with rooms hidden.
    #[test]
    fn room_at_0x0067b3a0_no_layout_is_no_room() {
        let vis = super::RoomVisibility {
            engaged: true,
            ..Default::default()
        };
        assert_eq!(vis.darkness_of_room(None), None);
    }

    /// 0x0067B3BE, the layout's slot +8 (0x005D1E00): the first hit whose room the list holds, though a hit before it is
    /// not one.
    #[test]
    fn room_at_0x0067b3a0_takes_the_first_hit_the_room_list_holds() {
        let known = |room: i32| [4, 5].contains(&room);
        assert_eq!(super::room_from_hits(&[8, 5, 4], Some(&known)), 5);
        assert_eq!(super::room_from_hits(&[4, 5], Some(&known)), 4);
    }

    /// A layout always answers a room: no hit, or none the list holds, is the layout chunk, not none.
    #[test]
    fn room_at_0x0067b3a0_a_miss_is_the_layout_chunk() {
        let known = |room: i32| room == 4;
        assert_eq!(super::room_from_hits(&[], Some(&known)), super::LAYOUT_CHUNK);
        assert_eq!(super::room_from_hits(&[8, 9], Some(&known)), super::LAYOUT_CHUNK);
        assert_eq!(super::room_from_hits(&[], None), super::LAYOUT_CHUNK);
    }

    /// A level with no room list takes its first hit as it is.
    #[test]
    fn room_at_0x0067b3a0_no_room_list_takes_the_first_hit() {
        assert_eq!(super::room_from_hits(&[8, 9], None), 8);
    }

    /// `IAreaLayout::RoomAt` 0x005D1E00: the first hit the room list holds (`GetRoomById` 0x005CFAF0), else the layout chunk
    /// (`GetLayoutChunk` 0x005CA100).
    #[test]
    fn area_layout_room_at_takes_the_first_known_hit_else_the_layout_chunk() {
        let known = |room: i32| [7, 9].contains(&room);
        assert_eq!(
            super::room_from_hits(&[3, 9, 7], Some(&known)),
            9,
            "3 is not in the list: the next hit"
        );
        assert_eq!(super::room_from_hits(&[3], Some(&known)), super::LAYOUT_CHUNK);
        assert_eq!(
            super::room_from_hits(&[], Some(&known)),
            super::LAYOUT_CHUNK,
            "a miss answers the layout chunk, not none"
        );
        // A level with no room list here takes its first hit.
        assert_eq!(super::room_from_hits(&[3, 9], None), 3);
    }
}
