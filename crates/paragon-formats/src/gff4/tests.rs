use super::*;

/// A template for the test files: its label, its size, and its fields as (label, type, flags, offset).
struct Shape {
    label: &'static [u8; 4],
    size: u32,
    fields: Vec<(u32, u16, u16, u32)>,
}

/// A V4.0 file for the PC: the header, the templates' table, their fields, then the data.
fn file(shapes: &[Shape], data: &[u8]) -> Vec<u8> {
    let table = 28;
    let mut fields_at = table + shapes.len() * TEMPLATE_SIZE;
    let total_fields: usize = shapes.iter().map(|s| s.fields.len()).sum();
    let data_at = fields_at + total_fields * FIELD_SIZE;
    let mut out = Vec::new();
    out.extend_from_slice(b"GFF V4.0PC  TESTV0.1");
    out.extend_from_slice(&(shapes.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data_at as u32).to_le_bytes());
    for shape in shapes {
        out.extend_from_slice(shape.label);
        out.extend_from_slice(&(shape.fields.len() as u32).to_le_bytes());
        out.extend_from_slice(&(fields_at as u32).to_le_bytes());
        out.extend_from_slice(&shape.size.to_le_bytes());
        fields_at += shape.fields.len() * FIELD_SIZE;
    }
    for shape in shapes {
        for (label, kind, flags, offset) in &shape.fields {
            out.extend_from_slice(&label.to_le_bytes());
            out.extend_from_slice(&(u32::from(*kind) | (u32::from(*flags) << 16)).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        }
    }
    assert_eq!(out.len(), data_at);
    out.extend_from_slice(data);
    out
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The file's header shall give its type, its type's version and its templates, and the top struct shall be of
/// the first template at the start of the data.
#[test]
fn the_header_names_the_type_and_the_top_struct_is_the_first_template_at_the_datas_start() {
    let bytes = file(
        &[Shape {
            label: b"TOP ",
            size: 4,
            fields: vec![(7, Type::U32 as u16, 0, 0)],
        }],
        &words(&[42]),
    );
    let f = File::parse(&bytes).unwrap();
    assert_eq!(
        (f.file_type(), f.type_version(), f.version()),
        ("TEST", "V0.1", Version::V40)
    );
    let root = f.root().unwrap();
    assert_eq!(
        (root.label(), root.offset(), root.template_index()),
        ("TOP", f.data_offset(), 0)
    );
    assert_eq!(root.u32(7), Some(42));
}

/// A scalar field shall be read as the type it has and as no other, and a label the template lacks shall give
/// nothing, where a field that is there and holds zero gives zero.
#[test]
fn a_scalar_is_read_as_its_own_type_and_an_absent_field_is_not_a_zero() {
    let mut data = Vec::new();
    data.extend_from_slice(&0u32.to_le_bytes()); // 1: U32, zero
    data.extend_from_slice(&(-5i16).to_le_bytes()); // 2: S16
    data.extend_from_slice(&[0xFE, 0]); // 3: U8, then padding
    data.extend_from_slice(&1.5f32.to_le_bytes()); // 4: F32
    data.extend_from_slice(&u64::MAX.to_le_bytes()); // 5: U64
    let bytes = file(
        &[Shape {
            label: b"NUMS",
            size: 20,
            fields: vec![
                (1, Type::U32 as u16, 0, 0),
                (2, Type::S16 as u16, 0, 4),
                (3, Type::U8 as u16, 0, 6),
                (4, Type::F32 as u16, 0, 8),
                (5, Type::U64 as u16, 0, 12),
            ],
        }],
        &data,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!(s.u32(1), Some(0));
    assert_eq!((s.has(1), s.has(9)), (true, false));
    assert_eq!(s.u32(9), None);
    assert_eq!((s.i16(2), s.u16(2), s.i32(2)), (Some(-5), None, None));
    assert_eq!((s.u8(3), s.i8(3)), (Some(0xFE), None));
    assert_eq!(s.f32(4), Some(1.5));
    assert_eq!(s.floats(4).as_deref(), Some(&[1.5f32][..]));
    assert_eq!(
        (s.int(2), s.int(3), s.int(5), s.int(4)),
        (Some(-5), Some(0xFE), Some(-1), None)
    );
}

/// A field whose slot is all 0xFF bytes shall count as unset, as the game's writer leaves one, and a field that
/// holds a value, a zero with them, shall not; a field the template lacks is unset.
#[test]
fn a_slot_of_ff_bytes_is_unset_and_a_zero_is_not() {
    let bytes = file(
        &[Shape {
            label: b"SET ",
            size: 8,
            fields: vec![(1, Type::U32 as u16, 0, 0), (2, Type::U32 as u16, 0, 4)],
        }],
        &words(&[NULL, 0]),
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!((s.is_unset(1), s.is_unset(2), s.is_unset(3)), (true, false, true));
    assert_eq!((s.u32(1), s.u32(2)), (Some(NULL), Some(0)));
}

/// A string's slot shall hold the data offset of a count of UTF-16 units and the units, its trailing NUL dropped,
/// and a null offset shall be the empty string.
#[test]
fn a_string_is_a_count_of_utf16_units_at_its_offset_and_a_null_offset_is_empty() {
    let mut data = words(&[8, NULL]); // 1: a string at data + 8; 2: none
    data.extend_from_slice(&3u32.to_le_bytes());
    for unit in [u16::from(b'h'), u16::from(b'i'), 0] {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    let bytes = file(
        &[Shape {
            label: b"TEXT",
            size: 8,
            fields: vec![(1, Type::String as u16, 0, 0), (2, Type::String as u16, REFERENCE, 4)],
        }],
        &data,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!(s.string(1).as_deref(), Some("hi"));
    assert_eq!(s.string(2).as_deref(), Some(""));
    assert_eq!(s.u32(1), None);
}

#[test]
fn counted_strings_replace_unpaired_surrogates_and_reject_oversized_counts() {
    let data = words(&[0, 4, 0x0000_d800, 0x0000_dc00, u32::MAX]);
    assert_eq!(counted_string(&data, 4, 0).as_deref(), Some("\u{fffd}\0\u{fffd}"));
    assert_eq!(counted_string(&data, 4, 12), None);
    assert_eq!(counted_string(&data, usize::MAX, 1), None);
}

#[test]
fn referenced_list_and_generic_strings_use_their_offset_once() {
    let string = Type::String as u16;
    // Both the generic field and the list at +12 name the counted string at +20.
    let bytes = file(
        &[Shape {
            label: b"TEXT",
            size: 12,
            fields: vec![(1, string, LIST | REFERENCE, 0), (2, GENERIC, REFERENCE, 4)],
        }],
        &words(&[12, u32::from(string), 20, 1, 20, 2, 0x0069_0068]),
    );
    let f = File::parse(&bytes).unwrap();
    let root = f.root().unwrap();
    assert!(matches!(root.list(1).unwrap().get(0), Some(Value::String(s)) if s == "hi"));
    assert_eq!(root.string(2).as_deref(), Some("hi"));
}

/// A struct field shall be read in place at its offset, or with the reference flag at the data offset its slot
/// holds, and a null reference shall give no struct.
#[test]
fn a_struct_is_held_in_place_or_by_reference_and_a_null_reference_is_none() {
    // The top struct (16 bytes): an inner struct in place (4), a reference to one at data + 16, a null reference,
    // padding. Then the referenced inner struct.
    let data = words(&[11, 16, NULL, 0, 22]);
    let bytes = file(
        &[
            Shape {
                label: b"TOP ",
                size: 16,
                fields: vec![
                    (1, 1, STRUCT, 0),
                    (2, 1, STRUCT | REFERENCE, 4),
                    (3, 1, STRUCT | REFERENCE, 8),
                ],
            },
            Shape {
                label: b"IN  ",
                size: 4,
                fields: vec![(5, Type::U32 as u16, 0, 0)],
            },
        ],
        &data,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!(s.child(1).and_then(|c| c.u32(5)), Some(11));
    assert_eq!(s.child(2).and_then(|c| c.u32(5)), Some(22));
    assert_eq!(s.child(2).map(|c| c.label()), Some("IN"));
    assert!(s.child(3).is_none());
    assert_eq!((s.is_unset(3), s.is_unset(2)), (true, false));
}

/// A list shall be the data offset of a count and its elements: structs in place a template's size apart,
/// references four bytes apart with a null one left out, and a generic list's elements eight bytes each naming
/// their own template.
#[test]
fn a_lists_structs_are_in_place_by_reference_or_generic_with_their_own_templates() {
    let mut data = words(&[12, 24, 40]); // the top struct: three lists
    data.extend_from_slice(&words(&[2, 100, 101])); // +12: two structs in place
    data.extend_from_slice(&words(&[3, 16, NULL, 20])); // +24: three references: +16, null, +20
    // +40: a generic list of two: a struct of template 1 at +16, a struct of template 2 at +20
    data.extend_from_slice(&words(&[
        2,
        1 | (u32::from(STRUCT) << 16),
        16,
        2 | (u32::from(STRUCT) << 16),
        20,
    ]));
    let bytes = file(
        &[
            Shape {
                label: b"TOP ",
                size: 12,
                fields: vec![
                    (1, 1, LIST | STRUCT, 0),
                    (2, 1, LIST | STRUCT | REFERENCE, 4),
                    (3, GENERIC, LIST | REFERENCE, 8),
                ],
            },
            Shape {
                label: b"ONE ",
                size: 4,
                fields: vec![(5, Type::U32 as u16, 0, 0)],
            },
            Shape {
                label: b"TWO ",
                size: 4,
                fields: vec![(6, Type::U32 as u16, 0, 0)],
            },
        ],
        &data,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    let values = |label| s.structs(label).iter().map(|c| c.u32(5)).collect::<Vec<_>>();
    assert_eq!(values(1), [Some(100), Some(101)]);
    assert_eq!(values(2), [Some(100), Some(101)]);
    assert_eq!(s.list(2).map(|l| (l.len(), l.stride())), Some((3, 4)));
    let generic = s.structs(3);
    assert_eq!(generic.iter().map(Struct::label).collect::<Vec<_>>(), ["ONE", "TWO"]);
    assert_eq!((generic[0].u32(5), generic[1].u32(6)), (Some(100), Some(101)));
    assert!(s.has_list(1) && !s.has_list(9));
}

/// A list of numbers shall be given as the file's own bytes, of exactly the element type asked, and a Vector3's
/// element shall take sixteen bytes.
#[test]
fn a_list_of_numbers_is_the_files_own_bytes_and_a_vector3_element_is_sixteen() {
    let mut data = words(&[8, 20]); // two lists
    data.extend_from_slice(&words(&[2, 7, 9])); // +8: two U32
    data.extend_from_slice(&1u32.to_le_bytes()); // +20: one Vector3 in 16 bytes
    for v in [1.0f32, 2.0, 3.0, 99.0] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    let bytes = file(
        &[Shape {
            label: b"LIST",
            size: 8,
            fields: vec![(1, Type::U32 as u16, LIST, 0), (2, Type::Vector3 as u16, LIST, 4)],
        }],
        &data,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!(s.numbers(1), [7, 9]);
    assert_eq!(s.list_bytes(1, Type::U32).map(<[u8]>::len), Some(8));
    assert!(s.list_bytes(1, Type::S32).is_none());
    assert_eq!(s.list_bytes(2, Type::Vector3).map(<[u8]>::len), Some(16));
    assert!(matches!(s.list(2).and_then(|l| l.get(0)), Some(Value::Vector3(v)) if v == [1.0, 2.0, 3.0]));
}

/// A generic field shall name its value's type in its own eight bytes, the value following them or, with the
/// reference flag, at the data offset held there.
#[test]
fn a_generic_field_names_its_values_type_and_follows_its_reference() {
    // 1: generic, in place, an S32 of -3. 2: generic by reference, an F32 at data + 16.
    let mut data = words(&[
        u32::from(Type::S32 as u16),
        (-3i32) as u32,
        u32::from(Type::F32 as u16),
        16,
    ]);
    data.extend_from_slice(&2.5f32.to_le_bytes());
    let bytes = file(
        &[Shape {
            label: b"VAR ",
            size: 16,
            fields: vec![(1, GENERIC, 0, 0), (2, GENERIC, REFERENCE, 8)],
        }],
        &data,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!((s.i32(1), s.u32(1), s.int(1)), (Some(-3), None, Some(-3)));
    assert_eq!((s.f32(2), s.i32(2), s.int(2)), (Some(2.5), None, None));
}

/// A talk-table string shall be its id and the offset of a text of its own, a text word of zero meaning none.
#[test]
fn a_talk_table_string_is_its_id_and_a_text_word_of_zero_is_no_text() {
    let bytes = file(
        &[Shape {
            label: b"NAME",
            size: 8,
            fields: vec![(1, Type::TlkString as u16, 0, 0)],
        }],
        &words(&[1234, 0]),
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root().unwrap();
    assert_eq!(s.tlk(1), Some(TlkString { strref: 1234, text: 0 }));
    assert_eq!(s.tlk_text(1).as_deref(), Some(""));
}

/// The reader shall refuse, with an error and no panic, bytes cut short of the header, a console's file, a V4.1
/// file with shared strings, a template count or a data offset past the end; and a list whose count runs past the
/// bytes, or a value past them, shall read as nothing.
#[test]
fn a_file_cut_short_or_not_for_the_pc_is_refused_and_a_list_past_the_end_is_none() {
    let good = file(
        &[Shape {
            label: b"TOP ",
            size: 8,
            fields: vec![(1, Type::U32 as u16, LIST, 0), (2, Type::U64 as u16, 0, 4)],
        }],
        &words(&[4, 1_000_000]),
    );
    assert!(File::parse(&good[..10]).is_err());
    assert!(File::parse(b"GFF V3.2UTC ").is_err());
    let mut console = good.clone();
    console[8..12].copy_from_slice(b"X360");
    assert_eq!(File::parse(&console).err().map(|e| e.at), Some(8));
    let mut many = good.clone();
    many[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(File::parse(&many).is_err());
    let mut far = good.clone();
    far[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(File::parse(&far).is_err());
    let mut shared = Vec::new();
    shared.extend_from_slice(b"GFF V4.1PC  TESTV0.1");
    shared.extend_from_slice(&words(&[0, 5, 0, 36]));
    assert_eq!(File::parse(&shared).err().map(|e| e.at), Some(24));

    let f = File::parse(&good).unwrap();
    let s = f.root().unwrap();
    // The list at data + 4 counts a million elements in a file of a few bytes; the U64 at +4 has four bytes left.
    assert!(s.list(1).is_none() && s.numbers(1).is_empty());
    assert_eq!(s.u64(2), None);
}

#[test]
fn rejects_zero_stride_huge_list_count_and_template_field_amplification() {
    // A zero-sized child struct template with list count u32::MAX must be rejected instead of yielding 4B elements.
    let zero_stride = file(
        &[
            Shape {
                label: b"TOP ",
                size: 4,
                fields: vec![(1, 1, LIST | STRUCT, 0)],
            },
            Shape {
                label: b"ZERO",
                size: 0,
                fields: vec![],
            },
        ],
        &words(&[4, u32::MAX]),
    );
    let parsed = File::parse(&zero_stride).unwrap();
    let root = parsed.root().unwrap();
    assert!(root.list(1).is_none());
    assert!(root.structs(1).is_empty());

    // Templates pointing at an out-of-bounds field_offset must fail cleanly without panicking.
    let mut bad_offset = zero_stride.clone();
    // Template 0 starts at offset 28: label (4), field_count (4), field_offset (4), size (4).
    bad_offset[36..40].copy_from_slice(&(u32::MAX - 4).to_le_bytes());
    assert!(File::parse(&bad_offset).is_err());

    // Cumulative field amplification across many templates pointing at the same field array must hit the budget.
    let mut amp = Vec::new();
    let template_count = 300u32;
    let fields_per_template = 300u32; // 90_000 total fields > 65_536 budget
    let fields_offset = 28 + template_count * 16;
    let data_offset = fields_offset + fields_per_template * 12;
    amp.extend_from_slice(b"GFF V4.0PC  TESTV0.1");
    amp.extend_from_slice(&template_count.to_le_bytes());
    amp.extend_from_slice(&data_offset.to_le_bytes());
    for _ in 0..template_count {
        amp.extend_from_slice(b"DUP ");
        amp.extend_from_slice(&fields_per_template.to_le_bytes());
        amp.extend_from_slice(&fields_offset.to_le_bytes());
        amp.extend_from_slice(&4u32.to_le_bytes());
    }
    for j in 0..fields_per_template {
        amp.extend_from_slice(&j.to_le_bytes());
        amp.extend_from_slice(&u32::from(Type::U32 as u16).to_le_bytes());
        amp.extend_from_slice(&0u32.to_le_bytes());
    }
    amp.extend_from_slice(&0u32.to_le_bytes());
    assert!(File::parse(&amp).is_err());
}

#[test]
fn proof_gff4_binary_search_does_not_rescue_unsorted_labels() {
    // Gff4::TemplateView::FindFieldById (0x004D5230) starts at index 0 for two fields.
    // Searching for 7 sees 9 and moves hi to -1, even though slot 1 contains 7.
    let shape = Shape {
        label: b"ROOT",
        size: 8,
        fields: vec![(9, Type::U32 as u16, 0, 0), (7, Type::U32 as u16, 0, 4)],
    };
    let bytes = file(&[shape], &words(&[13, 42]));
    let f = File::parse(&bytes).unwrap();
    assert_eq!(f.root().unwrap().u32(7), None);
}
