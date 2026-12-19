//! The world map's saved state (`WRLD`, the campaign's 16780), read by `WorldMap::ReadFromSave` (0x00701250): the
//! primary and secondary maps, the GUI status, the last pin clicked, and each map (`MAPO`, 16783) with the party's pin,
//! its route and its pins' states (`MapLocation::LoadFromSave` 0x007F7090). A map or pin whose tag matches none of the
//! game's is dropped by the engine, not here. Missing history fields leave the pin's existing values intact.

use super::fields;
use super::labels as l;
use crate::gff4::Struct;
use crate::plot::LocalisedString;

/// A map's own saved state: its tag, where the party is on it and the route being travelled.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedMap {
    /// ObjectID (23) of this map.
    pub id: Option<u32>,
    pub pins: Vec<SavedPin>,
    /// SavegameWorldmapMapTag (16784).
    pub tag: String,
    /// SavegameWorldmapMapPlayerLoc (16785): the area string of the player's pin, which the loader (0x007C5D60)
    /// matches to the first pin of that area; empty for none.
    pub player_area: String,
    /// The route's points before a random encounter and after it (16796, 16797; the map's +0xFC and +0x118), each
    /// point's x and y (16794, 16795).
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// One MAPL record. A tag can occur more than once. Keep the fields with
/// their pin until MapObject::LoadFromSave matches it against the installed map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedPin {
    pub id: Option<u32>,
    pub tag: String,
    pub status: i32,
    pub last_state: Option<i32>,
    pub recently_activated: bool,
    pub activated_once: Option<bool>,
    pub name: Option<LocalisedString>,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedWorldMap {
    pub primary: String,
    pub secondary: String,
    pub gui_status: i32,
    pub last_clicked_pin: u32,
    pub maps: Vec<SavedMap>,
}

/// A pin's flash value that is on (`MapLocation::LoadFromSave` 0x007F7090 compares it with 1).
const FLASH_ON: i32 = 1;

fn path(s: &Struct<'_>, label: u32) -> Vec<(f32, f32)> {
    s.structs(label)
        .iter()
        .map(|p| {
            (
                fields::float(p, l::WORLDMAP_TRAVEL_POINT_POS_X).unwrap_or(0.0),
                fields::float(p, l::WORLDMAP_TRAVEL_POINT_POS_Y).unwrap_or(0.0),
            )
        })
        .collect()
}

// A missing ObjectID or -1 asks for a new id. Also ignore zero from a blank scalar.
fn object_id(s: &Struct<'_>) -> Option<u32> {
    fields::dword(s, l::OBJECT_ID).filter(|&id| id != 0 && id != super::NO_OBJECT)
}

fn read_pin(p: &Struct<'_>) -> SavedPin {
    SavedPin {
        id: object_id(p),
        tag: fields::text(p, l::WORLDMAP_MAP_PIN_TAG).unwrap_or_default(),
        status: fields::sbyte(p, l::WORLDMAP_MAP_PIN_STATE).unwrap_or(0),
        last_state: fields::sbyte(p, l::WORLDMAP_MAP_PIN_LAST_STATE),
        recently_activated: fields::sbyte(p, l::WORLDMAP_MAP_PIN_RECENTLY_ACTIVATED) == Some(FLASH_ON),
        activated_once: fields::sbyte(p, l::WORLDMAP_MAP_PIN_ACTIVATED_PREVIOUSLY).map(|v| v != 0),
        name: LocalisedString::of(p, l::WORLDMAP_MAP_PIN_NAME)
            .filter(|name| name.strref != super::NO_STRREF || !name.text.is_empty()),
    }
}

pub(super) fn read(s: &Struct<'_>) -> SavedWorldMap {
    SavedWorldMap {
        primary: fields::text(s, l::WORLDMAP_PRIMARY_MAP).unwrap_or_default(),
        secondary: fields::text(s, l::WORLDMAP_SECONDARY_MAP).unwrap_or_default(),
        gui_status: fields::int(s, l::WORLDMAP_GUI_STATUS).unwrap_or(0),
        last_clicked_pin: fields::dword(s, l::WORLDMAP_LAST_PIN_CLICKED).unwrap_or(0),
        maps: s
            .structs(l::WORLDMAP_MAP_LIST)
            .iter()
            .map(|m| SavedMap {
                id: object_id(m),
                tag: fields::text(m, l::WORLDMAP_MAP_TAG).unwrap_or_default(),
                pins: m.structs(l::WORLDMAP_MAP_PIN_LIST).iter().map(read_pin).collect(),
                player_area: fields::text(m, l::WORLDMAP_MAP_PLAYER_LOC).unwrap_or_default(),
                before: path(m, l::WORLDMAP_MAP_TRAVEL_PATH_BEFORE),
                after: path(m, l::WORLDMAP_MAP_TRAVEL_PATH_AFTER),
            })
            .collect(),
    }
}
