use super::file::{FIELD_SIZE, HEADER_SIZE, LABEL_SIZE, STRUCT_SIZE};
use super::*;

/// A test file's field: its label, its type, and its word (the value, an index or an offset).
type FieldOf = (&'static str, Type, u32);

/// A V3.2 file: the header, then the six sections one after another. `structs` are (id, the fields' indices).
fn file(structs: &[(u32, Vec<u32>)], fields: &[FieldOf], data: &[u8], lists: &[u8]) -> Vec<u8> {
    let mut labels: Vec<&str> = Vec::new();
    let mut field_bytes = Vec::new();
    for (label, kind, word) in fields {
        let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
            labels.push(*label);
            labels.len() - 1
        });
        field_bytes.extend_from_slice(&(*kind as u32).to_le_bytes());
        field_bytes.extend_from_slice(&(index as u32).to_le_bytes());
        field_bytes.extend_from_slice(&word.to_le_bytes());
    }
    let mut label_bytes = Vec::new();
    for label in &labels {
        let mut padded = [0u8; LABEL_SIZE];
        padded[..label.len()].copy_from_slice(label.as_bytes());
        label_bytes.extend_from_slice(&padded);
    }
    let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
    for (id, of) in structs {
        struct_bytes.extend_from_slice(&id.to_le_bytes());
        let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
        if of.len() != 1 {
            for index in of {
                indices.extend_from_slice(&index.to_le_bytes());
            }
        }
        struct_bytes.extend_from_slice(&word.to_le_bytes());
        struct_bytes.extend_from_slice(&(of.len() as u32).to_le_bytes());
    }
    let parts: [(&[u8], usize); 6] = [
        (struct_bytes.as_slice(), STRUCT_SIZE),
        (field_bytes.as_slice(), FIELD_SIZE),
        (label_bytes.as_slice(), LABEL_SIZE),
        (data, 1),
        (indices.as_slice(), 1),
        (lists, 1),
    ];
    let mut out = b"UTC V3.2".to_vec();
    let mut at = HEADER_SIZE;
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

/// The header shall give the file's type and version, and the top struct shall be the first, its fields named by
/// the file's own labels: one field in the struct's own word, several through the field indices.
#[test]
fn the_top_struct_is_the_first_and_its_fields_carry_the_files_labels() {
    let bytes = file(
        &[(0xFFFF_FFFF, vec![0, 1]), (7, vec![2])],
        &[
            ("Tag", Type::Dword, 5),
            ("Inner", Type::Struct, 1),
            ("Value", Type::Int, (-2i32) as u32),
        ],
        &[],
        &[],
    );
    let f = File::parse(&bytes).unwrap();
    assert_eq!((f.file_type(), f.version(), f.struct_count()), ("UTC", "V3.2", 2));
    let root = f.root();
    assert_eq!(
        root.fields().iter().map(|x| x.label).collect::<Vec<_>>(),
        ["Tag", "Inner"]
    );
    assert_eq!(
        (root.u32("Tag"), root.i32("Tag"), root.u32("None")),
        (Some(5), None, None)
    );
    let inner = root.child("Inner").unwrap();
    assert_eq!(
        (inner.id(), inner.index(), inner.i32("Value"), inner.int("Value")),
        (7, 1, Some(-2), Some(-2))
    );
}

/// A field wider than 32 bits shall be read from the field data at its offset: a String and a Void after a 32-bit
/// length, a ResRef after a byte's, a 64-bit number and a Double as eight bytes, a Vector as three floats; and a
/// LocString shall give its reference and its own strings by language.
#[test]
fn a_wide_field_is_read_from_the_field_data_at_its_offset() {
    let mut data = Vec::new();
    data.extend_from_slice(&3u32.to_le_bytes()); // 0: a String
    data.extend_from_slice(b"abc");
    data.extend_from_slice(&[2, b'h', b'i']); // 7: a ResRef
    data.extend_from_slice(&(-9i64).to_le_bytes()); // 10: an Int64
    for v in [1.0f32, 2.0, 3.0] {
        data.extend_from_slice(&v.to_le_bytes()); // 18: a Vector
    }
    // 30: a LocString: size, reference 77, one string of language 4, "yo".
    for word in [18u32, 77, 1, 4, 2] {
        data.extend_from_slice(&word.to_le_bytes());
    }
    data.extend_from_slice(b"yo");
    let bytes = file(
        &[(0, vec![0, 1, 2, 3, 4])],
        &[
            ("Name", Type::String, 0),
            ("Res", Type::ResRef, 7),
            ("Big", Type::Int64, 10),
            ("At", Type::Vector, 18),
            ("Loc", Type::LocString, 30),
        ],
        &data,
        &[],
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root();
    assert_eq!(s.string("Name"), Some(&b"abc"[..]));
    assert_eq!((s.resref("Res"), s.string("Res")), (Some(&b"hi"[..]), None));
    assert_eq!(s.text("Res").as_deref(), Some("hi"));
    assert_eq!((s.i64("Big"), s.int("Big"), s.u64("Big")), (Some(-9), Some(-9), None));
    assert_eq!(s.vector("At"), Some([1.0, 2.0, 3.0]));
    let loc = s.loc("Loc").unwrap();
    assert_eq!((loc.strref, loc.strings), (77, vec![(4, &b"yo"[..])]));
    assert_eq!(s.loc_strref("Loc"), Some(loc.strref));
    assert_eq!(s.loc_strref("Name"), None);
}

/// A List field shall be a count of struct indices in the list indices, its structs given in order, an entry that
/// names no struct left out, and one entry readable alone.
#[test]
fn a_list_is_a_count_of_struct_indices_and_an_entry_naming_no_struct_is_left_out() {
    let mut lists = Vec::new();
    for word in [3u32, 1, 99, 2] {
        lists.extend_from_slice(&word.to_le_bytes());
    }
    let bytes = file(
        &[(0, vec![0]), (10, vec![1, 3, 99]), (20, vec![2])],
        &[
            ("Items", Type::List, 0),
            ("N", Type::Byte, 1),
            ("N", Type::Byte, 2),
            ("Extra", Type::Byte, 3),
        ],
        &[],
        &lists,
    );
    let f = File::parse(&bytes).unwrap();
    let s = f.root();
    assert_eq!(s.list_len("Items"), 3);
    assert_eq!(
        s.list("Items").iter().map(|x| (x.id(), x.u8("N"))).collect::<Vec<_>>(),
        [(10, Some(1)), (20, Some(2))]
    );
    assert_eq!(
        s.map_list("Items", |entry| (entry.id(), entry.u8("N"), entry.u8("Extra")))
            .collect::<Vec<_>>(),
        [(10, Some(1), Some(3)), (20, Some(2), None)]
    );
    assert_eq!(s.list_item("Items", 2).map(|x| x.id()), Some(20));
    assert!(s.list_item("Items", 1).is_none() && s.list_item("Items", 3).is_none());
}

#[test]
fn a_partial_field_index_at_the_end_of_the_section_is_ignored() {
    let mut bytes = file(
        &[(0, vec![0, 1])],
        &[("N ", Type::Byte, 1), ("N", Type::Int, 2)],
        &[],
        &[],
    );
    bytes[44..48].copy_from_slice(&7u32.to_le_bytes());
    let root = File::parse(&bytes).unwrap().root();
    assert_eq!(root.fields().len(), 1);
    assert_eq!(root.u8("N"), Some(1));
    assert_eq!(root.i32("N"), None);
}

/// The reader shall refuse, with an error and no panic, bytes shorter than the header, another version, a file
/// with no struct and a section that lies outside the bytes; and a field whose value lies outside the field data,
/// or a list whose count runs past the list indices, shall read as nothing.
#[test]
fn a_file_cut_short_or_with_a_section_outside_it_is_refused_and_a_value_outside_is_none() {
    let mut lists = Vec::new();
    for word in [1_000_000u32, 0] {
        lists.extend_from_slice(&word.to_le_bytes());
    }
    let good = file(
        &[(0, vec![0, 1])],
        &[("Name", Type::String, 400), ("Items", Type::List, 0)],
        &[1, 2, 3, 4],
        &lists,
    );
    assert!(File::parse(&good[..40]).is_err());
    let mut version = good.clone();
    version[4..8].copy_from_slice(b"V4.0");
    assert_eq!(File::parse(&version).err().map(|e| e.at), Some(4));
    let mut empty = good.clone();
    empty[12..16].copy_from_slice(&0u32.to_le_bytes());
    assert!(File::parse(&empty).is_err());
    let mut outside = good.clone();
    outside[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(File::parse(&outside).is_err());
    assert!(File::parse(&good[..good.len() - 1]).is_err());

    let f = File::parse(&good).unwrap();
    let s = f.root();
    assert_eq!((s.string("Name"), s.list_len("Items")), (None, 0));
    assert!(s.list("Items").is_empty());
}

#[test]
fn proof_field_lookup_stops_on_invalid_index() {
    // CResGFF::FindFieldIndex (0x00A36A90) stops at the first null GetStructField.
    // An otherwise readable field after the broken index cannot override its default.
    let fields = [("Unused", Type::Byte, 0), ("Plot", Type::Byte, 1)];
    let bytes = file(&[(u32::MAX, vec![99, 1])], &fields, &[], &[]);
    assert_eq!(File::parse(&bytes).unwrap().root().u8("Plot"), None);
}

#[test]
fn proof_locstring_requires_declared_size() {
    // CResGFF::ReadFieldCExoLocString (0x00A37300) rejects a field whose declared
    // size plus the size word exceeds the bytes left, before reading the StrRef.
    let data: Vec<u8> = [32u32, 73, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let bytes = file(&[(u32::MAX, vec![0])], &[("Name", Type::LocString, 0)], &data, &[]);
    let root = File::parse(&bytes).unwrap().root();
    assert_eq!(root.loc("Name").map(|l| l.strref), None);
}
