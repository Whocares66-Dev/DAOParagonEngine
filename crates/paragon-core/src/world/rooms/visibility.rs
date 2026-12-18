use std::collections::{HashMap, HashSet};

use super::RoomSeen::{InView, NeverSeen, SeenBefore};
use super::{AreaRooms, DARK_HIDDEN, Door, LAYOUT_CHUNK, RoomGraph, RoomSeen, SineFade, pair_blocked, rooms_in_view};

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
    /// physics-scene ray (mask 0x20) from above the place, the first hit that carries a room the area holds, else no room indoors or the
    /// layout chunk outdoors (`GetLayoutChunk` 0x005CA100, [`LAYOUT_CHUNK`], the app's `Ground::room_at`), whose darkness is the
    /// `CExteriorChunk`'s own slot +0x6C: `Stub::ReturnZeroFloat` (0x0083A430, vtable 0x00AFFEF4), 0 always. Rooms are
    /// hidden here only while `engaged`: an area that is not (outdoors, or no party in a room) has its objects in view,
    /// and each has a room at darkness 0 there.
    pub fn darkness_of_room(&self, room: impl FnOnce() -> Option<i32>) -> Option<f32> {
        if self.engaged {
            room().map(|r| if r == LAYOUT_CHUNK { 0.0 } else { self.dark_of(r) })
        } else {
            Some(0.0)
        }
    }

    /// Part of `CCArea::SuspendForCutscene`: SuspendForCutscene's rooms (0x0067C980): each in view with no darkness,
    /// nothing hidden, and the area's +0x608 set, so the update after the cut works the rooms out again.
    pub fn suspend_rooms_for_cutscene(&mut self, area: &mut AreaRooms) {
        for &room in self.sees.keys() {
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
            area.party_rooms.clear();
            area.party_rooms.extend_from_slice(party);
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
            let immediate = self.first || loading;
            for &room in self.sees.keys() {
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
                    .start_darkness_fade(state, immediate);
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
