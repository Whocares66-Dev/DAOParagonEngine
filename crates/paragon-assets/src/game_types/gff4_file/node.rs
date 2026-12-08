use super::{Gff4, floats_in, utf8};
use paragon_formats::gff4::{self as fmt, GENERIC, LIST, NULL, REFERENCE, STRUCT, Type};
use std::sync::Arc;

/// A generic value's own size: its type-and-flags word, then its value or offset.
const GENERIC_SIZE: usize = 8;

/// A GFF4 list's element type, for [`Gff4::list_bytes`].
#[derive(Clone, Copy, Debug)]
#[repr(u16)]
pub enum Element {
    U8 = 0,
    S8 = 1,
    U16 = 2,
    S16 = 3,
    U32 = 4,
    S32 = 5,
    F32 = 8,
    Vector4 = 12,
}

impl Element {
    /// The bytes one element takes in a list (`Struct::ListBytes`'s sizes; a Vector4 16).
    fn size(self) -> usize {
        match self {
            Self::U8 | Self::S8 => 1,
            Self::U16 | Self::S16 => 2,
            Self::U32 | Self::S32 | Self::F32 => 4,
            Self::Vector4 => 16,
        }
    }
}

/// A struct of a [`Gff4`] file, read by field label: the file walked struct by struct (a save is read this way, until
/// core has a reader of its own). It borrows the file.
#[derive(Clone, Copy)]
pub struct Gff4Node<'a> {
    file: &'a Gff4,
    /// Its template's index among the file's.
    template: usize,
    /// Where it is in the file's bytes.
    pub(super) at: usize,
}

impl Gff4 {
    /// The top struct.
    pub fn root(&self) -> Option<Gff4Node<'_>> {
        (!self.schema.templates().is_empty()).then_some(Gff4Node {
            file: self,
            template: 0,
            at: self.data,
        })
    }
}

impl<'a> Gff4Node<'a> {
    fn shape(&self) -> &'a fmt::Template {
        &self.file.schema.templates()[self.template]
    }

    pub(super) fn field(&self, label: u32) -> Option<&'a fmt::Field> {
        self.shape().find(label)
    }

    fn struct_at(&self, template: usize, at: usize) -> Self {
        Self {
            file: self.file,
            template,
            at,
        }
    }

    /// `Struct::Slot` without the type asked: a scalar field's type (a generic field's element's) and where its value
    /// is. None for a list or struct field, a generic element that is a list or struct, and a null reference.
    pub(super) fn scalar(&self, label: u32) -> Option<(u16, usize)> {
        let field = self.field(label)?;
        if field.flags & (LIST | STRUCT) != 0 {
            return None;
        }
        let slot = self.at + field.offset as usize;
        if field.kind == GENERIC {
            let element = self.file.generic_element(slot, field)?;
            return (element.flags & (LIST | STRUCT) == 0).then_some((element.kind, element.at));
        }
        if field.flags & REFERENCE == 0 {
            return Some((field.kind, slot));
        }
        let offset = self.file.u32_at(slot).filter(|o| *o != NULL)?;
        Some((field.kind, self.file.place(offset)))
    }

    /// `Struct::Slot`: where a scalar field of exactly this type has its value.
    fn slot(&self, label: u32, kind: Type) -> Option<usize> {
        self.scalar(label).filter(|(k, _)| *k == kind as u16).map(|(_, at)| at)
    }

    /// `Struct::Tlk`: a talk-table string's reference and its own text's offset.
    fn tlk(&self, label: u32) -> Option<(u32, u32)> {
        let slot = self.slot(label, Type::TlkString)?;
        Some((self.file.u32_at(slot)?, self.file.u32_at(slot + 4)?))
    }

    /// The template's four-letter label.
    pub fn label(&self) -> String {
        let label = &self.shape().label;
        let end = label.iter().rposition(|b| *b != b' ' && *b != 0).map_or(0, |i| i + 1);
        // The shim hands it over as a C string: a NUL inside ends it.
        let label = label[..end].split(|b| *b == 0).next().unwrap_or_default();
        String::from_utf8_lossy(label).into_owned()
    }

    /// `Struct::Child`: a struct field, held in place or by reference, or a generic field holding a struct.
    pub fn child(&self, label: u32) -> Option<Self> {
        let field = self.field(label)?;
        let templates = self.file.schema.templates().len();
        let slot = self.at + field.offset as usize;
        if field.kind == GENERIC && field.flags & LIST == 0 {
            let element = self.file.generic_element(slot, field)?;
            if element.flags & STRUCT == 0 || element.flags & LIST != 0 || usize::from(element.kind) >= templates {
                return None;
            }
            return Some(self.struct_at(usize::from(element.kind), element.at));
        }
        if field.flags & STRUCT == 0 || field.flags & LIST != 0 || usize::from(field.kind) >= templates {
            return None;
        }
        let mut at = slot;
        if field.flags & REFERENCE != 0 {
            let offset = self.file.u32_at(at).filter(|o| *o != NULL)?;
            at = self.file.place(offset);
        }
        Some(self.struct_at(usize::from(field.kind), at))
    }

    /// A list of structs: every element `Gff4::BlockRef::GetStructListElement` (0x004DB2E0) gives for the indices under
    /// the list's count (`GetListCount` 0x004DB2A0). Element i is at the list's offset + 4 (the count word, ADD at
    /// 0x004DB327) + i times the element's size (IMUL at 0x004DB311; `File::GetTypeSize` 0x004DA630: a reference's
    /// slot is 4 bytes, a generic reference's 8, a struct in place its template's size), a struct of the list's
    /// template; a field with no list block (`Block::FindChild` 0x004D9DB0 finds none, JZ at 0x004DB2FE) gives none.
    /// DAOLib's `Struct::Structs` (src/dao/core/Gff4.cpp) is that rule, over the file's bytes.
    ///
    /// Left: the exe never checks the index against the count (its callers loop under `GetListCount`); here only the
    /// counted elements exist. `GetTypeSize`'s list-bit answer (0x004DA63C) is not reached: the word a list's
    /// reference carries is its element's type.
    pub fn list(&self, label: u32) -> Vec<Self> {
        let mut out = Vec::new();
        let Some(field) = self.field(label).filter(|f| f.flags & LIST != 0) else {
            return out;
        };
        let file = self.file;
        let Some(list) = file.u32_at(self.at + field.offset as usize).filter(|l| *l != NULL) else {
            return out;
        };
        let at = file.place(list);
        let Some(count) = file.u32_at(at).filter(|c| *c as usize <= file.bytes.len()) else {
            return out;
        };
        let reference = field.flags & REFERENCE != 0;
        // `StructAt`: an element's struct in place, or at the offset it holds; none for a null reference.
        let struct_at = |p: usize| -> Option<usize> {
            if !reference {
                return Some(p);
            }
            file.u32_at(p).filter(|o| *o != NULL).map(|o| file.place(o))
        };
        let templates = file.schema.templates();
        if field.kind == GENERIC && field.flags & STRUCT == 0 {
            for i in 0..count as usize {
                let element = at + 4 + GENERIC_SIZE * i;
                let Some(word) = file.u32_at(element) else { break };
                let (kind, flags) = ((word & 0xFFFF) as u16, (word >> 16) as u16);
                if flags & STRUCT == 0 || usize::from(kind) >= templates.len() {
                    continue;
                }
                if let Some(p) = struct_at(element + 4) {
                    out.push(self.struct_at(usize::from(kind), p));
                }
            }
            return out;
        }
        if field.flags & STRUCT == 0 || usize::from(field.kind) >= templates.len() {
            return out;
        }
        let size = if reference {
            4
        } else {
            templates[usize::from(field.kind)].size as usize
        };
        for i in 0..count as usize {
            if let Some(p) = struct_at(at + 4 + size * i) {
                out.push(self.struct_at(usize::from(field.kind), p));
            }
        }
        out
    }

    /// A whole-number field of any width and sign, as `dl_g4s_int` takes them: S32, U32, S16, U16, U8, S8, S64, and
    /// U64 wrapped.
    pub fn int(&self, label: u32) -> Option<i64> {
        let (kind, at) = self.scalar(label)?;
        self.file.int_at(kind, at)
    }

    pub fn float(&self, label: u32) -> Option<f32> {
        self.float_words(label)?.first().copied().map(f32::from_le_bytes)
    }

    /// `Struct::Floats`: one for an F32, three for a Vector3, four for a Vector4, a Quaternion or a Color, sixteen for
    /// a Matrix, a generic field holding one of those the same; empty for any other field or one out of the bytes.
    pub fn floats(&self, label: u32) -> Vec<f32> {
        self.float_words(label)
            .unwrap_or_default()
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect()
    }

    fn float_words(&self, label: u32) -> Option<&'a [[u8; 4]]> {
        let (kind, at) = self.scalar(label)?;
        let bytes = self.file.bytes.get(at..at + 4 * floats_in(kind))?;
        Some(bytes.as_chunks::<4>().0)
    }

    /// `Struct::String`: a string field's text (its slot always holds an offset, flagged a reference or not), or a
    /// generic field's string element's.
    pub fn string(&self, label: u32) -> Option<String> {
        let field = self.field(label)?;
        if field.kind == GENERIC {
            return self.file.string_at(self.slot(label, Type::String)?);
        }
        if field.kind != Type::String as u16 || field.flags & (LIST | STRUCT) != 0 {
            return None;
        }
        self.file.string_at(self.at + field.offset as usize)
    }

    /// `Struct::Strings`: a list of strings, each element a string's slot; a string that does not read ends the list.
    pub fn strings(&self, label: u32) -> Vec<String> {
        let mut out = Vec::new();
        let Some(field) = self.field(label) else {
            return out;
        };
        if field.flags & LIST == 0 || field.flags & STRUCT != 0 || field.kind != Type::String as u16 {
            return out;
        }
        let file = self.file;
        let Some(list) = file.u32_at(self.at + field.offset as usize).filter(|l| *l != NULL) else {
            return out;
        };
        let at = file.place(list);
        let Some(count) = file.u32_at(at).filter(|c| *c as usize <= file.bytes.len() / 4) else {
            return out;
        };
        for i in 0..count as usize {
            let Some(text) = file.string_at(at + 4 + 4 * i) else {
                break;
            };
            // The shim hands the list over NUL-separated: a NUL inside a string splits it there.
            if text.contains('\0') {
                out.extend(text.split('\0').map(str::to_owned));
            } else {
                out.push(text);
            }
        }
        out
    }

    /// A list of whole numbers (U32 or S32), as 32-bit values.
    pub fn numbers(&self, label: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let Some(field) = self.field(label) else {
            return out;
        };
        if field.flags & LIST == 0
            || field.flags & (STRUCT | REFERENCE) != 0
            || (field.kind != Type::U32 as u16 && field.kind != Type::S32 as u16)
        {
            return out;
        }
        let file = self.file;
        let Some(list) = file.u32_at(self.at + field.offset as usize).filter(|l| *l != NULL) else {
            return out;
        };
        let at = file.place(list);
        let Some(count) = file.u32_at(at).filter(|c| *c as usize <= file.bytes.len() / 4) else {
            return out;
        };
        for i in 0..count as usize {
            let Some(value) = file.u32_at(at + 4 + 4 * i) else {
                break;
            };
            out.push(value);
        }
        out
    }

    /// A list of elements as the file keeps them, little-endian (a Vector3 as 16 bytes).
    pub fn list_bytes(&self, label: u32, element: Element) -> Vec<u8> {
        self.list_slice(label, element).unwrap_or_default().to_vec()
    }

    fn list_slice(&self, label: u32, element: Element) -> Option<&'a [u8]> {
        let field = self.field(label)?;
        if field.kind != element as u16 || field.flags & LIST == 0 || field.flags & STRUCT != 0 {
            return None;
        }
        let file = self.file;
        let list = file.u32_at(self.at + field.offset as usize).filter(|l| *l != NULL)?;
        let list = file.place(list);
        let size = (file.u32_at(list)? as usize).checked_mul(element.size())?;
        let start = list + 4;
        file.bytes.get(start..start.checked_add(size)?)
    }

    /// A list of bytes (U8).
    pub fn bytes(&self, label: u32) -> Vec<u8> {
        self.list_bytes(label, Element::U8)
    }

    /// A list of floats (F32).
    pub fn float_list(&self, label: u32) -> Vec<f32> {
        self.list_slice(label, Element::F32)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    }

    /// A talk-table string's own text, where the file gives one (a character's name): `dl_g4s_tlk_text`, the count of
    /// UTF-16 units and the units at the data plus the field's second word; none for a null word, no count, a count of
    /// 0 or units past the bytes.
    pub fn tlk_text(&self, label: u32) -> Option<String> {
        let (_, text) = self.tlk(label)?;
        if text == NULL {
            return None;
        }
        let units = self.file.utf16_at(text)?;
        (!units.is_empty()).then(|| utf8(units))
    }

    /// A talk-table string's reference.
    pub fn strref(&self, label: u32) -> Option<u32> {
        self.tlk(label).map(|(strref, _)| strref)
    }
}

impl Gff4Node<'_> {
    /// Whether the struct's template has a field of this label (the exe's `HasField`).
    pub fn has(&self, label: u32) -> bool {
        self.field(label).is_some()
    }

    /// The struct's fields as its template lists them, in its order.
    pub fn fields(&self) -> Vec<Gff4Field> {
        self.shape()
            .fields
            .iter()
            .map(|f| Gff4Field {
                label: f.label,
                kind: f.kind,
                flags: f.flags,
            })
            .collect()
    }

    /// The struct kept with its file, for a holder that outlives this borrow; none where the node is not of `file`.
    pub fn owned(&self, file: &Arc<Gff4>) -> Option<Gff4Struct> {
        std::ptr::eq(self.file, Arc::as_ptr(file)).then(|| Gff4Struct {
            file: Arc::clone(file),
            template: self.template,
            at: self.at,
        })
    }
}

/// A field of a struct's template (core's `gff4::Field`): its label, its type (core's `gff4::Type`, or a template's
/// index where the flags say it is a struct) and its flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gff4Field {
    pub label: u32,
    pub kind: u16,
    pub flags: u16,
}

/// A struct of a [`Gff4`] file held with the file, so that it can be kept where a [`Gff4Node`]'s borrow cannot (a saved
/// object's record, between the save's read and the object's load).
#[derive(Clone)]
pub struct Gff4Struct {
    /// The file the struct is in, held so that it lives as long as the struct.
    file: Arc<Gff4>,
    template: usize,
    at: usize,
}

impl Gff4Struct {
    /// The struct, to read.
    pub fn node(&self) -> Gff4Node<'_> {
        Gff4Node {
            file: &self.file,
            template: self.template,
            at: self.at,
        }
    }
}

impl std::fmt::Debug for Gff4Struct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gff4Struct({} at {})", self.node().label(), self.at)
    }
}

/// Two holders are equal by their own fields: the struct a record was read from is where it came from, not part of it.
impl PartialEq for Gff4Struct {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
