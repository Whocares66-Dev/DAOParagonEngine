use super::{Gff4, Gff4Node, floats_in};
use crate::Result;
use paragon_formats::gff4::{self as fmt, LIST, REFERENCE, STRUCT, Type};
use std::borrow::Cow;

/// A whole-number type's width (DAOLib's `WidthOf`), 0 for a type that is none.
fn width_of(kind: u16) -> usize {
    match Type::of(kind) {
        Some(Type::U8 | Type::S8) => 1,
        Some(Type::U16 | Type::S16) => 2,
        Some(Type::U32 | Type::S32) => 4,
        Some(Type::U64 | Type::S64) => 8,
        _ => 0,
    }
}

/// A [`Gff4`] file's fields set in a copy of its bytes (core's `gff4::Editor`): each struct named by the file's own
/// [`Gff4Node`], each set answering false, with nothing set, for a field the struct's template lacks or of another
/// type. It borrows the file.
pub struct Gff4Editor<'a> {
    /// The file's data offset, which an appended value's offset is from.
    data: usize,
    bytes: Cow<'a, [u8]>,
}

impl Gff4 {
    /// An editor over the file. It cannot fail; the `Result` is the shim's signature, which callers handle.
    pub fn editor(&self) -> Result<Gff4Editor<'_>> {
        Ok(Gff4Editor {
            data: self.data,
            bytes: Cow::Borrowed(&self.bytes),
        })
    }
}

impl Gff4Editor<'_> {
    /// `Editor::Slot`: a field of the struct's template and its slot; none where the slot's first word is past the
    /// bytes.
    fn slot<'n>(&self, at: &Gff4Node<'n>, label: u32) -> Option<(&'n fmt::Field, usize)> {
        let field = at.field(label)?;
        let slot = at.at + field.offset as usize;
        (slot + 4 <= self.bytes.len()).then_some((field, slot))
    }

    /// `Editor::AppendString`: its count of UTF-16 units with the NUL, the units, the NUL; never over an old string,
    /// which another field may share.
    fn append_string(&mut self, text: &str) -> u32 {
        let bytes = self.bytes.to_mut();
        let at = bytes.len().next_multiple_of(4);
        bytes.resize(at + 4, 0);
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let count = ((bytes.len() - at - 4) / 2) as u32 + 1;
        bytes.extend_from_slice(&[0, 0]);
        bytes[at..at + 4].copy_from_slice(&count.to_le_bytes());
        (at - self.data) as u32
    }

    fn write(&mut self, at: usize, data: &[u8]) {
        self.bytes.to_mut()[at..at + data.len()].copy_from_slice(data);
    }

    /// A whole number over a scalar field, at the field's own width and sign.
    pub fn number(&mut self, at: &Gff4Node<'_>, label: u32, value: i64) -> bool {
        let Some((field, slot)) = self.slot(at, label) else {
            return false;
        };
        let width = width_of(field.kind);
        if width == 0 || field.flags & (LIST | STRUCT | REFERENCE) != 0 || slot + width > self.bytes.len() {
            return false;
        }
        // Little-endian: the low bytes are the narrower value.
        self.write(slot, &value.to_le_bytes()[..width]);
        true
    }

    /// The floats of a field made of them: one for an F32, three for a Vector3, four for a Quaternion.
    pub fn floats(&mut self, at: &Gff4Node<'_>, label: u32, values: &[f32]) -> bool {
        let Some((field, slot)) = self.slot(at, label) else {
            return false;
        };
        if floats_in(field.kind) != values.len()
            || field.flags & (LIST | STRUCT | REFERENCE) != 0
            || slot + 4 * values.len() > self.bytes.len()
        {
            return false;
        }
        if !values.is_empty() {
            let bytes = &mut self.bytes.to_mut()[slot..slot + 4 * values.len()];
            for (word, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                *word = value.to_le_bytes();
            }
        }
        true
    }

    /// A string field pointed at the text, appended.
    pub fn string(&mut self, at: &Gff4Node<'_>, label: u32, text: &str) -> bool {
        // The shim took the text as a C string: one with a NUL is refused.
        if text.contains('\0') {
            return false;
        }
        let Some((field, slot)) = self.slot(at, label) else {
            return false;
        };
        if field.kind != Type::String as u16 || field.flags & (LIST | STRUCT) != 0 {
            return false;
        }
        let offset = self.append_string(text);
        self.write(slot, &offset.to_le_bytes());
        true
    }

    /// A talk-table string field: its strref, and its own text where one is given.
    pub fn tlk(&mut self, at: &Gff4Node<'_>, label: u32, strref: u32, text: Option<&str>) -> bool {
        if text.is_some_and(|t| t.contains('\0')) {
            return false;
        }
        let Some((field, slot)) = self.slot(at, label) else {
            return false;
        };
        if field.kind != Type::TlkString as u16
            || field.flags & (LIST | STRUCT | REFERENCE) != 0
            || slot + 8 > self.bytes.len()
        {
            return false;
        }
        self.write(slot, &strref.to_le_bytes());
        if let Some(text) = text {
            // An empty text is 0, where the game's files leave it.
            let offset = if text.is_empty() { 0 } else { self.append_string(text) };
            self.write(slot + 4, &offset.to_le_bytes());
        }
        true
    }

    /// The edited file's bytes.
    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.to_vec()
    }
}
