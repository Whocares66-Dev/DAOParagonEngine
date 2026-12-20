//! Save screenshots (`screen.dds`).

use bevy::prelude::*;

/// Save thumbnail dimensions: 2x vanilla `D3DSwapChain::SaveToFile` `mode == 1` (`0x00879750`), which center-crops
/// the backbuffer to `436:256` (matching `saveload.gfx`'s `Screenshot_mc`) and rounds up to power-of-two `512x256`.
pub(crate) const SAVE_THUMBNAIL_WIDTH: u32 = 1024;
pub(crate) const SAVE_THUMBNAIL_HEIGHT: u32 = 512;

/// The world's picture without the interface, put into `into` when it comes (a save's, saving.rs:
/// [`crate::ui::picture`]).
pub fn shot_into(world: &World, into: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>) {
    if let Some(picture) = world.get_resource::<crate::ui::picture::Picture>() {
        picture.ask(into);
    }
}

/// Encodes row-padded RGBA8 pixels into an uncompressed 32-bit BGRA DDS with opaque alpha.
pub(crate) fn dds_from_rgba_rows(width: u32, height: u32, row_bytes: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    let pixel_row = w.checked_mul(4)?;
    if w == 0 || h == 0 || row_bytes < pixel_row {
        return None;
    }
    let min_src = row_bytes.checked_mul(h - 1)?.checked_add(pixel_row)?;
    if rgba.len() < min_src {
        return None;
    }
    let mut out = Vec::with_capacity(128 + pixel_row.checked_mul(h)?);
    out.extend_from_slice(b"DDS ");
    let mut header = [0u32; 31];
    header[0] = 124;
    header[1] = 0x1007 | 0x8;
    header[2] = height;
    header[3] = width;
    header[4] = pixel_row as u32;
    // The pixel format (offset 76): 32 bits, red 0x00FF0000, green 0xFF00, blue 0xFF, alpha 0xFF000000.
    header[18] = 32;
    header[19] = 0x41;
    header[21] = 32;
    header[22] = 0x00FF_0000;
    header[23] = 0x0000_FF00;
    header[24] = 0x0000_00FF;
    header[25] = 0xFF00_0000;
    header[26] = 0x1000;
    for v in header {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in 0..h {
        let from = y * row_bytes;
        let row = &rgba[from..from + pixel_row];
        for px in row.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_padded_rgba_rows_as_opaque_bgra_dds() {
        // 2x2 RGBA8 with 16-byte row stride (8 bytes of trailing row padding).
        let mut rows = vec![0xAAu8; 32];
        rows[0..8].copy_from_slice(&[10, 20, 30, 0, 40, 50, 60, 128]);
        rows[16..24].copy_from_slice(&[70, 80, 90, 255, 100, 110, 120, 1]);

        let dds = dds_from_rgba_rows(2, 2, 16, &rows).expect("valid DDS");
        assert_eq!(&dds[..4], b"DDS ");
        assert_eq!(u32::from_le_bytes(dds[12..16].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(dds[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(dds[20..24].try_into().unwrap()), 8);
        assert_eq!(
            &dds[128..],
            &[
                30, 20, 10, 255, 60, 50, 40, 255, // row 0
                90, 80, 70, 255, 120, 110, 100, 255, // row 1
            ]
        );
        assert!(dds_from_rgba_rows(0, 2, 8, &rows).is_none());
        assert!(dds_from_rgba_rows(2, 2, 4, &rows).is_none());
        assert!(dds_from_rgba_rows(2, 2, 16, &rows[..20]).is_none());
    }
}
