//! A `.cur` file's picture: the install's cursors, which the platform shows by name, given to the window as their first
//! image.

/// A `.cur` file's first image as RGBA, its size and its hotspot: the ICONDIR (type 2, a cursor), its first entry's
/// hotspot and offset, and there a BITMAPINFOHEADER of 1, 4, 8, 24 or 32 bits a pixel, the height counting the AND mask
/// below the colours, both bottom-up with rows padded to four bytes. A pixel the mask sets is transparent; a 32-bit
/// image's own alpha is taken where the mask leaves it. A PNG entry gives none.
pub fn read_cur(b: &[u8]) -> Option<(Vec<u8>, (u32, u32), (u16, u16))> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    if u16_at(2)? != 2 || u16_at(4)? == 0 {
        return None;
    }
    let hotspot = (u16_at(10)?, u16_at(12)?);
    let at = u32_at(18)? as usize;
    let header = u32_at(at)? as usize;
    let width = u32_at(at + 4)?;
    let height = u32_at(at + 8)? / 2;
    let bits = u32::from(u16_at(at + 14)?);
    if u32_at(at + 16)? != 0 || width == 0 || height == 0 || width > 256 || height > 256 {
        return None;
    }
    let used = u32_at(at + 32)?;
    let colours = if bits <= 8 {
        if used == 0 { 1 << bits } else { used as usize }
    } else {
        0
    };
    let palette = at + header;
    let pixels = palette + colours * 4;
    let stride = (width * bits).div_ceil(32) as usize * 4;
    let mask_at = pixels + stride * height as usize;
    let mask_stride = width.div_ceil(32) as usize * 4;
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        // Bottom-up: the file's last row is the top.
        let row = pixels + (h - 1 - y) * stride;
        let mask_row = mask_at + (h - 1 - y) * mask_stride;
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
            let alpha = if masked {
                0
            } else if bits == 32 && bgra[3] != 0 {
                bgra[3]
            } else {
                255
            };
            let o = (y * w + x) * 4;
            rgba[o..o + 4].copy_from_slice(&[bgra[2], bgra[1], bgra[0], alpha]);
        }
    }
    Some((rgba, (width, height), hotspot))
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
}
