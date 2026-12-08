//! An FMOD sample bank (`.fsb`, FSB4), its headers read from bytes: the bank's header and each sample's name, length,
//! rate, channels, codec, loop, 3-D distances and sync points, and where the sample's bytes lie in the file. And IMA
//! ADPCM, the codec of the game's sound effects, ambience and interface, decoded to 16-bit PCM. MPEG, the voice's and
//! the music's, is left as its bytes, frames as stored, for the host's decoder.
//!
//! The layout is the one DAOLib's reader took from the install's 9,052 banks (DAOLib `src/dao/core/Fsb.cpp` and
//! `dev/AUDIO.md`, "A bank"), every one FSB4 version 0x00040000 with header mode 0x20. Little-endian throughout.
//!
//! The bank's header, [`HEADER_SIZE`] bytes:
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 4 | `FSB4` |
//! | 4 | 4 | sample count |
//! | 8 | 4 | size of the samples' headers |
//! | 12 | 4 | size of the data |
//! | 16 | 4 | version, 0x00040000 |
//! | 20 | 4 | header mode ([`bank_mode`]), 0x20 in every bank of the game's |
//! | 24 | 8 | zero |
//! | 32 | 16 | a hash |
//!
//! The samples' headers follow, each its own size first, and the data after them at 48 plus their size (4,465 banks pad
//! that size by 16 bytes past the last header so the data starts at a 32-byte boundary). Each sample's data follows the
//! one before it in the headers' order.
//!
//! A sample's header, [`SAMPLE_HEADER_SIZE`] bytes and more where it has sync points:
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 2 | the header's size |
//! | 2 | 30 | name, NUL-padded |
//! | 32 | 4 | length in frames |
//! | 36 | 4 | stored size in bytes, a multiple of 32 |
//! | 40 | 4 | loop start, in frames |
//! | 44 | 4 | loop end |
//! | 48 | 4 | mode bits ([`mode`]) |
//! | 52 | 4 | default rate, Hz |
//! | 56 | 2 | volume |
//! | 58 | 2 | pan |
//! | 60 | 2 | priority |
//! | 62 | 2 | channels |
//! | 64 | 4 | 3-D minimum distance, a float |
//! | 68 | 4 | 3-D maximum distance |
//! | 72 | 4 | frequency variation |
//! | 76 | 2 | volume variation |
//! | 78 | 2 | pan variation |
//! | 80 | | sync points, where the header is larger: `SYNC`, a `u32` count, that many `u32` offsets in frames |
//!
//! A bank can be hundreds of megabytes (the music's is 310 MB), so nothing here needs the whole file: the caller reads
//! the first [`HEADER_SIZE`] bytes, asks [`headers_len`] how much more the samples' headers take, reads that, and gives
//! the lot to [`Bank::parse_headers`] with the file's size. A sample's bytes are then at [`Sample::offset`].

use crate::bytes::{self, ReadError};

mod ima;

pub use ima::decode_ima;

/// The bank's header, before the samples' headers.
pub const HEADER_SIZE: usize = 48;
/// A sample's header without its sync points.
pub const SAMPLE_HEADER_SIZE: usize = 80;
/// The version every bank of the game has; another is refused.
pub const VERSION: u32 = 0x0004_0000;

/// A sample's name field, NUL-padded.
const NAME_SIZE: usize = 30;
/// `SYNC` and the count, before a sample's sync points.
const SYNC_HEADER: usize = 8;

/// A sample's mode bits (FMOD's `FSOUND_` flags): those the game's banks have and those a codec is told by.
pub mod mode {
    pub const BITS_8: u32 = 0x8;
    pub const BITS_16: u32 = 0x10;
    pub const MONO: u32 = 0x20;
    pub const STEREO: u32 = 0x40;
    pub const MPEG: u32 = 0x200;
    pub const IS_2D: u32 = 0x2000;
    pub const SYNC_POINTS_NO_NAMES: u32 = 0x4000;
    pub const MPEG_LAYER_2: u32 = 0x4_0000;
    pub const IS_3D: u32 = 0x10_0000;
    pub const IMA_ADPCM: u32 = 0x40_0000;
    pub const VAG: u32 = 0x80_0000;
    pub const XMA: u32 = 0x100_0000;
    pub const GC_ADPCM: u32 = 0x200_0000;
    pub const OGG: u32 = 0x800_0000;
    pub const MPEG_LAYER_3: u32 = 0x1000_0000;
    pub const IMA_ADPCM_STEREO: u32 = 0x2000_0000;
    pub const SYNC_POINTS: u32 = 0x8000_0000;
}

/// The bank's header mode bits.
pub mod bank_mode {
    /// Samples after the first have 8-byte headers: refused, no bank of the game's has it.
    pub const BASIC_HEADERS: u32 = 0x2;
    /// The bank is enciphered: refused.
    pub const ENCRYPTED: u32 = 0x4;
    /// MPEG frames are padded: every bank of the game's.
    pub const MPEG_PADDED: u32 = 0x20;
}

/// How a sample's bytes are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Pcm8,
    Pcm16,
    ImaAdpcm,
    /// MPEG, frames as stored.
    Mpeg,
    /// A console's codec (VAG, XMA, GameCube ADPCM) or Ogg: none in the game's banks.
    Other,
}

/// The codec a sample's mode bits name: IMA ADPCM first, then MPEG of any layer, then the consoles' and Ogg, else PCM
/// of 8 bits where that bit is set and of 16 otherwise.
pub fn codec_of(mode: u32) -> Codec {
    if mode & mode::IMA_ADPCM != 0 {
        Codec::ImaAdpcm
    } else if mode & (mode::MPEG | mode::MPEG_LAYER_2 | mode::MPEG_LAYER_3) != 0 {
        Codec::Mpeg
    } else if mode & (mode::VAG | mode::XMA | mode::GC_ADPCM | mode::OGG) != 0 {
        Codec::Other
    } else if mode & mode::BITS_8 != 0 {
        Codec::Pcm8
    } else {
        Codec::Pcm16
    }
}

/// The bank's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub samples: u32,
    /// The samples' headers, padded so the data starts at a 32-byte boundary.
    pub headers_size: u32,
    pub data_size: u32,
    /// [`VERSION`].
    pub version: u32,
    /// [`bank_mode`] bits.
    pub mode: u32,
    pub hash: [u8; 16],
}

/// A sample of a bank.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// `"36451_m.wav"`, as stored.
    pub name: String,
    /// Its length in samples a channel.
    pub frames: u32,
    /// Its bytes, a multiple of 32.
    pub size: u32,
    /// In frames; the game's are 0 to `frames - 1`.
    pub loop_start: u32,
    pub loop_end: u32,
    /// [`mode`] bits.
    pub mode: u32,
    /// The default frequency, Hz.
    pub rate: i32,
    pub volume: u16,
    pub pan: i16,
    pub priority: u16,
    pub channels: u16,
    /// 3-D; 1 and 10000 in every sample of the game's.
    pub min_distance: f32,
    pub max_distance: f32,
    /// The variations of frequency, volume and pan: 0 in the game's.
    pub vary_rate: i32,
    pub vary_volume: u16,
    pub vary_pan: i16,
    /// Offsets in frames, ascending; empty for none. Only the music's streamed bank has them.
    pub sync_points: Vec<u32>,
    /// Where its bytes start in the bank's file.
    pub offset: u64,
    /// [`codec_of`] its mode.
    pub codec: Codec,
}

/// How many bytes from the file's start hold the bank's header and all its samples' headers, from the bank's header
/// alone (the file's first [`HEADER_SIZE`] bytes): what a caller reads before [`Bank::parse_headers`].
pub fn headers_len(header: &[u8]) -> Result<usize, ReadError> {
    let size = bytes::u32_at(header, 8, "the size of the samples' headers")? as usize;
    HEADER_SIZE.checked_add(size).ok_or(ReadError {
        at: 8,
        what: "the size of the samples' headers",
    })
}

/// A bank's header and its samples.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    pub header: Header,
    pub samples: Vec<Sample>,
}

impl Bank {
    /// A bank from its whole bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        Self::parse_headers(bytes, bytes.len() as u64)
    }

    /// A bank from the start of its file, at least [`headers_len`] bytes of it, and the file's whole size, against
    /// which each sample's place is checked. Refused: bytes that do not start with `FSB4`, a version other than
    /// [`VERSION`], a bank with 8-byte sample headers or enciphered, headers that run past `headers`, a sample header
    /// smaller than [`SAMPLE_HEADER_SIZE`] or past the headers' end, sync points that do not fit their header, and a
    /// sample whose bytes would lie past the file's end.
    pub fn parse_headers(headers: &[u8], file_size: u64) -> Result<Self, ReadError> {
        if bytes::slice(headers, 0, 4, "the FSB4 magic")? != b"FSB4" {
            return Err(ReadError {
                at: 0,
                what: "the FSB4 magic",
            });
        }
        let mut hash = [0; 16];
        hash.copy_from_slice(bytes::slice(headers, 32, 16, "the bank's hash")?);
        let header = Header {
            samples: bytes::u32_at(headers, 4, "the sample count")?,
            headers_size: bytes::u32_at(headers, 8, "the size of the samples' headers")?,
            data_size: bytes::u32_at(headers, 12, "the size of the data")?,
            version: bytes::u32_at(headers, 16, "the version")?,
            mode: bytes::u32_at(headers, 20, "the header mode")?,
            hash,
        };
        if header.version != VERSION {
            return Err(ReadError {
                at: 16,
                what: "an FSB4 version this reads (0x00040000)",
            });
        }
        if header.mode & (bank_mode::BASIC_HEADERS | bank_mode::ENCRYPTED) != 0 {
            return Err(ReadError {
                at: 20,
                what: "a bank with full sample headers that is not enciphered",
            });
        }
        let table = bytes::slice(
            headers,
            HEADER_SIZE,
            header.headers_size as usize,
            "the samples' headers",
        )?;
        // A header is at least 80 bytes, so the table bounds the count whatever the file says.
        let mut samples = Vec::with_capacity((header.samples as usize).min(table.len() / SAMPLE_HEADER_SIZE));
        let mut offset = HEADER_SIZE as u64 + u64::from(header.headers_size);
        let mut place = 0;
        for _ in 0..header.samples {
            let at = HEADER_SIZE + place;
            let size = usize::from(bytes::u16_at(table, place, "a sample header's size")?);
            if size < SAMPLE_HEADER_SIZE {
                return Err(ReadError {
                    at,
                    what: "a sample header of 80 bytes or more",
                });
            }
            let sample = sample_of(
                bytes::slice(table, place, size, "a sample's header")?,
                at,
                offset,
                file_size,
            )?;
            offset += u64::from(sample.size);
            place += size;
            samples.push(sample);
        }
        Ok(Self { header, samples })
    }

    /// The sample of a name in any case of ASCII letters, with or without its extension; the first in the bank's order.
    pub fn find(&self, name: &str) -> Option<&Sample> {
        self.samples.iter().find(|sample| {
            let stem = sample
                .name
                .rfind('.')
                .map_or(sample.name.as_str(), |dot| &sample.name[..dot]);
            sample.name.eq_ignore_ascii_case(name) || stem.eq_ignore_ascii_case(name)
        })
    }
}

/// A sample's bytes out of the whole bank's bytes; none where they are not within them.
pub fn bytes_of<'a>(bank: &'a [u8], sample: &Sample) -> Option<&'a [u8]> {
    let start = usize::try_from(sample.offset).ok()?;
    bank.get(start..start.checked_add(sample.size as usize)?)
}

/// A sample from its header, `at` the header's place in the file for an error.
fn sample_of(header: &[u8], at: usize, offset: u64, file_size: u64) -> Result<Sample, ReadError> {
    let name = bytes::slice(header, 2, NAME_SIZE, "a sample's name")?;
    let name = name.split(|&b| b == 0).next().unwrap_or_default();
    let mode = bytes::u32_at(header, 48, "a sample's mode")?;
    let size = bytes::u32_at(header, 36, "a sample's size")?;
    let sync_points = sync_point_words(&header[SAMPLE_HEADER_SIZE..], at + SAMPLE_HEADER_SIZE)?;
    offset
        .checked_add(u64::from(size))
        .filter(|&end| end <= file_size)
        .ok_or(ReadError {
            at,
            what: "a sample's bytes within the file",
        })?;
    Ok(Sample {
        // Bytes that are not UTF-8 (none in the game's banks, whose names are ASCII) become U+FFFD.
        name: String::from_utf8_lossy(name).into_owned(),
        frames: bytes::u32_at(header, 32, "a sample's length")?,
        size,
        loop_start: bytes::u32_at(header, 40, "a sample's loop start")?,
        loop_end: bytes::u32_at(header, 44, "a sample's loop end")?,
        mode,
        rate: bytes::i32_at(header, 52, "a sample's rate")?,
        volume: bytes::u16_at(header, 56, "a sample's volume")?,
        pan: bytes::i16_at(header, 58, "a sample's pan")?,
        priority: bytes::u16_at(header, 60, "a sample's priority")?,
        channels: bytes::u16_at(header, 62, "a sample's channels")?,
        min_distance: bytes::f32_at(header, 64, "a sample's minimum distance")?,
        max_distance: bytes::f32_at(header, 68, "a sample's maximum distance")?,
        vary_rate: bytes::i32_at(header, 72, "a sample's frequency variation")?,
        vary_volume: bytes::u16_at(header, 76, "a sample's volume variation")?,
        vary_pan: bytes::i16_at(header, 78, "a sample's pan variation")?,
        sync_points: sync_points.iter().map(|&word| u32::from_le_bytes(word)).collect(),
        offset,
        codec: codec_of(mode),
    })
}

/// A sample's sync points, from what its header has past the 80 bytes: none for nothing there, and none for something
/// that does not begin `SYNC` (which no bank of the game's has); refused where the count asks for more than is there.
fn sync_point_words(extra: &[u8], at: usize) -> Result<&[[u8; 4]], ReadError> {
    if extra.len() < SYNC_HEADER || &extra[..4] != b"SYNC" {
        return Ok(&[]);
    }
    let count = bytes::u32_at(extra, 4, "a sample's sync point count")? as usize;
    extra[SYNC_HEADER..].as_chunks::<4>().0.get(..count).ok_or(ReadError {
        at,
        what: "a sample's sync points within its header",
    })
}

#[cfg(test)]
mod tests;
