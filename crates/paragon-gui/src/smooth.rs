//! Upgrade unsmoothed SWF bitmap fills (`0x42`/`0x43`) to bilinear-smoothed fills (`0x40`/`0x41`).
//!
//! Many of Dragon Age's original `.gfx` shapes mark bitmap fills as unsmoothed (nearest-neighbor), which looked
//! pixel-aligned at 1:1 scale in 2009 but produces uneven pixel doubling when UI scaling renders a movie above `1.0×`.
//! Upgrading only `DefineShape` tags that contain unsmoothed bitmap fills leaves all bytecode, fonts, sprites, and
//! other tags untouched byte-for-byte while giving scaled raster UI art smooth bilinear filtering.

use crate::gfx;
use ruffle_core::swf::{
    self, BitmapFormat, Compression, DefineBitsLossless, FillStyle, Fixed8, Fixed16, Header, Matrix, PlaceObject,
    PlaceObjectAction, Point, PointDelta, Rectangle, Shape, ShapeFlag, ShapeRecord, ShapeStyles, StyleChangeData, Tag,
    Twips,
};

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

/// GFx's gradient images: every gradient fill a `DefineShape` reads takes the movie's next gradient id, from 0, in the
/// order the shape reads its styles, a styles block's fills then its lines' fills (`GFxFillStyle::Read`, its
/// `GetNextGradientId` call; `GFx_ReadFillStyles` 0x009493F0-on and `GFx_ReadLineStyles` 0x009495E0), and with the
/// exporter's flag set it draws the external image of that id (tag 1003) in place of its ramp
/// (`GFxFillStyle::GetFillTexture` 0x009D0350): a linear gradient's square, -16384 to 16384 in its space, over the
/// picture's texels 0 to 256 across (`AppendScaling(1/128)`, `AppendTranslation(128, 0)`), a radial's over texels 1 to
/// side - 1 about the picture's middle (`AppendScaling((side - 2) / 32768)`, `AppendTranslation(side / 2, side / 2)`),
/// clamped at the edges and sampled linearly. Here each such fill becomes a clipped, smoothed bitmap fill of the
/// picture's character, its matrix the gradient's after the texels' map into the gradient's space. Morph shapes take no
/// gradient ids (their styles are read without one). `images` are (gradient id, character id, side).
pub fn gradient_images_as_bitmaps(swf: &[u8], images: &[(u16, u16, u16)]) -> Vec<u8> {
    let mut next_gradient = 0u16;
    rewrite_shapes(swf, |shape| {
        let mut changed = gradient_fills_as_bitmaps(&mut shape.styles, &mut next_gradient, images);
        for record in &mut shape.shape {
            if let ShapeRecord::StyleChange(change) = record
                && let Some(styles) = change.new_styles.as_mut()
            {
                changed |= gradient_fills_as_bitmaps(styles, &mut next_gradient, images);
            }
        }
        changed
    })
}

/// A styles block's gradient fills, its fills' then its lines', each taking the next gradient id, made bitmap fills
/// of their pictures where `images` has one.
fn gradient_fills_as_bitmaps(styles: &mut ShapeStyles, next: &mut u16, images: &[(u16, u16, u16)]) -> bool {
    let mut changed = false;
    for fill in &mut styles.fill_styles {
        changed |= gradient_fill_as_bitmap(fill, next, images);
    }
    for line in &mut styles.line_styles {
        let mut fill = line.fill_style().clone();
        if gradient_fill_as_bitmap(&mut fill, next, images) {
            *line = line.clone().with_fill_style(fill);
            changed = true;
        }
    }
    changed
}

fn gradient_fill_as_bitmap(fill: &mut FillStyle, next: &mut u16, images: &[(u16, u16, u16)]) -> bool {
    let (gradient, radial) = match fill {
        FillStyle::LinearGradient(gradient) => (gradient, false),
        FillStyle::RadialGradient(gradient) | FillStyle::FocalGradient { gradient, .. } => (gradient, true),
        _ => return false,
    };
    let id = *next;
    *next = next.wrapping_add(1);
    let Some(&(_, bitmap, side)) = images.iter().find(|(gradient_id, _, _)| *gradient_id == id) else {
        return false;
    };
    // The texels' map into the gradient's space, the inverse of GetFillTexture's: a scale `k` and an offset.
    let (k, offset) = if radial {
        let side = f64::from(side.max(3));
        let k = 32768.0 / (side - 2.0);
        (k, (-k * side / 2.0, -k * side / 2.0))
    } else {
        (128.0, (-16384.0, 0.0))
    };
    let m = gradient.matrix;
    let (a, b, c, d) = (m.a.to_f64(), m.b.to_f64(), m.c.to_f64(), m.d.to_f64());
    let tx = f64::from(m.tx.get()) + a * offset.0 + c * offset.1;
    let ty = f64::from(m.ty.get()) + b * offset.0 + d * offset.1;
    *fill = FillStyle::Bitmap {
        id: bitmap,
        matrix: Matrix {
            a: Fixed16::from_f64(a * k),
            b: Fixed16::from_f64(b * k),
            c: Fixed16::from_f64(c * k),
            d: Fixed16::from_f64(d * k),
            tx: Twips::new(tx.round() as i32),
            ty: Twips::new(ty.round() as i32),
        },
        is_smoothed: true,
        is_repeating: false,
    };
    true
}

/// Returns a copy of `swf` (uncompressed `FWS`) with every unsmoothed bitmap fill inside `DefineShape` 1–4 upgraded to
/// bilinear smoothing. Non-shape tags and shapes without unsmoothed bitmap fills are preserved verbatim.
pub fn smooth_bitmap_fills(swf: &[u8]) -> Vec<u8> {
    rewrite_shapes(swf, smooth_shape)
}

/// A copy of `swf` (uncompressed `FWS`) with each `DefineShape` 1–4, in the movie's order, given to `change`, and
/// written again where it changed it; every other tag, and a shape unchanged, kept byte for byte.
fn rewrite_shapes(swf: &[u8], mut change: impl FnMut(&mut Shape) -> bool) -> Vec<u8> {
    let Some((header, payload)) = swf.split_at_checked(8) else {
        return swf.to_vec();
    };
    let sig = &header[..3];
    let version = header[3];
    let Ok(body) = gfx::movie_body(sig, payload) else {
        return swf.to_vec();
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
        let Some(tag) = gfx::read_tag(&body[at..]) else {
            return swf.to_vec();
        };
        let shape_version = match tag.code {
            2 => Some(1),
            22 => Some(2),
            32 => Some(3),
            83 => Some(4),
            _ => None,
        };
        if let Some(sv) = shape_version
            && let Ok(mut shape) = swf::read::Reader::new(tag.payload, version).read_define_shape(sv)
            && change(&mut shape)
            && let Some(rewritten) = serialize_define_shape_tag(version, shape)
        {
            out.extend_from_slice(&rewritten);
            any_changed = true;
        } else {
            out.extend_from_slice(tag.raw);
        }
        at += tag.raw.len();
        if tag.code == 0 {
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

/// Wraps a hi-res RGBA [`paragon_assets::atlas::Image`] in a 1-frame Flash 8 SWF whose logical stage dimensions are
/// `stage_width × stage_height` pixels while keeping the full bitmap resolution inside a bilinear-smoothed fill.
///
/// This lets `MovieClip.loadMovie("img://...")` preserve native display resolution on HiDPI / 1440p / 4K screens
/// without changing the clip's ActionScript `_width`/`_height` or breaking masks and layouts.
pub fn image_as_swf(img: &paragon_assets::atlas::Image, stage_width: u32, stage_height: u32) -> Vec<u8> {
    if img.width == 0 || img.height == 0 {
        return Vec::new();
    }
    let (Ok(w), Ok(h)) = (u16::try_from(img.width), u16::try_from(img.height)) else {
        return if stage_width == 0 || stage_height == 0 {
            Vec::new()
        } else {
            gfx::encode_png(&img.scaled(stage_width, stage_height))
        };
    };
    if stage_width == 0 || stage_height == 0 {
        return gfx::encode_png(img);
    }
    let compressed = gfx::compressed_argb(img, flate2::Compression::none());

    let stage_w = Twips::from_pixels(f64::from(stage_width));
    let stage_h = Twips::from_pixels(f64::from(stage_height));
    let bounds = Rectangle {
        x_min: Twips::ZERO,
        x_max: stage_w,
        y_min: Twips::ZERO,
        y_max: stage_h,
    };
    let bitmap = DefineBitsLossless {
        version: 2,
        id: 1,
        format: BitmapFormat::Rgb32,
        width: w,
        height: h,
        data: compressed.as_slice(),
    };
    // SWF bitmap fill matrices map bitmap pixel coordinates into twips (20 twips per stage pixel).
    let scale_x = f64::from(stage_width) * 20.0 / f64::from(img.width);
    let scale_y = f64::from(stage_height) * 20.0 / f64::from(img.height);
    let shape = Shape {
        version: 3,
        id: 2,
        shape_bounds: bounds,
        edge_bounds: bounds,
        flags: ShapeFlag::empty(),
        styles: ShapeStyles {
            fill_styles: vec![FillStyle::Bitmap {
                id: 1,
                matrix: Matrix {
                    a: Fixed16::from_f64(scale_x),
                    d: Fixed16::from_f64(scale_y),
                    ..Matrix::IDENTITY
                },
                is_smoothed: true,
                is_repeating: false,
            }],
            line_styles: Vec::new(),
        },
        shape: vec![
            ShapeRecord::StyleChange(Box::new(StyleChangeData {
                move_to: Some(Point::new(Twips::ZERO, Twips::ZERO)),
                fill_style_0: None,
                fill_style_1: Some(1),
                line_style: None,
                new_styles: None,
            })),
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(stage_w, Twips::ZERO),
            },
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(Twips::ZERO, stage_h),
            },
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(-stage_w, Twips::ZERO),
            },
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(Twips::ZERO, -stage_h),
            },
        ],
    };
    let place = PlaceObject {
        version: 2,
        action: PlaceObjectAction::Place(2),
        depth: 1,
        matrix: None,
        color_transform: None,
        ratio: None,
        name: None,
        clip_depth: None,
        class_name: None,
        filters: None,
        background_color: None,
        blend_mode: None,
        clip_actions: None,
        has_image: false,
        is_bitmap_cached: None,
        is_visible: None,
        amf_data: None,
    };
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: bounds,
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let mut out = Vec::new();
    swf::write_swf(
        &header,
        &[
            Tag::DefineBitsLossless(bitmap),
            Tag::DefineShape(Box::new(shape)),
            Tag::PlaceObject(Box::new(place)),
            Tag::ShowFrame,
        ],
        &mut out,
    )
    .expect("in-memory SWF write");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruffle_core::swf::{Matrix, ShapeStyles, Twips};
    use std::io::Read;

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

    #[test]
    fn smoothing_stops_at_a_trailing_byte_but_rejects_a_cut_long_tag() {
        let mut movie = b"GFX\x07\xff\0\0\0\0\0\0\x01\0".to_vec();
        movie.push(63);
        assert_eq!(smooth_bitmap_fills(&movie), b"FWS\x07\x0d\0\0\0\0\0\0\x01\0");
        movie.extend_from_slice(&[0, 1, 0, 0]);
        assert_eq!(smooth_bitmap_fills(&movie), movie);
        movie.push(0);
        assert_eq!(smooth_bitmap_fills(&movie), movie);
    }

    #[test]
    fn image_as_swf_keeps_full_bitmap_resolution_at_requested_stage_size() {
        let img = paragon_assets::atlas::Image {
            width: 320,
            height: 320,
            rgba: vec![0x80; 320 * 320 * 4],
        };
        let bytes = image_as_swf(&img, 80, 80);
        let buf = swf::decompress_swf(&bytes[..]).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();
        assert_eq!(parsed.header.stage_size().x_max, Twips::from_pixels(80.0));
        assert_eq!(parsed.header.stage_size().y_max, Twips::from_pixels(80.0));
        let bitmap = parsed
            .tags
            .iter()
            .find_map(|tag| match tag {
                Tag::DefineBitsLossless(b) => Some(b),
                _ => None,
            })
            .expect("DefineBitsLossless2 present");
        assert_eq!((bitmap.width, bitmap.height), (320, 320));
        let mut argb = Vec::new();
        flate2::read::ZlibDecoder::new(bitmap.data)
            .read_to_end(&mut argb)
            .unwrap();
        assert_eq!(argb, [128, 64, 64, 64].repeat(320 * 320));
        let shape = parsed
            .tags
            .iter()
            .find_map(|tag| match tag {
                Tag::DefineShape(s) => Some(s),
                _ => None,
            })
            .expect("DefineShape present");
        match shape.styles.fill_styles.as_slice() {
            [
                FillStyle::Bitmap {
                    id: 1,
                    matrix,
                    is_smoothed: true,
                    is_repeating: false,
                },
            ] => {
                // 80 stage px * 20 twips/px / 320 bitmap px = 5.0 twips per bitmap pixel.
                assert!((matrix.a.to_f64() - 5.0).abs() < 1e-3);
                assert!((matrix.d.to_f64() - 5.0).abs() < 1e-3);
            }
            other => panic!("unexpected fill styles: {other:?}"),
        }
    }

    #[test]
    fn image_as_swf_handles_zero_dimensions_without_panicking() {
        for (width, height) in [(0, 0), (0, 16), (16, 0)] {
            let empty = paragon_assets::atlas::Image {
                width,
                height,
                rgba: Vec::new(),
            };
            assert!(image_as_swf(&empty, 16, 16).is_empty(), "{width}x{height}");
            assert!(image_as_swf(&empty, 0, 0).is_empty(), "{width}x{height} zero stage");
        }
        let img = paragon_assets::atlas::Image {
            width: 2,
            height: 2,
            rgba: vec![0xFF; 2 * 2 * 4],
        };
        assert!(!image_as_swf(&img, 0, 16).is_empty());
        assert!(!image_as_swf(&img, 16, 0).is_empty());
    }
}
