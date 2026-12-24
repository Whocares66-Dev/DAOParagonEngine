//! A `.cur` file's pictures: the install's cursors (and modded PNG or multi-size `.cur` replacements), decoded to
//! top-down RGBA8 with size and hotspot.

use std::io::Cursor;

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const MAX_DIM: u32 = 512;

/// One decoded image from a `.cur` file: top-down RGBA8 pixels, `(width, height)`, and `(hotspot_x, hotspot_y)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    pub rgba: Vec<u8>,
    pub size: (u32, u32),
    pub hotspot: (u16, u16),
}

/// Decodes every readable entry from a `.cur` file (ICONDIR type 2), supporting both DIB (1, 4, 8, 24, 32 bpp) and
/// PNG-compressed entries. When multiple entries share the same dimensions, the highest-quality entry (PNG or highest
/// bit depth) is kept.
pub fn read_cur_images(b: &[u8]) -> Vec<CursorImage> {
    let Some(kind) = u16_at(b, 2) else { return Vec::new() };
    let Some(count) = u16_at(b, 4) else { return Vec::new() };
    if kind != 2 || count == 0 {
        return Vec::new();
    }
    let mut best: Vec<(u32, CursorImage)> = Vec::new();
    for i in 0..usize::from(count) {
        let dir = 6 + i * 16;
        let (Some(hx), Some(hy), Some(len), Some(offset)) = (
            u16_at(b, dir + 4),
            u16_at(b, dir + 6),
            u32_at(b, dir + 8),
            u32_at(b, dir + 12),
        ) else {
            break;
        };
        let at = offset as usize;
        let Some(slice) = entry_slice(b, at, len as usize) else {
            continue;
        };
        let decoded = if slice.starts_with(&PNG_MAGIC) {
            decode_png(slice, (hx, hy)).map(|img| (64u32, img))
        } else {
            decode_dib(slice, (hx, hy))
        };
        let Some((quality, img)) = decoded else {
            continue;
        };
        if let Some(existing) = best.iter_mut().find(|(_, e)| e.size == img.size) {
            if quality > existing.0 {
                *existing = (quality, img);
            }
        } else {
            best.push((quality, img));
        }
    }
    best.into_iter().map(|(_, img)| img).collect()
}

/// Picks the entry whose largest dimension is closest to `target` pixels, breaking ties toward the larger image.
pub fn pick_cur_image(images: &[CursorImage], target: u32) -> Option<&CursorImage> {
    images.iter().min_by_key(|img| {
        let dim = img.size.0.max(img.size.1);
        (dim.abs_diff(target), std::cmp::Reverse(dim))
    })
}

/// A `.cur` file's image as RGBA, its size and its hotspot (preferring the entry closest to 32 px).
pub fn read_cur(b: &[u8]) -> Option<(Vec<u8>, (u32, u32), (u16, u16))> {
    let images = read_cur_images(b);
    let picked = pick_cur_image(&images, 32)?.clone();
    Some((picked.rgba, picked.size, picked.hotspot))
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn entry_slice(b: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    if len == 0 {
        b.get(at..)
    } else {
        b.get(at..at.checked_add(len)?)
    }
}

fn clamp_hotspot(hotspot: (u16, u16), width: u32, height: u32) -> (u16, u16) {
    (
        hotspot.0.min(width.saturating_sub(1) as u16),
        hotspot.1.min(height.saturating_sub(1) as u16),
    )
}

fn decode_png(data: &[u8], hotspot: (u16, u16)) -> Option<CursorImage> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width == 0 || info.height == 0 || info.width > MAX_DIM || info.height > MAX_DIM {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let pixels = &buf[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((frame.width * frame.height * 4) as usize);
            for &[r, g, b] in pixels.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((frame.width * frame.height * 4) as usize);
            for &g in pixels {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((frame.width * frame.height * 4) as usize);
            for &[g, a] in pixels.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        png::ColorType::Indexed => return None,
    };
    let size = (frame.width, frame.height);
    Some(CursorImage {
        rgba,
        size,
        hotspot: clamp_hotspot(hotspot, size.0, size.1),
    })
}

fn decode_dib(b: &[u8], hotspot: (u16, u16)) -> Option<(u32, CursorImage)> {
    let header = u32_at(b, 0)? as usize;
    if header < 40 {
        return None;
    }
    let width = u32_at(b, 4)?;
    let raw_height = i32::from_le_bytes(b.get(8..12)?.try_into().ok()?);
    let top_down = raw_height < 0;
    let height = raw_height.unsigned_abs() / 2;
    let bits = u32::from(u16_at(b, 14)?);
    if u32_at(b, 16)? != 0 || width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM {
        return None;
    }
    let used = u32_at(b, 32)?;
    let colours = if bits <= 8 {
        let max_colours = 1usize << bits;
        let count = if used == 0 { max_colours } else { used as usize };
        if count > max_colours {
            return None;
        }
        count
    } else {
        0
    };
    let palette = header;
    let pixels = palette + colours * 4;
    let stride = (width * bits).div_ceil(32) as usize * 4;
    let mask_at = pixels + stride * height as usize;
    let mask_stride = width.div_ceil(32) as usize * 4;
    let (w, h) = (width as usize, height as usize);

    // 32-bit cursors with any non-zero alpha use the alpha channel directly (matching Windows GDI/DWM),
    // rather than turning transparent alpha=0 pixels opaque when the legacy AND mask is all zeros.
    let has_alpha = bits == 32
        && (0..h).any(|y| {
            let row = pixels + y * stride;
            (0..w).any(|x| b.get(row + x * 4 + 3).copied().unwrap_or(0) != 0)
        });

    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_y = if top_down { y } else { h - 1 - y };
        let row = pixels + src_y * stride;
        let mask_row = mask_at + src_y * mask_stride;
        for x in 0..w {
            let bgra = match bits {
                32 => b.get(row + x * 4..row + x * 4 + 4)?.try_into().ok()?,
                24 => {
                    let p = b.get(row + x * 3..row + x * 3 + 3)?;
                    [p[0], p[1], p[2], 255]
                }
                1 | 4 | 8 => {
                    let bit = x * bits as usize;
                    let byte = *b.get(row + bit / 8)?;
                    let shift = 8 - bits as usize - bit % 8;
                    let index = (usize::from(byte) >> shift) & ((1 << bits) - 1);
                    let p = b.get(palette + index * 4..palette + index * 4 + 3)?;
                    [p[0], p[1], p[2], 255]
                }
                _ => return None,
            };
            let masked = b.get(mask_row + x / 8).is_some_and(|m| m & (0x80 >> (x % 8)) != 0);
            let alpha = if has_alpha {
                bgra[3]
            } else if masked {
                0
            } else {
                255
            };
            let o = (y * w + x) * 4;
            rgba[o..o + 4].copy_from_slice(&[bgra[2], bgra[1], bgra[0], alpha]);
        }
    }
    Some((
        bits,
        CursorImage {
            rgba,
            size: (width, height),
            hotspot: clamp_hotspot(hotspot, width, height),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 x 2 8-bit cursor file: palette black and white, the top-left pixel masked, hotspot (1, 0).
    fn two_by_two_cur() -> Vec<u8> {
        let mut b = vec![0u8, 0, 2, 0, 1, 0];
        // The entry: 2 x 2, 0 colours, hotspot 1, 0, size, offset 22.
        b.extend([2, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 22, 0, 0, 0]);
        // BITMAPINFOHEADER: 40, 2 wide, 4 high (two of colour), 1 plane, 8 bits, no compression, 2 colours used.
        let mut header = vec![0u8; 40];
        header[0] = 40;
        header[4] = 2;
        header[8] = 4;
        header[12] = 1;
        header[14] = 8;
        header[32] = 2;
        b.extend(header);
        b.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        // The colours, bottom row first (white, black), then the top (black, white); rows padded to 4 bytes.
        b.extend([1, 0, 0, 0, 0, 1, 0, 0]);
        // The mask, bottom row first (none), then the top (the first pixel).
        b.extend([0, 0, 0, 0, 0x80, 0, 0, 0]);
        b
    }

    fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
        }
        out
    }

    fn pack_cur(entries: &[(u32, u32, (u16, u16), Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0u8, 0, 2, 0];
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        let mut offset = (6 + entries.len() * 16) as u32;
        for (w, h, (hx, hy), data) in entries {
            out.push(if *w >= 256 { 0 } else { *w as u8 });
            out.push(if *h >= 256 { 0 } else { *h as u8 });
            out.extend([0, 0]);
            out.extend_from_slice(&hx.to_le_bytes());
            out.extend_from_slice(&hy.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
            offset += data.len() as u32;
        }
        for (_, _, _, data) in entries {
            out.extend_from_slice(data);
        }
        out
    }

    /// A 2 x 2 8-bit cursor: palette black and white, the top-left pixel masked, hotspot (1, 0).
    #[test]
    fn an_eight_bit_cursor_reads_its_mask_hotspot_and_rows_bottom_up() {
        let (rgba, size, hotspot) = read_cur(&two_by_two_cur()).unwrap();
        assert_eq!(size, (2, 2));
        assert_eq!(hotspot, (1, 0));
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rgba[4..8], &[255, 255, 255, 255]);
        assert_eq!(&rgba[8..12], &[255, 255, 255, 255]);
        assert_eq!(&rgba[12..16], &[0, 0, 0, 255]);
    }

    #[test]
    fn png_cur_entry_decodes_rgba_and_hotspot() {
        let pixels = [255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 255, 0, 255, 255, 255, 255];
        let cur = pack_cur(&[(2, 2, (1, 1), encode_png_rgba(2, 2, &pixels))]);
        let (rgba, size, hotspot) = read_cur(&cur).unwrap();
        assert_eq!(size, (2, 2));
        assert_eq!(hotspot, (1, 1));
        assert_eq!(rgba, pixels);
    }

    #[test]
    fn thirty_two_bit_dib_preserves_transparent_alpha_when_and_mask_is_clear() {
        // 2x1 32-bit DIB: left pixel transparent (alpha 0), right pixel semi-opaque red, all-zero AND mask.
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4] = 2;
        dib[8] = 2; // 1 * 2 (XOR + AND)
        dib[12] = 1;
        dib[14] = 32;
        dib.extend([0, 0, 0, 0, 0, 0, 255, 180]); // BGRA
        dib.extend([0, 0, 0, 0]); // AND mask all clear
        let cur = pack_cur(&[(2, 1, (1, 0), dib)]);
        let (rgba, size, hotspot) = read_cur(&cur).unwrap();
        assert_eq!(size, (2, 1));
        assert_eq!(hotspot, (1, 0));
        assert_eq!(rgba, [0, 0, 0, 0, 255, 0, 0, 180]);
    }

    #[test]
    fn multi_entry_cur_picks_closest_size_and_prefers_higher_quality() {
        let small_png = encode_png_rgba(32, 32, &vec![200u8; 32 * 32 * 4]);
        let large_png = encode_png_rgba(64, 64, &vec![100u8; 64 * 64 * 4]);
        let cur = pack_cur(&[(32, 32, (2, 3), small_png), (64, 64, (4, 6), large_png)]);
        let images = read_cur_images(&cur);
        assert_eq!(images.len(), 2);
        assert_eq!(pick_cur_image(&images, 32).unwrap().size, (32, 32));
        assert_eq!(pick_cur_image(&images, 48).unwrap().size, (64, 64));
        assert_eq!(pick_cur_image(&images, 64).unwrap().size, (64, 64));
        assert_eq!(pick_cur_image(&images, 64).unwrap().hotspot, (4, 6));
    }
}
