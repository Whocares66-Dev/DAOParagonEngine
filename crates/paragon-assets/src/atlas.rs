//! The game's interface pictures: texture atlases (`atl_<screen>_dxt5_00.dds`, with `_dat.xml` naming each picture's
//! rectangle), cut into the pictures the movies name (`MainMenu_I1C.dds`).

use crate::Index;
use crate::cache::LruCache;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Shared decoded-sheet LRU cache budget across all cloned/fresh [`Atlases`] handles (96 MiB ≈ six 2048×2048 sheets).
const DECODED_ATLAS_MAX_ENTRIES: usize = 64;
const DECODED_ATLAS_MAX_BYTES: usize = 96 * 1024 * 1024;
type DecodedAtlasCache = Arc<Mutex<LruCache<String, Option<Arc<Image>>>>>;

fn new_decoded_cache() -> DecodedAtlasCache {
    Arc::new(Mutex::new(LruCache::with_budget(
        DECODED_ATLAS_MAX_ENTRIES,
        DECODED_ATLAS_MAX_BYTES,
    )))
}

/// A picture in 8-bit RGBA, not premultiplied.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// The picture scaled to `width` by `height` (bilinear).
    pub fn scaled(&self, width: u32, height: u32) -> Self {
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|px| px.checked_mul(4));
        if self.width == 0
            || self.height == 0
            || width == 0
            || height == 0
            || expected.is_none_or(|n| self.rgba.len() < n)
        {
            return Self {
                width,
                height,
                rgba: vec![0; (width as usize).saturating_mul(height as usize).saturating_mul(4)],
            };
        }
        let mut rgba = Vec::with_capacity((width as usize).saturating_mul(height as usize).saturating_mul(4));
        let (sw, sh) = (self.width as f32, self.height as f32);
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
}

/// Where a picture is: which atlas, and its rectangle in it as fractions (left, top, width, height; `OffsetAndScale`,
/// which the reader 0x00526E80 keeps with the sheet's index; it never reads `OriginalImageSize`).
#[derive(Clone, Debug)]
struct Entry {
    atlas: String,
    rect: [f32; 4],
}

/// Every picture of the install's atlases, cut out on demand.
#[derive(Clone)]
pub struct Atlases {
    index: Arc<Index>,
    /// Shared by the copies [`Atlases::fresh`] makes: the atlases' lists are read once.
    entries: Arc<HashMap<String, Entry>>,
    /// Shared byte-bounded LRU of decoded DDS atlas sheets, preserved across [`Atlases::fresh`] and [`Clone`].
    decoded: DecodedAtlasCache,
    /// Pictures the host makes while it runs (the portraits), by name: found before any file.
    registered: Option<Arc<Mutex<HashMap<String, Image>>>>,
}

/// The reader of the atlases' sheets (`ScaleformAtlasReader`): the atlas a picture is on, and every picture read so
/// far.
#[derive(Default)]
pub struct AtlasReader {
    /// The last `AtlasTexture` read, of any sheet before (the engine keeps the picture's index into the atlases' list,
    /// the list's length less one; empty, index -1, before any).
    atlas: String,
    entries: HashMap<String, Entry>,
}

impl AtlasReader {
    /// A sheet's text: [`AtlasReader::start_element`] for each element that opens, its attributes decoded as the XML
    /// parser gives them.
    pub fn read_sheet(&mut self, text: &str) {
        for tag in text.split('<').skip(1) {
            if tag.starts_with(['/', '?', '!']) {
                continue;
            }
            // The tag ends at the first `>` outside a quoted value: [`attributes`] stops there, a `>` inside a value
            // stays.
            let end = tag
                .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                .unwrap_or(tag.len());
            self.start_element(&tag[..end], &attributes(&tag[end..]));
        }
    }

    /// `ScaleformAtlasReader::StartElement` 0x00526E80. `AtlasTexture` makes its `Name` the atlas the pictures after it
    /// are on. `SourceTexture` files its `Name` with that atlas and its `OffsetAndScale`, four numbers set to 0
    /// (0x00526F8A) and then each extracted by the wide stream's `>> float` (0x00454300, called four times from
    /// 0x00526FDA); a failed extraction sets the stream's failbit, so it and every extraction after it leave their 0 in
    /// place; the first filed under a name stays (the insert 0x00526830 returns the existing node on an equal key,
    /// 0x00526DAC). An attribute missing is empty (`StringMap::FindOrDefault` 0x00680000), so a picture with no name is
    /// filed under "". Any other element is nothing. The names are matched exactly; the atlas is kept lower case, the
    /// case Paragon reads its file by.
    pub fn start_element(&mut self, element: &str, attributes: &HashMap<String, String>) {
        let get = |key: &str| attributes.get(key).map_or("", String::as_str);
        match element {
            "AtlasTexture" => self.atlas = get("Name").to_ascii_lowercase(),
            "SourceTexture" => {
                let rect = stream_floats(get("OffsetAndScale"));
                let atlas = self.atlas.clone();
                self.entries
                    .entry(get("Name").to_owned())
                    .or_insert(Entry { atlas, rect });
            }
            _ => {}
        }
    }

    /// The atlas a picture is on (empty when none was read before it) and its rectangle, by its name exactly.
    pub fn entry(&self, name: &str) -> Option<(&str, [f32; 4])> {
        self.entries.get(name).map(|e| (e.atlas.as_str(), e.rect))
    }
}

/// An element's attributes after its name, each value decoded (the five named entities, and a
/// tab, line feed or carriage return made a space, as an XML parser gives an attribute).
fn attributes(mut rest: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    loop {
        rest = rest.trim_start();
        let Some(eq) = rest.find('=') else { break };
        let name = rest[..eq].trim();
        if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c == '/' || c == '>') {
            break;
        }
        let after = rest[eq + 1..].trim_start();
        let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let Some(len) = after[1..].find(quote) else { break };
        out.entry(name.to_owned()).or_insert_with(|| decode(&after[1..1 + len]));
        rest = &after[len + 2..];
    }
    out
}

fn decode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find(['&', '\t', '\n', '\r']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if !rest.starts_with('&') {
            out.push(' ');
            rest = &rest[1..];
            continue;
        }
        let reference = rest.find(';').map(|end| (&rest[1..end], end));
        let character = reference.and_then(|(r, _)| match r {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => None,
        });
        if let (Some(c), Some((_, end))) = (character, reference) {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Four numbers as `ScaleformAtlasReader::StartElement` 0x00526E80 reads them, a wide string stream's `>> float` four
/// times into zeros (0x00526F8A): each skips white space and reads a sign, digits, a point, digits, an exponent; one
/// that reads no digit, or an exponent with no digit, fails and leaves its number, and every one after it, 0.
fn stream_floats(text: &str) -> [f32; 4] {
    let mut out = [0.0; 4];
    let mut rest = text;
    for slot in &mut out {
        rest = rest.trim_start();
        let b = rest.as_bytes();
        let digits = |from: usize| from + b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
        let mut at = usize::from(matches!(b.first(), Some(b'+' | b'-')));
        let whole = digits(at);
        let mut seen = whole > at;
        at = whole;
        if b.get(at) == Some(&b'.') {
            let fraction = digits(at + 1);
            seen |= fraction > at + 1;
            at = fraction;
        }
        if !seen {
            break;
        }
        if matches!(b.get(at), Some(b'e' | b'E')) {
            let sign = at + 1 + usize::from(matches!(b.get(at + 1), Some(b'+' | b'-')));
            at = digits(sign);
            if at == sign {
                // An exponent with no digit: the library's reader has taken the `e` and gives up the whole number, so
                // the read fails (the MSVC `num_get`, not in the exe's named code; no sheet of the game writes one).
                break;
            }
        }
        *slot = rest[..at].parse().unwrap_or(0.0);
        rest = &rest[at..];
    }
    out
}

impl Atlases {
    pub fn new(index: Arc<Index>) -> Self {
        // One reader for every sheet, as the engine's: its atlases' list (the manager's vector, +0x38) is not reset
        // between them.
        let mut reader = AtlasReader::default();
        for name in load_order(index.names()) {
            let Ok(bytes) = index.read(&name) else { continue };
            reader.read_sheet(&String::from_utf8_lossy(&bytes));
        }
        Self {
            index,
            entries: Arc::new(reader.entries),
            decoded: new_decoded_cache(),
            registered: None,
        }
    }

    /// Another over the same lists and shared decoded-sheet cache, read once (issue #93: every movie opened read them
    /// all again), with no host pictures registered.
    pub fn fresh(&self) -> Self {
        Self {
            index: self.index.clone(),
            entries: self.entries.clone(),
            decoded: self.decoded.clone(),
            registered: None,
        }
    }

    /// Pictures the host registers by name (`img://portrait_player0.dds` is the one called `portrait_player0`).
    pub fn with_registered(mut self, registered: Arc<Mutex<HashMap<String, Image>>>) -> Self {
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
        let wanted = query_size(name);
        let (picture, _) = self.unsized_picture_with_source(name)?;
        Some(match wanted {
            Some((w, h)) if w > 0 && h > 0 && (w, h) != (picture.width, picture.height) => picture.scaled(w, h),
            _ => picture,
        })
    }

    /// Resolves `img://<name>` for a Flash movie without downscaling hi-res images down to logical stage pixels.
    ///
    /// When the resolved picture has higher resolution than its logical stage size (from `?Width=<w>&Height=<h>` or
    /// `registered_stage_size` for host-registered portraits), returns `(picture, Some((stage_w, stage_h)))` so the
    /// caller can wrap the full-resolution bitmap in a stage-sized SWF instead of discarding pixels before UI scaling.
    pub fn picture_for_stage(
        &mut self,
        name: &str,
        registered_stage_size: Option<(u32, u32)>,
    ) -> Option<(Image, Option<(u32, u32)>)> {
        self.picture_for_stage_with_fallback(name, registered_stage_size, None)
    }

    /// Like [`Self::picture_for_stage`], with an optional `fallback_unregistered_stage_size` used
    /// only when the URL omitted `?Width=&Height=` and the image is not a host-registered texture
    /// (e.g. Ruffle async `loadMovie` reading `0×0` mid-reload on a fixed-size UI icon clip).
    pub fn picture_for_stage_with_fallback(
        &mut self,
        name: &str,
        registered_stage_size: Option<(u32, u32)>,
        fallback_unregistered_stage_size: Option<(u32, u32)>,
    ) -> Option<(Image, Option<(u32, u32)>)> {
        let wanted = query_size(name);
        let (picture, from_registered) = self.unsized_picture_with_source(name)?;
        let stage = wanted.or(if from_registered {
            registered_stage_size
        } else {
            fallback_unregistered_stage_size
        });
        match stage {
            Some((w, h)) if w > 0 && h > 0 && (picture.width > w || picture.height > h) => {
                Some((picture, Some((w, h))))
            }
            Some((w, h)) if w > 0 && h > 0 && (w, h) != (picture.width, picture.height) => {
                Some((picture.scaled(w, h), None))
            }
            _ => Some((picture, None)),
        }
    }

    fn unsized_picture_with_source(&mut self, name: &str) -> Option<(Image, bool)> {
        // `FILE:<path>`: a picture of a file on disk (a save's screenshot, `screen.dds`), the engine's loader reading
        // it itself.
        if let Some(path) = name
            .get(..5)
            .filter(|p| p.eq_ignore_ascii_case("file:"))
            .map(|_| &name[5..])
        {
            let path = normalize_file_picture_path(path);
            return std::fs::read(&path)
                .ok()
                .and_then(|b| decode_dds(&b))
                .map(|img| (img, false));
        }
        let exact = name.split('?').next().unwrap_or(name);
        let name = exact.to_ascii_lowercase();
        // A registered picture is found first, by the name up to its first dot (the engine's texture cache's rule).
        if let Some(registered) = &self.registered {
            let bare = name.split('.').next().unwrap_or(&name);
            if let Some(picture) = registered.lock().unwrap().get(bare) {
                return Some((picture.clone(), true));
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
            // The area map's mask (`mapmask`, which the movie erases the picture's border with) is in no archive the
            // game has here: left out, nothing is erased (the engine's missing-texture picture would erase it all).
            .or_else(|| {
                (name == "mapmask.dds").then(|| Image {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 0, 0, 0],
                })
            })
            .or_else(|| self.index.read("default_missing.dds").ok().and_then(|b| decode_dds(&b)))
            .map(|img| (img, false))
    }

    /// A picture by the file name a movie gives it, its case exact (the table's key is the sheet's text).
    pub fn image(&mut self, name: &str) -> Option<Image> {
        let entry = self.entries.get(name)?.clone();
        let cached = self.decoded.lock().unwrap().get(&entry.atlas).cloned();
        let atlas = cached.unwrap_or_else(|| {
            let decoded = self
                .index
                .read(&entry.atlas)
                .ok()
                .and_then(|b| decode_dds(&b))
                .map(Arc::new);
            let bytes = decoded.as_ref().map_or(0, |img| img.rgba.len());
            self.decoded
                .lock()
                .unwrap()
                .insert(entry.atlas.clone(), decoded.clone(), bytes);
            decoded
        })?;
        if atlas.width == 0 || atlas.height == 0 {
            return None;
        }
        let x0 = (entry.rect[0] * atlas.width as f32).round() as u32;
        let y0 = (entry.rect[1] * atlas.height as f32).round() as u32;
        let w = (entry.rect[2] * atlas.width as f32).round() as u32;
        let h = (entry.rect[3] * atlas.height as f32).round() as u32;
        let mut rgba = Vec::with_capacity((w as usize).saturating_mul(h as usize).saturating_mul(4));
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

/// The sheets in the order they load (`GUI::ScaleformManager::LoadAtlasDescriptors` 0x00515A70): among every `.xml`, a
/// name holding `atl_shared_` goes to the front of the atlases, one holding `atl_` to their end, one holding `ats_` to
/// its own list, and that list loads first.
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

/// A DDS's first level as RGBA: DXT1, DXT3 or DXT5, or uncompressed 16/24/32-bit formats.
pub fn decode_dds(d: &[u8]) -> Option<Image> {
    let img = paragon_formats::dds::decode(d, 0)?;
    Some(Image {
        width: img.width,
        height: img.height,
        rgba: img.rgba,
    })
}

pub fn query_size(name: &str) -> Option<(u32, u32)> {
    let size = |key: &str| {
        name.split(['?', '&'])
            .find_map(|part| part.strip_prefix(key))
            .and_then(|n| n.trim_end_matches('/').parse::<f32>().ok())
            .map(|n| n.round() as u32)
    };
    size("Width=").zip(size("Height="))
}

/// Strips Flash `?Width=...&Height=...` query suffixes from a `FILE:` image path and normalizes
/// directory separators for the host platform.
fn normalize_file_picture_path(raw: &str) -> String {
    let bare = raw.split('?').next().unwrap_or(raw);
    if cfg!(windows) {
        bare.replace('/', "\\")
    } else {
        bare.replace('\\', "/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_picture_path_preserves_host_separators_and_strips_query() {
        let normalized = normalize_file_picture_path("/tmp/saves/slot_1.dds?Width=320&Height=180");
        if cfg!(windows) {
            assert_eq!(normalized, "\\tmp\\saves\\slot_1.dds");
        } else {
            assert_eq!(normalized, "/tmp/saves/slot_1.dds");
        }
    }

    #[test]
    fn picture_for_stage_preserves_hires_registered_portraits() {
        let dir = std::env::temp_dir().join(format!("paragon_assets_atlas_reg_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let index = crate::Index::build(&dir, None, None).expect("empty index");
        let _ = std::fs::remove_dir_all(&dir);
        let mut reg = HashMap::new();
        reg.insert(
            "portrait_player0".to_owned(),
            Image {
                width: 320,
                height: 320,
                rgba: vec![255; 320 * 320 * 4],
            },
        );
        let mut atlases = Atlases {
            index: Arc::new(index),
            entries: Arc::default(),
            decoded: new_decoded_cache(),
            registered: Some(Arc::new(Mutex::new(reg))),
        };
        let (img, stage) = atlases
            .picture_for_stage("portrait_player0.dds?Width=76&Height=76", Some((146, 146)))
            .expect("registered portrait");
        assert_eq!((img.width, img.height), (320, 320));
        assert_eq!(stage, Some((76, 76)));

        // Without ?Width=&Height=, registered portraits still report their base stage size so Flash layout is unchanged.
        let (img, stage) = atlases
            .picture_for_stage("portrait_player0.dds", Some((146, 146)))
            .expect("registered portrait");
        assert_eq!((img.width, img.height), (320, 320));
        assert_eq!(stage, Some((146, 146)));
    }

    #[test]
    fn file_picture_loads_uncompressed_dds_from_disk() {
        let mut dds = vec![0u8; 128 + 4];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&1u32.to_le_bytes()); // height
        dds[16..20].copy_from_slice(&1u32.to_le_bytes()); // width
        dds[88..92].copy_from_slice(&32u32.to_le_bytes()); // 32-bit BGRA
        dds[128..132].copy_from_slice(&[0x10, 0x20, 0x30, 0xff]); // B, G, R, A
        let file = std::env::temp_dir().join(format!("paragon_gui_atlas_test_{}.dds", std::process::id()));
        std::fs::write(&file, &dds).expect("write temp dds");
        let query = format!("FILE:{}?Width=2&Height=2", file.display());
        let normalized = normalize_file_picture_path(&query[5..]);
        let decoded = std::fs::read(&normalized).ok().and_then(|b| decode_dds(&b));
        let _ = std::fs::remove_file(&file);
        let image = decoded.expect("decoded save screenshot dds");
        assert_eq!((image.width, image.height), (1, 1));
        assert_eq!(image.rgba, vec![0x30, 0x20, 0x10, 0xff]);
    }

    /// 0x00515A70: `ats_` first, the shared sheets next with the later listed first, then the rest as listed; a name
    /// holding the prefix anywhere counts, and only `.xml` files.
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

    /// 0x00515B82, 0x00515BA1, 0x00515BBA: `atl_shared_`, `atl_` and `ats_` are tried in turn and the first match alone
    /// places the name: one holding `atl_` and `ats_` is an atlas, one holding `ats_` and `atl_shared_` a shared one.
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

    fn read(sheets: &[&str]) -> AtlasReader {
        let mut reader = AtlasReader::default();
        for sheet in sheets {
            reader.read_sheet(sheet);
        }
        reader
    }

    /// 0x00526EF2: an `AtlasTexture` is the atlas of the pictures after it.
    #[test]
    fn an_atlas_texture_is_the_atlas_of_the_pictures_after_it() {
        let r = read(&[r#"<Atlas>
            <AtlasTexture Name="one.dds"/>
            <SourceTexture Name="a" OffsetAndScale="0 0 1 1"/>
            <AtlasTexture Name="two.dds"/>
            <SourceTexture Name="b" OffsetAndScale="0 0 1 1"/>
        </Atlas>"#]);
        assert_eq!(r.entry("a").unwrap().0, "one.dds");
        assert_eq!(r.entry("b").unwrap().0, "two.dds");
    }

    /// The atlases' list (+0x38) outlives a sheet: a picture before a sheet's first `AtlasTexture` is on the previous
    /// sheet's last.
    #[test]
    fn the_atlas_carries_over_to_the_next_sheet() {
        let r = read(&[
            r#"<AtlasTexture Name="first.dds"/><AtlasTexture Name="last.dds"/>"#,
            r#"<SourceTexture Name="early" OffsetAndScale="0 0 1 1"/>"#,
        ]);
        assert_eq!(r.entry("early").unwrap().0, "last.dds");
    }

    /// 0x00526FAE: before any `AtlasTexture` the index is -1, no atlas.
    #[test]
    fn a_picture_before_any_atlas_has_none() {
        let r = read(&[r#"<SourceTexture Name="a" OffsetAndScale="0 0 1 1"/>"#]);
        assert_eq!(r.entry("a").unwrap().0, "");
    }

    /// 0x00526FDA..0x00527034: a picture is filed by its name with the four numbers in order.
    #[test]
    fn a_source_texture_is_filed_with_its_four_numbers() {
        let r = read(&[
            r#"<AtlasTexture Name="x.dds"/><SourceTexture Name="Pic.dds" OffsetAndScale="0.125 0.25 0.5 0.75"/>"#,
        ]);
        assert_eq!(r.entry("Pic.dds"), Some(("x.dds", [0.125, 0.25, 0.5, 0.75])));
        assert_eq!(r.entry("pic.dds"), None);
    }

    /// 0x00526830 keeps the node already there on an equal name: the first picture stays, even across sheets.
    #[test]
    fn the_first_picture_of_a_name_stays() {
        let r = read(&[
            r#"<AtlasTexture Name="one.dds"/><SourceTexture Name="a" OffsetAndScale="1 1 1 1"/>"#,
            r#"<AtlasTexture Name="two.dds"/><SourceTexture Name="a" OffsetAndScale="2 2 2 2"/>"#,
        ]);
        assert_eq!(r.entry("a"), Some(("one.dds", [1.0; 4])));
    }

    /// FindOrDefault 0x00680000: a missing attribute is empty; no name files under "", no atlas name empties the atlas.
    #[test]
    fn a_missing_attribute_is_empty() {
        let r = read(&[r#"<AtlasTexture Name="x.dds"/><AtlasTexture/><SourceTexture OffsetAndScale="1 2 3 4"/>"#]);
        assert_eq!(r.entry(""), Some(("", [1.0, 2.0, 3.0, 4.0])));
    }

    /// 0x00526F8A: the numbers start 0 and a failed read leaves it and those after 0; no OffsetAndScale is all 0.
    #[test]
    fn numbers_not_read_stay_zero() {
        let r = read(&[r#"<SourceTexture Name="none"/>
            <SourceTexture Name="two" OffsetAndScale="  0.5   0.25 "/>
            <SourceTexture Name="gap" OffsetAndScale="1 - 3 4"/>"#]);
        assert_eq!(r.entry("none").unwrap().1, [0.0; 4]);
        assert_eq!(r.entry("two").unwrap().1, [0.5, 0.25, 0.0, 0.0]);
        assert_eq!(r.entry("gap").unwrap().1, [1.0, 0.0, 0.0, 0.0]);
    }

    /// `>> float` takes the number at the front and stops where its characters end; the read of what follows fails. A
    /// sign, a leading or trailing point and an exponent with digits are the number's.
    #[test]
    fn a_read_takes_the_numeric_prefix_only() {
        let r = read(&[r#"<SourceTexture Name="a" OffsetAndScale="0.5x 1 1 1"/>
            <SourceTexture Name="comma" OffsetAndScale="0.5,0.25 1 1"/>
            <SourceTexture Name="forms" OffsetAndScale="-.5 +2. 1e1 2.5e-1"/>"#]);
        assert_eq!(r.entry("a").unwrap().1, [0.5, 0.0, 0.0, 0.0]);
        assert_eq!(r.entry("comma").unwrap().1, [0.5, 0.0, 0.0, 0.0]);
        assert_eq!(r.entry("forms").unwrap().1, [-0.5, 2.0, 10.0, 0.25]);
    }

    /// The library's float reader takes the `e` and, with no digit after it, gives up the whole number: that read
    /// fails, its number stays 0 and so does every one after it.
    #[test]
    fn an_exponent_with_no_digit_fails_the_read() {
        let r = read(&[r#"<SourceTexture Name="first" OffsetAndScale="1e 2 3 4"/>
            <SourceTexture Name="second" OffsetAndScale="1 2e+ 3 4"/>"#]);
        assert_eq!(r.entry("first").unwrap().1, [0.0; 4]);
        assert_eq!(r.entry("second").unwrap().1, [1.0, 0.0, 0.0, 0.0]);
    }

    /// 0x004C0E10: the element names are matched exactly; others do nothing, a closing tag included.
    #[test]
    fn only_the_exact_element_names_count() {
        let r = read(&[r#"<AtlasTexture Name="x.dds"/>
            <atlastexture Name="lower.dds"/>
            <sourcetexture Name="a" OffsetAndScale="1 1 1 1"/>
            <SourceTextures Name="b" OffsetAndScale="1 1 1 1"/>
            <SourceTexture
                Name="c" OffsetAndScale="1 1 1 1"></SourceTexture>"#]);
        assert_eq!(r.entry("a"), None);
        assert_eq!(r.entry("b"), None);
        assert_eq!(r.entry("c"), Some(("x.dds", [1.0; 4])));
    }

    /// The parser hands StartElement each attribute whole and decoded: `Name` is not found inside another attribute's
    /// name, an entity is its character, and a `>` inside a quoted value is the value's and does not end the tag.
    #[test]
    fn an_attribute_is_matched_by_its_whole_name() {
        let r = read(&[
            r#"<SourceTexture SourceName="wrong" Name='r&amp;d' OffsetAndScale="1 1 1 1"/>
            <SourceTexture Name="a>b" OffsetAndScale="1 2 3 4"/>"#,
        ]);
        assert!(r.entry("wrong").is_none());
        assert_eq!(r.entry("r&d").unwrap().1, [1.0; 4]);
        assert_eq!(r.entry("a>b").unwrap().1, [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn mod_only_atlas_descriptors_enter_atlases_registry() {
        let dir = std::env::temp_dir().join(format!("paragon_assets_mod_atlas_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let mod_override = dir.join("mod_override");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();
        std::fs::create_dir_all(&mod_override).unwrap();

        let mut dds = vec![0u8; 128 + 4];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&1u32.to_le_bytes());
        dds[16..20].copy_from_slice(&1u32.to_le_bytes());
        dds[88..92].copy_from_slice(&32u32.to_le_bytes());
        dds[128..132].copy_from_slice(&[0x11, 0x22, 0x33, 0xff]); // BGRA -> RGBA [0x33, 0x22, 0x11, 0xff]
        std::fs::write(mod_override.join("atl_mod_sheet.dds"), &dds).unwrap();
        std::fs::write(
            mod_override.join("atl_mod_sheet_dat.xml"),
            br#"<Atlas><AtlasTexture Name="atl_mod_sheet.dds"/><SourceTexture Name="ModIcon.dds" OffsetAndScale="0 0 1 1"/></Atlas>"#,
        )
        .unwrap();

        let index = Arc::new(crate::Index::build(&game, None, None).expect("empty index"));
        index.add_override_folder("mod_ui", &mod_override);
        index.add_virtual_file(
            "mod_ui",
            "ats_virt_dat.xml",
            br#"<Atlas><AtlasTexture Name="atl_mod_sheet.dds"/><SourceTexture Name="VirtIcon.dds" OffsetAndScale="0 0 1 1"/></Atlas>"#.to_vec(),
        );

        let mut atlases = Atlases::new(index);
        assert_eq!(atlases.len(), 2);
        let disk_img = atlases.image("ModIcon.dds").expect("mod folder atlas entry");
        assert_eq!(disk_img.rgba, vec![0x33, 0x22, 0x11, 0xff]);
        let virt_img = atlases.image("VirtIcon.dds").expect("mod virtual atlas entry");
        assert_eq!(virt_img.rgba, vec![0x33, 0x22, 0x11, 0xff]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decode_dds_rejects_truncated_and_zero_sized_and_scaled_handles_zero() {
        assert!(decode_dds(b"DDS ").is_none());
        assert!(decode_dds(b"DDS \x00\x00\x00\x00short").is_none());

        let mut zero_dim = vec![0u8; 128];
        zero_dim[0..4].copy_from_slice(b"DDS ");
        zero_dim[88..92].copy_from_slice(&32u32.to_le_bytes());
        assert!(decode_dds(&zero_dim).is_none());

        let mut huge_dim = vec![0u8; 128];
        huge_dim[0..4].copy_from_slice(b"DDS ");
        huge_dim[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        huge_dim[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        huge_dim[88..92].copy_from_slice(&32u32.to_le_bytes());
        assert!(decode_dds(&huge_dim).is_none());

        let empty = Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        let scaled = empty.scaled(4, 4);
        assert_eq!((scaled.width, scaled.height, scaled.rgba.len()), (4, 4, 64));
        let to_zero = Image {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }
        .scaled(0, 4);
        assert_eq!((to_zero.width, to_zero.height, to_zero.rgba.len()), (0, 4, 0));
    }

    #[test]
    fn fresh_shares_decoded_sheet_cache() {
        let dir = std::env::temp_dir().join(format!("paragon_assets_atlas_share_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();

        let mut dds = vec![0u8; 128 + 4];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&1u32.to_le_bytes());
        dds[16..20].copy_from_slice(&1u32.to_le_bytes());
        dds[88..92].copy_from_slice(&32u32.to_le_bytes());
        dds[128..132].copy_from_slice(&[0x10, 0x20, 0x30, 0xff]);
        let index = Arc::new(crate::Index::build(&game, None, None).expect("empty index"));
        index.add_virtual_file("mod", "atl_shared_sheet.dds", dds);
        index.add_virtual_file(
            "mod",
            "atl_shared_sheet_dat.xml",
            br#"<Atlas><AtlasTexture Name="atl_shared_sheet.dds"/><SourceTexture Name="Icon.dds" OffsetAndScale="0 0 1 1"/></Atlas>"#.to_vec(),
        );

        let mut first = Atlases::new(index);
        let mut second = first.fresh();
        assert_eq!(first.image("Icon.dds").unwrap().rgba, vec![0x30, 0x20, 0x10, 0xff]);
        assert!(Arc::ptr_eq(&first.decoded, &second.decoded));
        assert_eq!(second.decoded.lock().unwrap().len(), 1);
        assert_eq!(second.image("Icon.dds").unwrap().rgba, vec![0x30, 0x20, 0x10, 0xff]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
