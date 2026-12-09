//! Upgrade unsmoothed SWF bitmap fills (`0x42`/`0x43`) to bilinear-smoothed fills (`0x40`/`0x41`).
//!
//! Many of Dragon Age's original `.gfx` shapes mark bitmap fills as unsmoothed (nearest-neighbor), which looked
//! pixel-aligned at 1:1 scale in 2009 but produces uneven pixel doubling when UI scaling renders a movie above `1.0×`.
//! Upgrading only `DefineShape` tags that contain unsmoothed bitmap fills leaves all bytecode, fonts, sprites, and
//! other tags untouched byte-for-byte while giving scaled raster UI art smooth bilinear filtering.

use flate2::read::ZlibDecoder;
use ruffle_core::swf::{self, Compression, FillStyle, Fixed8, Header, Rectangle, Shape, ShapeRecord, Tag};
use std::io::Read;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn smooth_fill_styles(styles: &mut [FillStyle]) -> bool {
    let mut changed = false;
    for style in styles {
        if let FillStyle::Bitmap { is_smoothed, .. } = style
            && !*is_smoothed
        {
            *is_smoothed = true;
            changed = true;
        }
    }
    changed
}

fn smooth_shape(shape: &mut Shape) -> bool {
    let mut changed = smooth_fill_styles(&mut shape.styles.fill_styles);
    for record in &mut shape.shape {
        if let ShapeRecord::StyleChange(change) = record
            && let Some(styles) = change.new_styles.as_mut()
        {
            changed |= smooth_fill_styles(&mut styles.fill_styles);
        }
    }
    changed
}

fn serialize_define_shape_tag(version: u8, shape: Shape) -> Option<Vec<u8>> {
    let header = Header {
        compression: Compression::None,
        version,
        stage_size: Rectangle::default(),
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let mut swf_bytes = Vec::new();
    swf::write_swf(&header, &[Tag::DefineShape(Box::new(shape))], &mut swf_bytes).ok()?;
    let nbits = (*swf_bytes.get(8)? >> 3) as usize;
    let body_start = 8 + (5 + 4 * nbits).div_ceil(8) + 4;
    // Strip the 2-byte End tag (`0x00 0x00`) written by `write_swf`.
    let tag_end = swf_bytes.len().checked_sub(2)?;
    (body_start < tag_end).then(|| swf_bytes[body_start..tag_end].to_vec())
}

/// Returns a copy of `swf` (uncompressed `FWS`) with every unsmoothed bitmap fill inside `DefineShape` 1–4 upgraded to
/// bilinear smoothing. Non-shape tags and shapes without unsmoothed bitmap fills are preserved verbatim.
pub fn smooth_bitmap_fills(swf: &[u8]) -> Vec<u8> {
    let Some(sig) = swf.get(..3) else {
        return swf.to_vec();
    };
    let Some(&version) = swf.get(3) else {
        return swf.to_vec();
    };
    let body = match sig {
        b"CWS" | b"CFX" => {
            let mut inflated = Vec::new();
            let Some(rest) = swf.get(8..) else {
                return swf.to_vec();
            };
            if ZlibDecoder::new(rest).read_to_end(&mut inflated).is_err() {
                return swf.to_vec();
            }
            inflated
        }
        b"FWS" | b"GFX" => match swf.get(8..) {
            Some(rest) => rest.to_vec(),
            None => return swf.to_vec(),
        },
        _ => return swf.to_vec(),
    };
    let Some(&first) = body.first() else {
        return swf.to_vec();
    };
    let rect_len = (5 + 4 * usize::from(first >> 3)).div_ceil(8);
    let header_end = rect_len + 4;
    if header_end > body.len() {
        return swf.to_vec();
    }

    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&[b'F', b'W', b'S', version, 0, 0, 0, 0]);
    out.extend_from_slice(&body[..header_end]);

    let mut at = header_end;
    let mut any_changed = false;
    while at + 2 <= body.len() {
        let Some(head) = u16_at(&body, at) else {
            return swf.to_vec();
        };
        let (code, short) = (head >> 6, usize::from(head & 63));
        let (len, hlen) = if short == 63 {
            let Some(long_len) = u32_at(&body, at + 2) else {
                return swf.to_vec();
            };
            (long_len as usize, 6)
        } else {
            (short, 2)
        };
        let Some(tag_end) = at.checked_add(hlen).and_then(|s| s.checked_add(len)) else {
            return swf.to_vec();
        };
        if tag_end > body.len() {
            return swf.to_vec();
        }
        let payload = &body[at + hlen..tag_end];
        let shape_version = match code {
            2 => Some(1),
            22 => Some(2),
            32 => Some(3),
            83 => Some(4),
            _ => None,
        };
        if let Some(sv) = shape_version
            && let Ok(mut shape) = swf::read::Reader::new(payload, version).read_define_shape(sv)
            && smooth_shape(&mut shape)
            && let Some(rewritten) = serialize_define_shape_tag(version, shape)
        {
            out.extend_from_slice(&rewritten);
            any_changed = true;
        } else {
            out.extend_from_slice(&body[at..tag_end]);
        }
        at = tag_end;
        if code == 0 {
            break;
        }
    }

    if !any_changed && sig == b"FWS" {
        return swf.to_vec();
    }
    let total = out.len() as u32;
    out[4..8].copy_from_slice(&total.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruffle_core::swf::{Matrix, ShapeStyles, Twips};

    fn swf_with_bitmap_shape(is_smoothed: bool) -> Vec<u8> {
        let shape = Shape {
            version: 3,
            id: 42,
            shape_bounds: Rectangle {
                x_min: Twips::ZERO,
                x_max: Twips::from_pixels(32.0),
                y_min: Twips::ZERO,
                y_max: Twips::from_pixels(32.0),
            },
            edge_bounds: Rectangle::default(),
            flags: swf::ShapeFlag::empty(),
            styles: ShapeStyles {
                fill_styles: vec![FillStyle::Bitmap {
                    id: 7,
                    matrix: Matrix::IDENTITY,
                    is_smoothed,
                    is_repeating: false,
                }],
                line_styles: Vec::new(),
            },
            shape: Vec::new(),
        };
        let header = Header {
            compression: Compression::None,
            version: 8,
            stage_size: Rectangle {
                x_min: Twips::ZERO,
                x_max: Twips::from_pixels(1024.0),
                y_min: Twips::ZERO,
                y_max: Twips::from_pixels(768.0),
            },
            frame_rate: Fixed8::from_f32(30.0),
            num_frames: 1,
        };
        let mut bytes = Vec::new();
        swf::write_swf(
            &header,
            &[Tag::DefineShape(Box::new(shape)), Tag::ShowFrame],
            &mut bytes,
        )
        .unwrap();
        bytes
    }

    #[test]
    fn upgrades_unsmoothed_bitmap_fills_to_smoothed() {
        let raw = swf_with_bitmap_shape(false);
        let smoothed = smooth_bitmap_fills(&raw);
        let buf = swf::decompress_swf(&smoothed[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        let shape = parsed
            .tags
            .iter()
            .find_map(|tag| match tag {
                Tag::DefineShape(s) => Some(s),
                _ => None,
            })
            .expect("DefineShape preserved");
        assert_eq!(shape.id, 42);
        assert!(matches!(
            shape.styles.fill_styles.as_slice(),
            [FillStyle::Bitmap {
                id: 7,
                is_smoothed: true,
                is_repeating: false,
                ..
            }]
        ));
    }

    #[test]
    fn leaves_already_smoothed_fws_unchanged() {
        let raw = swf_with_bitmap_shape(true);
        assert_eq!(smooth_bitmap_fills(&raw), raw);
    }
}
