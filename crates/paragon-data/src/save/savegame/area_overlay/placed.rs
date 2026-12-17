//! Placed creatures, placeables, stores, and waypoints restored from area records.

use crate::save::area::{Area, Placed};
use crate::save::savegame::{SavedObject, saved_objects::turn_of};
use glam::{Quat, Vec3};
use paragon_core::world::area::template_name;
use paragon_core::world::area_index::CreatureSelection;
use paragon_formats::save::{SavedArea, SavedWaypoint};

const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const LOADER_IMPORTANCE: i32 = -1;

pub(super) fn overlay_placed(area: &mut Area, saved: &SavedArea, sel: CreatureSelection) {
    // Keep saved creatures in order, then add the file's at the current detail.
    let saved_creatures = saved
        .creatures
        .iter()
        .filter(|c| sel.keeps_saved(Some(c.importance.unwrap_or(LOADER_IMPORTANCE))))
        .map(|c| {
            let template = c.template.as_deref().unwrap_or("");
            let tag = c.tag.as_deref().unwrap_or("");
            Placed {
                importance: Some(c.importance.unwrap_or(LOADER_IMPORTANCE)),
                ..placed_of(
                    template_name(template).to_owned(),
                    restored_tag(template, tag),
                    c.position.unwrap_or_default(),
                    turn_of(c.orientation.unwrap_or(IDENTITY)),
                    c.active.unwrap_or(false),
                    SavedObject::Creature(Box::new(c.clone())),
                )
            }
        });
    let file_creatures = std::mem::take(&mut area.creatures);
    area.creatures = saved_creatures
        .chain(file_creatures.into_iter().filter(|c| sel.makes_from_file(c.importance)))
        .collect();

    area.placeables = saved
        .placeables
        .iter()
        .map(|p| {
            let template = p.template.as_deref().unwrap_or("");
            let tag = p.tag.as_deref().unwrap_or("");
            let pos = p.position.unwrap_or_default();
            Placed {
                state: p.state.unwrap_or(0).max(0),
                // A save keeps no RoomIDs: the file's placeable at its X and Y gives them (core's `saved_placeable_rooms`).
                rooms: paragon_core::world::area::saved_placeable_rooms(
                    paragon_core::math::Vec2::new(pos[0], pos[1]),
                    area.placeables
                        .iter()
                        .map(|f| (paragon_core::math::Vec2::new(f.at.x, f.at.y), f.rooms)),
                ),
                // Its InteractRadius as saved (`CCObject::LoadFromStruct` 0x00698ED0 reads 0x3F86 where the record has it,
                // 0x006993D5), over its template's as the area's instances are.
                fields: paragon_assets::InstanceFields {
                    interact_radius: p.interaction_radius,
                    ..Default::default()
                },
                ..placed_of(
                    template_name(template).to_owned(),
                    restored_tag(template, tag),
                    pos,
                    turn_of(p.orientation.unwrap_or(IDENTITY)),
                    p.active.unwrap_or(false),
                    SavedObject::Placeable(Box::new(p.clone())),
                )
            }
        })
        .collect();
    // The stores as saved (the area's load takes the save's list, 0x0067AC00), each built from its template and then
    // given what the save kept; a tag the save wrote "" is the template's resref. A save has no Active for a store: the
    // file's store of that template gives it. A save of Paragon's from before #154 kept a count, read as none: the
    // file's stay, as their templates have them.
    if saved.whole || !saved.stores.is_empty() {
        area.stores = saved
            .stores
            .iter()
            .map(|s| {
                let template = s.template.as_deref().unwrap_or("");
                let tag = s.tag.as_deref().unwrap_or("");
                let file = area.stores.iter().find(|f| f.template.eq_ignore_ascii_case(template));
                placed_of(
                    template.to_owned(),
                    restored_tag(template, tag),
                    s.position.unwrap_or_default(),
                    Quat::IDENTITY,
                    file.is_none_or(|f| f.active),
                    SavedObject::Store(Box::new(s.clone())),
                )
            })
            .collect();
    }
    // The waypoints (0x0067DE40): the save's, each with its map note (`CCWayPoint::Load` 0x007C4520). 0x0067DE9C `JZ
    // 0x0067df9a` (no struct) and 0x0067DEC7 `JZ 0x0067df9a` (no field 16015) are the only ways to the .are's
    // WaypointList; the save's branch ends at 0x0067DF95 `JMP 0x0067e0aa`. Paragon's saves have kept every waypoint of
    // the area since their first (b7af59b8, capture.rs `area_of`).
    area.waypoints = saved.waypoints.iter().map(saved_waypoint).collect();
}

// Use the original resref as the default tag, even when the placement strips its extension.
fn restored_tag(template: &str, tag: &str) -> String {
    if tag.is_empty() { template } else { tag }.to_owned()
}

/// A placed object of a save's, with nothing of the file's: no VarTable of its own (the save's variables go over its
/// template's, `apply_saved`) and no instance fields.
pub(super) fn placed_of(
    template: String,
    tag: String,
    at: [f32; 3],
    turn: Quat,
    active: bool,
    saved: SavedObject,
) -> Placed {
    Placed {
        template,
        tag,
        at: Vec3::from_array(at),
        turn,
        active,
        vars: Vec::new(),
        floats: Vec::new(),
        texts: Vec::new(),
        importance: None,
        weapons_drawn: false,
        state: 0,
        rooms: (-1, -1),
        map_note: None,
        fields: Default::default(),
        reactions: Default::default(),
        store: None,
        saved: Some(saved),
    }
}

/// A waypoint as the save keeps it: WPT1 has no TemplateResRef (its writer 0x007C3C30 writes the base's ObjectID,
/// Position, Orientation, Active and Tag alone), so a restored one has no resref.
fn saved_waypoint(s: &SavedWaypoint) -> Placed {
    let (template, tag) = (String::new(), s.tag.clone().unwrap_or_default());
    Placed {
        map_note: s.map_note.as_ref().map(crate::save::map_notes::to_area_map_note),
        ..placed_of(
            template,
            tag,
            s.position.unwrap_or_default(),
            turn_of(s.orientation.unwrap_or(IDENTITY)),
            s.active.unwrap_or(false),
            SavedObject::Waypoint(s.clone()),
        )
    }
}
