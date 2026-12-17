//! World map journey events raised to the module: `EVENT_TYPE_WORLD_MAP_CLOSED` (75), `EVENT_TYPE_BEGIN_TRAVEL` (91),
//! `EVENT_TYPE_WORLDMAP_PRETRANSITION` (92), and `EVENT_TYPE_WORLDMAP_POSTTRANSITION` (103).

use crate::game::data_arrays::{Int, Object, Text};
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;

/// `EVENT_TYPE_WORLD_MAP_CLOSED`.
pub const CLOSED: i32 = 75;
/// `EVENT_TYPE_BEGIN_TRAVEL`.
pub const BEGIN_TRAVEL: i32 = 91;
/// `EVENT_TYPE_WORLDMAP_PRETRANSITION`.
pub const PRE_TRANSITION: i32 = 92;
/// `EVENT_TYPE_WORLDMAP_POSTTRANSITION`.
pub const POST_TRANSITION: i32 = 103;

/// `CLOSED` int 0: close reason (1 = travel closed map, 0 = cancel).
pub const CLOSE_KIND: Int = Int::at(0);
/// `BEGIN_TRAVEL` string 0: starting pin's area tag.
pub const FROM_AREA: Text = Text::at(0);
/// `BEGIN_TRAVEL` string 1: destination pin's area tag.
pub const TO_AREA: Text = Text::at(1);
/// `BEGIN_TRAVEL` string 2: destination pin's waypoint tag.
pub const TO_WAYPOINT: Text = Text::at(2);
/// `BEGIN_TRAVEL` int 0: starting pin's terrain type.
pub const FROM_TERRAIN: Int = Int::at(0);
/// `BEGIN_TRAVEL` int 1: destination pin's terrain type.
pub const TO_TERRAIN: Int = Int::at(1);
/// `BEGIN_TRAVEL` int 2: destination map kind.
pub const MAP_KIND: Int = Int::at(2);
/// `BEGIN_TRAVEL` object 0: starting pin object id, or `OBJECT_INVALID`.
pub const FROM_PIN: Object = Object::at(0);

/// Arguments for [`begin_travel`].
pub struct BeginTravelArgs {
    pub module: u32,
    pub from_area: String,
    pub to_area: String,
    pub to_waypoint: String,
    pub from_terrain: i32,
    pub to_terrain: i32,
    pub map_kind: i32,
    pub from_pin: u32,
}

/// `WorldMap::RaiseBeginTravelEvent` (0x007006F0): creator invalid, target the module, strings/ints/object of start
/// and destination pins.
pub fn begin_travel(args: BeginTravelArgs) -> EventData {
    let mut e = EventData::new(BEGIN_TRAVEL);
    e.creator = OBJECT_INVALID;
    e.target = args.module;
    e.data.set(FROM_AREA, args.from_area);
    e.data.set(TO_AREA, args.to_area);
    e.data.set(TO_WAYPOINT, args.to_waypoint);
    e.data.set(FROM_TERRAIN, args.from_terrain);
    e.data.set(TO_TERRAIN, args.to_terrain);
    e.data.set(MAP_KIND, args.map_kind);
    e.data.set(FROM_PIN, args.from_pin);
    e
}

/// `WorldMap::RaisePreTransitionEvent` (0x00700830): creator invalid, target the module, no slots.
pub fn pre_transition(module: u32) -> EventData {
    let mut e = EventData::new(PRE_TRANSITION);
    e.creator = OBJECT_INVALID;
    e.target = module;
    e
}

/// `WorldMap::RaisePostTransitionEvent` (0x007008D0): creator invalid, target the module, no slots.
pub fn post_transition(module: u32) -> EventData {
    let mut e = EventData::new(POST_TRANSITION);
    e.target = module;
    e
}

/// `WorldMap::HandleMessage_WorldMapClosedMessage` (0x00700610): creator the module, the target left invalid
/// (`CScriptEvent::CScriptEvent` 0x0069BAC0; the module is `DeliverNow`'s recipient), int 0 `kind`.
pub fn closed(module: u32, kind: i32) -> EventData {
    let mut e = EventData::new(CLOSED);
    e.creator = module;
    e.data.set(CLOSE_KIND, kind);
    e
}
