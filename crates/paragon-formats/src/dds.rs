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
//! Formats decoded: `DXT1`, `DXT3`, `DXT5`, uncompressed 24-bit (`B8G8R8`), uncompressed 32-bit (`B8G8R8A8`), and
//! uncompressed 16-bit `A4R4G4B4` (identified by red mask `0x0F00` and alpha mask `0xF000`, the creatures' tint masks).

use crate::bytes;

const MAGIC: u32 = 0x2053_4444; // "DDS "
const PIXELS: usize = 128; // where the first picture starts
const SIDE_MOST: u32 = 16384; // more is no texture's
const DXT1: u32 = 0x3154_5844; // "DXT1"
const DXT3: u32 = 0x3354_5844; // "DXT3"
const DXT5: u32 = 0x3554_5844; // "DXT5"
const CUBE_FLAG: u32 = 0x200;
const VOLUME_FLAG: u32 = 0x20_0000;
const NOT_FLAT: u32 = CUBE_FLAG | VOLUME_FLAG;

/// A picture as rows of pixels from its top, each red, green, blue, alpha.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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
    /// `"DXT1"`, `"DXT3"` or `"DXT5"`; `"B8G8R8"`, `"B8G8R8A8"` or `"A4R4G4B4"` for 24, 32 or 16 bits a pixel not
    /// packed; another four-letter code as the file has it; or `"<n> bits"` for another plain format.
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

fn decode_blocks(data: &[u8], format: u32, image: &mut Image) -> bool {
    let block_size = if format == DXT1 { 8 } else { 16 };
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

/// A picture that is not packed, of `bpp` bytes per pixel: blue, green, red, and with four an alpha; with three every
/// pixel is opaque; with two, A4R4G4B4, four bits each.
fn decode_plain(data: &[u8], bpp: usize, image: &mut Image) -> bool {
    let pixels = image.rgba.len() / 4;
    if data.len() / bpp < pixels {
        return false;
    }
    for pixel in 0..pixels {
        let from = &data[pixel * bpp..][..bpp];
        let to = pixel * 4;
        if bpp == 2 {
            let packed = bytes::u16_at(from, 0, "A4R4G4B4 pixel").unwrap_or(0);
            // Red at bits 8, green 4, blue 0, alpha 12.
            image.rgba[to] = (((packed >> 8) & 15) * 17) as u8;
            image.rgba[to + 1] = (((packed >> 4) & 15) * 17) as u8;
            image.rgba[to + 2] = ((packed & 15) * 17) as u8;
            image.rgba[to + 3] = (((packed >> 12) & 15) * 17) as u8;
        } else {
            image.rgba[to] = from[2];
            image.rgba[to + 1] = from[1];
            image.rgba[to + 2] = from[0];
            image.rgba[to + 3] = if bpp == 4 { from[3] } else { 255 };
        }
    }
    true
}

/// How many bytes of the file a picture of this size is.
fn bytes_of(format: u32, plain_bytes: usize, width: u32, height: u32) -> usize {
    if plain_bytes != 0 {
        return (width as usize) * (height as usize) * plain_bytes;
    }
    let blocks = (width as usize).div_ceil(4) * (height as usize).div_ceil(4);
    blocks * if format == DXT1 { 8 } else { 16 }
}

/// A DDS file's header, as far as it is read here.
struct Header {
    width: u32,
    height: u32,
    depth: u32,
    count: u32,
    more: u32,
    format: u32,
    bits: u32,
    packed: bool,
    plain_bytes: usize,
}

impl Header {
    fn of(file: &[u8]) -> Option<Self> {
        if file.len() < PIXELS || bytes::u32_at(file, 0, "DDS magic").ok()? != MAGIC {
            return None;
        }
        let height = bytes::u32_at(file, 12, "DDS height").unwrap_or(0);
        let width = bytes::u32_at(file, 16, "DDS width").unwrap_or(0);
        let depth = bytes::u32_at(file, 24, "DDS depth").unwrap_or(0);
        let count = bytes::u32_at(file, 28, "DDS mip count").unwrap_or(0);
        let format = bytes::u32_at(file, 84, "DDS fourcc").unwrap_or(0);
        let bits = bytes::u32_at(file, 88, "DDS bpp").unwrap_or(0);
        let more = bytes::u32_at(file, 112, "DDS caps2").unwrap_or(0);
        let packed = matches!(format, DXT1 | DXT3 | DXT5);
        let mut plain_bytes = if !packed && format == 0 && (bits == 24 || bits == 32) {
            (bits / 8) as usize
        } else {
            0
        };
        // A4R4G4B4, the tint masks', by its masks: red 0x0F00, alpha 0xF000.
        if format == 0
            && bits == 16
            && bytes::u32_at(file, 92, "DDS rmask").ok() == Some(0x0F00)
            && bytes::u32_at(file, 104, "DDS amask").ok() == Some(0xF000)
        {
            plain_bytes = 2;
        }
        Some(Self {
            width,
            height,
            depth,
            count,
            more,
            format,
            bits,
            packed,
            plain_bytes,
        })
    }

    fn decodes(&self) -> bool {
        self.width != 0
            && self.height != 0
            && self.width <= SIDE_MOST
            && self.height <= SIDE_MOST
            && (self.packed || self.plain_bytes != 0)
    }

    fn format_name(&self) -> String {
        if self.format == 0 {
            if self.bits == 24 {
                return "B8G8R8".to_owned();
            }
            if self.bits == 32 {
                return "B8G8R8A8".to_owned();
            }
            if self.plain_bytes == 2 {
                return "A4R4G4B4".to_owned();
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
    let mut at = PIXELS;
    let mut width = header.width;
    let mut height = header.height;
    while each(at, width, height) && (header.more & NOT_FLAT) == 0 && width.max(height) > 1 {
        let next = at + bytes_of(header.format, header.plain_bytes, width, height);
        let smaller_width = (width / 2).max(1);
        let smaller_height = (height / 2).max(1);
        if next > file.len()
            || file.len() - next < bytes_of(header.format, header.plain_bytes, smaller_width, smaller_height)
        {
            return;
        }
        at = next;
        width = smaller_width;
        height = smaller_height;
    }
}

fn decode_slice(data: &[u8], header: &Header, image: &mut Image) -> bool {
    if header.packed {
        decode_blocks(data, header.format, image)
    } else {
        decode_plain(data, header.plain_bytes, image)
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
    let mut at = PIXELS;
    walk_pictures(file, &header, |offset, width, height| {
        at = offset;
        image.width = width;
        image.height = height;
        side_most != 0 && width.max(height) > side_most
    });
    image
        .rgba
        .resize((image.width as usize) * (image.height as usize) * 4, 0);
    decode_slice(&file[at..], &header, &mut image).then_some(image)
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
    let room = file.len() - PIXELS;
    let mut sizes = Vec::new();
    let mut chain: usize = 0;
    let mut width = header.width;
    let mut height = header.height;
    loop {
        let bytes = bytes_of(header.format, header.plain_bytes, width, height);
        let Some(next_chain) = chain.checked_add(bytes) else {
            break;
        };
        if next_chain.checked_mul(FACES).is_none_or(|total| total > room) {
            break;
        }
        chain = next_chain;
        sizes.push((width, height));
        if width.max(height) == 1 {
            break;
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
    }
    if sizes.is_empty() {
        return None;
    }
    let mut cube = Cube::default();
    let mut at = PIXELS;
    for face in &mut cube.faces {
        for &(w, h) in &sizes {
            let mut image = Image {
                width: w,
                height: h,
                rgba: vec![0; (w as usize) * (h as usize) * 4],
            };
            if !decode_slice(&file[at..], &header, &mut image) {
                return None;
            }
            at += bytes_of(header.format, header.plain_bytes, w, h);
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
    loop {
        let slice_bytes = bytes_of(header.format, header.plain_bytes, width, height);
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
            if !decode_slice(&file[at..], &header, &mut slice) {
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
    if decodes {
        let first = bytes_of(header.format, header.plain_bytes, header.width, header.height);
        if file.len() - PIXELS >= first {
            walk_pictures(file, &header, |_, _, _| {
                pictures += 1;
                true
            });
        }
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
}
