//! Any GFF4 file read generically, struct by struct, and edited field by field: DAOLib's `core::gff4::Struct` reads
//! and `core::gff4::Editor` sets (src/dao/core/Gff4.cpp), over the header and templates `paragon_formats::gff4` reads.
//! The reads follow DAOLib's rules exactly (which types a read takes, a generic field's element, a reference followed,
//! what a short or null list gives), so they are ported here over the file's bytes rather than taken from
//! `paragon_formats::gff4::Struct`, whose rules differ at the edges.

use crate::Result;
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

/// Any GFF4 file, read generically: fields by numeric label (DAOLib's dev/gff4_fields.csv), reached through a path of
/// struct fields from the top. A stopgap for a format core has no reader of yet; a format's meaning belongs in core.
pub struct Gff4 {
    bytes: Vec<u8>,
    /// Where the data starts: every offset a reference, a list or a string holds is from here.
    data: usize,
    templates: Vec<fmt::Template>,
}

/// A generic field's one element (DAOLib's `Element`): its type and flags, and where its value is.
struct GenericElement {
    kind: u16,
    flags: u16,
    at: usize,
}

/// How many floats a field of a type holds (DAOLib's `FloatsIn`); 0 for a type that is not floats.
fn floats_in(kind: u16) -> usize {
    Type::of(kind).map_or(0, Type::floats)
}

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

/// UTF-16 units as UTF-8, their trailing NULs dropped, as the shim's `Utf8` gives a DAOLib string.
fn utf8(mut units: Vec<u16>) -> String {
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

impl Gff4 {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = crate::profile::phase("core Gff4::parse");
        let file = fmt::File::parse(bytes).map_err(super::error)?;
        Ok(Self {
            data: file.data_offset(),
            templates: file.templates().to_vec(),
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

    /// The place a data offset names (no bound checked: a read there answers none past the bytes).
    fn place(&self, offset: u32) -> usize {
        self.data + offset as usize
    }

    /// `File::StringAt`: the string whose data offset is at `at`, a count of UTF-16 units then the units, its
    /// trailing NULs dropped; a null offset the empty string.
    fn string_at(&self, at: usize) -> Option<String> {
        let offset = self.u32_at(at)?;
        if offset == NULL {
            return Some(String::new());
        }
        let p = self.place(offset);
        let count = self.u32_at(p)? as usize;
        let len = self.bytes.len();
        if count > (len - len.min(p + 4)) / 2 {
            return None;
        }
        let units = (0..count)
            .map(|i| self.read(p + 4 + 2 * i).map_or(0, u16::from_le_bytes))
            .collect();
        Some(utf8(units))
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
        let at = self.at_path(path)?;
        // `dl_gff4_int` takes S32, U32, S16, U16, U8, S8 and S64, not U64 (the struct-by-struct read takes U64 too).
        at.scalar(label).filter(|(kind, _)| *kind != Type::U64 as u16)?;
        at.int(label)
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

/// A struct of a [`Gff4`] file, read by field label: the file walked struct by struct (a save is read this way, until
/// core has a reader of its own). It borrows the file.
#[derive(Clone, Copy)]
pub struct Gff4Node<'a> {
    file: &'a Gff4,
    /// Its template's index among the file's.
    template: usize,
    /// Where it is in the file's bytes.
    at: usize,
}

impl Gff4 {
    /// The top struct.
    pub fn root(&self) -> Option<Gff4Node<'_>> {
        (!self.templates.is_empty()).then_some(Gff4Node {
            file: self,
            template: 0,
            at: self.data,
        })
    }
}

impl<'a> Gff4Node<'a> {
    fn shape(&self) -> &'a fmt::Template {
        &self.file.templates[self.template]
    }

    fn field(&self, label: u32) -> Option<&'a fmt::Field> {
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
    fn scalar(&self, label: u32) -> Option<(u16, usize)> {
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
        let templates = self.file.templates.len();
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
        let templates = file.templates.len();
        if field.kind == GENERIC && field.flags & STRUCT == 0 {
            for i in 0..count as usize {
                let element = at + 4 + GENERIC_SIZE * i;
                let Some(word) = file.u32_at(element) else { break };
                let (kind, flags) = ((word & 0xFFFF) as u16, (word >> 16) as u16);
                if flags & STRUCT == 0 || usize::from(kind) >= templates {
                    continue;
                }
                if let Some(p) = struct_at(element + 4) {
                    out.push(self.struct_at(usize::from(kind), p));
                }
            }
            return out;
        }
        if field.flags & STRUCT == 0 || usize::from(field.kind) >= templates {
            return out;
        }
        let size = if reference {
            4
        } else {
            file.templates[usize::from(field.kind)].size as usize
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
        let file = self.file;
        Some(match Type::of(kind)? {
            Type::S32 => i64::from(i32::from_le_bytes(file.read(at)?)),
            Type::U32 => i64::from(u32::from_le_bytes(file.read(at)?)),
            Type::S16 => i64::from(i16::from_le_bytes(file.read(at)?)),
            Type::U16 => i64::from(u16::from_le_bytes(file.read(at)?)),
            Type::U8 => i64::from(u8::from_le_bytes(file.read(at)?)),
            Type::S8 => i64::from(i8::from_le_bytes(file.read(at)?)),
            Type::S64 => i64::from_le_bytes(file.read(at)?),
            Type::U64 => u64::from_le_bytes(file.read(at)?) as i64,
            _ => return None,
        })
    }

    pub fn float(&self, label: u32) -> Option<f32> {
        self.floats(label).first().copied()
    }

    /// `Struct::Floats`: one for an F32, three for a Vector3, four for a Vector4, a Quaternion or a Color, sixteen for
    /// a Matrix, a generic field holding one of those the same; empty for any other field or one out of the bytes.
    pub fn floats(&self, label: u32) -> Vec<f32> {
        let Some((kind, at)) = self.scalar(label) else {
            return Vec::new();
        };
        (0..floats_in(kind))
            .map(|i| self.file.read(at + 4 * i).map(f32::from_le_bytes))
            .collect::<Option<Vec<f32>>>()
            .unwrap_or_default()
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
            out.extend(text.split('\0').map(str::to_owned));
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
        let Some(field) = self.field(label) else {
            return Vec::new();
        };
        if field.kind != element as u16 || field.flags & LIST == 0 || field.flags & STRUCT != 0 {
            return Vec::new();
        }
        let file = self.file;
        let Some(list) = file.u32_at(self.at + field.offset as usize).filter(|l| *l != NULL) else {
            return Vec::new();
        };
        let list = file.place(list);
        let (len, size) = (file.bytes.len(), element.size());
        match file.u32_at(list) {
            Some(count) if list + 4 <= len && count as usize <= (len - list - 4) / size => {
                file.bytes[list + 4..list + 4 + count as usize * size].to_vec()
            }
            _ => Vec::new(),
        }
    }

    /// A list of bytes (U8).
    pub fn bytes(&self, label: u32) -> Vec<u8> {
        self.list_bytes(label, Element::U8)
    }

    /// A list of floats (F32).
    pub fn float_list(&self, label: u32) -> Vec<f32> {
        self.list_bytes(label, Element::F32)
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
        let file = self.file;
        let p = file.place(text);
        let count = file.u32_at(p).filter(|c| *c != 0)? as usize;
        if p + 4 + 2 * count > file.bytes.len() {
            return None;
        }
        let units = file.bytes[p + 4..p + 4 + 2 * count]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|u| u16::from_le_bytes(*u))
            .collect();
        Some(utf8(units))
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

/// A [`Gff4`] file's fields set in a copy of its bytes (core's `gff4::Editor`): each struct named by the file's own
/// [`Gff4Node`], each set answering false, with nothing set, for a field the struct's template lacks or of another
/// type. It borrows the file.
pub struct Gff4Editor<'a> {
    /// The file's data offset, which an appended value's offset is from.
    data: usize,
    bytes: Vec<u8>,
    file: std::marker::PhantomData<&'a Gff4>,
}

impl Gff4 {
    /// An editor over the file. It cannot fail; the `Result` is the shim's signature, which callers handle.
    #[allow(clippy::unnecessary_wraps)]
    pub fn editor(&self) -> Result<Gff4Editor<'_>> {
        Ok(Gff4Editor {
            data: self.data,
            bytes: self.bytes.clone(),
            file: std::marker::PhantomData,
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

    /// `Editor::Append`: bytes put at the end, kept to four bytes; their offset from the data.
    fn append(&mut self, data: &[u8]) -> u32 {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        let at = self.bytes.len();
        self.bytes.extend_from_slice(data);
        (at - self.data) as u32
    }

    /// `Editor::AppendString`: its count of UTF-16 units with the NUL, the units, the NUL; never over an old string,
    /// which another field may share.
    fn append_string(&mut self, text: &str) -> u32 {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut data = Vec::with_capacity(4 + (units.len() + 1) * 2);
        data.extend_from_slice(&(units.len() as u32 + 1).to_le_bytes());
        data.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        data.extend_from_slice(&[0, 0]);
        self.append(&data)
    }

    fn write(&mut self, at: usize, data: &[u8]) {
        self.bytes[at..at + data.len()].copy_from_slice(data);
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
        let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.write(slot, &data);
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
        self.bytes.clone()
    }
}
