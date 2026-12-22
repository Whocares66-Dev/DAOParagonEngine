use std::borrow::Cow;

use super::file::{FIELD_SIZE, LABEL_SIZE, STRUCT_SIZE, Sections, ascii};
use super::{Field, LocString, Struct, Type};
use crate::bytes;

struct Record<'a> {
    id: u32,
    indices: &'a [[u8; 4]],
}

impl<'a> Record<'a> {
    fn at(bytes: &'a [u8], sections: Sections, index: usize) -> Option<Self> {
        if index >= sections.structs.count {
            return None;
        }
        let at = sections.structs.at + index * STRUCT_SIZE;
        let (words, _) = bytes[at..at + STRUCT_SIZE].as_chunks::<4>();
        let id = u32::from_le_bytes(words[0]);
        let count = u32::from_le_bytes(words[2]) as usize;
        // One field is named in the struct's own word; several are a run of the field indices.
        let indices = match count {
            0 => &[],
            1 if sections.fields.count > 0 => &words[1..2],
            2.. if count <= sections.fields.count => {
                let offset = u32::from_le_bytes(words[1]) as usize;
                let section = sections.indices;
                let raw = &bytes[section.at..section.at + section.count];
                let indices = raw.get(offset..).unwrap_or_default().as_chunks::<4>().0;
                &indices[..count.min(indices.len())]
            }
            _ => &[],
        };
        Some(Self { id, indices })
    }

    fn fields(&self, bytes: &'a [u8], sections: Sections) -> impl Iterator<Item = Field<'a>> + use<'a> {
        let fields = sections.fields;
        let fields = bytes[fields.at..fields.at + fields.count * FIELD_SIZE]
            .as_chunks::<FIELD_SIZE>()
            .0;
        let labels = sections.labels;
        let labels = bytes[labels.at..labels.at + labels.count * LABEL_SIZE]
            .as_chunks::<LABEL_SIZE>()
            .0;
        // `CResGFF::FindFieldIndex` (0x00A36A90) stops at the first index naming no field or a field of no label.
        self.indices.iter().map_while(move |&index| {
            let raw = fields.get(u32::from_le_bytes(index) as usize)?;
            let words = raw.as_chunks::<4>().0;
            let label = labels.get(u32::from_le_bytes(words[1]) as usize)?;
            Some(Field {
                label: ascii(label),
                kind: u32::from_le_bytes(words[0]),
                data: u32::from_le_bytes(words[2]),
            })
        })
    }
}

impl<'a> Struct<'a> {
    pub(super) fn at(bytes: &'a [u8], sections: Sections, index: usize) -> Option<Self> {
        let record = Record::at(bytes, sections, index)?;
        let mut fields = Vec::with_capacity(record.indices.len());
        fields.extend(record.fields(bytes, sections));
        Some(Self {
            bytes,
            sections,
            index,
            id: record.id,
            fields: Cow::Owned(fields),
        })
    }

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
        self.data_of(self.typed(label, kind)?.data as usize, size)
    }

    fn data_of(&self, offset: usize, size: usize) -> Option<&'a [u8]> {
        let section = self.sections.data;
        if offset > section.count || size > section.count - offset {
            return None;
        }
        self.bytes.get(section.at + offset..section.at + offset + size)
    }

    /// The bytes after a 32-bit length at a field's place in the field data (a String, a Void).
    fn counted(&self, label: &str, kind: Type) -> Option<&'a [u8]> {
        let offset = self.typed(label, kind)?.data as usize;
        self.counted_at(offset)
    }

    fn counted_at(&self, offset: usize) -> Option<&'a [u8]> {
        let length = bytes::u32_at(self.data_of(offset, 4)?, 0, "GFF3 length").ok()? as usize;
        self.data_of(offset, length.checked_add(4)?).map(|all| &all[4..])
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
            Type::Dword64 => bytes::u64_at(self.data_of(field.data as usize, 8)?, 0, "GFF3 Dword64").ok()? as i64,
            Type::Int64 => bytes::i64_at(self.data_of(field.data as usize, 8)?, 0, "GFF3 Int64").ok()?,
            _ => return None,
        })
    }

    /// A String field's bytes, as the file has them (8-bit text).
    pub fn string(&self, label: &str) -> Option<&'a [u8]> {
        self.counted(label, Type::String)
    }

    /// A ResRef field's bytes: a resource's name, as `CResGFF::ReadFieldCResRef` (0x00A37130) reads it.
    ///
    /// INTENTIONAL IMPROVEMENT OVER VANILLA (documented in `docs/DIFFERENCES.md` — do not revert for vanilla parity):
    /// the name is whole. The exe keeps the first 32 of the field's up to 255 letters (`ResRef::Set` 0x00A29E70),
    /// which names another resource.
    pub fn resref(&self, label: &str) -> Option<&'a [u8]> {
        let offset = self.typed(label, Type::ResRef)?.data as usize;
        self.resref_at(offset)
    }

    fn resref_at(&self, offset: usize) -> Option<&'a [u8]> {
        let length = usize::from(*self.data_of(offset, 1)?.first()?);
        self.data_of(offset, length + 1).map(|all| &all[1..])
    }

    /// A String's or a ResRef's bytes as text, a byte that is not UTF-8 replaced: for the names and tags, which are
    /// ASCII.
    pub fn text(&self, label: &str) -> Option<String> {
        let field = self.field(label)?;
        let offset = field.data as usize;
        let raw = match Type::of(field.kind)? {
            Type::ResRef => self.resref_at(offset)?,
            Type::String => self.counted_at(offset)?,
            _ => return None,
        };
        Some(String::from_utf8_lossy(raw).into_owned())
    }

    /// The LocString data from the field's offset through the end of the section, where its size word and the size it
    /// gives lie within the field data (`CResGFF::ReadFieldCExoLocString` 0x00A37300 fails otherwise) and its header
    /// is whole.
    fn loc_data(&self, label: &str) -> Option<&'a [u8]> {
        let offset = self.typed(label, Type::LocString)?.data as usize;
        let rest = self.data_of(offset, self.sections.data.count.checked_sub(offset)?)?;
        let size = bytes::u32_at(rest, 0, "GFF3 LocString").ok()? as usize;
        (rest.len() >= 12 && size.checked_add(4)? <= rest.len()).then_some(rest)
    }

    /// A LocString's string reference, read without collecting its inline strings.
    pub(crate) fn loc_strref(&self, label: &str) -> Option<u32> {
        bytes::u32_at(self.loc_data(label)?, 4, "GFF3 LocString").ok()
    }

    /// A LocString field: its string reference and the strings it holds itself; a string that runs out of the field
    /// data ends them there.
    pub fn loc(&self, label: &str) -> Option<LocString<'a>> {
        let rest = self.loc_data(label)?;
        let strref = bytes::u32_at(rest, 4, "GFF3 LocString").ok()?;
        let count = bytes::u32_at(rest, 8, "GFF3 LocString").ok()? as usize;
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
    pub fn child(&self, label: &str) -> Option<Self> {
        Self::at(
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
    pub fn list_item(&self, label: &str, index: usize) -> Option<Self> {
        let entries = self.entries(label)?;
        let item = bytes::u32_at(entries, index.checked_mul(4)?, "GFF3 list entry").ok()?;
        Self::at(self.bytes, self.sections, item as usize)
    }

    /// A List field's structs, an entry that names no struct of the file left out. Empty for a field that is no list.
    pub fn list(&self, label: &str) -> Vec<Self> {
        self.list_iter(label).collect()
    }

    pub(crate) fn list_iter(&self, label: &str) -> impl Iterator<Item = Self> + use<'a> {
        let bytes = self.bytes;
        let sections = self.sections;
        self.list_indices(label)
            .filter_map(move |index| Self::at(bytes, sections, index))
    }

    /// Reads each valid list entry with field storage reused across entries.
    pub(crate) fn map_list<T>(&self, label: &str, mut read: impl FnMut(Struct<'_>) -> T) -> impl Iterator<Item = T> {
        let mut fields = Vec::new();
        self.list_indices(label).filter_map(move |index| {
            let record = Record::at(self.bytes, self.sections, index)?;
            fields.clear();
            fields.reserve(record.indices.len());
            fields.extend(record.fields(self.bytes, self.sections));
            Some(read(Struct {
                bytes: self.bytes,
                sections: self.sections,
                index,
                id: record.id,
                fields: Cow::Borrowed(&fields),
            }))
        })
    }

    fn list_indices(&self, label: &str) -> impl Iterator<Item = usize> + use<'a> {
        self.entries(label)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&item| u32::from_le_bytes(item) as usize)
    }
}

fn float(raw: &[u8], at: usize) -> Option<f32> {
    bytes::f32_at(raw, at, "GFF3 float").ok()
}
