//! A picture of a DDS texture as plain RGBA8 bytes, over bytes: what reads a level's lightmaps, a material's textures,
//! a tint mask and a room's probe cube with no Direct3D.
//!
//! Sources: DAOLib's reading (`dao::core::dds`, `src/dao/core/Dds.h`, `Dds.cpp`, and `Normals` in `DdsWrite.cpp`).
//!
//! A DDS file is `"DDS "`, a 124-byte header (height at 12, width at 16, header picture count at 28, pixel format
//! FourCC at 84, bits per pixel at 88, channel masks at 92..108, and second capabilities at 112), and the pictures
//! starting at 128, largest first, each half the previous a side and never under 1 pixel. The picture count is walked
//! from the bytes rather than trusted from the header, which some of the game's own files get wrong (`beckmann.dds`
//! holds ten pictures and counts one).
//!
//! Formats decoded: `DXT1`, `DXT3`, `DXT5`, `ATI1` (BC4), `ATI2` (BC5), `A16B16G16R16F` (FourCC 113), uncompressed 8-bit
//! luminance (`L8`), uncompressed 16-bit `A4R4G4B4` (identified by red mask `0x0F00` and alpha mask `0xF000`, the
//! creatures' tint masks), uncompressed 24-bit (`B8G8R8`/`R8G8B8`), and uncompressed 32-bit
//! (`B8G8R8A8`/`B8G8R8X8`/`R8G8B8A8`/`R8G8B8X8`). Of the files with a Direct3D 10 header (FourCC `DX10`, 20 bytes more
//! before the pictures), which none of the game's are but a player's own may be: BC1, BC3 and BC4.

use crate::bytes;

const MAGIC: u32 = 0x2053_4444; // "DDS "
const PIXELS: usize = 128; // where the first picture starts
const DX10_PIXELS: usize = PIXELS + 20; // where it starts after a Direct3D 10 header
const DX10: u32 = 0x3031_5844; // "DX10"
const SIDE_MOST: u32 = 16384; // more is no texture's
const DXT1: u32 = 0x3154_5844; // "DXT1"
const DXT3: u32 = 0x3354_5844; // "DXT3"
const DXT5: u32 = 0x3554_5844; // "DXT5"
const ATI1: u32 = 0x3149_5441; // "ATI1" (BC4)
const BC4U: u32 = 0x5534_4342; // "BC4U", its other name
const ATI2: u32 = 0x3249_5441; // "ATI2" (BC5 / 3Dc)
const A16B16G16R16F: u32 = 113; // D3DFMT_A16B16G16R16F (0x71)
const CUBE_FLAG: u32 = 0x200;
const VOLUME_FLAG: u32 = 0x20_0000;
const NOT_FLAT: u32 = CUBE_FLAG | VOLUME_FLAG;
const HEADER_PITCH_FLAG: u32 = 0x8;
const PF_ALPHAPIXELS: u32 = 0x1;
const PF_FOURCC: u32 = 0x4;
const PF_RGB: u32 = 0x40;
/// The bytes of one `A16B16G16R16F` pixel: four half floats.
const F16_PIXEL_BYTES: usize = 8;

/// A picture as rows of pixels from its top, each red, green, blue, alpha.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// The picture scaled to `width` by `height` (bilinear).
    pub fn scaled(&self, width: u32, height: u32) -> Self {
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|px| px.checked_mul(4));
        if self.width == 0
            || self.height == 0
            || width == 0
            || height == 0
            || expected.is_none_or(|n| self.rgba.len() < n)
        {
            return Self {
                width,
                height,
                rgba: vec![0; (width as usize).saturating_mul(height as usize).saturating_mul(4)],
            };
        }
        let mut rgba = Vec::with_capacity((width as usize).saturating_mul(height as usize).saturating_mul(4));
        let (sw, sh) = (self.width as f32, self.height as f32);
        let at = |x: u32, y: u32, c: usize| {
            f32::from(self.rgba[((y.min(self.height - 1) * self.width + x.min(self.width - 1)) * 4) as usize + c])
        };
        for y in 0..height {
            let fy = ((y as f32 + 0.5) * sh / height as f32 - 0.5).max(0.0);
            let (y0, ty) = (fy as u32, fy.fract());
            for x in 0..width {
                let fx = ((x as f32 + 0.5) * sw / width as f32 - 0.5).max(0.0);
                let (x0, tx) = (fx as u32, fx.fract());
                for c in 0..4 {
                    let top = at(x0, y0, c) * (1.0 - tx) + at(x0 + 1, y0, c) * tx;
                    let bottom = at(x0, y0 + 1, c) * (1.0 - tx) + at(x0 + 1, y0 + 1, c) * tx;
                    rgba.push((top * (1.0 - ty) + bottom * ty).round() as u8);
                }
            }
        }
        Self { width, height, rgba }
    }
}

/// What a DDS file holds besides its pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Flat,
    /// A cube map: six faces.
    Cube,
    /// Slices of a three-dimensional texture.
    Volume,
}

/// Metadata of a DDS file read without decoding its pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Description {
    /// `"DXT1"`, `"DXT3"`, `"DXT5"`, `"ATI2"`, or `"A16B16G16R16F"`; `"L8"`, `"A4R4G4B4"`, `"B8G8R8"`, `"B8G8R8A8"`,
    /// etc. for 8, 16, 24 or 32 bits a pixel not packed; another four-letter code as the file has it; or `"<n> bits"`
    /// for another plain format.
    pub format: String,
    /// Width of the largest picture.
    pub width: u32,
    /// Height of the largest picture.
    pub height: u32,
    /// The pictures the bytes hold, the largest first, counted as [`decode`] walks them; 1 for a cube or a volume,
    /// whose bytes after the first picture are not walked.
    pub pictures: u32,
    /// The header's own count, which some of the game's files get wrong.
    pub header_pictures: u32,
    pub shape: Shape,
    /// Whether [`decode`] reads the file.
    pub decodes: bool,
}

/// A cube map's faces, in the file's and Direct3D's order: `+X`, `-X`, `+Y`, `-Y`, `+Z`, `-Z`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cube {
    /// Each face's pictures, the largest first, each half the one before a side, down to a pixel or as far as the file
    /// holds them.
    pub faces: [Vec<Image>; 6],
}

/// One mip level of a volume texture: `depth` slices, each `width * height` RGBA8 pixels, laid out slice by slice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeMip {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub rgba: Vec<u8>,
}

/// A three-dimensional (volume) DDS texture's mip chain, largest mip first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    pub mips: Vec<VolumeMip>,
}

fn colour_565(packed: u16) -> [u8; 3] {
    let red = ((packed >> 11) & 31) as u8;
    let green = ((packed >> 5) & 63) as u8;
    let blue = (packed & 31) as u8;
    [
        (red << 3) | (red >> 2),
        (green << 2) | (green >> 4),
        (blue << 3) | (blue >> 2),
    ]
}

/// The sixteen colours of a block's 8 colour bytes. With `punch`, DXT1's way: the first colour not above the second
/// means three colours and one that is transparent black.
fn colour_block(block: &[u8], punch: bool) -> [[u8; 4]; 16] {
    let first = bytes::u16_at(block, 0, "DXT colour 0").unwrap_or(0);
    let second = bytes::u16_at(block, 2, "DXT colour 1").unwrap_or(0);
    let choices = bytes::u32_at(block, 4, "DXT colour choices").unwrap_or(0);
    let a = colour_565(first);
    let b = colour_565(second);
    let mut palette = [[0u8; 4]; 4];
    let three = punch && first <= second;
    for channel in 0..3 {
        let ca = u16::from(a[channel]);
        let cb = u16::from(b[channel]);
        palette[0][channel] = a[channel];
        palette[1][channel] = b[channel];
        palette[2][channel] = if three {
            ((ca + cb) / 2) as u8
        } else {
            ((2 * ca + cb) / 3) as u8
        };
        palette[3][channel] = if three { 0 } else { ((ca + 2 * cb) / 3) as u8 };
    }
    palette[0][3] = 255;
    palette[1][3] = 255;
    palette[2][3] = 255;
    palette[3][3] = if three { 0 } else { 255 };
    let mut pixels = [[0u8; 4]; 16];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        *pixel = palette[((choices >> (2 * i)) & 3) as usize];
    }
    pixels
}

/// The sixteen alphas of a DXT5 block's 8 alpha bytes.
fn alpha_block(block: &[u8]) -> [u8; 16] {
    let packed = bytes::u64_at(block, 0, "DXT5 alpha").unwrap_or(0);
    let first = (packed & 0xFF) as u8;
    let second = ((packed >> 8) & 0xFF) as u8;
    let mut palette = [0u8; 8];
    palette[0] = first;
    palette[1] = second;
    let steps: u32 = if first > second { 7 } else { 5 };
    for i in 1..steps {
        palette[(i + 1) as usize] = (((steps - i) * u32::from(first) + i * u32::from(second)) / steps) as u8;
    }
    if steps == 5 {
        palette[6] = 0;
        palette[7] = 255;
    }
    let mut alphas = [0u8; 16];
    for (i, alpha) in alphas.iter_mut().enumerate() {
        *alpha = palette[((packed >> (16 + 3 * i)) & 7) as usize];
    }
    alphas
}

/// The bytes of a block of 4x4 pixels.
fn block_bytes(format: u32) -> usize {
    if matches!(format, DXT1 | ATI1) { 8 } else { 16 }
}

fn decode_blocks(data: &[u8], format: u32, image: &mut Image) -> bool {
    let block_size = block_bytes(format);
    let across = (image.width as usize).div_ceil(4);
    let down = (image.height as usize).div_ceil(4);
    if data.len() / block_size < across * down {
        return false;
    }
    let width = image.width as usize;
    let height = image.height as usize;
    for by in 0..down {
        for bx in 0..across {
            let block_at = (by * across + bx) * block_size;
            let block = &data[block_at..block_at + block_size];
            if format == ATI2 {
                // Direct3D 9's `ATI2` (ATI2N, 3Dc) keeps its two blocks Y then X: the first is the green channel and
                // the second the red, and a sample's blue and alpha are 1. Direct3D 10's BC5 has the same two blocks
                // the other way round. No texture in the game's own archives is of this format: the exe's loader only
                // lists it among the block formats (`IsCompressedFormatId` 0x0084AEF0) and hands the bytes to the
                // device.
                let green = alpha_block(&block[..8]);
                let red = alpha_block(&block[8..16]);
                for i in 0..16 {
                    let x = bx * 4 + (i % 4);
                    let y = by * 4 + (i / 4);
                    if x >= width || y >= height {
                        continue;
                    }
                    let to = (y * width + x) * 4;
                    image.rgba[to..to + 4].copy_from_slice(&[red[i], green[i], 255, 255]);
                }
                continue;
            }
            if format == ATI1 {
                // One channel, red. A sample's green and blue are 0 and its alpha 1.
                for (i, red) in alpha_block(block).into_iter().enumerate() {
                    let x = bx * 4 + (i % 4);
                    let y = by * 4 + (i / 4);
                    if x < width && y < height {
                        let to = (y * width + x) * 4;
                        image.rgba[to..to + 4].copy_from_slice(&[red, 0, 0, 255]);
                    }
                }
                continue;
            }
            let colours = colour_block(&block[block_size - 8..], format == DXT1);
            let alphas = if format == DXT5 { alpha_block(block) } else { [0; 16] };
            for i in 0..16 {
                let x = bx * 4 + (i % 4);
                let y = by * 4 + (i / 4);
                if x >= width || y >= height {
                    continue;
                }
                let mut pixel = colours[i];
                if format == DXT5 {
                    pixel[3] = alphas[i];
                } else if format == DXT3 {
                    let nibble = (block[i / 2] >> (4 * (i % 2))) & 15;
                    pixel[3] = nibble * 17;
                }
                let to = (y * width + x) * 4;
                image.rgba[to..to + 4].copy_from_slice(&pixel);
            }
        }
    }
    true
}

/// Converts an IEEE-754 binary16 half-float to `f32`.
fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1F);
    let frac = u32::from(bits & 0x03FF);
    let f32_bits = match exp {
        0 => {
            if frac == 0 {
                sign
            } else {
                let shift = frac.leading_zeros() - 21;
                let mant = (frac << shift) & 0x03FF;
                let exp32 = 127 - 14 - shift;
                sign | (exp32 << 23) | (mant << 13)
            }
        }
        31 => sign | 0x7F80_0000 | (frac << 13),
        _ => sign | ((exp + (127 - 15)) << 23) | (frac << 13),
    };
    f32::from_bits(f32_bits)
}

fn f16_channel(bits: u16) -> u8 {
    let value = f16_to_f32(bits);
    if value.is_nan() {
        0
    } else {
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    }
}

/// Decodes an uncompressed `A16B16G16R16F` (FourCC 113) picture into RGBA8 bytes, clamping `[0.0, 1.0]`.
fn decode_f16(data: &[u8], row_pitch: usize, image: &mut Image) -> bool {
    let width = image.width as usize;
    let height = image.height as usize;
    let Some(min_row) = width.checked_mul(8) else {
        return false;
    };
    if row_pitch < min_row {
        return false;
    }
    let Some(total_bytes) = row_pitch.checked_mul(height) else {
        return false;
    };
    if data.len() < total_bytes {
        return false;
    }
    for y in 0..height {
        let row = &data[y * row_pitch..y * row_pitch + min_row];
        for x in 0..width {
            let from = &row[x * 8..][..8];
            let to = (y * width + x) * 4;
            image.rgba[to] = f16_channel(u16::from_le_bytes([from[0], from[1]]));
            image.rgba[to + 1] = f16_channel(u16::from_le_bytes([from[2], from[3]]));
            image.rgba[to + 2] = f16_channel(u16::from_le_bytes([from[4], from[5]]));
            image.rgba[to + 3] = f16_channel(u16::from_le_bytes([from[6], from[7]]));
        }
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChannelMask {
    mask: u32,
    shift: u32,
    max: u32,
}

impl ChannelMask {
    fn from_mask(mask: u32, pixel_mask: u32) -> Option<Self> {
        if mask == 0 || (mask & !pixel_mask) != 0 {
            return None;
        }
        let shift = mask.trailing_zeros();
        let shifted = mask >> shift;
        if shifted != u32::MAX && (shifted & (shifted + 1)) != 0 {
            return None;
        }
        Some(Self {
            mask,
            shift,
            max: shifted,
        })
    }

    #[inline]
    fn extract(self, word: u32) -> u8 {
        let value = (word & self.mask) >> self.shift;
        if self.max == 255 {
            value as u8
        } else {
            ((u64::from(value) * 255 + u64::from(self.max) / 2) / u64::from(self.max)) as u8
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PlainLayout {
    bpp: usize,
    r: ChannelMask,
    g: ChannelMask,
    b: ChannelMask,
    a: Option<ChannelMask>,
}

impl PlainLayout {
    fn from_header(bits: u32, pf_flags: u32, rmask: u32, gmask: u32, bmask: u32, amask: u32) -> Option<Self> {
        if (pf_flags & PF_FOURCC) != 0 {
            return None;
        }
        // `TexManager::DDS::IsL8` (0x0084B040) tests these four fields and nothing else: 8 bits a pixel, a red mask of
        // 0xFF, no green and no blue mask. The pixel format's flags and its alpha mask are not asked.
        if bits == 8 && rmask == 0xFF && gmask == 0 && bmask == 0 {
            let l = ChannelMask::from_mask(0xFF, 0xFF)?;
            return Some(Self {
                bpp: 1,
                r: l,
                g: l,
                b: l,
                a: None,
            });
        }
        if pf_flags != 0 && (pf_flags & PF_RGB) == 0 {
            return None;
        }
        if bits == 16 {
            // A4R4G4B4, the tint masks', by its masks: red 0x0F00, alpha 0xF000.
            if rmask == 0x0F00 && amask == 0xF000 && (gmask == 0 || gmask == 0x00F0) && (bmask == 0 || bmask == 0x000F)
            {
                return Some(Self {
                    bpp: 2,
                    r: ChannelMask::from_mask(0x0F00, 0xFFFF)?,
                    g: ChannelMask::from_mask(0x00F0, 0xFFFF)?,
                    b: ChannelMask::from_mask(0x000F, 0xFFFF)?,
                    a: Some(ChannelMask::from_mask(0xF000, 0xFFFF)?),
                });
            }
            return None;
        }
        if bits != 24 && bits != 32 {
            return None;
        }
        let bpp = (bits / 8) as usize;
        let pixel_mask = if bits == 24 { 0x00FF_FFFF } else { u32::MAX };
        if rmask == 0 && gmask == 0 && bmask == 0 && amask == 0 {
            let a = if bits == 32 && (pf_flags == 0 || (pf_flags & PF_ALPHAPIXELS) != 0) {
                Some(ChannelMask::from_mask(0xFF00_0000, pixel_mask)?)
            } else {
                None
            };
            return Some(Self {
                bpp,
                r: ChannelMask::from_mask(0x00FF_0000, pixel_mask)?,
                g: ChannelMask::from_mask(0x0000_FF00, pixel_mask)?,
                b: ChannelMask::from_mask(0x0000_00FF, pixel_mask)?,
                a,
            });
        }
        let r = ChannelMask::from_mask(rmask, pixel_mask)?;
        let g = ChannelMask::from_mask(gmask, pixel_mask)?;
        let b = ChannelMask::from_mask(bmask, pixel_mask)?;
        let a = if (pf_flags & PF_ALPHAPIXELS) != 0 || (pf_flags == 0 && amask != 0) {
            Some(ChannelMask::from_mask(amask, pixel_mask)?)
        } else {
            None
        };
        let a_bits = a.map_or(0, |m| m.mask);
        if (r.mask & g.mask) != 0
            || (r.mask & b.mask) != 0
            || (g.mask & b.mask) != 0
            || ((r.mask | g.mask | b.mask) & a_bits) != 0
        {
            return None;
        }
        Some(Self { bpp, r, g, b, a })
    }

    fn format_name(self) -> String {
        if self.bpp == 1 {
            return "L8".to_owned();
        }
        if self.bpp == 2 {
            return "A4R4G4B4".to_owned();
        }
        let bgr = (self.r.mask, self.g.mask, self.b.mask) == (0x00FF_0000, 0x0000_FF00, 0x0000_00FF);
        let rgb = (self.r.mask, self.g.mask, self.b.mask) == (0x0000_00FF, 0x0000_FF00, 0x00FF_0000);
        let a_hi = self.a.map(|m| m.mask) == Some(0xFF00_0000);
        let no_a = self.a.is_none();
        match (self.bpp, bgr, rgb, a_hi, no_a) {
            (3, true, _, _, true) => "B8G8R8".to_owned(),
            (3, _, true, _, true) => "R8G8B8".to_owned(),
            (4, true, _, true, _) => "B8G8R8A8".to_owned(),
            (4, true, _, _, true) => "B8G8R8X8".to_owned(),
            (4, _, true, true, _) => "R8G8B8A8".to_owned(),
            (4, _, true, _, true) => "R8G8B8X8".to_owned(),
            _ => format!("{} bits", self.bpp * 8),
        }
    }
}

/// Decodes an uncompressed picture using its declared channel bitmasks and row pitch.
fn decode_plain(data: &[u8], layout: PlainLayout, row_pitch: usize, image: &mut Image) -> bool {
    let width = image.width as usize;
    let height = image.height as usize;
    let Some(min_row) = width.checked_mul(layout.bpp) else {
        return false;
    };
    if row_pitch < min_row {
        return false;
    }
    let Some(total_bytes) = row_pitch.checked_mul(height) else {
        return false;
    };
    if data.len() < total_bytes {
        return false;
    }
    for y in 0..height {
        let row = &data[y * row_pitch..y * row_pitch + min_row];
        for x in 0..width {
            let from = &row[x * layout.bpp..][..layout.bpp];
            let word = match layout.bpp {
                1 => u32::from(from[0]),
                2 => u32::from(u16::from_le_bytes([from[0], from[1]])),
                3 => u32::from(from[0]) | (u32::from(from[1]) << 8) | (u32::from(from[2]) << 16),
                4 => u32::from_le_bytes([from[0], from[1], from[2], from[3]]),
                _ => return false,
            };
            let to = (y * width + x) * 4;
            image.rgba[to] = layout.r.extract(word);
            image.rgba[to + 1] = layout.g.extract(word);
            image.rgba[to + 2] = layout.b.extract(word);
            image.rgba[to + 3] = layout.a.map_or(255, |mask| mask.extract(word));
        }
    }
    true
}

/// Row stride in bytes for an uncompressed mip level (`top_level` honors `DDSD_PITCH`).
fn uncompressed_row_pitch(header: &Header, bpp: usize, top_level: bool, width: u32) -> Option<usize> {
    let min_row = (width as usize).checked_mul(bpp)?;
    if top_level && let Some(pitch) = header.pitch {
        return (pitch >= min_row).then_some(pitch);
    }
    Some(min_row)
}

/// How many bytes of the file a picture of this size occupies.
fn level_bytes(header: &Header, top_level: bool, width: u32, height: u32) -> Option<usize> {
    if let Some(bpp) = header.uncompressed_bpp {
        return uncompressed_row_pitch(header, bpp, top_level, width)?.checked_mul(height as usize);
    }
    let blocks = (width as usize)
        .div_ceil(4)
        .checked_mul((height as usize).div_ceil(4))?;
    blocks.checked_mul(block_bytes(header.blocks))
}

/// A DDS file's header, as far as it is read here.
struct Header {
    width: u32,
    height: u32,
    depth: u32,
    count: u32,
    more: u32,
    format: u32,
    /// The FourCC of the blocks the pictures are packed in: [`Self::format`], or what a Direct3D 10 header names.
    blocks: u32,
    /// Where the first picture starts.
    pixels: usize,
    bits: u32,
    packed: bool,
    float16: bool,
    plain: Option<PlainLayout>,
    /// The bytes of a pixel of a format that is not packed in blocks: a plain layout's, or a half-float pixel's.
    uncompressed_bpp: Option<usize>,
    pitch: Option<usize>,
    pitch_invalid: bool,
}

impl Header {
    fn of(file: &[u8]) -> Option<Self> {
        if file.len() < PIXELS || bytes::u32_at(file, 0, "DDS magic").ok()? != MAGIC {
            return None;
        }
        let header_flags = bytes::u32_at(file, 8, "DDS flags").unwrap_or(0);
        let height = bytes::u32_at(file, 12, "DDS height").unwrap_or(0);
        let width = bytes::u32_at(file, 16, "DDS width").unwrap_or(0);
        let pitch_or_linear = bytes::u32_at(file, 20, "DDS pitch").unwrap_or(0);
        let depth = bytes::u32_at(file, 24, "DDS depth").unwrap_or(0);
        let count = bytes::u32_at(file, 28, "DDS mip count").unwrap_or(0);
        let pf_flags = bytes::u32_at(file, 80, "DDS pf flags").unwrap_or(0);
        let format = bytes::u32_at(file, 84, "DDS fourcc").unwrap_or(0);
        let bits = bytes::u32_at(file, 88, "DDS bpp").unwrap_or(0);
        let rmask = bytes::u32_at(file, 92, "DDS rmask").unwrap_or(0);
        let gmask = bytes::u32_at(file, 96, "DDS gmask").unwrap_or(0);
        let bmask = bytes::u32_at(file, 100, "DDS bmask").unwrap_or(0);
        let amask = bytes::u32_at(file, 104, "DDS amask").unwrap_or(0);
        let more = bytes::u32_at(file, 112, "DDS caps2").unwrap_or(0);
        let (blocks, pixels) = match format {
            // DXGI_FORMAT's _TYPELESS, _UNORM and _UNORM_SRGB, in this order.
            DX10 => {
                let blocks = match bytes::u32_at(file, PIXELS, "DDS DXGI format").unwrap_or(0) {
                    70..=72 => DXT1,
                    76..=78 => DXT5,
                    79..=80 => ATI1,
                    _ => 0,
                };
                (blocks, DX10_PIXELS)
            }
            BC4U => (ATI1, PIXELS),
            _ => (format, PIXELS),
        };
        if file.len() < pixels {
            return None;
        }
        let packed = matches!(blocks, DXT1 | DXT3 | DXT5 | ATI1 | ATI2);
        let float16 = format == A16B16G16R16F;
        let plain = if !packed && !float16 && format == 0 {
            PlainLayout::from_header(bits, pf_flags, rmask, gmask, bmask, amask)
        } else {
            None
        };
        let uncompressed_bpp = plain.map(|l| l.bpp).or_else(|| float16.then_some(F16_PIXEL_BYTES));
        let (pitch, pitch_invalid) = if let Some(bpp) = uncompressed_bpp
            && (header_flags & HEADER_PITCH_FLAG) != 0
            && pitch_or_linear != 0
        {
            let min_row = (width as usize).checked_mul(bpp);
            let pitch = pitch_or_linear as usize;
            if min_row.is_some_and(|min| pitch >= min) {
                (Some(pitch), false)
            } else {
                (None, true)
            }
        } else {
            (None, false)
        };
        Some(Self {
            width,
            height,
            depth,
            count,
            more,
            format,
            blocks,
            pixels,
            bits,
            packed,
            float16,
            plain,
            uncompressed_bpp,
            pitch,
            pitch_invalid,
        })
    }

    fn decodes(&self) -> bool {
        self.width != 0
            && self.height != 0
            && self.width <= SIDE_MOST
            && self.height <= SIDE_MOST
            && !self.pitch_invalid
            && (self.packed || self.plain.is_some() || self.float16)
    }

    fn format_name(&self) -> String {
        if self.float16 {
            return "A16B16G16R16F".to_owned();
        }
        if self.format == 0 {
            if let Some(layout) = self.plain {
                return layout.format_name();
            }
            return format!("{} bits", self.bits);
        }
        self.format
            .to_le_bytes()
            .into_iter()
            .map(|b| if (b' '..=b'~').contains(&b) { b as char } else { '?' })
            .collect()
    }
}

/// Walks the pictures a flat file's bytes hold, from the largest down, as many as there are whole.
/// A cube's or a volume's bytes after its first picture are its other faces or slices, and are not walked.
fn walk_pictures(file: &[u8], header: &Header, mut each: impl FnMut(usize, u32, u32) -> bool) {
    let mut at = header.pixels;
    let mut width = header.width;
    let mut height = header.height;
    let mut top_level = true;
    while each(at, width, height) && (header.more & NOT_FLAT) == 0 && width.max(height) > 1 {
        let Some(current_bytes) = level_bytes(header, top_level, width, height) else {
            return;
        };
        let Some(next) = at.checked_add(current_bytes) else {
            return;
        };
        let smaller_width = (width / 2).max(1);
        let smaller_height = (height / 2).max(1);
        let Some(smaller_bytes) = level_bytes(header, false, smaller_width, smaller_height) else {
            return;
        };
        if next > file.len() || file.len() - next < smaller_bytes {
            return;
        }
        at = next;
        width = smaller_width;
        height = smaller_height;
        top_level = false;
    }
}

fn decode_slice(data: &[u8], header: &Header, top_level: bool, image: &mut Image) -> bool {
    if header.packed {
        decode_blocks(data, header.blocks, image)
    } else if let Some(layout) = header.plain {
        let Some(row_pitch) = uncompressed_row_pitch(header, layout.bpp, top_level, image.width) else {
            return false;
        };
        decode_plain(data, layout, row_pitch, image)
    } else if header.float16 {
        let Some(row_pitch) = uncompressed_row_pitch(header, 8, top_level, image.width) else {
            return false;
        };
        decode_f16(data, row_pitch, image)
    } else {
        false
    }
}

/// Returns a picture of a DDS file: its largest, or with `side_most` the largest that is no more than that many pixels
/// a side.
///
/// `side_most == 0` returns the file's largest picture. Where every picture the file holds is larger, the smallest it
/// holds whole is returned (which for a cube map or a volume is its largest). Returns `None` for bytes that are not a
/// DDS file this reader supports, or that stop short of the picture.
pub fn decode(file: &[u8], side_most: u32) -> Option<Image> {
    let header = Header::of(file)?;
    if !header.decodes() {
        return None;
    }
    let mut image = Image::default();
    let mut at = header.pixels;
    walk_pictures(file, &header, |offset, width, height| {
        at = offset;
        image.width = width;
        image.height = height;
        side_most != 0 && width.max(height) > side_most
    });
    let top_level = at == header.pixels;
    let needed = level_bytes(&header, top_level, image.width, image.height)?;
    if file.len().saturating_sub(at) < needed {
        return None;
    }
    image
        .rgba
        .resize((image.width as usize) * (image.height as usize) * 4, 0);
    decode_slice(&file[at..], &header, top_level, &mut image).then_some(image)
}

/// The picture of a level's packed blocks with no header before them (an Xbox 360 texture's, [`crate::xds`]): `four_cc`
/// as a DDS names the format. None for a format not packed in blocks, or fewer blocks than the size needs.
pub(crate) fn decode_packed(width: u32, height: u32, four_cc: [u8; 4], blocks: &[u8]) -> Option<Image> {
    let format = u32::from_le_bytes(four_cc);
    if !matches!(format, DXT1 | DXT3 | DXT5) || width.max(height) > SIDE_MOST {
        return None;
    }
    let mut image = Image {
        width,
        height,
        rgba: vec![0; width as usize * height as usize * 4],
    };
    decode_blocks(blocks, format, &mut image).then_some(image)
}

/// The lowest and the highest red, from 0 to 255, in each of the `columns` by `rows` cells a picture is divided into,
/// row by row.
///
/// It reads the largest picture of no more than `side_most` pixels a side ([`decode`]), whose extremes are a little
/// inside the full picture's. Returns `None` where that one is not read, or has fewer pixels than cells.
pub fn red_ranges(file: &[u8], side_most: u32, columns: u32, rows: u32) -> Option<Vec<[u8; 2]>> {
    let image = decode(file, side_most)?;
    if columns == 0 || rows == 0 || image.width < columns || image.height < rows {
        return None;
    }
    let mut ranges = vec![[u8::MAX, 0]; (columns * rows) as usize];
    for (y, line) in (0..image.height).zip(image.rgba.chunks_exact(image.width as usize * 4)) {
        let row = y * rows / image.height;
        for (x, pixel) in (0..image.width).zip(line.as_chunks::<4>().0) {
            let [low, high] = &mut ranges[(row * columns + x * columns / image.width) as usize];
            *low = pixel[0].min(*low);
            *high = pixel[0].max(*high);
        }
    }
    Some(ranges)
}

/// Returns every face of a cube map with each face's pictures.
///
/// Returns `None` for bytes that are not a cube map [`decode`]'s formats read, or too short for six faces of its
/// largest picture.
pub fn decode_cube(file: &[u8]) -> Option<Cube> {
    const FACES: usize = 6;
    let header = Header::of(file)?;
    if !header.decodes() || (header.more & CUBE_FLAG) == 0 {
        return None;
    }
    let room = file.len() - header.pixels;
    let mut sizes = Vec::new();
    let mut chain: usize = 0;
    let mut width = header.width;
    let mut height = header.height;
    let mut top_level = true;
    while let Some(bytes) = level_bytes(&header, top_level, width, height) {
        let Some(next_chain) = chain.checked_add(bytes) else {
            break;
        };
        if next_chain.checked_mul(FACES).is_none_or(|total| total > room) {
            break;
        }
        chain = next_chain;
        sizes.push((width, height, top_level, bytes));
        if width.max(height) == 1 {
            break;
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        top_level = false;
    }
    if sizes.is_empty() {
        return None;
    }
    let mut cube = Cube::default();
    let mut at = PIXELS;
    for face in &mut cube.faces {
        for &(w, h, is_top, bytes) in &sizes {
            let mut image = Image {
                width: w,
                height: h,
                rgba: vec![0; (w as usize) * (h as usize) * 4],
            };
            if !decode_slice(&file[at..], &header, is_top, &mut image) {
                return None;
            }
            at += bytes;
            face.push(image);
        }
    }
    Some(cube)
}

/// Returns every mip level and depth slice of a volume texture, largest mip first.
///
/// Returns `None` for bytes that are not a volume DDS [`decode`]'s formats read, have zero depth, or stop short of
/// the largest mip.
pub fn decode_volume(file: &[u8]) -> Option<Volume> {
    let header = Header::of(file)?;
    if !header.decodes() || (header.more & VOLUME_FLAG) == 0 || header.depth == 0 || header.depth > SIDE_MOST {
        return None;
    }
    let mut mips = Vec::new();
    let mut at = PIXELS;
    let mut width = header.width;
    let mut height = header.height;
    let mut depth = header.depth;
    let mut top_level = true;
    while let Some(slice_bytes) = level_bytes(&header, top_level, width, height) {
        let Some(mip_bytes) = slice_bytes.checked_mul(depth as usize) else {
            break;
        };
        if file.len() - at < mip_bytes {
            break;
        }
        let slice_rgba = (width as usize) * (height as usize) * 4;
        let mut rgba = Vec::with_capacity(slice_rgba * (depth as usize));
        let mut slice = Image {
            width,
            height,
            rgba: vec![0; slice_rgba],
        };
        for _ in 0..depth {
            if !decode_slice(&file[at..], &header, top_level, &mut slice) {
                return None;
            }
            rgba.extend_from_slice(&slice.rgba);
            at += slice_bytes;
        }
        mips.push(VolumeMip {
            width,
            height,
            depth,
            rgba,
        });
        if width.max(height).max(depth) == 1 {
            break;
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        depth = (depth / 2).max(1);
        top_level = false;
    }
    (!mips.is_empty()).then_some(Volume { mips })
}

/// Returns what a DDS file holds, without decoding its pixels.
///
/// Returns `None` for bytes that are not a DDS file, or whose header gives no size.
pub fn describe(file: &[u8]) -> Option<Description> {
    let header = Header::of(file)?;
    if header.width == 0 || header.height == 0 {
        return None;
    }
    let shape = if (header.more & CUBE_FLAG) != 0 {
        Shape::Cube
    } else if (header.more & VOLUME_FLAG) != 0 {
        Shape::Volume
    } else {
        Shape::Flat
    };
    let decodes = header.decodes();
    let mut pictures = 0;
    if decodes
        && let Some(first) = level_bytes(&header, true, header.width, header.height)
        && file.len() - header.pixels >= first
    {
        walk_pictures(file, &header, |_, _, _| {
            pictures += 1;
            true
        });
    }
    Some(Description {
        format: header.format_name(),
        width: header.width,
        height: header.height,
        pictures,
        header_pictures: header.count,
        shape,
        decodes,
    })
}

/// Returns a normal map as decoded from the game's layout (x in alpha, y in green) with x, y, z in red, green and
/// blue, z reconstructed from x and y, alpha 255.
pub fn normals(decoded: &Image) -> Image {
    let mut out = decoded.clone();
    for pixel in out.rgba.as_chunks_mut::<4>().0 {
        let x = (f32::from(pixel[3]) / 127.5) - 1.0;
        let y = (f32::from(pixel[1]) / 127.5) - 1.0;
        let z = (1.0 - (x * x) - (y * y)).max(0.0).sqrt();
        pixel[0] = pixel[3];
        // pixel[1] stays as y (green)
        pixel[2] = ((z + 1.0) * 127.5).round() as u8;
        pixel[3] = 255;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u32(buf: &mut [u8], at: usize, v: u32) {
        buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn header(width: u32, height: u32, fourcc: u32, bits: u32, more: u32) -> Vec<u8> {
        let mut out = vec![0u8; PIXELS];
        put_u32(&mut out, 0, MAGIC);
        put_u32(&mut out, 4, 124);
        put_u32(&mut out, 12, height);
        put_u32(&mut out, 16, width);
        put_u32(&mut out, 28, 1);
        put_u32(&mut out, 84, fourcc);
        put_u32(&mut out, 88, bits);
        put_u32(&mut out, 112, more);
        out
    }

    #[test]
    fn dxt1_opaque_and_punchthrough_blocks_decode() {
        // Opaque block (c0 > c1): c0 = pure red (0xF800), c1 = pure blue (0x001F), choices = [0, 1, 2, 3, ...]
        let mut file = header(4, 1, DXT1, 0, 0);
        file.extend_from_slice(&0xF800u16.to_le_bytes());
        file.extend_from_slice(&0x001Fu16.to_le_bytes());
        // pixel 0 -> 0, pixel 1 -> 1, pixel 2 -> 2, pixel 3 -> 3
        let choices: u32 = (1 << 2) | (2 << 4) | (3 << 6);
        file.extend_from_slice(&choices.to_le_bytes());

        let img = decode(&file, 0).expect("DXT1 opaque");
        assert_eq!(img.width, 4);
        assert_eq!(img.height, 1);
        assert_eq!(&img.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&img.rgba[4..8], &[0, 0, 255, 255]);
        assert_eq!(&img.rgba[8..12], &[170, 0, 85, 255]);
        assert_eq!(&img.rgba[12..16], &[85, 0, 170, 255]);

        // Punchthrough block (c0 <= c1): c0 = 0x001F (blue), c1 = 0xF800 (red)
        let mut punch = header(4, 1, DXT1, 0, 0);
        punch.extend_from_slice(&0x001Fu16.to_le_bytes());
        punch.extend_from_slice(&0xF800u16.to_le_bytes());
        punch.extend_from_slice(&choices.to_le_bytes());
        let img = decode(&punch, 0).expect("DXT1 punchthrough");
        assert_eq!(&img.rgba[8..12], &[127, 0, 127, 255]);
        assert_eq!(&img.rgba[12..16], &[0, 0, 0, 0]);
    }

    #[test]
    fn dxt3_and_dxt5_alphas_decode() {
        // DXT3: 8 bytes of 4-bit alphas + 8 bytes colour
        let mut dxt3 = header(2, 1, DXT3, 0, 0);
        let mut alpha_bytes = [0u8; 8];
        alpha_bytes[0] = 0xF5; // pixel 0 -> nibble 5 (85), pixel 1 -> nibble 15 (255)
        dxt3.extend_from_slice(&alpha_bytes);
        dxt3.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00, 0, 0, 0, 0]); // white
        let img = decode(&dxt3, 0).expect("DXT3");
        assert_eq!(&img.rgba[0..4], &[255, 255, 255, 85]);
        assert_eq!(&img.rgba[4..8], &[255, 255, 255, 255]);

        // DXT5: a0 <= a1 -> 5-step mode with palette[6]=0, palette[7]=255
        let mut dxt5 = header(2, 1, DXT5, 0, 0);
        let packed: u64 = 100 | (200 << 8) | (6 << 16) | (7 << 19);
        dxt5.extend_from_slice(&packed.to_le_bytes());
        dxt5.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00, 0, 0, 0, 0]);
        let img = decode(&dxt5, 0).expect("DXT5");
        assert_eq!(img.rgba[3], 0);
        assert_eq!(img.rgba[7], 255);
    }

    #[test]
    fn plain_24_32_and_a4r4g4b4_decode_and_mips_walk() {
        // 2x2 BGR8 + 1x1 mip
        let mut file = header(2, 2, 0, 24, 0);
        file.extend_from_slice(&[10, 20, 30, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        file.extend_from_slice(&[40, 50, 60]);
        let desc = describe(&file).expect("describe");
        assert_eq!(desc.format, "B8G8R8");
        assert_eq!(desc.pictures, 2);
        assert!(desc.decodes);

        let full = decode(&file, 0).expect("full");
        assert_eq!(full.width, 2);
        assert_eq!(&full.rgba[0..4], &[30, 20, 10, 255]);
        let small = decode(&file, 1).expect("mip");
        assert_eq!(small.width, 1);
        assert_eq!(&small.rgba[0..4], &[60, 50, 40, 255]);

        // A4R4G4B4
        let mut tint = header(1, 1, 0, 16, 0);
        put_u32(&mut tint, 92, 0x0F00);
        put_u32(&mut tint, 104, 0xF000);
        // A=15 (255), R=10 (170), G=5 (85), B=1 (17)
        tint.extend_from_slice(&0xFA51u16.to_le_bytes());
        assert_eq!(describe(&tint).unwrap().format, "A4R4G4B4");
        let img = decode(&tint, 0).expect("A4R4G4B4");
        assert_eq!(img.rgba, vec![170, 85, 17, 255]);
    }

    #[test]
    fn cube_map_decodes_six_faces_with_mips() {
        // 2x2 BGRA8 + 1x1 mip per face = 20 bytes/face * 6 = 120 bytes
        let mut file = header(2, 2, 0, 32, CUBE_FLAG);
        for face in 0..6u8 {
            for _ in 0..4 {
                file.extend_from_slice(&[0, 0, face, 255]);
            }
            file.extend_from_slice(&[0, 0, face + 10, 255]);
        }
        let desc = describe(&file).expect("cube desc");
        assert_eq!(desc.shape, Shape::Cube);
        assert_eq!(desc.pictures, 1);

        let cube = decode_cube(&file).expect("cube");
        for (i, face) in cube.faces.iter().enumerate() {
            assert_eq!(face.len(), 2);
            assert_eq!(face[0].width, 2);
            assert_eq!(face[0].rgba[0], i as u8);
            assert_eq!(face[1].width, 1);
            assert_eq!(face[1].rgba[0], i as u8 + 10);
        }
    }

    #[test]
    fn normals_reconstructs_z_from_alpha_and_green() {
        // Flat normal: x=0 (128 -> ~0.0039), y=0 (128 -> ~0.0039) -> z ~= 1.0 -> 255
        let src = Image {
            width: 1,
            height: 1,
            rgba: vec![0, 128, 0, 128],
        };
        let n = normals(&src);
        assert_eq!(n.rgba, vec![128, 128, 255, 255]);
    }

    #[test]
    fn invalid_or_truncated_dds_returns_none() {
        assert!(decode(b"not a dds", 0).is_none());
        assert!(describe(b"DDS ").is_none());
        let short = header(4, 4, DXT1, 0, 0);
        assert!(decode(&short, 0).is_none());
        assert_eq!(describe(&short).unwrap().pictures, 0);
    }

    fn volume_header(width: u32, height: u32, depth: u32, mips: u32, fourcc: u32, bits: u32) -> Vec<u8> {
        let mut out = header(width, height, fourcc, bits, VOLUME_FLAG);
        put_u32(&mut out, 24, depth);
        put_u32(&mut out, 28, mips);
        out
    }

    #[test]
    fn volume_decodes_bgra8_slices_and_mips() {
        // 4x2x2 BGRA8 + 2x1x1 + 1x1x1 mips: tests non-cubic mip halving, BGRA->RGBA swap, and slice ordering.
        let mut file = volume_header(4, 2, 2, 3, 0, 32);
        // Mip 0: 2 slices of 4x2 pixels (BGRA)
        for slice in 0..2u8 {
            for px in 0..8u8 {
                file.extend_from_slice(&[px, slice * 10, 100 + px, 200 + slice]);
            }
        }
        // Mip 1: 1 slice of 2x1 pixels
        file.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        // Mip 2: 1 slice of 1x1 pixel
        file.extend_from_slice(&[9, 10, 11, 12]);

        let desc = describe(&file).expect("volume desc");
        assert_eq!(desc.shape, Shape::Volume);
        assert_eq!(desc.format, "B8G8R8A8");

        let vol = decode_volume(&file).expect("decode_volume");
        assert_eq!(vol.mips.len(), 3);
        assert_eq!((vol.mips[0].width, vol.mips[0].height, vol.mips[0].depth), (4, 2, 2));
        assert_eq!(vol.mips[0].rgba.len(), 4 * 2 * 2 * 4);
        assert_eq!(&vol.mips[0].rgba[0..4], &[100, 0, 0, 200]);
        let slice1_start = 4 * 2 * 4;
        assert_eq!(&vol.mips[0].rgba[slice1_start..slice1_start + 4], &[100, 10, 0, 201]);

        assert_eq!((vol.mips[1].width, vol.mips[1].height, vol.mips[1].depth), (2, 1, 1));
        assert_eq!(vol.mips[1].rgba, vec![3, 2, 1, 4, 7, 6, 5, 8]);

        assert_eq!((vol.mips[2].width, vol.mips[2].height, vol.mips[2].depth), (1, 1, 1));
        assert_eq!(vol.mips[2].rgba, vec![11, 10, 9, 12]);
    }

    #[test]
    fn volume_decodes_dxt1_slices_and_single_mip_volumes() {
        // 4x4x2 DXT1 + 2x2x1 + 1x1x1
        let mut dxt = volume_header(4, 4, 2, 3, DXT1, 0);
        // Mip 0 slice 0: solid red (0xF800)
        dxt.extend_from_slice(&0xF800u16.to_le_bytes());
        dxt.extend_from_slice(&0x001Fu16.to_le_bytes());
        dxt.extend_from_slice(&0u32.to_le_bytes());
        // Mip 0 slice 1: solid blue (0x001F, choices all 1 -> 0x55555555)
        dxt.extend_from_slice(&0xF800u16.to_le_bytes());
        dxt.extend_from_slice(&0x001Fu16.to_le_bytes());
        dxt.extend_from_slice(&0x5555_5555u32.to_le_bytes());
        // Mip 1 (2x2x1, 1 block): solid red
        dxt.extend_from_slice(&0xF800u16.to_le_bytes());
        dxt.extend_from_slice(&0x001Fu16.to_le_bytes());
        dxt.extend_from_slice(&0u32.to_le_bytes());
        // Mip 2 (1x1x1, 1 block): solid blue
        dxt.extend_from_slice(&0xF800u16.to_le_bytes());
        dxt.extend_from_slice(&0x001Fu16.to_le_bytes());
        dxt.extend_from_slice(&0x5555_5555u32.to_le_bytes());

        let vol = decode_volume(&dxt).expect("dxt volume");
        assert_eq!(vol.mips.len(), 3);
        assert_eq!(&vol.mips[0].rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&vol.mips[0].rgba[4 * 4 * 4..4 * 4 * 4 + 4], &[0, 0, 255, 255]);
        assert_eq!(&vol.mips[1].rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&vol.mips[2].rgba[0..4], &[0, 0, 255, 255]);

        // Single-mip volume with header mip count 0 (like aur_whitevol.dds).
        let mut single = volume_header(2, 2, 2, 0, 0, 32);
        single.extend(std::iter::repeat_n(0xFFu8, 2 * 2 * 2 * 4));
        let vol = decode_volume(&single).expect("single mip volume");
        assert_eq!(vol.mips.len(), 1);
        assert_eq!((vol.mips[0].width, vol.mips[0].height, vol.mips[0].depth), (2, 2, 2));
    }

    #[test]
    fn volume_rejects_non_volume_zero_depth_or_truncated() {
        let mut flat = header(2, 2, 0, 32, 0);
        put_u32(&mut flat, 24, 2);
        flat.extend(std::iter::repeat_n(0u8, 2 * 2 * 2 * 4));
        assert!(decode_volume(&flat).is_none());

        let mut zero_depth = volume_header(2, 2, 0, 1, 0, 32);
        zero_depth.extend(std::iter::repeat_n(0u8, 32));
        assert!(decode_volume(&zero_depth).is_none());

        let mut truncated = volume_header(2, 2, 2, 1, 0, 32);
        truncated.extend(std::iter::repeat_n(0u8, 2 * 2 * 2 * 4 - 1));
        assert!(decode_volume(&truncated).is_none());
    }

    #[test]
    fn plain_dds_honors_channel_masks_xrgb_opacity_and_padded_row_pitch() {
        // 32-bit R8G8B8A8 (red in low byte, blue in byte 2).
        let mut rgba = header(1, 1, 0, 32, 0);
        put_u32(&mut rgba, 80, PF_RGB | PF_ALPHAPIXELS);
        put_u32(&mut rgba, 92, 0x0000_00FF);
        put_u32(&mut rgba, 96, 0x0000_FF00);
        put_u32(&mut rgba, 100, 0x00FF_0000);
        put_u32(&mut rgba, 104, 0xFF00_0000);
        rgba.extend_from_slice(&[10, 20, 30, 40]);
        assert_eq!(describe(&rgba).unwrap().format, "R8G8B8A8");
        assert_eq!(decode(&rgba, 0).unwrap().rgba, vec![10, 20, 30, 40]);

        // 32-bit X8R8G8B8 (amask = 0, no PF_ALPHAPIXELS): byte 3 is padding (0), output alpha must be 255.
        let mut xrgb = header(1, 1, 0, 32, 0);
        put_u32(&mut xrgb, 80, PF_RGB);
        put_u32(&mut xrgb, 92, 0x00FF_0000);
        put_u32(&mut xrgb, 96, 0x0000_FF00);
        put_u32(&mut xrgb, 100, 0x0000_00FF);
        put_u32(&mut xrgb, 104, 0);
        xrgb.extend_from_slice(&[30, 20, 10, 0]);
        assert_eq!(describe(&xrgb).unwrap().format, "B8G8R8X8");
        assert_eq!(decode(&xrgb, 0).unwrap().rgba, vec![10, 20, 30, 255]);

        // 24-bit 3x2 texture with DWORD-aligned row pitch (12 bytes per row instead of 9).
        let mut padded = header(3, 2, 0, 24, 0);
        put_u32(&mut padded, 8, HEADER_PITCH_FLAG);
        put_u32(&mut padded, 20, 12);
        put_u32(&mut padded, 80, PF_RGB);
        put_u32(&mut padded, 92, 0x00FF_0000);
        put_u32(&mut padded, 96, 0x0000_FF00);
        put_u32(&mut padded, 100, 0x0000_00FF);
        // Row 0: 3 BGR pixels + 3 padding bytes (0xAA)
        padded.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 0xAA, 0xAA, 0xAA]);
        // Row 1: 3 BGR pixels + 3 padding bytes (0xBB)
        padded.extend_from_slice(&[11, 12, 13, 14, 15, 16, 17, 18, 19, 0xBB, 0xBB, 0xBB]);
        let img = decode(&padded, 0).expect("padded 24-bit DDS");
        assert_eq!(
            img.rgba,
            vec![
                3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, // row 0
                13, 12, 11, 255, 16, 15, 14, 255, 19, 18, 17, 255, // row 1
            ]
        );

        // Invalid/overlapping masks and non-RGB pixel formats are rejected.
        let mut bad_masks = header(1, 1, 0, 32, 0);
        put_u32(&mut bad_masks, 80, PF_RGB);
        put_u32(&mut bad_masks, 92, 0x00FF_0000);
        put_u32(&mut bad_masks, 96, 0x00FF_0000); // overlaps red
        put_u32(&mut bad_masks, 100, 0x0000_00FF);
        bad_masks.extend_from_slice(&[0; 4]);
        assert!(decode(&bad_masks, 0).is_none());

        // Pitch smaller than a row of pixels is rejected.
        let mut short_pitch = header(3, 1, 0, 24, 0);
        put_u32(&mut short_pitch, 8, HEADER_PITCH_FLAG);
        put_u32(&mut short_pitch, 20, 4);
        short_pitch.extend_from_slice(&[0; 12]);
        assert!(decode(&short_pitch, 0).is_none());
    }

    #[test]
    fn truncated_max_dimension_dds_rejects_without_large_allocation() {
        // 16384x16384 32-bit header with zero pixel data would require 1 GiB if decoded;
        // rejecting before allocating must complete instantaneously.
        let huge = header(SIDE_MOST, SIDE_MOST, 0, 32, 0);
        assert!(decode(&huge, 0).is_none());
        let huge_dxt = header(SIDE_MOST, SIDE_MOST, DXT5, 0, 0);
        assert!(decode(&huge_dxt, 0).is_none());
    }

    #[test]
    fn l8_flat_and_volume_dds_decode_like_gore_default() {
        // DDPF_LUMINANCE, the pixel format flag the shipped L8 files carry.
        const PF_LUMINANCE: u32 = 0x2_0000;
        // DDPF_ALPHA: a pixel format flag of a file that holds alpha alone.
        const PF_ALPHA_ONLY: u32 = 0x2;
        // 2x1 L8 flat texture with DDPF_LUMINANCE (0x20000), rMask = 0xFF.
        let mut flat = header(2, 1, 0, 8, 0);
        put_u32(&mut flat, 80, PF_LUMINANCE);
        put_u32(&mut flat, 92, 0xFF);
        flat.extend_from_slice(&[0, 128]);
        let desc = describe(&flat).expect("L8 desc");
        assert_eq!(desc.format, "L8");
        assert!(desc.decodes);
        let img = decode(&flat, 0).expect("L8 flat");
        assert_eq!(img.rgba, vec![0, 0, 0, 255, 128, 128, 128, 255]);

        // `IsL8` (0x0084B040) asks only the bit count and the three colour masks: whatever the flags say and whatever
        // the alpha mask is, 8 bits with a red mask of 0xFF and no green or blue mask is L8.
        for (flags, amask) in [
            (0, 0),
            (PF_ALPHA_ONLY, 0),
            (PF_RGB | PF_ALPHAPIXELS, 0xFF00),
            (PF_LUMINANCE, 0xFF),
        ] {
            let mut any = header(2, 1, 0, 8, 0);
            put_u32(&mut any, 80, flags);
            put_u32(&mut any, 92, 0xFF);
            put_u32(&mut any, 104, amask);
            any.extend_from_slice(&[7, 250]);
            assert_eq!(describe(&any).expect("L8 desc").format, "L8", "flags {flags:#x}");
            let img = decode(&any, 0).expect("L8 by its masks");
            assert_eq!(img.rgba, vec![7, 7, 7, 255, 250, 250, 250, 255], "flags {flags:#x}");
        }
        // A green mask makes it another format, which is not decoded.
        let mut two_channels = header(2, 1, 0, 8, 0);
        put_u32(&mut two_channels, 92, 0xFF);
        put_u32(&mut two_channels, 96, 0xFF);
        two_channels.extend_from_slice(&[7, 250]);
        assert!(decode(&two_channels, 0).is_none());

        // 2x1x2 L8 volume texture (same pixel format flags as shipped gore_default.dds).
        let mut vol = volume_header(2, 1, 2, 1, 0, 8);
        put_u32(&mut vol, 80, PF_LUMINANCE);
        put_u32(&mut vol, 92, 0xFF);
        vol.extend_from_slice(&[10, 20, 200, 255]);
        let vdesc = describe(&vol).expect("L8 volume desc");
        assert_eq!(vdesc.shape, Shape::Volume);
        assert_eq!(vdesc.format, "L8");
        assert!(vdesc.decodes);
        let decoded = decode_volume(&vol).expect("L8 volume");
        assert_eq!(decoded.mips.len(), 1);
        assert_eq!(
            decoded.mips[0].rgba,
            vec![
                10, 10, 10, 255, 20, 20, 20, 255, // slice 0
                200, 200, 200, 255, 255, 255, 255, 255, // slice 1
            ]
        );
    }

    /// BC4 by each of its three names, and the ranges of its cells.
    #[test]
    fn bc4_decodes_by_every_name_and_gives_the_ranges_of_its_cells() {
        // 8x4: the first block runs from 200 to 100, the second is 40 throughout.
        let blocks = [200 | (100 << 8) | (1 << 19), 40 | (40 << 8)].map(u64::to_le_bytes);
        let mut named = [ATI1, BC4U, DX10].map(|name| {
            let mut file = header(8, 4, name, 0, 0);
            put_u32(&mut file, 80, PF_FOURCC);
            file
        });
        for field in [80u32, 3, 0, 1, 0] {
            named[2].extend_from_slice(&field.to_le_bytes()); // DXGI_FORMAT_BC4_UNORM, a flat picture
        }
        for mut file in named {
            file.extend_from_slice(&blocks.concat());
            let image = decode(&file, 0).unwrap();
            assert_eq!(image.rgba[..8], [200, 0, 0, 255, 100, 0, 0, 255]);
            assert_eq!(image.rgba[16..20], [40, 0, 0, 255]);
            assert_eq!(red_ranges(&file, 0, 2, 1).unwrap(), [[100, 200], [40, 40]]);
            assert_eq!(red_ranges(&file, 0, 1, 1).unwrap(), [[40, 200]]);
            assert_eq!(red_ranges(&file, 0, 1, 5), None);
            assert_eq!(describe(&file).unwrap().pictures, 1);
        }
        let mut other = header(8, 4, DX10, 0, 0);
        assert!(describe(&other).is_none(), "cut off before its second header");
        other.extend_from_slice(&[98, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // BC7
        assert!(!describe(&other).unwrap().decodes);
    }

    #[test]
    fn ati2_and_a16b16g16r16f_dds_decode() {
        // ATI2 (Direct3D 9's ATI2N, 3Dc): 2x1 texture of two 8-byte interpolated blocks, the green (Y) block first and
        // the red (X) block second; a sample's blue and alpha are 1.
        let mut ati2 = header(2, 1, ATI2, 0, 0);
        put_u32(&mut ati2, 80, PF_FOURCC);
        // First block, green: g0=200, g1=100, pixel 0 -> 0 (200), pixel 1 -> 1 (100).
        let g_block: u64 = 200 | (100 << 8) | (1 << 19);
        // Second block, red: r0=50, r1=250 (5-step mode), pixel 0 -> 6 (0), pixel 1 -> 7 (255).
        let r_block: u64 = 50 | (250 << 8) | (6 << 16) | (7 << 19);
        ati2.extend_from_slice(&g_block.to_le_bytes());
        ati2.extend_from_slice(&r_block.to_le_bytes());
        let desc = describe(&ati2).expect("ATI2 desc");
        assert_eq!(desc.format, "ATI2");
        assert!(desc.decodes);
        let img = decode(&ati2, 0).expect("ATI2");
        assert_eq!(img.rgba, vec![0, 200, 255, 255, 255, 100, 255, 255]);

        // A16B16G16R16F (FourCC 113): 2x1 pixels covering 0.0, 0.5, 1.0, >1.0 clamp, negative clamp, subnormal, NaN.
        let mut f16 = header(2, 1, A16B16G16R16F, 0, 0);
        put_u32(&mut f16, 80, PF_FOURCC);
        for half in [
            0x0000u16, // R = 0.0 -> 0
            0x3800,    // G = 0.5 -> 128
            0x3C00,    // B = 1.0 -> 255
            0x4000,    // A = 2.0 -> clamped 255
            0xBC00,    // R = -1.0 -> clamped 0
            0x0001,    // G = smallest positive subnormal -> 0
            0x7E00,    // B = NaN -> 0
            0x3400,    // A = 0.25 -> 64
        ] {
            f16.extend_from_slice(&half.to_le_bytes());
        }
        let desc = describe(&f16).expect("F16 desc");
        assert_eq!(desc.format, "A16B16G16R16F");
        assert!(desc.decodes);
        let img = decode(&f16, 0).expect("F16");
        assert_eq!(img.rgba, vec![0, 128, 255, 255, 0, 0, 0, 64]);
    }
}
