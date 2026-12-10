//! Save screenshots (`screen.dds`).

use bevy::prelude::*;
pub use paragon_data::save::catalog::write_picture_to;

/// The world's picture without the interface, put into `into` when it comes (a save's, saving.rs:
/// [`crate::ui::picture`]).
pub fn shot_into(world: &World, into: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>) {
    if let Some(picture) = world.get_resource::<crate::ui::picture::Picture>() {
        picture.ask(into);
    }
}

/// An uncompressed 32-bit DDS of a picture, 320 wide (the size the screens show it at is about that).
pub(crate) fn dds_of(image: &Image) -> Option<Vec<u8>> {
    let rgba = image.clone().try_into_dynamic().ok()?.to_rgba8();
    let (sw, sh) = (rgba.width() as usize, rgba.height() as usize);
    if sw == 0 || sh == 0 {
        return None;
    }
    let (w, h) = (320usize, (320 * sh / sw).max(1));
    let src = rgba.as_raw();
    let mut out = Vec::with_capacity(128 + w * h * 4);
    out.extend_from_slice(b"DDS ");
    let mut header = [0u32; 31];
    header[0] = 124;
    header[1] = 0x1007 | 0x8;
    header[2] = h as u32;
    header[3] = w as u32;
    header[4] = (w * 4) as u32;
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
        for x in 0..w {
            let o = ((y * sh / h) * sw + x * sw / w) * 4;
            out.extend_from_slice(&[src[o + 2], src[o + 1], src[o], 255]);
        }
    }
    Some(out)
}
