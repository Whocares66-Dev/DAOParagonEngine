use super::Area;

#[path = "../../../../paragon-formats/tests/support/gff3.rs"]
mod fixture;
use fixture::{F, gff3};

fn var(name: &'static str, kind: u8, value: F) -> Vec<(&'static str, F)> {
    vec![("Name", F::Str(name)), ("Type", F::Byte(kind)), ("Value", value)]
}

/// Type selects the setter even for a mismatched Value. The last AREA_ID assignment wins.
#[test]
fn variables_split_by_declared_type() {
    let bytes = gff3(
        *b"ARE ",
        vec![
            ("Tag", F::Str("circle")),
            (
                "VarTable",
                F::List(vec![
                    var("AREA_ID", 1, F::Int(54)),
                    var("CAMP", 2, F::Float(0.5)),
                    var("SPEAKER", 12, F::Str("bhm_irving")),
                    var("AREA_ID", 1, F::Int(7)),
                    vec![("Name", F::Str("EMPTY")), ("Type", F::Byte(1))],
                ]),
            ),
        ],
    );
    let area = Area::parse(&bytes).expect("an area");
    assert_eq!(area.tag, "circle");
    assert_eq!(area.area_id, Some(7));
    assert_eq!(
        area.variables.ints,
        [("AREA_ID".into(), 54), ("AREA_ID".into(), 7), ("EMPTY".into(), 0)]
    );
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
        *b"ARE ",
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
    assert!(area.waypoints[0].map_note.is_none());
    assert_eq!(area.triggers[0].kind, -1);
    assert_eq!((area.triggers[1].kind, area.triggers[1].music.enter_state), (5, 4));
}

/// ReadSoundList (0x0067DA40) defaults a missing ObjectId to 0xffffffff. Paragon reserves 0
/// for sounds that need an ID assigned. ReadFields (0x007C21C0) reads each cone field independently.
#[test]
fn area_sounds_without_ids_keep_their_present_fields() {
    let bytes = gff3(
        *b"ARE ",
        vec![(
            "SoundList",
            F::List(vec![
                vec![
                    ("Tag", F::Str("wind")),
                    ("Sound", F::Str("amb")),
                    ("ConeInside", F::Float(45.0)),
                    ("ObjectId", F::Dword(u32::MAX)),
                ],
                vec![("Sound", F::Str("rain"))],
            ]),
        )],
    );
    let area = Area::parse(&bytes).expect("an area");
    let ids: Vec<u32> = area.sounds.iter().map(|s| s.id).collect();
    assert_eq!(ids, [0, 0]);
    let s = &area.sounds[0];
    assert_eq!(
        (s.event.as_str(), s.tag.as_str(), s.present, s.cone_inside),
        ("amb", "wind", 0b10, 45.0)
    );
    assert!(s.active);
    assert_eq!(area.sounds[1].present, 0);
}

/// Both area and trigger SoundList entries of struct type 6 supply ObjectId as a DWORD
/// (0x0067DA40, 0x0079A000, ReadFieldDWORD 0x00A36FE0). The trigger passes it to the
/// pannable sound constructor (0x007C2B20). LoadFromAreaStruct (0x007C2880) registers
/// the tag read by CCObject::ReadFields (0x0069AAD0) for both kinds of sound.
#[test]
fn area_and_trigger_sounds_keep_their_dword_ids() {
    let sounds = |id| {
        (
            "SoundList",
            F::List(vec![vec![
                ("Sound", F::Str("amb")),
                ("Tag", F::Str("wind")),
                ("ObjectId", F::Dword(id)),
            ]]),
        )
    };
    let bytes = gff3(
        *b"ARE ",
        vec![
            sounds(9),
            (
                "TriggerList",
                F::List(vec![vec![
                    ("Type", F::Int(4)),
                    ("TemplateResRef", F::ResRef("trg_sounds")),
                    sounds(10),
                ]]),
            ),
        ],
    );
    let area = Area::parse(&bytes).expect("an area");
    let trigger = &area.triggers[0].sounds[0];
    assert_eq!((area.sounds[0].id, trigger.id, trigger.tag.as_str()), (9, 10, "wind"));
    // CCTrigger::Load (0x0079A1D0) reads the template as a ResRef.
    assert_eq!(area.triggers[0].object.template, "trg_sounds");
}

/// A GFF3 of another type, and bytes that are no GFF3, are refused.
#[test]
fn what_is_no_area_is_refused() {
    assert!(Area::parse(&gff3(*b"UTC ", vec![("Tag", F::Str("x"))])).is_err());
    assert!(Area::parse(b"ARE V3.2").is_err());
}

/// The area's own EventScripts: its EnabledEvents' EventIds and its EventListeners, none of an object's other fields.
/// [CCArea::ReadFromSave 0x006882C0]
#[test]
fn an_areas_event_scripts_are_its_listeners_and_switched_off_events() {
    let listener = vec![
        ("EventType", F::Int(9)),
        ("OjbectList", F::List(vec![vec![("ObjectId", F::Int(77))]])),
    ];
    let bytes = gff3(
        *b"ARE ",
        vec![
            ("Layout", F::Str("tower")),
            (
                "EventScripts",
                F::Struct(vec![
                    ("EnabledEvents", F::List(vec![vec![("EventId", F::Int(8))]])),
                    ("EventListeners", F::List(vec![listener])),
                ]),
            ),
        ],
    );
    let area = Area::parse(&bytes).expect("an area");
    assert_eq!(area.layout, "tower");
    assert_eq!(area.reactions.enabled_events, [8]);
    assert_eq!(area.reactions.listeners, [(9, vec![77])]);
    assert_eq!(area.reactions.event_script, None);
}

#[test]
fn proof_area_protection_flags_require_bytes() {
    // CCObject::ReadFields (0x0069AAD0) asks ReadFieldBYTE (0x00A36E90) for both
    // flags. A field of another type must leave the template's protection unchanged.
    let placed = vec![
        ("Plot", F::Int(0)),
        ("IsDestroyable", F::Int(1)),
        ("Immortal", F::Int(1)),
    ];
    let bytes = gff3(*b"ARE ", vec![("PlaceableList", F::List(vec![placed]))]);
    let area = Area::parse(&bytes).unwrap();
    let flags = &area.placeables[0].reactions;
    assert_eq!((flags.plot, flags.is_destroyable, flags.immortal), (None, None, None));
}

#[test]
fn proof_map_note_requires_successful_locstring_read() {
    // CCWayPoint::Load (0x007C4520) commits all three flags and the label only if
    // ReadFieldCExoLocString("MapNote") succeeds after HasMapNote.
    let point = vec![("HasMapNote", F::Byte(1)), ("MapNoteEnabled", F::Byte(1))];
    let bytes = gff3(*b"ARE ", vec![("WaypointList", F::List(vec![point]))]);
    let area = Area::parse(&bytes).unwrap();
    assert!(
        area.waypoints[0].map_note.is_none(),
        "unexpected note {:?}",
        area.waypoints[0].map_note
    );
}

#[test]
fn proof_area_variables_dispatch_by_declared_type() {
    // ScriptVariableTable::ReadFromGff3 (0x00704240) selects the getter by Type, with
    // zero for an absent or non-INT Value. Type 7 runs no setter.
    let vars = vec![
        var("COUNT", 1, F::Float(3.5)),
        vec![("Name", F::Str("EMPTY")), ("Type", F::Byte(1))],
        var("IGNORED", 7, F::Int(42)),
    ];
    let bytes = gff3(
        *b"ARE ",
        vec![
            ("VarTable", F::List(vars)),
            (
                "CreatureList",
                F::List(vec![vec![("VarTable", F::List(vec![var("COUNT", 1, F::Float(3.5))]))]]),
            ),
        ],
    );
    let area = Area::parse(&bytes).unwrap();
    assert_eq!(area.creatures[0].vars, [("COUNT".into(), 0)]);
    assert_eq!(area.variables.ints, [("COUNT".into(), 0), ("EMPTY".into(), 0)]);
}
