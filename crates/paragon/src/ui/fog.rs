//! The area map's fog of war (issue #19): the explored grid, the mask picture the map movie erases the map with, and the
//! map notes the waypoints carry.
//!
//! As the game keeps it (lib-agent-2's reading, 2026-10-20; `%TEMP%\lib-agent-2-map-fog.md`, GOG's exe, base 0x400000):
//! each area holds a bit grid of 6 m cells over the rectangle of its `_mmi` (the one the map's picture is laid on): `CCArea+0x4F8`,
//! built by 0x007C9890 and 0x007C9580. The cell the main controlled creature stands in is set as it changes
//! (`MarkPosition` 0x007C9D20, from the creature's position update 0x006B5EF0 and as the area becomes the current one
//! 0x0068819A). While the full map is open, every update clears a 256x256 texture named `mapmask` and stamps each set
//! cell into it with `mapvisbrush.dds` (black, MAX blend; 0x007C9C60, `GUIMap::Stamp` 0x0072F040): the movie asks for it as
//! `img://mapmask.dds` and blends the map's picture with it. The grid is saved as SavegameAreaMap (16016), taken on a load only
//! when its size is the grid's own (0x007C9620), and the grids of the areas `LinkAreaMiniMaps` joined are OR-ed in (0x007C9640).

use paragon_core::world::state::object::Object;

/// A waypoint's map note set on its object, as the load does (`CCWayPoint::Load` 0x007C4520, from 0x007C4522: HasMapNote zero leaves the rest unread).
pub fn set_map_note(o: &mut Object, note: Option<daolib_sys::MapNote>) {
    match note {
        Some(n) => {
            o.state.insert("has_map_note", 1);
            o.state.insert("map_note_enabled", n.enabled.into());
            o.state.insert("map_note_type", n.kind);
            o.state.insert("map_note_text", n.text as i32);
        }
        None => {
            for key in ["has_map_note", "map_note_enabled", "map_note_type", "map_note_text"] {
                o.state.remove(key);
            }
        }
    }
}

/// A waypoint's map note as its object holds it (SetMapPinState having changed the enabled state).
pub fn map_note_of(o: &Object) -> Option<daolib_sys::MapNote> {
    (o.state.get("has_map_note").copied().unwrap_or(0) != 0).then(|| daolib_sys::MapNote {
        enabled: o.state.get("map_note_enabled").copied().unwrap_or(0) != 0,
        kind: o.state.get("map_note_type").copied().unwrap_or(0),
        text: o.state.get("map_note_text").copied().map_or(u32::MAX, |t| t as u32),
    })
}
