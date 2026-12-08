//! GFF version 4, the game's own container: its data tables (.gda), talk tables (.tlk), conversations, cutscenes
//! (.cut), models (.mmh, .msh), layouts (.arl, .rml), plots (.plo), campaigns (.cif) and saves (.das) are all one.
//!
//! Sources: the game's files; DAOLib's reading (`src/dao/core/Gff4.cpp`, `Gff4Walk.cpp` at daa5266); and the exe's
//! own reader (`Gff4::File`, `Gff4::BlockRef`, DAODecomp `src/Resources/File.cpp`) for the sizes and the unset rule,
//! named where they are used.
//!
//! # The file
//!
//! | Offset | Size | What |
//! |---|---|---|
//! | 0 | 4 | `"GFF "` |
//! | 4 | 4 | `"V4.0"` or `"V4.1"` |
//! | 8 | 4 | the platform: `"PC  "` (little-endian); `"PS3 "` and `"X360"` are big-endian and refused |
//! | 12 | 4 | the file's type (`"G2DA"`, `"TLK "`, `"CONV"`, ...) |
//! | 16 | 4 | the type's version (`"V0.2"`) |
//! | 20 | 4 | the count of struct templates |
//! | 24 | 8 | V4.1 alone: the count and the offset of shared strings; a file that has any is refused |
//! | 24 (32) | 4 | the offset of the data |
//! | 28 (36) | 16 each | the templates: a four-letter label, its field count, the offset of its fields (from the file's start, [`NULL`] for none), the struct's size in the data |
//!
//! A template's field is 12 bytes: a numeric label, a word whose low half is the type and high half the flags, and the
//! field's offset in the struct. The flags say the field is a list ([`LIST`]: its slot holds the data offset of a count
//! and the elements), a struct ([`STRUCT`]: its type is then a template's index) or a reference ([`REFERENCE`]: its
//! slot, or each element, holds a data offset to the value instead of the value). A field of the type [`GENERIC`]
//! names its value's type itself: 8 bytes, a type-and-flags word and then the value or, with the reference flag, its
//! data offset; a generic list's elements are each such 8 bytes, so one list holds structs of several templates.
//!
//! The top struct is of the first template and sits at the start of the data. Every offset in the data is from the
//! data's start, and [`NULL`] names nothing.
//!
//! # Reading
//!
//! [`File::parse`] checks the header and the templates and answers a [`ReadError`] for a file it refuses. After
//! that every read of a field answers an `Option`: none where the struct has no such field, where the field is of
//! another kind than asked, where its reference is null, or where the value would lie outside the bytes. A field that
//! is there and holds 0 is `Some(0)`: the game's own readers tell the two apart ([`Struct::has`],
//! [`Struct::is_unset`]) and so does this one. Nothing here panics on any bytes.
//!
//! A struct that refers to itself through a reference is legal bytes: a walk of a whole file must bound its depth.

use crate::bytes::{self, ReadError};

/// The offset that names nothing: a null reference, a list or a string that is not there.
pub const NULL: u32 = 0xFFFF_FFFF;
/// A field's flag: its slot holds the data offset of a list (a count, then the elements).
pub const LIST: u16 = 0x8000;
/// A field's flag: its type is a template's index, the value a struct of it.
pub const STRUCT: u16 = 0x4000;
/// A field's flag: its slot, or each element of its list, holds a data offset to the value.
pub const REFERENCE: u16 = 0x2000;
/// The type of a field whose value names its own type (8 bytes: type and flags, then the value or its offset).
pub const GENERIC: u16 = 0xFFFF;

/// A generic value's own size: its type-and-flags word, then its value or offset.
const GENERIC_SIZE: usize = 8;
/// A template's entry in the header's table, and a field's in a template's list.
const TEMPLATE_SIZE: usize = 16;
const FIELD_SIZE: usize = 12;

/// A value's type, as a field's type word names it where the field is no struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Type {
    U8 = 0,
    S8 = 1,
    U16 = 2,
    S16 = 3,
    U32 = 4,
    S32 = 5,
    U64 = 6,
    S64 = 7,
    F32 = 8,
    F64 = 9,
    Vector3 = 10,
    Vector4 = 12,
    Quaternion = 13,
    /// UTF-16 text: the slot holds the data offset of a count of units and the units.
    String = 14,
    Color = 15,
    Matrix = 16,
    /// A talk-table string: its id, then the data offset of a text of its own (0 where it has none).
    TlkString = 17,
}

impl Type {
    /// The type a raw type word names; none for a number the game's files do not use (11, 18 and up) and for
    /// [`GENERIC`].
    pub fn of(raw: u16) -> Option<Self> {
        Some(match raw {
            0 => Self::U8,
            1 => Self::S8,
            2 => Self::U16,
            3 => Self::S16,
            4 => Self::U32,
            5 => Self::S32,
            6 => Self::U64,
            7 => Self::S64,
            8 => Self::F32,
            9 => Self::F64,
            10 => Self::Vector3,
            12 => Self::Vector4,
            13 => Self::Quaternion,
            14 => Self::String,
            15 => Self::Color,
            16 => Self::Matrix,
            17 => Self::TlkString,
            _ => return None,
        })
    }

    /// How many floats a value of the type is made of: 1 for an F32, 3 for a Vector3, 4 for a Vector4, a Quaternion
    /// or a Color, 16 for a Matrix; 0 for a type that is not floats.
    pub fn floats(self) -> usize {
        match self {
            Self::F32 => 1,
            Self::Vector3 => 3,
            Self::Vector4 | Self::Quaternion | Self::Color => 4,
            Self::Matrix => 16,
            _ => 0,
        }
    }
}

/// The bytes a value of a raw type takes where it stands by itself (a list's element, a referenced value):
/// `Gff4::GetPrimitiveSize` (0x004D92C0). A Vector3 takes 16, its fourth float junk; a talk-table string 8; whatever
/// the function does not name, the strings and the unknown types with it, takes 4.
pub fn primitive_size(raw: u16) -> usize {
    match Type::of(raw) {
        Some(Type::U8 | Type::S8) => 1,
        Some(Type::U16 | Type::S16) => 2,
        Some(Type::U64 | Type::S64 | Type::F64 | Type::TlkString) => 8,
        Some(Type::Vector3 | Type::Vector4 | Type::Quaternion | Type::Color) => 16,
        Some(Type::Matrix) => 64,
        _ => 4,
    }
}

/// A field of a template: its label, its type and flags, and where it sits in the struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// The field's numeric label (DAOLib's dev/gff4_fields.csv names them).
    pub label: u32,
    /// A [`Type`] as its number, a template's index where the flags say [`STRUCT`], or [`GENERIC`].
    pub kind: u16,
    /// [`LIST`], [`STRUCT`], [`REFERENCE`].
    pub flags: u16,
    /// The field's offset from the start of its struct.
    pub offset: u32,
}

impl Field {
    pub fn is_list(&self) -> bool {
        self.flags & LIST != 0
    }

    pub fn is_struct(&self) -> bool {
        self.flags & STRUCT != 0
    }

    pub fn is_reference(&self) -> bool {
        self.flags & REFERENCE != 0
    }

    /// Whether the field names its value's type in the value: the type [`GENERIC`] with no struct flag.
    pub fn is_generic(&self) -> bool {
        self.kind == GENERIC && !self.is_struct()
    }
}

/// A struct template: what every struct of it is laid out as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    /// The four letters as the file has them.
    pub label: [u8; 4],
    /// A struct's size in the data.
    pub size: u32,
    /// The fields in the file's order.
    pub fields: Vec<Field>,
}

impl Template {
    /// The label without its trailing spaces and NULs (`"TLK"`, `"CONV"`); empty where it is not ASCII.
    pub fn name(&self) -> &str {
        letters(&self.label)
    }

    /// The first field of a label.
    pub fn find(&self, label: u32) -> Option<&Field> {
        self.fields.iter().find(|f| f.label == label)
    }
}

/// Four letters without their trailing spaces and NULs; empty where they are not ASCII.
fn letters(four: &[u8; 4]) -> &str {
    let end = four.iter().rposition(|b| *b != b' ' && *b != 0).map_or(0, |i| i + 1);
    match std::str::from_utf8(&four[..end]) {
        Ok(text) if text.is_ascii() => text,
        _ => "",
    }
}

/// A talk-table string as a field holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlkString {
    /// The string's id in the talk tables ([`NULL`] for none).
    pub strref: u32,
    /// The data offset of a text of the field's own; 0 where it has none, as the game's files leave it.
    pub text: u32,
}

/// The floats of a field made of floats: 1, 3, 4 or 16 of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floats {
    values: [f32; 16],
    len: usize,
}

impl std::ops::Deref for Floats {
    type Target = [f32];

    fn deref(&self) -> &[f32] {
        &self.values[..self.len]
    }
}

/// The file's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V40,
    V41,
}

/// A GFF4 file over its bytes, which it borrows.
#[derive(Clone, Debug)]
pub struct File<'a> {
    bytes: &'a [u8],
    version: Version,
    file_type: [u8; 4],
    type_version: [u8; 4],
    data: usize,
    /// Shared, so that [`File::over`] gives the same file over another copy of its bytes without copying them.
    templates: std::sync::Arc<[Template]>,
}

impl<'a> File<'a> {
    /// The file in `bytes`: its header and its templates read and checked. An error for bytes that are no GFF4, for a
    /// console's file (big-endian), for a V4.1 file with shared strings (none of the game's has them), and for a
    /// header or a template that runs out of the bytes.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ReadError> {
        let four = |at: usize, what: &'static str| -> Result<[u8; 4], ReadError> {
            let s = bytes::slice(bytes, at, 4, what)?;
            Ok([s[0], s[1], s[2], s[3]])
        };
        if &four(0, "GFF4 magic")? != b"GFF " {
            return Err(ReadError {
                at: 0,
                what: "not a GFF file",
            });
        }
        let version = match &four(4, "GFF4 version")? {
            b"V4.0" => Version::V40,
            b"V4.1" => Version::V41,
            _ => {
                return Err(ReadError {
                    at: 4,
                    what: "a GFF of a version other than 4.0 and 4.1",
                });
            }
        };
        match &four(8, "GFF4 platform")? {
            b"PC  " => {}
            b"PS3 " | b"X360" => {
                return Err(ReadError {
                    at: 8,
                    what: "a console's GFF4 (big-endian), which is refused",
                });
            }
            _ => {
                return Err(ReadError {
                    at: 8,
                    what: "a GFF4 of an unknown platform",
                });
            }
        }
        let file_type = four(12, "GFF4 file type")?;
        let type_version = four(16, "GFF4 file type version")?;
        let count = bytes::u32_at(bytes, 20, "GFF4 template count")? as usize;
        let mut at = 24;
        if version == Version::V41 {
            if bytes::u32_at(bytes, 24, "GFF4 shared string count")? != 0 {
                return Err(ReadError {
                    at: 24,
                    what: "a GFF4 V4.1 with shared strings, which is refused",
                });
            }
            at = 32;
        }
        let data = bytes::u32_at(bytes, at, "GFF4 data offset")? as usize;
        if data > bytes.len() {
            return Err(ReadError {
                at,
                what: "GFF4 data offset past the end",
            });
        }
        at += 4;
        if count > bytes.len() / TEMPLATE_SIZE {
            return Err(ReadError {
                at: 20,
                what: "GFF4 template count past the end",
            });
        }
        let mut templates = Vec::with_capacity(count);
        for i in 0..count {
            let t = at + i * TEMPLATE_SIZE;
            let label = four(t, "GFF4 template label")?;
            let field_count = bytes::u32_at(bytes, t + 4, "GFF4 template field count")? as usize;
            let field_offset = bytes::u32_at(bytes, t + 8, "GFF4 template field offset")?;
            let size = bytes::u32_at(bytes, t + 12, "GFF4 template size")?;
            let mut fields = Vec::new();
            if field_offset != NULL {
                if field_count > bytes.len() / FIELD_SIZE {
                    return Err(ReadError {
                        at: t + 4,
                        what: "GFF4 field count past the end",
                    });
                }
                fields.reserve(field_count);
                for j in 0..field_count {
                    // Both terms are under the file's size, so the sum cannot overflow.
                    let f = field_offset as usize + j * FIELD_SIZE;
                    let label = bytes::u32_at(bytes, f, "GFF4 field label")?;
                    let word = bytes::u32_at(bytes, f + 4, "GFF4 field type")?;
                    let offset = bytes::u32_at(bytes, f + 8, "GFF4 field offset")?;
                    fields.push(Field {
                        label,
                        kind: (word & 0xFFFF) as u16,
                        flags: (word >> 16) as u16,
                        offset,
                    });
                }
            }
            templates.push(Template { label, size, fields });
        }
        Ok(Self {
            bytes,
            version,
            file_type,
            type_version,
            data,
            templates: templates.into(),
        })
    }

    /// The same file, its header and templates as read, over another copy of its bytes (a holder that keeps the
    /// bytes and reads them again later). The templates are shared, not copied; the bytes are taken as they are, so
    /// they shall be the bytes this file was read from (an edited copy of the same length or longer reads as the
    /// edit). Nothing is checked again: every read stays bounded by `bytes` and answers none past them.
    pub fn over<'b>(&self, bytes: &'b [u8]) -> File<'b> {
        File {
            bytes,
            version: self.version,
            file_type: self.file_type,
            type_version: self.type_version,
            data: self.data,
            templates: std::sync::Arc::clone(&self.templates),
        }
    }

    pub fn version(&self) -> Version {
        self.version
    }

    /// The file's type without trailing spaces (`"G2DA"`, `"TLK"`).
    pub fn file_type(&self) -> &str {
        letters(&self.file_type)
    }

    /// The type's version (`"V0.2"`).
    pub fn type_version(&self) -> &str {
        letters(&self.type_version)
    }

    pub fn templates(&self) -> &[Template] {
        &self.templates
    }

    /// The whole file's bytes.
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// Where the data starts: every offset a reference, a list or a string holds is from here.
    pub fn data_offset(&self) -> usize {
        self.data
    }

    /// The top struct: of the first template, at the start of the data. None for a file with no template.
    pub fn root(&self) -> Option<Struct<'_>> {
        (!self.templates.is_empty()).then_some(Struct {
            file: self,
            template: 0,
            at: self.data,
        })
    }

    /// A struct of a template at a place in the file's bytes: for a caller that keeps places (a save's objects).
    /// None for a template the file lacks.
    pub fn struct_at(&self, template: usize, at: usize) -> Option<Struct<'_>> {
        (template < self.templates.len()).then_some(Struct {
            file: self,
            template,
            at,
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        bytes::u32_at(self.bytes, at, "GFF4 word").ok()
    }

    /// The place a data offset names; none for [`NULL`] and for one past the end.
    fn place(&self, offset: u32) -> Option<usize> {
        if offset == NULL {
            return None;
        }
        let at = self.data.checked_add(offset as usize)?;
        (at <= self.bytes.len()).then_some(at)
    }

    /// The place the offset held at `slot` names.
    fn follow(&self, slot: usize) -> Option<usize> {
        self.place(self.u32(slot)?)
    }

    /// The string whose data offset is held at `slot`: a count of UTF-16 units, then the units, its trailing NULs
    /// dropped. A null offset is the empty string, as the game's files write one.
    fn string_at(&self, slot: usize) -> Option<String> {
        let offset = self.u32(slot)?;
        if offset == NULL {
            return Some(String::new());
        }
        let at = self.place(offset)?;
        let count = self.u32(at)? as usize;
        let mut text = bytes::utf16_at(self.bytes, at.checked_add(4)?, count, "GFF4 string").ok()?;
        while text.ends_with('\0') {
            text.pop();
        }
        Some(text)
    }

    fn floats_at(&self, at: usize, count: usize) -> Option<Floats> {
        let raw = bytes::slice(self.bytes, at, count.checked_mul(4)?, "GFF4 floats").ok()?;
        let mut values = [0.0; 16];
        for (value, four) in values.iter_mut().zip(raw.as_chunks::<4>().0) {
            *value = f32::from_le_bytes(*four);
        }
        Some(Floats { values, len: count })
    }

    /// The value of a type and flags at a place: a struct where the flags say so, else the type's own reading. None
    /// for a list (a field's list is read through [`Struct::list`]), for a type the files do not use, and for a value
    /// out of the bytes.
    fn value_at(&self, kind: u16, flags: u16, at: usize) -> Option<Value<'_>> {
        if flags & LIST != 0 {
            return None;
        }
        if flags & STRUCT != 0 {
            return self.struct_at(kind as usize, at).map(Value::Struct);
        }
        let b = self.bytes;
        let what = "GFF4 value";
        Some(match Type::of(kind)? {
            Type::U8 => Value::U8(bytes::u8_at(b, at, what).ok()?),
            Type::S8 => Value::S8(bytes::u8_at(b, at, what).ok()? as i8),
            Type::U16 => Value::U16(bytes::u16_at(b, at, what).ok()?),
            Type::S16 => Value::S16(bytes::i16_at(b, at, what).ok()?),
            Type::U32 => Value::U32(bytes::u32_at(b, at, what).ok()?),
            Type::S32 => Value::S32(bytes::i32_at(b, at, what).ok()?),
            Type::U64 => Value::U64(bytes::u64_at(b, at, what).ok()?),
            Type::S64 => Value::S64(bytes::i64_at(b, at, what).ok()?),
            Type::F32 => Value::F32(bytes::f32_at(b, at, what).ok()?),
            Type::F64 => Value::F64(bytes::f64_at(b, at, what).ok()?),
            Type::Vector3 => {
                let f = self.floats_at(at, 3)?;
                Value::Vector3([f[0], f[1], f[2]])
            }
            Type::Vector4 => Value::Vector4(self.four_floats(at)?),
            Type::Quaternion => Value::Quaternion(self.four_floats(at)?),
            Type::Color => Value::Color(self.four_floats(at)?),
            Type::Matrix => Value::Matrix(self.floats_at(at, 16)?.values),
            Type::String => Value::String(self.string_at(at)?),
            Type::TlkString => Value::Tlk(TlkString {
                strref: self.u32(at)?,
                text: self.u32(at.checked_add(4)?)?,
            }),
        })
    }

    fn four_floats(&self, at: usize) -> Option<[f32; 4]> {
        let f = self.floats_at(at, 4)?;
        Some([f[0], f[1], f[2], f[3]])
    }

    /// The bytes one value of a type-and-flags word takes where it is an element or stands by itself:
    /// `Gff4::File::GetTypeSize` (0x004DA630): a list's slot 4, a reference's 4 (8 for a generic one), a struct its
    /// template's size, else [`primitive_size`]. A generic value takes its 8 bytes with or without the reference
    /// flag, as DAOLib reads it (the exe only knows the flagged kind). None for a struct of a template the file lacks.
    fn size_of(&self, kind: u16, flags: u16) -> Option<usize> {
        Some(if flags & LIST != 0 {
            4
        } else if kind == GENERIC && flags & STRUCT == 0 {
            GENERIC_SIZE
        } else if flags & REFERENCE != 0 {
            4
        } else if flags & STRUCT != 0 {
            self.templates.get(kind as usize)?.size as usize
        } else {
            primitive_size(kind)
        })
    }
}

/// Whether a value of a type and flags is a plain string. Its slot holds the string's offset whether or not the field
/// is flagged a reference, so a string is never followed through one: every one of the install's string variables
/// (a campaign's .cif) has its string at the data plus the slot's own value (DAOLib #106).
fn plain_string(kind: u16, flags: u16) -> bool {
    kind == Type::String as u16 && flags & (LIST | STRUCT) == 0
}

/// A value read without knowing its type beforehand: what a walk of a whole file meets.
#[derive(Clone, Debug)]
pub enum Value<'f> {
    U8(u8),
    S8(i8),
    U16(u16),
    S16(i16),
    U32(u32),
    S32(i32),
    U64(u64),
    S64(i64),
    F32(f32),
    F64(f64),
    Vector3([f32; 3]),
    Vector4([f32; 4]),
    Quaternion([f32; 4]),
    Color([f32; 4]),
    Matrix([f32; 16]),
    String(String),
    Tlk(TlkString),
    Struct(Struct<'f>),
    List(List<'f>),
}

/// A struct in the file: its template and where it sits. It borrows the file and is cheap to copy.
#[derive(Clone, Copy, Debug)]
pub struct Struct<'f> {
    file: &'f File<'f>,
    template: usize,
    at: usize,
}

/// One value's place: its own type and flags (a generic field's are its element's) and where it is.
struct Place {
    kind: u16,
    flags: u16,
    at: usize,
}

impl<'f> Struct<'f> {
    pub fn template(&self) -> &'f Template {
        &self.file.templates[self.template]
    }

    /// The template's index among the file's: a generic list's element names it.
    pub fn template_index(&self) -> usize {
        self.template
    }

    /// The template's label without trailing spaces.
    pub fn label(&self) -> &'f str {
        self.template().name()
    }

    /// Where the struct is in the file's bytes.
    pub fn offset(&self) -> usize {
        self.at
    }

    /// The struct's fields as its template lists them, in its order.
    pub fn fields(&self) -> &'f [Field] {
        &self.template().fields
    }

    pub fn field(&self, label: u32) -> Option<&'f Field> {
        self.template().find(label)
    }

    /// Whether the struct's template has a field of the label (`Gff4::BlockRef::HasField` 0x004D9F90's question).
    pub fn has(&self, label: u32) -> bool {
        self.field(label).is_some()
    }

    /// Whether a field holds nothing: it is not in the template, or every byte of its slot is 0xFF, which is how the
    /// game's writer leaves a field it never set (`Gff4::BlockRef::IsFieldUnset` 0x004DB240, `Block::IsUnset`
    /// 0x004DACD0, over `GetTypeSize` bytes; a null list, string or reference is such a slot). A slot out of the bytes
    /// counts as unset.
    pub fn is_unset(&self, label: u32) -> bool {
        let Some(field) = self.field(label) else { return true };
        let Some(size) = self.file.size_of(field.kind, field.flags) else {
            return true;
        };
        let slot = self.at.checked_add(field.offset as usize);
        match slot.and_then(|at| bytes::slice(self.file.bytes, at, size, "GFF4 slot").ok()) {
            Some(slot) => slot.iter().all(|b| *b == 0xFF),
            None => true,
        }
    }

    fn slot(&self, field: &Field) -> Option<usize> {
        self.at.checked_add(field.offset as usize)
    }

    /// Where a field's one value is, and of what type: the slot itself, the place a reference names, or for a generic
    /// field the value its 8 bytes name. None for a list and for a null reference.
    fn place(&self, field: &Field) -> Option<Place> {
        if field.is_list() {
            return None;
        }
        let slot = self.slot(field)?;
        if field.is_generic() {
            return element(self.file, slot, field.is_reference());
        }
        let at = if field.is_reference() && !plain_string(field.kind, field.flags) {
            self.file.follow(slot)?
        } else {
            slot
        };
        Some(Place {
            kind: field.kind,
            flags: field.flags & STRUCT,
            at,
        })
    }

    /// Where the value of a field of exactly this type is; a generic field holding the type counts.
    fn scalar(&self, label: u32, kind: Type) -> Option<usize> {
        let place = self.place(self.field(label)?)?;
        (place.flags & STRUCT == 0 && place.kind == kind as u16).then_some(place.at)
    }

    /// A field's value whatever its type: a list as a [`List`], a struct, or the value. None where the struct has no
    /// such field, its reference is null, or the value is out of the bytes.
    pub fn value(&self, label: u32) -> Option<Value<'f>> {
        self.value_of(self.field(label)?)
    }

    /// As [`Struct::value`], of a field of this struct's template (from [`Struct::fields`]).
    pub fn value_of(&self, field: &Field) -> Option<Value<'f>> {
        if field.is_list() {
            return self.list_of(field).map(Value::List);
        }
        let place = self.place(field)?;
        self.file.value_at(place.kind, place.flags, place.at)
    }

    pub fn u8(&self, label: u32) -> Option<u8> {
        bytes::u8_at(self.file.bytes, self.scalar(label, Type::U8)?, "GFF4 U8").ok()
    }

    pub fn i8(&self, label: u32) -> Option<i8> {
        bytes::u8_at(self.file.bytes, self.scalar(label, Type::S8)?, "GFF4 S8")
            .ok()
            .map(|b| b as i8)
    }

    pub fn u16(&self, label: u32) -> Option<u16> {
        bytes::u16_at(self.file.bytes, self.scalar(label, Type::U16)?, "GFF4 U16").ok()
    }

    pub fn i16(&self, label: u32) -> Option<i16> {
        bytes::i16_at(self.file.bytes, self.scalar(label, Type::S16)?, "GFF4 S16").ok()
    }

    pub fn u32(&self, label: u32) -> Option<u32> {
        bytes::u32_at(self.file.bytes, self.scalar(label, Type::U32)?, "GFF4 U32").ok()
    }

    pub fn i32(&self, label: u32) -> Option<i32> {
        bytes::i32_at(self.file.bytes, self.scalar(label, Type::S32)?, "GFF4 S32").ok()
    }

    pub fn u64(&self, label: u32) -> Option<u64> {
        bytes::u64_at(self.file.bytes, self.scalar(label, Type::U64)?, "GFF4 U64").ok()
    }

    pub fn i64(&self, label: u32) -> Option<i64> {
        bytes::i64_at(self.file.bytes, self.scalar(label, Type::S64)?, "GFF4 S64").ok()
    }

    pub fn f32(&self, label: u32) -> Option<f32> {
        bytes::f32_at(self.file.bytes, self.scalar(label, Type::F32)?, "GFF4 F32").ok()
    }

    pub fn f64(&self, label: u32) -> Option<f64> {
        bytes::f64_at(self.file.bytes, self.scalar(label, Type::F64)?, "GFF4 F64").ok()
    }

    /// A whole-number field of any width and sign, widened; a U64 past the signed range wraps. None for a field that
    /// is no whole number.
    pub fn int(&self, label: u32) -> Option<i64> {
        Some(match self.value(label)? {
            Value::U8(v) => i64::from(v),
            Value::S8(v) => i64::from(v),
            Value::U16(v) => i64::from(v),
            Value::S16(v) => i64::from(v),
            Value::U32(v) => i64::from(v),
            Value::S32(v) => i64::from(v),
            Value::U64(v) => v as i64,
            Value::S64(v) => v,
            _ => return None,
        })
    }

    /// The floats of a field made of them (an F32's one, a Vector3's three, a Vector4's, Quaternion's or Color's
    /// four, a Matrix's sixteen), a generic field holding one of those with them. None for a field of another type.
    pub fn floats(&self, label: u32) -> Option<Floats> {
        let place = self.place(self.field(label)?)?;
        if place.flags & STRUCT != 0 {
            return None;
        }
        match Type::of(place.kind)?.floats() {
            0 => None,
            count => self.file.floats_at(place.at, count),
        }
    }

    pub fn vector3(&self, label: u32) -> Option<[f32; 3]> {
        let f = self.file.floats_at(self.scalar(label, Type::Vector3)?, 3)?;
        Some([f[0], f[1], f[2]])
    }

    pub fn vector4(&self, label: u32) -> Option<[f32; 4]> {
        self.file.four_floats(self.scalar(label, Type::Vector4)?)
    }

    pub fn quaternion(&self, label: u32) -> Option<[f32; 4]> {
        self.file.four_floats(self.scalar(label, Type::Quaternion)?)
    }

    pub fn color(&self, label: u32) -> Option<[f32; 4]> {
        self.file.four_floats(self.scalar(label, Type::Color)?)
    }

    pub fn matrix(&self, label: u32) -> Option<[f32; 16]> {
        Some(self.file.floats_at(self.scalar(label, Type::Matrix)?, 16)?.values)
    }

    /// A string field's text; empty for a field whose offset is null.
    pub fn string(&self, label: u32) -> Option<String> {
        self.file.string_at(self.scalar(label, Type::String)?)
    }

    /// A talk-table string field: its id and the offset of its own text.
    pub fn tlk(&self, label: u32) -> Option<TlkString> {
        let at = self.scalar(label, Type::TlkString)?;
        Some(TlkString {
            strref: self.file.u32(at)?,
            text: self.file.u32(at.checked_add(4)?)?,
        })
    }

    /// A talk-table string field's own text (a character's name in a save); empty where the field has none. The text
    /// word is 0 there, not [`NULL`]: the data's first bytes are the top struct, never a string.
    pub fn tlk_text(&self, label: u32) -> Option<String> {
        let at = self.scalar(label, Type::TlkString)?.checked_add(4)?;
        if self.file.u32(at)? == 0 {
            return Some(String::new());
        }
        self.file.string_at(at)
    }

    /// A struct field, held in place or by reference, or a generic field holding a struct. None for a null reference
    /// and for a template the file lacks.
    pub fn child(&self, label: u32) -> Option<Self> {
        let place = self.place(self.field(label)?)?;
        if place.flags & STRUCT == 0 {
            return None;
        }
        self.file.struct_at(place.kind as usize, place.at)
    }

    /// A list field's elements. None where the struct has no such field, the field is no list, its offset is null,
    /// or the count and elements run out of the bytes; an empty list that is there is `Some` and empty.
    pub fn list(&self, label: u32) -> Option<List<'f>> {
        self.list_of(self.field(label)?)
    }

    fn list_of(&self, field: &Field) -> Option<List<'f>> {
        if !field.is_list() {
            return None;
        }
        let at = self.file.follow(self.slot(field)?)?;
        let count = self.file.u32(at)? as usize;
        let flags = field.flags & !LIST;
        let stride = self.file.size_of(field.kind, flags)?;
        let first = at.checked_add(4)?;
        // The whole list lies in the bytes, so no element's place can overflow later.
        bytes::slice(self.file.bytes, first, count.checked_mul(stride)?, "GFF4 list").ok()?;
        Some(List {
            file: self.file,
            kind: field.kind,
            flags,
            first,
            count,
            stride,
        })
    }

    /// Whether the struct has a list field of the label that points at a list, empty or not.
    pub fn has_list(&self, label: u32) -> bool {
        self.field(label)
            .filter(|f| f.is_list())
            .and_then(|f| self.file.u32(self.slot(f)?))
            .is_some_and(|offset| offset != NULL)
    }

    /// A list's structs: of one template, in place or by reference, or a generic list's elements that are structs. A
    /// reference that names none is left out. Empty for a field that is no such list.
    pub fn structs(&self, label: u32) -> Vec<Self> {
        self.list(label).map_or_else(Vec::new, |list| list.structs().collect())
    }

    /// A list of U32 or S32 values, as 32-bit words. Empty for a field that is no such list.
    pub fn numbers(&self, label: u32) -> Vec<u32> {
        let bytes = self
            .list_bytes(label, Type::U32)
            .or_else(|| self.list_bytes(label, Type::S32))
            .unwrap_or_default();
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect()
    }

    /// A list of strings (a campaign's package list): each element a string's slot. A string that fails to read ends
    /// the list there. Empty for a field that is no such list.
    pub fn strings(&self, label: u32) -> Vec<String> {
        let Some(list) = self.list(label) else {
            return Vec::new();
        };
        if !plain_string(list.kind, list.flags & !REFERENCE) {
            return Vec::new();
        }
        (0..list.count)
            .map_while(|i| self.file.string_at(list.first + i * list.stride))
            .collect()
    }

    /// The elements of a list of numbers or vectors as the file has them, little-endian and one after another (a
    /// Vector3 in 16 bytes, its fourth float junk): a mesh's vertices and indices are such lists a megabyte long, and
    /// this copies nothing. None for a field that is no list of exactly this type held in place.
    pub fn list_bytes(&self, label: u32, element: Type) -> Option<&'f [u8]> {
        let list = self.list(label)?;
        if list.kind != element as u16 || list.flags != 0 || matches!(element, Type::String | Type::TlkString) {
            return None;
        }
        bytes::slice(self.file.bytes, list.first, list.count * list.stride, "GFF4 list").ok()
    }

    /// The floats of a list of F32. Empty for a field that is no such list.
    pub fn float_list(&self, label: u32) -> Vec<f32> {
        self.list_bytes(label, Type::F32)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    }
}

/// A generic value's 8 bytes at `slot`: its type and flags, and where its value is: right after them, or with
/// `reference` at the data offset held there (a plain string never: its slot is its offset either way).
fn element(file: &File<'_>, slot: usize, reference: bool) -> Option<Place> {
    let word = file.u32(slot)?;
    let (kind, flags) = ((word & 0xFFFF) as u16, (word >> 16) as u16);
    let value = slot.checked_add(4)?;
    let at = if reference && !plain_string(kind, flags) {
        file.follow(value)?
    } else {
        value
    };
    Some(Place { kind, flags, at })
}

/// A list's elements: a count of values one after another, each of the list's type, a reference to one, or a generic
/// value naming its own.
#[derive(Clone, Copy, Debug)]
pub struct List<'f> {
    file: &'f File<'f>,
    kind: u16,
    /// The field's flags without [`LIST`].
    flags: u16,
    first: usize,
    count: usize,
    stride: usize,
}

impl<'f> List<'f> {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The elements' type: a [`Type`] as its number, a template's index for a list of structs, or [`GENERIC`].
    pub fn element_kind(&self) -> u16 {
        self.kind
    }

    /// The elements' flags: [`STRUCT`], [`REFERENCE`].
    pub fn element_flags(&self) -> u16 {
        self.flags
    }

    /// The bytes one element takes in the list.
    pub fn stride(&self) -> usize {
        self.stride
    }

    fn place(&self, index: usize) -> Option<Place> {
        if index >= self.count {
            return None;
        }
        let slot = self.first + index * self.stride;
        let reference = self.flags & REFERENCE != 0;
        if self.kind == GENERIC && self.flags & STRUCT == 0 {
            return element(self.file, slot, reference);
        }
        let at = if reference && !plain_string(self.kind, self.flags & STRUCT) {
            self.file.follow(slot)?
        } else {
            slot
        };
        Some(Place {
            kind: self.kind,
            flags: self.flags & STRUCT,
            at,
        })
    }

    /// The element at an index. None past the end, for a null reference, and for a value out of the bytes.
    pub fn get(&self, index: usize) -> Option<Value<'f>> {
        let place = self.place(index)?;
        self.file.value_at(place.kind, place.flags, place.at)
    }

    /// Every element in order, a null reference or an unreadable one as `None`.
    pub fn iter(&self) -> impl Iterator<Item = Option<Value<'f>>> + '_ {
        (0..self.count).map(|i| self.get(i))
    }

    /// The elements that are structs, in order: a null reference, and a generic element that is no struct, left out.
    pub fn structs(&self) -> impl Iterator<Item = Struct<'f>> + '_ {
        (0..self.count).filter_map(|i| {
            let place = self.place(i)?;
            if place.flags & STRUCT == 0 {
                return None;
            }
            self.file.struct_at(place.kind as usize, place.at)
        })
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!((s.f32(2), s.i32(2)), (Some(2.5), None));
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
}
