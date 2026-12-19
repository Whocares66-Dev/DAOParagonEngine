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

mod file;
mod structure;
#[cfg(test)]
pub(crate) mod test_file;
#[cfg(test)]
mod tests;

use std::borrow::Cow;

use file::Sections;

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

#[derive(Clone, Debug)]
pub struct File<'a> {
    bytes: &'a [u8],
    sections: Sections,
}

/// A struct of the file: its id and its fields. It borrows the file's bytes, not the [`File`].
#[derive(Clone, Debug)]
pub struct Struct<'a> {
    bytes: &'a [u8],
    sections: Sections,
    index: usize,
    id: u32,
    // Public struct views own their fields. List callbacks borrow the reusable decoding buffer.
    fields: Cow<'a, [Field<'a>]>,
}
