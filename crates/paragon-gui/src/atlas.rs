//! The game's interface pictures: texture atlases (`atl_<screen>_dxt5_00.dds`, with `_dat.xml` naming each picture's
//! rectangle), cut into the pictures the movies name (`MainMenu_I1C.dds`).

use crate::gfx::Image;
use daolib_sys::Index;
use std::collections::HashMap;
use std::sync::Arc;

/// Where a picture is: which atlas, and its rectangle in it as fractions (left, top, width, height; `OffsetAndScale`, which
/// the reader 0x00526E80 keeps with the sheet's index; it never reads `OriginalImageSize`).
#[derive(Clone, Debug)]
struct Entry {
    atlas: String,
    rect: [f32; 4],
}

/// Every picture of the install's atlases, cut out on demand.
pub struct Atlases {
    index: Arc<Index>,
    /// Shared by the copies [`Atlases::fresh`] makes: the atlases' lists are read once.
    entries: Arc<HashMap<String, Entry>>,
    decoded: HashMap<String, Option<Image>>,
    /// Pictures the host makes while it runs (the portraits), by name: found before any file.
    registered: Option<Arc<std::sync::Mutex<HashMap<String, Image>>>>,
}

fn attr<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let key = format!("{name}=\"");
    let from = tag.find(&key)? + key.len();
    let to = tag[from..].find('"')?;
    Some(&tag[from..from + to])
}

fn numbers<const N: usize, T: std::str::FromStr + Copy + Default>(text: &str) -> Option<[T; N]> {
    let mut out = [T::default(); N];
    let mut it = text.split_whitespace();
    for slot in &mut out {
        *slot = it.next()?.parse().ok()?;
    }
    Some(out)
}

impl Atlases {
    pub fn new(index: Arc<Index>) -> Self {
        let names = load_order(index.names());
        // The name exactly as the sheet writes it, and the first definition of a name stays (the insert 0x00526830 returns the
        // existing node on an equal key, 0x00526DAC).
        let mut entries = HashMap::new();
        for name in names {
            let Ok(bytes) = index.read(&name) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            let mut atlas = String::new();
            for tag in text.split('<').skip(1) {
                if tag.starts_with("AtlasTexture ") {
                    atlas = attr(tag, "Name").unwrap_or_default().to_ascii_lowercase();
                } else if tag.starts_with("SourceTexture ") {
                    let (Some(n), Some(r)) = (attr(tag, "Name"), attr(tag, "OffsetAndScale")) else {
                        continue;
                    };
                    let Some(rect) = numbers::<4, f32>(r) else {
                        continue;
                    };
                    entries.entry(n.to_owned()).or_insert(Entry {
                        atlas: atlas.clone(),
                        rect,
                    });
                }
            }
        }
        Self {
            index,
            entries: Arc::new(entries),
            decoded: HashMap::new(),
            registered: None,
        }
    }

    /// Another over the same lists, read once (issue #93: every movie opened read them all again), with no atlas decoded
    /// and no pictures registered.
    pub fn fresh(&self) -> Self {
        Self {
            index: self.index.clone(),
            entries: self.entries.clone(),
            decoded: HashMap::new(),
            registered: None,
        }
    }

    /// Pictures the host registers by name (`img://portrait_player0.dds` is the one called `portrait_player0`).
    pub fn with_registered(mut self, registered: Arc<std::sync::Mutex<HashMap<String, Image>>>) -> Self {
        self.registered = Some(registered);
        self
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A picture a movie loads by name (`img://<name>`): an atlas's, else a texture of the install by its name (the
    /// icons are DDS files in `gui.erf`), else the game's own missing-texture picture (`default_missing.dds`).
    ///
    /// A `?Width=<w>&Height=<h>` after the name is the engine's loader scaling the picture to that size.
    pub fn picture(&mut self, name: &str) -> Option<Image> {
        let size = |key: &str| {
            name.split(['?', '&'])
                .find_map(|part| part.strip_prefix(key))
                .and_then(|n| n.trim_end_matches('/').parse::<f32>().ok())
                .map(|n| n.round() as u32)
        };
        let wanted = size("Width=").zip(size("Height="));
        let picture = self.unsized_picture(name)?;
        Some(match wanted {
            Some((w, h)) if w > 0 && h > 0 && (w, h) != (picture.width, picture.height) => picture.scaled(w, h),
            _ => picture,
        })
    }

    fn unsized_picture(&mut self, name: &str) -> Option<Image> {
        // `FILE:<path>`: a picture of a file on disk (a save's screenshot, `screen.dds`), the engine's loader reading it itself.
        if let Some(path) = name
            .get(..5)
            .filter(|p| p.eq_ignore_ascii_case("file:"))
            .map(|_| &name[5..])
        {
            let path = path.split('?').next().unwrap_or(path).replace('/', "\\");
            return std::fs::read(&path).ok().and_then(|b| decode_dds(&b));
        }
        let exact = name.split('?').next().unwrap_or(name);
        let name = exact.to_ascii_lowercase();
        // A registered picture is found first, by the name up to its first dot (the engine's texture cache's rule).
        if let Some(registered) = &self.registered {
            let bare = name.split('.').next().unwrap_or(&name);
            if let Some(picture) = registered.lock().unwrap().get(bare) {
                return Some(picture.clone());
            }
        }
        let (exact, name) = if name.contains('.') {
            (exact.to_owned(), name)
        } else {
            (format!("{exact}.dds"), format!("{name}.dds"))
        };
        // The atlases by the name as the movie gives it; the files, which the install finds without case.
        self.image(&exact)
            .or_else(|| self.index.read(&name).ok().and_then(|b| decode_dds(&b)))
            // The area map's mask (`mapmask`, which the movie erases the picture's border with) is in no archive the game has
            // here: left out, nothing is erased (the engine's missing-texture picture would erase it all).
            .or_else(|| {
                (name == "mapmask.dds").then(|| Image {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 0, 0, 0],
                })
            })
            .or_else(|| self.index.read("default_missing.dds").ok().and_then(|b| decode_dds(&b)))
    }

    /// A picture by the file name a movie gives it, its case exact (the table's key is the sheet's text).
    pub fn image(&mut self, name: &str) -> Option<Image> {
        let entry = self.entries.get(name)?.clone();
        if !self.decoded.contains_key(&entry.atlas) {
            let image = self.index.read(&entry.atlas).ok().and_then(|b| decode_dds(&b));
            self.decoded.insert(entry.atlas.clone(), image);
        }
        let atlas = self.decoded.get(&entry.atlas)?.as_ref()?;
        let x0 = (entry.rect[0] * atlas.width as f32).round() as u32;
        let y0 = (entry.rect[1] * atlas.height as f32).round() as u32;
        let w = (entry.rect[2] * atlas.width as f32).round() as u32;
        let h = (entry.rect[3] * atlas.height as f32).round() as u32;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row = ((y0 + y).min(atlas.height - 1) * atlas.width + x0) as usize * 4;
            let end = row + (w as usize * 4).min(atlas.rgba.len().saturating_sub(row));
            rgba.extend_from_slice(&atlas.rgba[row..end]);
            rgba.resize(((y + 1) * w * 4) as usize, 0);
        }
        Some(Image {
            width: w,
            height: h,
            rgba,
        })
    }
}

/// The sheets in the order they load (`GUI::ScaleformManager::LoadAtlasDescriptors` 0x00515A70): among every `.xml`, a name
/// holding `atl_shared_` goes to the front of the atlases, one holding `atl_` to their end, one holding `ats_` to its own list,
/// and that list loads first.
pub fn load_order(names: impl Iterator<Item = String>) -> Vec<String> {
    let (mut ats, mut atl) = (Vec::new(), Vec::new());
    for name in names.filter(|n| n.ends_with(".xml")) {
        if name.contains("atl_shared_") {
            atl.insert(0, name);
        } else if name.contains("atl_") {
            atl.push(name);
        } else if name.contains("ats_") {
            ats.push(name);
        }
    }
    ats.extend(atl);
    ats
}

fn rgb565(c: u16) -> [u8; 3] {
    let (r, g, b) = ((c >> 11) & 31, (c >> 5) & 63, c & 31);
    [
        ((r * 255 + 15) / 31) as u8,
        ((g * 255 + 31) / 63) as u8,
        ((b * 255 + 15) / 31) as u8,
    ]
}

/// The colour half of a DXT block: four colours and sixteen two-bit indices; `punch` for DXT1 (a 1-bit alpha).
fn bc1_block(b: &[u8], punch: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let (p0, p1) = (rgb565(c0), rgb565(c1));
    let mix = |a: u8, b: u8, wa: u32, wb: u32, d: u32| ((a as u32 * wa + b as u32 * wb) / d) as u8;
    let mut pal = [[0u8; 4]; 4];
    pal[0] = [p0[0], p0[1], p0[2], 255];
    pal[1] = [p1[0], p1[1], p1[2], 255];
    if c0 > c1 || !punch {
        for i in 0..3 {
            pal[2][i] = mix(p0[i], p1[i], 2, 1, 3);
            pal[3][i] = mix(p0[i], p1[i], 1, 2, 3);
        }
        pal[2][3] = 255;
        pal[3][3] = 255;
    } else {
        for i in 0..3 {
            pal[2][i] = mix(p0[i], p1[i], 1, 1, 2);
        }
        pal[2][3] = 255;
        pal[3] = [0, 0, 0, 0];
    }
    let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    let mut out = [[0u8; 4]; 16];
    for (i, px) in out.iter_mut().enumerate() {
        *px = pal[((bits >> (2 * i)) & 3) as usize];
    }
    out
}

fn bc3_alpha(b: &[u8]) -> [u8; 16] {
    let (a0, a1) = (b[0] as u32, b[1] as u32);
    let mut pal = [0u8; 8];
    pal[0] = a0 as u8;
    pal[1] = a1 as u8;
    if a0 > a1 {
        for i in 1..7u32 {
            pal[i as usize + 1] = (((7 - i) * a0 + i * a1) / 7) as u8;
        }
    } else {
        for i in 1..5u32 {
            pal[i as usize + 1] = (((5 - i) * a0 + i * a1) / 5) as u8;
        }
        pal[6] = 0;
        pal[7] = 255;
    }
    let mut bits = 0u64;
    for (i, v) in b[2..8].iter().enumerate() {
        bits |= (*v as u64) << (8 * i);
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = pal[((bits >> (3 * i)) & 7) as usize];
    }
    out
}

/// A DDS's first level as RGBA: DXT1, DXT3 or DXT5, or uncompressed 32-bit BGRA.
pub fn decode_dds(d: &[u8]) -> Option<Image> {
    if d.get(..4)? != b"DDS " {
        return None;
    }
    let h = u32::from_le_bytes(d[12..16].try_into().ok()?);
    let w = u32::from_le_bytes(d[16..20].try_into().ok()?);
    let fourcc = &d[84..88];
    let data = &d[128..];
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    match fourcc {
        b"DXT1" | b"DXT3" | b"DXT5" => {
            let (stride, colour) = if fourcc == b"DXT1" { (8, 0) } else { (16, 8) };
            let bw = w.div_ceil(4) as usize;
            for by in 0..h.div_ceil(4) as usize {
                for bx in 0..bw {
                    let block = data.get((by * bw + bx) * stride..(by * bw + bx + 1) * stride)?;
                    let px = bc1_block(&block[colour..], fourcc == b"DXT1");
                    let alpha: [u8; 16] = match fourcc {
                        b"DXT5" => bc3_alpha(&block[..8]),
                        b"DXT3" => std::array::from_fn(|i| ((block[i / 2] >> (4 * (i % 2))) & 15) * 17),
                        _ => [255; 16],
                    };
                    for i in 0..16 {
                        let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                        if x < w as usize && y < h as usize {
                            let o = (y * w as usize + x) * 4;
                            rgba[o..o + 3].copy_from_slice(&px[i][..3]);
                            rgba[o + 3] = if fourcc == b"DXT1" { px[i][3] } else { alpha[i] };
                        }
                    }
                }
            }
        }
        _ => {
            let bits = u32::from_le_bytes(d[88..92].try_into().ok()?);
            if bits != 32 {
                return None;
            }
            for (o, p) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(data.as_chunks::<4>().0) {
                *o = [p[2], p[1], p[0], p[3]];
            }
        }
    }
    Some(Image {
        width: w,
        height: h,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x00515A70: `ats_` first, the shared sheets next with the later listed first, then the rest as listed; a name holding the
    /// prefix anywhere counts, and only `.xml` files.
    #[test]
    fn the_sheets_load_in_the_engines_order() {
        let names = [
            "atl_map_dxt5_00_dat.xml",
            "atl_shared_a_dat.xml",
            "other.xml",
            "atl_shared_b_dat.xml",
            "x_ats_one.xml",
            "atl_hud_dxt1_00_dat.xml",
            "atl_map_dxt5_00.dds",
        ]
        .map(str::to_owned);
        assert_eq!(
            load_order(names.into_iter()),
            [
                "x_ats_one.xml",
                "atl_shared_b_dat.xml",
                "atl_shared_a_dat.xml",
                "atl_map_dxt5_00_dat.xml",
                "atl_hud_dxt1_00_dat.xml",
            ]
        );
    }

    fn order(names: &[&str]) -> Vec<String> {
        load_order(names.iter().map(|n| (*n).to_owned()))
    }

    /// 0x00515A70 lists only the resources of extension `xml` (ListNames 0x004C56B0 given L"xml").
    #[test]
    fn only_xml_names_load() {
        assert_eq!(order(&["atl_hud.dds", "atl_hud.xml", "ats_a.gfx"]), ["atl_hud.xml"]);
    }

    /// 0x00515B93: a name holding `atl_shared_` is inserted at index 0 of the atlases, so the last listed loads first.
    #[test]
    fn shared_sheets_go_to_the_front_the_last_listed_first() {
        assert_eq!(
            order(&["atl_a.xml", "atl_shared_1.xml", "atl_shared_2.xml", "atl_shared_3.xml"]),
            ["atl_shared_3.xml", "atl_shared_2.xml", "atl_shared_1.xml", "atl_a.xml"]
        );
    }

    /// 0x00515BC9: a name holding `atl_` (not shared) is pushed to the atlases' end, in the order listed.
    #[test]
    fn atlas_sheets_append_in_listed_order() {
        assert_eq!(
            order(&["atl_c.xml", "atl_a.xml", "atl_b.xml"]),
            ["atl_c.xml", "atl_a.xml", "atl_b.xml"]
        );
    }

    /// 0x00515BC4: a name holding `ats_` is pushed to its own list, in the order listed.
    #[test]
    fn ats_sheets_keep_listed_order() {
        assert_eq!(
            order(&["ats_z.xml", "ats_a.xml", "ats_m.xml"]),
            ["ats_z.xml", "ats_a.xml", "ats_m.xml"]
        );
    }

    /// 0x00515B82, 0x00515BA1, 0x00515BBA: `atl_shared_`, `atl_` and `ats_` are tried in turn and the first match alone places
    /// the name: one holding `atl_` and `ats_` is an atlas, one holding `ats_` and `atl_shared_` a shared one.
    #[test]
    fn a_name_goes_only_to_the_first_list_it_matches() {
        assert_eq!(
            order(&["ats_first.xml", "atl_ats_x.xml", "atl_a.xml", "ats_atl_shared_y.xml"]),
            ["ats_first.xml", "ats_atl_shared_y.xml", "atl_ats_x.xml", "atl_a.xml"]
        );
    }

    /// 0x00515C00 loads the `ats_` list whole before the loop at 0x00515C40 loads the atlases.
    #[test]
    fn the_ats_list_loads_before_the_atlases() {
        assert_eq!(
            order(&["atl_a.xml", "atl_shared_s.xml", "ats_b.xml", "atl_c.xml", "ats_d.xml"]),
            ["ats_b.xml", "ats_d.xml", "atl_shared_s.xml", "atl_a.xml", "atl_c.xml"]
        );
    }

    /// Find 0x004C0FB0 searches from index 0, so a mark counts anywhere in the name.
    #[test]
    fn a_mark_counts_anywhere_in_the_name() {
        assert_eq!(
            order(&["gui_ats_x.xml", "my_atl_y.xml", "z_atl_shared_w.xml"]),
            ["gui_ats_x.xml", "z_atl_shared_w.xml", "my_atl_y.xml"]
        );
    }

    /// 0x00515BC2: an `.xml` holding none of the marks is skipped.
    #[test]
    fn an_unmarked_xml_is_not_loaded() {
        assert!(order(&["other.xml", "at_l.xml", "atlas.xml"]).is_empty());
    }
}
