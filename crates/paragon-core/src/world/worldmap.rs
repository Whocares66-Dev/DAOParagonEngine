//! The world map: the module's record of where the party can travel, and the journey from a pin's click to the map's
//! close.
//!
//! The record is the engine's `WorldMap` (one on the module, `CCModule` +0x48C), its maps (`MapObject`, one a `.map`
//! resource) and each map's pins (`MapLocation`). A map is an object of type 19 and a pin one of type 17, so a script
//! finds them by tag and holds them by id. The record says which maps exist, which is shown (the primary) and which the
//! movie can swap to (the secondary), each pin's status, which pin the party is at on each map, what the interface may
//! do with the map (the GUI status), and where a journey stands. The movie (`worldmap.gfx`) draws the record, takes the
//! click and times the route's animation; the module's script decides whether a journey meets a random encounter and
//! where it arrives. Nothing here runs per frame.
//!
//! What happens, and which file holds it:
//! 1. The maps come to exist with the module ([`maps`]): every `.map` resource is made a map, an add-in's map is merged
//!    into the one it names as its parent, and each map and pin is made an object found by its tag.
//! 2. Which map is shown and where the party is ([`shown`]): the scripts set the primary and secondary maps, each set
//!    and every area load putting each shown map's player pin at the pin of the current area.
//! 3. A pin's status ([`pins`]): the scripts set it; the first activation flashes the pin, and the status before the
//!    last change is kept for the Fade map's movie.
//! 4. A journey ([`journey`], the one owner of its flow): the click raises BEGIN_TRAVEL to the module, whose script
//!    starts the travel; the route is found along the map's trails and cut at a random encounter ([`route`]); the
//!    movie's pre-transition makes the area transition (to the encounter) or raises PRETRANSITION (to the destination);
//!    each area load made while travelling raises POSTTRANSITION; the map's close ends the journey with
//!    WORLD_MAP_CLOSED. While the leg's area loads, the load waits on the movie's animation ([`load_hold`]).
//! 5. A save keeps the record but the journey's state ([`saved`]).
//!
//! In the exe: `WorldMap` (constructor 0x00701F70), `MapObject` (0x007C89F0), `MapLocation` (0x007F7AE0),
//! `MapLocationConnection`, `MapTrail`, `MapTravelPoint` and `MapPathSearch` (0x007C70B0). The trail graph's
//! connections (`MapLocation` +0x1BC, made by `MapObject::ResolveRouteConnections` 0x007C5FF0) are not stored: the
//! route's search ([`route`]) makes them from the trails each time, in the same order.

pub mod journey;
pub mod load_hold;
pub mod maps;
pub mod pins;
pub mod route;
pub mod saved;
pub mod shown;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use crate::world::state::object::TlkString;
use crate::world::worldmap::maps::{PinDef, TrailDef};

/// A string id no entry has: a pin's name or tooltip its file does not give.
pub const NO_STRING: u32 = u32::MAX;

/// A pin's status, script.ldf's `WM_LOCATION_*`: 1 not active, 2 active, 3 greyed out, 4 unlockable, 5 completed, 6
/// destroyed. The engine tests only for active (`MapLocation::SetStatus` 0x0066DA00); the other values are the scripts'
/// and the movie's. A script may set any number, and a save keeps the status as a byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PinStatus(pub i32);

impl PinStatus {
    pub const NOT_ACTIVE: Self = Self(1);
    pub const ACTIVE: Self = Self(2);
}

/// One world map (`MapObject`, 0x17C bytes): a picture, its pins, its trails, the pin the party is at, and the route
/// being travelled.
#[derive(Clone, Debug, Default)]
pub struct Map {
    /// Its resource's name (+0x150, `wide_open_world.map`): which map is the Fade map is decided by it, not by the tag.
    resource: String,
    /// `Tag` (+0xA8): how a save and `FindMapByName` know the map.
    tag: String,
    /// `Type` (+0x70): its row of `worldmaps` (table 171), which names its picture; BEGIN_TRAVEL's third integer.
    kind: i32,
    /// `Locations` (+0xD0): its pins in the file's order, an add-in's after the map's own. A click names a pin by its
    /// index here.
    pins: Vec<u32>,
    /// The trails between its pins (+0xEC), from the file; the graph a route is found along.
    trails: Vec<TrailDef>,
    /// `PlayerLocation` (+0x16C): the pin the party is at, none until one is set.
    player: Option<u32>,
    /// The route being travelled (`TravelPathBeforeRandomEncounter` +0xFC and `TravelPathAfterRandomEncounter` +0x118):
    /// its points up to a random encounter, the last of them the encounter's, and the points after it (all of them on a
    /// journey with no encounter). The movie animates them.
    before: Vec<(f32, f32)>,
    after: Vec<(f32, f32)>,
}

impl Map {
    pub fn resource(&self) -> &str {
        &self.resource
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn kind(&self) -> i32 {
        self.kind
    }

    pub fn pins(&self) -> &[u32] {
        &self.pins
    }

    pub fn player(&self) -> Option<u32> {
        self.player
    }

    /// The route's points up to the random encounter.
    pub fn route_before_encounter(&self) -> &[(f32, f32)] {
        &self.before
    }

    /// The route's points after the random encounter, or the whole route.
    pub fn route_after_encounter(&self) -> &[(f32, f32)] {
        &self.after
    }
}

/// A pin (`MapLocation`, 0x1CC bytes): where it is on the picture, what it is called, which area it leads to, and its
/// status.
#[derive(Clone, Debug)]
pub struct Pin {
    /// The map that holds it (+0x70): the parent's after an add-in's map is merged.
    map: u32,
    /// What the file gives it: place, tag, area, waypoint, terrain, picture, tooltip.
    def: PinDef,
    /// `State` (+0x88).
    status: PinStatus,
    /// `LastState` (+0x98): the status before the last change, the file's status until one. The Fade map's movie reads
    /// it to animate what changed since, and writes it back.
    last_state: PinStatus,
    /// `RecentlyActivated` (+0x1A8): the movie's flash, set by the first activation.
    recently_activated: bool,
    /// +0x1B8: the pin has been made active once, and never flashes again.
    activated_once: bool,
    /// `Name` (+0xC8): the pin's LocString, replaced by a save or `SetWorldMapLocationLocName`.
    name: TlkString,
}

impl Pin {
    /// A pin as its map's file makes it (`MapLocation::LoadFromResource` 0x007F6CE0): its status the file's, and the
    /// status before the last change the same (the copy of `State` into `LastState` at 0x007F6D61).
    fn new(map: u32, def: PinDef) -> Self {
        let status = PinStatus(def.state);
        Self {
            map,
            status,
            last_state: status,
            recently_activated: false,
            activated_once: false,
            name: TlkString {
                strref: (def.name != NO_STRING).then_some(def.name as i32),
                text: None,
            },
            def,
        }
    }

    pub fn map(&self) -> u32 {
        self.map
    }

    pub fn tag(&self) -> &str {
        &self.def.tag
    }

    /// `AreaTag` (+0x158): the area the pin leads to, matched with the current area's tag.
    pub fn area(&self) -> &str {
        &self.def.area
    }

    /// `WaypointOverride` (+0x180): the waypoint to arrive at, empty for the scripts' own table.
    pub fn waypoint(&self) -> &str {
        &self.def.waypoint
    }

    /// +0x84, the scripts' terrain: BEGIN_TRAVEL's first two integers.
    pub fn terrain(&self) -> i32 {
        self.def.terrain
    }

    /// `Type` (+0x74): the movie's picture of the pin.
    pub fn icon(&self) -> i32 {
        self.def.icon
    }

    /// `X`, `Y` (+0xA8, +0xB8): its place on the picture.
    pub fn place(&self) -> (i32, i32) {
        (self.def.x, self.def.y)
    }

    pub fn tooltip(&self) -> u32 {
        self.def.tooltip
    }

    pub fn name(&self) -> u32 {
        self.name.strref.map_or(NO_STRING, |id| id as u32)
    }

    pub fn display_name(&self, text: &dyn Fn(u32) -> String) -> String {
        self.name.get_text(|id| Some(text(id)))
    }

    pub fn status(&self) -> PinStatus {
        self.status
    }

    pub fn last_state(&self) -> PinStatus {
        self.last_state
    }

    pub fn recently_activated(&self) -> bool {
        self.recently_activated
    }

    pub fn activated_once(&self) -> bool {
        self.activated_once
    }
}

/// The module's world map (`WorldMap`, 0x104 bytes): its maps and pins by object id, which are shown, the GUI status
/// and the journey.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct WorldMap {
    /// Resource order (`WorldMap` +0x58) survives a load even if saved ids have a different order.
    map_order: Vec<u32>,
    maps: BTreeMap<u32, Map>,
    pins: BTreeMap<u32, Pin>,
    /// `PrimaryMap` (+0x68): the map shown and travelled on.
    primary: Option<u32>,
    /// `SecondaryMap` (+0x78): the map the movie's toggle swaps to.
    secondary: Option<u32>,
    /// `GUIStatus` (+0x98), `WM_GUI_STATUS_*`: 0 no use (the map does not open), 1 read only, 2 use. A script stores
    /// any number; only 0 is tested by the engine (0x0060B260), the rest by the movie.
    gui_status: i32,
    /// `LastClickedPinIndex` (+0xB8): the journey's destination, an index into the primary map's pins, which the movie
    /// writes at the click and a save keeps.
    last_clicked_pin: u32,
    /// The screen asked up by `OpenPrimaryWorldMap` or `StartTravelling` (their `SetFullScreenGUIMessage("WorldMap")`),
    /// down by `ClosePrimaryWorldMap`: the host shows the movie while it is set.
    screen_asked: bool,
    /// Each ask and each take-down of the screen, in order, until the host carries it out (true up, false down): the
    /// exe sends its message at every call (`OpenPrimaryWorldMap` 0x006FFF40's `SetFullScreenGUIMessage("WorldMap")`,
    /// `ClosePrimaryWorldMap` 0x006FFFF0), so a second ask after the player closed the map shows it again. A load's
    /// world map has none of the game before's.
    screen_requests: std::collections::VecDeque<bool>,
    journey: journey::Journey,
    load_hold: load_hold::LoadHold,
}

impl crate::world::World {
    /// The module's world map ([`WorldMap`]), a resource of the rules' world: its maps and pins, which are shown, and
    /// the journey.
    pub fn world_map(&self) -> &WorldMap {
        self.ecs().resource::<WorldMap>()
    }

    /// [`Self::world_map`], to change it.
    pub fn world_map_mut(&mut self) -> &mut WorldMap {
        self.ecs_mut().resource_mut::<WorldMap>().into_inner()
    }
}

impl WorldMap {
    pub fn map(&self, id: u32) -> Option<&Map> {
        self.maps.get(&id)
    }

    pub fn pin(&self, id: u32) -> Option<&Pin> {
        self.pins.get(&id)
    }

    /// Every map with its id, in the order they were made.
    pub fn maps(&self) -> impl Iterator<Item = (u32, &Map)> {
        self.map_order.iter().map(|&id| (id, &self.maps[&id]))
    }

    /// A map's pins with their ids, in the map's order.
    pub fn pins_of(&self, map: u32) -> impl Iterator<Item = (u32, &Pin)> {
        self.maps
            .get(&map)
            .into_iter()
            .flat_map(|m| m.pins.iter())
            .filter_map(|id| self.pins.get(id).map(|p| (*id, p)))
    }

    /// The primary map's id and record.
    pub fn primary(&self) -> Option<(u32, &Map)> {
        let id = self.primary?;
        self.maps.get(&id).map(|m| (id, m))
    }

    /// The secondary map's id and record.
    pub fn secondary(&self) -> Option<(u32, &Map)> {
        let id = self.secondary?;
        self.maps.get(&id).map(|m| (id, m))
    }

    pub fn gui_status(&self) -> i32 {
        self.gui_status
    }

    pub fn last_clicked_pin(&self) -> u32 {
        self.last_clicked_pin
    }

    /// Sets `LastClickedPinIndex` (`WorldMap` +0xB8, unsigned), written by `worldmap.gfx`, `fademap.gfx`, and `map.gfx`.
    pub fn set_last_clicked_pin(&mut self, index: u32) {
        self.last_clicked_pin = index;
    }

    /// Whether a script or a journey has asked for the world map's screen.
    pub fn screen_asked(&self) -> bool {
        self.screen_asked
    }

    /// The first ask (true) or take-down (false) of the screen the host has not carried out yet.
    pub fn screen_request(&self) -> Option<bool> {
        self.screen_requests.front().copied()
    }

    /// The first request carried out.
    pub fn take_screen_request(&mut self) -> Option<bool> {
        self.screen_requests.pop_front()
    }

    /// The map of a tag (`WorldMap::FindMapByName` 0x00700EB0): the first whose tag equals it exactly.
    pub fn map_tagged(&self, tag: &str) -> Option<u32> {
        self.maps().find(|(_, m)| m.tag == tag).map(|(id, _)| id)
    }

    /// The pin of a tag on a map (`MapObject::FindPinByTag` 0x007C6110): its walk does not stop at a match, so of two
    /// pins with the tag it is the last.
    pub fn pin_tagged(&self, map: u32, tag: &str) -> Option<u32> {
        self.maps
            .get(&map)?
            .pins
            .iter()
            .rev()
            .copied()
            .find(|id| self.pins.get(id).is_some_and(|p| p.def.tag == tag))
    }

    /// A map's `PlayerLocation.AreaTag` as the movie reads it: the player pin's area, which is the area a pin last
    /// named, not the area the party is in (an interior no pin names keeps the exterior's pin, whose area the click
    /// then sends as the journey's start). Empty with no player pin.
    pub fn player_area(&self, map: &Map) -> &str {
        map.player.and_then(|p| self.pins.get(&p)).map_or("", |p| p.area())
    }

    /// The first pin of a map whose area is `area`, compared exactly, case and all
    /// (`MapObject::SetPlayerLocationByArea` 0x007C5D60 and `FindPinByString` 0x007C5E30, the wide-string `==`).
    fn first_pin_of_area(&self, map: u32, area: &str) -> Option<u32> {
        self.pins_of(map).find(|(_, p)| p.def.area == area).map(|(id, _)| id)
    }
}
