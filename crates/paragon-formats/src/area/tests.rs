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
    fn new(file_type: [u8; 4]) -> Self {
        Self {
            file_type,
            structs: Vec::new(),
            fields: Vec::new(),
            data: Vec::new(),
            lists: Vec::new(),
        }
    }

    /// Adds a struct and gives its index; the first is the top struct.
    fn add(&mut self) -> usize {
        self.add_typed(0)
    }

    fn add_typed(&mut self, kind: u32) -> usize {
        self.structs.push((kind, Vec::new()));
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
    let mut b = Builder::new(*b"ARE ");
    let top = b.add();
    b.loc(top, "Name", 371_000);
    b.text(top, "Tag", "circle_tower");
    b.resref(top, "ScriptResRefID", "bhm000ar_generic_area");
    b.int(top, "North", 2);
    b.text(top, "Layout", "lak303d"); // CCArea 0x0067F290 reads a CExoString.
    b.text(top, "MusicPreset", "music\\Mage Origin");
    let id = b.variable("AREA_ID", 1, |b, v| b.int(v, "Value", 54));
    let camp = b.variable("AREA_PARTY_CAMP", 2, |b, v| b.float(v, "Value", 0.5));
    b.list(top, "VarTable", &[id, camp]);

    let creature = b.add_typed(4); // 0x00683820
    b.text(creature, "Tag", "irving");
    b.resref(creature, "TemplateResRef", "bhm_irving");
    b.float(creature, "XPosition", 1.0);
    b.float(creature, "YPosition", 2.0);
    b.float(creature, "ZPosition", 3.0);
    b.int(creature, "Importance", 0);
    b.int(creature, "Active", 0);
    b.int(creature, "TeamId", 4);
    b.byte(creature, "IsSelectable", 1);
    b.byte(creature, "WeaponsDrawn", 0); // CCCreature::ReadFields 0x006C06F0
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

    let door = b.add_typed(9); // 0x00683380
    b.resref(door, "TemplateResRef", "bhm700ip_seconddoor");
    b.int(door, "RoomID1", 1325);
    b.list(top, "PlaceableList", &[door]);

    let music = b.add_typed(1); // 0x00687AC0
    b.int(music, "Type", 5);
    b.int(music, "EnterState", 3);
    b.int(music, "EnterStateDelay", 2000);
    b.int(music, "ExitStateDelay", 0); // Required by CCTriggerAudioMusicVolume::ReadFields (0x00799AD0).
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
    let region = b.add_typed(1); // 0x00687AC0
    b.int(region, "Type", 4);
    b.text(region, "ReverbPreset", "cave");
    let rumble = b.add_typed(6); // 0x0079A000
    b.text(rumble, "Sound", "amb_ext_rumble1_lp");
    b.float(rumble, "Volume", -6.0);
    b.float(rumble, "ConeInside", 45.0);
    b.list(region, "SoundList", &[rumble]);
    b.list(top, "TriggerList", &[music, region]);

    let waypoint = b.add_typed(5); // 0x0067DE40
    b.text(waypoint, "Tag", "wp_note");
    b.byte(waypoint, "HasMapNote", 1);
    b.loc(waypoint, "MapNote", 1234);
    b.int(waypoint, "MapNoteType", 3);
    b.list(top, "WaypointList", &[waypoint]);

    let wind = b.add_typed(6); // 0x0067DA40
    b.text(wind, "Sound", "amb_wind");
    b.dword(wind, "ObjectId", 9);
    b.int(wind, "Occludable", 1); // CCSoundObject::ReadFields 0x007C21C0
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
    assert_eq!(p.rooms, [1325, -1]);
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
    assert_eq!(rumble.object_id, -1);
}

/// A waypoint's map note and an area's sound shall read as written, a flag it lacks false.
#[test]
fn waypoints_and_sounds_read() {
    let a = read(&area()).expect("an area");
    let w = &a.waypoints[0];
    let note = w.map_note.unwrap();
    assert_eq!((note.text, note.kind, note.enabled), (1234, 3, false));
    let s = &a.sounds[0];
    assert_eq!((s.sound.as_str(), s.occludable), ("amb_wind", true));
}

/// CCArea reads Layout as a CExoString with an empty fallback (0x0067F290, 0x00A371F0).
#[test]
fn a_resref_is_not_an_area_layout() {
    let mut b = Builder::new(*b"ARE ");
    let top = b.add();
    b.resref(top, "Layout", "lak303d");
    assert!(read(&b.bytes()).unwrap().layout.is_empty());
}

/// CCCreature::ReadFields (0x006C06F0) keeps the template value when ReadFieldBYTE (0x00A36E90) fails.
#[test]
fn an_int_does_not_override_the_creatures_weapons_drawn_flag() {
    let mut b = Builder::new(*b"ARE ");
    let top = b.add();
    let creatures = [0, 1].map(|drawn| {
        let creature = b.add_typed(4);
        b.int(creature, "Importance", 0);
        b.int(creature, "WeaponsDrawn", drawn);
        creature
    });
    b.list(top, "CreatureList", &creatures);
    let a = read(&b.bytes()).unwrap();
    assert_eq!(
        (a.creatures[0].weapons_drawn, a.creatures[1].weapons_drawn),
        (None, None)
    );
}

/// CCArea::ReadSoundList (0x0067DA40) uses ReadFieldDWORD (0x00A36FE0), defaulting to 0xFFFFFFFF.
#[test]
fn sound_object_ids_require_a_dword() {
    let mut b = Builder::new(*b"ARE ");
    let top = b.add();
    let unsigned = b.add_typed(6);
    b.dword(unsigned, "ObjectId", 9);
    let signed = b.add_typed(6);
    b.int(signed, "ObjectId", 9);
    b.list(top, "SoundList", &[unsigned, signed]);
    let a = read(&b.bytes()).unwrap();
    assert_eq!((a.sounds[0].object_id, a.sounds[1].object_id), (9, -1));
}

/// CCSoundObject::ReadFields (0x007C21C0) defaults Occludable to 0 when ReadFieldINT (0x00A37050) fails.
#[test]
fn a_byte_does_not_make_a_sound_occludable() {
    let mut b = Builder::new(*b"ARE ");
    let top = b.add();
    let wind = b.add_typed(6);
    b.byte(wind, "Occludable", 1);
    b.list(top, "SoundList", &[wind]);
    assert!(!read(&b.bytes()).unwrap().sounds[0].occludable);
}

/// A GFF3 of another type, and bytes cut short, shall be refused.
#[test]
fn what_is_no_area_is_refused() {
    let mut b = Builder::new(*b"UTC ");
    b.add();
    assert!(read(&b.bytes()).is_err());
    assert!(read(&area()[..40]).is_err());
}

/// ReadFieldCResRef 0x00A37130 calls Set 0x00A29E70 even for a placed object's EventScript.
#[test]
fn geometry_proof_placed_script_uses_the_resref_buffer() {
    let mut b = Builder::new(*b"ARE ");
    let top = b.add();
    let creature = b.add();
    let name = "script_1234567890123456789012345";
    b.resref(creature, "EventScript", &format!("{name}_suffix"));
    b.list(top, "CreatureList", &[creature]);
    let area = read(&b.bytes()).unwrap();
    assert_eq!(area.creatures[0].placed.event_script.as_deref(), Some(name));
}

#[test]
fn proof_area_event_script_requires_resref() {
    // CCArea::ReadAreaFields (0x00682A70) uses ReadFieldCResRef (0x00A37130)
    // with an empty default for ScriptResRefID, even if a String has the same label.
    let mut b = Builder::new(*b"ARE ");
    let root = b.add();
    b.text(root, "ScriptResRefID", "unexpected");
    assert_eq!(read(&b.bytes()).unwrap().script, "");
    let mut valid = Builder::new(*b"ARE ");
    let root = valid.add();
    valid.resref(root, "ScriptResRefID", "event");
    assert_eq!(read(&valid.bytes()).unwrap().script, "event");
}
