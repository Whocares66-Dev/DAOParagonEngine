mod gff4_has_field_tests {
    use crate::Gff4;

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    pub(super) const U32: u32 = crate::Element::U32 as u32;

    pub(super) type Field = (u32, u32, u32);

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    pub(super) fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in *list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// The top struct (template 0) lists fields 100 and 101 and two struct fields: 200, a struct of the empty template
    /// 1, and 300, a struct of template 5, which the file does not have. Field 100 holds 7 and field 101 holds 0.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (100, U32, 0),
            (101, U32, 4),
            (200, 1 | (STRUCT << 16), 8),
            (300, 5 | (STRUCT << 16), 12),
        ];
        let mut data = Vec::new();
        for v in [7u32, 0, 0, 0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let empty: &[Field] = &[];
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"EMPT", 4, empty)], &data)).expect("a GFF4 file")
    }

    /// `Gff4::BlockRef::HasField` (0x004D9F90): a field the struct's template lists is found (`FindFieldById`
    /// 0x004D5230 gives its entry), wherever it sits in the template's field list.
    #[test]
    fn a_field_the_template_lists_is_there() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(100), Some(7));
        assert!(root.child(200).is_some());
    }

    /// `HasField` (0x004D9F90): an id the template does not list is not there, even next to ids it does list. The
    /// compare is an exact 32-bit equality (0x004D5288).
    #[test]
    fn an_id_the_template_does_not_list_is_absent() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(99), None);
        assert_eq!(root.int(102), None);
        assert_eq!(root.int(100 | 0x1_0000), None);
        assert_eq!(root.int(u32::MAX), None);
    }

    /// `HasField` (0x004D9F90): a struct whose template has no fields has none of them (`FindFieldById` returns null at
    /// 0x004D523F / 0x004D5255).
    #[test]
    fn a_template_with_no_fields_has_none() {
        let file = sample();
        let empty = file
            .root()
            .and_then(|r| r.child(200))
            .expect("the struct of the empty template");
        assert_eq!(empty.label(), "EMPT");
        for id in [0, 100, 101, 200, 300] {
            assert_eq!(empty.int(id), None);
            assert!(empty.child(id).is_none());
        }
    }

    /// `HasField` (0x004D9F90): a template index past the file's templates reads as the empty default template
    /// (`GetTemplateView` 0x004D9D77, 0x00C1D050), so nothing can be found through it; a file with no templates has no
    /// struct.
    #[test]
    fn a_template_the_file_does_not_have_has_no_fields() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert!(root.child(300).is_none());
        let none = Gff4::parse(&file(&[], &[])).expect("a GFF4 file with no templates");
        assert!(none.root().is_none());
    }

    /// `HasField` (0x004D9F90): the answer is the template's, not the value's. A listed field holding 0 is there just
    /// as one holding 7 is.
    #[test]
    fn a_field_holding_zero_is_still_there() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(101), Some(0));
    }
}

#[cfg(test)]
mod gff4_flat_ref_template_view_tests {
    //! `Gff4::FlatRef::GetTemplateView` (0x00A2AE90): a struct reference reads through its file's template at the index
    //! it carries (`File::GetTemplateView` 0x004D9D50), or through the empty default template (0x00C1D050) where the
    //! file has no template at that index.
    use super::gff4_has_field_tests::{Field, file};
    use crate::Gff4;

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    const U32: u32 = crate::Element::U32 as u32;

    /// The root's struct fields: of template 1, of template 2, of template 3 (the file's template count, the first
    /// index it lacks) and of template 4.
    const FIRST: u32 = 10;
    const SECOND: u32 = 11;
    const AT_COUNT: u32 = 12;
    const PAST_COUNT: u32 = 13;
    /// The two element templates' field ids.
    const A: u32 = 100;
    const B: u32 = 101;

    /// Three templates: the root (20 bytes), FRST (4 bytes: A at 0) and SCND (8 bytes: B at 0, A at 4). The root holds
    /// a FRST at 0, a SCND at 4, and structs of templates 3 and 4 at 12 and 16. The data words are 7, 8, 9, 0, 0, so
    /// FRST's A is 7, SCND's B is 8 and SCND's A is 9.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (FIRST, 1 | (STRUCT << 16), 0),
            (SECOND, 2 | (STRUCT << 16), 4),
            (AT_COUNT, 3 | (STRUCT << 16), 12),
            (PAST_COUNT, 4 | (STRUCT << 16), 16),
        ];
        let first: &[Field] = &[(A, U32, 0)];
        let second: &[Field] = &[(B, U32, 0), (A, U32, 4)];
        let data: Vec<u8> = [7u32, 8, 9, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        Gff4::parse(&file(
            &[(b"ROOT", 20, root), (b"FRST", 4, first), (b"SCND", 8, second)],
            &data,
        ))
        .expect("a GFF4 file")
    }

    /// The view is of the file's template at the reference's own index (templates + index * 0x20 at 0x004D9D6E): each
    /// struct reads the fields its template lists, at that template's offsets, and none of another template's.
    #[test]
    fn get_template_view_0x00a2ae90_a_struct_reads_through_its_own_template() {
        let f = sample();
        let root = f.root().expect("the top struct");
        assert_eq!(root.label(), "ROOT");
        assert_eq!(root.int(A), None);
        let first = root.child(FIRST).expect("the FRST struct");
        assert_eq!(first.label(), "FRST");
        assert_eq!(first.int(A), Some(7));
        assert_eq!(first.int(B), None);
        let second = root.child(SECOND).expect("the SCND struct");
        assert_eq!(second.label(), "SCND");
        assert_eq!(second.int(B), Some(8));
        assert_eq!(second.int(A), Some(9));
    }

    /// An index at or past the file's template count (JNC at 0x004D9D6C: the count itself is already out) reads as the
    /// empty default template (0x004D9D77), so nothing is found through it.
    #[test]
    fn get_template_view_0x00a2ae90_an_index_the_file_lacks_finds_nothing() {
        let f = sample();
        let root = f.root().expect("the top struct");
        for label in [AT_COUNT, PAST_COUNT] {
            if let Some(s) = root.child(label) {
                for id in [A, B, FIRST, SECOND] {
                    assert_eq!(s.int(id), None);
                    assert!(s.child(id).is_none());
                }
            }
        }
    }

    /// A file with no templates (JZ at 0x004D9D5C) has only the empty default template, so nothing is found in it: it
    /// has no struct with a field.
    #[test]
    fn get_template_view_0x00a2ae90_a_file_with_no_templates_has_no_fields() {
        let none = Gff4::parse(&file(&[], &[])).expect("a GFF4 file with no templates");
        if let Some(root) = none.root() {
            for id in [A, B, FIRST, SECOND] {
                assert_eq!(root.int(id), None);
                assert!(root.child(id).is_none());
            }
        }
    }
}

#[cfg(test)]
mod gff4_struct_list_element_tests {
    //! `Gff4::BlockRef::GetStructListElement` (0x004DB2E0): element i of a struct list is at the list's offset + 4 + i
    //! times the element's size (`GetTypeSize` 0x004DA630), a struct of the list's template.
    use super::gff4_has_field_tests::{Field, file};
    use crate::Gff4;

    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib
    /// dao/core/Gff4.h `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: an unsigned 32-bit number and a generic field, each element naming its own type (DAOLib
    /// dao/core/Gff4.h `Type::U32`, `Type::Generic`).
    const U32: u32 = crate::Element::U32 as u32;
    const GENERIC: u32 = 0xFFFF;
    /// What a list's slot holds when the struct has no list (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;

    /// The root's lists: of structs in place, of struct references, one with no data, and a generic list of references.
    const IN_PLACE: u32 = 10;
    const REFERENCES: u32 = 11;
    const ABSENT: u32 = 12;
    const GENERIC_REFERENCES: u32 = 13;
    /// The element template's fields.
    const A: u32 = 100;
    const B: u32 = 101;
    /// The element template's index.
    const ELEM: u32 = 1;

    /// The root (16 bytes) holds the four lists. The in-place list (at 16) holds three 8-byte ELEMs, (1, 10), (2, 20),
    /// (3, 30). The two ELEMs (5, 50) at 76 and (6, 60) at 84 are what the reference list (at 44, slots 84 then 76) and
    /// the generic list (at 56, each element a type word then the slot: 76 then 84) refer to.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (IN_PLACE, ELEM | ((LIST | STRUCT) << 16), 0),
            (REFERENCES, ELEM | ((LIST | STRUCT | REFERENCE) << 16), 4),
            (ABSENT, ELEM | ((LIST | STRUCT) << 16), 8),
            (GENERIC_REFERENCES, GENERIC | ((LIST | REFERENCE) << 16), 12),
        ];
        let elem: &[Field] = &[(A, U32, 0), (B, U32, 4)];
        let generic_elem = ELEM | (STRUCT << 16);
        #[rustfmt::skip]
        let words: &[u32] = &[
            16, 44, NULL, 56,
            3, 1, 10, 2, 20, 3, 30,
            2, 84, 76,
            2, generic_elem, 76, generic_elem, 84,
            5, 50,
            6, 60,
        ];
        let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"ELEM", 8, elem)], &data)).expect("a GFF4 file")
    }

    fn pairs(file: &Gff4, label: u32) -> Vec<(Option<i64>, Option<i64>)> {
        let root = file.root().expect("the top struct");
        root.list(label).iter().map(|e| (e.int(A), e.int(B))).collect()
    }

    /// Element i of a list of structs in place is at the list + 4 + i * the template's size (IMUL at 0x004DB311,
    /// `GetStructSize` 0x004D51F0, ADD 4 at 0x004DB327): the count is skipped and each element reads its own fields.
    #[test]
    fn get_struct_list_element_0x004db2e0_in_place_elements_are_a_template_size_apart() {
        let f = sample();
        assert_eq!(
            pairs(&f, IN_PLACE),
            [(Some(1), Some(10)), (Some(2), Some(20)), (Some(3), Some(30))]
        );
    }

    /// A reference list's slots are 4 apart (`GetTypeSize` 0x004DA64E) and each element is the struct its slot gives,
    /// in the slots' order, not the structs' order in the file.
    #[test]
    fn get_struct_list_element_0x004db2e0_a_reference_element_is_the_struct_its_slot_gives() {
        let f = sample();
        assert_eq!(pairs(&f, REFERENCES), [(Some(6), Some(60)), (Some(5), Some(50))]);
    }

    /// A generic reference list's elements are 8 apart, a type word then the slot (`GetTypeSize` 0x004DA65B: 4 + 4 for
    /// type 0xFFFF).
    #[test]
    fn get_struct_list_element_0x004db2e0_generic_reference_elements_are_8_apart() {
        let f = sample();
        assert_eq!(
            pairs(&f, GENERIC_REFERENCES),
            [(Some(5), Some(50)), (Some(6), Some(60))]
        );
    }

    /// Each element is a struct of the list's template (the list's type word kept at 0x004DB316): it reads that
    /// template's fields and none of the root's.
    #[test]
    fn get_struct_list_element_0x004db2e0_an_element_is_of_the_lists_template() {
        let f = sample();
        let root = f.root().expect("the top struct");
        for label in [IN_PLACE, REFERENCES] {
            let elements = root.list(label);
            assert!(!elements.is_empty());
            for e in elements {
                assert_eq!(e.label(), "ELEM");
                assert!(e.int(A).is_some());
                assert!(e.list(IN_PLACE).is_empty());
            }
        }
    }

    /// A list with no data block (`FindChild` 0x004D9DB0 finds none, JZ at 0x004DB2FE) gives an empty reference: no
    /// element at all.
    #[test]
    fn get_struct_list_element_0x004db2e0_a_list_with_no_block_gives_nothing() {
        let f = sample();
        let root = f.root().expect("the top struct");
        assert!(root.list(ABSENT).is_empty());
    }
}

#[cfg(test)]
mod gff4_root_ref_tests {
    //! `Gff4::File::GetRootRef` (0x004DAAA0): the root is the file's own, at offset 0 of its data, typed by the label
    //! of template 0.
    use super::gff4_has_field_tests::{Field, U32, file};
    use crate::Gff4;

    /// The data block as little-endian 32-bit numbers.
    fn data(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// The root's struct type is template 0's label (`GetTemplateViewRef(0)` at 0x004DAAAD, `GetLabel` at 0x004DAAB6),
    /// whatever that label is and wherever a template named ROOT sits.
    #[test]
    fn the_root_is_labelled_by_template_zero() {
        let fields: &[Field] = &[(100, U32, 0)];
        let first =
            Gff4::parse(&file(&[(b"ROOT", 4, fields), (b"OTHR", 4, fields)], &data(&[1]))).expect("a GFF4 file");
        assert_eq!(first.root().expect("the root").label(), "ROOT");
        let swapped =
            Gff4::parse(&file(&[(b"OTHR", 4, fields), (b"ROOT", 4, fields)], &data(&[1]))).expect("a GFF4 file");
        assert_eq!(swapped.root().expect("the root").label(), "OTHR");
    }

    /// `GetLabel` (0x004D51D0) reads the template's own label, which a template with no fields still has: the view's
    /// first-field pointer (0x004D9D2B) plays no part.
    #[test]
    fn a_root_template_with_no_fields_keeps_its_label() {
        let none: &[Field] = &[];
        let gff = Gff4::parse(&file(&[(b"PSAV", 4, none)], &data(&[0]))).expect("a GFF4 file");
        let root = gff.root().expect("the root");
        assert_eq!(root.label(), "PSAV");
        assert_eq!(root.int(100), None);
    }

    /// The root's offset is 0 (0x004DAAC6): its fields are read from the start of the data block, each at its own
    /// offset from there.
    #[test]
    fn the_root_starts_at_the_start_of_the_data() {
        let fields: &[Field] = &[(100, U32, 0), (101, U32, 4)];
        let gff = Gff4::parse(&file(&[(b"ROOT", 8, fields)], &data(&[9, 5]))).expect("a GFF4 file");
        let root = gff.root().expect("the root");
        assert_eq!(root.int(100), Some(9));
        assert_eq!(root.int(101), Some(5));
    }

    /// The root names the file it was taken from (this+0x30 stored at 0x004DAAC4): two files of the same layout give
    /// roots that each read their own data.
    #[test]
    fn the_root_reads_its_own_file() {
        let fields: &[Field] = &[(100, U32, 0)];
        let a = Gff4::parse(&file(&[(b"ROOT", 4, fields)], &data(&[3]))).expect("a GFF4 file");
        let b = Gff4::parse(&file(&[(b"ROOT", 4, fields)], &data(&[8]))).expect("a GFF4 file");
        assert_eq!(a.root().expect("a's root").int(100), Some(3));
        assert_eq!(b.root().expect("b's root").int(100), Some(8));
    }
}

#[cfg(test)]
mod gff4_get_uint8_tests {
    //! `Gff4::BlockRef::GetUInt8` (0x0062AB60): a field the struct's template lists answers its byte in the struct's
    //! data; one it does not list answers the caller's default. Here the reader is
    //! [`Gff4Node::int`](crate::Gff4Node::int) and the caller gives the default where it answers `None`, as
    //! [`get_uint8`] does.
    use super::gff4_has_field_tests::{Field, file};
    use crate::{Gff4, Gff4Node};

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned byte (`Element::U8`).
    const U8: u32 = crate::Element::U8 as u32;

    /// The read as the exe's callers make it: the field's byte, or the default handed in.
    fn get_uint8(node: &Gff4Node<'_>, field: u32, default: u8) -> u8 {
        node.int(field).map_or(default, |v| v as u8)
    }

    /// The top struct lists byte fields 100, 101 and 102 at offsets 0, 1 and 3, and at offset 4 field 200, a struct of
    /// template 1, which lists byte fields 100, 103 and 104 at offsets 0, 2 and 3 of its own.
    fn sample() -> Gff4 {
        let root: &[Field] = &[(100, U8, 0), (101, U8, 1), (102, U8, 3), (200, 1 | (STRUCT << 16), 4)];
        let item: &[Field] = &[(100, U8, 0), (103, U8, 2), (104, U8, 3)];
        let data = [0x11, 0x22, 0x00, 0x33, 0x44, 0x00, 0x55, 0xFF];
        Gff4::parse(&file(&[(b"ROOT", 8, root), (b"ITEM", 4, item)], &data)).expect("a GFF4 file")
    }

    /// A listed field answers the byte stored for it (0x0062AB8A to 0x0062AB9D), whatever default the caller passed and
    /// wherever the field sits in the template.
    #[test]
    fn get_uint8_0x0062ab60_a_listed_field_answers_its_byte() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert_eq!(get_uint8(&root, 100, 9), 0x11);
        assert_eq!(get_uint8(&root, 101, 9), 0x22);
        assert_eq!(get_uint8(&root, 102, 9), 0x33);
    }

    /// A field the template does not list answers the caller's default (`JZ` at 0x0062AB88, the byte read at
    /// 0x0062ABAD), whichever default that is, even next to fields the template lists.
    #[test]
    fn get_uint8_0x0062ab60_an_unlisted_field_answers_the_default() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert_eq!(get_uint8(&root, 103, 9), 9);
        assert_eq!(get_uint8(&root, 99, 0), 0);
        assert_eq!(get_uint8(&root, 99, 0xFF), 0xFF);
    }

    /// The byte is read at the struct's own offset plus the field's (`ADD ECX,EAX` at 0x0062AB98): a struct that starts
    /// 4 bytes into the data reads its fields from there, not from the top struct's bytes, and by its own template.
    #[test]
    fn get_uint8_0x0062ab60_the_byte_is_at_the_structs_offset_plus_the_fields() {
        let gff = sample();
        let item = gff.root().and_then(|r| r.child(200)).expect("the inner struct");
        assert_eq!(get_uint8(&item, 100, 9), 0x44);
        assert_eq!(get_uint8(&item, 103, 9), 0x55);
        // 101 is the top struct's field, not this template's.
        assert_eq!(get_uint8(&item, 101, 9), 9);
    }

    /// The answer is the template's, then the data's: a listed field holding 0 answers 0, not the default (the default
    /// is read only on the `JZ` at 0x0062AB88).
    #[test]
    fn get_uint8_0x0062ab60_a_listed_field_holding_zero_answers_zero() {
        let zero: &[Field] = &[(100, U8, 0)];
        let gff = Gff4::parse(&file(&[(b"ROOT", 4, zero)], &[0, 7, 7, 7])).expect("a GFF4 file");
        assert_eq!(get_uint8(&gff.root().expect("the top struct"), 100, 9), 0);
    }

    /// The byte is unsigned (`uchar`, `MOV AL` at 0x0062A1AB): 0xFF answers 255, not -1.
    #[test]
    fn get_uint8_0x0062ab60_the_byte_is_unsigned() {
        let gff = sample();
        let item = gff.root().and_then(|r| r.child(200)).expect("the inner struct");
        assert_eq!(item.int(104), Some(255));
        assert_eq!(get_uint8(&item, 104, 9), 0xFF);
    }
}
