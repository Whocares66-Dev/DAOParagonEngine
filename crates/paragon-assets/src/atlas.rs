//! The game's interface pictures: texture atlases (`atl_<screen>_dxt5_00.dds`, with `_dat.xml` naming each picture's
//! rectangle), cut into the pictures the movies name (`MainMenu_I1C.dds`).

use crate::Index;
use crate::cache::LruCache;
use paragon_math::parse::wcstol;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Shared decoded-sheet LRU cache budget across all cloned/fresh [`Atlases`] handles (96 MiB ≈ six 2048×2048 sheets).
const DECODED_ATLAS_MAX_ENTRIES: usize = 64;
const DECODED_ATLAS_MAX_BYTES: usize = 96 * 1024 * 1024;
/// Shared decoded standalone-DDS icon LRU budget (e.g. `ico_*.dds`, `abi_*.dds` from `gui.erf`: 64×64 RGBA ≈ 16 KiB).
const DECODED_FILE_MAX_ENTRIES: usize = 512;
const DECODED_FILE_MAX_BYTES: usize = 16 * 1024 * 1024;
type DecodedAtlasCache = Arc<Mutex<LruCache<String, Option<Arc<Image>>>>>;

fn new_decoded_cache() -> DecodedAtlasCache {
    Arc::new(Mutex::new(LruCache::with_budget(
        DECODED_ATLAS_MAX_ENTRIES,
        DECODED_ATLAS_MAX_BYTES,
    )))
}

fn new_decoded_file_cache() -> DecodedAtlasCache {
    Arc::new(Mutex::new(LruCache::with_budget(
        DECODED_FILE_MAX_ENTRIES,
        DECODED_FILE_MAX_BYTES,
    )))
}

pub use paragon_formats::dds::Image;

/// Where a picture is: which atlas, and its rectangle in it as fractions (left, top, width, height; `OffsetAndScale`,
/// which the reader 0x00526E80 keeps with the sheet's index; it never reads `OriginalImageSize`).
#[derive(Clone, Debug)]
struct Entry {
    atlas: String,
    rect: [f32; 4],
}

/// What a console interface file's name starts with where it is installed, so it never stands in for the PC file of the
/// same name (`tools/install_controller_ui.py`). An atlas's takes the place of its `atl_`: the PC game loads every
/// `.xml` whose name holds that ([`load_order`]).
const CONSOLE_PREFIX: &str = "gp_";

/// Every picture of the install's atlases, cut out on demand.
#[derive(Clone)]
pub struct Atlases {
    index: Arc<Index>,
    /// Shared by the copies [`Atlases::fresh`] makes: the atlases' lists are read once.
    entries: Arc<HashMap<String, Entry>>,
    /// The console interface's pictures, whose names are the PC's own for other pictures; shared as `entries` is.
    console_entries: Arc<HashMap<String, Entry>>,
    /// Whether a name is looked for among the console's pictures before the PC's ([`Atlases::for_console`]).
    console: bool,
    /// Shared byte-bounded LRU of decoded DDS atlas sheets, preserved across [`Atlases::fresh`] and [`Clone`].
    decoded: DecodedAtlasCache,
    /// Shared byte-bounded LRU of decoded standalone DDS icons (`ico_*.dds`, `abi_*.dds`), preserved across clones.
    decoded_files: DecodedAtlasCache,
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
        let mut console = AtlasReader::default();
        for name in console_load_order(index.names()) {
            let Ok(bytes) = index.read(&name) else { continue };
            console.read_sheet(&String::from_utf8_lossy(&bytes));
        }
        for entry in console.entries.values_mut() {
            entry.atlas = console_sheet_file(&entry.atlas);
        }
        Self {
            index,
            entries: Arc::new(reader.entries),
            console_entries: Arc::new(console.entries),
            console: false,
            decoded: new_decoded_cache(),
            decoded_files: new_decoded_file_cache(),
            registered: None,
        }
    }

    /// Another over the same lists and shared decoded-sheet cache, read once (issue #93: every movie opened read them
    /// all again), with no host pictures registered.
    pub fn fresh(&self) -> Self {
        Self {
            index: self.index.clone(),
            entries: self.entries.clone(),
            console_entries: self.console_entries.clone(),
            console: false,
            decoded: self.decoded.clone(),
            decoded_files: self.decoded_files.clone(),
            registered: None,
        }
    }

    /// The same, for a console movie: its pictures are the console's where the console has one of the name.
    pub fn for_console(mut self) -> Self {
        self.console = true;
        self
    }

    /// Whether `name` (stripping any `?Width=...` query and extension) matches a live host-registered picture.
    pub fn is_registered(&self, name: &str) -> bool {
        let Some(registered) = &self.registered else {
            return false;
        };
        let exact = name.split('?').next().unwrap_or(name);
        let bare = exact.split('.').next().unwrap_or(exact).to_ascii_lowercase();
        registered.lock().unwrap().contains_key(&bare)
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
    /// A `?Width=<w>&Height=<h>` after the name is the engine's loader scaling the picture, each axis where the query
    /// gives it ([`query_dimensions`]).
    pub fn picture(&mut self, name: &str) -> Option<Image> {
        let (picture, _) = self.unsized_picture_with_source(name)?;
        let wanted = resolved_query_size(name, &picture);
        Some(match wanted {
            Some((w, h)) if w > 0 && h > 0 && (w, h) != (picture.width, picture.height) => picture.scaled(w, h),
            _ => picture,
        })
    }

    /// Resolves `img://<name>` for a Flash movie without CPU-resampling images down or up to logical stage pixels.
    ///
    /// When a logical stage size differs from the image's native dimensions (from `?Width=<w>&Height=<h>` or
    /// `registered_stage_size` for host-registered portraits), returns `(picture, Some((stage_w, stage_h)))` so the
    /// caller can wrap the original texels in a stage-sized bilinear-smoothed SWF and let the GPU sample once instead
    /// of discarding pixels or double-filtering. Registered targets also need the SWF at equal stage sizes because
    /// only a SWF bitmap definition binds to the live texture in Ruffle.
    pub fn picture_for_stage(
        &mut self,
        name: &str,
        registered_stage_size: Option<(u32, u32)>,
    ) -> Option<(Image, Option<(u32, u32)>)> {
        let (picture, from_registered) = self.unsized_picture_with_source(name)?;
        let wanted = resolved_query_size(name, &picture);
        let stage = wanted.or(if from_registered { registered_stage_size } else { None });
        match stage {
            Some((w, h)) if w > 0 && h > 0 && (from_registered || (w, h) != (picture.width, picture.height)) => {
                Some((picture, Some((w, h))))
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
            .or_else(|| self.file_image(&name))
            // The area map's mask (`mapmask`, which the movie erases the picture's border with) is in no archive the
            // game has here: left out, nothing is erased (the engine's missing-texture picture would erase it all).
            .or_else(|| {
                (name == "mapmask.dds").then(|| Image {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 0, 0, 0],
                })
            })
            .or_else(|| self.file_image("default_missing.dds"))
            .map(|img| (img, false))
    }

    /// Decodes a standalone `.dds` file (such as an item or ability icon in `gui.erf`), caching the RGBA pixels in
    /// the shared [`Self::decoded_files`] LRU across movie opens.
    fn file_image(&self, name: &str) -> Option<Image> {
        let cached = self.decoded_files.lock().unwrap().get(name).cloned();
        let img = cached.unwrap_or_else(|| {
            let decoded = self.index.read(name).ok().and_then(|b| decode_dds(&b)).map(Arc::new);
            let bytes = decoded.as_ref().map_or(0, |img| img.rgba.len());
            self.decoded_files
                .lock()
                .unwrap()
                .insert(name.to_owned(), decoded.clone(), bytes);
            decoded
        })?;
        Some((*img).clone())
    }

    /// A picture by the file name a movie gives it, its case exact (the table's key is the sheet's text).
    pub fn image(&mut self, name: &str) -> Option<Image> {
        let entry = self
            .console
            .then(|| self.console_entries.get(name))
            .flatten()
            .or_else(|| self.entries.get(name))?
            .clone();
        let cached = self.decoded.lock().unwrap().get(&entry.atlas).cloned();
        let atlas = cached.unwrap_or_else(|| {
            let decoded = self
                .index
                .read(&entry.atlas)
                .ok()
                .and_then(|b| decode_sheet(&entry.atlas, &b))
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

/// The console's sheets in the order they load: [`load_order`] of the names they have on the console.
fn console_load_order(names: impl Iterator<Item = String>) -> Vec<String> {
    let on_console = names
        .filter_map(|n| n.strip_prefix(CONSOLE_PREFIX).map(|rest| format!("atl_{rest}")))
        .filter(|n| n.ends_with("_dat.xml"));
    load_order(on_console)
        .into_iter()
        .map(|n| n.replacen("atl_", CONSOLE_PREFIX, 1))
        .collect()
}

/// The installed file of the atlas a console sheet names: the sheets write `.dds` (`atl_shared_dxt5_00.dds`) for what
/// the console's archive holds as `.xds`.
fn console_sheet_file(atlas: &str) -> String {
    let stem = atlas.strip_suffix(".dds").unwrap_or(atlas);
    let stem = stem.strip_prefix("atl_").unwrap_or(stem);
    format!("{CONSOLE_PREFIX}{stem}.xds")
}

/// An atlas's picture: an Xbox 360 texture by its name, else a DDS.
fn decode_sheet(file: &str, bytes: &[u8]) -> Option<Image> {
    if file.ends_with(".xds") {
        paragon_formats::xds::decode(bytes)
    } else {
        decode_dds(bytes)
    }
}

/// A DDS's first level as RGBA: DXT1, DXT3 or DXT5, or uncompressed 16/24/32-bit formats.
pub fn decode_dds(d: &[u8]) -> Option<Image> {
    paragon_formats::dds::decode(d, 0)
}

/// The width and height a picture's name asks for, as `GUI::ScaleformManager::LoadImage` (0x00516A20) reads them. From
/// the name's first `?` on (one that is not its first character) the exe looks for the literal `?Width=` and the
/// literal `&Height=`, reads the integer after each (`ECString::WideToLongSigned` 0x004C0950, a `wcstol` that stops at
/// the first character past the digits) and takes an axis only where its number is above 0. The width is so the
/// query's first parameter and the height a later one: `?Height=12` and `?Height=12&Width=8` ask for neither.
pub fn query_dimensions(name: &str) -> (Option<u32>, Option<u32>) {
    let Some(query) = name.find('?').filter(|&at| at > 0) else {
        return (None, None);
    };
    let size = |key: &str| {
        let after = query + name[query..].find(key)? + key.len();
        u32::try_from(wcstol(&name[after..])).ok().filter(|&n| n > 0)
    };
    (size("?Width="), size("&Height="))
}

pub fn query_size(name: &str) -> Option<(u32, u32)> {
    let (w, h) = query_dimensions(name);
    w.zip(h)
}

pub fn resolved_query_size(name: &str, picture: &Image) -> Option<(u32, u32)> {
    let (w, h) = query_dimensions(name);
    (w.is_some() || h.is_some()).then(|| (w.unwrap_or(picture.width), h.unwrap_or(picture.height)))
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

    fn one_pixel_dds(bgra: [u8; 4]) -> Vec<u8> {
        let mut dds = vec![0u8; 128];
        dds[..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&1u32.to_le_bytes());
        dds[16..20].copy_from_slice(&1u32.to_le_bytes());
        dds[88..92].copy_from_slice(&32u32.to_le_bytes());
        dds.extend(bgra);
        dds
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
        let mut atlases = Atlases::new(Arc::new(index)).with_registered(Arc::new(Mutex::new(reg)));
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

        for side in [320, 480] {
            let url = format!("portrait_player0.dds?Width={side}&Height={side}");
            let (img, stage) = atlases.picture_for_stage(&url, Some((146, 146))).expect("live target");
            assert_eq!((img.width, img.height), (320, 320));
            assert_eq!(stage, Some((side, side)));
        }
    }

    #[test]
    fn file_picture_loads_save_screenshots_with_either_separator_and_scales_to_the_query() {
        let dir = std::env::temp_dir().join(format!("paragon-screenshot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("screen.dds");
        std::fs::write(&file, one_pixel_dds([0x10, 0x20, 0x30, 0xff])).unwrap();
        let mut atlases = Atlases::new(Arc::new(Index::build(&dir, None, None).unwrap()));
        for (separator, query, side) in [
            ("/", "", 1),
            ("\\", "?Width=2&Height=2", 2),
            ("/", "?Width=2&Height=2", 2),
        ] {
            let path = file.to_string_lossy().replace(['/', '\\'], separator);
            let image = atlases
                .picture(&format!("FILE:{path}{query}"))
                .expect("save screenshot");
            assert_eq!((image.width, image.height), (side, side));
            assert_eq!(image.rgba, [0x30, 0x20, 0x10, 0xff].repeat((side * side) as usize));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// LoadAtlasDescriptors (0x00515A70) searches anywhere in XML names for atl_shared_, atl_,
    /// then ats_. ATS loads first, shared atlases load in reverse order and the rest in listed order.
    #[test]
    fn sheets_load_by_the_first_matching_marker() {
        for (names, expected) in [
            (
                &[
                    "atl_map_dxt5_00_dat.xml",
                    "atl_shared_a_dat.xml",
                    "other.xml",
                    "atl_shared_b_dat.xml",
                    "x_ats_one.xml",
                    "atl_hud_dxt1_00_dat.xml",
                    "atl_map_dxt5_00.dds",
                ][..],
                &[
                    "x_ats_one.xml",
                    "atl_shared_b_dat.xml",
                    "atl_shared_a_dat.xml",
                    "atl_map_dxt5_00_dat.xml",
                    "atl_hud_dxt1_00_dat.xml",
                ][..],
            ),
            (&["atl_hud.dds", "atl_hud.xml", "ats_a.gfx"], &["atl_hud.xml"]),
            (
                &["atl_a.xml", "atl_shared_1.xml", "atl_shared_2.xml", "atl_shared_3.xml"],
                &["atl_shared_3.xml", "atl_shared_2.xml", "atl_shared_1.xml", "atl_a.xml"],
            ),
            (
                &["atl_c.xml", "atl_a.xml", "atl_b.xml"],
                &["atl_c.xml", "atl_a.xml", "atl_b.xml"],
            ),
            (
                &["ats_z.xml", "ats_a.xml", "ats_m.xml"],
                &["ats_z.xml", "ats_a.xml", "ats_m.xml"],
            ),
            (
                &["ats_first.xml", "atl_ats_x.xml", "atl_a.xml", "ats_atl_shared_y.xml"],
                &["ats_first.xml", "ats_atl_shared_y.xml", "atl_ats_x.xml", "atl_a.xml"],
            ),
            (
                &["atl_a.xml", "atl_shared_s.xml", "ats_b.xml", "atl_c.xml", "ats_d.xml"],
                &["ats_b.xml", "ats_d.xml", "atl_shared_s.xml", "atl_a.xml", "atl_c.xml"],
            ),
            (
                &["gui_ats_x.xml", "my_atl_y.xml", "z_atl_shared_w.xml"],
                &["gui_ats_x.xml", "z_atl_shared_w.xml", "my_atl_y.xml"],
            ),
            (&["other.xml", "at_l.xml", "atlas.xml"], &[]),
        ] {
            assert_eq!(
                load_order(names.iter().copied().map(String::from)),
                expected,
                "{names:?}"
            );
        }
    }

    fn read(sheets: &[&str]) -> AtlasReader {
        let mut reader = AtlasReader::default();
        for sheet in sheets {
            reader.read_sheet(sheet);
        }
        reader
    }

    /// StartElement (0x00526E80) uses the last atlas even across sheets. The first insertion
    /// wins on an exact name (0x00526830). Missing attributes default to empty (0x00680000).
    #[test]
    fn a_picture_keeps_the_atlas_current_at_its_first_definition() {
        let r = read(&[
            r#"<Atlas>
                <SourceTexture Name="before"/>
                <AtlasTexture Name="one.dds"/>
                <SourceTexture Name="Pic.dds" OffsetAndScale="0.125 0.25 0.5 0.75"/>
                <AtlasTexture Name="two.dds"/>
                <SourceTexture Name="b" OffsetAndScale="0 0 1 1"/>
            </Atlas>"#,
            r#"<Atlas>
                <SourceTexture Name="early"/>
                <SourceTexture Name="Pic.dds" OffsetAndScale="2 2 2 2"/>
                <AtlasTexture/>
                <SourceTexture OffsetAndScale="1 2 3 4"/>
            </Atlas>"#,
        ]);
        for (name, sheet, rect) in [
            ("before", "", [0.; 4]),
            ("Pic.dds", "one.dds", [0.125, 0.25, 0.5, 0.75]),
            ("b", "two.dds", [0., 0., 1., 1.]),
            ("early", "two.dds", [0.; 4]),
            ("", "", [1., 2., 3., 4.]),
        ] {
            assert_eq!(r.entry(name), Some((sheet, rect)), "{name}");
        }
        assert_eq!(r.entry("pic.dds"), None);
    }

    /// StartElement (0x00526E80) extracts four floats into a zeroed rectangle.
    /// A failed extraction leaves that component and all following ones zero.
    #[test]
    fn offset_and_scale_stop_at_the_first_failed_extraction() {
        for (text, expected) in [
            ("  0.5   0.25 ", [0.5, 0.25, 0., 0.]),
            ("1 - 3 4", [1., 0., 0., 0.]),
            ("0.5x 1 1 1", [0.5, 0., 0., 0.]),
            ("0.5,0.25 1 1", [0.5, 0., 0., 0.]),
            ("-.5 +2. 1e1 2.5e-1", [-0.5, 2., 10., 0.25]),
            ("1e 2 3 4", [0.; 4]),
            ("1 2e+ 3 4", [1., 0., 0., 0.]),
        ] {
            let xml = format!(r#"<SourceTexture Name="a" OffsetAndScale="{text}"/>"#);
            assert_eq!(read(&[&xml]).entry("a").unwrap().1, expected, "{text}");
        }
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

        let dds = one_pixel_dds([0x11, 0x22, 0x33, 0xff]);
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

    /// The console's `Inventory_I4B.dds` is another picture than the PC's: each kind of movie gets its own.
    #[test]
    fn console_movies_get_the_consoles_pictures_and_pc_movies_never_do() {
        let dir = std::env::temp_dir().join(format!("paragon_assets_console_atlas_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();
        let index = Arc::new(crate::Index::build(&game, None, None).expect("empty index"));
        index.add_virtual_file("ui", "atl_shared_dxt5_00.dds", one_pixel_dds([0x10, 0x20, 0x30, 0xff]));
        index.add_virtual_file(
            "ui",
            "atl_shared_dxt5_dat.xml",
            br#"<AtlasTexture Name="atl_shared_dxt5_00.dds"/><SourceTexture Name="Both.dds" OffsetAndScale="0 0 1 1"/>
            <SourceTexture Name="Pc.dds" OffsetAndScale="0 0 1 1"/>"#
                .to_vec(),
        );
        // One `k_8_8_8_8` pixel, untiled, no bytes swapped.
        let mut xds = vec![0x40, 0x50, 0x60, 0xff];
        for dword in [0, 0, 0, 0, 0, 0, 0, 1 << 22, 6, 0, 0, 0, 0u32] {
            xds.extend(dword.to_be_bytes());
        }
        index.add_virtual_file("ui", "gp_shared_dxt5_00.xds", xds);
        index.add_virtual_file(
            "ui",
            "gp_shared_dxt5_dat.xml",
            br#"<AtlasTexture Name="atl_shared_dxt5_00.dds"/><SourceTexture Name="Both.dds" OffsetAndScale="0 0 1 1"/>
            <SourceTexture Name="Console.dds" OffsetAndScale="0 0 1 1"/>"#
                .to_vec(),
        );
        let (pc_pixel, console_pixel) = (vec![0x30, 0x20, 0x10, 0xff], vec![0x60, 0x50, 0x40, 0xff]);

        let pc = &mut Atlases::new(index);
        let console = &mut pc.fresh().for_console();
        let mut pixels = |name| [&mut *pc, &mut *console].map(|a| a.image(name).map(|i| i.rgba));
        assert_eq!(
            pixels("Both.dds"),
            [Some(pc_pixel.clone()), Some(console_pixel.clone())]
        );
        assert_eq!(pixels("Pc.dds"), [Some(pc_pixel.clone()), Some(pc_pixel)]);
        assert_eq!(pixels("Console.dds"), [None, Some(console_pixel)]);
        assert_eq!(
            console.fresh().image("Console.dds"),
            None,
            "a fresh one is a PC movie's"
        );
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

        let dds = one_pixel_dds([0x10, 0x20, 0x30, 0xff]);
        let index = Arc::new(crate::Index::build(&game, None, None).expect("empty index"));
        index.add_virtual_file("mod", "atl_shared_sheet.dds", dds);
        index.add_virtual_file(
            "mod",
            "atl_shared_sheet_dat.xml",
            br#"<Atlas><AtlasTexture Name="atl_shared_sheet.dds"/><SourceTexture Name="Icon.dds" OffsetAndScale="0 0 1 1"/></Atlas>"#.to_vec(),
        );

        let mut first = Atlases::new(index.clone());
        let mut second = first.fresh();
        assert_eq!(first.image("Icon.dds").unwrap().rgba, vec![0x30, 0x20, 0x10, 0xff]);
        // The second movie can still use the decoded sheet after its source disappears.
        assert!(index.remove_virtual_file("mod", "atl_shared_sheet.dds"));
        drop(first);
        assert_eq!(second.image("Icon.dds").unwrap().rgba, vec![0x30, 0x20, 0x10, 0xff]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `GUI::ScaleformManager::LoadImage` (0x00516A20): the width is read after the literal `?Width=` and the height
    /// after the literal `&Height=`, each an integer (`wcstol`) taken where it is above 0, and an axis the query does
    /// not give stays the picture's own.
    #[test]
    fn single_axis_query_overrides_preserve_native_other_axis() {
        assert_eq!(query_dimensions("icon.dds"), (None, None));
        assert_eq!(query_dimensions("Width=12.dds"), (None, None));
        assert_eq!(query_dimensions("icon.dds?Width=64"), (Some(64), None));
        assert_eq!(query_dimensions("icon.dds?Width=64&Height=0"), (Some(64), None));
        assert_eq!(query_dimensions("icon.dds?Width=-4&Height=48"), (None, Some(48)));
        // The height is looked for as `&Height=` and the width as `?Width=`: neither is found the other way round.
        assert_eq!(query_dimensions("icon.dds?Height=32/"), (None, None));
        assert_eq!(query_dimensions("icon.dds?Height=32&Width=64"), (None, None));
        assert_eq!(query_dimensions("icon.dds?Async=1&Height=32/"), (None, Some(32)));
        // An integer is read as far as its digits go: no fraction, no rounding.
        assert_eq!(query_dimensions("icon.dds?Width=12.7&Height=7.9"), (Some(12), Some(7)));
        assert_eq!(query_dimensions("icon.dds?Width=abc&Height="), (None, None));
        // A `?` that opens the name starts no query.
        assert_eq!(query_dimensions("?Width=64&Height=32"), (None, None));
        assert_eq!(query_size("icon.dds?Width=64"), None);
        assert_eq!(query_size("icon.dds?Width=64&Height=32"), Some((64, 32)));

        let dir = std::env::temp_dir().join(format!("paragon_assets_single_axis_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();

        let mut dds = vec![0u8; 128];
        dds[..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&4u32.to_le_bytes());
        dds[16..20].copy_from_slice(&8u32.to_le_bytes());
        dds[88..92].copy_from_slice(&32u32.to_le_bytes());
        dds.extend(std::iter::repeat_n(0xffu8, 8 * 4 * 4));

        let index = Arc::new(crate::Index::build(&game, None, None).expect("empty index"));
        index.add_virtual_file("mod", "rect.dds", dds);
        let mut atlases = Atlases::new(index);

        let w_only = atlases.picture("rect.dds?Width=16").expect("width only");
        assert_eq!((w_only.width, w_only.height), (16, 4));
        let h_only = atlases.picture("rect.dds?Async=0&Height=12").expect("height only");
        assert_eq!((h_only.width, h_only.height), (8, 12));
        let h_first = atlases
            .picture("rect.dds?Height=12")
            .expect("a height the loader does not find");
        assert_eq!((h_first.width, h_first.height), (8, 4));
        let w_zero_h = atlases.picture("rect.dds?Width=6&Height=0").expect("zero height");
        assert_eq!((w_zero_h.width, w_zero_h.height), (6, 4));

        let (img, stage) = atlases
            .picture_for_stage("rect.dds?Width=4", None)
            .expect("stage downscale width");
        assert_eq!((img.width, img.height), (8, 4));
        assert_eq!(stage, Some((4, 4)));

        // Upscaled stage queries also keep original texels so the GPU bilinear-samples once instead of double-filtering.
        let (img, stage) = atlases
            .picture_for_stage("rect.dds?Width=16&Height=8", None)
            .expect("stage upscale");
        assert_eq!((img.width, img.height), (8, 4));
        assert_eq!(stage, Some((16, 8)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
