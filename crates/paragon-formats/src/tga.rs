//! Truevision TGA texture decoder ported from `DAOrigins.exe` (`TexManager::TGA`, `0x0084C010`–`0x0084C590`).
//!
//! Vanilla ships zero `.tga` resources, so the retail game only exercises this path for mods that ship `.tga` textures
//! or GUI icons in `override/` or `.erf` archives (loaded through `TexManager::TextureManager::Load` `0x00845D80` and
//! `GUI::ScaleformManager::LoadImage` `0x00516A20`).
//!
//! # Vanilla row-order bug (replicated intentionally)
//!
//! In `DAOrigins.exe`, `TexManager::TGA::DecodeUncompressed` (`0x0084C0F0`) inspects bit 5 (`0x20`, top-left origin) of
//! the TGA image descriptor byte and flips rows vertically when the bit is clear (bottom-left origin). However,
//! `TexManager::TGA::DecodeRLE` (`0x0084C220`) never reads the descriptor byte and always writes rows in stored file
//! order without flipping.
//!
//! Both the Dragon Age Toolset and `DAOrigins.exe` share this decoder, so mods shipping RLE-compressed bottom-left TGAs
//! (e.g. Wynne Redesign's `uh_har_Starlet.tga`, issue #677) were authored to look right under the buggy `DecodeRLE`.
//! Flipping RLE TGAs per the TGA specification turns those textures upside down; we therefore replicate the vanilla bug
//! to maintain mod compatibility.

use crate::dds::Image;

/// Size of the fixed TGA header (`sizeof(TexManager::TGAHdr)` = 18 bytes).
const HEADER_LEN: usize = 18;
/// First 12 header bytes matched by `TexManager::TGA::IsRLETrueColor` (`0x0084C010`):
/// `idLength=0, colorMapType=0, imageType=10 (RLE true-color), colorMapSpec=[0;5], xOrigin=0, yOrigin=0`.
const RLE_TRUE_COLOR_SIGNATURE: [u8; 12] = [0, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// TGA `imageType` for uncompressed true-color images.
const UNCOMPRESSED_TRUE_COLOR: u8 = 2;
/// Bit 5 of the TGA image descriptor byte: set for top-left origin, clear for bottom-left origin.
const TOP_LEFT_ORIGIN_BIT: u8 = 0x20;
/// Maximum accepted dimension (matches [`crate::dds`]'s `SIDE_MOST`), preventing malformed headers from OOMing.
const SIDE_MOST: u32 = 16384;

/// Pixel layout selected by [`format_info`], mirroring `TexManager::TGAFmt` (`s_formatInfo` at `0x00B2B4AC`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TgaFormat {
    /// 24-bit BGR padded to opaque `FormatX8R8G8B8`.
    Bgr24,
    /// 32-bit BGRA stored as `FormatA8R8G8B8`.
    Bgra32,
}

impl TgaFormat {
    /// Bytes per pixel in the TGA stream (`3` for 24-bit BGR, `4` for 32-bit BGRA).
    pub const fn src_bpp(self) -> usize {
        match self {
            Self::Bgr24 => 3,
            Self::Bgra32 => 4,
        }
    }
}

/// `TexManager::TGA::IsRLETrueColor` (0x0084C010): true when the first 12 header bytes match the no-ID,
/// no-colour-map, zero-origin, type-10 RLE true-colour signature.
pub fn is_rle_true_color(header: &[u8]) -> bool {
    header.get(..12) == Some(RLE_TRUE_COLOR_SIGNATURE.as_slice())
}

fn is_true_color(header: &[u8], bpp: u8) -> bool {
    header.len() >= HEADER_LEN
        && (is_rle_true_color(header) || header[2] == UNCOMPRESSED_TRUE_COLOR)
        && header[16] == bpp
}

/// `TexManager::TGA::Is24BitTrueColor` (0x0084C430): true for 24-bit uncompressed (`imageType == 2`) or RLE
/// (`is_rle_true_color`) true-colour TGAs.
pub fn is_24bit_true_color(header: &[u8]) -> bool {
    is_true_color(header, 24)
}

/// `TexManager::TGA::Is32BitTrueColor` (0x0084C460): true for 32-bit uncompressed (`imageType == 2`) or RLE
/// (`is_rle_true_color`) true-colour TGAs.
pub fn is_32bit_true_color(header: &[u8]) -> bool {
    is_true_color(header, 32)
}

/// `TexManager::TGA::GetFormatInfo` (0x0084C490): selects the 24-bit (`FormatX8R8G8B8`) or 32-bit (`FormatA8R8G8B8`)
/// record, or `None` for any unsupported TGA flavour (colour-mapped, greyscale, 16-bit, etc.).
pub fn format_info(header: &[u8]) -> Option<TgaFormat> {
    if is_24bit_true_color(header) {
        Some(TgaFormat::Bgr24)
    } else if is_32bit_true_color(header) {
        Some(TgaFormat::Bgra32)
    } else {
        None
    }
}

#[inline]
fn bgr_to_rgba(pixel: &[u8], src_bpp: usize) -> [u8; 4] {
    [pixel[2], pixel[1], pixel[0], if src_bpp == 4 { pixel[3] } else { 0xff }]
}

/// `TexManager::TGA::DecodeUncompressed` (0x0084C0F0): decodes uncompressed 24-bit BGR or 32-bit BGRA pixels into
/// top-down RGBA8, flipping rows vertically when bit 5 (`0x20`, top-left origin) of `desc` is clear.
fn decode_uncompressed(pixels: &[u8], width: usize, height: usize, desc: u8, src_bpp: usize) -> Option<Vec<u8>> {
    let pixel_count = width.checked_mul(height)?;
    let src_len = pixel_count.checked_mul(src_bpp)?;
    let dst_len = pixel_count.checked_mul(4)?;
    if pixels.len() < src_len {
        return None;
    }

    let flip = (desc & TOP_LEFT_ORIGIN_BIT) == 0;
    let row_bytes = width * src_bpp;
    let mut decoded = Vec::with_capacity(dst_len);
    for row in 0..height {
        let src_row = if flip { height - row - 1 } else { row };
        let start = src_row * row_bytes;
        for chunk in pixels[start..start + row_bytes].chunks_exact(src_bpp) {
            decoded.extend_from_slice(&bgr_to_rgba(chunk, src_bpp));
        }
    }
    Some(decoded)
}

/// `TexManager::TGA::DecodeRLE` (0x0084C220): decodes RLE-compressed 24-bit BGR or 32-bit BGRA packets into RGBA8.
///
/// Vanilla bug (replicated intentionally for mod compatibility): unlike [`decode_uncompressed`], `DAOrigins.exe`'s
/// `DecodeRLE` never checks `header->desc & 0x20` and never flips bottom-left-origin images. Mod authors testing in the
/// Toolset and vanilla game oriented RLE TGA assets to match this bug, so flipping here breaks existing mods (#677).
fn decode_rle(pixels: &[u8], width: usize, height: usize, src_bpp: usize) -> Option<Vec<u8>> {
    let dst_len = width.checked_mul(height)?.checked_mul(4)?;
    let mut decoded = Vec::with_capacity(dst_len);
    let mut in_offset = 0usize;

    while decoded.len() < dst_len {
        let packet = *pixels.get(in_offset)?;
        in_offset += 1;
        // High bit selects a run-length packet; low 7 bits store count - 1 (exe adds 0x81 with u8 wrap).
        let count = usize::from(packet & 0x7f) + 1;
        let out_bytes = count.checked_mul(4)?;
        if decoded.len().checked_add(out_bytes)? > dst_len {
            return None;
        }
        if packet < 0x80 {
            let in_bytes = count.checked_mul(src_bpp)?;
            let src = pixels.get(in_offset..in_offset.checked_add(in_bytes)?)?;
            for chunk in src.chunks_exact(src_bpp) {
                decoded.extend_from_slice(&bgr_to_rgba(chunk, src_bpp));
            }
            in_offset += in_bytes;
        } else {
            let src = pixels.get(in_offset..in_offset.checked_add(src_bpp)?)?;
            let rgba = bgr_to_rgba(src, src_bpp);
            in_offset += src_bpp;
            for _ in 0..count {
                decoded.extend_from_slice(&rgba);
            }
        }
    }

    Some(decoded)
}

/// `TexManager::FillTGADataOp::Execute` (0x0084C4C0) and `TexManager::CreateTextureFromTGA` (0x0084C590): decodes a
/// 24-bit or 32-bit uncompressed or RLE TGA file into an RGBA8 [`Image`] matching vanilla's exact decoding rules.
///
/// As in `FillTGADataOp::Execute` (`0x0084C4C0`), pixel data is read immediately after the 18-byte header (ignoring
/// `idLength`; for RLE, `is_rle_true_color` already requires `idLength == 0`).
pub fn decode(bytes: &[u8]) -> Option<Image> {
    if bytes.len() < HEADER_LEN {
        return None;
    }
    let src_bpp = format_info(bytes)?.src_bpp();
    let width = u32::from(u16::from_le_bytes([bytes[12], bytes[13]]));
    let height = u32::from(u16::from_le_bytes([bytes[14], bytes[15]]));
    if width == 0 || height == 0 || width > SIDE_MOST || height > SIDE_MOST {
        return None;
    }
    let desc = bytes[17];
    let pixels = &bytes[HEADER_LEN..];
    let rgba = if is_rle_true_color(bytes) {
        decode_rle(pixels, width as usize, height as usize, src_bpp)?
    } else {
        decode_uncompressed(pixels, width as usize, height as usize, desc, src_bpp)?
    };
    Some(Image { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tga_header(image_type: u8, width: u16, height: u16, bpp: u8, desc: u8) -> Vec<u8> {
        let mut out = vec![0u8; HEADER_LEN];
        out[2] = image_type;
        out[12..14].copy_from_slice(&width.to_le_bytes());
        out[14..16].copy_from_slice(&height.to_le_bytes());
        out[16] = bpp;
        out[17] = desc;
        out
    }

    /// `DecodeUncompressed` (0x0084C0F0) flips rows when `desc & 0x20 == 0` (bottom-left origin) and preserves row
    /// order when `desc & 0x20 != 0` (top-left origin), swizzling BGRA -> RGBA and padding 24-bit alpha to 0xFF.
    #[test]
    fn uncompressed_follows_origin_bit_and_swizzles_bgra() {
        let mut bottom_left = tga_header(2, 1, 2, 32, 0x08);
        bottom_left.extend_from_slice(&[0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80]);
        let img = decode(&bottom_left).expect("bottom-left 32-bit");
        assert_eq!((img.width, img.height), (1, 2));
        assert_eq!(img.rgba, vec![0x70, 0x60, 0x50, 0x80, 0x30, 0x20, 0x10, 0x40]);

        let mut top_left = tga_header(2, 1, 2, 24, 0x20);
        top_left.extend_from_slice(&[0x10, 0x20, 0x30, 0x50, 0x60, 0x70]);
        let img = decode(&top_left).expect("top-left 24-bit");
        assert_eq!((img.width, img.height), (1, 2));
        assert_eq!(img.rgba, vec![0x30, 0x20, 0x10, 0xff, 0x70, 0x60, 0x50, 0xff]);
    }

    /// `DecodeRLE` (0x0084C220) ignores `desc & 0x20` (vanilla bug replicated for mod compatibility): bottom-left RLE
    /// TGAs keep file row order instead of flipping.
    #[test]
    fn rle_preserves_stored_row_order_even_with_bottom_left_origin() {
        let mut rle = tga_header(10, 2, 2, 32, 0x08);
        assert!(is_rle_true_color(&rle));
        rle.extend_from_slice(&[
            0x81, 1, 2, 3, 4, // run of 2
            0x01, 5, 6, 7, 8, 9, 10, 11, 12, // raw of 2
        ]);
        let img = decode(&rle).expect("bottom-left RLE 32-bit");
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(
            img.rgba,
            vec![
                3, 2, 1, 4, 3, 2, 1, 4, // file row 0 stays row 0
                7, 6, 5, 8, 11, 10, 9, 12, // file row 1 stays row 1
            ]
        );

        let mut rle24 = tga_header(10, 2, 1, 24, 0x00);
        rle24.extend_from_slice(&[
            0x80, 10, 20, 30, // run of 1
            0x00, 40, 50, 60, // raw of 1
        ]);
        let img24 = decode(&rle24).expect("RLE 24-bit");
        assert_eq!(img24.rgba, vec![30, 20, 10, 0xff, 60, 50, 40, 0xff]);
    }

    #[test]
    fn rejects_unsupported_truncated_and_overflowing_inputs() {
        assert!(decode(b"").is_none());
        assert!(decode(&[0u8; 17]).is_none());
        assert!(decode(&tga_header(2, 0, 4, 32, 0)).is_none());
        assert!(decode(&tga_header(2, 4, 0, 32, 0)).is_none());

        let mut grey = tga_header(3, 1, 1, 8, 0);
        grey.push(0xff);
        assert!(decode(&grey).is_none());
        let mut bpp16 = tga_header(2, 1, 1, 16, 0);
        bpp16.extend_from_slice(&[0, 0]);
        assert!(decode(&bpp16).is_none());

        // RLE with non-zero idLength fails IsRLETrueColor (0x0084C010) and therefore GetFormatInfo (0x0084C490).
        let mut bad_rle = tga_header(10, 1, 1, 32, 0);
        bad_rle[0] = 1;
        bad_rle.extend_from_slice(&[0, 0x00, 1, 2, 3, 4]);
        assert!(!is_rle_true_color(&bad_rle));
        assert!(decode(&bad_rle).is_none());

        let mut trunc = tga_header(2, 2, 2, 32, 0);
        trunc.extend_from_slice(&[0; 12]);
        assert!(decode(&trunc).is_none());

        let mut overflow = tga_header(10, 1, 1, 32, 0);
        overflow.extend_from_slice(&[0x81, 1, 2, 3, 4]);
        assert!(decode(&overflow).is_none());
    }
}
