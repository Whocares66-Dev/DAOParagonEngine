//! A picture of an Xbox 360 texture (`.xds`), the form the console interface's atlases come in, as plain RGBA8.
//!
//! An `.xds` file is the texture's memory as the console's GPU reads it, then a 52-byte big-endian `D3DTexture`: thirteen
//! dwords, of which 7, 8 and 9 are the first three of the GPU's texture fetch constant (Xenia's `xe_gpu_texture_fetch_t`,
//! `src/xenia/gpu/xenos.h`, documents the fields). The memory may stop short of the last rows of tiles; what is missing is
//! transparent black.
//!
//! The pixels differ from a PC texture's in two ways: each 2 or 4 bytes are swapped as the fetch constant's endianness
//! says, and the 4x4 blocks (or, uncompressed, the pixels) are stored in 32x32 tiles rather than in rows
//! ([`tiled_offset`]). Undone, the blocks are those of a DDS, and [`crate::dds`] decodes them.
//!
//! Formats decoded: `k_8_8_8_8`, `k_DXT1`, `k_DXT2_3` and `k_DXT4_5`, which are all the interface's files use.

use crate::bytes::u32_at;
use crate::dds::{self, Image};

/// The `D3DTexture` at the end of the file.
const TRAILER: usize = 52;
/// Where its fetch constant starts: its eighth dword.
const FETCH: usize = 28;
/// The blocks a tile is wide and high.
const TILE: u32 = 32;

/// The parts of the fetch constant a flat texture needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fetch {
    tiled: bool,
    /// Pixels from a row to the next.
    pitch: u32,
    /// `xenos::Endian`: 0 none, 1 swaps each 2 bytes, 2 each 4.
    endian: u32,
    /// `xenos::TextureFormat`.
    format: u32,
    width: u32,
    height: u32,
}

/// How a format stores its pixels.
#[derive(Clone, Copy)]
struct Layout {
    /// Pixels a side of a block.
    block: u32,
    /// Bytes of a block, a power of two.
    bytes: u32,
    /// The DDS format of the same blocks; none for four plain bytes, blue first.
    four_cc: Option<[u8; 4]>,
}

impl Fetch {
    fn of(file: &[u8]) -> Option<(Self, &[u8])> {
        let split = file.len().checked_sub(TRAILER)?;
        let (memory, trailer) = file.split_at(split);
        let dword = |n: usize| {
            u32_at(trailer, FETCH + n * 4, "texture fetch constant")
                .ok()
                .map(u32::swap_bytes)
        };
        let (d0, d1, d2) = (dword(0)?, dword(1)?, dword(2)?);
        Some((
            Self {
                tiled: d0 >> 31 != 0,
                pitch: (d0 >> 22 & 0x1FF) * 32,
                endian: d1 >> 6 & 3,
                format: d1 & 0x3F,
                width: (d2 & 0x1FFF) + 1,
                height: (d2 >> 13 & 0x1FFF) + 1,
            },
            memory,
        ))
    }

    const fn layout(self) -> Option<Layout> {
        Some(match self.format {
            6 => Layout {
                block: 1,
                bytes: 4,
                four_cc: None,
            },
            18 => Layout {
                block: 4,
                bytes: 8,
                four_cc: Some(*b"DXT1"),
            },
            19 => Layout {
                block: 4,
                bytes: 16,
                four_cc: Some(*b"DXT3"),
            },
            20 => Layout {
                block: 4,
                bytes: 16,
                four_cc: Some(*b"DXT5"),
            },
            _ => return None,
        })
    }
}

/// Where the block at `x`, `y` is in a tiled texture `pitch` blocks wide, in bytes (`XGAddress2DTiledOffset` of the
/// console's `XGraphics` library, as Xenia's `texture_util::GetTiledOffset2D` gives it).
const fn tiled_offset(x: u32, y: u32, pitch: u32, bytes_log2: u32) -> u32 {
    let macro_tile = ((x >> 5) + (y >> 5) * (pitch >> 5)) << (bytes_log2 + 7);
    let micro = ((x & 7) + ((y & 6) << 2)) << bytes_log2;
    let offset = macro_tile + ((micro & !0xF) << 1) + (micro & 0xF) + ((y & 8) << (3 + bytes_log2)) + ((y & 1) << 4);
    ((offset & !0x1FF) << 3)
        + ((offset & 0x1C0) << 2)
        + (offset & 0x3F)
        + ((y & 16) << 7)
        + (((((y & 8) >> 2) + (x >> 3)) & 3) << 6)
}

/// The picture of an `.xds` file: its largest level. None for bytes that are not one, or a format not read.
pub fn decode(file: &[u8]) -> Option<Image> {
    let (fetch, memory) = Fetch::of(file)?;
    let layout = fetch.layout()?;
    // A row the pitch cannot hold is no texture's: the trailer is not one.
    if fetch.pitch < fetch.width {
        return None;
    }
    let (columns, rows) = (fetch.width.div_ceil(layout.block), fetch.height.div_ceil(layout.block));
    let pitch = (fetch.pitch / layout.block).next_multiple_of(TILE);
    let swap = match fetch.endian {
        0 => 1,
        1 => 2,
        2 => 4,
        _ => return None,
    };
    let bytes = layout.bytes as usize;
    let mut linear = vec![0; columns as usize * rows as usize * bytes];
    for (i, block) in linear.chunks_exact_mut(bytes).enumerate() {
        let (x, y) = (i as u32 % columns, i as u32 / columns);
        let at = if fetch.tiled {
            tiled_offset(x, y, pitch, layout.bytes.ilog2())
        } else {
            (y * pitch + x) * layout.bytes
        } as usize;
        if let Some(stored) = memory.get(at..at + bytes) {
            block.copy_from_slice(stored);
            block.chunks_exact_mut(swap).for_each(<[u8]>::reverse);
        }
    }
    let Some(four_cc) = layout.four_cc else {
        // Blue first, as the DDS's `A8R8G8B8`.
        linear.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        return Some(Image {
            width: fetch.width,
            height: fetch.height,
            rgba: linear,
        });
    };
    dds::decode_packed(fetch.width, fetch.height, four_cc, &linear)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file: its memory, then a trailer with the fetch constant's three dwords.
    fn file(memory: &[u8], tiled: bool, pitch: u32, endian: u32, format: u32, width: u32, height: u32) -> Vec<u8> {
        let mut dwords = [0u32; 13];
        dwords[7] = u32::from(tiled) << 31 | (pitch / 32) << 22;
        dwords[8] = endian << 6 | format;
        dwords[9] = (height - 1) << 13 | (width - 1);
        let mut out = memory.to_vec();
        out.extend(dwords.iter().flat_map(|d| d.to_be_bytes()));
        out
    }

    #[test]
    fn every_block_of_a_tiled_texture_has_a_place_of_its_own() {
        for bytes_log2 in [2, 3, 4] {
            let (wide, high) = (96, 64);
            let mut seen = std::collections::BTreeSet::new();
            for y in 0..high {
                for x in 0..wide {
                    let at = tiled_offset(x, y, wide, bytes_log2);
                    assert_eq!(at % (1 << bytes_log2), 0, "{x},{y}");
                    assert!(at < (wide * high) << bytes_log2, "{x},{y}: {at}");
                    assert!(seen.insert(at), "{x},{y}: {at} taken");
                }
            }
        }
    }

    #[test]
    fn an_uncompressed_texture_is_read_from_its_tiles() {
        let (width, height) = (40, 33);
        let mut memory = vec![0; 64 * 64 * 4];
        for y in 0..height {
            for x in 0..width {
                let at = tiled_offset(x, y, 64, 2) as usize;
                // Alpha first in memory: each four bytes swapped.
                memory[at..at + 4].copy_from_slice(&[0xFF, x as u8, y as u8, 7]);
            }
        }
        let picture = decode(&file(&memory, true, 64, 2, 6, width, height)).expect("read");
        assert_eq!((picture.width, picture.height), (width, height));
        for y in 0..height {
            for x in 0..width {
                let at = ((y * width + x) * 4) as usize;
                assert_eq!(picture.rgba[at..at + 4], [x as u8, y as u8, 7, 0xFF], "{x},{y}");
            }
        }
    }

    #[test]
    fn a_packed_texture_keeps_its_size_and_blanks_what_the_file_lacks() {
        // One DXT1 block, white (0xFFFF, both ends), each two bytes swapped; the rows of blocks after it cut off.
        let white = [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0];
        let picture = decode(&file(&white, false, 32, 1, 18, 5, 6)).expect("read");
        assert_eq!((picture.width, picture.height, picture.rgba.len()), (5, 6, 5 * 6 * 4));
        assert_eq!(picture.rgba[..4], [0xFF; 4]);
        assert_eq!(
            picture.rgba[4 * 4..4 * 4 + 3],
            [0; 3],
            "the second block is not in the file"
        );
    }

    #[test]
    fn bytes_that_are_no_texture_are_refused() {
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(&[0; TRAILER]), None);
        assert_eq!(decode(&file(&[0; 64], true, 32, 2, 50, 4, 4)), None, "another format");
        assert_eq!(
            decode(&file(&[0; 64], true, 32, 2, 6, 64, 4)),
            None,
            "wider than its pitch"
        );
    }
}
