use super::{File, Struct};
use crate::bytes::{self, ReadError};

pub(super) const HEADER_SIZE: usize = 56;
pub(super) const STRUCT_SIZE: usize = 12;
pub(super) const FIELD_SIZE: usize = 12;
pub(super) const LABEL_SIZE: usize = 16;

/// Where one section is and how much of it there is (entries or bytes, as the section counts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Section {
    pub(super) at: usize,
    pub(super) count: usize,
}

/// The six sections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sections {
    pub(super) structs: Section,
    pub(super) fields: Section,
    pub(super) labels: Section,
    pub(super) data: Section,
    pub(super) indices: Section,
    pub(super) lists: Section,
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
        self.struct_at(0)
            .expect("GFF3 parsing validates the first struct record")
    }

    /// The struct at an index among the file's structs: its id and its fields. None past the last. A field whose
    /// index names no field of the file is left out, and a field list that runs out of the field indices ends there.
    pub fn struct_at(&self, index: usize) -> Option<Struct<'a>> {
        Struct::at(self.bytes, self.sections, index)
    }
}

/// Letters up to a NUL, trailing spaces left off; empty where they are not ASCII.
pub(super) fn ascii(letters: &[u8]) -> &str {
    let end = letters.iter().position(|b| *b == 0).unwrap_or(letters.len());
    match std::str::from_utf8(&letters[..end]) {
        Ok(text) if text.is_ascii() => text.trim_end_matches(' '),
        _ => "",
    }
}
