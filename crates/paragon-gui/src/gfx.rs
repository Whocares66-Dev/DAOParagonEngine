//! A Scaleform `.gfx` movie made into a plain `.swf` a Flash player takes (issue #19).
//!
//! The game's movies are Flash 8 (ActionScript 2) in Scaleform's wrapping: the signature is `GFX` or `CFX` (zlib) for
//! `FWS` or `CWS`, and the tags past 1000 are Scaleform's own. The ones the game's movies carry are `1000`
//! (ExporterInfo) and `1001` (DefineExternalImage: a picture left out of the movie, named by file, which the engine
//! gives from its texture atlases). Here the external image becomes a `DefineBitsLossless2` of the same character id,
//! so the shapes that fill with it need no change, and the exporter's tags go.

use std::io::{Read, Write};

/// A picture in 8-bit RGBA, not premultiplied.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A movie's stage size in pixels, from its header's frame rectangle (twips), of a `GFX`, `CFX` or SWF.
pub fn stage_size(movie: &[u8]) -> Option<(u32, u32)> {
    let body = match movie.get(..3)? {
        b"CFX" | b"CWS" => {
            let mut out = Vec::new();
            // Only the first bytes are needed, but a zlib stream is read to its end or the buffer's.
            flate2::read::ZlibDecoder::new(movie.get(8..)?)
                .take(32)
                .read_to_end(&mut out)
                .ok()?;
            out
        }
        _ => movie.get(8..40.min(movie.len()))?.to_vec(),
    };
    let nbits = (*body.first()? >> 3) as usize;
    let mut bits = Vec::new();
    for byte in body.iter().take((5 + 4 * nbits).div_ceil(8)) {
        for i in (0..8).rev() {
            bits.push((byte >> i) & 1);
        }
    }
    let field = |n: usize| {
        bits.get(5 + n * nbits..5 + (n + 1) * nbits)
            .map(|b| b.iter().fold(0i64, |a, x| a * 2 + i64::from(*x)))
    };
    let (xmin, xmax, ymin, ymax) = (field(0)?, field(1)?, field(2)?, field(3)?);
    Some((((xmax - xmin) / 20) as u32, ((ymax - ymin) / 20) as u32))
}

impl Image {
    /// The picture scaled to `width` by `height` (bilinear).
    pub fn scaled(&self, width: u32, height: u32) -> Self {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        let (sw, sh) = (self.width.max(1) as f32, self.height.max(1) as f32);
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

    /// The picture as a PNG (8-bit RGBA), for a player that loads pictures by their bytes (`img://`).
    pub fn png(&self) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(&kind);
            crc.update(data);
            out.extend_from_slice(&kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&crc.sum().to_be_bytes());
        }
        let mut raw = Vec::with_capacity(self.rgba.len() + self.height as usize);
        for row in self.rgba.chunks((self.width * 4) as usize) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&raw).expect("memory");
        let mut head = Vec::new();
        head.extend_from_slice(&self.width.to_be_bytes());
        head.extend_from_slice(&self.height.to_be_bytes());
        head.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        chunk(&mut out, *b"IHDR", &head);
        chunk(&mut out, *b"IDAT", &z.finish().expect("memory"));
        chunk(&mut out, *b"IEND", &[]);
        out
    }
}

/// What a movie's header says and what was made of it.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub signature: String,
    pub version: u8,
    pub tags: usize,
    /// External images the movie names, and how many were given a picture.
    pub external: usize,
    pub resolved: usize,
    pub missing: Vec<String>,
    /// Scaleform tags dropped (code, count).
    pub dropped: Vec<(u16, usize)>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Makes `gfx` a `.swf` (uncompressed `FWS`). `image` is asked each external image's file name (`MainMenu_I1C.dds`).
pub fn to_swf(gfx: &[u8], image: &mut dyn FnMut(&str) -> Option<Image>) -> Result<(Vec<u8>, Report), String> {
    let (header, payload) = gfx.split_at_checked(8).ok_or("short movie header")?;
    let sig = &header[..3];
    let version = header[3];
    let body = match sig {
        b"CFX" | b"CWS" => {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(payload)
                .read_to_end(&mut out)
                .map_err(|e| format!("inflate: {e}"))?;
            out
        }
        b"GFX" | b"FWS" => payload.to_vec(),
        _ => return Err(format!("not a movie: {:?}", String::from_utf8_lossy(sig))),
    };
    let mut report = Report {
        signature: String::from_utf8_lossy(sig).into_owned(),
        version,
        ..Report::default()
    };
    // The frame rectangle, then the frame rate (u16) and the frame count (u16).
    let nbits = (*body.first().ok_or("missing frame rectangle")? >> 3) as usize;
    let rect = (5 + 4 * nbits).div_ceil(8);
    if body.len() < rect {
        return Err("cut frame rectangle".into());
    }
    let mut at = rect + 4;
    let mut out = body.get(..at).ok_or("cut frame rate or count")?.to_vec();
    if body.len() + header.len() < u32_at(header, 4).unwrap() as usize {
        return Err("cut movie body".into());
    }
    while at < body.len() {
        let tag = &body[at..];
        let head = u16_at(tag, 0).ok_or("cut tag")?;
        let (code, short) = (head >> 6, (head & 63) as usize);
        let (len, hlen) = if short == 63 {
            (u32_at(tag, 2).ok_or("cut tag")? as usize, 6)
        } else {
            (short, 2)
        };
        let data = tag
            .get(hlen..)
            .and_then(|payload| payload.get(..len))
            .ok_or("cut tag")?;
        report.tags += 1;
        match code {
            1001 => {
                report.external += 1;
                // id, format, width, height (u16 each), the export name (u8 length), the file name (u8 length).
                let id = u16_at(data, 0).ok_or("short 1001")?;
                let mut p = 8;
                let export = *data.get(p).ok_or("short 1001")? as usize;
                let export_name = data.get(p + 1..p + 1 + export).ok_or("short 1001")?.to_vec();
                p += 1 + export;
                let name_len = *data.get(p).ok_or("short 1001")? as usize;
                let name = String::from_utf8_lossy(data.get(p + 1..p + 1 + name_len).ok_or("short 1001")?).into_owned();
                // The size the tag gives the picture is the size the movie's shapes are laid out for; a picture cut
                // from an atlas that is smaller (the atlas was made at a lower quality) is stretched to it, as the
                // engine's texture is.
                let tag_size = (
                    u32::from(u16_at(data, 4).unwrap_or(0)),
                    u32::from(u16_at(data, 6).unwrap_or(0)),
                );
                match image(&name).map(|img| match tag_size {
                    (w, h) if w > 0 && h > 0 && (w, h) != (img.width, img.height) => img.scaled(w, h),
                    _ => img,
                }) {
                    Some(img) => {
                        report.resolved += 1;
                        push_lossless2(&mut out, id, &img);
                        // The name the movies call it by (a text field's `<img src='tooltip_linebreak'/>`): exported.
                        if !export_name.is_empty() {
                            let mut tag = Vec::with_capacity(export_name.len() + 5);
                            tag.extend_from_slice(&1u16.to_le_bytes());
                            tag.extend_from_slice(&id.to_le_bytes());
                            tag.extend_from_slice(&export_name);
                            tag.push(0);
                            push_tag(&mut out, 56, &tag);
                        }
                    }
                    None => report.missing.push(name),
                }
            }
            1000..=1100 => match report.dropped.iter_mut().find(|(c, _)| *c == code) {
                Some((_, n)) => *n += 1,
                None => report.dropped.push((code, 1)),
            },
            _ => out.extend_from_slice(&tag[..hlen + len]),
        }
        at += hlen + len;
        if code == 0 {
            break;
        }
    }
    let mut swf = Vec::with_capacity(out.len() + 8);
    swf.extend_from_slice(b"FWS");
    swf.push(version.max(8));
    swf.extend_from_slice(&((out.len() + 8) as u32).to_le_bytes());
    swf.extend_from_slice(&out);
    Ok((swf, report))
}

fn push_tag(out: &mut Vec<u8>, code: u16, data: &[u8]) {
    if data.len() < 63 {
        out.extend_from_slice(&((code << 6) | data.len() as u16).to_le_bytes());
    } else {
        out.extend_from_slice(&((code << 6) | 63).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    }
    out.extend_from_slice(data);
}

/// DefineBitsLossless2: 32-bit ARGB, premultiplied, zlib.
fn push_lossless2(out: &mut Vec<u8>, id: u16, img: &Image) {
    let mut argb = Vec::with_capacity(img.rgba.len());
    for p in img.rgba.as_chunks::<4>().0 {
        let a = p[3] as u32;
        let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        argb.extend_from_slice(&[p[3], m(p[0]), m(p[1]), m(p[2])]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(&argb).expect("memory");
    let mut data = Vec::new();
    data.extend_from_slice(&id.to_le_bytes());
    data.push(5);
    data.extend_from_slice(&(img.width as u16).to_le_bytes());
    data.extend_from_slice(&(img.height as u16).to_le_bytes());
    data.extend_from_slice(&z.finish().expect("memory"));
    push_tag(out, 36, &data);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A movie of the shape the game's are: CFX, a frame rectangle, ExporterInfo, one external image, ShowFrame, End.
    fn movie() -> Vec<u8> {
        let mut body = vec![0x78, 0x00, 0x05, 0x5F, 0x00, 0x00, 0x0F, 0xA0, 0x00]; // a frame rectangle (nbits 15), 0
        body.extend_from_slice(&[0, 0x0C, 1, 0]); // frame rate, frame count
        let mut info = Vec::new();
        push_tag(&mut info, 1000, &[0x14, 2, 0, 0, 0, 0, 14, 0, 0, 0]);
        let mut ext = vec![7, 0, 14, 0, 2, 0, 1, 0, 0, 5];
        ext.extend_from_slice(b"a.dds");
        push_tag(&mut info, 1001, &ext);
        push_tag(&mut info, 1, &[]);
        push_tag(&mut info, 0, &[]);
        body.extend_from_slice(&info);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&body).unwrap();
        let mut gfx = b"CFX\x08".to_vec();
        gfx.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        gfx.extend_from_slice(&z.finish().unwrap());
        gfx
    }

    #[test]
    fn short_headers_return_errors() {
        for header in [b"GFX\x08\0\0\0\0", b"CFX\x08\0\0\0\0"] {
            for len in 0..header.len() {
                assert_eq!(to_swf(&header[..len], &mut |_| None).unwrap_err(), "short movie header");
            }
        }
    }

    #[test]
    fn truncated_compressed_bodies_return_errors() {
        let gfx = movie();
        for len in 8..gfx.len() {
            assert!(to_swf(&gfx[..len], &mut |_| None).unwrap_err().starts_with("inflate:"));
        }
    }

    #[test]
    fn truncated_uncompressed_body_returns_an_error_even_at_a_tag_boundary() {
        let gfx = movie();
        let mut raw = b"GFX".to_vec();
        raw.extend_from_slice(&gfx[3..8]);
        flate2::read::ZlibDecoder::new(&gfx[8..]).read_to_end(&mut raw).unwrap();
        to_swf(&raw, &mut |_| None).unwrap();
        raw.truncate(raw.len() - 2); // End tag
        assert_eq!(to_swf(&raw, &mut |_| None).unwrap_err(), "cut movie body");
    }

    #[test]
    fn truncated_frame_rectangle_and_fields_return_errors() {
        let header = b"GFX\x08\x15\0\0\0";
        let mut gfx = header.to_vec();
        gfx.extend_from_slice(&[0x78, 0]); // A rectangle needing nine bytes.
        assert_eq!(to_swf(&gfx, &mut |_| None).unwrap_err(), "cut frame rectangle");
        gfx.resize(header.len() + 9, 0);
        assert_eq!(to_swf(&gfx, &mut |_| None).unwrap_err(), "cut frame rate or count");
    }

    #[test]
    fn external_image_becomes_a_bitmap_of_the_same_id() {
        let image = Image {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 128],
        };
        let (swf, report) = to_swf(&movie(), &mut |name| (name == "a.dds").then(|| image.clone())).unwrap();
        assert_eq!((report.external, report.resolved), (1, 1));
        assert_eq!(report.dropped, vec![(1000, 1)]);
        assert_eq!(&swf[..3], b"FWS");
        assert_eq!(u32::from_le_bytes(swf[4..8].try_into().unwrap()) as usize, swf.len());
        // DefineBitsLossless2 (36) with id 7, format 5, 2 by 1, then ShowFrame and End.
        let head = u16::from_le_bytes([swf[21], swf[22]]);
        assert_eq!(head >> 6, 36);
        assert_eq!(&swf[23..30], &[7, 0, 5, 2, 0, 1, 0]);
        let end = &swf[swf.len() - 4..];
        assert_eq!(end, &[0x40, 0, 0, 0]);
    }

    #[test]
    fn a_missing_picture_is_named() {
        let (_, report) = to_swf(&movie(), &mut |_| None).unwrap();
        assert_eq!(report.missing, vec!["a.dds".to_owned()]);
    }
}
