//! The area map's fog of war (issue #19): the explored grid, the mask picture the map movie erases the map with, and
//! the map notes the waypoints carry.
//!
//! As the game keeps it (lib-agent-2's reading, 2026-10-20; `%TEMP%\lib-agent-2-map-fog.md`, GOG's exe, base 0x400000):
//! each area holds a bit grid of 6 m cells over the rectangle of its `_mmi` (the one the map's picture is laid on):
//! `CCArea+0x4F8`, built by 0x007C9890 and 0x007C9580. The cell the main controlled creature stands in is set as it
//! changes (`MarkPosition` 0x007C9D20, from the creature's position update 0x006B5EF0 and as the area becomes the
//! current one 0x0068819A). While the full map is open, every update clears a 256x256 texture named `mapmask` and
//! stamps each set cell into it with `mapvisbrush.dds` (black, MAX blend; 0x007C9C60, `GUIMap::Stamp` 0x0072F040): the
//! movie asks for it as `img://mapmask.dds` and blends the map's picture with it. The grid is saved as SavegameAreaMap
//! (16016), taken on a load only when its size is the grid's own (0x007C9620), and the grids of the areas
//! `LinkAreaMiniMaps` joined are OR-ed in (0x007C9640).

use paragon_core::world::objects::waypoint::Waypoint;

/// A map note's text that names no talk-table string, as the file and the save keep it.
const NO_TEXT: u32 = u32::MAX;

/// A waypoint's map note set on its object, as the load does (`CCWayPoint::Load` 0x007C4520, from 0x007C4522:
/// HasMapNote is stored, and where it is zero the rest is left unread), `waypoint` the object's waypoint part (core's
/// `World::waypoint_mut`). Anything not a waypoint has no map note. The area's note is a talk-table string, which
/// replaces the note's string whole: no text of its own is left.
pub fn set_map_note(waypoint: Option<&mut Waypoint>, note: Option<paragon_assets::MapNote>) {
    let Some(w) = waypoint else { return };
    let map_note = &mut w.map_note;
    map_note.has = note.is_some();
    if let Some(n) = note {
        map_note.enabled = n.enabled;
        map_note.kind = n.kind;
        map_note.text = (n.text != NO_TEXT).then_some(n.text as i32);
        map_note.text_string.clear();
    }
}

/// Converts a saved waypoint's [`paragon_formats::save::SavedMapNote`] to the area's [`paragon_assets::MapNote`], which
/// has the note's string reference and not the text of its own.
pub fn to_area_map_note(note: &paragon_formats::save::SavedMapNote) -> paragon_assets::MapNote {
    paragon_assets::MapNote {
        enabled: note.enabled,
        kind: note.kind as i32,
        text: note.text.unwrap_or(NO_TEXT),
    }
}

/// Sets a waypoint's map note from a save's [`paragon_formats::save::SavedMapNote`]: the flags, the type and the
/// note's string whole, its string reference and the text of its own (`CCWayPoint::Load` 0x007C4520 sets the
/// `LocString` the save's field holds, `CCWayPoint::SetMapNoteLocString` 0x007C39C0, or the plain string of a save
/// without that field as the note's own text, `CCWayPoint::SetMapNoteText` 0x007C3950).
pub fn set_saved_map_note(waypoint: Option<&mut Waypoint>, note: Option<&paragon_formats::save::SavedMapNote>) {
    let Some(w) = waypoint else { return };
    set_map_note(Some(&mut *w), note.map(to_area_map_note));
    if let Some(n) = note {
        w.map_note.text_string.clone_from(&n.text_string);
    }
}

/// A waypoint's map note as its object holds it (SetMapPinState having changed the enabled state); none for one without
/// a note and for anything not a waypoint (`waypoint` its waypoint part, core's `World::waypoint`).
pub fn map_note_of(waypoint: Option<&Waypoint>) -> Option<paragon_assets::MapNote> {
    let n = &waypoint?.map_note;
    n.has.then(|| paragon_assets::MapNote {
        enabled: n.enabled,
        kind: n.kind,
        text: n.text.map_or(NO_TEXT, |t| t as u32),
    })
}

/// A waypoint's map note as a save keeps it (`CCWayPoint::SaveToStruct` 0x007C3C30): the note's string whole, its
/// string reference and the text of its own.
pub fn saved_map_note_of(waypoint: Option<&Waypoint>) -> Option<paragon_formats::save::SavedMapNote> {
    let n = &waypoint?.map_note;
    n.has.then(|| paragon_formats::save::SavedMapNote {
        enabled: n.enabled,
        kind: n.kind as u32,
        text: n.text.map(|t| t as u32).filter(|&sr| sr != NO_TEXT),
        text_string: n.text_string.clone(),
    })
}
