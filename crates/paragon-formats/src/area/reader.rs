use super::Area;
use super::fields::{flag, loc_text, strref, text, variables};
use super::objects::{creature, event_scripts, placeable, placed, sound, trigger, waypoint};
use crate::bytes::ReadError;
use crate::gff3;
use crate::template::resref;

/// The file's type.
const AREA_TYPE: &str = "ARE";

/// An area's file. An error for bytes that are no GFF3 and for a GFF3 of another type than `"ARE"`.
pub fn read(bytes: &[u8]) -> Result<Area, ReadError> {
    let file = gff3::File::parse(bytes)?;
    if file.file_type() != AREA_TYPE {
        return Err(ReadError {
            at: 0,
            what: "a GFF3 that is no area",
        });
    }
    let root = file.root();
    let (event_listeners, enabled_events) = event_scripts(&root);
    Ok(Area {
        name: strref(&root, "Name"),
        name_text: loc_text(&root, "Name"),
        tag: text(&root, "Tag"),
        template_res_ref: resref(&root, "TemplateResRef").unwrap_or_default(),
        // CCArea::ReadAreaFields (0x00682A70) reads the final script as a ResRef only.
        script: resref(&root, "ScriptResRefID").unwrap_or_default(),
        comments: text(&root, "Comments"),
        no_teleport: flag(&root, "NoTeleport").unwrap_or(false),
        map: root.text("Map").unwrap_or_default(),
        north: root.i32("North").unwrap_or(0),
        layout: text(&root, "Layout"),
        reverb_preset: text(&root, "ReverbPreset"),
        music_preset: text(&root, "MusicPreset"),
        variables: variables(&root),
        event_listeners,
        enabled_events,
        creatures: root.map_list("CreatureList", |entry| creature(&entry)).collect(),
        placeables: root.map_list("PlaceableList", |entry| placeable(&entry)).collect(),
        triggers: root.map_list("TriggerList", |entry| trigger(&entry)).collect(),
        stores: root
            .map_list("StoreList", |entry| super::Store {
                placed: placed(&entry),
                store: crate::template::Store::of(entry).read(),
            })
            .collect(),
        stages: root.map_list("StageList", |entry| placed(&entry)).collect(),
        waypoints: root.map_list("WaypointList", |entry| waypoint(&entry)).collect(),
        sounds: root.map_list("SoundList", |entry| sound(&entry)).collect(),
    })
}
