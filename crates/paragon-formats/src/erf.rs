//! The game's resource archive (ERF): a header, a directory of named entries, and the entries' bytes.
//!
//! The base game's packages (`packages\core\data\*.erf`, the campaign's) and the `.rim` files a level's rooms come in
//! are version 2.0: a `.rim` is the same file under another extension, and what tells them apart to the resource
//! manager is the extension alone ([`crate::resources::Kind`]). The add-ins' archives are version 2.2, whose directory
//! is plain and whose entries may be Blowfish-ECB enciphered: [`Directory::bytes_of`] refuses enciphered archives,
//! while [`crypto`] provides pure-Rust MD5, Blowfish ECB, and runtime GOG executable key extraction ([`KeyRing`]) with
//! no keys embedded in the crate.
//!
//! Version 2.0 (read from the install's own files and DAOLib's `Erf.cpp`):
//!
//! | offset | size | what |
//! |---|---|---|
//! | 0 | 16 | the magic, `ERF V2.0` as eight UTF-16LE units |
//! | 16 | 4 | the number of entries |
//! | 20 | 12 | a year, a day and a word, which the reader skips |
//! | 32 | 72 each | the entries: the name as 32 UTF-16LE units, NUL-padded, then the offset (u32) and the size (u32) |
//!
//! Version 2.2 (as DAOLib reads it, after xoreos's `erffile.cpp`, and `ErfSource.cpp`):
//!
//! | offset | size | what |
//! |---|---|---|
//! | 0 | 16 | the magic, `ERF V2.2` |
//! | 16 | 4 | the number of entries |
//! | 32 | 4 | flags: bits 4 to 7 how the entries are enciphered (0 not, 2 Blowfish), bits 29 to 31 how compressed (0 not) |
//! | 36 | 4 | module id |
//! | 40 | 16 | password MD5 digest |
//! | 56 | 76 each | the entries: the name, the offset, the packed size, the size |
//!
//! An archive is large (the largest of the install is 425 MiB), so the reader takes the directory's bytes alone
//! ([`Header::directory_size`] says how many) and gives each entry's place; the caller reads those bytes from the file.

pub mod crypto;

pub use crypto::{Blowfish, KeyRing, decrypt_entry_in_place, md5, parse_wcstoui64_base0};

use std::fmt;

use crate::bytes::{self, ReadError};

/// The magic's size: eight UTF-16LE units.
const MAGIC_SIZE: usize = 16;
/// Where the entry count is, in both versions.
const COUNT_AT: usize = 16;
/// Where version 2.2 keeps its flags.
const FLAGS_AT: usize = 32;
/// Where version 2.2 keeps its module id.
const MODULE_ID_AT: usize = 36;
/// Where version 2.2 keeps its password MD5 digest (16 bytes).
const PASSWORD_DIGEST_AT: usize = 40;
/// Version 2.0's header size and entry size.
pub const HEADER_SIZE_V20: usize = 32;
pub const ENTRY_SIZE_V20: usize = 72;
/// Version 2.2's.
pub const HEADER_SIZE_V22: usize = 56;
pub const ENTRY_SIZE_V22: usize = 76;
/// A name's field: 32 UTF-16LE units, NUL-padded (the game's own names have up to 31).
const NAME_UNITS: usize = 32;
const NAME_SIZE: usize = NAME_UNITS * 2;

const MAGIC_V20: [u8; MAGIC_SIZE] = magic(*b"ERF V2.0");
const MAGIC_V22: [u8; MAGIC_SIZE] = magic(*b"ERF V2.2");

const fn magic(text: [u8; 8]) -> [u8; MAGIC_SIZE] {
    let mut out = [0; MAGIC_SIZE];
    let mut i = 0;
    while i < 8 {
        out[i * 2] = text[i];
        i += 1;
    }
    out
}

/// An archive's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V20,
    V22,
}

/// What an archive's header says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub version: Version,
    /// How many entries the directory has.
    pub count: u32,
    /// Version 2.2's flags; 0 for 2.0.
    pub flags: u32,
    /// Version 2.2's module id (offset 36); 0 for 2.0.
    pub module_id: u32,
    /// Version 2.2's password MD5 digest (offset 40..56); `[0; 16]` for 2.0.
    pub password_digest: [u8; 16],
}

impl fmt::Debug for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Header")
            .field("version", &self.version)
            .field("count", &self.count)
            .field("flags", &self.flags)
            .field("module_id", &self.module_id)
            .field("has_password_digest", &(self.password_digest != [0; 16]))
            .finish()
    }
}

impl Header {
    /// How the entries are enciphered (flags bits 4 to 7): 0 not at all, 2 Blowfish ECB.
    pub fn encryption(&self) -> u32 {
        (self.flags >> 4) & 0xF
    }

    /// How the entries are compressed (flags bits 29 to 31): 0 not at all.
    pub fn compression(&self) -> u32 {
        (self.flags >> 29) & 0x7
    }

    /// Whether the entries' bytes are as the archive holds them: neither enciphered nor compressed.
    pub fn readable(&self) -> bool {
        self.encryption() == 0 && self.compression() == 0
    }

    /// Whether this is an uncompressed Dragon Age: Origins ERF V2.2 archive encrypted with Blowfish ECB.
    pub fn is_blowfish_dao(&self) -> bool {
        self.version == Version::V22 && self.encryption() == 2 && self.compression() == 0
    }

    fn sizes(&self) -> (usize, usize) {
        match self.version {
            Version::V20 => (HEADER_SIZE_V20, ENTRY_SIZE_V20),
            Version::V22 => (HEADER_SIZE_V22, ENTRY_SIZE_V22),
        }
    }

    /// How many bytes from the archive's first hold its header and directory; none where the count is past what an
    /// address can hold.
    pub fn directory_size(&self) -> Option<usize> {
        let (header, entry) = self.sizes();
        usize::try_from(self.count)
            .ok()?
            .checked_mul(entry)?
            .checked_add(header)
    }
}

/// Reads an archive's header from its first bytes ([`HEADER_SIZE_V22`] of them serve either version).
pub fn read_header(start: &[u8]) -> Result<Header, ReadError> {
    let magic = bytes::slice(start, 0, MAGIC_SIZE, "an archive's magic")?;
    let (version, size) = if magic == MAGIC_V20 {
        (Version::V20, HEADER_SIZE_V20)
    } else if magic == MAGIC_V22 {
        (Version::V22, HEADER_SIZE_V22)
    } else {
        return Err(ReadError {
            at: 0,
            what: "an ERF of version 2.0 or 2.2",
        });
    };
    bytes::slice(start, 0, size, "an archive's header")?;
    let count = bytes::u32_at(start, COUNT_AT, "an archive's entry count")?;
    let (flags, module_id, password_digest) = match version {
        Version::V20 => (0, 0, [0; 16]),
        Version::V22 => {
            let flags = bytes::u32_at(start, FLAGS_AT, "an archive's flags")?;
            let module_id = bytes::u32_at(start, MODULE_ID_AT, "an archive's module id")?;
            let digest_bytes = bytes::slice(start, PASSWORD_DIGEST_AT, 16, "an archive's password digest")?;
            let mut password_digest = [0u8; 16];
            password_digest.copy_from_slice(digest_bytes);
            (flags, module_id, password_digest)
        }
    };
    Ok(Header {
        version,
        count,
        flags,
        module_id,
        password_digest,
    })
}

/// One entry of an archive's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name as the archive has it, with its extension (lower case in all the game's own).
    pub name: String,
    /// Where its bytes start in the archive.
    pub offset: u32,
    /// How many bytes it is.
    pub size: u32,
    /// How many bytes it takes in the archive: `size`, or the block-aligned / compressed size in V2.2.
    pub packed: u32,
}

impl Entry {
    /// The entry's unencrypted bytes' place in the archive's file.
    pub fn range(&self) -> std::ops::Range<u64> {
        let start = u64::from(self.offset);
        start..start + u64::from(self.size)
    }

    /// The entry's on-disk (packed / block-aligned) bytes' place in the archive's file.
    pub fn packed_range(&self) -> std::ops::Range<u64> {
        let start = u64::from(self.offset);
        start..start + u64::from(self.packed)
    }
}

/// An archive's directory: its header and its entries in the archive's order, any of them found by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directory {
    pub header: Header,
    pub entries: Vec<Entry>,
    /// The entries' names in lower case with their places, sorted; of two entries of one name the first.
    by_name: Vec<(String, usize)>,
}

impl Directory {
    /// Reads the directory from the archive's first bytes, which must hold it whole ([`Header::directory_size`]): a
    /// directory cut short is refused whole, none of it kept.
    pub fn read(start: &[u8]) -> Result<Self, ReadError> {
        let header = read_header(start)?;
        let (first, entry_size) = header.sizes();
        let whole = header.directory_size().ok_or(ReadError {
            at: COUNT_AT,
            what: "an archive's entry count",
        })?;
        bytes::slice(start, 0, whole, "an archive's directory")?;
        let v22 = header.version == Version::V22;
        let mut entries = Vec::new();
        for at in (first..whole).step_by(entry_size) {
            let numbers = at + NAME_SIZE;
            let offset = bytes::u32_at(start, numbers, "an entry's offset")?;
            let (packed, size) = if v22 {
                (
                    bytes::u32_at(start, numbers + 4, "an entry's packed size")?,
                    bytes::u32_at(start, numbers + 8, "an entry's size")?,
                )
            } else {
                let size = bytes::u32_at(start, numbers + 4, "an entry's size")?;
                (size, size)
            };
            entries.push(Entry {
                name: name_at(start, at)?,
                offset,
                size,
                packed,
            });
        }
        let mut by_name: Vec<(String, usize)> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.name.to_ascii_lowercase(), i))
            .collect();
        // By name, then by place: of two entries of one name the first stays first, and the later ones are dropped.
        by_name.sort();
        by_name.dedup_by(|later, first| later.0 == first.0);
        Ok(Self {
            header,
            entries,
            by_name,
        })
    }

    /// Whether the entries' bytes can be read as they are ([`Header::readable`]).
    pub fn readable(&self) -> bool {
        self.header.readable()
    }

    /// The entry of a name, without regard to ASCII case; of two of one name, the first.
    pub fn find(&self, name: &str) -> Option<&Entry> {
        let wanted = name.to_ascii_lowercase();
        self.by_name
            .binary_search_by(|(have, _)| have.as_str().cmp(&wanted))
            .ok()
            .map(|at| &self.entries[self.by_name[at].1])
    }

    /// An entry's bytes within the archive's whole bytes, for an archive held in memory. Refused for an enciphered or
    /// compressed archive, and where the entry runs past the archive's end.
    pub fn bytes_of<'a>(&self, archive: &'a [u8], entry: &Entry) -> Result<&'a [u8], ReadError> {
        let at = usize::try_from(entry.offset).map_err(|_| ReadError {
            at: usize::MAX,
            what: "an entry's offset",
        })?;
        if !self.readable() {
            return Err(ReadError {
                at,
                what: "an entry of an enciphered or compressed archive",
            });
        }
        let size = usize::try_from(entry.size).map_err(|_| ReadError {
            at,
            what: "an entry's size",
        })?;
        bytes::slice(archive, at, size, "an entry's bytes")
    }
}

/// An entry's name: its field's units up to the first NUL.
fn name_at(start: &[u8], at: usize) -> Result<String, ReadError> {
    let field = bytes::slice(start, at, NAME_SIZE, "an entry's name")?;
    let units = field
        .as_chunks::<2>()
        .0
        .iter()
        .position(|unit| *unit == [0, 0])
        .unwrap_or(NAME_UNITS);
    bytes::utf16_at(start, at, units, "an entry's name")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An archive of the entries given, of a version, laid out as the game's own: header, directory, then the bytes.
    fn archive(version: Version, flags: u32, files: &[(&str, &str)]) -> Vec<u8> {
        let (header, entry) = match version {
            Version::V20 => (HEADER_SIZE_V20, ENTRY_SIZE_V20),
            Version::V22 => (HEADER_SIZE_V22, ENTRY_SIZE_V22),
        };
        let mut out = vec![0; header + entry * files.len()];
        out[..MAGIC_SIZE].copy_from_slice(match version {
            Version::V20 => &MAGIC_V20,
            Version::V22 => &MAGIC_V22,
        });
        out[COUNT_AT..COUNT_AT + 4].copy_from_slice(&(files.len() as u32).to_le_bytes());
        if version == Version::V22 {
            out[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&flags.to_le_bytes());
        }
        for (i, (name, text)) in files.iter().enumerate() {
            let bytes = text.as_bytes();
            let at = header + i * entry;
            for (unit, letter) in name.encode_utf16().enumerate() {
                out[at + unit * 2..at + unit * 2 + 2].copy_from_slice(&letter.to_le_bytes());
            }
            let numbers = at + NAME_SIZE;
            let offset = out.len() as u32;
            let size = bytes.len() as u32;
            out[numbers..numbers + 4].copy_from_slice(&offset.to_le_bytes());
            if version == Version::V22 {
                out[numbers + 4..numbers + 8].copy_from_slice(&size.to_le_bytes());
                out[numbers + 8..numbers + 12].copy_from_slice(&size.to_le_bytes());
            } else {
                out[numbers + 4..numbers + 8].copy_from_slice(&size.to_le_bytes());
            }
            out.extend_from_slice(bytes);
        }
        out
    }

    /// A version 2.0 archive's directory shall give each entry's name, place and size in the archive's order, and an
    /// entry's bytes shall be the bytes at that place.
    #[test]
    fn a_plain_archives_entries_are_read_in_its_order_with_their_bytes() {
        let bytes = archive(Version::V20, 0, &[("abi_base.gda", "table"), ("core.tlk", "text!")]);
        let directory = Directory::read(&bytes).expect("a directory");
        assert_eq!(directory.header.count, 2);
        assert!(directory.readable());
        let names: Vec<&str> = directory.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["abi_base.gda", "core.tlk"]);
        assert_eq!(directory.entries[1].range(), 181..186);
        assert_eq!(directory.bytes_of(&bytes, &directory.entries[0]), Ok(&b"table"[..]));
        assert_eq!(directory.bytes_of(&bytes, &directory.entries[1]), Ok(&b"text!"[..]));
    }

    /// An entry shall be found by its name whatever the ASCII case asked or held, and of two entries of one name the
    /// first in the archive shall be the one found.
    #[test]
    fn an_entry_is_found_without_case_and_the_first_of_a_name_wins() {
        let bytes = archive(
            Version::V20,
            0,
            &[("Plot.PLO", "first"), ("other.gda", "x"), ("plot.plo", "second")],
        );
        let directory = Directory::read(&bytes).expect("a directory");
        let found = directory.find("PLOT.plo").expect("the entry");
        assert_eq!(directory.bytes_of(&bytes, found), Ok(&b"first"[..]));
        assert_eq!(directory.find("absent.gda"), None);
    }

    /// A name that fills its whole field shall be read as all 32 units, with no NUL to end it.
    #[test]
    fn a_name_that_fills_its_field_is_read_whole() {
        let name = "a".repeat(28) + ".gda";
        let bytes = archive(Version::V20, 0, &[(name.as_str(), "x")]);
        let directory = Directory::read(&bytes).expect("a directory");
        assert_eq!(directory.entries[0].name, name);
    }

    /// A version 2.2 archive's directory shall be read with its flags, and where the flags say its entries are
    /// enciphered or compressed, an entry's bytes shall be refused.
    #[test]
    fn an_enciphered_archives_directory_is_read_and_its_bytes_refused() {
        const COMPRESSED: u32 = 1 << 29;

        const BLOWFISH: u32 = 2 << 4;
        let bytes = archive(Version::V22, BLOWFISH, &[("kcc100.ncs", "cipher")]);
        let directory = Directory::read(&bytes).expect("a directory");
        assert_eq!(directory.header.version, Version::V22);
        assert_eq!(directory.header.encryption(), 2);
        assert!(!directory.readable());
        assert_eq!(directory.entries[0].name, "kcc100.ncs");
        assert_eq!(directory.entries[0].size, 6);
        assert!(directory.bytes_of(&bytes, &directory.entries[0]).is_err());

        let packed = archive(Version::V22, COMPRESSED, &[("a.gda", "z")]);
        let directory = Directory::read(&packed).expect("a directory");
        assert_eq!(directory.header.compression(), 1);
        assert!(directory.bytes_of(&packed, &directory.entries[0]).is_err());

        let plain = archive(Version::V22, 0, &[("a.gda", "z")]);
        let directory = Directory::read(&plain).expect("a directory");
        assert_eq!(directory.bytes_of(&plain, &directory.entries[0]), Ok(&b"z"[..]));
    }

    /// Bytes that are no archive of version 2.0 or 2.2, a header cut short, a directory cut short and an entry that
    /// runs past the archive's end shall each be refused, and none shall panic.
    #[test]
    fn what_is_no_archive_or_is_cut_short_is_refused() {
        assert!(read_header(b"GFF V4.0").is_err());
        assert!(read_header(&[]).is_err());
        let mut other = archive(Version::V20, 0, &[]);
        other[14] = b'3';
        assert!(read_header(&other).is_err());

        let whole = archive(Version::V20, 0, &[("a.gda", "abc")]);
        assert!(read_header(&whole[..HEADER_SIZE_V20 - 1]).is_err());
        assert!(Directory::read(&whole[..HEADER_SIZE_V20 + ENTRY_SIZE_V20 - 1]).is_err());

        let directory = Directory::read(&whole).expect("a directory");
        let cut = &whole[..whole.len() - 1];
        assert!(directory.bytes_of(cut, &directory.entries[0]).is_err());

        let mut many = archive(Version::V20, 0, &[]);
        many[COUNT_AT..COUNT_AT + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Directory::read(&many).is_err());
    }
}
