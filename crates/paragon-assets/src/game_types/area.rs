//! An area (`.are`) as core's `area::AreaOf` reads it, over paragon-formats' area reader: its own fields, its
//! variables, what it places, and its sound (its music and reverb presets, its sound objects and its triggers' sounds
//! and music states).

use crate::{AreaSound, MusicRegion, Result, profile};
use paragon_formats::area as file;

mod audio;
mod objects;
mod variables;

pub use objects::{AreaObject, InstanceFields, MapNote, ObjectReactions};
pub use variables::AreaVars;

use audio::{sound, trigger};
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
        let area = file::read(bytes).map_err(|e| super::error(format!("not an area: {e}")))?;
        let area_id = area.area_id();
        let creatures = area
            .creatures
            .into_iter()
            .map(|c| AreaObject {
                weapons_drawn: c.weapons_drawn.unwrap_or(false),
                fields: InstanceFields::of_creature(&c),
                ..object(c.placed)
            })
            .collect();
        let placeables = area
            .placeables
            .into_iter()
            .map(|p| AreaObject {
                state: p.initial_state.unwrap_or(0),
                rooms: (p.rooms[0], p.rooms[1]),
                fields: InstanceFields::of_placeable(&p),
                ..object(p.placed)
            })
            .collect();
        let waypoints = area
            .waypoints
            .into_iter()
            .map(|w| AreaObject {
                map_note: w.map_note,
                ..object(w.placed)
            })
            .collect();
        let variables = AreaVars::read(area.variables);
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
            stores: area
                .stores
                .into_iter()
                .map(|s| AreaObject {
                    store: Some(s.store),
                    ..object(s.placed)
                })
                .collect(),
            stages: area.stages.into_iter().map(object).collect(),
            triggers: area.triggers.into_iter().map(trigger).collect(),
            sounds: area.sounds.into_iter().map(sound).collect(),
            tag: area.tag,
            layout: area.layout,
            script: area.script,
            music_preset: area.music_preset,
            reverb_preset: area.reverb_preset,
        })
    }
}

#[cfg(test)]
mod tests;
