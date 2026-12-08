//! An area (`.are`) as core's `area::AreaOf` reads it, over paragon-formats' area reader: its own fields, its
//! variables, what it places, and its sound (its music and reverb presets, its sound objects and its triggers' sounds
//! and music states).

use crate::{AreaSound, MusicRegion, Result, profile};
use paragon_formats::{area as file, gff3};

/// Something an area places (core's area::Placed): its template (empty for a waypoint), tag,
/// place and turn (x, y, z, w) in the level, whether it is active, and the ints of its own
/// VarTable, which the area sets over its template's.
#[derive(Clone, Debug)]
pub struct AreaObject {
    pub template: String,
    pub tag: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub active: bool,
    /// Its Importance (0, or 1 for a creature only the harder difficulties add: CCArea::ReadCreatureList 0x00683820); 0
    /// where the instance has none.
    pub importance: i32,
    pub vars: Vec<(String, i64)>,
    /// The floats of its own VarTable (type 2).
    pub floats: Vec<(String, f32)>,
    /// The texts of its own VarTable: (name, type, text), type 3 a string and 12 a resource (a talk
    /// trigger's TRIG_TALK_SPEAKER, an ambient trigger's AMBIENT_TARGET_FILTER).
    pub texts: Vec<(String, u8, String)>,
    /// A placeable's InitialState; 0 for the other kinds and for an instance without the field (no .utp has one, DAOLib
    /// dev/PLACEABLES.md; inferred: the constructor's value of +0x658 is unread, taken as 0).
    pub state: i32,
    /// A placeable's RoomIDs (the rooms it stands between), -1 for none; (-1, -1) for the other kinds.
    pub rooms: (i32, i32),
    /// A creature's WeaponsDrawn as the area places it (core's area::Creature::weaponsDrawn); false for the other kinds
    /// and for an instance without the field (no template has it).
    pub weapons_drawn: bool,
    /// A waypoint's map note (HasMapNote, MapNoteEnabled, MapNoteType, the note's string reference); none for the other
    /// kinds and for a waypoint with no note.
    pub map_note: Option<MapNote>,
    /// A creature's or placeable's own fields which the engine takes over its template's (#275); all none for the other
    /// kinds.
    pub fields: InstanceFields,
    /// What `CCObject::ReadFields` (0x0069AAD0) reads of the instance besides: its reaction override, last hostile
    /// actor and event listeners.
    pub reactions: ObjectReactions,
}

/// A creature's or placeable's own fields as the area places it, each of which the engine's field reader takes over the
/// template's where the instance has it (CCPlaceable::ReadFields 0x00750370 and CCCreature::ReadFields 0x006C06F0 over
/// the .are instance after the template's load, every field read with the current value as its default, 0x00A37050 and
/// 0x00A370C0); none where it has none (core's area::Creature and area::Placeable, DAOLib cc9b742).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InstanceFields {
    /// TreasureCategory (a placeable's +0x6C0, a creature's +0xBD0).
    pub treasure_category: Option<i32>,
    /// InteractRadius (CCObject::ReadFields 0x0069AAD0, +0x3CC).
    pub interact_radius: Option<f32>,
    /// A placeable's PickLock (+0x5E0), its lock's difficulty.
    pub pick_lock: Option<i32>,
    /// A placeable's TrapDetection (+0x644) and TrapDisarm (+0x648), its trap's difficulties.
    pub trap_detection: Option<i32>,
    pub trap_disarm: Option<i32>,
    /// A creature's IsSelectable: its interactive flag (SetObjectInteractive, +0x42C).
    pub is_selectable: Option<bool>,
    /// A creature's Trackable (+0xB94).
    pub trackable: Option<i32>,
    /// TeamId (CCObject::ReadFields 0x0069AAD0, +0x3C0/+0x3C4) and Rank (a placeable's +0x6BC): the plots find a team
    /// by GetTeam (the Fade's spirit wolves are team 4 in the .are, -1 in their template).
    pub team: Option<i32>,
    pub rank: Option<i32>,
    /// A placeable's Useable: its interactive flag (SetObjectInteractive, +0x42C; the Fade's weapon racks, fire and
    /// portal are 0 in the .are).
    pub useable: Option<bool>,
}

/// The fields `CCObject::ReadFields` (0x0069AAD0) reads of an instance with the object's own value as the default, none
/// where the instance lacks one (core's area::Placed, DAOLib 2e5037f).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectReactions {
    /// LastHostileActor (+0x3B4).
    pub last_hostile_actor: Option<u32>,
    /// GroupOverridden (+0x3B8).
    pub group_overridden: Option<i32>,
    /// GroupForceHsti (+0x3BC).
    pub group_force_hostile: Option<i32>,
    /// EventListeners (+0x298): each record's event type and the ids listening to it, in the file's order.
    pub listeners: Vec<(i32, Vec<u32>)>,
    /// EventScript, where written and not empty (DAOLib 2b52bba).
    pub event_script: Option<String>,
    /// IsDestroyable (+0x2BC).
    pub is_destroyable: Option<bool>,
    /// Plot.
    pub plot: Option<bool>,
    /// Immortal.
    pub immortal: Option<u8>,
    /// The EventScripts' EnabledEvents' EventIds, in the file's order: added to the object's set (+0x28C).
    pub enabled_events: Vec<i32>,
    /// GroupId.
    pub group_id: Option<u32>,
    /// AILevel: one written is also locked against later changes.
    pub ai_level: Option<i32>,
    /// Conversation.
    pub conversation: Option<String>,
}

impl ObjectReactions {
    fn of(placed: &file::Placed) -> Self {
        Self {
            last_hostile_actor: placed.last_hostile_actor,
            group_overridden: placed.group_overridden.map(i32::from),
            group_force_hostile: placed.group_force_hostile.map(i32::from),
            listeners: placed
                .event_listeners
                .iter()
                .map(|l| (l.event_type, l.object_ids.iter().map(|&id| id as u32).collect()))
                .collect(),
            event_script: placed.event_script.clone(),
            is_destroyable: placed.is_destroyable,
            plot: placed.plot,
            immortal: placed.immortal,
            enabled_events: placed.enabled_events.clone(),
            group_id: placed.group_id,
            ai_level: placed.ai_level,
            conversation: placed.conversation.clone(),
        }
    }
}

impl InstanceFields {
    fn of_creature(c: &file::Creature) -> Self {
        Self {
            treasure_category: c.treasure_category,
            interact_radius: c.interact_radius,
            is_selectable: c.is_selectable,
            trackable: c.trackable,
            team: c.team_id,
            rank: c.rank,
            ..Self::default()
        }
    }

    fn of_placeable(p: &file::Placeable) -> Self {
        Self {
            treasure_category: p.treasure_category,
            interact_radius: p.interact_radius,
            pick_lock: p.pick_lock,
            trap_detection: p.trap_detection,
            trap_disarm: p.trap_disarm,
            team: p.team_id,
            rank: p.rank,
            useable: p.useable,
            ..Self::default()
        }
    }
}

/// A waypoint's map note, as its area places it (core's area::Waypoint).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MapNote {
    pub enabled: bool,
    /// A row of waypointtypes (table 106): its Icon is the pin's picture.
    pub kind: i32,
    /// The note's text, a string reference (u32::MAX for none).
    pub text: u32,
}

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
    /// Its `North` (0 to 3): the quarter turns its map is laid at (`CCArea::ReadAreaFields` 0x00682A70, `Area.North`).
    pub north: i32,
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

/// An area's own VarTable by type.
#[derive(Clone, Debug, Default)]
pub struct AreaVars {
    pub ints: Vec<(String, i64)>,
    pub floats: Vec<(String, f32)>,
    /// (name, type, text): type 3 a string, 12 a resource.
    pub texts: Vec<(String, u8, String)>,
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

/// A VarTable variable's value as core's `area::Variables` holds it: by the Value field's own type, an Int, a Float or a
/// String (the Type beside it kept as written).
enum Value {
    Int(i32),
    Float(f32),
    Text(String),
}

/// A VarTable as core's `area::Variables` reads it: each entry's Name (a String or a ResRef, "" for none), its Type (a
/// Byte, 0 for none) and its Value as an Int, else a Float, else a String; an entry with none of them left out.
/// paragon-formats reads the Value by the Type instead; the two agree on every area of the install.
fn variables(s: &gff3::Struct<'_>) -> Vec<(String, u8, Value)> {
    s.list("VarTable")
        .iter()
        .filter_map(|entry| {
            let value = if let Some(int) = entry.i32("Value") {
                Value::Int(int)
            } else if let Some(float) = entry.f32("Value") {
                Value::Float(float)
            } else {
                Value::Text(String::from_utf8_lossy(entry.string("Value")?).into_owned())
            };
            Some((
                entry.text("Name").unwrap_or_default(),
                entry.u8("Type").unwrap_or(0),
                value,
            ))
        })
        .collect()
}

/// A VarTable split by its values' types.
fn split(vars: Vec<(String, u8, Value)>) -> AreaVars {
    let mut out = AreaVars::default();
    for (name, kind, value) in vars {
        match value {
            Value::Int(int) => out.ints.push((name, i64::from(int))),
            Value::Float(float) => out.floats.push((name, float)),
            Value::Text(text) => out.texts.push((name, kind, text)),
        }
    }
    out
}

/// An object of an area: its placed part, its VarTable (read off its struct) and its kind's own fields.
fn object(placed: &file::Placed, vars: Option<&gff3::Struct<'_>>) -> AreaObject {
    let AreaVars { ints, floats, texts } = split(vars.map_or_default(variables));
    AreaObject {
        template: placed.template_res_ref.clone(),
        tag: placed.tag.clone(),
        at: placed.at,
        turn: placed.turn,
        // CCObject::CCObject sets +0x2C5 = 1 (0x00699BA4); ReadFields writes it only where Active is found (0x0069AD39).
        active: placed.active.unwrap_or(1) != 0,
        importance: placed.importance,
        vars: ints,
        floats,
        texts,
        state: 0,
        rooms: (-1, -1),
        weapons_drawn: false,
        map_note: None,
        fields: InstanceFields::default(),
        reactions: ObjectReactions::of(placed),
    }
}

/// A sound object as core reads it into the engine's fields (`CCSoundObject::ReadFields` 0x007C21C0): each of the four
/// optional fields 0 where the struct lacks it, its bit in `present` clear; its id 0 (a trigger's sounds have none).
fn sound(s: &file::Sound) -> AreaSound {
    AreaSound {
        id: 0,
        event: s.sound.clone(),
        tag: s.placed.tag.clone(),
        at: s.placed.at,
        turn: s.placed.turn,
        // The constructor's 1 (0x00699BA4) stays where the instance lacks Active (ReadFields 0x0069AD39).
        active: s.placed.active.unwrap_or(1) != 0,
        volume: s.volume,
        pitch: s.pitch,
        fade_in_ms: s.fade_in,
        fade_out_ms: s.fade_out,
        max_distance_mult: s.max_distance_mult.unwrap_or(0.0),
        cone_inside: s.cone_inside.unwrap_or(0.0),
        cone_outside: s.cone_outside.unwrap_or(0.0),
        cone_volume: s.cone_volume.unwrap_or(0.0),
        present: u8::from(s.max_distance_mult.is_some())
            | u8::from(s.cone_inside.is_some()) << 1
            | u8::from(s.cone_outside.is_some()) << 2
            | u8::from(s.cone_volume.is_some()) << 3,
        priority: s.priority,
        occludable: s.occludable,
    }
}

/// An area's own sound objects: each with the id its SoundList entry carries (`CCArea::ReadSoundList` 0x0067DA40,
/// `ReadFieldDWORD` default 0xFFFFFFFF at 0x0067DBF2), 0 for one without (-1).
fn area_sounds(sounds: &[file::Sound]) -> Vec<AreaSound> {
    sounds
        .iter()
        .map(|s| AreaSound {
            id: u32::try_from(s.object_id).unwrap_or(0),
            ..sound(s)
        })
        .collect()
}

/// A trigger's sound: its reverb preset, its sounds (no tag, no id) and its music states.
fn trigger_audio(t: &file::Trigger) -> (String, Vec<AreaSound>, MusicRegion) {
    let sounds = t
        .sounds
        .iter()
        .map(|s| AreaSound {
            tag: String::new(),
            ..sound(s)
        })
        .collect();
    let music = MusicRegion {
        enter_state: t.enter_state,
        enter_delay_ms: t.enter_state_delay,
        exit_state: t.exit_state,
        exit_delay_ms: t.exit_state_delay,
    };
    (t.reverb_preset.clone(), sounds, music)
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
        // Each object's struct, for its VarTable read as core reads it.
        let structs = |label: &str| root.list(label);
        let (creature_structs, placeable_structs, waypoint_structs) = (
            structs("CreatureList"),
            structs("PlaceableList"),
            structs("WaypointList"),
        );
        let (store_structs, stage_structs, trigger_structs) =
            (structs("StoreList"), structs("StageList"), structs("TriggerList"));
        let creatures = area
            .creatures
            .iter()
            .enumerate()
            .map(|(i, c)| AreaObject {
                weapons_drawn: c.weapons_drawn.unwrap_or(false),
                fields: InstanceFields::of_creature(c),
                ..object(&c.placed, creature_structs.get(i))
            })
            .collect();
        let placeables = area
            .placeables
            .iter()
            .enumerate()
            .map(|(i, p)| AreaObject {
                state: p.initial_state.unwrap_or(0),
                rooms: (p.rooms[0], p.rooms[1]),
                fields: InstanceFields::of_placeable(p),
                ..object(&p.placed, placeable_structs.get(i))
            })
            .collect();
        let waypoints = area
            .waypoints
            .iter()
            .enumerate()
            .map(|(i, w)| AreaObject {
                map_note: w.has_map_note.then_some(MapNote {
                    enabled: w.map_note_enabled,
                    kind: w.map_note_type,
                    text: w.map_note,
                }),
                ..object(&w.placed, waypoint_structs.get(i))
            })
            .collect();
        let placed = |list: &[file::Placed], structs: &[gff3::Struct<'_>]| -> Vec<AreaObject> {
            list.iter()
                .enumerate()
                .map(|(i, p)| object(p, structs.get(i)))
                .collect()
        };
        let triggers = area
            .triggers
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (reverb, sounds, music) = trigger_audio(t);
                AreaTrigger {
                    object: object(&t.placed, trigger_structs.get(i)),
                    kind: t.kind.unwrap_or(-1),
                    script: t.script.clone(),
                    outline: t.geometry.clone(),
                    reverb,
                    sounds,
                    music,
                }
            })
            .collect();
        // Its row of areadata.gda: the first variable named AREA_ID, where it holds an int (core's Area::Int).
        let own = variables(&root);
        let area_id = match own.iter().find(|(name, ..)| name == "AREA_ID") {
            Some((_, _, Value::Int(id))) => Some(*id),
            _ => None,
        };
        Ok(Self {
            area_id,
            variables: split(own),
            name: Some(area.name).filter(|n| *n != u32::MAX),
            north: area.north,
            creatures,
            placeables,
            waypoints,
            stores: placed(&area.stores, &store_structs),
            stages: placed(&area.stages, &stage_structs),
            triggers,
            sounds: area_sounds(&area.sounds),
            tag: area.tag,
            layout: area.layout,
            script: area.script,
            music_preset: area.music_preset,
            reverb_preset: area.reverb_preset,
        })
    }
}

#[cfg(test)]
mod oracle {
    #[test]
    fn matches_the_shim() {
        let game = std::path::PathBuf::from(
            std::env::var("PARAGON_GAME").unwrap_or_else(|_| "/path/to/dao".into()),
        );
        let index = crate::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let mut names: Vec<String> = index.names().filter(|n| n.ends_with(".are")).collect();
        names.sort();
        let (mut same, mut differ) = (0, 0);
        for name in &names {
            let bytes = index.read(name).expect("read");
            let old = crate::Area::parse(&bytes)
                .map(|a| format!("{a:?}"))
                .map_err(|e| e.to_string());
            let new = super::Area::parse(&bytes)
                .map(|a| format!("{a:?}"))
                .map_err(|e| e.to_string());
            match (&old, &new) {
                (Ok(o), Ok(n)) if o == n => same += 1,
                (Err(_), Err(_)) => same += 1,
                _ => {
                    differ += 1;
                    if differ < 4 {
                        let (o, n) = (format!("{old:?}"), format!("{new:?}"));
                        let at = o.bytes().zip(n.bytes()).position(|(a, b)| a != b).unwrap_or(0);
                        eprintln!(
                            "{name}: old {} / new {}",
                            &o[at.saturating_sub(200)..(at + 200).min(o.len())],
                            &n[at.saturating_sub(200)..(at + 200).min(n.len())]
                        );
                    }
                }
            }
        }
        eprintln!("{} areas: {same} same, {differ} differ", names.len());
        assert_eq!(differ, 0);
        assert!(names.len() > 100);
    }
}

#[cfg(test)]
mod tests {
    use super::Area;

    /// A field of a GFF3 made in a test.
    enum F {
        Byte(u8),
        Int(i32),
        Float(f32),
        Str(&'static str),
        List(Vec<Vec<(&'static str, F)>>),
    }

    /// A GFF3 V3.2 of a type, its top struct's fields as given.
    fn gff3(file_type: &[u8; 4], top: Vec<(&'static str, F)>) -> Vec<u8> {
        #[derive(Default)]
        struct B {
            structs: Vec<(u32, u32)>,
            fields: Vec<[u32; 3]>,
            labels: Vec<&'static str>,
            data: Vec<u8>,
            indices: Vec<u8>,
            lists: Vec<u8>,
        }
        fn add(b: &mut B, fields: Vec<(&'static str, F)>) -> u32 {
            let at = b.structs.len();
            b.structs.push((0, 0));
            let mut own = Vec::new();
            for (label, f) in fields {
                let l = b.labels.iter().position(|x| *x == label).unwrap_or_else(|| {
                    b.labels.push(label);
                    b.labels.len() - 1
                }) as u32;
                let (kind, word) = match f {
                    F::Byte(v) => (0, u32::from(v)),
                    F::Int(v) => (5, v as u32),
                    F::Float(v) => (8, v.to_bits()),
                    F::Str(v) => {
                        let at = b.data.len() as u32;
                        b.data.extend((v.len() as u32).to_le_bytes());
                        b.data.extend(v.bytes());
                        (10, at)
                    }
                    F::List(entries) => {
                        let items: Vec<u32> = entries.into_iter().map(|e| add(b, e)).collect();
                        let at = b.lists.len() as u32;
                        b.lists.extend((items.len() as u32).to_le_bytes());
                        items.iter().for_each(|i| b.lists.extend(i.to_le_bytes()));
                        (15, at)
                    }
                };
                b.fields.push([kind, l, word]);
                own.push(b.fields.len() as u32 - 1);
            }
            let word = if own.len() == 1 {
                own[0]
            } else {
                let at = b.indices.len() as u32;
                own.iter().for_each(|i| b.indices.extend(i.to_le_bytes()));
                at
            };
            b.structs[at] = (word, own.len() as u32);
            at as u32
        }
        let mut b = B::default();
        add(&mut b, top);
        let structs: Vec<u8> = b
            .structs
            .iter()
            .flat_map(|(w, n)| [0, *w, *n])
            .flat_map(u32::to_le_bytes)
            .collect();
        let fields: Vec<u8> = b.fields.iter().flatten().flat_map(|w| w.to_le_bytes()).collect();
        let labels: Vec<u8> = b
            .labels
            .iter()
            .flat_map(|l| {
                let mut l = l.as_bytes().to_vec();
                l.resize(16, 0);
                l
            })
            .collect();
        let mut out = file_type.to_vec();
        out.extend(b"V3.2");
        let mut at = 56u32;
        let parts = [
            (&structs, b.structs.len()),
            (&fields, b.fields.len()),
            (&labels, b.labels.len()),
            (&b.data, b.data.len()),
            (&b.indices, b.indices.len()),
            (&b.lists, b.lists.len()),
        ];
        for (part, count) in parts {
            out.extend(at.to_le_bytes());
            out.extend((count as u32).to_le_bytes());
            at += part.len() as u32;
        }
        for (part, _) in parts {
            out.extend(part);
        }
        out
    }

    fn var(name: &'static str, kind: u8, value: F) -> Vec<(&'static str, F)> {
        vec![("Name", F::Str(name)), ("Type", F::Byte(kind)), ("Value", value)]
    }

    /// The area's own VarTable splits by each Value's own type (core's area::Variables), the Type kept beside a text;
    /// AREA_ID is the first such variable holding an int; no Name is none.
    #[test]
    fn variables_split_by_their_values_type() {
        let bytes = gff3(
            b"ARE ",
            vec![
                ("Tag", F::Str("circle")),
                (
                    "VarTable",
                    F::List(vec![
                        var("AREA_ID", 1, F::Int(54)),
                        var("CAMP", 1, F::Float(0.5)),
                        var("SPEAKER", 12, F::Str("bhm_irving")),
                        var("AREA_ID", 1, F::Int(7)),
                        vec![("Name", F::Str("EMPTY")), ("Type", F::Byte(1))],
                    ]),
                ),
            ],
        );
        let area = Area::parse(&bytes).expect("an area");
        assert_eq!(area.tag, "circle");
        assert_eq!(area.area_id, Some(54));
        assert_eq!(area.variables.ints, [("AREA_ID".into(), 54), ("AREA_ID".into(), 7)]);
        assert_eq!(area.variables.floats, [("CAMP".into(), 0.5)]);
        assert_eq!(area.variables.texts, [("SPEAKER".into(), 12, "bhm_irving".into())]);
        assert_eq!(area.name, None);
        assert_eq!(area.north, 0);
    }

    /// Each kind's own parts: a placeable's rooms and state, a creature's weapons, a waypoint's note, a trigger's kind
    /// (-1 for none) and states; Active missing is the object's own 1; the other kinds' rooms are (-1, -1).
    #[test]
    fn objects_read_their_kinds_parts() {
        let bytes = gff3(
            b"ARE ",
            vec![
                (
                    "CreatureList",
                    F::List(vec![vec![
                        ("WeaponsDrawn", F::Byte(1)),
                        ("Active", F::Int(0)),
                        ("VarTable", F::List(vec![var("N", 1, F::Int(3))])),
                    ]]),
                ),
                (
                    "PlaceableList",
                    F::List(vec![vec![("RoomID1", F::Int(1325)), ("InitialState", F::Int(2))]]),
                ),
                (
                    "WaypointList",
                    F::List(vec![vec![("HasMapNote", F::Byte(1)), ("MapNoteType", F::Int(3))]]),
                ),
                (
                    "TriggerList",
                    F::List(vec![
                        vec![("Tag", F::Str("t"))],
                        vec![("Type", F::Int(5)), ("EnterState", F::Int(4))],
                    ]),
                ),
            ],
        );
        let area = Area::parse(&bytes).expect("an area");
        let c = &area.creatures[0];
        assert!(c.weapons_drawn && !c.active);
        assert_eq!(c.vars, [("N".into(), 3)]);
        assert_eq!(c.rooms, (-1, -1));
        let p = &area.placeables[0];
        assert!(p.active);
        assert_eq!((p.rooms, p.state), ((1325, -1), 2));
        let note = area.waypoints[0].map_note.expect("a note");
        assert_eq!((note.enabled, note.kind, note.text), (false, 3, u32::MAX));
        assert_eq!(area.triggers[0].kind, -1);
        assert_eq!((area.triggers[1].kind, area.triggers[1].music.enter_state), (5, 4));
    }

    /// An area's sound keeps its ObjectId (-1 or none is 0) and marks the optional fields it has; a trigger's sounds
    /// have no id and no tag.
    #[test]
    fn sounds_keep_their_ids_and_present_fields() {
        let sound = |id: Option<i32>| {
            let mut s = vec![
                ("Tag", F::Str("wind")),
                ("Sound", F::Str("amb")),
                ("ConeInside", F::Float(45.0)),
            ];
            if let Some(id) = id {
                s.push(("ObjectId", F::Int(id)));
            }
            s
        };
        let bytes = gff3(
            b"ARE ",
            vec![
                ("SoundList", F::List(vec![sound(Some(9)), sound(Some(-1)), sound(None)])),
                (
                    "TriggerList",
                    F::List(vec![vec![
                        ("Type", F::Int(4)),
                        ("SoundList", F::List(vec![sound(Some(9))])),
                    ]]),
                ),
            ],
        );
        let area = Area::parse(&bytes).expect("an area");
        let ids: Vec<u32> = area.sounds.iter().map(|s| s.id).collect();
        assert_eq!(ids, [9, 0, 0]);
        let s = &area.sounds[0];
        assert_eq!(
            (s.event.as_str(), s.tag.as_str(), s.present, s.cone_inside),
            ("amb", "wind", 0b10, 45.0)
        );
        assert!(s.active);
        let t = &area.triggers[0].sounds[0];
        assert_eq!((t.id, t.tag.as_str()), (0, ""));
    }

    /// A GFF3 of another type, and bytes that are no GFF3, are refused.
    #[test]
    fn what_is_no_area_is_refused() {
        assert!(Area::parse(&gff3(b"UTC ", vec![("Tag", F::Str("x"))])).is_err());
        assert!(Area::parse(b"ARE V3.2").is_err());
    }
}
