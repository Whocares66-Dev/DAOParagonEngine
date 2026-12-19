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

mod data;
mod schema;
#[cfg(test)]
pub(crate) mod test_file;
#[cfg(test)]
mod tests;
mod value;

use self::schema::letters;
use crate::bytes::{self, ReadError};

pub use self::data::{List, Struct};
pub use self::schema::{Field, Template, Type, primitive_size};
pub use self::value::{Floats, TlkString, Value};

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
        let max_total_fields = (bytes.len() / FIELD_SIZE).saturating_mul(4).max(65_536);
        let mut total_fields: usize = 0;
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
                total_fields = total_fields.saturating_add(field_count);
                if total_fields > max_total_fields {
                    return Err(ReadError {
                        at: t + 4,
                        what: "GFF4 total field count exceeds budget",
                    });
                }
                let base = field_offset as usize;
                let end = base.checked_add(field_count * FIELD_SIZE).ok_or(ReadError {
                    at: t + 8,
                    what: "GFF4 field offset overflow",
                })?;
                if end > bytes.len() {
                    return Err(ReadError {
                        at: t + 8,
                        what: "GFF4 field array past the end",
                    });
                }
                fields.reserve(field_count);
                for j in 0..field_count {
                    let f = base.checked_add(j * FIELD_SIZE).ok_or(ReadError {
                        at: t + 8,
                        what: "GFF4 field offset overflow",
                    })?;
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
        (!self.templates.is_empty()).then(|| Struct::new(self, 0, self.data))
    }

    /// A struct of a template at a place in the file's bytes: for a caller that keeps places (a save's objects).
    /// None for a template the file lacks.
    pub fn struct_at(&self, template: usize, at: usize) -> Option<Struct<'_>> {
        (template < self.templates.len()).then(|| Struct::new(self, template, at))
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
        counted_string(self.bytes, self.data, self.u32(slot)?)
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

pub(crate) fn integer_at(b: &[u8], at: usize, kind: Type) -> Option<i64> {
    let what = "GFF4 integer";
    Some(match kind {
        Type::U8 => i64::from(bytes::u8_at(b, at, what).ok()?),
        Type::S8 => i64::from(bytes::u8_at(b, at, what).ok()? as i8),
        Type::U16 => i64::from(bytes::u16_at(b, at, what).ok()?),
        Type::S16 => i64::from(bytes::i16_at(b, at, what).ok()?),
        Type::U32 => i64::from(bytes::u32_at(b, at, what).ok()?),
        Type::S32 => i64::from(bytes::i32_at(b, at, what).ok()?),
        Type::U64 => bytes::u64_at(b, at, what).ok()? as i64,
        Type::S64 => bytes::i64_at(b, at, what).ok()?,
        _ => return None,
    })
}

/// A data-relative UTF-16 string. Validate the full payload before trimming trailing zero units.
pub(crate) fn counted_string(b: &[u8], data: usize, offset: u32) -> Option<String> {
    if offset == NULL {
        return Some(String::new());
    }
    let at = data.checked_add(offset as usize)?;
    let count = bytes::u32_at(b, at, "GFF4 string").ok()? as usize;
    let start = at.checked_add(4)?;
    let raw = bytes::slice(b, start, count.checked_mul(2)?, "GFF4 string").ok()?;
    let units = raw.as_chunks::<2>().0;
    let count = units.iter().rposition(|unit| *unit != [0, 0]).map_or(0, |i| i + 1);
    bytes::utf16_at(b, start, count, "GFF4 string").ok()
}
