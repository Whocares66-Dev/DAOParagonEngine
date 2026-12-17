/// A field of a GFF3 made in a test.
pub enum F {
    Byte(u8),
    Int(i32),
    Dword(u32),
    Float(f32),
    Str(&'static str),
    ResRef(&'static str),
    Struct(Vec<(&'static str, Self)>),
    List(Vec<Vec<(&'static str, Self)>>),
}

/// A GFF3 V3.2 of a type, its top struct's fields as given.
pub fn gff3(file_type: [u8; 4], top: Vec<(&'static str, F)>) -> Vec<u8> {
    #[derive(Default)]
    struct B {
        structs: Vec<(u32, u32, u32)>,
        fields: Vec<[u32; 3]>,
        labels: Vec<&'static str>,
        data: Vec<u8>,
        indices: Vec<u8>,
        lists: Vec<u8>,
    }
    fn add(b: &mut B, kind: u32, fields: Vec<(&'static str, F)>) -> u32 {
        let at = b.structs.len();
        b.structs.push((0, 0, 0));
        let mut own = Vec::new();
        for (label, f) in fields {
            let l = b.labels.iter().position(|x| *x == label).unwrap_or_else(|| {
                b.labels.push(label);
                b.labels.len() - 1
            }) as u32;
            let (kind, word) = match f {
                F::Byte(v) => (0, u32::from(v)),
                F::Dword(v) => (4, v),
                F::Int(v) => (5, v as u32),
                F::Float(v) => (8, v.to_bits()),
                F::Str(v) => {
                    let at = b.data.len() as u32;
                    b.data.extend((v.len() as u32).to_le_bytes());
                    b.data.extend(v.bytes());
                    (10, at)
                }
                F::Struct(fields) => (14, add(b, 0, fields)),
                F::ResRef(v) => {
                    let at = b.data.len() as u32;
                    b.data.push(v.len() as u8);
                    b.data.extend(v.bytes());
                    (11, at)
                }
                F::List(entries) => {
                    // CCArea checks each entry's struct type before loading it (e.g. ReadSoundList 0x0067DA40).
                    let entry_type = match label {
                        "TriggerList" => 1,
                        "CreatureList" => 4,
                        "WaypointList" => 5,
                        "SoundList" => 6,
                        "PlaceableList" => 9,
                        _ => 0,
                    };
                    let items: Vec<u32> = entries.into_iter().map(|e| add(b, entry_type, e)).collect();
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
        b.structs[at] = (kind, word, own.len() as u32);
        at as u32
    }
    let mut b = B::default();
    add(&mut b, u32::MAX, top);
    let structs: Vec<u8> = b
        .structs
        .iter()
        .flat_map(|(kind, w, n)| [*kind, *w, *n])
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
