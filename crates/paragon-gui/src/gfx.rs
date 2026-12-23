//! A Scaleform `.gfx` movie made into a plain `.swf` a Flash player takes (issue #19).
//!
//! The game's movies are Flash 8 (ActionScript 2) in Scaleform's wrapping: the signature is `GFX` or `CFX` (zlib) for
//! `FWS` or `CWS`, and the tags past 1000 are Scaleform's own. The ones the game's movies carry are `1000`
//! (ExporterInfo) and `1001` (DefineExternalImage: a picture left out of the movie, named by file, which the engine
//! gives from its texture atlases). Here the external image becomes a `DefineBitsLossless2` of the same character id,
//! so the shapes that fill with it need no change, and the exporter's tags go. A gradient's external image (`1003`,
//! DefineExternalGradientImage) becomes a `DefineBitsLossless2` of its own id, which the gradient fills it stands for
//! are made to fill with (`smooth.rs`'s `gradient_images_as_bitmaps`).

use paragon_assets::atlas::Image;
use std::borrow::Cow;
use std::io::{Read, Write};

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
    let field = |n: usize| -> Option<i64> {
        if nbits == 0 {
            return Some(0);
        }
        let slice = bits.get(5 + n * nbits..5 + (n + 1) * nbits)?;
        let raw = slice.iter().fold(0i64, |a, x| a * 2 + i64::from(*x));
        if slice[0] == 1 && nbits < 64 {
            Some(raw - (1i64 << nbits))
        } else {
            Some(raw)
        }
    };
    let (xmin, xmax, ymin, ymax) = (field(0)?, field(1)?, field(2)?, field(3)?);
    let width = u32::try_from((xmax - xmin).max(0) / 20).ok()?;
    let height = u32::try_from((ymax - ymin).max(0) / 20).ok()?;
    Some((width, height))
}

/// Encodes a picture as a PNG (8-bit RGBA) with fast zlib compression, suitable for writing to disk.
pub fn encode_png(image: &Image) -> Vec<u8> {
    encode_png_with_level(image, flate2::Compression::fast())
}

/// Encodes a picture as a valid uncompressed PNG (stored deflate blocks, zero LZ77 work) for
/// low-latency in-memory `img://` handoff to Ruffle, avoiding multi-tens-of-milliseconds compression
/// + decompression overhead on large area maps and portraits.
pub fn encode_png_uncompressed(image: &Image) -> Vec<u8> {
    encode_png_with_level(image, flate2::Compression::none())
}

fn encode_png_with_level(image: &Image, compression: flate2::Compression) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(&kind);
        crc.update(data);
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }
    if image.width == 0 || image.height == 0 {
        return Vec::new();
    }
    let Some(stride) = (image.width as usize).checked_mul(4) else {
        return Vec::new();
    };
    let mut raw = Vec::with_capacity(image.rgba.len() + image.height as usize);
    for row in image.rgba.chunks(stride) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), compression);
    z.write_all(&raw).expect("memory");
    let mut head = Vec::new();
    head.extend_from_slice(&image.width.to_be_bytes());
    head.extend_from_slice(&image.height.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut out, *b"IHDR", &head);
    chunk(&mut out, *b"IDAT", &z.finish().expect("memory"));
    chunk(&mut out, *b"IEND", &[]);
    out
}

/// `GFxExporterInfo::EXF_GradientTexturesExported`: the exporter's flag (ExporterInfo, tag 1000, read by
/// `ReadExporterInfoTag`) under which a gradient fill draws its external image (`GFxFillStyle::Read`).
const EXF_GRADIENT_TEXTURES_EXPORTED: u32 = 0x02;

/// The exporter's flags of an ExporterInfo tag (`GFxExporterInfoImpl::ReadExporterInfoTag`): the tool's version (u16),
/// then, from version 0x10A, the flags (u32); none before.
fn exporter_flags(payload: &[u8]) -> u32 {
    match u16_at(payload, 0) {
        Some(version) if version >= 0x10A => u32_at(payload, 2).unwrap_or(0),
        _ => 0,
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

struct ParsedImport<'a> {
    url: &'a [u8],
    count: u16,
    entries: &'a [u8],
}

struct MergedImport {
    code: u16,
    url: Vec<u8>,
    count: u16,
    entries: Vec<u8>,
    tag_count: usize,
}

impl MergedImport {
    fn payload(&self) -> Vec<u8> {
        let extra = if self.code == 71 { 5 } else { 3 };
        let mut buf = Vec::with_capacity(self.url.len() + extra + self.entries.len());
        buf.extend_from_slice(&self.url);
        buf.push(0);
        if self.code == 71 {
            buf.extend_from_slice(&[1, 0]);
        }
        buf.extend_from_slice(&self.count.to_le_bytes());
        buf.extend_from_slice(&self.entries);
        buf
    }
}

/// Parses an SWF `ImportAssets` (57) or `ImportAssets2` (71) tag payload, validating that `count` `(u16, cstr)`
/// entries fit cleanly inside `payload`.
fn parse_import_assets(code: u16, payload: &[u8]) -> Option<ParsedImport<'_>> {
    let nul = payload.iter().position(|&b| b == 0)?;
    let url = &payload[..nul];
    let mut rest = &payload[nul + 1..];
    if code == 71 {
        rest = rest.get(2..)?;
    }
    let count = u16_at(rest, 0)?;
    let entries = &rest[2..];
    let mut pos: usize = 0;
    for _ in 0..count {
        pos = pos.checked_add(2)?;
        let end = entries.get(pos..)?.iter().position(|&b| b == 0)?;
        pos += end + 1;
    }
    (pos == entries.len()).then_some(ParsedImport { url, count, entries })
}

/// Scans `tags` for `ImportAssets` (57) / `ImportAssets2` (71) tags sharing a URL (ASCII case-insensitive) and
/// returns the coalesced tag for each URL that appears more than once, wrapped in `Option` so emission emits once at
/// the first occurrence and drops subsequent duplicates.
fn collect_duplicate_imports(tags: &[u8]) -> std::collections::HashMap<Vec<u8>, Option<MergedImport>> {
    let mut groups: std::collections::HashMap<Vec<u8>, MergedImport> = std::collections::HashMap::new();
    let mut at = 0;
    while at < tags.len() {
        let Some(tag) = read_tag(&tags[at..]) else {
            break;
        };
        if matches!(tag.code, 57 | 71)
            && let Some(parsed) = parse_import_assets(tag.code, tag.payload)
        {
            let key = parsed.url.to_ascii_lowercase();
            match groups.entry(key) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(MergedImport {
                        code: tag.code,
                        url: parsed.url.to_vec(),
                        count: parsed.count,
                        entries: parsed.entries.to_vec(),
                        tag_count: 1,
                    });
                }
                std::collections::hash_map::Entry::Occupied(mut slot) => {
                    let group = slot.get_mut();
                    if let Some(total) = group.count.checked_add(parsed.count) {
                        if tag.code == 71 {
                            group.code = 71;
                        }
                        group.count = total;
                        group.entries.extend_from_slice(parsed.entries);
                        group.tag_count += 1;
                    }
                }
            }
        }
        at += tag.raw.len();
        if tag.code == 0 {
            break;
        }
    }
    groups
        .into_iter()
        .filter_map(|(k, v)| (v.tag_count > 1).then_some((k, Some(v))))
        .collect()
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub(crate) fn movie_body<'a>(sig: &[u8], payload: &'a [u8]) -> Result<Cow<'a, [u8]>, String> {
    match sig {
        b"CFX" | b"CWS" => {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(payload)
                .read_to_end(&mut out)
                .map_err(|e| format!("inflate: {e}"))?;
            Ok(Cow::Owned(out))
        }
        b"GFX" | b"FWS" => Ok(Cow::Borrowed(payload)),
        _ => Err(format!("not a movie: {:?}", String::from_utf8_lossy(sig))),
    }
}

pub(crate) struct RawTag<'a> {
    pub code: u16,
    pub raw: &'a [u8],
    pub payload: &'a [u8],
}

pub(crate) fn read_tag(input: &[u8]) -> Option<RawTag<'_>> {
    let head = u16_at(input, 0)?;
    let (header, len) = match head & 63 {
        63 => (6usize, u32_at(input, 2)? as usize),
        short => (2, usize::from(short)),
    };
    let raw = input.get(..header.checked_add(len)?)?;
    Some(RawTag {
        code: head >> 6,
        raw,
        payload: &raw[header..],
    })
}

/// Makes `gfx` a `.swf` (uncompressed `FWS`). `image` is asked each external image's file name (`MainMenu_I1C.dds`).
pub fn to_swf(gfx: &[u8], image: &mut dyn FnMut(&str) -> Option<Image>) -> Result<(Vec<u8>, Report), String> {
    let (header, payload) = gfx.split_at_checked(8).ok_or("short movie header")?;
    let sig = &header[..3];
    let version = header[3];
    let body = movie_body(sig, payload)?;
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
    // Coalesce multiple `ImportAssets` / `ImportAssets2` tags referencing the same URL (37 vanilla DAO `.gfx` movies
    // emit separate `gfxfontlib.swf` tags for `$TitleFont` and `$BodyFont`) into one tag at the first import's slot.
    // Otherwise Ruffle loads the imported library twice and re-registers every earlier import ID with a collision.
    let mut merged_imports = collect_duplicate_imports(&body[at..]);
    // The gradient images, (the gradient's index among the movie's gradient fills, its picture's character id, its
    // side), and whether the exporter flagged them as the gradients' pictures.
    let mut gradient_images: Vec<(u16, u16, u16)> = Vec::new();
    let mut gradients_exported = false;
    // Character IDs from `DefineExternalImage2` (1001) whose backing texture was absent; strip matching
    // `ExportAssets` (56) entries so Ruffle does not log `Export asset: ... not found in library`.
    let mut missing_external_ids: Vec<u16> = Vec::new();
    let mut live_depths: std::collections::HashSet<u16> = std::collections::HashSet::new();
    if body.len() + header.len() < u32_at(header, 4).unwrap() as usize {
        return Err("cut movie body".into());
    }
    // Ruffle executes DoInitAction while preloading, before PlaceObject has
    // instantiated even the clips preceding it in the stream. The game's
    // screen classes can read those clips in static initializers. Run such
    // guarded class definitions as the first frame's actions, ahead of the
    // screen's InitMovie call. Keep registrations and other classes at preload.
    let mut first_frame = matches!(sig, b"GFX" | b"CFX");
    let mut placed = false;
    let mut first_action = None;
    let mut initializers = Vec::new();
    while at < body.len() {
        let tag = read_tag(&body[at..]).ok_or("cut tag")?;
        report.tags += 1;
        if is_orphan_place_modify(tag.code, tag.payload, &mut live_depths) {
            at += tag.raw.len();
            continue;
        }
        if first_frame {
            match tag.code {
                1 => first_frame = false,
                4 | 26 | 70 => placed = true,
                12 if first_action.is_none() => first_action = Some(out.len()),
                59 if placed
                    && let Some(actions) = tag.payload.get(2..)
                    && crate::patch::class_reads_timeline(actions) =>
                {
                    first_action.get_or_insert(out.len());
                    push_tag(&mut initializers, 12, actions);
                    at += tag.raw.len();
                    continue;
                }
                _ => {}
            }
        }
        if tag.code == 1000 {
            gradients_exported = exporter_flags(tag.payload) & EXF_GRADIENT_TEXTURES_EXPORTED != 0;
        }
        match tag.code {
            // `GFx_DefineExternalGradientImageLoader` (0x00911290): the gradient's index (u16), the picture's format
            // (u16) and side (u16), the file name (u8 length); the picture is made the gradient's image resource at
            // that side (`GFx_CreateImageFileResource` with the side as both sizes). Here a `DefineBitsLossless2` of a
            // character id of its own, the ids from the top of the range down (a movie's own run up from 1).
            1003 => {
                let data = tag.payload;
                report.external += 1;
                let gradient = u16_at(data, 0).ok_or("short 1003")?;
                let side = u16_at(data, 4).ok_or("short 1003")?;
                let name_len = *data.get(6).ok_or("short 1003")? as usize;
                let name = String::from_utf8_lossy(data.get(7..7 + name_len).ok_or("short 1003")?).into_owned();
                match image(&name) {
                    Some(img) => {
                        report.resolved += 1;
                        let size = u32::from(side);
                        let img = if size > 0 && (img.width, img.height) != (size, size) {
                            img.scaled(size, size)
                        } else {
                            img
                        };
                        let id = u16::MAX - gradient_images.len() as u16;
                        push_lossless2(&mut out, id, &img);
                        gradient_images.push((gradient, id, side));
                    }
                    None => report.missing.push(name),
                }
            }
            1001 => {
                let data = tag.payload;
                report.external += 1;
                // id, format, width, height (u16 each), the export name (u8 length), the file name (u8 length).
                let id = u16_at(data, 0).ok_or("short 1001")?;
                let mut p = 8;
                let export = *data.get(p).ok_or("short 1001")? as usize;
                let export_name = data.get(p + 1..p + 1 + export).ok_or("short 1001")?;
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
                if let Some(img) = image(&name).map(|img| match tag_size {
                    (w, h) if w > 0 && h > 0 && (w, h) != (img.width, img.height) => img.scaled(w, h),
                    _ => img,
                }) {
                    report.resolved += 1;
                    push_lossless2(&mut out, id, &img);
                    // The name the movies call it by (a text field's `<img src='tooltip_linebreak'/>`): exported.
                    if !export_name.is_empty() {
                        let mut tag = Vec::with_capacity(export_name.len() + 5);
                        tag.extend_from_slice(&1u16.to_le_bytes());
                        tag.extend_from_slice(&id.to_le_bytes());
                        tag.extend_from_slice(export_name);
                        tag.push(0);
                        push_tag(&mut out, 56, &tag);
                    }
                } else {
                    report.missing.push(name);
                    missing_external_ids.push(id);
                }
            }
            56 if !missing_external_ids.is_empty() => {
                if let Some(filtered) = filter_export_assets(tag.payload, &missing_external_ids) {
                    if !filtered.is_empty() {
                        push_tag(&mut out, 56, &filtered);
                    }
                } else {
                    out.extend_from_slice(tag.raw);
                }
            }
            48 | 75 => {
                if let Some(trimmed) = trim_empty_font_trailing_data(tag.payload) {
                    push_tag(&mut out, tag.code, trimmed);
                } else {
                    out.extend_from_slice(tag.raw);
                }
            }
            57 | 71 if !merged_imports.is_empty() => {
                if let Some(parsed) = parse_import_assets(tag.code, tag.payload) {
                    let key = parsed.url.to_ascii_lowercase();
                    if let Some(slot) = merged_imports.get_mut(&key) {
                        if let Some(merged) = slot.take() {
                            push_tag(&mut out, merged.code, &merged.payload());
                        }
                    } else {
                        out.extend_from_slice(tag.raw);
                    }
                } else {
                    out.extend_from_slice(tag.raw);
                }
            }
            code @ 1000..=1100 => match report.dropped.iter_mut().find(|(c, _)| *c == code) {
                Some((_, n)) => *n += 1,
                None => report.dropped.push((code, 1)),
            },
            _ => out.extend_from_slice(tag.raw),
        }
        at += tag.raw.len();
        if tag.code == 0 {
            break;
        }
    }
    if let Some(offset) = first_action
        && !initializers.is_empty()
    {
        out.splice(offset..offset, initializers);
    }
    let mut swf = Vec::with_capacity(out.len() + 8);
    swf.extend_from_slice(b"FWS");
    swf.push(version.max(8));
    swf.extend_from_slice(&((out.len() + 8) as u32).to_le_bytes());
    swf.extend_from_slice(&out);
    // The shapes' gradient fills drawn with their pictures; the shapes are read with Ruffle's SWF reader, so a build
    // with no player draws no movie and has no need of it.
    #[cfg(feature = "ruffle")]
    if gradients_exported && !gradient_images.is_empty() {
        swf = crate::smooth::gradient_images_as_bitmaps(&swf, &gradient_images);
    }
    #[cfg(not(feature = "ruffle"))]
    let _ = gradients_exported;
    Ok((swf, report))
}

/// Filters an SWF `ExportAssets` (tag 56) payload, dropping entries whose character ID is in `drop_ids`.
/// Returns `Some(empty)` if all entries were dropped, `Some(new_payload)` if kept entries remain, or `None`
/// if `payload` is malformed so the caller can preserve the original tag bytes untouched.
fn filter_export_assets(payload: &[u8], drop_ids: &[u16]) -> Option<Vec<u8>> {
    let count = u16_at(payload, 0)?;
    let mut pos: usize = 2;
    let mut kept_count: u16 = 0;
    let mut entries = Vec::with_capacity(payload.len());
    for _ in 0..count {
        let id = u16_at(payload, pos)?;
        pos += 2;
        let end = payload.get(pos..)?.iter().position(|&b| b == 0)?;
        let name = &payload[pos..pos + end + 1];
        pos += end + 1;
        if !drop_ids.contains(&id) {
            kept_count += 1;
            entries.extend_from_slice(&id.to_le_bytes());
            entries.extend_from_slice(name);
        }
    }
    if pos != payload.len() {
        return None;
    }
    if kept_count == 0 {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(2 + entries.len());
    out.extend_from_slice(&kept_count.to_le_bytes());
    out.extend_from_slice(&entries);
    Some(out)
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
pub(crate) fn compressed_argb(img: &Image, compression: flate2::Compression) -> Vec<u8> {
    let mut argb = Vec::with_capacity(img.rgba.len());
    for p in img.rgba.as_chunks::<4>().0 {
        let a = p[3] as u32;
        let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        argb.extend_from_slice(&[p[3], m(p[0]), m(p[1]), m(p[2])]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), compression);
    z.write_all(&argb).expect("memory");
    z.finish().expect("memory")
}

fn push_lossless2(out: &mut Vec<u8>, id: u16, img: &Image) {
    let mut data = Vec::new();
    data.extend_from_slice(&id.to_le_bytes());
    data.push(5);
    data.extend_from_slice(&(img.width as u16).to_le_bytes());
    data.extend_from_slice(&(img.height as u16).to_le_bytes());
    // Stored zlib blocks avoid both CPU compression during GFx->SWF conversion and main-thread
    // decompression of every embedded atlas bitmap each time a cached movie is opened in Ruffle.
    data.extend_from_slice(&compressed_argb(img, flate2::Compression::none()));
    push_tag(out, 36, &data);
}

/// Tracks live timeline depths across `PlaceObject`/`RemoveObject` tags and returns `true` when
/// `PlaceObject2` (26) / `PlaceObject3` (70) is an orphaned `Modify` (`Move && !HasCharacter`) on a
/// depth with no timeline-placed object (e.g. a mod-edited movie that deleted a `PlaceObject` tag
/// while leaving its subsequent fade/tween `Modify` tags behind). Flash/Scaleform ignores such tags
/// while Ruffle logs `Unexpected PlaceObject during goto`.
fn is_orphan_place_modify(code: u16, payload: &[u8], live_depths: &mut std::collections::HashSet<u16>) -> bool {
    const PLACE_MOVE: u8 = 0x01;
    const PLACE_HAS_CHARACTER: u8 = 0x02;
    match code {
        4 => {
            if let Some(depth) = u16_at(payload, 2) {
                live_depths.insert(depth);
            }
            false
        }
        5 => {
            if let Some(depth) = u16_at(payload, 2) {
                live_depths.remove(&depth);
            }
            false
        }
        28 => {
            if let Some(depth) = u16_at(payload, 0) {
                live_depths.remove(&depth);
            }
            false
        }
        26 | 70 => {
            let depth_off = if code == 70 { 2 } else { 1 };
            let (Some(&flags), Some(depth)) = (payload.first(), u16_at(payload, depth_off)) else {
                return false;
            };
            if flags & PLACE_HAS_CHARACTER != 0 {
                live_depths.insert(depth);
                false
            } else {
                flags & PLACE_MOVE != 0 && !live_depths.contains(&depth)
            }
        }
        _ => false,
    }
}

/// Scaleform `gfxexport` strips glyph outlines from device-font `DefineFont2`/`DefineFont3` tags (`num_glyphs == 0`,
/// `FontFlagsHasLayout == 0`) while sometimes leaving orphaned `FontLayout` / kerning records after `CodeTableOffset`
/// (e.g. `gp_journal`, `gp_crafting`, `gp_popuplayer`). Truncate such tags right after `CodeTableOffset` so `swf::read`
/// does not warn `Data remaining in buffer when parsing DefineFont3`.
fn trim_empty_font_trailing_data(payload: &[u8]) -> Option<&[u8]> {
    const HAS_LAYOUT: u8 = 0x80;
    const HAS_WIDE_OFFSETS: u8 = 0x08;
    let flags = *payload.get(2)?;
    if flags & HAS_LAYOUT != 0 {
        return None;
    }
    let name_len = usize::from(*payload.get(4)?);
    let num_glyphs = u16_at(payload, 5 + name_len)?;
    if num_glyphs != 0 {
        return None;
    }
    let code_table_offset_bytes = if flags & HAS_WIDE_OFFSETS != 0 { 4 } else { 2 };
    let expected_end = 7 + name_len + code_table_offset_bytes;
    (payload.len() > expected_end).then(|| &payload[..expected_end])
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

    /// A partial resource must fail conversion before it reaches the movie player.
    #[test]
    fn truncated_movies_fail_even_when_the_payload_ends_between_tags() {
        let gfx = movie();
        let mut raw = b"GFX".to_vec();
        raw.extend_from_slice(&gfx[3..8]);
        flate2::read::ZlibDecoder::new(&gfx[8..]).read_to_end(&mut raw).unwrap();
        for bytes in [&gfx, &raw] {
            for len in 0..8 {
                assert_eq!(
                    to_swf(&bytes[..len], &mut |_| None).unwrap_err(),
                    "short movie header",
                    "{len}"
                );
            }
        }
        for len in 8..gfx.len() {
            assert!(
                to_swf(&gfx[..len], &mut |_| None).unwrap_err().starts_with("inflate:"),
                "{len}"
            );
        }
        to_swf(&raw, &mut |_| None).expect("the uncompressed movie is complete");
        for (cut, diagnostic) in [
            (10, "cut frame rectangle"),
            (17, "cut frame rate or count"),
            (raw.len() - 2, "cut movie body"), // just the End tag is missing
        ] {
            assert_eq!(to_swf(&raw[..cut], &mut |_| None).unwrap_err(), diagnostic, "{cut}");
        }
    }

    #[test]
    fn trailing_byte_and_truncated_long_tags_are_cut_tags() {
        for tail in [&[1][..], &[63, 0, 1, 0, 0], &[63, 0, 255, 255, 255, 255]] {
            let mut movie = b"GFX\x07\0\0\0\0\0\0\0\x01\0".to_vec();
            movie.extend_from_slice(tail);
            assert_eq!(to_swf(&movie, &mut |_| None).unwrap_err(), "cut tag");
        }
    }

    #[test]
    fn external_images_are_embedded_by_id_or_reported_missing_by_name() {
        let image = Image {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 1, 255, 64, 128],
        };
        let gfx = movie();
        let (missing, report) = to_swf(&gfx, &mut |_| None).unwrap();
        assert_eq!((report.external, report.resolved), (1, 0));
        assert_eq!(report.missing, ["a.dds"]);
        assert_eq!(&missing[21..], &[0x40, 0, 0, 0], "only ShowFrame and End");

        let (swf, report) = to_swf(&gfx, &mut |name| (name == "a.dds").then(|| image.clone())).unwrap();
        assert!(report.missing.is_empty());
        assert_eq!((report.external, report.resolved), (1, 1));
        assert_eq!(report.dropped, vec![(1000, 1)]);
        assert_eq!(&swf[..3], b"FWS");
        assert_eq!(u32::from_le_bytes(swf[4..8].try_into().unwrap()) as usize, swf.len());
        // DefineBitsLossless2 (36) with id 7, format 5, 2 by 1, then ShowFrame and End.
        let head = u16::from_le_bytes([swf[21], swf[22]]);
        assert_eq!(head >> 6, 36);
        assert_eq!(&swf[23..30], &[7, 0, 5, 2, 0, 1, 0]);
        let mut argb = Vec::new();
        flate2::read::ZlibDecoder::new(&swf[30..])
            .read_to_end(&mut argb)
            .unwrap();
        assert_eq!(argb, [255, 255, 0, 0, 128, 1, 128, 32]);
        let end = &swf[swf.len() - 4..];
        assert_eq!(end, &[0x40, 0, 0, 0]);
    }

    /// GFx_DefineExternalGradientImageLoader 0x00911290 requests the image file in tag 1003.
    #[test]
    fn proof_bridge_gradient_tag_requests_its_external_image() {
        let mut gfx = b"GFX\x08\0\0\0\0\0\0\x1e\x01\0".to_vec();
        let mut gradient = vec![7, 0, 14, 0, 64, 0, 5];
        gradient.extend_from_slice(b"g.dds");
        push_tag(&mut gfx, 1003, &gradient);
        push_tag(&mut gfx, 1, &[]);
        push_tag(&mut gfx, 0, &[]);
        let len = gfx.len() as u32;
        gfx[4..8].copy_from_slice(&len.to_le_bytes());
        let mut requested = Vec::new();
        to_swf(&gfx, &mut |file| {
            requested.push(file.to_owned());
            None
        })
        .unwrap();
        assert_eq!(requested, ["g.dds"]);
    }

    #[test]
    fn stage_size_sign_extends_negative_rect_bounds() {
        // SWF RECT with Nbits = 15, Xmin = -2000 twips (-100 px), Xmax = 10000 twips (500 px) -> width 600 px,
        // Ymin = -1000 twips (-50 px), Ymax = 7000 twips (350 px) -> height 400 px.
        const NBITS: usize = 15;
        let fields: [i32; 4] = [-2000, 10000, -1000, 7000];
        let mut bits = Vec::new();
        for i in (0..5).rev() {
            bits.push(((NBITS >> i) & 1) as u8);
        }
        let mask = (1u32 << NBITS) - 1;
        for f in fields {
            let encoded = (f as u32) & mask;
            for i in (0..NBITS).rev() {
                bits.push(((encoded >> i) & 1) as u8);
            }
        }
        let mut swf = b"FWS\x08\0\0\0\0".to_vec();
        for chunk in bits.chunks(8) {
            let byte = chunk.iter().enumerate().fold(0u8, |b, (i, &bit)| b | (bit << (7 - i)));
            swf.push(byte);
        }
        swf.extend_from_slice(&[0, 30, 1, 0, 0, 0]);
        let len = swf.len() as u32;
        swf[4..8].copy_from_slice(&len.to_le_bytes());
        assert_eq!(stage_size(&swf), Some((600, 400)));

        // Zero-bit RECT (empty 0x0 stage) does not panic or underflow.
        let empty_rect = b"FWS\x08\x0d\0\0\0\0\0\x1e\x01\0";
        assert_eq!(stage_size(empty_rect), Some((0, 0)));
    }

    #[test]
    fn encode_png_handles_zero_dimensions_without_panicking() {
        for (width, height) in [(0, 0), (0, 4), (4, 0)] {
            let empty = Image {
                width,
                height,
                rgba: Vec::new(),
            };
            assert!(encode_png(&empty).is_empty(), "{width}x{height}");
            assert!(encode_png_uncompressed(&empty).is_empty(), "{width}x{height}");
        }
    }

    #[test]
    fn convert_coalesces_duplicate_url_import_assets_tags() {
        fn import2(url: &str, entries: &[(u16, &str)]) -> Vec<u8> {
            let mut p = Vec::new();
            p.extend_from_slice(url.as_bytes());
            p.push(0);
            p.extend_from_slice(&[1, 0]);
            p.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            for &(id, name) in entries {
                p.extend_from_slice(&id.to_le_bytes());
                p.extend_from_slice(name.as_bytes());
                p.push(0);
            }
            p
        }

        let mut body = vec![0u8, 0, 30, 1, 0]; // empty RECT (1 byte), fps 30, 1 frame
        push_tag(&mut body, 71, &import2("gfxfontlib.swf", &[(6, "$BodyFont")]));
        push_tag(&mut body, 9, &[0, 0, 0]); // SetBackgroundColor between the two imports
        push_tag(&mut body, 71, &import2("other.swf", &[(99, "OtherSym")]));
        push_tag(&mut body, 71, &import2("GFXFontLib.swf", &[(16, "$TitleFont")]));
        push_tag(&mut body, 1, &[]); // ShowFrame
        push_tag(&mut body, 0, &[]); // End

        let mut gfx = Vec::with_capacity(body.len() + 8);
        gfx.extend_from_slice(b"GFX");
        gfx.push(8);
        gfx.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        gfx.extend_from_slice(&body);

        let (swf, _) = to_swf(&gfx, &mut |_| None).expect("to_swf");
        let mut at = 8 + 1 + 4;
        let mut codes = Vec::new();
        let mut imports = Vec::new();
        while at < swf.len() {
            let tag = read_tag(&swf[at..]).expect("tag");
            codes.push(tag.code);
            if tag.code == 71 {
                let parsed = parse_import_assets(tag.code, tag.payload).expect("import2");
                let mut entries = Vec::new();
                let mut pos: usize = 0;
                for _ in 0..parsed.count {
                    let id = u16_at(parsed.entries, pos).unwrap();
                    pos += 2;
                    let end = parsed.entries[pos..].iter().position(|&b| b == 0).unwrap();
                    entries.push((
                        id,
                        std::str::from_utf8(&parsed.entries[pos..pos + end]).unwrap().to_owned(),
                    ));
                    pos += end + 1;
                }
                imports.push((std::str::from_utf8(parsed.url).unwrap().to_owned(), entries));
            }
            at += tag.raw.len();
            if tag.code == 0 {
                break;
            }
        }
        // Merged tag stays at first import's position; second duplicate is removed; distinct URL stays untouched.
        assert_eq!(codes, [71, 9, 71, 1, 0]);
        assert_eq!(
            imports,
            [
                (
                    "gfxfontlib.swf".to_owned(),
                    vec![(6, "$BodyFont".to_owned()), (16, "$TitleFont".to_owned())],
                ),
                ("other.swf".to_owned(), vec![(99, "OtherSym".to_owned())]),
            ]
        );
    }

    #[test]
    fn missing_external_image_strips_dangling_export_assets_entry() {
        let mut ext = Vec::new();
        ext.extend_from_slice(&5u16.to_le_bytes());
        ext.extend_from_slice(&14u16.to_le_bytes());
        ext.extend_from_slice(&59u16.to_le_bytes());
        ext.extend_from_slice(&59u16.to_le_bytes());
        let exp_name = b"dxt1_dialarrow3.png";
        let file_name = b"dxt1_dialarrow3.png.dds";
        ext.push(exp_name.len() as u8);
        ext.extend_from_slice(exp_name);
        ext.push(file_name.len() as u8);
        ext.extend_from_slice(file_name);

        let mut export_only_missing = Vec::new();
        export_only_missing.extend_from_slice(&1u16.to_le_bytes());
        export_only_missing.extend_from_slice(&5u16.to_le_bytes());
        export_only_missing.extend_from_slice(exp_name);
        export_only_missing.push(0);

        let mut export_mixed = Vec::new();
        export_mixed.extend_from_slice(&2u16.to_le_bytes());
        export_mixed.extend_from_slice(&5u16.to_le_bytes());
        export_mixed.extend_from_slice(exp_name);
        export_mixed.push(0);
        export_mixed.extend_from_slice(&9u16.to_le_bytes());
        export_mixed.extend_from_slice(b"ValidSymbol\0");

        let mut body = vec![0u8, 0, 30, 1, 0];
        push_tag(&mut body, 1001, &ext);
        push_tag(&mut body, 56, &export_only_missing);
        push_tag(&mut body, 56, &export_mixed);
        push_tag(&mut body, 1, &[]);
        push_tag(&mut body, 0, &[]);

        let mut gfx = Vec::with_capacity(body.len() + 8);
        gfx.extend_from_slice(b"GFX");
        gfx.push(8);
        gfx.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        gfx.extend_from_slice(&body);

        let (swf, report) = to_swf(&gfx, &mut |_| None).expect("to_swf");
        assert_eq!(report.missing, ["dxt1_dialarrow3.png.dds"]);

        let mut at = 8 + 1 + 4;
        let mut exports = Vec::new();
        while at < swf.len() {
            let tag = read_tag(&swf[at..]).expect("tag");
            if tag.code == 56 {
                let count = u16_at(tag.payload, 0).unwrap();
                let mut pos = 2;
                for _ in 0..count {
                    let id = u16_at(tag.payload, pos).unwrap();
                    pos += 2;
                    let end = tag.payload[pos..].iter().position(|&b| b == 0).unwrap();
                    exports.push((
                        id,
                        std::str::from_utf8(&tag.payload[pos..pos + end]).unwrap().to_owned(),
                    ));
                    pos += end + 1;
                }
            }
            at += tag.raw.len();
            if tag.code == 0 {
                break;
            }
        }
        assert_eq!(exports, [(9, "ValidSymbol".to_owned())]);
    }

    #[test]
    fn empty_define_font3_without_layout_trims_orphaned_kerning_data() {
        let name = b"Dragon Text\0";
        let mut font = Vec::new();
        font.extend_from_slice(&67u16.to_le_bytes()); // font id
        font.push(0x06); // wide_codes, !has_layout, !wide_offsets
        font.push(1); // language
        font.push(name.len() as u8);
        font.extend_from_slice(name);
        font.extend_from_slice(&0u16.to_le_bytes()); // num_glyphs = 0
        font.extend_from_slice(&2u16.to_le_bytes()); // CodeTableOffset = 2
        let expected_len = font.len();
        // Append orphaned ascent/descent/leading + kerning pair after CodeTableOffset.
        font.extend_from_slice(&[
            0x04, 0x4C, 0x00, 0x14, 0x04, 0x10, 0x01, 0x00, 0x22, 0x00, 0x41, 0x00, 0xE0, 0xF7,
        ]);

        let mut body = vec![0u8, 0, 30, 1, 0];
        push_tag(&mut body, 75, &font);
        push_tag(&mut body, 1, &[]);
        push_tag(&mut body, 0, &[]);

        let mut gfx = Vec::with_capacity(body.len() + 8);
        gfx.extend_from_slice(b"GFX");
        gfx.push(8);
        gfx.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        gfx.extend_from_slice(&body);

        let (swf, _) = to_swf(&gfx, &mut |_| None).expect("to_swf");
        let tag = read_tag(&swf[8 + 1 + 4..]).expect("DefineFont3 tag");
        assert_eq!(tag.code, 75);
        assert_eq!(tag.payload.len(), expected_len);
    }

    #[test]
    fn orphan_place_object_modify_tags_are_stripped_while_live_modifies_remain() {
        let mut body = vec![0u8, 0, 30, 3, 0]; // empty RECT, fps 30, 3 frames
        // Frame 1: orphan PlaceObject2 Modify on depth 2 (never placed), plus real Place on depth 3.
        push_tag(&mut body, 26, &[0x09, 2, 0, 0x04]); // Move | HasColorTransform, depth 2
        push_tag(&mut body, 26, &[0x02, 3, 0, 10, 0]); // HasCharacter, depth 3, char 10
        push_tag(&mut body, 1, &[]); // ShowFrame 1
        // Frame 2: valid PlaceObject2 Modify on live depth 3, then RemoveObject2 depth 3.
        push_tag(&mut body, 26, &[0x09, 3, 0, 0x04]); // Move | HasColorTransform, depth 3
        push_tag(&mut body, 28, &[3, 0]); // RemoveObject2 depth 3
        push_tag(&mut body, 1, &[]); // ShowFrame 2
        // Frame 3: orphan PlaceObject3 Modify on removed depth 3.
        push_tag(&mut body, 70, &[0x09, 0x00, 3, 0, 0x04]); // PlaceObject3 Modify, depth 3
        push_tag(&mut body, 1, &[]); // ShowFrame 3
        push_tag(&mut body, 0, &[]); // End

        let mut gfx = Vec::with_capacity(body.len() + 8);
        gfx.extend_from_slice(b"GFX");
        gfx.push(8);
        gfx.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        gfx.extend_from_slice(&body);

        let (swf, _) = to_swf(&gfx, &mut |_| None).expect("to_swf");
        let mut at = 8 + 1 + 4;
        let mut remaining = Vec::new();
        while at < swf.len() {
            let tag = read_tag(&swf[at..]).expect("tag");
            remaining.push((tag.code, tag.payload.to_vec()));
            at += tag.raw.len();
            if tag.code == 0 {
                break;
            }
        }
        assert_eq!(
            remaining,
            vec![
                (26, vec![0x02, 3, 0, 10, 0]),
                (1, vec![]),
                (26, vec![0x09, 3, 0, 0x04]),
                (28, vec![3, 0]),
                (1, vec![]),
                (1, vec![]),
                (0, vec![]),
            ]
        );
    }
}
