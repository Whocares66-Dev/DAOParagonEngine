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
            let mut sample = sample_of(bytes::slice(table, place, size, "a sample's header")?, at)?;
            let end = offset
                .checked_add(u64::from(sample.size))
                .filter(|end| *end <= file_size)
                .ok_or(ReadError {
                    at,
                    what: "a sample's bytes within the file",
                })?;
            sample.offset = offset;
            offset = end;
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
fn sample_of(header: &[u8], at: usize) -> Result<Sample, ReadError> {
    let name = bytes::slice(header, 2, NAME_SIZE, "a sample's name")?;
    let name = name.split(|&b| b == 0).next().unwrap_or_default();
    let mode = bytes::u32_at(header, 48, "a sample's mode")?;
    Ok(Sample {
        // Bytes that are not UTF-8 (none in the game's banks, whose names are ASCII) become U+FFFD.
        name: String::from_utf8_lossy(name).into_owned(),
        frames: bytes::u32_at(header, 32, "a sample's length")?,
        size: bytes::u32_at(header, 36, "a sample's size")?,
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
        sync_points: sync_points(
            header.get(SAMPLE_HEADER_SIZE..).unwrap_or_default(),
            at + SAMPLE_HEADER_SIZE,
        )?,
        offset: 0,
        codec: codec_of(mode),
    })
}

/// A sample's sync points, from what its header has past the 80 bytes: none for nothing there, and none for something
/// that does not begin `SYNC` (which no bank of the game's has); refused where the count asks for more than is there.
fn sync_points(extra: &[u8], at: usize) -> Result<Vec<u32>, ReadError> {
    if extra.len() < SYNC_HEADER || &extra[..4] != b"SYNC" {
        return Ok(Vec::new());
    }
    let count = bytes::u32_at(extra, 4, "a sample's sync point count")? as usize;
    if count > (extra.len() - SYNC_HEADER) / 4 {
        return Err(ReadError {
            at,
            what: "a sample's sync points within its header",
        });
    }
    (0..count)
        .map(|i| bytes::u32_at(extra, SYNC_HEADER + 4 * i, "a sample's sync point"))
        .collect()
}

/// A channel's block of IMA ADPCM: a 4-byte header and 32 bytes of nibbles.
const IMA_BLOCK: usize = 36;
/// A channel's block header: an `i16` sample, a `u8` step index and a byte unused.
const IMA_HEADER: usize = 4;
/// The frames a block holds: the header's sample and 63 nibbles, the block's last nibble not played.
const IMA_FRAMES: usize = 64;

/// IMA ADPCM's step sizes.
const IMA_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
/// How a nibble's low three bits move the step index.
const IMA_INDEX_STEPS: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
const IMA_LAST_STEP: i32 = IMA_STEPS.len() as i32 - 1;

/// FMOD's IMA ADPCM (the Xbox's, as vgmstream names it) decoded to 16-bit PCM, channels interleaved.
///
/// A block is 36 bytes a channel and 64 frames: the header's sample is the block's first frame and 63 nibbles give the
/// rest, the low nibble of a byte first. A stereo sample's block is 72 bytes: both channels' headers, then 4 bytes of
/// the first channel's nibbles and 4 of the second's in turn. `frames` is the sample's length: the last block is cut to
/// it. Refused: channels other than 1 or 2, and bytes short of the frames' blocks.
pub fn decode_ima(data: &[u8], frames: u32, channels: u16) -> Result<Vec<i16>, ReadError> {
    let channels = usize::from(channels);
    if !(1..=2).contains(&channels) {
        return Err(ReadError {
            at: 0,
            what: "IMA ADPCM of one or two channels",
        });
    }
    let frames = frames as usize;
    let block = IMA_BLOCK * channels;
    let blocks = frames.div_ceil(IMA_FRAMES);
    if data.len() / block < blocks {
        return Err(ReadError {
            at: data.len(),
            what: "IMA ADPCM blocks for every frame",
        });
    }
    let mut pcm = vec![0i16; frames * channels];
    for (b, input) in data.chunks_exact(block).take(blocks).enumerate() {
        let first = b * IMA_FRAMES;
        let count = IMA_FRAMES.min(frames - first);
        for c in 0..channels {
            let mut sample = i32::from(i16::from_le_bytes([input[IMA_HEADER * c], input[IMA_HEADER * c + 1]]));
            let mut index = i32::from(input[IMA_HEADER * c + 2]).min(IMA_LAST_STEP);
            pcm[first * channels + c] = sample as i16;
            // Frame f (1 to 63) is nibble f - 1: in a word of 4 bytes, 8 nibbles, the low first; a channel's words take
            // turns with the other channel's.
            for f in 1..count {
                let n = f - 1;
                let byte = input[IMA_HEADER * channels + ((n / 8) * channels + c) * 4 + (n % 8) / 2];
                let nibble = if n % 2 == 0 { byte & 0xF } else { byte >> 4 };
                let step = IMA_STEPS[index as usize];
                let mut delta = step >> 3;
                if nibble & 1 != 0 {
                    delta += step >> 2;
                }
                if nibble & 2 != 0 {
                    delta += step >> 1;
                }
                if nibble & 4 != 0 {
                    delta += step;
                }
                let moved = if nibble & 8 != 0 {
                    sample - delta
                } else {
                    sample + delta
                };
                sample = moved.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                index = (index + IMA_INDEX_STEPS[usize::from(nibble & 7)]).clamp(0, IMA_LAST_STEP);
                pcm[(first + f) * channels + c] = sample as i16;
            }
        }
    }
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample's header: its name, frames, stored size, mode and rate, with what follows the 80 bytes.
    fn sample_header(name: &str, frames: u32, size: u32, mode: u32, rate: i32, extra: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; SAMPLE_HEADER_SIZE];
        h[..2].copy_from_slice(&((SAMPLE_HEADER_SIZE + extra.len()) as u16).to_le_bytes());
        h[2..2 + name.len()].copy_from_slice(name.as_bytes());
        h[32..36].copy_from_slice(&frames.to_le_bytes());
        h[36..40].copy_from_slice(&size.to_le_bytes());
        h[40..44].copy_from_slice(&0u32.to_le_bytes());
        h[44..48].copy_from_slice(&frames.saturating_sub(1).to_le_bytes());
        h[48..52].copy_from_slice(&mode.to_le_bytes());
        h[52..56].copy_from_slice(&rate.to_le_bytes());
        h[56..58].copy_from_slice(&255u16.to_le_bytes());
        h[58..60].copy_from_slice(&128i16.to_le_bytes());
        h[60..62].copy_from_slice(&128u16.to_le_bytes());
        h[62..64].copy_from_slice(&(if mode & mode::STEREO != 0 { 2u16 } else { 1 }).to_le_bytes());
        h[64..68].copy_from_slice(&1.0f32.to_le_bytes());
        h[68..72].copy_from_slice(&10000.0f32.to_le_bytes());
        h.extend(extra);
        h
    }

    /// A bank of those sample headers, `pad` bytes after them and `data` bytes of data.
    fn bank(headers: &[Vec<u8>], pad: usize, data: usize) -> Vec<u8> {
        let table: usize = headers.iter().map(Vec::len).sum::<usize>() + pad;
        let mut b = Vec::new();
        b.extend(b"FSB4");
        b.extend((headers.len() as u32).to_le_bytes());
        b.extend((table as u32).to_le_bytes());
        b.extend((data as u32).to_le_bytes());
        b.extend(VERSION.to_le_bytes());
        b.extend(bank_mode::MPEG_PADDED.to_le_bytes());
        b.extend([0u8; 8]);
        b.extend([0xABu8; 16]);
        for h in headers {
            b.extend(h);
        }
        b.extend(std::iter::repeat_n(0u8, pad));
        b.extend((0..data).map(|i| i as u8));
        b
    }

    fn sync(points: &[u32]) -> Vec<u8> {
        let mut out = b"SYNC".to_vec();
        out.extend((points.len() as u32).to_le_bytes());
        for p in points {
            out.extend(p.to_le_bytes());
        }
        out
    }

    /// A bank shall give its header's words and hash, and each sample its name up to the NUL, its length, size, loop,
    /// mode, rate, channels and distances as its header has them, with the codec its mode names.
    #[test]
    fn a_bank_gives_its_header_and_each_samples_fields() {
        let bytes = bank(
            &[
                sample_header(
                    "36451_m.wav",
                    1000,
                    64,
                    mode::MPEG | mode::MONO | mode::IS_3D,
                    44100,
                    &[],
                ),
                sample_header(
                    "fire_lp.wav",
                    128,
                    96,
                    mode::IMA_ADPCM | mode::STEREO | mode::IMA_ADPCM_STEREO,
                    22050,
                    &[],
                ),
            ],
            0,
            160,
        );
        let bank = Bank::parse(&bytes).unwrap();
        assert_eq!(
            (bank.header.samples, bank.header.headers_size, bank.header.data_size),
            (2, 160, 160)
        );
        assert_eq!(
            (bank.header.version, bank.header.mode, bank.header.hash),
            (VERSION, 0x20, [0xAB; 16])
        );
        let voice = &bank.samples[0];
        assert_eq!(
            (voice.name.as_str(), voice.frames, voice.size, voice.rate),
            ("36451_m.wav", 1000, 64, 44100)
        );
        assert_eq!(
            (voice.loop_start, voice.loop_end, voice.channels, voice.codec),
            (0, 999, 1, Codec::Mpeg)
        );
        assert_eq!((voice.volume, voice.pan, voice.priority), (255, 128, 128));
        assert_eq!((voice.min_distance, voice.max_distance), (1.0, 10000.0));
        assert!(voice.sync_points.is_empty());
        let fire = &bank.samples[1];
        assert_eq!((fire.channels, fire.codec), (2, Codec::ImaAdpcm));
    }

    /// The data shall start where the samples' headers end by the header's size of them, padding included, and each
    /// sample's bytes follow the one before it in the headers' order.
    #[test]
    fn the_samples_bytes_follow_one_another_after_the_headers_and_their_padding() {
        let bytes = bank(
            &[
                sample_header("a.wav", 10, 64, mode::MPEG, 8000, &[]),
                sample_header("b.wav", 10, 32, mode::MPEG, 8000, &[]),
            ],
            16,
            96,
        );
        let bank = Bank::parse(&bytes).unwrap();
        let start = (HEADER_SIZE + 2 * SAMPLE_HEADER_SIZE + 16) as u64;
        assert_eq!((bank.samples[0].offset, bank.samples[1].offset), (start, start + 64));
        let b = bytes_of(&bytes, &bank.samples[1]).unwrap();
        assert_eq!((b.len(), b[0]), (32, 64));
        assert_eq!(bytes_of(&bytes[..bytes.len() - 1], &bank.samples[1]), None);
    }

    /// A caller that reads only the start of a bank's file shall be told from the bank's header how many bytes hold
    /// every sample's header, and the bank read from those bytes and the file's size is the one read from the whole.
    #[test]
    fn a_bank_is_read_from_its_headers_and_its_files_size_alone() {
        let bytes = bank(
            &[sample_header("a.wav", 10, 64, mode::MPEG, 8000, &sync(&[0, 5]))],
            0,
            64,
        );
        let len = headers_len(&bytes[..HEADER_SIZE]).unwrap();
        assert_eq!(len, HEADER_SIZE + SAMPLE_HEADER_SIZE + 16);
        assert_eq!(
            Bank::parse_headers(&bytes[..len], bytes.len() as u64),
            Bank::parse(&bytes)
        );
    }

    /// Where a sample's header is larger than 80 bytes and goes on with `SYNC`, the sample shall have that many sync
    /// points, in frames; a header that goes on with something else has none; and a count the header cannot hold is
    /// refused.
    #[test]
    fn a_larger_sample_header_holds_its_sync_points() {
        fn with(extra: &[u8]) -> Result<Bank, ReadError> {
            Bank::parse(&bank(
                &[sample_header("m.wav", 100, 32, mode::MPEG, 8000, extra)],
                0,
                32,
            ))
        }
        assert_eq!(with(&sync(&[0, 40, 80])).unwrap().samples[0].sync_points, [0, 40, 80]);
        assert!(with(b"JUNKJUNKJUNK").unwrap().samples[0].sync_points.is_empty());
        let mut short = sync(&[0, 40]);
        short[4] = 3;
        assert_eq!(
            with(&short).unwrap_err().what,
            "a sample's sync points within its header"
        );
    }

    /// A sample shall be found by its name in any case, with or without its extension; a name no sample has finds none.
    #[test]
    fn a_sample_is_found_by_name_in_any_case_with_or_without_its_extension() {
        let bytes = bank(&[sample_header("Fire_LP.wav", 10, 32, mode::MPEG, 8000, &[])], 0, 32);
        let bank = Bank::parse(&bytes).unwrap();
        assert!(bank.find("fire_lp").is_some() && bank.find("FIRE_LP.WAV").is_some());
        assert!(bank.find("fire").is_none() && bank.find("fire_lp.mp3").is_none());
    }

    /// Bytes that are not an FSB4 bank of the game's version shall be refused, and so shall a bank with basic headers
    /// or enciphered, headers cut short, a sample header smaller than 80 bytes, and a sample whose bytes would pass the
    /// file's end.
    #[test]
    fn what_is_not_a_whole_bank_this_reads_is_refused() {
        let good = bank(&[sample_header("a.wav", 10, 64, mode::MPEG, 8000, &[])], 0, 64);
        assert!(Bank::parse(&good).is_ok());
        let mut magic = good.clone();
        magic[3] = b'3';
        assert_eq!(Bank::parse(&magic).unwrap_err().what, "the FSB4 magic");
        let mut version = good.clone();
        version[16] = 1;
        assert_eq!(Bank::parse(&version).unwrap_err().at, 16);
        for bit in [bank_mode::BASIC_HEADERS, bank_mode::ENCRYPTED] {
            let mut moded = good.clone();
            moded[20] |= bit as u8;
            assert_eq!(Bank::parse(&moded).unwrap_err().at, 20);
        }
        for cut in 0..HEADER_SIZE + SAMPLE_HEADER_SIZE {
            assert!(Bank::parse(&good[..cut]).is_err(), "cut at {cut}");
        }
        let mut small = good.clone();
        small[HEADER_SIZE] = 79;
        assert_eq!(
            Bank::parse(&small).unwrap_err().what,
            "a sample header of 80 bytes or more"
        );
        assert_eq!(
            Bank::parse(&good[..good.len() - 1]).unwrap_err().what,
            "a sample's bytes within the file"
        );
        let mut many = good.clone();
        many[4] = 2;
        assert!(Bank::parse(&many).is_err());
    }

    /// The codec of a sample shall be IMA ADPCM where its mode has that bit, else MPEG for any MPEG bit, else other for
    /// a console's or Ogg's, else PCM of 8 bits for that bit and of 16 without it.
    #[test]
    fn a_samples_codec_is_named_by_its_mode_bits() {
        assert_eq!(codec_of(mode::IMA_ADPCM | mode::MPEG), Codec::ImaAdpcm);
        assert_eq!(codec_of(mode::MPEG_LAYER_3 | mode::BITS_16), Codec::Mpeg);
        assert_eq!(codec_of(mode::OGG), Codec::Other);
        assert_eq!(codec_of(mode::BITS_8 | mode::MONO), Codec::Pcm8);
        assert_eq!(codec_of(mode::MONO), Codec::Pcm16);
    }

    /// A block of IMA ADPCM shall give its header's sample as its first frame and one frame for each of its first 63
    /// nibbles, the low nibble of a byte first, each moving the sample by the step's eighth plus the step's parts its
    /// low bits name, down where its high bit is set, and moving the step by its low three bits.
    #[test]
    fn an_ima_block_is_its_headers_sample_and_sixty_three_nibbles() {
        let mut block = vec![0u8; IMA_BLOCK];
        block[..2].copy_from_slice(&100i16.to_le_bytes());
        block[2] = 0; // step index 0: a step of 7
        block[4] = 0xC4; // nibble 4 first, then nibble 0xC
        let pcm = decode_ima(&block, 64, 1).unwrap();
        assert_eq!(pcm.len(), 64);
        // Frame 1: step 7, delta 7 >> 3 = 0, plus 7 for bit 4: 107; the index goes 0 + 2 = 2 (a step of 9).
        // Frame 2: step 9, delta 9 >> 3 = 1, plus 9 for bit 4, down for bit 8: 97; the index goes 2 + 2 = 4.
        assert_eq!(&pcm[..3], [100, 107, 97]);
        // A sample of 10 frames takes the block's first ten.
        assert_eq!(decode_ima(&block, 10, 1).unwrap(), pcm[..10]);
    }

    /// A stereo sample's block shall hold both channels' headers and then their nibbles four bytes in turn, the frames
    /// interleaved in the answer; channels other than one or two and bytes short of the frames' blocks are refused.
    #[test]
    fn a_stereo_ima_block_takes_the_channels_words_in_turn() {
        let mut block = vec![0u8; 2 * IMA_BLOCK];
        block[..2].copy_from_slice(&100i16.to_le_bytes());
        block[4..6].copy_from_slice(&(-50i16).to_le_bytes());
        block[8] = 0x04; // the first channel's first nibble: up 7
        block[12] = 0x0C; // the second channel's first nibble: down 7
        let pcm = decode_ima(&block, 64, 2).unwrap();
        assert_eq!(&pcm[..4], [100, -50, 107, -57]);
        assert_eq!(pcm.len(), 128);
        assert!(decode_ima(&block, 65, 2).is_err());
        assert!(decode_ima(&block, 64, 3).is_err() && decode_ima(&block, 64, 0).is_err());
    }
}
