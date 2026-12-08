use super::Area;

/// A field of a GFF3 made in a test.
enum F {
    Byte(u8),
    Int(i32),
    Float(f32),
    Str(&'static str),
    List(Vec<Vec<(&'static str, Self)>>),
}

/// A GFF3 V3.2 of a type, its top struct's fields as given.
fn gff3(file_type: [u8; 4], top: Vec<(&'static str, F)>) -> Vec<u8> {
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
        *b"ARE ",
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
        *b"ARE ",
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
    assert!(Area::parse(&gff3(*b"UTC ", vec![("Tag", F::Str("x"))])).is_err());
    assert!(Area::parse(b"ARE V3.2").is_err());
}
