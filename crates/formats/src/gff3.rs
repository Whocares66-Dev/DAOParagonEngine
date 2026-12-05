//! GFF version 3.2, the older container the toolset's templates are still in: creatures (.utc), items (.uti),
//! placeables (.utp), triggers (.utt), areas (.are), the player's character (.bic) and lists (.lst). Unlike GFF4
//! ([`crate::gff4`]) a file names its own fields.
//!
//! Sources: the game's files and DAOLib's reading (`src/dao/core/Gff3.cpp` at daa5266, which reads it as xoreos does
//! and counted the install's templates as all `V3.2`).
//!
//! # The file
//!
//! A header of 56 bytes: the type and the version as eight letters (`"UTC V3.2"`), then twelve 32-bit words, the
//! offset and count of each of six sections:
//!
//! | Words | Section | Counted in | An entry |
//! |---|---|---|---|
//! | 0, 1 | structs | entries | 12 bytes: an id, a field's index (one field) or a byte offset into the field indices (several), the field count |
//! | 2, 3 | fields | entries | 12 bytes: the type, the label's index, the value or its byte offset in the field data |
//! | 4, 5 | labels | entries | 16 letters, NUL padded |
//! | 6, 7 | field data | bytes | values wider than 32 bits |
//! | 8, 9 | field indices | bytes | 32-bit field indices, a struct's fields one after another |
//! | 10, 11 | list indices | bytes | a count, then that many struct indices |
//!
//! A Byte, Char, Word, Short, Dword, Int or Float is in the field's own word; a Struct's word is the struct's index, a
//! List's a byte offset into the list indices; every other type's word is a byte offset into the field data. There a
//! String is a 32-bit length and its bytes, a ResRef a byte's length and its bytes, a LocString a 32-bit size, a
//! string reference, a count, then each string's language id, length and bytes, a StrRef a size (4) and the
//! reference, a Void a 32-bit length and its bytes, a Vector three floats and an Orientation four.
//!
//! The top struct is the first. Text is 8-bit and given as the file's bytes: the game's templates hold ASCII names
//! and tags, and nothing here decides an encoding for the rest.
//!
//! # Reading
//!
//! [`File::parse`] checks the header and that every section lies in the bytes. After that a read answers an `Option`:
//! none where the struct has no such field, the field is of another type, or its value lies outside its section.
//! Nothing here panics on any bytes. A struct may name itself through a field: a walk of a whole file must bound its
//! depth.

use crate::bytes::{self, ReadError};

const HEADER_SIZE: usize = 56;
const STRUCT_SIZE: usize = 12;
const FIELD_SIZE: usize = 12;
const LABEL_SIZE: usize = 16;
/// The string reference that names no string.
pub const NO_STRREF: u32 = 0xFFFF_FFFF;

/// A field's type, as the file numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Type {
    Byte = 0,
    Char = 1,
    Word = 2,
    Short = 3,
    Dword = 4,
    Int = 5,
    Dword64 = 6,
    Int64 = 7,
    Float = 8,
    Double = 9,
    String = 10,
    ResRef = 11,
    LocString = 12,
    Void = 13,
    Struct = 14,
    List = 15,
    Orientation = 16,
    Vector = 17,
    StrRef = 18,
}

impl Type {
    /// The type a raw number names; none past the last.
    pub fn of(raw: u32) -> Option<Self> {
        Some(match raw {
            0 => Self::Byte,
            1 => Self::Char,
            2 => Self::Word,
            3 => Self::Short,
            4 => Self::Dword,
            5 => Self::Int,
            6 => Self::Dword64,
            7 => Self::Int64,
            8 => Self::Float,
            9 => Self::Double,
            10 => Self::String,
            11 => Self::ResRef,
            12 => Self::LocString,
            13 => Self::Void,
            14 => Self::Struct,
            15 => Self::List,
            16 => Self::Orientation,
            17 => Self::Vector,
            18 => Self::StrRef,
            _ => return None,
        })
    }
}

/// A field of a struct: its label, its type as the file numbers it, and its value or where its value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field<'a> {
    /// The label, from the file's label table: up to its NUL, trailing spaces left off; empty where it is not UTF-8
    /// or its index names no label.
    pub label: &'a str,
    /// The raw type number ([`Type::of`] names it).
    pub kind: u32,
    /// The value itself for a type of 32 bits or fewer, a struct's index, or a byte offset into the list indices or
    /// the field data.
    pub data: u32,
}

/// A localised string: its string reference and any strings the field holds itself, by language id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocString<'a> {
    /// [`NO_STRREF`] for none.
    pub strref: u32,
    pub strings: Vec<(u32, &'a [u8])>,
}

/// Where one section is and how much of it there is (entries or bytes, as the section counts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Section {
    at: usize,
    count: usize,
}

/// The six sections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sections {
    structs: Section,
    fields: Section,
    labels: Section,
    data: Section,
    indices: Section,
    lists: Section,
}

/// A GFF3 file over its bytes, which it borrows.
#[derive(Clone, Debug)]
pub struct File<'a> {
    bytes: &'a [u8],
    sections: Sections,
}

impl<'a> File<'a> {
    /// The file in `bytes`. An error for bytes shorter than the header, of a version other than 3.2 and 3.3, with no
    /// struct, or with a section that lies outside them.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ReadError> {
        let head = bytes::slice(bytes, 0, HEADER_SIZE, "GFF3 header")?;
        if &head[4..8] != b"V3.2" && &head[4..8] != b"V3.3" {
            return Err(ReadError {
                at: 4,
                what: "a GFF of a version other than 3.2 and 3.3",
            });
        }
        let section = |word: usize, entry: usize, what: &'static str| -> Result<Section, ReadError> {
            let at = bytes::u32_at(bytes, 8 + 4 * word, what)? as usize;
            let count = bytes::u32_at(bytes, 12 + 4 * word, what)? as usize;
            // The section's bytes lie in the file, so no entry's place can overflow later.
            bytes::slice(bytes, at, count.checked_mul(entry).ok_or(ReadError { at, what })?, what)?;
            Ok(Section { at, count })
        };
        let sections = Sections {
            structs: section(0, STRUCT_SIZE, "GFF3 structs")?,
            fields: section(2, FIELD_SIZE, "GFF3 fields")?,
            labels: section(4, LABEL_SIZE, "GFF3 labels")?,
            data: section(6, 1, "GFF3 field data")?,
            indices: section(8, 1, "GFF3 field indices")?,
            lists: section(10, 1, "GFF3 list indices")?,
        };
        if sections.structs.count == 0 {
            return Err(ReadError {
                at: 12,
                what: "a GFF3 with no struct",
            });
        }
        Ok(Self { bytes, sections })
    }

    /// The file's type, its first four letters without trailing spaces (`"UTC"`); empty where they are not ASCII.
    pub fn file_type(&self) -> &'a str {
        ascii(&self.bytes[..4])
    }

    /// The version, `"V3.2"`.
    pub fn version(&self) -> &'a str {
        ascii(&self.bytes[4..8])
    }

    /// How many structs the file has.
    pub fn struct_count(&self) -> usize {
        self.sections.structs.count
    }

    /// The top struct, the file's first.
    pub fn root(&self) -> Struct<'a> {
        self.struct_at(0).unwrap_or(Struct {
            bytes: self.bytes,
            sections: self.sections,
            index: 0,
            id: 0,
            fields: Vec::new(),
        })
    }

    /// The struct at an index among the file's structs: its id and its fields. None past the last. A field whose
    /// index names no field of the file is left out, and a field list that runs out of the field indices ends there.
    pub fn struct_at(&self, index: usize) -> Option<Struct<'a>> {
        struct_at(self.bytes, self.sections, index)
    }
}

/// Letters up to a NUL, trailing spaces left off; empty where they are not ASCII.
fn ascii(letters: &[u8]) -> &str {
    let end = letters.iter().position(|b| *b == 0).unwrap_or(letters.len());
    match std::str::from_utf8(&letters[..end]) {
        Ok(text) if text.is_ascii() => text.trim_end_matches(' '),
        _ => "",
    }
}

fn struct_at(bytes: &[u8], sections: Sections, index: usize) -> Option<Struct<'_>> {
    if index >= sections.structs.count {
        return None;
    }
    let word = |at: usize| bytes::u32_at(bytes, at, "GFF3 word").ok();
    let at = sections.structs.at + index * STRUCT_SIZE;
    let id = word(at)?;
    let data_or_offset = word(at + 4)?;
    let count = word(at + 8)? as usize;
    let mut fields = Vec::new();
    if count <= sections.fields.count {
        fields.reserve(count);
        for i in 0..count {
            // One field is named in the struct's own word; several are a run of the field indices.
            let mut field = data_or_offset;
            if count > 1 {
                let p = (data_or_offset as usize).checked_add(4 * i);
                match p.filter(|p| p.saturating_add(4) <= sections.indices.count) {
                    Some(p) => field = word(sections.indices.at + p)?,
                    None => break,
                }
            }
            let field = field as usize;
            if field >= sections.fields.count {
                continue;
            }
            let f = sections.fields.at + field * FIELD_SIZE;
            let label = word(f + 4)? as usize;
            fields.push(Field {
                label: if label < sections.labels.count {
                    let l = sections.labels.at + label * LABEL_SIZE;
                    bytes.get(l..l + LABEL_SIZE).map_or("", ascii)
                } else {
                    ""
                },
                kind: word(f)?,
                data: word(f + 8)?,
            });
        }
    }
    Some(Struct {
        bytes,
        sections,
        index,
        id,
        fields,
    })
}

/// A struct of the file: its id and its fields. It borrows the file's bytes, not the [`File`].
#[derive(Clone, Debug)]
pub struct Struct<'a> {
    bytes: &'a [u8],
    sections: Sections,
    index: usize,
    id: u32,
    fields: Vec<Field<'a>>,
}

impl<'a> Struct<'a> {
    /// The struct's id (an equipped item's slot, a list entry's kind).
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Its place among the file's structs.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The fields in the file's order.
    pub fn fields(&self) -> &[Field<'a>] {
        &self.fields
    }

    /// The first field of a label.
    pub fn field(&self, label: &str) -> Option<&Field<'a>> {
        self.fields.iter().find(|f| f.label == label)
    }

    pub fn has(&self, label: &str) -> bool {
        self.field(label).is_some()
    }

    fn typed(&self, label: &str, kind: Type) -> Option<&Field<'a>> {
        self.field(label).filter(|f| f.kind == kind as u32)
    }

    /// `size` bytes of the field data at a field's offset, for a field of exactly this type.
    fn data(&self, label: &str, kind: Type, size: usize) -> Option<&'a [u8]> {
        self.data_of(self.typed(label, kind)?, size)
    }

    fn data_of(&self, field: &Field<'a>, size: usize) -> Option<&'a [u8]> {
        let section = self.sections.data;
        let offset = field.data as usize;
        if offset > section.count || size > section.count - offset {
            return None;
        }
        self.bytes.get(section.at + offset..section.at + offset + size)
    }

    /// The bytes after a 32-bit length at a field's place in the field data (a String, a Void).
    fn counted(&self, label: &str, kind: Type) -> Option<&'a [u8]> {
        let field = self.typed(label, kind)?;
        let length = bytes::u32_at(self.data_of(field, 4)?, 0, "GFF3 length").ok()? as usize;
        self.data_of(field, length.checked_add(4)?).map(|all| &all[4..])
    }

    pub fn u8(&self, label: &str) -> Option<u8> {
        self.typed(label, Type::Byte).map(|f| f.data as u8)
    }

    pub fn i8(&self, label: &str) -> Option<i8> {
        self.typed(label, Type::Char).map(|f| f.data as i8)
    }

    pub fn u16(&self, label: &str) -> Option<u16> {
        self.typed(label, Type::Word).map(|f| f.data as u16)
    }

    pub fn i16(&self, label: &str) -> Option<i16> {
        self.typed(label, Type::Short).map(|f| f.data as i16)
    }

    pub fn u32(&self, label: &str) -> Option<u32> {
        self.typed(label, Type::Dword).map(|f| f.data)
    }

    pub fn i32(&self, label: &str) -> Option<i32> {
        self.typed(label, Type::Int).map(|f| f.data as i32)
    }

    pub fn u64(&self, label: &str) -> Option<u64> {
        bytes::u64_at(self.data(label, Type::Dword64, 8)?, 0, "GFF3 Dword64").ok()
    }

    pub fn i64(&self, label: &str) -> Option<i64> {
        bytes::i64_at(self.data(label, Type::Int64, 8)?, 0, "GFF3 Int64").ok()
    }

    pub fn f32(&self, label: &str) -> Option<f32> {
        self.typed(label, Type::Float).map(|f| f32::from_bits(f.data))
    }

    pub fn f64(&self, label: &str) -> Option<f64> {
        bytes::f64_at(self.data(label, Type::Double, 8)?, 0, "GFF3 Double").ok()
    }

    /// A whole-number field of any width and sign, widened; a Dword64 past the signed range wraps. None for a field
    /// that is no whole number.
    pub fn int(&self, label: &str) -> Option<i64> {
        let field = self.field(label)?;
        Some(match Type::of(field.kind)? {
            Type::Byte => i64::from(field.data as u8),
            Type::Char => i64::from(field.data as i8),
            Type::Word => i64::from(field.data as u16),
            Type::Short => i64::from(field.data as i16),
            Type::Dword => i64::from(field.data),
            Type::Int => i64::from(field.data as i32),
            Type::Dword64 => self.u64(label)? as i64,
            Type::Int64 => self.i64(label)?,
            _ => return None,
        })
    }

    /// A String field's bytes, as the file has them (8-bit text).
    pub fn string(&self, label: &str) -> Option<&'a [u8]> {
        self.counted(label, Type::String)
    }

    /// A ResRef field's bytes: a resource's name, up to 255 letters.
    pub fn resref(&self, label: &str) -> Option<&'a [u8]> {
        let field = self.typed(label, Type::ResRef)?;
        let length = usize::from(*self.data_of(field, 1)?.first()?);
        self.data_of(field, length + 1).map(|all| &all[1..])
    }

    /// A String's or a ResRef's bytes as text, a byte that is not UTF-8 replaced: for the names and tags, which are
    /// ASCII.
    pub fn text(&self, label: &str) -> Option<String> {
        self.resref(label)
            .or_else(|| self.string(label))
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }

    /// A LocString field: its string reference and the strings it holds itself; a string that runs out of the field
    /// data ends them there.
    pub fn loc(&self, label: &str) -> Option<LocString<'a>> {
        let field = self.typed(label, Type::LocString)?;
        let head = self.data_of(field, 12)?;
        let strref = bytes::u32_at(head, 4, "GFF3 LocString").ok()?;
        let count = bytes::u32_at(head, 8, "GFF3 LocString").ok()? as usize;
        // Everything from the field's offset to the end of the field data: the strings are read out of it.
        let rest = self.data_of(field, self.sections.data.count - field.data as usize)?;
        let mut strings = Vec::new();
        let mut p = 12;
        for _ in 0..count {
            let (Ok(id), Ok(length)) = (
                bytes::u32_at(rest, p, "GFF3 LocString"),
                bytes::u32_at(rest, p + 4, "GFF3 LocString"),
            ) else {
                break;
            };
            let Ok(text) = bytes::slice(rest, p + 8, length as usize, "GFF3 LocString") else {
                break;
            };
            strings.push((id, text));
            p += 8 + length as usize;
        }
        Some(LocString { strref, strings })
    }

    /// A StrRef field's string reference.
    pub fn strref(&self, label: &str) -> Option<u32> {
        bytes::u32_at(self.data(label, Type::StrRef, 8)?, 4, "GFF3 StrRef").ok()
    }

    /// A Vector's three floats.
    pub fn vector(&self, label: &str) -> Option<[f32; 3]> {
        let raw = self.data(label, Type::Vector, 12)?;
        Some([float(raw, 0)?, float(raw, 4)?, float(raw, 8)?])
    }

    /// An Orientation's four floats.
    pub fn orientation(&self, label: &str) -> Option<[f32; 4]> {
        let raw = self.data(label, Type::Orientation, 16)?;
        Some([float(raw, 0)?, float(raw, 4)?, float(raw, 8)?, float(raw, 12)?])
    }

    /// A Void field's bytes.
    pub fn void(&self, label: &str) -> Option<&'a [u8]> {
        self.counted(label, Type::Void)
    }

    /// A Struct field's struct. None for an index that names no struct of the file.
    pub fn child(&self, label: &str) -> Option<Struct<'a>> {
        struct_at(
            self.bytes,
            self.sections,
            self.typed(label, Type::Struct)?.data as usize,
        )
    }

    /// Where a List field's entries are, as bytes of the file, if the count and all of them lie in the list indices.
    fn entries(&self, label: &str) -> Option<&'a [u8]> {
        let field = self.typed(label, Type::List)?;
        let section = self.sections.lists;
        let offset = field.data as usize;
        if offset > section.count || section.count - offset < 4 {
            return None;
        }
        let at = section.at + offset;
        let count = bytes::u32_at(self.bytes, at, "GFF3 list count").ok()? as usize;
        if count > (section.count - offset - 4) / 4 {
            return None;
        }
        self.bytes.get(at + 4..at + 4 + count * 4)
    }

    /// How many entries a List field has, as written; 0 for a field that is no list or a list out of the file.
    pub fn list_len(&self, label: &str) -> usize {
        self.entries(label).map_or(0, |e| e.len() / 4)
    }

    /// One entry of a List field alone. None past the list's end and for an entry that names no struct of the file.
    pub fn list_item(&self, label: &str, index: usize) -> Option<Struct<'a>> {
        let entries = self.entries(label)?;
        let item = bytes::u32_at(entries, index.checked_mul(4)?, "GFF3 list entry").ok()?;
        struct_at(self.bytes, self.sections, item as usize)
    }

    /// A List field's structs, an entry that names no struct of the file left out. Empty for a field that is no list.
    pub fn list(&self, label: &str) -> Vec<Struct<'a>> {
        let Some(entries) = self.entries(label) else {
            return Vec::new();
        };
        entries
            .as_chunks::<4>()
            .0
            .iter()
            .filter_map(|c| {
                let item = u32::from_le_bytes(*c);
                struct_at(self.bytes, self.sections, item as usize)
            })
            .collect()
    }
}

fn float(raw: &[u8], at: usize) -> Option<f32> {
    bytes::f32_at(raw, at, "GFF3 float").ok()
}

#[cfg(test)]
mod tests {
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
            &[(0, vec![0]), (10, vec![1]), (20, vec![2])],
            &[("Items", Type::List, 0), ("N", Type::Byte, 1), ("N", Type::Byte, 2)],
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
        assert_eq!(s.list_item("Items", 2).map(|x| x.id()), Some(20));
        assert!(s.list_item("Items", 1).is_none() && s.list_item("Items", 3).is_none());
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
}
