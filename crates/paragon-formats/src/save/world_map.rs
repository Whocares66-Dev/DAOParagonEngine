//! The world map's saved state (`WRLD`, the campaign's 16780), read by `WorldMap::ReadFromSave` (0x00701250): the
//! primary and secondary maps, the GUI status, the last pin clicked, and each map (`MAPO`, 16783) with the party's pin,
//! its route and its pins' states (`MapLocation::LoadFromSave` 0x007F7090). A map or pin whose tag matches none of the
//! game's is dropped by the engine, not here. A value the struct lacks is 0 or empty, the loader's own default.

use super::fields;
use super::labels as l;
use crate::gff4::Struct;

/// A map's own saved state: its tag, where the party is on it and the route being travelled.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedWorldMapMap {
    /// SavegameWorldmapMapTag (16784).
    pub tag: String,
    /// SavegameWorldmapMapPlayerLoc (16785): the area string of the player's pin, which the loader (0x007C5D60)
    /// matches to the first pin of that area; empty for none.
    pub player: String,
    /// The route's points before a random encounter and after it (16796, 16797; the map's +0xFC and +0x118), each
    /// point's x and y (16794, 16795).
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// The world map's fields of the campaign, as [`super::campaign::SavedCampaign`] holds them.
#[derive(Default)]
pub(super) struct WorldMap {
    pub primary: String,
    pub secondary: String,
    pub gui: i32,
    pub last_pin: u32,
    pub maps: Vec<SavedWorldMapMap>,
    /// Every pin by map tag and pin tag, with its state (16788).
    pub pins: Vec<(String, String, i32)>,
    /// The pins whose "activated once" flag (16792) is not 0.
    pub activated: Vec<(String, String)>,
    /// The pins whose flash (16789) is 1.
    pub flashing: Vec<(String, String)>,
    /// The pins whose name (16798) has text of its own, with its string reference.
    pub names: Vec<(String, String, u32)>,
    /// The pins whose LastState (16793) is not 0, with the value.
    pub last_states: Vec<(String, String, i32)>,
}

/// A pin's flash value that is on (`MapLocation::LoadFromSave` 0x007F7090 compares it with 1).
const FLASH_ON: i32 = 1;

fn path(s: &Struct<'_>, label: u32) -> Vec<(f32, f32)> {
    s.structs(label)
        .iter()
        .map(|p| {
            (
                fields::float(p, l::WM_POS_X).unwrap_or(0.0),
                fields::float(p, l::WM_POS_Y).unwrap_or(0.0),
            )
        })
        .collect()
}

pub(super) fn read(s: &Struct<'_>) -> WorldMap {
    let mut out = WorldMap {
        primary: fields::text(s, l::WM_PRIMARY).unwrap_or_default(),
        secondary: fields::text(s, l::WM_SECONDARY).unwrap_or_default(),
        gui: fields::int(s, l::WM_GUI).unwrap_or(0),
        last_pin: fields::dword(s, l::WM_LAST_PIN).unwrap_or(0),
        ..WorldMap::default()
    };
    for m in s.structs(l::WM_MAPS) {
        let tag = fields::text(&m, l::WM_TAG).unwrap_or_default();
        for p in m.structs(l::WM_PINS) {
            let pin = fields::text(&p, l::WM_PIN_TAG).unwrap_or_default();
            let at = || (tag.clone(), pin.clone());
            let state = fields::sbyte(&p, l::WM_PIN_STATE).unwrap_or(0);
            out.pins.push((tag.clone(), pin.clone(), state));
            if fields::sbyte(&p, l::WM_PIN_PREVIOUS).unwrap_or(0) != 0 {
                out.activated.push(at());
            }
            if fields::sbyte(&p, l::WM_PIN_RECENT).unwrap_or(0) == FLASH_ON {
                out.flashing.push(at());
            }
            if let Some(name) = p.tlk(l::WM_PIN_NAME)
                && p.tlk_text(l::WM_PIN_NAME).is_some_and(|t| !t.is_empty())
            {
                out.names.push((tag.clone(), pin.clone(), name.strref));
            }
            let last = fields::sbyte(&p, l::WM_PIN_LAST).unwrap_or(0);
            if last != 0 {
                out.last_states.push((tag.clone(), pin.clone(), last));
            }
        }
        out.maps.push(SavedWorldMapMap {
            player: fields::text(&m, l::WM_PLAYER_LOC).unwrap_or_default(),
            before: path(&m, l::WM_PATH_BEFORE),
            after: path(&m, l::WM_PATH_AFTER),
            tag,
        });
    }
    out
}
