//! An area as the toolset wrote it (`<area>.are`, in a campaign's or an add-in's `designerareas.erf`): its own fields,
//! its variables, and what is placed in it, each object with its kind's own fields. No template is read: an object
//! names its template, which [`crate::template`] reads.
//!
//! Sources: the game's files (DAOLib read all 297 areas the game takes, DAOLib #160, #186, #263); DAOLib's reading
//! (`area::AreaOf`, `src/dao/core/Area.cpp`, `Area.h` at daa5266), whose fields, types and defaults this follows; and
//! the exe's readers it cites, which say what an instance's field does over its template's: `CCObject::ReadFields`
//! (0x0069AAD0), `CCCreature::ReadFields` (0x006C06F0), `CCPlaceable::ReadFields` (0x00750370, the rooms at
//! 0x007509CD), `CCSoundObject::ReadFields` (0x007C21C0), `CCArea::ReadSoundList` (0x0067DA40),
//! `EventListener::ReadFromGff3` (0x00706290) and `ScriptVariableTable::ReadFromGff3` (0x00704240), whose reading of a
//! variable this follows where DAOLib reads the Value by its own type (the two agree on every area of the install,
//! whose variables' Values all have the type their Type names).
//!
//! # The file
//!
//! A GFF3 `"ARE"` ([`crate::gff3`]). Its top struct holds the area's own fields (Name, a LocString; Tag;
//! TemplateResRef; ScriptResRefID; Comments; NoTeleport; Map; North, the quarter turns its map is laid at; Layout, the
//! `.arl`'s name; ReverbPreset; MusicPreset), its VarTable, and seven lists: CreatureList, PlaceableList, TriggerList,
//! StoreList, StageList, WaypointList and SoundList (an item list is empty in every file). Every placed object has its
//! Tag and TemplateResRef, its place (XPosition, YPosition, ZPosition) and turn (XOrientation to WOrientation, w 1
//! where missing: triggers of Types 4 and 5 have none), Active, Importance, its VarTable and the reaction and event
//! fields of [`Placed`]; a kind's own fields are on its struct. A trigger is one of four shapes by its Type: none, one
//! placed from a template (1,738 of the install's); 3, a reverb region (437); 4, a reverb region with sounds of its own
//! (1,772); 5, a music region (283).
//!
//! # Reading
//!
//! A field is read as the type the exe reads it as and is none where the struct lacks it, holds it as another type, or
//! the field's doc gives the default DAOLib reads and the engine keeps. A flag is a Byte or an Int tested against 0.
//! Text is the file's 8-bit bytes made a `String`, a byte that is not UTF-8 replaced.

mod fields;
mod objects;
mod reader;
#[cfg(test)]
mod tests;

pub use reader::read;

use crate::template;

/// The id an object takes where the struct has none: the engine makes one (`CCArea::ReadSoundList` reads ObjectId
/// with this default, 0x0067DBF2).
pub const NO_OBJECT_ID: i32 = -1;
/// A placeable's room where it names none: the engine's own -1 (0x0074EEFD).
pub const NO_ROOM: i32 = -1;

/// A variable of the area's or an object's VarTable, as `ScriptVariableTable::ReadFromGff3` (0x00704240) sets it.
#[derive(Clone, Debug, PartialEq)]
pub struct Variable {
    /// Name; "" where none.
    pub name: String,
    /// Type: 1 an int, 2 a float, 3 a string, 12 a resource (21 of them, in triggers).
    pub kind: u8,
    pub value: template::Variable,
}
/// An object listening for another's event: the event and the objects it hears it from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventListener {
    /// EventType; 0 where none.
    pub event_type: i32,
    /// The ObjectIds of its OjbectList (so spelled in the files); 0 for an entry without one.
    pub object_ids: Vec<i32>,
}

/// What every placed object has. A field held as none, or a tag left empty, is one the engine leaves at the
/// template's value (`CCObject::ReadFields` 0x0069AAD0 reads the instance over its template, each field with the
/// template's value as its default).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    /// Tag; empty: the template's.
    pub tag: String,
    /// TemplateResRef; empty for a waypoint, a sound and a region with no template.
    pub template_res_ref: String,
    pub at: [f32; 3],
    /// x, y, z, w.
    pub turn: [f32; 4],
    /// Active: 0 for an object placed inactive; none where the struct lacks it, and the object's own 1 stands
    /// (`CCObject::CCObject` 0x00699BA4).
    pub active: Option<i32>,
    /// Importance: 1 for a creature only the harder difficulties add (`CCArea::ReadCreatureList` 0x00683820).
    pub importance: i32,
    pub variables: Vec<Variable>,
    pub last_hostile_actor: Option<u32>,
    pub group_overridden: Option<u8>,
    /// GroupForceHsti in the file (the label cut to 16 letters).
    pub group_force_hostile: Option<u8>,
    /// EventScripts' EventListeners.
    pub event_listeners: Vec<EventListener>,
    /// EventScript, where written and not empty: an empty one leaves the template's.
    pub event_script: Option<String>,
    pub is_destroyable: Option<bool>,
    pub plot: Option<bool>,
    pub immortal: Option<u8>,
    /// EventScripts' EnabledEvents' EventIds (0 for one without), added to the template's (0x00600F00).
    pub enabled_events: Vec<i32>,
    pub group_id: Option<u32>,
    /// AILevel: one written also locks the object's AI level against later changes.
    pub ai_level: Option<i32>,
    pub conversation: Option<String>,
}

/// A creature placed in an area: each of its own fields none where the instance lacks it, its template's then
/// standing (`CCCreature::ReadFields` 0x006C06F0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Creature {
    pub placed: Placed,
    pub team_id: Option<i32>,
    pub rank: Option<i32>,
    pub treasure_category: Option<i32>,
    pub interact_radius: Option<f32>,
    pub is_selectable: Option<bool>,
    pub trackable: Option<i32>,
    pub weapons_drawn: Option<bool>,
}

/// A placeable placed in an area: each of its own fields none where the instance lacks it, as a creature's
/// (`CCPlaceable::ReadFields` 0x00750370), but for the rooms.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placeable {
    pub placed: Placed,
    pub team_id: Option<i32>,
    pub rank: Option<i32>,
    pub pick_lock: Option<i32>,
    pub treasure_category: Option<i32>,
    pub interact_radius: Option<f32>,
    pub trap_detection: Option<i32>,
    pub trap_disarm: Option<i32>,
    pub useable: Option<bool>,
    /// RoomID1 and RoomID2: the rooms it stands between, by the layout's numbers (a door's two sides; one room twice
    /// for one in a room); [`NO_ROOM`] where the struct has none.
    pub rooms: [i32; 2],
    /// InitialState, where the instance has it (no `.utp` has one).
    pub initial_state: Option<i32>,
}

/// A sound placed in an area, or in a trigger of Type 4.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub placed: Placed,
    /// Sound: its event's path, `global_amb_glo/exterior_air_wind/amb_ext_rumble1_lp`.
    pub sound: String,
    /// Decibels, 0 or less.
    pub volume: f32,
    pub pitch: f32,
    /// FadeIn and FadeOut, milliseconds.
    pub fade_in: i32,
    pub fade_out: i32,
    /// Each none where the struct lacks it: the engine reads 0 then, and leaves its event's own max distance
    /// (`CCSoundObject::ReadFields` 0x007C21C0).
    pub max_distance_mult: Option<f32>,
    /// Degrees.
    pub cone_inside: Option<f32>,
    pub cone_outside: Option<f32>,
    pub cone_volume: Option<f32>,
    pub priority: i32,
    pub occludable: bool,
    /// ObjectId: the id the area gives the sound object; [`NO_OBJECT_ID`] where the struct has none.
    pub object_id: i32,
}

/// A trigger placed in an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trigger {
    pub placed: Placed,
    /// Type: 3 a reverb region (a CCTriggerAudioReverb), 4 a reverb region with sounds (a CCTriggerAudioVolume), 5 a
    /// music region (a CCTriggerAudioMusicVolume, setting music_state for the controlled creature alone); none for one
    /// placed from a template.
    pub kind: Option<i32>,
    /// Geometry: its outline's corners, from its place, not turned.
    pub geometry: Vec<[f32; 3]>,
    /// A reverb region's preset, Types 3 and 4.
    pub reverb_preset: String,
    /// A Type 3's Priority; the engine never reads it.
    pub priority: Option<i32>,
    /// A Type 4's SoundList.
    pub sounds: Vec<Sound>,
    /// A music region's ScriptResRefID (empty in every one) and ScriptDelay (0 in every one).
    pub script: String,
    pub script_delay: i32,
    /// The music's state set as the region is entered, after its delay (milliseconds), and as it is left.
    pub enter_state: i32,
    pub enter_state_delay: i32,
    pub exit_state: i32,
    pub exit_state_delay: i32,
}

/// A store placed in an area: its placed part and its own fields and stock, as `Store::ReadFields` (0x007EBDD0) reads
/// its StoreList struct with flags 2 (`Store::LoadFromAreaStruct` 0x007EB7F0), by the reader of a store's template
/// ([`crate::template::Store::read`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub placed: Placed,
    pub store: crate::template::StoreRead,
}

/// A waypoint placed in an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waypoint {
    pub placed: Placed,
    pub group: i32,
    pub map_note: Option<MapNote>,
}

/// A waypoint's map note, as `CCWayPoint::Load` (0x007C4520) keeps it: only where HasMapNote is set and the MapNote
/// LocString reads, its enabled flag and type taken with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MapNote {
    pub enabled: bool,
    /// A row of waypointtypes (table 106): its Icon is the pin's picture.
    pub kind: i32,
    /// The note's text, a string reference.
    pub text: u32,
}

/// An area's file, its own fields as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    /// Name's string reference; [`crate::gff3::NO_STRREF`] where none.
    pub name: u32,
    /// Name's first inline string (`ReadFieldCExoLocString` 0x00A37300), where the `.are` embeds one.
    pub name_text: Option<String>,
    pub tag: String,
    pub template_res_ref: String,
    /// ScriptResRefID: the script its events go to, `bhm000ar_generic_area`.
    pub script: String,
    pub comments: String,
    pub no_teleport: bool,
    pub map: String,
    /// North: the quarter turns (0 to 3) its map is laid at (`CCArea::ReadAreaFields` 0x00682A70).
    pub north: i32,
    /// Layout: its level's layout, the `.arl`'s name, `lak303d`.
    pub layout: String,
    pub reverb_preset: String,
    /// MusicPreset, `music\Mage Origin`.
    pub music_preset: String,
    /// Its own VarTable: the variables the engine puts on the area object when it is first made.
    pub variables: Vec<Variable>,
    /// Its EventScripts' EventListeners and EnabledEvents' EventIds (`CCArea::ReadFromSave` 0x006882C0), as an
    /// object's ([`Placed`]).
    pub event_listeners: Vec<EventListener>,
    pub enabled_events: Vec<i32>,
    pub creatures: Vec<Creature>,
    pub placeables: Vec<Placeable>,
    pub triggers: Vec<Trigger>,
    pub stores: Vec<Store>,
    pub stages: Vec<Placed>,
    pub waypoints: Vec<Waypoint>,
    pub sounds: Vec<Sound>,
}

impl Area {
    /// The last setter of this name and type wins (ScriptVariableTable::ReadFromGff3, 0x00704240).
    pub fn int(&self, name: &str) -> Option<i32> {
        self.variables.iter().rev().find_map(|v| match v.value {
            template::Variable::Int(value) if v.name == name => Some(value),
            _ => None,
        })
    }

    /// Its row of areadata.gda: its int variable AREA_ID, which the engine reads as it loads the area.
    pub fn area_id(&self) -> Option<i32> {
        self.int("AREA_ID")
    }
}
