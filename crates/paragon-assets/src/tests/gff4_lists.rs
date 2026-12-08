mod gff4_get_list_element_dword_tests {
    //! `Gff4::BlockRef::GetListElementDword` (0x0067D330): element n of a struct's 32-bit list, as its raw bits; 0
    //! where the struct has no list or the element lies past it. Paragon reads the list whole
    //! ([`crate::Gff4Node::numbers`]).
    use crate::{Element, Gff4, Gff4Node};

    /// A GFF4 field's flag: the field holds a list (DAOLib dao/core/Gff4.h `kList`).
    const LIST: u32 = 0x8000;
    /// A GFF4 field's types: unsigned and signed 32-bit numbers (`Element::U32`, `Element::S32`).
    const U32: u32 = Element::U32 as u32;
    const S32: u32 = Element::S32 as u32;
    /// What a list's slot holds when the struct has no list (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;
    /// The list fields of the top struct [`with_list`] writes.
    const VALUES: u32 = 100;
    const MISSING: u32 = 101;

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    fn file(templates: &[(&[u8; 4], u32, &[(u32, u32, u32)])], data: &[u8]) -> Vec<u8> {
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

    /// A file whose top struct has field [`VALUES`], a list of `element` holding `values` (no list where `None`), and
    /// field [`MISSING`], a list slot holding [`NULL`].
    fn with_list(element: u32, values: Option<&[u32]>) -> Gff4 {
        let root: &[(u32, u32, u32)] = &[
            (VALUES, element | (LIST << 16), 0),
            (MISSING, element | (LIST << 16), 4),
        ];
        let mut data = Vec::new();
        data.extend(values.map_or(NULL, |_| 8).to_le_bytes());
        data.extend(NULL.to_le_bytes());
        if let Some(values) = values {
            data.extend((values.len() as u32).to_le_bytes());
            for v in values {
                data.extend(v.to_le_bytes());
            }
        }
        Gff4::parse(&file(&[(b"ROOT", 8, root)], &data)).expect("a GFF4 file")
    }

    fn root(file: &Gff4) -> Gff4Node<'_> {
        file.root().expect("the top struct")
    }

    /// A list the struct does not have gives nothing (FindChild 0x004D9DB0 finds no block; 0x0067D380 returns 0): a
    /// slot holding the null offset, and a field the template does not list.
    #[test]
    fn get_list_element_dword_0x0067d330_a_list_the_struct_lacks_gives_nothing() {
        let file = with_list(U32, None);
        let root = root(&file);
        assert!(root.numbers(VALUES).is_empty());
        assert!(root.numbers(MISSING).is_empty());
        assert!(root.numbers(999).is_empty());
    }

    /// Element n is the little-endian value at 4 + 4n in the list's block, past its count (0x0067D361, 0x0067D36C).
    #[test]
    fn get_list_element_dword_0x0067d330_element_n_is_the_nth_value_past_the_count() {
        let file = with_list(U32, Some(&[7, 0x0102_0304, 0]));
        let list = root(&file).numbers(VALUES);
        assert_eq!(list[0], 7);
        assert_eq!(list[1], 0x0102_0304);
        assert_eq!(list[2], 0);
    }

    /// The stride is the element type's size (GetTypeSize 0x004DA630): a U32 and an S32 list both step 4 bytes, so each
    /// element is its own value, in the list's order.
    #[test]
    fn get_list_element_dword_0x0067d330_u32_and_s32_lists_step_four_bytes() {
        let values = [10, 20, 30, 40];
        for element in [U32, S32] {
            let file = with_list(element, Some(&values));
            assert_eq!(root(&file).numbers(VALUES), values);
        }
    }

    /// An element past the list: `ReadUint32Checked` (0x00479A90) answers 0 when the element's 4 bytes end beyond the
    /// block's size (`CMP EDX, [ECX + 0xC]; JA` at 0x00479A97, EAX cleared at 0x00479AA9). Paragon's list holds its
    /// count's elements alone, so an index past it gives none.
    #[test]
    fn get_list_element_dword_0x0067d330_nothing_past_the_list_is_read() {
        let file = with_list(U32, Some(&[5, 6]));
        let list = root(&file).numbers(VALUES);
        assert_eq!(list.len(), 2);
        assert_eq!(list.get(2), None);
        let empty = with_list(U32, Some(&[]));
        assert!(root(&empty).numbers(VALUES).is_empty());
    }

    /// The value is the raw 32 bits, unsigned: an S32 list's -1 and minimum come back as their two's-complement
    /// patterns.
    #[test]
    fn get_list_element_dword_0x0067d330_a_negative_s32_comes_back_as_its_bits() {
        let file = with_list(S32, Some(&[(-1i32) as u32, i32::MIN as u32, 3]));
        assert_eq!(root(&file).numbers(VALUES), [0xFFFF_FFFF, 0x8000_0000, 3]);
    }
}

#[cfg(test)]
mod gff4_read_list_by_id_tests {
    //! `Gff4::StructReader::ReadListById` (0x00456B40): a struct's list by field id. The template view
    //! (`GetTemplateView` 0x004D54D0) finds the field (`FindFieldById` 0x004D5230), and `ReadList` (0x00456990) gives
    //! the list at the file's data block plus the offset the struct holds, as the field's type. A field the template
    //! does not list, or a slot holding -1, gives an empty list. Paragon reads the list whole
    //! ([`crate::Gff4Node::list`], [`crate::Gff4Node::numbers`], [`crate::Gff4Node::list_bytes`]).
    use crate::{Element, Gff4, Gff4Node};

    /// A GFF4 field's flags: a list, and a struct (DAOLib dao/core/Gff4.h `kList`, `kStruct`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    const U32: u32 = Element::U32 as u32;
    /// What a list's slot holds when the struct has no list (`CMP EAX, -0x1` at 0x004569A5).
    const NULL: u32 = 0xFFFF_FFFF;
    /// The top struct's fields in [`sample`]: a list of numbers, a list slot holding [`NULL`], a list of structs and a
    /// plain number.
    const NUMBERS: u32 = 10;
    const MISSING: u32 = 11;
    const STRUCTS: u32 = 12;
    const PLAIN: u32 = 13;
    /// The field of each struct in the [`STRUCTS`] list.
    const ELEMENT_VALUE: u32 = 1;

    type Field = (u32, u32, u32);

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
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

    /// The top struct (16 bytes) holds [`NUMBERS`], a U32 list of 5 and 6 at data offset 16; [`MISSING`], [`NULL`];
    /// [`STRUCTS`], a list of two ELEM structs (template 1) at data offset 28, whose [`ELEMENT_VALUE`] fields hold 70
    /// and 80; and [`PLAIN`], 9. The struct-list field is listed first, so fields are found by id, not by place.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (STRUCTS, 1 | ((LIST | STRUCT) << 16), 8),
            (NUMBERS, U32 | (LIST << 16), 0),
            (MISSING, U32 | (LIST << 16), 4),
            (PLAIN, U32, 12),
        ];
        let element: &[Field] = &[(ELEMENT_VALUE, U32, 0)];
        let mut data = Vec::new();
        for v in [16u32, NULL, 28, 9, 2, 5, 6, 2, 70, 80] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"ELEM", 4, element)], &data)).expect("a GFF4 file")
    }

    fn root(file: &Gff4) -> Gff4Node<'_> {
        file.root().expect("the top struct")
    }

    /// A listed field whose slot is not -1 gives its list: the elements at the data block plus the slot's offset
    /// (0x004569AE to 0x004569BE), past the count.
    #[test]
    fn read_list_by_id_a_listed_field_gives_its_list() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.numbers(NUMBERS), [5, 6]);
        let structs = root.list(STRUCTS);
        assert_eq!(structs.len(), 2);
        assert_eq!(structs[0].int(ELEMENT_VALUE), Some(70));
        assert_eq!(structs[1].int(ELEMENT_VALUE), Some(80));
    }

    /// The list is read as the field's type (`MOVZX ESI, word ptr [EDX + 0x4]` at 0x004569AA): a U32 list's elements
    /// are 4 bytes each, little-endian; a struct list's elements are structs of the template the field names.
    #[test]
    fn read_list_by_id_the_list_takes_the_fields_type() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.list_bytes(NUMBERS, Element::U32), [5, 0, 0, 0, 6, 0, 0, 0]);
        assert!(root.list(STRUCTS).iter().all(|s| s.label() == "ELEM"));
    }

    /// An id the template does not list gives an empty list (`FindFieldById` returns null; `JZ` at 0x0045699A).
    #[test]
    fn read_list_by_id_an_unlisted_id_gives_an_empty_list() {
        let file = sample();
        let root = root(&file);
        for id in [0, 14, 99, u32::MAX] {
            assert!(root.numbers(id).is_empty());
            assert!(root.list(id).is_empty());
            assert!(root.list_bytes(id, Element::U32).is_empty());
        }
    }

    /// A listed field whose slot holds -1 gives an empty list (`CMP EAX, -0x1; JZ` at 0x004569A5).
    #[test]
    fn read_list_by_id_a_slot_holding_minus_one_gives_an_empty_list() {
        let file = sample();
        let root = root(&file);
        assert!(root.numbers(MISSING).is_empty());
        assert!(root.list_bytes(MISSING, Element::U32).is_empty());
    }

    /// The field is found by its id among the struct's others (0x00456B4B to 0x00456B5A), wherever the template lists
    /// it: each id gives its own list, and a plain field beside them is still read as itself.
    #[test]
    fn read_list_by_id_each_id_finds_its_own_field() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.numbers(NUMBERS), [5, 6]);
        assert_eq!(root.list(STRUCTS).len(), 2);
        assert!(root.numbers(MISSING).is_empty());
        assert_eq!(root.int(PLAIN), Some(9));
    }
}

#[cfg(test)]
mod gff4_list_element_byte_tests {
    //! `Gff4::BlockRef::GetListElementByte` (0x0047C940): element i of a list is the byte at 4 + i * the element type's
    //! size in the list's block, 0 where the struct has no such list or the byte lies past the block. Paragon reads the
    //! list whole ([`Gff4Node::list_bytes`]) and its callers take element i from it.
    use crate::{Element, Gff4};

    /// A template's field: (id, type | flags << 16, offset).
    type Field = (u32, u32, u32);

    /// A GFF4 file (of type CONV, which nothing here reads): the header, each template (label, size, fields), then the
    /// data block, the root struct at its start.
    fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  CONVV0.2".to_vec();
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

    /// A GFF4 field's flag: the field holds a list (DAOLib dao/core/Gff4.h `kList`).
    const LIST: u32 = 0x8000;
    /// The byte list's field id, the 16-bit list's, and one the root does not list.
    const BYTES: u32 = 100;
    const WORDS: u32 = 101;
    const ABSENT: u32 = 102;

    /// A file whose root holds a U8 list of `bytes` (field 100) and a U16 list of `words` (field 101). Each field's
    /// slot is the list's offset in the data; a list is its count dword, then its elements. The words' list follows the
    /// bytes'.
    fn with_lists(bytes: &[u8], words: &[u16]) -> Gff4 {
        let root: &[Field] = &[
            (BYTES, Element::U8 as u32 | (LIST << 16), 0),
            (WORDS, Element::U16 as u32 | (LIST << 16), 4),
        ];
        let bytes_at = 8u32;
        let words_at = bytes_at + 4 + bytes.len() as u32;
        let mut data = bytes_at.to_le_bytes().to_vec();
        data.extend(words_at.to_le_bytes());
        data.extend((bytes.len() as u32).to_le_bytes());
        data.extend_from_slice(bytes);
        data.extend((words.len() as u32).to_le_bytes());
        for w in words {
            data.extend(w.to_le_bytes());
        }
        Gff4::parse(&file(&[(b"ROOT", 8, root)], &data)).expect("a GFF4 file")
    }

    /// Element i as a caller takes it from the list read whole: the byte at i, 0 where the list has none.
    fn element(list: &[u8], i: usize) -> u8 {
        list.get(i).copied().unwrap_or(0)
    }

    /// A list the struct does not have (`FindChild` 0x004D9DB0 false, JZ at 0x0047C95E) reads 0 at every index
    /// (XOR AL,AL at 0x0047C990).
    #[test]
    fn get_list_element_byte_0x0047c940_a_missing_list_reads_zero() {
        let gff = with_lists(&[5, 6, 7], &[]);
        let root = gff.root().expect("the top struct");
        let absent = root.bytes(ABSENT);
        assert!(absent.is_empty());
        for i in 0..7 {
            assert_eq!(element(&absent, i), 0);
        }
    }

    /// Element i is the byte at 4 + i * size (IMUL at 0x0047C971, ADD EAX,0x4 at 0x0047C97C): the count dword is
    /// skipped, so element 0 is the first byte saved, not the count.
    #[test]
    fn get_list_element_byte_0x0047c940_skips_the_count_dword() {
        let gff = with_lists(&[5, 6, 7], &[]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list, [5, 6, 7]);
        assert_eq!(element(&list, 0), 5);
        assert_eq!(element(&list, 2), 7);
    }

    /// The stride is the list's element type's size (`GetTypeSizeFwd` 0x004DAB10 on the ref's type): a byte list's
    /// elements are consecutive bytes, and a 16-bit list's element i starts at byte 2 * i, its low byte first.
    #[test]
    fn get_list_element_byte_0x0047c940_strides_by_the_element_type_size() {
        let gff = with_lists(&[1, 2, 3, 4], &[0x0102, 0x0304]);
        let root = gff.root().expect("the top struct");
        let bytes = root.bytes(BYTES);
        for i in 0..4 {
            assert_eq!(element(&bytes, i), i as u8 + 1);
        }
        let words = root.list_bytes(WORDS, Element::U16);
        assert_eq!(words, [0x02, 0x01, 0x04, 0x03]);
        assert_eq!(element(&words, 2), 0x04);
    }

    /// A byte past the list's block reads 0 (`ReadByteChecked` 0x00479AB0: offset + 1 > block size, JA at 0x00479ABA,
    /// XOR AL,AL at 0x00479AC9), never the count or the elements of the list that follows it in the file. An empty list
    /// reads 0 at index 0.
    #[test]
    fn get_list_element_byte_0x0047c940_past_the_list_reads_zero() {
        let gff = with_lists(&[9, 8], &[0x0707, 0x0707]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list.len(), 2);
        for i in 2..7 {
            assert_eq!(element(&list, i), 0);
        }
        let empty = with_lists(&[], &[0x0707]);
        let none = empty.root().expect("the top struct").bytes(BYTES);
        assert!(none.is_empty());
        assert_eq!(element(&none, 0), 0);
    }

    /// An element in range is its stored byte unchanged, every value included: 0xFF reads 0xFF and 0 reads 0 (the
    /// byte `ReadByte` 0x0062A1A0 loads at 0x0062A1AB, returned in AL).
    #[test]
    fn get_list_element_byte_0x0047c940_returns_the_stored_byte_unchanged() {
        let gff = with_lists(&[0xFF, 0, 0x80, 0x7F], &[]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list, [0xFF, 0, 0x80, 0x7F]);
        assert_eq!(element(&list, 0), 0xFF);
        assert_eq!(element(&list, 1), 0);
    }
}
