//! An area (`.are`) as core's `area::AreaOf` reads it, over paragon-formats' area reader: its own fields, its
//! variables, what it places, and its sound (its music and reverb presets, its sound objects and its triggers' sounds
//! and music states).

use crate::{AreaSound, MusicRegion, Result, profile};
use paragon_formats::{area as file, gff3};

mod audio;
mod objects;
mod variables;

pub use objects::{AreaObject, InstanceFields, MapNote, ObjectReactions};
pub use variables::AreaVars;

use audio::{area_sounds, trigger};
use objects::object;

/// An area (`.are`), as core's area::AreaOf reads it: its level's layout, its row of
/// areadata.gda (AREA_ID), and what it places.
#[derive(Clone, Debug, Default)]
pub struct Area {
    pub tag: String,
    pub layout: String,
    /// The script its events go to (ScriptResRefID).
    pub script: String,
    pub area_id: Option<i32>,
    /// Its own VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, AREA_ID and the rest): the variables the engine puts on
    /// the area object when it is first made.
    pub variables: AreaVars,
    /// Its display name's string reference (the Name field; none where it has none).
    pub name: Option<u32>,
    /// Its display name's first inline string, where the `.are` embeds one.
    pub name_text: Option<String>,
    /// Its `North` (0 to 3): the quarter turns its map is laid at (`CCArea::ReadAreaFields` 0x00682A70, `Area.North`).
    pub north: i32,
    /// Its EventScripts' listeners and switched-off events (`CCArea::ReadFromSave` 0x006882C0), the rest none.
    pub reactions: ObjectReactions,
    pub creatures: Vec<AreaObject>,
    pub placeables: Vec<AreaObject>,
    pub waypoints: Vec<AreaObject>,
    pub stores: Vec<AreaObject>,
    pub stages: Vec<AreaObject>,
    pub triggers: Vec<AreaTrigger>,
    /// Its MusicPreset (`music\Mage Origin`) and ReverbPreset, and its sound objects (SoundList).
    pub music_preset: String,
    pub reverb_preset: String,
    pub sounds: Vec<AreaSound>,
}

/// A trigger an area places: the object, its kind (3 reverb, 4 sounds, 5 music; -1 for one placed
/// from a template, whose .utt gives its script), its region's script, and its outline's corners
/// from its place (not turned).
#[derive(Clone, Debug)]
pub struct AreaTrigger {
    pub object: AreaObject,
    pub kind: i32,
    pub script: String,
    pub outline: Vec<[f32; 3]>,
    /// A reverb or sounds region's preset, a sounds region's sounds, a music region's states.
    pub reverb: String,
    pub sounds: Vec<AreaSound>,
    pub music: MusicRegion,
}

impl Area {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Area::parse");
        let gff = gff3::File::parse(bytes).map_err(|e| super::error(format!("not a GFF3 file: {e}")))?;
        if gff.file_type() != "ARE" {
            return Err(super::error("not an area"));
        }
        let area = file::read(bytes).map_err(|e| super::error(format!("not an area: {e}")))?;
        let root = gff.root();
        let creatures = placed_with_structs(area.creatures, &root, "CreatureList", |c, vars| AreaObject {
            weapons_drawn: c.weapons_drawn.unwrap_or(false),
            fields: InstanceFields::of_creature(&c),
            ..object(c.placed, vars)
        });
        let placeables = placed_with_structs(area.placeables, &root, "PlaceableList", |p, vars| AreaObject {
            state: p.initial_state.unwrap_or(0),
            rooms: (p.rooms[0], p.rooms[1]),
            fields: InstanceFields::of_placeable(&p),
            ..object(p.placed, vars)
        });
        let waypoints = placed_with_structs(area.waypoints, &root, "WaypointList", |w, vars| AreaObject {
            map_note: w.has_map_note.then_some(MapNote {
                enabled: w.map_note_enabled,
                kind: w.map_note_type,
                text: w.map_note,
            }),
            ..object(w.placed, vars)
        });
        let (variables, area_id) = AreaVars::read(&root);
        Ok(Self {
            area_id,
            variables,
            name: Some(area.name).filter(|n| *n != u32::MAX),
            name_text: area.name_text,
            north: area.north,
            reactions: ObjectReactions::of_events(area.event_listeners, area.enabled_events),
            creatures,
            placeables,
            waypoints,
            stores: placed_with_structs(area.stores, &root, "StoreList", object),
            stages: placed_with_structs(area.stages, &root, "StageList", object),
            triggers: placed_with_structs(area.triggers, &root, "TriggerList", trigger),
            sounds: area_sounds(area.sounds),
            tag: area.tag,
            layout: area.layout,
            script: area.script,
            music_preset: area.music_preset,
            reverb_preset: area.reverb_preset,
        })
    }
}

/// The valid entries, in the same order as the format reader, for each object's VarTable.
fn list_entries<'a, 'file>(
    root: &'a gff3::Struct<'file>,
    label: &'a str,
) -> impl Iterator<Item = gff3::Struct<'file>> + use<'a, 'file> {
    (0..root.list_len(label)).filter_map(|i| root.list_item(label, i))
}

fn placed_with_structs<'file, T, U>(
    placed: Vec<T>,
    root: &gff3::Struct<'file>,
    label: &str,
    mut convert: impl FnMut(T, Option<gff3::Struct<'file>>) -> U,
) -> Vec<U> {
    let mut entries = list_entries(root, label);
    placed.into_iter().map(|item| convert(item, entries.next())).collect()
}

#[cfg(test)]
mod tests;
