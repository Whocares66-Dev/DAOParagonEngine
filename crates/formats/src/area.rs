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

use crate::bytes::ReadError;
use crate::gff3::{self, NO_STRREF};
use crate::template::{self, VarEntry};

/// The file's type.
const AREA_TYPE: &str = "ARE";
/// The id an object takes where the struct has none: the engine makes one (`CCArea::ReadSoundList` reads ObjectId
/// with this default, 0x0067DBF2).
pub const NO_OBJECT_ID: i32 = -1;
/// A placeable's room where it names none: the engine's own -1 (0x0074EEFD).
pub const NO_ROOM: i32 = -1;
/// The w of a turn the struct lacks: no turn.
const NO_TURN_W: f32 = 1.0;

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

/// A waypoint placed in an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waypoint {
    pub placed: Placed,
    pub group: i32,
    pub has_map_note: bool,
    /// MapNote's string reference; [`NO_STRREF`] where none.
    pub map_note: u32,
    /// A row of waypointtypes.
    pub map_note_type: i32,
    pub map_note_enabled: bool,
}

/// An area's file, its own fields as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    /// Name's string reference; [`NO_STRREF`] where none.
    pub name: u32,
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
    pub creatures: Vec<Creature>,
    pub placeables: Vec<Placeable>,
    pub triggers: Vec<Trigger>,
    pub stores: Vec<Placed>,
    pub stages: Vec<Placed>,
    pub waypoints: Vec<Waypoint>,
    pub sounds: Vec<Sound>,
}

impl Area {
    /// The int variable of a name, the first of it; none if there is none or it is not an int.
    pub fn int(&self, name: &str) -> Option<i32> {
        match self.variables.iter().find(|v| v.name == name)?.value {
            template::Variable::Int(value) => Some(value),
            _ => None,
        }
    }

    /// Its row of areadata.gda: its int variable AREA_ID, which the engine reads as it loads the area.
    pub fn area_id(&self) -> Option<i32> {
        self.int("AREA_ID")
    }
}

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
    Ok(Area {
        name: strref(&root, "Name"),
        tag: text(&root, "Tag"),
        template_res_ref: text(&root, "TemplateResRef"),
        script: text(&root, "ScriptResRefID"),
        comments: text(&root, "Comments"),
        no_teleport: flag(&root, "NoTeleport").unwrap_or(false),
        map: text(&root, "Map"),
        north: root.i32("North").unwrap_or(0),
        layout: text(&root, "Layout"),
        reverb_preset: text(&root, "ReverbPreset"),
        music_preset: text(&root, "MusicPreset"),
        variables: variables(&root),
        creatures: root.list("CreatureList").iter().map(creature).collect(),
        placeables: root.list("PlaceableList").iter().map(placeable).collect(),
        triggers: root.list("TriggerList").iter().map(trigger).collect(),
        stores: root.list("StoreList").iter().map(placed).collect(),
        stages: root.list("StageList").iter().map(placed).collect(),
        waypoints: root.list("WaypointList").iter().map(waypoint).collect(),
        sounds: root.list("SoundList").iter().map(sound).collect(),
    })
}

/// A String's or a ResRef's text; "" where the struct has neither.
fn text(s: &gff3::Struct<'_>, label: &str) -> String {
    s.text(label).unwrap_or_default()
}

/// A ResRef's text alone.
fn resref(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.resref(label).map(|b| String::from_utf8_lossy(b).into_owned())
}

/// A Byte or an Int tested against 0; none where the struct has neither.
fn flag(s: &gff3::Struct<'_>, label: &str) -> Option<bool> {
    s.u8(label).map(|b| b != 0).or_else(|| s.i32(label).map(|i| i != 0))
}

/// A LocString's string reference; [`NO_STRREF`] where the struct has none.
fn strref(s: &gff3::Struct<'_>, label: &str) -> u32 {
    s.loc(label).map_or(NO_STRREF, |l| l.strref)
}

/// A VarTable's variables, an entry whose Type sets nothing left out.
fn variables(s: &gff3::Struct<'_>) -> Vec<Variable> {
    s.list("VarTable")
        .into_iter()
        .filter_map(|entry| {
            let entry = VarEntry::of(entry);
            Some(Variable {
                name: entry.name().unwrap_or_default(),
                kind: entry.var_type()?,
                value: entry.value()?,
            })
        })
        .collect()
}

fn placed(s: &gff3::Struct<'_>) -> Placed {
    let float = |label| s.f32(label).unwrap_or(0.0);
    let scripts = s.child("EventScripts");
    Placed {
        tag: text(s, "Tag"),
        template_res_ref: text(s, "TemplateResRef"),
        at: [float("XPosition"), float("YPosition"), float("ZPosition")],
        turn: [
            float("XOrientation"),
            float("YOrientation"),
            float("ZOrientation"),
            s.f32("WOrientation").unwrap_or(NO_TURN_W),
        ],
        active: s.i32("Active"),
        importance: s.i32("Importance").unwrap_or(0),
        variables: variables(s),
        last_hostile_actor: s.u32("LastHostileActor"),
        group_overridden: s.u8("GroupOverridden"),
        group_force_hostile: s.u8("GroupForceHsti"),
        event_listeners: scripts.as_ref().map_or_else(Vec::new, |scripts| {
            scripts
                .list("EventListeners")
                .iter()
                .map(|listener| EventListener {
                    event_type: listener.i32("EventType").unwrap_or(0),
                    object_ids: listener
                        .list("OjbectList")
                        .iter()
                        .map(|object| object.i32("ObjectId").unwrap_or(0))
                        .collect(),
                })
                .collect()
        }),
        event_script: resref(s, "EventScript").filter(|script| !script.is_empty()),
        is_destroyable: flag(s, "IsDestroyable"),
        plot: flag(s, "Plot"),
        immortal: s.u8("Immortal"),
        enabled_events: scripts.as_ref().map_or_else(Vec::new, |scripts| {
            scripts
                .list("EnabledEvents")
                .iter()
                .map(|event| event.i32("EventId").unwrap_or(0))
                .collect()
        }),
        group_id: s.u32("GroupId"),
        ai_level: s.i32("AILevel"),
        conversation: resref(s, "Conversation"),
    }
}

fn creature(s: &gff3::Struct<'_>) -> Creature {
    Creature {
        placed: placed(s),
        team_id: s.i32("TeamId"),
        rank: s.i32("Rank"),
        treasure_category: s.i32("TreasureCategory"),
        interact_radius: s.f32("InteractRadius"),
        is_selectable: flag(s, "IsSelectable"),
        trackable: s.i32("Trackable"),
        weapons_drawn: flag(s, "WeaponsDrawn"),
    }
}

fn placeable(s: &gff3::Struct<'_>) -> Placeable {
    Placeable {
        placed: placed(s),
        team_id: s.i32("TeamId"),
        rank: s.i32("Rank"),
        pick_lock: s.i32("PickLock"),
        treasure_category: s.i32("TreasureCategory"),
        interact_radius: s.f32("InteractRadius"),
        trap_detection: s.i32("TrapDetection"),
        trap_disarm: s.i32("TrapDisarm"),
        useable: flag(s, "Useable"),
        rooms: [s.i32("RoomID1").unwrap_or(NO_ROOM), s.i32("RoomID2").unwrap_or(NO_ROOM)],
        initial_state: s.i32("InitialState"),
    }
}

fn sound(s: &gff3::Struct<'_>) -> Sound {
    Sound {
        placed: placed(s),
        sound: text(s, "Sound"),
        volume: s.f32("Volume").unwrap_or(0.0),
        pitch: s.f32("Pitch").unwrap_or(0.0),
        fade_in: s.i32("FadeIn").unwrap_or(0),
        fade_out: s.i32("FadeOut").unwrap_or(0),
        max_distance_mult: s.f32("MaxDistanceMult"),
        cone_inside: s.f32("ConeInside"),
        cone_outside: s.f32("ConeOutside"),
        cone_volume: s.f32("ConeVolume"),
        priority: s.i32("Priority").unwrap_or(0),
        occludable: flag(s, "Occludable").unwrap_or(false),
        object_id: s.i32("ObjectId").unwrap_or(NO_OBJECT_ID),
    }
}

fn trigger(s: &gff3::Struct<'_>) -> Trigger {
    let int = |label| s.i32(label).unwrap_or(0);
    Trigger {
        placed: placed(s),
        kind: s.i32("Type"),
        geometry: s
            .list("Geometry")
            .iter()
            .map(|corner| {
                let float = |label| corner.f32(label).unwrap_or(0.0);
                [float("XPoint"), float("YPoint"), float("ZPoint")]
            })
            .collect(),
        reverb_preset: text(s, "ReverbPreset"),
        priority: s.i32("Priority"),
        sounds: s.list("SoundList").iter().map(sound).collect(),
        script: text(s, "ScriptResRefID"),
        script_delay: int("ScriptDelay"),
        enter_state: int("EnterState"),
        enter_state_delay: int("EnterStateDelay"),
        exit_state: int("ExitState"),
        exit_state_delay: int("ExitStateDelay"),
    }
}

fn waypoint(s: &gff3::Struct<'_>) -> Waypoint {
    Waypoint {
        placed: placed(s),
        group: s.i32("Group").unwrap_or(0),
        has_map_note: flag(s, "HasMapNote").unwrap_or(false),
        map_note: strref(s, "MapNote"),
        map_note_type: s.i32("MapNoteType").unwrap_or(0),
        map_note_enabled: flag(s, "MapNoteEnabled").unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff3::Type;

    /// A GFF3 V3.2 made in a test: structs of fields, the field data, and the list indices.
    struct Builder {
        file_type: [u8; 4],
        structs: Vec<(u32, Vec<u32>)>,
        fields: Vec<(u32, String, u32)>,
        data: Vec<u8>,
        lists: Vec<u8>,
    }

    impl Builder {
        fn new(file_type: &[u8; 4]) -> Self {
            Self {
                file_type: *file_type,
                structs: Vec::new(),
                fields: Vec::new(),
                data: Vec::new(),
                lists: Vec::new(),
            }
        }

        /// Adds a struct and gives its index; the first is the top struct.
        fn add(&mut self) -> usize {
            self.structs.push((0, Vec::new()));
            self.structs.len() - 1
        }

        fn field(&mut self, s: usize, label: &str, kind: Type, word: u32) {
            self.fields.push((kind as u32, label.to_owned(), word));
            let index = (self.fields.len() - 1) as u32;
            self.structs[s].1.push(index);
        }

        fn byte(&mut self, s: usize, label: &str, v: u8) {
            self.field(s, label, Type::Byte, u32::from(v));
        }

        fn int(&mut self, s: usize, label: &str, v: i32) {
            self.field(s, label, Type::Int, v as u32);
        }

        fn dword(&mut self, s: usize, label: &str, v: u32) {
            self.field(s, label, Type::Dword, v);
        }

        fn float(&mut self, s: usize, label: &str, v: f32) {
            self.field(s, label, Type::Float, v.to_bits());
        }

        fn text(&mut self, s: usize, label: &str, v: &str) {
            let at = self.data.len() as u32;
            self.data.extend_from_slice(&(v.len() as u32).to_le_bytes());
            self.data.extend_from_slice(v.as_bytes());
            self.field(s, label, Type::String, at);
        }

        fn resref(&mut self, s: usize, label: &str, v: &str) {
            let at = self.data.len() as u32;
            self.data.push(v.len() as u8);
            self.data.extend_from_slice(v.as_bytes());
            self.field(s, label, Type::ResRef, at);
        }

        /// A localised string of a string id and no strings of its own.
        fn loc(&mut self, s: usize, label: &str, strref: u32) {
            let at = self.data.len() as u32;
            for word in [8, strref, 0] {
                self.data.extend_from_slice(&word.to_le_bytes());
            }
            self.field(s, label, Type::LocString, at);
        }

        fn child(&mut self, s: usize, label: &str, child: usize) {
            self.field(s, label, Type::Struct, child as u32);
        }

        fn list(&mut self, s: usize, label: &str, entries: &[usize]) {
            let at = self.lists.len() as u32;
            self.lists.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for entry in entries {
                self.lists.extend_from_slice(&(*entry as u32).to_le_bytes());
            }
            self.field(s, label, Type::List, at);
        }

        /// A struct of a VarTable entry: its name, type and value field.
        fn variable(&mut self, name: &str, kind: u8, value: impl FnOnce(&mut Self, usize)) -> usize {
            let v = self.add();
            self.text(v, "Name", name);
            self.byte(v, "Type", kind);
            value(self, v);
            v
        }

        fn bytes(&self) -> Vec<u8> {
            const HEADER: usize = 56;
            const LABEL: usize = 16;
            let mut labels: Vec<&str> = Vec::new();
            let mut field_bytes = Vec::new();
            for (kind, label, word) in &self.fields {
                let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
                    labels.push(label);
                    labels.len() - 1
                });
                for w in [*kind, index as u32, *word] {
                    field_bytes.extend_from_slice(&w.to_le_bytes());
                }
            }
            let mut label_bytes = Vec::new();
            for label in labels {
                let mut padded = [0u8; LABEL];
                padded[..label.len()].copy_from_slice(label.as_bytes());
                label_bytes.extend_from_slice(&padded);
            }
            let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
            for (id, of) in &self.structs {
                let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
                if of.len() != 1 {
                    for index in of {
                        indices.extend_from_slice(&index.to_le_bytes());
                    }
                }
                for w in [*id, word, of.len() as u32] {
                    struct_bytes.extend_from_slice(&w.to_le_bytes());
                }
            }
            let parts: [(&[u8], usize); 6] = [
                (&struct_bytes, 12),
                (&field_bytes, 12),
                (&label_bytes, LABEL),
                (&self.data, 1),
                (&indices, 1),
                (&self.lists, 1),
            ];
            let mut out = self.file_type.to_vec();
            out.extend_from_slice(b"V3.2");
            let mut at = HEADER;
            for (part, entry) in &parts {
                out.extend_from_slice(&(at as u32).to_le_bytes());
                out.extend_from_slice(&((part.len() / entry) as u32).to_le_bytes());
                at += part.len();
            }
            for (part, _) in &parts {
                out.extend_from_slice(part);
            }
            out
        }
    }

    /// An area: its own fields and two variables, a creature with its own fields and event scripts, a placeable in
    /// one room, a music trigger and a sounds trigger with a sound, a waypoint with a map note, and a sound.
    fn area() -> Vec<u8> {
        let mut b = Builder::new(b"ARE ");
        let top = b.add();
        b.loc(top, "Name", 371_000);
        b.text(top, "Tag", "circle_tower");
        b.resref(top, "ScriptResRefID", "bhm000ar_generic_area");
        b.int(top, "North", 2);
        b.resref(top, "Layout", "lak303d");
        b.text(top, "MusicPreset", "music\\Mage Origin");
        let id = b.variable("AREA_ID", 1, |b, v| b.int(v, "Value", 54));
        let camp = b.variable("AREA_PARTY_CAMP", 2, |b, v| b.float(v, "Value", 0.5));
        b.list(top, "VarTable", &[id, camp]);

        let creature = b.add();
        b.text(creature, "Tag", "irving");
        b.resref(creature, "TemplateResRef", "bhm_irving");
        b.float(creature, "XPosition", 1.0);
        b.float(creature, "YPosition", 2.0);
        b.float(creature, "ZPosition", 3.0);
        b.int(creature, "Active", 0);
        b.int(creature, "TeamId", 4);
        b.byte(creature, "IsSelectable", 1);
        b.int(creature, "WeaponsDrawn", 0);
        b.dword(creature, "GroupId", 7);
        b.resref(creature, "EventScript", "");
        b.resref(creature, "Conversation", "irving_main");
        let scripts = b.add();
        let event = b.add();
        b.int(event, "EventId", 1001);
        let listener = b.add();
        b.int(listener, "EventType", 12);
        let object = b.add();
        b.int(object, "ObjectId", 77);
        b.list(listener, "OjbectList", &[object]);
        b.list(scripts, "EnabledEvents", &[event]);
        b.list(scripts, "EventListeners", &[listener]);
        b.child(creature, "EventScripts", scripts);
        b.list(top, "CreatureList", &[creature]);

        let door = b.add();
        b.resref(door, "TemplateResRef", "bhm700ip_seconddoor");
        b.int(door, "RoomID1", 1325);
        b.list(top, "PlaceableList", &[door]);

        let music = b.add();
        b.int(music, "Type", 5);
        b.int(music, "EnterState", 3);
        b.int(music, "EnterStateDelay", 2000);
        let corners: Vec<usize> = [[0.0f32, 0.0], [4.0, 0.0], [4.0, 4.0]]
            .iter()
            .map(|[x, y]| {
                let c = b.add();
                b.float(c, "XPoint", *x);
                b.float(c, "YPoint", *y);
                c
            })
            .collect();
        b.list(music, "Geometry", &corners);
        let region = b.add();
        b.int(region, "Type", 4);
        b.text(region, "ReverbPreset", "cave");
        let rumble = b.add();
        b.text(rumble, "Sound", "amb_ext_rumble1_lp");
        b.float(rumble, "Volume", -6.0);
        b.float(rumble, "ConeInside", 45.0);
        b.list(region, "SoundList", &[rumble]);
        b.list(top, "TriggerList", &[music, region]);

        let waypoint = b.add();
        b.text(waypoint, "Tag", "wp_note");
        b.byte(waypoint, "HasMapNote", 1);
        b.loc(waypoint, "MapNote", 1234);
        b.int(waypoint, "MapNoteType", 3);
        b.list(top, "WaypointList", &[waypoint]);

        let wind = b.add();
        b.text(wind, "Sound", "amb_wind");
        b.int(wind, "ObjectId", 9);
        b.byte(wind, "Occludable", 1);
        b.list(top, "SoundList", &[wind]);
        b.bytes()
    }

    /// The area's own fields shall read as written, one it lacks as its default, and its variables by their Type; its
    /// row of areadata.gda is its int AREA_ID.
    #[test]
    fn an_area_reads_its_own_fields() {
        let a = read(&area()).expect("an area");
        assert_eq!(a.name, 371_000);
        assert_eq!(a.tag, "circle_tower");
        assert_eq!(a.script, "bhm000ar_generic_area");
        assert_eq!(a.north, 2);
        assert_eq!(a.layout, "lak303d");
        assert_eq!(a.music_preset, "music\\Mage Origin");
        assert_eq!(a.reverb_preset, "");
        assert!(!a.no_teleport);
        assert_eq!(a.area_id(), Some(54));
        assert_eq!(a.int("AREA_PARTY_CAMP"), None);
        assert_eq!(a.variables[1].value, template::Variable::Float(0.5));
    }

    /// A placed creature shall read its place, its turn (no turn where it has none), its own fields and its event
    /// scripts; an empty EventScript leaves the template's (none), and a field it lacks is none.
    #[test]
    fn a_creature_reads_its_own_fields() {
        let a = read(&area()).expect("an area");
        let c = &a.creatures[0];
        assert_eq!(c.placed.tag, "irving");
        assert_eq!(c.placed.template_res_ref, "bhm_irving");
        assert_eq!(c.placed.at, [1.0, 2.0, 3.0]);
        assert_eq!(c.placed.turn, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(c.placed.active, Some(0));
        assert_eq!(c.team_id, Some(4));
        assert_eq!(c.is_selectable, Some(true));
        assert_eq!(c.weapons_drawn, Some(false));
        assert_eq!(c.rank, None);
        assert_eq!(c.placed.group_id, Some(7));
        assert_eq!(c.placed.event_script, None);
        assert_eq!(c.placed.conversation.as_deref(), Some("irving_main"));
        assert_eq!(c.placed.enabled_events, [1001]);
        assert_eq!(
            c.placed.event_listeners,
            [EventListener {
                event_type: 12,
                object_ids: vec![77],
            }]
        );
    }

    /// A placeable's rooms shall read as written, a room it lacks [`NO_ROOM`]; its Active it lacks is none.
    #[test]
    fn a_placeable_reads_its_rooms() {
        let a = read(&area()).expect("an area");
        let p = &a.placeables[0];
        assert_eq!(p.rooms, [1325, NO_ROOM]);
        assert_eq!(p.placed.active, None);
        assert_eq!(p.initial_state, None);
    }

    /// A music region shall read its states and outline; a sounds region its preset and sounds, a sound's cone field
    /// it lacks none and its ObjectId it lacks [`NO_OBJECT_ID`].
    #[test]
    fn triggers_read_by_their_type() {
        let a = read(&area()).expect("an area");
        let music = &a.triggers[0];
        assert_eq!(music.kind, Some(5));
        assert_eq!((music.enter_state, music.enter_state_delay), (3, 2000));
        assert_eq!(music.geometry, [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]]);
        let region = &a.triggers[1];
        assert_eq!(region.kind, Some(4));
        assert_eq!(region.reverb_preset, "cave");
        let rumble = &region.sounds[0];
        assert_eq!(rumble.sound, "amb_ext_rumble1_lp");
        assert_eq!(rumble.volume, -6.0);
        assert_eq!(rumble.cone_inside, Some(45.0));
        assert_eq!(rumble.cone_outside, None);
        assert_eq!(rumble.object_id, NO_OBJECT_ID);
    }

    /// A waypoint's map note and an area's sound shall read as written, a flag it lacks false.
    #[test]
    fn waypoints_and_sounds_read() {
        let a = read(&area()).expect("an area");
        let w = &a.waypoints[0];
        assert!(w.has_map_note);
        assert_eq!((w.map_note, w.map_note_type, w.map_note_enabled), (1234, 3, false));
        let s = &a.sounds[0];
        assert_eq!((s.sound.as_str(), s.object_id, s.occludable), ("amb_wind", 9, true));
    }

    /// A GFF3 of another type, and bytes cut short, shall be refused.
    #[test]
    fn what_is_no_area_is_refused() {
        let mut b = Builder::new(b"UTC ");
        b.add();
        assert!(read(&b.bytes()).is_err());
        assert!(read(&area()[..40]).is_err());
    }
}
