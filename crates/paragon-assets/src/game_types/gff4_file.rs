//! Any GFF4 file read generically, struct by struct, and edited field by field: DAOLib's `core::gff4::Struct` reads
//! and `core::gff4::Editor` sets (src/dao/core/Gff4.cpp), over the header and templates `paragon_formats::gff4` reads.
//! The reads follow DAOLib's rules exactly (which types a read takes, a generic field's element, a reference followed,
//! what a short or null list gives), so they are ported here over the file's bytes rather than taken from
//! `paragon_formats::gff4::Struct`, whose rules differ at the edges.

use crate::Result;
use paragon_formats::gff4::{self as fmt, LIST, NULL, REFERENCE, STRUCT, Type};

mod editor;
mod node;
#[cfg(test)]
mod tests;

pub use editor::Gff4Editor;
pub use node::{Element, Gff4Field, Gff4Node, Gff4Struct};

/// Any GFF4 file, read generically: fields by numeric label (DAOLib's dev/gff4_fields.csv), reached through a path of
/// struct fields from the top. A stopgap for a format core has no reader of yet; a format's meaning belongs in core.
pub struct Gff4 {
    bytes: Vec<u8>,
    /// Where the data starts: every offset a reference, a list or a string holds is from here.
    data: usize,
    // Keep the format reader's shared templates alongside the owned bytes.
    schema: fmt::File<'static>,
}

/// A generic field's one element (DAOLib's `Element`): its type and flags, and where its value is.
struct GenericElement {
    kind: u16,
    flags: u16,
    at: usize,
}

/// UTF-16 units as UTF-8, with trailing NULs dropped.
fn utf8(units: &[[u8; 2]]) -> String {
    let end = units.iter().rposition(|&unit| unit != [0, 0]).map_or(0, |i| i + 1);
    let mut text = String::with_capacity(end);
    text.extend(
        char::decode_utf16(units[..end].iter().copied().map(u16::from_le_bytes))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)),
    );
    text
}

impl Gff4 {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = crate::profile::phase("core Gff4::parse");
        let file = fmt::File::parse(bytes).map_err(super::error)?;
        Ok(Self {
            data: file.data_offset(),
            schema: file.over(&[]),
            bytes: bytes.to_vec(),
        })
    }

    fn read<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        let end = at.checked_add(N)?;
        self.bytes.get(at..end)?.try_into().ok()
    }

    fn u32_at(&self, at: usize) -> Option<u32> {
        self.read(at).map(u32::from_le_bytes)
    }

    fn int_at(&self, kind: u16, at: usize) -> Option<i64> {
        Some(match Type::of(kind)? {
            Type::S32 => i64::from(i32::from_le_bytes(self.read(at)?)),
            Type::U32 => i64::from(u32::from_le_bytes(self.read(at)?)),
            Type::S16 => i64::from(i16::from_le_bytes(self.read(at)?)),
            Type::U16 => i64::from(u16::from_le_bytes(self.read(at)?)),
            Type::U8 => i64::from(u8::from_le_bytes(self.read(at)?)),
            Type::S8 => i64::from(i8::from_le_bytes(self.read(at)?)),
            Type::S64 => i64::from_le_bytes(self.read(at)?),
            Type::U64 => u64::from_le_bytes(self.read(at)?) as i64,
            _ => return None,
        })
    }

    /// The place a data offset names (no bound checked: a read there answers none past the bytes).
    fn place(&self, offset: u32) -> usize {
        self.data + offset as usize
    }

    fn utf16_at(&self, offset: u32) -> Option<&[[u8; 2]]> {
        let at = self.place(offset);
        let count = self.u32_at(at)? as usize;
        let start = at + 4;
        let end = start.checked_add(count.checked_mul(2)?)?;
        Some(self.bytes.get(start..end)?.as_chunks::<2>().0)
    }

    /// `File::StringAt`: the string whose data offset is at `at`, a count of UTF-16 units then the units, its
    /// trailing NULs dropped; a null offset the empty string.
    fn string_at(&self, at: usize) -> Option<String> {
        let offset = self.u32_at(at)?;
        if offset == NULL {
            return Some(String::new());
        }
        self.utf16_at(offset).map(utf8)
    }

    /// `GenericElement`: a generic field's element at its slot, its value followed through the field's reference (a
    /// plain string never: its slot holds its offset either way); none for a null reference.
    fn generic_element(&self, slot: usize, field: &fmt::Field) -> Option<GenericElement> {
        let word = self.u32_at(slot)?;
        let mut element = GenericElement {
            kind: (word & 0xFFFF) as u16,
            flags: (word >> 16) as u16,
            at: slot + 4,
        };
        let string = element.kind == Type::String as u16 && element.flags & (LIST | STRUCT) == 0;
        if field.flags & REFERENCE != 0 && !string {
            let offset = self.u32_at(element.at).filter(|o| *o != NULL)?;
            element.at = self.place(offset);
        }
        Some(element)
    }

    /// The struct a path of struct fields names, from the top (the shim's `dl_gff4::At`).
    fn at_path(&self, path: &[u32]) -> Option<Gff4Node<'_>> {
        path.iter().try_fold(self.root()?, |at, label| at.child(*label))
    }

    pub fn int(&self, path: &[u32], label: u32) -> Option<i64> {
        let (kind, at) = self.at_path(path)?.scalar(label)?;
        // `dl_gff4_int` takes S32, U32, S16, U16, U8, S8 and S64, not U64 (the struct-by-struct read takes U64 too).
        (kind != Type::U64 as u16).then_some(())?;
        self.int_at(kind, at)
    }

    pub fn floats(&self, path: &[u32], label: u32) -> Vec<f32> {
        self.at_path(path).map_or_else(Vec::new, |at| at.floats(label))
    }

    /// A list's elements as the file keeps them, little-endian.
    pub fn list_bytes(&self, path: &[u32], label: u32, element: Element) -> Option<Vec<u8>> {
        let bytes = self.at_path(path)?.list_bytes(label, element);
        (!bytes.is_empty()).then_some(bytes)
    }
}

/// How many floats a field of a type holds (DAOLib's `FloatsIn`); 0 for a type that is not floats.
fn floats_in(kind: u16) -> usize {
    Type::of(kind).map_or(0, Type::floats)
}
