//! Dragon Age: Origins install index, file format readers/writers (pure Rust over `paragon-formats`),
//! with optional PhysX collision and FFmpeg Bink video decoding through `paragon-native`.

use std::path::Path;

#[cfg(feature = "native")]
pub use paragon_native::{
    Collision, ControllerMove, ControllerMoved, Decoded, Geometry, Hit, SweepHit, TreeActor, TreeObject, Video,
    VideoInfo,
};
pub mod player_profile;
pub mod profile;
pub mod save;
mod sound;
pub use sound::{AreaSound, MusicRegion};
mod face;
pub use face::{Face, FaceActor, FaceBone, FaceSet};
mod gad;
pub use gad::Gad;
pub use player_profile::{Profile, ProfileAchievement};
mod frame_effect;
pub use frame_effect::{
    BindSubject, Event as FrameEffectEvent, Filter as FrameEffectFilter, FrameEffectFile,
    Instruction as FrameEffectInstruction, Resource as FrameEffectResource, ResourceKind as FrameEffectResourceKind,
    Stage as FrameEffectStage, read_frame_effects,
};
mod effect;
pub use effect::{
    AgeKey, Attachment, ClipEvent, Effect, EffectExport, EffectItem, EffectLight, EffectRow, Emitter, RemoteMaterial,
    SpawnVolume, Splat, clip_events,
};
mod physics;
pub use physics::{PhysicsShape, ShapeKind, physics_object_get_groups_mask, physics_shapes};

mod game_types;
mod install;
mod render_types;
pub use game_types::*;
pub use render_types::*;

/// A failure reported by the install index, format readers, or native PhysX/video backend.
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

#[cfg(feature = "native")]
impl From<paragon_native::Error> for Error {
    fn from(error: paragon_native::Error) -> Self {
        Self(error.0)
    }
}

impl Error {
    /// What an error message begins with when a resource file exists on disk but its open or read failed.
    pub const READ_ERROR_PREFIX: &'static str = "read error: ";

    /// Whether this is such a file that could not be read, as against one that is not there or does not parse. A caller
    /// treating a failed read as "absent" would hide it (an item's .uti unread leaves the creature without its armour).
    pub fn is_read_error(&self) -> bool {
        self.0.starts_with(Self::READ_ERROR_PREFIX)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// An install's index, and what Paragon's own readers keep of it ([`Index::kept`]).
pub struct Index(install::InstallIndex, Kept);

/// Values made of an install by Paragon's own readers (paragon-data's tables), one of a type, dropped with the index.
#[derive(Default)]
struct Kept(std::sync::Mutex<Vec<std::sync::Arc<dyn std::any::Any + Send + Sync>>>);

impl Index {
    /// The value of type `T` kept on this install, made by `make` the first time it is asked for, the same one
    /// after. `make` runs under the lock that guards the kept values, so it asks for no other kept value.
    pub fn kept<T: std::any::Any + Send + Sync>(&self, make: impl FnOnce() -> T) -> std::sync::Arc<T> {
        let mut kept = self.1.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = kept
            .iter()
            .find_map(|value| std::sync::Arc::clone(value).downcast::<T>().ok())
        {
            return found;
        }
        let made = std::sync::Arc::new(make());
        kept.push(made.clone());
        made
    }
}

/// The player's Documents folder as the game finds it (on Windows, `SHGetKnownFolderPath(FOLDERID_Documents)`
/// following redirections such as OneDrive's; on macOS/Unix, `$HOME/Documents`).
pub fn documents_folder() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        #[repr(C)]
        struct Guid {
            data1: u32,
            data2: u16,
            data3: u16,
            data4: [u8; 8],
        }
        // FOLDERID_Documents {FDD39AD0-238F-46AF-ADB4-6C85480369C7}
        const FOLDERID_DOCUMENTS: Guid = Guid {
            data1: 0xFDD3_9AD0,
            data2: 0x238F,
            data3: 0x46AF,
            data4: [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7],
        };
        #[link(name = "shell32")]
        #[link(name = "ole32")]
        unsafe extern "system" {
            fn SHGetKnownFolderPath(
                rfid: *const Guid,
                flags: u32,
                token: *mut std::ffi::c_void,
                out: *mut *mut u16,
            ) -> i32;
            fn CoTaskMemFree(pv: *mut std::ffi::c_void);
        }
        let mut raw: *mut u16 = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_DOCUMENTS, 0, std::ptr::null_mut(), &mut raw) };
        let out = if hr >= 0 && !raw.is_null() {
            let mut len = 0usize;
            while unsafe { *raw.add(len) } != 0 {
                len += 1;
            }
            let wide = unsafe { std::slice::from_raw_parts(raw, len) };
            let os = OsString::from_wide(wide);
            (!os.is_empty()).then(|| std::path::PathBuf::from(os))
        } else {
            None
        };
        if !raw.is_null() {
            unsafe { CoTaskMemFree(raw.cast()) };
        }
        out
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(|h| std::path::PathBuf::from(h).join("Documents"))
    }
}

/// The player's profile, the one folder the game keeps its settings, characters and saves in: `BioWare\Dragon Age`
/// under the Documents folder ([`documents_folder`]); PARAGON_DOCUMENTS names another in its place (a test's scratch
/// profile).
pub fn profile_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("PARAGON_DOCUMENTS")
        .map(std::path::PathBuf::from)
        .or_else(|| documents_folder().map(|d| d.join("BioWare").join("Dragon Age")))
}

/// An add-in AddIns.xml lists (what the add-in manager's `AddInRecord` holds): its name and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddInRecord {
    /// The record's name (+0x1C): "PRC_CP1_Cailan".
    pub name: String,
    /// Its title in the game's language (`AddInRecord::GetLocalizedText` 0x005EDEE0): the Title's
    /// text in the Locale, en-us's for a Locale it has no slot for, never the DefaultText; empty where it has none.
    pub title: String,
}

impl Index {
    /// Reads an install: every source, every archive's directory, in the game's order.
    /// `cache` keeps the directories between runs (seconds saved each start).
    pub fn build(game: &Path, documents: Option<&Path>, cache: Option<&Path>) -> Result<Self> {
        Self::build_with_copies(game, documents, cache, None)
    }

    /// [`Index::build`] with a local folder of plain copies of encrypted/compressed archives.
    pub fn build_with_copies(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
    ) -> Result<Self> {
        let _phase = profile::phase("core Index::build");
        let options = install::Options {
            campaign: campaign(),
            language: language(),
            voice: voice(),
            textures: texture_folder().to_owned(),
            plugins: None,
            cache: cache.map(Path::to_path_buf),
            archive_copies: copies.map(Path::to_path_buf),
        };
        let inner = install::InstallIndex::build_with_options(game, documents, options).map_err(Error)?;
        Ok(Self(inner, Kept::default()))
    }

    /// Whether an add-in is installed, enabled in AddIns.xml and wholly readable:
    /// what the scripts' GetPRCEnabled and IsPackageLoaded ask. `uid` in any case ("DAO_PRC_CP_1").
    pub fn whole(&self, uid: &str) -> bool {
        self.0.whole(uid)
    }

    /// How many add-ins AddIns.xml lists (the exe's add-in manager's list, which `IsPRCAvailable` counts).
    pub fn addin_count(&self) -> u32 {
        self.0.addin_count()
    }

    /// The add-ins AddIns.xml lists, in its order (the add-in manager's records, which the credits' entries walk,
    /// 0x0064D7A0): each one's name (the record's +0x1C) and title in the game's language ([`language`]).
    pub fn addins(&self) -> Vec<AddInRecord> {
        self.addins_in(&language())
    }

    /// [`Index::addins`] with the options' Locale given.
    pub fn addins_in(&self, locale: &str) -> Vec<AddInRecord> {
        self.0
            .addins()
            .iter()
            .map(|entry| AddInRecord {
                name: entry.name.clone(),
                title: entry.title_in(locale).to_owned(),
            })
            .collect()
    }

    /// Every resource's name, lower case, sorted.
    pub fn names(&self) -> impl Iterator<Item = String> + '_ {
        self.0.names().map(str::to_owned)
    }

    /// Whether [`Index::read`] finds a copy of the resource to read (the read itself can still fail).
    pub fn has(&self, name: &str) -> bool {
        self.0.has(name)
    }

    /// The path of the first copy the game takes that is a file of its own (a Bink movie: the engine finds those among
    /// its folder sources, never in an archive).
    pub fn file(&self, name: &str) -> Option<std::path::PathBuf> {
        self.0.file(name)
    }

    /// The bytes of the copy the game takes (a level's own copies count).
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let _phase = profile::phase("core Index::read");
        self.0.read(name).map_err(|e| Error(e.to_string()))
    }

    /// The bytes of the copy the game takes with no plugin override installed.
    pub fn read_shipped(&self, name: &str) -> Result<Vec<u8>> {
        self.0.read_shipped(name).map_err(|e| Error(e.to_string()))
    }

    /// The table files whose names start with `prefix` (any case), in the order the game lists them.
    pub fn prefix_files(&self, prefix: &str) -> Result<Vec<String>> {
        Ok(self.0.prefixed(prefix))
    }

    /// The files of a type (`extension` with its dot, any case: ".map"), in the order the game lists them.
    pub fn listed_files(&self, extension: &str) -> Result<Vec<String>> {
        Ok(self.0.listed(extension))
    }

    pub(crate) fn talk_table_order(&self) -> Vec<(String, bool)> {
        self.0.talk_table_order()
    }

    pub(crate) fn read_text_copy(&self, name: &str) -> Result<Vec<u8>> {
        self.0.read_text_copy(name).map_err(|e| Error(e.to_string()))
    }
}

/// The texture quality set ([`set_texture_quality`]).
pub fn texture_quality() -> i32 {
    TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed)
}

/// The texture quality option (`VideoOptions.TexturePack`, 0 to 2; the game's `g_textureQuality`, set by
/// `SetTextureQuality` 0x00459060 from `EclipseGame::InitializeGraphics`). 2, the file's default, until set.
static TEXTURE_QUALITY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(2);

/// Sets the texture quality. Set it before the index is built (it chooses the folder) and before textures are decoded
/// (it chooses the mips skipped).
pub fn set_texture_quality(quality: i32) {
    TEXTURE_QUALITY.store(quality, std::sync::atomic::Ordering::Relaxed);
}

static LANGUAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static VOICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static CAMPAIGN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Sets the language ("de-de"); an empty one is "en-us".
pub fn set_language(language: &str) {
    *LANGUAGE.lock().unwrap() = Some(language.trim().to_owned()).filter(|l| !l.is_empty());
}

/// The language the index is built for: "en-us" until set.
pub fn language() -> String {
    LANGUAGE.lock().unwrap().clone().unwrap_or_else(|| "en-us".into())
}

/// Sets the voice's language ("en-us"); an empty one is the [`language`]'s.
pub fn set_voice(voice: &str) {
    *VOICE.lock().unwrap() = Some(voice.trim().to_owned()).filter(|l| !l.is_empty());
}

/// The language whose voice folders (`audio\vo\<voice>`) the game plays: the one set, else the [`language`]'s.
pub fn voice() -> String {
    VOICE.lock().unwrap().clone().unwrap_or_else(language)
}

/// The two languages the game plays in, as `EclipseGame::SetUpFileAliases` (0x0040F000) settles them at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Languages {
    /// The text's (the options' Locale, +0x118): the talk tables and the locale folders.
    pub locale: String,
    /// The voice's (the options' VOLanguage, +0x140): the voice folders.
    pub voice: String,
}

/// The languages `EclipseGame::SetUpFileAliases` (0x0040F000) settles on.
pub fn settled_languages(game: &Path, locale: &str, voice: &str, setup: &str) -> Languages {
    let (locale, voice) = install::settled_languages(game, locale, voice, setup);
    Languages { locale, voice }
}

/// The language the game's setup recorded (`Language::ReadInstalledCode` 0x00402270 and `CodeToLocaleName` 0x00402390),
/// as its code ("de-de"); empty where there is none.
pub fn setup_language() -> String {
    #[cfg(windows)]
    {
        const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
        const RRF_RT_REG_SZ: u32 = 0x0000_0002;
        const RRF_SUBKEY_WOW6432KEY: u32 = 0x0001_0000;
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegGetValueW(
                hkey: usize,
                sub_key: *const u16,
                value: *const u16,
                flags: u32,
                data_type: *mut u32,
                data: *mut std::ffi::c_void,
                data_bytes: *mut u32,
            ) -> i32;
        }
        let sub_key: Vec<u16> = "SOFTWARE\\BioWare\\Dragon Age\0".encode_utf16().collect();
        let value_name: Vec<u16> = "Language\0".encode_utf16().collect();
        let mut buf = [0u16; 129];
        let mut bytes = ((buf.len() - 1) * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                sub_key.as_ptr(),
                value_name.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 || bytes == 0 {
            return String::new();
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let raw = String::from_utf16_lossy(&buf[..len]);
        install::setup_language_code(&raw).to_owned()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

/// Sets the campaign ("Single Player", "Awakening" as AddIns.xml's ExtendedModuleUID names it; empty for none).
pub fn set_campaign(campaign: &str) {
    *CAMPAIGN.lock().unwrap() = Some(campaign.to_owned());
}

/// The campaign the index is built for: "Single Player" until set.
pub fn campaign() -> String {
    CAMPAIGN
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| "Single Player".into())
}

/// The folder of `packages\core\textures` the quality reads: "high" at 2, "medium" otherwise.
pub fn texture_folder() -> &'static str {
    if TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed) == 2 {
        "high"
    } else {
        "medium"
    }
}

/// The mips the quality drops from the top of every texture: one at quality 0, none otherwise.
pub fn mip_skip() -> u32 {
    u32::from(TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed) == 0)
}

/// The side the loader's mip skip leaves of a DDS file's largest picture, as `Picture::decode`'s `side_most` (0: the
/// largest, nothing skipped). The block-compressed loader stops dropping while a halved side is not a multiple of 4
/// (0x0084BFA0's loop; an uncompressed file is taken alike, INFERRED: that loader, 0x0084B0xx's variants, is unread).
pub(crate) fn skipped_side(dds: &[u8], skip: u32) -> u32 {
    let word = |at: usize| {
        dds.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(height), Some(width)) = (word(12), word(16)) else {
        return 0;
    };
    let mut side = height.max(width);
    let (mut h, mut w) = (height, width);
    for _ in 0..skip {
        let (nh, nw) = (h / 2, w / 2);
        if nh == 0 || nw == 0 || nh % 4 != 0 || nw % 4 != 0 {
            break;
        }
        (h, w, side) = (nh, nw, nh.max(nw));
    }
    if (h, w) == (height, width) { 0 } else { side }
}

#[cfg(test)]
mod morph_config_tests {
    use super::MorphConfig;

    fn entries(config: &MorphConfig, kind: &str, race_gender: u8) -> Vec<String> {
        config.list(kind, race_gender).to_vec()
    }

    /// `HandleEndElement` (0x007FF990): a closing tag pops the innermost open element, so the elements after it are
    /// read against its parent again. After `</human_male>` a sibling `human_female` is read under `heads` (a race
    /// element is taken only under a list, 0x00800B20); after `</heads>`, `hair_colors` is read under `morph_config` (a
    /// list for all is taken only under the root, 6).
    #[test]
    fn a_closing_tag_returns_to_the_parent_element() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male><resource name="a"/></human_male>
                    <human_female><resource name="b"/></human_female>
                </heads>
                <hair_colors><resource name="c"/></hair_colors>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a"]);
        assert_eq!(entries(&config, "heads", 1), ["b"]);
        assert_eq!(entries(&config, "hair_colors", 0), ["c"]);
    }

    /// `HandleEndElement` (0x007FF990) pops one element whatever closes: an element `HandleElement` does not know still
    /// pushes one (0x16, when nothing else was pushed), so its closing tag pops only it and the list it sits in is
    /// still the open one. The resource after it is the list's, and the list after the list is read under the root.
    #[test]
    fn a_closing_tag_pops_only_the_innermost_element() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male>
                        <resource name="a"/>
                        <unknown><other/></unknown>
                        <resource name="b"/>
                    </human_male>
                </heads>
                <skins><resource name="s"/></skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a", "b"]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `EndElementCallback` (0x007FFA60) hands every closing tag to `HandleEndElement` (0x007FF990), whatever it
    /// closes: a `resource` (self-closed or not), an unknown element two deep, a race, a list. Each pops one element,
    /// so the resources after each are read against the same race, the next race under the same list, and the list
    /// after it under the root.
    #[test]
    fn every_closing_tag_pops_one_element_whatever_it_closes() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <dwarf_male>
                        <resource name="a" cut="0"></resource>
                        <resource name="b" cut="0"/>
                        <unknown><deeper><deepest/></deeper></unknown>
                        <resource name="c" cut="0"/>
                    </dwarf_male>
                    <dwarf_female><resource name="d" cut="0"/></dwarf_female>
                </hairs>
                <tattoos><resource name="t"/></tattoos>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 2), ["a", "b", "c"]);
        assert_eq!(entries(&config, "hairs", 3), ["d"]);
        assert_eq!(entries(&config, "tattoos", 0), ["t"]);
    }

    /// The parser that calls `EndElementCallback` (0x007FFA60) is made with no encoding named (0x008514F8), so it takes
    /// the file's own: a UTF-16 file's closing tags are reported and pop as an 8-bit file's do, and a hexadecimal
    /// character reference in a name is read as its character.
    #[test]
    fn closing_tags_of_a_utf16_file_pop_as_an_8_bit_files_do() {
        let text = r#"<morph_config><heads><elf_male><resource name="&#x61;"/><other></other><resource name="b"/></elf_male></heads><skins><resource name="s"/></skins></morph_config>"#;
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let config = MorphConfig::load(&bytes);
        assert_eq!(entries(&config, "heads", 4), ["a", "b"]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `LookupKeyword` (0x007FFD70) finds a resource's `name` among its attributes in any case (`String::EqualsNoCase`
    /// 0x00851E00): `NAME` and `Name` give the entry as `name` does.
    #[test]
    fn a_resources_name_is_found_in_any_case() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource name="a"/>
                    <resource NAME="b"/>
                    <resource Name="c"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b", "c"]);
    }

    /// `LookupKeyword` (0x007FFD70) answers at the first attribute whose name matches (0x007FFEBF): of `name` and
    /// `NAME` on one resource, the one written first gives the entry.
    #[test]
    fn the_first_attribute_of_the_name_gives_the_entry() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource name="a" NAME="b"/>
                    <resource NAME="c" name="d"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "c"]);
    }

    /// With no attribute of the key's name `LookupKeyword` (0x007FFD70) answers 0 (0x007FFED6), and `HandleElement`
    /// (0x00800B20) then adds nothing: a resource without a `name`, in any case, is no entry of its list.
    #[test]
    fn a_resource_without_a_name_adds_no_entry() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male>
                        <resource name="a"/>
                        <resource label="x"/>
                        <resource/>
                        <resource name="b"/>
                    </human_male>
                </heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a", "b"]);
    }

    /// `HandleElement` (0x00800B20) finds a hair's `cut` by `LookupKeyword` (0x007FFD70) too (0x00801D40): `CUT` is
    /// found as `cut` is, and of `cut` and `CUT` on one hair the one written first gives the cuts.
    #[test]
    fn a_hairs_cut_is_found_in_any_case_the_first_written() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <elf_female>
                        <resource name="a" CUT="01"/>
                        <resource Cut="2" NAME="b" cut="34"/>
                    </elf_female>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 5), ["a", "a", "b"]);
        assert_eq!(entries(&config, "hair_cuts", 5), ["0", "1", "2"]);
    }

    /// `HandleElement` (0x00800B20) matches element names in any case (`String::EqualsNoCase` 0x00851E00): the root, a
    /// list, a race and a resource in capitals or mixed case read as their lower-case forms.
    #[test]
    fn element_names_are_matched_in_any_case() {
        let config = MorphConfig::load(
            br#"<MORPH_CONFIG>
                <Heads><Human_Male><RESOURCE name="a"/></Human_Male></Heads>
                <SKINS><Resource name="s"/></SKINS>
            </MORPH_CONFIG>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a"]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `HandleElement` (0x00800B20) takes a list (a list for all, heads, hairs, beards) only directly under the root
    /// (`== 6`, 0x008012D6 and the like): one nested in another list reads nothing, and the list around it gets nothing
    /// of what is inside either.
    #[test]
    fn a_list_is_read_only_directly_under_the_root() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <tattoos><resource name="x"/></tattoos>
                </skins>
                <hair_colors>
                    <heads><human_male><resource name="y"/></human_male></heads>
                </hair_colors>
                <eyes_colors><resource name="e"/></eyes_colors>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "tattoos", 0), [""]);
        assert_eq!(entries(&config, "skins", 0), [""]);
        assert_eq!(entries(&config, "heads", 0), [""]);
        assert_eq!(entries(&config, "hair_colors", 0), [""]);
        assert_eq!(entries(&config, "eyes_colors", 0), ["e"]);
    }

    /// `HandleElement` (0x00800B20) takes a race element only under a list (8 to 0x15): straight under the root it is
    /// not, and the resources inside it add nothing.
    #[test]
    fn a_race_is_read_only_under_a_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <human_male><resource name="x"/></human_male>
                <heads><human_male><resource name="a"/></human_male></heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a"]);
    }

    /// `HandleElement` (0x00800B20) takes a `resource` only under a race (0 to 5) or a list (8 to 0x15): one inside a
    /// resource, or straight under the root, adds nothing.
    #[test]
    fn a_resource_is_read_only_under_a_race_or_a_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <resource name="root"/>
                <skins>
                    <resource name="a"><resource name="inner"/></resource>
                    <resource name="b"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
    }

    /// `HandleElement` (0x00800B20) takes `morph_config` as the root only when no element is open (0x00801B99): one
    /// inside a list is no root, so a list inside it is pushed as 0x16 (0x00801BCD) and its resources add nothing, and
    /// its closing tag returns to the list around it.
    #[test]
    fn morph_config_is_the_root_only_when_nothing_is_open() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <morph_config>
                        <tattoos><resource name="x"/></tattoos>
                        <resource name="y"/>
                    </morph_config>
                    <resource name="s"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "tattoos", 0), [""]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// An element `HandleElement` (0x00800B20) does not take is still one open element (0x16, 0x00801BCD): a resource
    /// inside it is pushed as 0x16 too and adds nothing to the list or the race around it, and so is a race inside it.
    #[test]
    fn what_is_inside_an_element_not_taken_is_not_read() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <unknown><resource name="x"/></unknown>
                    <resource name="s"/>
                </skins>
                <heads>
                    <human_male>
                        <unknown><resource name="y"/></unknown>
                        <resource name="h"/>
                    </human_male>
                    <unknown><human_female><resource name="z"/></human_female></unknown>
                </heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["s"]);
        assert_eq!(entries(&config, "heads", 0), ["h"]);
        assert_eq!(entries(&config, "heads", 1), [""]);
    }

    /// `HandleElement` (0x00800B20) puts a resource under a race under `heads` in that race's list ((race + 1) * 0x10),
    /// the races numbered human_male 0, human_female 1, dwarf_male 2, dwarf_female 3, elf_male 4, elf_female 5.
    #[test]
    fn a_head_goes_to_its_races_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <elf_female><resource name="ef"/></elf_female>
                    <human_male><resource name="hm"/></human_male>
                    <dwarf_female><resource name="df"/></dwarf_female>
                    <human_female><resource name="hf"/></human_female>
                    <elf_male><resource name="em"/></elf_male>
                    <dwarf_male><resource name="dm"/></dwarf_male>
                </heads>
            </morph_config>"#,
        );
        for (race_gender, name) in ["hm", "hf", "dm", "df", "em", "ef"].into_iter().enumerate() {
            assert_eq!(entries(&config, "heads", race_gender as u8), [name]);
        }
    }

    /// `HandleElement` (0x00800B20) puts a resource under a race under `beards` in that race's beards ((race + 0x13) *
    /// 0x10); the other races' beards stay empty (the one list `Load` gives no empty entry).
    #[test]
    fn a_beard_goes_to_its_races_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <beards>
                    <dwarf_male><resource name="b1"/><resource name="b2"/></dwarf_male>
                    <human_male><resource name="b3"/></human_male>
                </beards>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "beards", 2), ["b1", "b2"]);
        assert_eq!(entries(&config, "beards", 0), ["b3"]);
        assert!(entries(&config, "beards", 4).is_empty());
    }

    /// A resource straight under `heads`, `hairs` or `beards`, with no race between, adds nothing: its parent (8 to 10)
    /// is no case of `HandleElement`'s switch (0x00801C85).
    #[test]
    fn a_resource_under_a_list_by_race_with_no_race_adds_nothing() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads><resource name="h"/></heads>
                <hairs><resource name="r" cut="0"/></hairs>
                <beards><resource name="b"/></beards>
            </morph_config>"#,
        );
        for race_gender in 0..6u8 {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
    }

    /// `HandleElement` (0x00800B20) puts a resource straight under a list for all in that list (+0x190 + (kind - 0xB) *
    /// 0x10), in the file's order: each of the eleven its own.
    #[test]
    fn a_resource_under_a_list_for_all_goes_to_that_list() {
        let mut text = String::from("<morph_config>");
        for kind in MorphConfig::FOR_ALL {
            text += &format!(r#"<{kind}><resource name="{kind}1"/><resource name="{kind}2"/></{kind}>"#);
        }
        text += "</morph_config>";
        let config = MorphConfig::load(text.as_bytes());
        for kind in MorphConfig::FOR_ALL {
            assert_eq!(entries(&config, kind, 0), [format!("{kind}1"), format!("{kind}2")]);
        }
    }

    /// A race inside a list for all is taken (it is under a list), but the resources under it add nothing: their
    /// grandparent (0xB to 0x15) is no list by race (0x00801CB3).
    #[test]
    fn a_race_inside_a_list_for_all_adds_nothing() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource name="a"/>
                    <human_male><resource name="x"/></human_male>
                    <resource name="b"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
        assert_eq!(entries(&config, "heads", 0), [""]);
    }

    /// Under a race under `hairs`, each character '0' to '4' of the resource's `cut` makes one hair of its name and one
    /// cut of that digit, in the cut's order, a repeat again (0x00801DFD, 0x00801E14); any other character is skipped.
    #[test]
    fn each_cut_digit_makes_one_hair() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <elf_male>
                        <resource name="a" cut="4x05"/>
                        <resource name="b" cut="11"/>
                    </elf_male>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 4), ["a", "a", "b", "b"]);
        assert_eq!(entries(&config, "hair_cuts", 4), ["4", "0", "1", "1"]);
    }

    /// A hair whose `cut` has characters but none '0' to '4' makes no hair at all (the loop at 0x00801DF0 pushes only
    /// for those digits).
    #[test]
    fn a_cut_with_no_digit_0_to_4_makes_no_hair() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <human_female>
                        <resource name="a" cut="1"/>
                        <resource name="b" cut="59z"/>
                        <resource name="c" cut="2"/>
                    </human_female>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 1), ["a", "c"]);
        assert_eq!(entries(&config, "hair_cuts", 1), ["1", "2"]);
    }

    /// A hair with an empty `cut` makes one hair of its name and no cut (0x00801D6A: the name alone pushed to the
    /// hairs, nothing to the cuts at (race + 0xD) * 0x10); `Load` (0x00802473) then gives the race a cut per hair, so
    /// its cut is 0.
    #[test]
    fn an_empty_cut_makes_one_hair_whose_cut_is_0() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <dwarf_female><resource name="a" cut=""/></dwarf_female>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 3), ["a"]);
        assert_eq!(entries(&config, "hair_cuts", 3), ["0"]);
    }

    /// `StartElementCallback` (0x00802260) hands every opening tag to `HandleElement` (0x00800B20) once, in the text's
    /// order, a self-closed one as one written open and closed: the resources' entries keep the file's order whichever
    /// way each is written.
    #[test]
    fn every_opening_tag_is_handed_on_once_in_order() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <dwarf_male>
                        <resource name="a"/>
                        <resource name="b"></resource>
                        <resource name="c" />
                        <resource name="d"></resource>
                    </dwarf_male>
                </heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 2), ["a", "b", "c", "d"]);
    }

    /// `StartElementCallback` (0x00802260) hands on the tag's attributes as the parser read them, character references
    /// read and either quote taken: a resource's `name` is found after any other attributes, its value as written.
    #[test]
    fn the_name_is_found_after_other_attributes_its_references_read() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource label="x" cut = '1' name="a&amp;b"/>
                    <resource other='y' name = 'c&#100;&lt;'/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a&b", "cd<"]);
    }

    /// `HandleElement` (0x00800B20) searches the attributes up to the parser's count of those written in the tag
    /// (`XML_GetSpecifiedAttributeCount` 0x008528C0, called at 0x00802268): a resource with none written finds no
    /// `name`, even where a doctype gives `name` a default.
    #[test]
    fn a_resource_with_no_attribute_written_adds_no_entry_whatever_the_doctype() {
        let config = MorphConfig::load(
            br#"<!DOCTYPE morph_config [<!ATTLIST resource name CDATA "dflt">]>
            <morph_config>
                <skins>
                    <resource name="a"/>
                    <resource/>
                    <resource name="b"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
    }

    /// `~CharGenMorphConfig` (0x007FFC10) releases every list the config holds: the lists for all and each race's and
    /// gender's heads, hairs and beards. A config read after one is gone holds its own file's entries alone, none of
    /// the earlier one's, in any list for any race and gender.
    #[test]
    fn a_config_read_after_another_holds_none_of_its_entries() {
        let first = MorphConfig::load(
            br#"<morph_config>
                <heads><human_male><resource name="old_head"/></human_male></heads>
                <hairs><elf_female><resource name="old_hair" cut="0"/></elf_female></hairs>
                <beards><dwarf_male><resource name="old_beard"/></dwarf_male></beards>
                <skin_colors><resource name="old_skin"/></skin_colors>
                <tattoos><resource name="old_tattoo"/></tattoos>
            </morph_config>"#,
        );
        assert_eq!(entries(&first, "heads", 0), ["old_head"]);
        drop(first);
        let second = MorphConfig::load(
            br#"<morph_config>
                <heads><human_male><resource name="new_head"/></human_male></heads>
                <tattoos><resource name="new_tattoo"/></tattoos>
            </morph_config>"#,
        );
        assert_eq!(entries(&second, "heads", 0), ["new_head"]);
        assert_eq!(entries(&second, "tattoos", 0), ["new_tattoo"]);
        for kind in MorphConfig::BY_RACE.into_iter().chain(MorphConfig::FOR_ALL) {
            for race_gender in 0..6u8 {
                assert!(
                    entries(&second, kind, race_gender)
                        .iter()
                        .all(|e| !e.starts_with("old_")),
                    "{kind} for {race_gender} keeps an entry of the config before"
                );
            }
        }
    }

    /// With no file `Load` (0x00802290) skips the parse (0x008022E3) but still fills the lists: every race's heads and
    /// hairs and every list for all one empty name, every race's cuts one cut 0, the beards none.
    #[test]
    fn without_a_file_every_list_but_the_beards_holds_one_empty_entry() {
        let config = MorphConfig::load(&[]);
        for race_gender in 0..6u8 {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
        for kind in MorphConfig::FOR_ALL {
            assert_eq!(entries(&config, kind, 0), [""], "{kind}");
        }
    }

    /// `Load` (0x00802390) gives a race's heads an empty name only where none was read: a race with heads keeps just
    /// its own, the others get the one empty name.
    #[test]
    fn a_race_without_heads_gets_one_empty_head() {
        let config = MorphConfig::load(
            br#"<morph_config><heads><elf_male><resource name="a"/><resource name="b"/></elf_male></heads></morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 4), ["a", "b"]);
        for race_gender in [0, 1, 2, 3, 5] {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
        }
    }

    /// `Load` (0x008023DE) gives a race's hairs an empty name where none was read, and then that race's cuts are one
    /// cut 0 (0x00802473); a race with hairs keeps its own hairs and cuts.
    #[test]
    fn a_race_without_hairs_gets_one_empty_hair_of_cut_0() {
        let config = MorphConfig::load(
            br#"<morph_config><hairs><human_female><resource name="a" cut="23"/></human_female></hairs></morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 1), ["a", "a"]);
        assert_eq!(entries(&config, "hair_cuts", 1), ["2", "3"]);
        for race_gender in [0, 2, 3, 4, 5] {
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
        }
    }

    /// `Load` makes a race's cuts as many as its hairs (0x00802447, 0x00802473): the hairs with an empty cut made no
    /// cut, so cut 0 is added at the end for each, the cuts read keeping their order and not their hairs' places.
    #[test]
    fn the_cuts_are_made_as_many_as_the_hairs_with_0_at_the_end() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <dwarf_male>
                        <resource name="a" cut=""/>
                        <resource name="b" cut="3"/>
                        <resource name="c" cut=""/>
                        <resource name="d" cut="12"/>
                    </dwarf_male>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 2), ["a", "b", "c", "d", "d"]);
        assert_eq!(entries(&config, "hair_cuts", 2), ["3", "1", "2", "0", "0"]);
    }

    /// `Load` (0x008024B4 to 0x00802810) gives each of the eleven lists for all an empty name where none was read; a
    /// list with entries keeps just its own.
    #[test]
    fn a_list_for_all_without_entries_gets_one_empty_entry() {
        let config = MorphConfig::load(
            br#"<morph_config><tattoos><resource name="t"/></tattoos><skin_colors><resource name="s"/></skin_colors></morph_config>"#,
        );
        for kind in MorphConfig::FOR_ALL {
            let want: &[&str] = match kind {
                "tattoos" => &["t"],
                "skin_colors" => &["s"],
                _ => &[""],
            };
            assert_eq!(entries(&config, kind, 0), want, "{kind}");
        }
    }

    /// `Load` gives the beards no empty entry: a race with none read has none, one with beards keeps just its own.
    #[test]
    fn a_race_without_beards_has_none() {
        let config = MorphConfig::load(
            br#"<morph_config><beards><human_male><resource name="b"/></human_male></beards></morph_config>"#,
        );
        assert_eq!(entries(&config, "beards", 0), ["b"]);
        for race_gender in 1..6u8 {
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
    }

    /// The constructor (0x00802CD0) makes every list empty: a file of one head for one race gives that race that head
    /// alone, and every other list only what `Load`'s tail puts in (an empty name, a cut 0, no beard).
    #[test]
    fn a_new_config_holds_only_what_its_file_gives() {
        let config = MorphConfig::load(
            br#"<morph_config><heads><dwarf_female><resource name="h"/></dwarf_female></heads></morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 3), ["h"]);
        for race_gender in 0..6u8 {
            if race_gender != 3 {
                assert_eq!(entries(&config, "heads", race_gender), [""]);
            }
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
        for kind in MorphConfig::FOR_ALL {
            assert_eq!(entries(&config, kind, 0), [""], "{kind}");
        }
    }

    /// The constructor (0x00802CFA) starts the element stack empty, so a `morph_config` written first is read with
    /// nothing open and taken as the root: the lists in it are read.
    #[test]
    fn the_first_morph_config_is_the_root() {
        let config = MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins></morph_config>"#);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `Load` does not look at the parser's answer (0x0080233B): a text with no `morph_config` root is still a config,
    /// its lists filled; a text that goes wrong partway keeps what was read before the fault.
    #[test]
    fn a_text_without_a_root_or_gone_wrong_still_gives_the_lists() {
        let rootless = MorphConfig::load(br#"<other><skins><resource name="x"/></skins></other>"#);
        assert_eq!(entries(&rootless, "skins", 0), [""]);
        assert_eq!(entries(&rootless, "heads", 0), [""]);
        let broken =
            MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins><tattoos><resource name="t"#);
        assert_eq!(entries(&broken, "skins", 0), ["s"]);
        assert_eq!(entries(&broken, "tattoos", 0), [""]);
        assert!(entries(&broken, "beards", 0).is_empty());
    }
}

#[cfg(test)]
mod read_error_tests {
    use super::{Error, install};

    /// A failed read is reported with [`Error::READ_ERROR_PREFIX`] and told apart from a missing file.
    #[test]
    fn a_read_error_is_told_apart_from_not_found() {
        let err = Error(install::ReadFailure::ReadError("cannot read selftest.uti".into()).to_string());
        assert!(err.is_read_error(), "{err}");
        assert!(err.0.contains("selftest.uti"), "{err}");
        let missing = Error(install::ReadFailure::NotFound("no resource selftest.uti".into()).to_string());
        assert!(!missing.is_read_error(), "{missing}");
    }

    #[test]
    fn only_the_read_errors_prefix_makes_one() {
        assert!(Error(format!("{}cannot open x.uti", Error::READ_ERROR_PREFIX)).is_read_error());
        assert!(!Error("no readable copy of x.uti".into()).is_read_error());
        assert!(!Error("no table apr_base.gda".into()).is_read_error());
    }
}

#[cfg(test)]
mod add_in_record_get_localized_text_tests {
    use super::*;

    /// The nine languages `AddInRecord::GetLocalizedText` (0x005EDEE0) names (0x00B01828 down to 0x00B017C4), in the
    /// order it tries them; en-us is the slot left for any other Locale (+0x17C).
    const NAMED: [&str; 9] = [
        "fr-fr", "it-it", "de-de", "es-es", "pl-pl", "ru-ru", "pseudo", "cs-cz", "hu-hu",
    ];

    /// The titles `locale` gives two add-ins of an AddIns.xml made here, over an install with nothing else in it:
    /// `Full`, whose Title has a text in every language ("Full in <language>"), and `Sparse`, whose Title has a
    /// DefaultText and a German text only.
    fn titles(locale: &str) -> (String, String) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "paragon-localized-text-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let (game, documents) = (root.join("game"), root.join("documents"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(documents.join("Settings")).unwrap();
        let every: String = std::iter::once("en-us")
            .chain(NAMED)
            .map(|language| format!("<{language}>Full in {language}</{language}>"))
            .collect();
        let xml = format!(
            concat!(
                "<AddInsList>\n",
                "<AddInItem UID=\"paragon_full\" Name=\"Full\" Enabled=\"0\">\n",
                "<Title DefaultText=\"Default Full\">{every}</Title>\n",
                "</AddInItem>\n",
                "<AddInItem UID=\"paragon_sparse\" Name=\"Sparse\" Enabled=\"0\">\n",
                "<Title DefaultText=\"Default Sparse\"><de-de>Sparse in de-de</de-de></Title>\n",
                "</AddInItem>\n",
                "</AddInsList>\n"
            ),
            every = every
        );
        std::fs::write(documents.join("Settings").join("AddIns.xml"), xml).unwrap();
        let records = {
            let index = Index::build(&game, Some(&documents), None).expect("index");
            index.addins_in(locale)
        };
        let _ = std::fs::remove_dir_all(&root);
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Full", "Sparse"], "the records, in the file's order");
        (records[0].title.clone(), records[1].title.clone())
    }

    /// A Locale naming one of the nine languages gives the record's text in it (0x005EDF75 to 0x005EE051).
    #[test]
    fn a_named_locale_gives_the_text_in_its_language() {
        for language in NAMED {
            assert_eq!(titles(language).0, format!("Full in {language}"), "{language}");
        }
    }

    /// Any other Locale gives the en-us text, the +0x17C slot (0x005EE059): en-us itself, none, a language with no
    /// slot.
    #[test]
    fn any_other_locale_gives_the_en_us_text() {
        for locale in ["en-us", "", "ja-jp", "en-gb"] {
            assert_eq!(titles(locale).0, "Full in en-us", "{locale:?}");
        }
    }

    /// The Locale is lowercased before it is matched (0x004C3970 at 0x005EDF3D), and matched whole (0x004C0E10): a part
    /// of a language's name, or more than it, is no language and gives en-us's.
    #[test]
    fn the_locale_is_matched_whole_in_any_case() {
        assert_eq!(titles("DE-DE").0, "Full in de-de");
        assert_eq!(titles("De-dE").0, "Full in de-de");
        assert_eq!(titles("Pseudo").0, "Full in pseudo");
        for locale in ["de", "de-de-x", "de-de ", "xde-de", "de_de"] {
            assert_eq!(titles(locale).0, "Full in en-us", "{locale:?}");
        }
    }

    /// The slot is returned as it stands: a record with no text in the language has no title there, neither its
    /// DefaultText nor another language's, and the fall to en-us's slot is as empty where en-us has none.
    #[test]
    fn a_slot_with_no_text_gives_none_and_never_the_default_text() {
        assert_eq!(titles("de-de").1, "Sparse in de-de");
        for locale in ["en-us", "fr-fr", "hu-hu", "ja-jp", ""] {
            assert_eq!(titles(locale).1, "", "{locale:?}");
        }
    }

    /// [`Index::addins`] hands the options' Locale ([`language`]) to the same rule: what it gives is what
    /// [`Index::addins_in`] gives for that language.
    #[test]
    fn the_add_ins_of_the_game_are_those_in_its_language() {
        let root = std::env::temp_dir().join(format!("paragon-localized-text-own-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Settings")).unwrap();
        std::fs::create_dir_all(root.join("game")).unwrap();
        std::fs::write(
            root.join("Settings").join("AddIns.xml"),
            "<AddInsList><AddInItem UID=\"paragon_one\" Name=\"One\" Enabled=\"0\"><Title DefaultText=\"Default\">\
             <fr-fr>Une</fr-fr></Title></AddInItem></AddInsList>",
        )
        .unwrap();
        let index = Index::build(&root.join("game"), Some(&root), None).expect("index");
        // Another test sets the language for a moment: either reading of it gives this record no title but fr-fr's.
        let own = index.addins();
        drop(index);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].name, "One");
        assert_eq!(
            own[0].title, "",
            "en-us (or de-de) has no text; the DefaultText is not taken"
        );
    }
}

#[cfg(test)]
mod texture_quality_tests {
    use super::{
        Languages, VOICE, campaign, language, set_language, set_voice, settled_languages, skipped_side, voice,
    };

    fn dds(width: u32, height: u32) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[12..16].copy_from_slice(&height.to_le_bytes());
        b[16..20].copy_from_slice(&width.to_le_bytes());
        b
    }

    #[test]
    fn a_skip_drops_the_top_mip_while_the_halves_stay_blocks() {
        assert_eq!(skipped_side(&dds(1024, 512), 1), 512);
        assert_eq!(skipped_side(&dds(1024, 512), 0), 0);
        // 4 -> 2 is not a multiple of 4 (0x0084BFA0 stops): nothing dropped.
        assert_eq!(skipped_side(&dds(4, 4), 1), 0);
        assert_eq!(skipped_side(&dds(8, 8), 1), 4);
        assert_eq!(skipped_side(&dds(256, 8), 1), 128);
        assert_eq!(skipped_side(&dds(256, 4), 1), 0);
    }

    /// The index is built for the language the options name and for en-us where they name none
    /// (install::Options::language).
    #[test]
    fn the_language_is_the_options_and_en_us_by_default() {
        assert_eq!((language().as_str(), campaign().as_str()), ("en-us", "Single Player"));
        set_language("de-de");
        assert_eq!(language(), "de-de");
        set_language(" ");
        assert_eq!(language(), "en-us");
    }

    /// The voice folders are the VOLanguage's where it is set, else the Locale's (install::Options::voice).
    #[test]
    fn the_voice_is_its_own_where_set() {
        set_voice("fr-fr");
        assert_eq!(voice(), "fr-fr");
        set_voice(" ");
        assert_eq!(*VOICE.lock().unwrap(), None, "an empty voice is the Locale's");
    }

    /// `SetUpFileAliases` (0x0040F000) over an install whose text is Czech and whose voice is English only, as the
    /// game's text-only localizations shipped: the Locale cs-cz is kept (its talk table is there), the VOLanguage cs-cz
    /// gives way to en-us (no such voice folder), an unset Locale takes the setup's language, and a missing folder
    /// keeps what is given.
    #[test]
    fn the_languages_settle_on_what_the_install_has() {
        let game = std::env::temp_dir().join(format!("paragon-languages-{}", std::process::id()));
        let vo = game
            .join("packages")
            .join("core")
            .join("audio")
            .join("vo")
            .join("en-us");
        let tables = game.join("packages").join("core").join("data").join("talktables");
        std::fs::create_dir_all(&vo).unwrap();
        std::fs::create_dir_all(&tables).unwrap();
        for table in ["core_cs-cz.tlk", "core_en-us.tlk", "core_en-us_f.tlk"] {
            std::fs::write(tables.join(table), b"").unwrap();
        }
        let settled = |locale: &str, voice: &str, setup: &str| settled_languages(&game, locale, voice, setup);
        assert_eq!(
            settled("cs-cz", "cs-cz", ""),
            Languages {
                locale: "cs-cz".into(),
                voice: "en-us".into()
            }
        );
        // Unset, each takes the setup's language where the install has it, else en-us.
        assert_eq!(
            settled("", "", "cs-cz"),
            Languages {
                locale: "cs-cz".into(),
                voice: "en-us".into()
            }
        );
        // Matched in any case of the letters, and kept as given.
        assert_eq!(settled("EN-US", "En-Us", "").locale, "EN-US");
        let none = std::env::temp_dir().join(format!("paragon-languages-none-{}", std::process::id()));
        assert_eq!(
            settled_languages(&none, "de-de", "pl-pl", "cs-cz"),
            Languages {
                locale: "de-de".into(),
                voice: "pl-pl".into()
            }
        );
        std::fs::remove_dir_all(&game).unwrap();
    }

    /// The tests below set the one texture quality the process has; they take turns.
    static QUALITY: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// `BuildTextureFolders` (0x005FB800): quality 2 reads the "high" folder (0x005FB85A's JZ to L"high", 0xADE3A8).
    #[test]
    fn quality_two_reads_the_high_folder() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        super::set_texture_quality(2);
        assert_eq!(super::texture_folder(), "high");
    }

    /// `BuildTextureFolders` (0x005FB800): every other quality reads "medium" (L"medium", 0xADE3B4), those outside 0 to
    /// 2 as well: the exe asks only whether it is 2.
    #[test]
    fn every_other_quality_reads_the_medium_folder() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for quality in [0, 1, 3, -1] {
            super::set_texture_quality(quality);
            assert_eq!(super::texture_folder(), "medium", "quality {quality}");
        }
        super::set_texture_quality(2);
    }

    /// `SetTextureQuality` (0x00459060) hands `SetMipSkip` (0x00844F70) 2 at quality 0 (NEG/SBB/ADD 2 at 0x0045908C),
    /// stored at +0xAC; the loaders drop that less one: one mip.
    #[test]
    fn quality_zero_drops_one_mip() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        super::set_texture_quality(0);
        assert_eq!(super::mip_skip(), 1);
        super::set_texture_quality(2);
    }

    /// `SetTextureQuality` (0x00459060) hands `SetMipSkip` (0x00844F70) 1 at qualities 1 and 2: no mip dropped.
    #[test]
    fn qualities_one_and_two_drop_no_mip() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for quality in [1, 2] {
            super::set_texture_quality(quality);
            assert_eq!(super::mip_skip(), 0, "quality {quality}");
        }
        super::set_texture_quality(2);
    }

    /// `SetMipSkip` (0x00844F70) stores over the old value (0x00844F7C): the last quality set rules the skip.
    #[test]
    fn the_last_quality_set_rules_the_mip_skip() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        super::set_texture_quality(0);
        super::set_texture_quality(2);
        assert_eq!(super::mip_skip(), 0, "0 then 2");
        super::set_texture_quality(2);
        super::set_texture_quality(0);
        assert_eq!(super::mip_skip(), 1, "2 then 0");
        super::set_texture_quality(2);
    }

    /// `SetMipSkip` (0x00844F70) leaves +0xAC as it is when handed the value it holds (the JZ at 0x00844F7A).
    #[test]
    fn setting_the_held_quality_again_keeps_the_mip_skip() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (quality, skip) in [(0, 1), (2, 0)] {
            super::set_texture_quality(quality);
            super::set_texture_quality(quality);
            assert_eq!(super::mip_skip(), skip, "quality {quality} twice");
        }
        super::set_texture_quality(2);
    }

    /// `SetTextureQuality` (0x00459060) asks only whether the quality is 0 (NEG/SBB at 0x0045908C): a quality outside 0
    /// to 2 hands `SetMipSkip` 1, so no mip is dropped.
    #[test]
    fn a_quality_outside_the_range_drops_no_mip() {
        let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for quality in [-1, 3] {
            super::set_texture_quality(quality);
            assert_eq!(super::mip_skip(), 0, "quality {quality}");
        }
        super::set_texture_quality(2);
    }
}

#[cfg(test)]
mod sample_rotation_keys_tests {
    //! `AnimClip::SampleRotationKeys` (0x00A38D20), as a cut's travel samples its orientation keys
    //! ([`super::gad_keys_orientation_at`]): keys of (time, x, y, z, w).
    use super::gad_keys_orientation_at;

    const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    /// A turn of `degrees` about y as (x, y, z, w).
    fn about_y(degrees: f32) -> [f32; 4] {
        let half = degrees.to_radians() / 2.0;
        [0.0, half.sin(), 0.0, half.cos()]
    }

    /// The orientation sampled at `time` into the clip from keys of (time, quaternion).
    fn sample(keys: &[(f32, [f32; 4])], time: f32) -> [f32; 4] {
        let keys: Vec<[f32; 5]> = keys.iter().map(|&(t, [x, y, z, w])| [t, x, y, z, w]).collect();
        gad_keys_orientation_at(&keys, time).expect("orientation keys sample")
    }

    fn assert_near(got: [f32; 4], want: [f32; 4], what: &str) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{what}: {got:?} is not {want:?}");
        }
    }

    /// 0x00A38D36: a first key later than the time answers the first key's value, unblended.
    #[test]
    fn a_time_before_the_first_key_answers_the_first_key() {
        let keys = [(2.0, about_y(30.0)), (4.0, about_y(90.0))];
        assert_near(sample(&keys, 1.0), about_y(30.0), "before the first");
        assert_near(sample(&keys, -5.0), about_y(30.0), "well before the first");
    }

    /// 0x00A38D3C: one key answers itself before, on and after its time.
    #[test]
    fn a_single_key_answers_itself_at_any_time() {
        let keys = [(1.0, about_y(45.0))];
        for time in [0.0, 1.0, 3.0] {
            assert_near(sample(&keys, time), about_y(45.0), &format!("time {time}"));
        }
    }

    /// 0x00A38D55 to 0x00A38D7C: no key after the time leaves the walk on the last key, whose value is answered.
    #[test]
    fn a_time_at_or_after_the_last_key_answers_the_last_key() {
        let keys = [(0.0, IDENTITY), (1.0, about_y(45.0)), (2.0, about_y(90.0))];
        assert_near(sample(&keys, 2.0), about_y(90.0), "on the last");
        assert_near(sample(&keys, 7.0), about_y(90.0), "after the last");
    }

    /// `InterpolateRotationKeys` (0x00A38BF0): the slerp from the earlier key at (time - t0) / (t1 - t0).
    #[test]
    fn a_time_between_keys_slerps_by_the_fraction_of_the_span() {
        let keys = [(2.0, IDENTITY), (6.0, about_y(90.0))];
        assert_near(sample(&keys, 3.0), about_y(22.5), "a quarter of the way");
        assert_near(sample(&keys, 4.0), about_y(45.0), "half the way");
    }

    /// 0x00A38D5B: the later key is the first strictly after the time, so a time on a key answers that key.
    #[test]
    fn a_time_on_a_key_answers_that_key() {
        let keys = [(0.0, IDENTITY), (1.0, about_y(90.0)), (2.0, about_y(180.0))];
        assert_near(sample(&keys, 0.0), IDENTITY, "on the first");
        assert_near(sample(&keys, 1.0), about_y(90.0), "on an inner key");
    }

    /// 0x00A38C1A to 0x00A38C39: a dot below 0 negates the later key, so the blend takes the short way round.
    #[test]
    fn a_later_key_on_the_far_side_is_negated_for_the_short_way() {
        let [x, y, z, w] = about_y(90.0);
        let keys = [(0.0, IDENTITY), (1.0, [-x, -y, -z, -w])];
        assert_near(sample(&keys, 0.5), about_y(45.0), "the short way to the same turn");
    }

    /// 0x00A38C2A: the JP takes a dot of exactly 0 as not below 0, so the later key is blended as written.
    #[test]
    fn a_dot_of_exactly_zero_is_not_negated() {
        let keys = [(0.0, IDENTITY), (1.0, [0.0, 1.0, 0.0, 0.0])];
        assert_near(sample(&keys, 0.5), about_y(90.0), "half of the half turn as written");
    }
}

#[cfg(test)]
mod sample_vector_keys_tests {
    //! `AnimClip::SampleVectorKeys` (0x00A38DE0), as a cut's travel samples its position keys
    //! ([`super::gad_keys_position_at`]): keys of (time, x, y, z).
    use super::gad_keys_position_at;

    /// The position sampled at `time` into the clip from keys of (time, position).
    fn sample(keys: &[(f32, [f32; 3])], time: f32) -> [f32; 3] {
        let keys: Vec<[f32; 4]> = keys.iter().map(|&(t, [x, y, z])| [t, x, y, z]).collect();
        gad_keys_position_at(&keys, time).expect("position keys sample")
    }

    fn assert_near(got: [f32; 3], want: [f32; 3], what: &str) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{what}: {got:?} is not {want:?}");
        }
    }

    /// 0x00A38DFA: a first key later than the time answers the first key's value, unblended.
    #[test]
    fn a_time_before_the_first_key_answers_the_first_key() {
        let keys = [(2.0, [1.0, 2.0, 3.0]), (4.0, [5.0, 6.0, 7.0])];
        assert_near(sample(&keys, 1.0), [1.0, 2.0, 3.0], "before the first");
        assert_near(sample(&keys, -5.0), [1.0, 2.0, 3.0], "well before the first");
    }

    /// 0x00A38DFF: one key answers itself before, on and after its time.
    #[test]
    fn a_single_key_answers_itself_at_any_time() {
        let keys = [(1.0, [4.0, -2.0, 0.5])];
        for time in [0.0, 1.0, 3.0] {
            assert_near(sample(&keys, time), [4.0, -2.0, 0.5], &format!("time {time}"));
        }
    }

    /// 0x00A38E18 to 0x00A38E3E: no key after the time leaves the walk on the last key, whose value is answered.
    #[test]
    fn a_time_at_or_after_the_last_key_answers_the_last_key() {
        let keys = [(0.0, [0.0, 0.0, 0.0]), (1.0, [1.0, 0.0, 0.0]), (2.0, [3.0, 4.0, 5.0])];
        assert_near(sample(&keys, 2.0), [3.0, 4.0, 5.0], "on the last");
        assert_near(sample(&keys, 7.0), [3.0, 4.0, 5.0], "after the last");
    }

    /// `InterpolateVectorKeys` (0x00A38C60): ((t1 - time) v0 + (time - t0) v1) / (t1 - t0), each axis on its own.
    #[test]
    fn a_time_between_keys_blends_in_a_straight_line() {
        let keys = [(2.0, [0.0, 10.0, -4.0]), (6.0, [8.0, 2.0, 4.0])];
        assert_near(sample(&keys, 3.0), [2.0, 8.0, -2.0], "a quarter of the way");
        assert_near(sample(&keys, 4.0), [4.0, 6.0, 0.0], "half the way");
    }

    /// 0x00A38E1E: the later key is the first strictly after the time, so a time on a key answers that key.
    #[test]
    fn a_time_on_a_key_answers_that_key() {
        let keys = [(0.0, [1.0, 1.0, 1.0]), (1.0, [2.0, 3.0, 4.0]), (2.0, [9.0, 9.0, 9.0])];
        assert_near(sample(&keys, 0.0), [1.0, 1.0, 1.0], "on the first");
        assert_near(sample(&keys, 1.0), [2.0, 3.0, 4.0], "on an inner key");
    }

    /// 0x00A38C60 has no dot test (unlike `InterpolateRotationKeys` 0x00A38BF0): opposite keys blend through the
    /// origin.
    #[test]
    fn opposite_keys_blend_through_the_origin_unflipped() {
        let keys = [(0.0, [1.0, 2.0, 3.0]), (1.0, [-1.0, -2.0, -3.0])];
        assert_near(sample(&keys, 0.5), [0.0, 0.0, 0.0], "halfway");
        assert_near(sample(&keys, 0.75), [-0.5, -1.0, -1.5], "three quarters");
    }
}

#[cfg(test)]
mod grid_clearance_tests {
    use super::game_types::DEFAULT_CLEARANCE;
    use super::get_clearance;

    /// `Grid::GetClearance` (0x00A46830): with columns and rows both above 0 the stored +0x34 is answered as written,
    /// 0.0 and values above 1.0 included (0x00A4685E).
    #[test]
    fn a_grid_with_columns_and_rows_answers_its_stored_clearance() {
        assert_eq!(get_clearance(4, 4, 0.5), 0.5);
        assert_eq!(get_clearance(1, 1, 0.0), 0.0);
        assert_eq!(get_clearance(4, 2, 2.5), 2.5);
    }

    /// `Grid::GetClearance` (0x00A46830): columns of 0 or fewer (the signed `JLE` at 0x00A46856) answer the 1.0 of the
    /// `FLD1`, whatever is stored.
    #[test]
    fn a_grid_without_positive_columns_answers_one() {
        assert_eq!(get_clearance(0, 4, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(-1, 4, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(i32::MIN, 4, 2.5), DEFAULT_CLEARANCE);
        assert_eq!(DEFAULT_CLEARANCE, 1.0);
    }

    /// `Grid::GetClearance` (0x00A46830): rows of 0 or fewer (the signed `JLE` at 0x00A4685C) answer the 1.0 of the
    /// `FLD1`, whatever is stored.
    #[test]
    fn a_grid_without_positive_rows_answers_one() {
        assert_eq!(get_clearance(4, 0, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(4, -1, 0.0), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(0, 0, 2.5), DEFAULT_CLEARANCE);
    }
}

#[cfg(test)]
mod load_material_tests {
    //! `MaterialManager::LoadMaterial` (0x004F8150) and its caller `GetMaterial` (0x004F8370), as [`Materials`] draws a
    //! definition name with. They read the install's materials.erf and pass where there is none.
    use super::{Materials, Pass};
    use std::path::PathBuf;

    /// Fixture: the default material the engine draws in place of a name it cannot load (0x00C30974).
    const DEFAULT_MATERIAL: &str = "Default_Missing.mat";
    /// Fixture: a definition the install has.
    const STATIC: &str = "Static.mat";
    /// Fixture: a definition the install has whose ".xml" name is 29 characters.
    const LONG_ONE: &str = "DistortionMaskDiffuse.mat";

    fn materials() -> Option<Materials> {
        let game = std::env::var("PARAGON_GAME").map_or_else(
            |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
            PathBuf::from,
        );
        game.join("bin_ship")
            .exists()
            .then(|| Materials::open(&game).expect("materials.erf"))
    }

    fn drawn(pass: &Pass) -> (String, String, String, String) {
        (
            pass.vertex_shader.clone(),
            pass.pixel_shader.clone(),
            pass.state.clone(),
            pass.render_class.clone(),
        )
    }

    fn drawn_as(materials: &Materials, name: &str) -> (String, String, String, String) {
        drawn(&materials.pass(name, "").unwrap_or_else(|e| panic!("{name}: {e:?}")))
    }

    /// The resource of a name is the name with ".xml" appended (0x004F81A8): "Static.mat" is read from
    /// "static.mat.xml", and a name given with ".xml" is looked up as "static.mat.xml.xml", which the install lacks.
    #[test]
    fn load_material_0x004f8150_reads_the_name_with_xml_appended() {
        let Some(materials) = materials() else { return };
        assert!(materials.has_definition(STATIC));
        assert!(!materials.has_definition("Static.mat.xml"));
        assert_ne!(drawn_as(&materials, STATIC), drawn_as(&materials, DEFAULT_MATERIAL));
    }

    /// A name whose ".xml" resource name is over 32 characters is drawn as the default material (0x004F81AD, JBE
    /// 0x004F81BB, 0x004F81BD); one of 32 or fewer is its own.
    #[test]
    fn load_material_0x004f8150_a_name_over_32_with_xml_is_the_default() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        // 29 characters with ".xml": kept.
        assert!(LONG_ONE.len() + ".xml".len() <= 32);
        assert_ne!(drawn_as(&materials, LONG_ONE), default);
        // 33 characters with ".xml": the default.
        let long = format!("{}.mat", "a".repeat(25));
        assert_eq!(long.len() + ".xml".len(), 33);
        assert_eq!(drawn_as(&materials, &long), default);
    }

    /// A name with a character outside 0-9 a-z A-Z _ - ( ) . (IsValidResourceName 0x004F7AA0, called at 0x004F81DD)
    /// is drawn as the default material (0x004F81E9), every time it is asked for (it is registered under the asked
    /// name, 0x004F8309, 0x004F831E).
    #[test]
    fn load_material_0x004f8150_a_name_with_an_invalid_character_is_the_default() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        for name in ["Static mat", "Static/.mat", "Static!.mat"] {
            assert_eq!(drawn_as(&materials, name), default, "{name}");
            assert_eq!(drawn_as(&materials, name), default, "{name} again");
        }
    }

    /// A name whose resource exists is built from its XML and drawn as itself (0x004F8262-0x004F82B2).
    #[test]
    fn load_material_0x004f8150_a_name_the_install_has_is_its_own_material() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        for name in [STATIC, "Water.mat", "Clouds.mat", LONG_ONE] {
            assert!(materials.has_definition(name), "{name}");
            assert_ne!(drawn_as(&materials, name), default, "{name}");
        }
    }

    /// A name the install lacks loads nothing (the handle stays null, 0x004F821D, JZ 0x004F8248), and GetMaterial
    /// draws it as the default material (0x004F845A); the default is asked for as itself (0x004F8444).
    #[test]
    fn load_material_0x004f8150_a_name_the_install_lacks_is_the_default() {
        let Some(materials) = materials() else { return };
        assert!(!materials.has_definition("NoSuchMaterial.mat"));
        assert!(materials.has_definition(DEFAULT_MATERIAL));
        assert_eq!(
            drawn_as(&materials, "NoSuchMaterial.mat"),
            drawn_as(&materials, DEFAULT_MATERIAL)
        );
    }

    /// A loaded material is kept (AddMaterial 0x004F80F0 at 0x004F831E) and found again by its name without regard to
    /// case (GetMaterial's EqualsNoCase, 0x004F8406): asking again, in any case, draws the same material.
    #[test]
    fn load_material_0x004f8150_a_loaded_material_is_found_again_in_any_case() {
        let Some(materials) = materials() else { return };
        let first = drawn_as(&materials, STATIC);
        assert_eq!(drawn_as(&materials, STATIC), first);
        assert_eq!(drawn_as(&materials, "STATIC.MAT"), first);
        assert_eq!(drawn_as(&materials, "static.mat"), first);
        assert!(materials.has_definition("STATIC.MAT"));
    }

    /// GetMaterial (0x004F8370) answers the default material's own name, in any case, with the default itself: it is
    /// not asked for again when its name is compared without regard to case (0x004F8444, JNZ 0x004F844B).
    #[test]
    fn get_material_0x004f8370_the_default_name_in_any_case_is_the_default_itself() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        assert_eq!(drawn_as(&materials, &DEFAULT_MATERIAL.to_uppercase()), default);
        assert_eq!(drawn_as(&materials, &DEFAULT_MATERIAL.to_lowercase()), default);
    }

    /// GetMaterial (0x004F8370) keeps only a material that loads (LoadMaterial adds it at 0x004F831E): a name that
    /// loads nothing is answered with the default every time, and asking for it changes nothing a held name draws.
    #[test]
    fn get_material_0x004f8370_a_name_that_loads_nothing_is_the_default_each_time() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        let held = drawn_as(&materials, STATIC);
        for _ in 0..2 {
            assert_eq!(drawn_as(&materials, "NoSuchMaterial.mat"), default);
            assert_eq!(drawn_as(&materials, "NOSUCHMATERIAL.MAT"), default);
        }
        assert_eq!(drawn_as(&materials, STATIC), held);
        assert!(!materials.has_definition("NoSuchMaterial.mat"));
    }
}

#[cfg(test)]
mod material_state_load_tests {
    //! `MaterialStateManager::Load` (0x004FC720), as [`Materials::state`] reads a pass's state by its name (core's
    //! `sta::FileNameFor`, then the shim's read of states.erf). Each test makes its own install folder: an empty
    //! materials.erf and a states.erf of its own state files.
    use super::Materials;
    use std::path::{Path, PathBuf};

    /// The most characters a state's file name may have, ".xml" counted (the CMP at 0x004FC79A).
    const LONGEST_FILE_NAME: usize = 0x20;
    /// The extension the loader appends to the asked name (0x00C31010).
    const EXTENSION: &str = ".xml";
    /// The state the loader reads in place of a name it refuses (0x00C3102C).
    const DEFAULT_STATE: &str = "DefaultState.sta";
    /// `sta::DeviceState::AlphaRef`, the device state these tests tell their files apart by.
    const ALPHA_REF: usize = 9;
    /// Fixture: the alpha reference the tests' default state sets.
    const DEFAULT_REF: u32 = 7;

    /// An archive of version 2.0 (DAOLib's Erf.cpp): "ERF V2.0" as UTF-16, the count, twelve bytes unread, then an
    /// entry of 72 bytes a file (the name as 32 UTF-16 units, where its bytes start, how many) and the files' bytes.
    fn erf(files: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes: Vec<u8> = "ERF V2.0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.extend((files.len() as u32).to_le_bytes());
        bytes.extend([0u8; 12]);
        let mut at = (32 + 72 * files.len()) as u32;
        for (name, text) in files {
            let mut units: Vec<u16> = name.encode_utf16().collect();
            assert!(units.len() <= 32, "{name} does not fit an entry");
            units.resize(32, 0);
            bytes.extend(units.into_iter().flat_map(u16::to_le_bytes));
            bytes.extend(at.to_le_bytes());
            bytes.extend((text.len() as u32).to_le_bytes());
            at += text.len() as u32;
        }
        for (_, text) in files {
            bytes.extend(text.as_bytes());
        }
        bytes
    }

    /// A state file that sets the alpha reference alone.
    fn state_file(alpha_ref: u32) -> String {
        format!(r#"<MaterialState Name="made"><DeviceState State="DS_ALPHAREF" Value="{alpha_ref}"/></MaterialState>"#)
    }

    /// An install folder of the test's own, holding the default state and the files given (name, text).
    struct Install(PathBuf);

    impl Install {
        fn new(test: &str, files: &[(&str, String)]) -> Self {
            let game = std::env::temp_dir().join(format!("paragon-state-load-{test}-{}", std::process::id()));
            let data = game.join("packages").join("core").join("data");
            std::fs::create_dir_all(&data).unwrap();
            let default = (format!("{DEFAULT_STATE}{EXTENSION}"), state_file(DEFAULT_REF));
            let mut held: Vec<(&str, &str)> = vec![(default.0.as_str(), default.1.as_str())];
            held.extend(files.iter().map(|(name, text)| (*name, text.as_str())));
            std::fs::write(data.join("materials.erf"), erf(&[])).unwrap();
            std::fs::write(data.join("states.erf"), erf(&held)).unwrap();
            Self(game)
        }

        fn materials(&self) -> Materials {
            Materials::open(Path::new(&self.0)).expect("the test's materials.erf")
        }
    }

    impl Drop for Install {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The alpha reference a name's state draws with, `None` where the name gives no state.
    fn alpha_ref(materials: &Materials, name: &str) -> Option<u32> {
        materials
            .state(name)
            .map(|state| state.device[ALPHA_REF].expect("every test file sets it"))
    }

    /// The resource read is the asked name with the extension appended (0x004FC77F-0x004FC795): "Mine.sta" is read
    /// from "Mine.sta.xml", and a name given with the extension is looked up with it twice, which nothing holds.
    #[test]
    fn load_0x004fc720_reads_the_name_with_the_extension_appended() {
        let install = Install::new("appended", &[("Mine.sta.xml", state_file(21))]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Mine.sta"), Some(21));
        assert_eq!(alpha_ref(&materials, "Mine.sta.xml"), None);
    }

    /// A file name over 0x20 characters, the extension counted, is the default state's (JBE at 0x004FC79F); one of
    /// exactly 0x20 is read as itself.
    #[test]
    fn load_0x004fc720_a_file_name_over_32_characters_is_the_default_state() {
        let fits = "TwentyFourCharactersLong.sta";
        let over = "TwentyFourCharactersLongX.sta";
        assert_eq!(fits.len() + EXTENSION.len(), LONGEST_FILE_NAME);
        assert_eq!(over.len() + EXTENSION.len(), LONGEST_FILE_NAME + 1);
        let file = format!("{fits}{EXTENSION}");
        let install = Install::new("length", &[(file.as_str(), state_file(21))]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, fits), Some(21));
        assert_eq!(alpha_ref(&materials, over), Some(DEFAULT_REF));
    }

    /// A file name with a character outside 0-9 a-z A-Z _ - ( ) . is the default state's (IsValidResourceName at
    /// 0x004FC7C1, JNZ at 0x004FC7CB), though a file of that very name is there; the characters it takes read as asked.
    #[test]
    fn load_0x004fc720_a_name_with_an_invalid_character_is_the_default_state() {
        let install = Install::new(
            "characters",
            &[
                ("My State.sta.xml", state_file(21)),
                ("My!State.sta.xml", state_file(22)),
                ("My_State-(2).sta.xml", state_file(23)),
            ],
        );
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "My State.sta"), Some(DEFAULT_REF));
        assert_eq!(alpha_ref(&materials, "My!State.sta"), Some(DEFAULT_REF));
        assert_eq!(alpha_ref(&materials, "My_State-(2).sta"), Some(23));
    }

    /// A valid name whose file the resources do not hold gives no state (the null of 0x004FC801 kept by the JZ at
    /// 0x004FC831): it is not answered with the default state.
    #[test]
    fn load_0x004fc720_a_missing_file_gives_no_state() {
        let install = Install::new("missing", &[]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Absent.sta"), None);
        assert_eq!(alpha_ref(&materials, "Absent.sta"), None, "asked again");
        assert_eq!(alpha_ref(&materials, DEFAULT_STATE), Some(DEFAULT_REF));
    }

    /// A file that is there but does not parse gives no state, as a missing one (the parser's answer tested at
    /// 0x004FC888 skips the build).
    #[test]
    fn load_0x004fc720_a_file_that_does_not_parse_gives_no_state() {
        let install = Install::new("unparsed", &[("Broken.sta.xml", "no state is written here".to_owned())]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Broken.sta"), None);
    }

    /// A loaded state is held under the asked name (SetName at 0x004FC8F9, Register at 0x004FC911): a name that fell
    /// back draws the default state's values each time it is asked, and neither it nor a missing name changes what a
    /// name with its own file draws.
    #[test]
    fn load_0x004fc720_a_state_is_held_under_the_asked_name() {
        let install = Install::new("held", &[("Mine.sta.xml", state_file(21))]);
        let materials = install.materials();
        for _ in 0..2 {
            assert_eq!(alpha_ref(&materials, "Mine.sta"), Some(21));
            assert_eq!(alpha_ref(&materials, "Not Mine.sta"), Some(DEFAULT_REF));
            assert_eq!(alpha_ref(&materials, "Absent.sta"), None);
            assert_eq!(alpha_ref(&materials, DEFAULT_STATE), Some(DEFAULT_REF));
        }
    }
}

#[cfg(test)]
mod find_semantic_tests {
    //! `Material::FindSemanticByName` (0x00503140), the search [`Materials::pass`] makes for an object's semantic
    //! (core's `Definition::SemanticNamed`). They read the install's materials.erf and pass where there is none.
    use super::{Materials, Pass};
    use std::path::PathBuf;

    /// Fixture: a definition with "Default" (Water0.psh) and "NoSpec" (Water0NoSpec.psh) semantics.
    const WATER: &str = "Water.mat";

    fn materials() -> Option<Materials> {
        let game = std::env::var("PARAGON_GAME").map_or_else(
            |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
            PathBuf::from,
        );
        game.join("bin_ship")
            .exists()
            .then(|| Materials::open(&game).expect("materials.erf"))
    }

    fn drawn(pass: &Pass) -> (String, String, String, String) {
        (
            pass.vertex_shader.clone(),
            pass.pixel_shader.clone(),
            pass.state.clone(),
            pass.render_class.clone(),
        )
    }

    fn drawn_as(materials: &Materials, definition: &str, semantic: &str) -> (String, String, String, String) {
        drawn(
            &materials
                .pass(definition, semantic)
                .unwrap_or_else(|e| panic!("{definition} {semantic}: {e:?}")),
        )
    }

    /// A semantic is found by its name in any case (`EqualsNoCase` 0x004C0A50 at 0x0050318E): "noSPEC" and "NOSPEC"
    /// are Water.mat's NoSpec, not its default.
    #[test]
    fn find_semantic_by_name_0x00503140_matches_the_name_in_any_case() {
        let Some(materials) = materials() else { return };
        let no_spec = drawn_as(&materials, WATER, "NoSpec");
        assert!(no_spec.1.eq_ignore_ascii_case("Water0NoSpec.psh"), "{no_spec:?}");
        assert_eq!(drawn_as(&materials, WATER, "noSPEC"), no_spec);
        assert_eq!(drawn_as(&materials, WATER, "NOSPEC"), no_spec);
        assert_ne!(drawn_as(&materials, WATER, ""), no_spec);
    }

    /// A name that no semantic has finds nothing (0x00503197 to 0x0050319E), and the caller draws the definition's
    /// default in its place (0x00507BB2): Water.mat's Default, not its NoSpec or any other.
    #[test]
    fn find_semantic_by_name_0x00503140_a_name_no_semantic_has_finds_nothing() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, WATER, "");
        assert_eq!(drawn_as(&materials, WATER, "NoSuchSemantic"), default);
        assert_eq!(drawn_as(&materials, WATER, "NoSpe"), default);
        assert_eq!(drawn_as(&materials, WATER, "NoSpecX"), default);
        assert_eq!(drawn_as(&materials, WATER, "Default"), default);
        assert_ne!(drawn_as(&materials, WATER, "NoSpec"), default);
    }
}

#[cfg(test)]
mod gff4_has_field_tests {
    use super::Gff4;

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    pub(super) const U32: u32 = super::Element::U32 as u32;

    pub(super) type Field = (u32, u32, u32);

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    pub(super) fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in *list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// The top struct (template 0) lists fields 100 and 101 and two struct fields: 200, a struct of the empty template
    /// 1, and 300, a struct of template 5, which the file does not have. Field 100 holds 7 and field 101 holds 0.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (100, U32, 0),
            (101, U32, 4),
            (200, 1 | (STRUCT << 16), 8),
            (300, 5 | (STRUCT << 16), 12),
        ];
        let mut data = Vec::new();
        for v in [7u32, 0, 0, 0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let empty: &[Field] = &[];
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"EMPT", 4, empty)], &data)).expect("a GFF4 file")
    }

    /// `Gff4::BlockRef::HasField` (0x004D9F90): a field the struct's template lists is found (`FindFieldById`
    /// 0x004D5230 gives its entry), wherever it sits in the template's field list.
    #[test]
    fn a_field_the_template_lists_is_there() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(100), Some(7));
        assert!(root.child(200).is_some());
    }

    /// `HasField` (0x004D9F90): an id the template does not list is not there, even next to ids it does list. The
    /// compare is an exact 32-bit equality (0x004D5288).
    #[test]
    fn an_id_the_template_does_not_list_is_absent() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(99), None);
        assert_eq!(root.int(102), None);
        assert_eq!(root.int(100 | 0x1_0000), None);
        assert_eq!(root.int(u32::MAX), None);
    }

    /// `HasField` (0x004D9F90): a struct whose template has no fields has none of them (`FindFieldById` returns null at
    /// 0x004D523F / 0x004D5255).
    #[test]
    fn a_template_with_no_fields_has_none() {
        let file = sample();
        let empty = file
            .root()
            .and_then(|r| r.child(200))
            .expect("the struct of the empty template");
        assert_eq!(empty.label(), "EMPT");
        for id in [0, 100, 101, 200, 300] {
            assert_eq!(empty.int(id), None);
            assert!(empty.child(id).is_none());
        }
    }

    /// `HasField` (0x004D9F90): a template index past the file's templates reads as the empty default template
    /// (`GetTemplateView` 0x004D9D77, 0x00C1D050), so nothing can be found through it; a file with no templates has no
    /// struct.
    #[test]
    fn a_template_the_file_does_not_have_has_no_fields() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert!(root.child(300).is_none());
        let none = Gff4::parse(&file(&[], &[])).expect("a GFF4 file with no templates");
        assert!(none.root().is_none());
    }

    /// `HasField` (0x004D9F90): the answer is the template's, not the value's. A listed field holding 0 is there just
    /// as one holding 7 is.
    #[test]
    fn a_field_holding_zero_is_still_there() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(101), Some(0));
    }
}

#[cfg(test)]
mod gff4_flat_ref_template_view_tests {
    //! `Gff4::FlatRef::GetTemplateView` (0x00A2AE90): a struct reference reads through its file's template at the index
    //! it carries (`File::GetTemplateView` 0x004D9D50), or through the empty default template (0x00C1D050) where the
    //! file has no template at that index.
    use super::Gff4;
    use super::gff4_has_field_tests::{Field, file};

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    const U32: u32 = super::Element::U32 as u32;

    /// The root's struct fields: of template 1, of template 2, of template 3 (the file's template count, the first
    /// index it lacks) and of template 4.
    const FIRST: u32 = 10;
    const SECOND: u32 = 11;
    const AT_COUNT: u32 = 12;
    const PAST_COUNT: u32 = 13;
    /// The two element templates' field ids.
    const A: u32 = 100;
    const B: u32 = 101;

    /// Three templates: the root (20 bytes), FRST (4 bytes: A at 0) and SCND (8 bytes: B at 0, A at 4). The root holds
    /// a FRST at 0, a SCND at 4, and structs of templates 3 and 4 at 12 and 16. The data words are 7, 8, 9, 0, 0, so
    /// FRST's A is 7, SCND's B is 8 and SCND's A is 9.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (FIRST, 1 | (STRUCT << 16), 0),
            (SECOND, 2 | (STRUCT << 16), 4),
            (AT_COUNT, 3 | (STRUCT << 16), 12),
            (PAST_COUNT, 4 | (STRUCT << 16), 16),
        ];
        let first: &[Field] = &[(A, U32, 0)];
        let second: &[Field] = &[(B, U32, 0), (A, U32, 4)];
        let data: Vec<u8> = [7u32, 8, 9, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        Gff4::parse(&file(
            &[(b"ROOT", 20, root), (b"FRST", 4, first), (b"SCND", 8, second)],
            &data,
        ))
        .expect("a GFF4 file")
    }

    /// The view is of the file's template at the reference's own index (templates + index * 0x20 at 0x004D9D6E): each
    /// struct reads the fields its template lists, at that template's offsets, and none of another template's.
    #[test]
    fn get_template_view_0x00a2ae90_a_struct_reads_through_its_own_template() {
        let f = sample();
        let root = f.root().expect("the top struct");
        assert_eq!(root.label(), "ROOT");
        assert_eq!(root.int(A), None);
        let first = root.child(FIRST).expect("the FRST struct");
        assert_eq!(first.label(), "FRST");
        assert_eq!(first.int(A), Some(7));
        assert_eq!(first.int(B), None);
        let second = root.child(SECOND).expect("the SCND struct");
        assert_eq!(second.label(), "SCND");
        assert_eq!(second.int(B), Some(8));
        assert_eq!(second.int(A), Some(9));
    }

    /// An index at or past the file's template count (JNC at 0x004D9D6C: the count itself is already out) reads as the
    /// empty default template (0x004D9D77), so nothing is found through it.
    #[test]
    fn get_template_view_0x00a2ae90_an_index_the_file_lacks_finds_nothing() {
        let f = sample();
        let root = f.root().expect("the top struct");
        for label in [AT_COUNT, PAST_COUNT] {
            if let Some(s) = root.child(label) {
                for id in [A, B, FIRST, SECOND] {
                    assert_eq!(s.int(id), None);
                    assert!(s.child(id).is_none());
                }
            }
        }
    }

    /// A file with no templates (JZ at 0x004D9D5C) has only the empty default template, so nothing is found in it: it
    /// has no struct with a field.
    #[test]
    fn get_template_view_0x00a2ae90_a_file_with_no_templates_has_no_fields() {
        let none = Gff4::parse(&file(&[], &[])).expect("a GFF4 file with no templates");
        if let Some(root) = none.root() {
            for id in [A, B, FIRST, SECOND] {
                assert_eq!(root.int(id), None);
                assert!(root.child(id).is_none());
            }
        }
    }
}

#[cfg(test)]
mod gff4_struct_list_element_tests {
    //! `Gff4::BlockRef::GetStructListElement` (0x004DB2E0): element i of a struct list is at the list's offset + 4 + i
    //! times the element's size (`GetTypeSize` 0x004DA630), a struct of the list's template.
    use super::Gff4;
    use super::gff4_has_field_tests::{Field, file};

    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib
    /// dao/core/Gff4.h `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: an unsigned 32-bit number and a generic field, each element naming its own type (DAOLib
    /// dao/core/Gff4.h `Type::U32`, `Type::Generic`).
    const U32: u32 = super::Element::U32 as u32;
    const GENERIC: u32 = 0xFFFF;
    /// What a list's slot holds when the struct has no list (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;

    /// The root's lists: of structs in place, of struct references, one with no data, and a generic list of references.
    const IN_PLACE: u32 = 10;
    const REFERENCES: u32 = 11;
    const ABSENT: u32 = 12;
    const GENERIC_REFERENCES: u32 = 13;
    /// The element template's fields.
    const A: u32 = 100;
    const B: u32 = 101;
    /// The element template's index.
    const ELEM: u32 = 1;

    /// The root (16 bytes) holds the four lists. The in-place list (at 16) holds three 8-byte ELEMs, (1, 10), (2, 20),
    /// (3, 30). The two ELEMs (5, 50) at 76 and (6, 60) at 84 are what the reference list (at 44, slots 84 then 76) and
    /// the generic list (at 56, each element a type word then the slot: 76 then 84) refer to.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (IN_PLACE, ELEM | ((LIST | STRUCT) << 16), 0),
            (REFERENCES, ELEM | ((LIST | STRUCT | REFERENCE) << 16), 4),
            (ABSENT, ELEM | ((LIST | STRUCT) << 16), 8),
            (GENERIC_REFERENCES, GENERIC | ((LIST | REFERENCE) << 16), 12),
        ];
        let elem: &[Field] = &[(A, U32, 0), (B, U32, 4)];
        let generic_elem = ELEM | (STRUCT << 16);
        #[rustfmt::skip]
        let words: &[u32] = &[
            16, 44, NULL, 56,
            3, 1, 10, 2, 20, 3, 30,
            2, 84, 76,
            2, generic_elem, 76, generic_elem, 84,
            5, 50,
            6, 60,
        ];
        let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"ELEM", 8, elem)], &data)).expect("a GFF4 file")
    }

    fn pairs(file: &Gff4, label: u32) -> Vec<(Option<i64>, Option<i64>)> {
        let root = file.root().expect("the top struct");
        root.list(label).iter().map(|e| (e.int(A), e.int(B))).collect()
    }

    /// Element i of a list of structs in place is at the list + 4 + i * the template's size (IMUL at 0x004DB311,
    /// `GetStructSize` 0x004D51F0, ADD 4 at 0x004DB327): the count is skipped and each element reads its own fields.
    #[test]
    fn get_struct_list_element_0x004db2e0_in_place_elements_are_a_template_size_apart() {
        let f = sample();
        assert_eq!(
            pairs(&f, IN_PLACE),
            [(Some(1), Some(10)), (Some(2), Some(20)), (Some(3), Some(30))]
        );
    }

    /// A reference list's slots are 4 apart (`GetTypeSize` 0x004DA64E) and each element is the struct its slot gives,
    /// in the slots' order, not the structs' order in the file.
    #[test]
    fn get_struct_list_element_0x004db2e0_a_reference_element_is_the_struct_its_slot_gives() {
        let f = sample();
        assert_eq!(pairs(&f, REFERENCES), [(Some(6), Some(60)), (Some(5), Some(50))]);
    }

    /// A generic reference list's elements are 8 apart, a type word then the slot (`GetTypeSize` 0x004DA65B: 4 + 4 for
    /// type 0xFFFF).
    #[test]
    fn get_struct_list_element_0x004db2e0_generic_reference_elements_are_8_apart() {
        let f = sample();
        assert_eq!(
            pairs(&f, GENERIC_REFERENCES),
            [(Some(5), Some(50)), (Some(6), Some(60))]
        );
    }

    /// Each element is a struct of the list's template (the list's type word kept at 0x004DB316): it reads that
    /// template's fields and none of the root's.
    #[test]
    fn get_struct_list_element_0x004db2e0_an_element_is_of_the_lists_template() {
        let f = sample();
        let root = f.root().expect("the top struct");
        for label in [IN_PLACE, REFERENCES] {
            let elements = root.list(label);
            assert!(!elements.is_empty());
            for e in elements {
                assert_eq!(e.label(), "ELEM");
                assert!(e.int(A).is_some());
                assert!(e.list(IN_PLACE).is_empty());
            }
        }
    }

    /// A list with no data block (`FindChild` 0x004D9DB0 finds none, JZ at 0x004DB2FE) gives an empty reference: no
    /// element at all.
    #[test]
    fn get_struct_list_element_0x004db2e0_a_list_with_no_block_gives_nothing() {
        let f = sample();
        let root = f.root().expect("the top struct");
        assert!(root.list(ABSENT).is_empty());
    }
}

#[cfg(test)]
mod gff4_root_ref_tests {
    //! `Gff4::File::GetRootRef` (0x004DAAA0): the root is the file's own, at offset 0 of its data, typed by the label
    //! of template 0.
    use super::Gff4;
    use super::gff4_has_field_tests::{Field, U32, file};

    /// The data block as little-endian 32-bit numbers.
    fn data(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// The root's struct type is template 0's label (`GetTemplateViewRef(0)` at 0x004DAAAD, `GetLabel` at 0x004DAAB6),
    /// whatever that label is and wherever a template named ROOT sits.
    #[test]
    fn the_root_is_labelled_by_template_zero() {
        let fields: &[Field] = &[(100, U32, 0)];
        let first =
            Gff4::parse(&file(&[(b"ROOT", 4, fields), (b"OTHR", 4, fields)], &data(&[1]))).expect("a GFF4 file");
        assert_eq!(first.root().expect("the root").label(), "ROOT");
        let swapped =
            Gff4::parse(&file(&[(b"OTHR", 4, fields), (b"ROOT", 4, fields)], &data(&[1]))).expect("a GFF4 file");
        assert_eq!(swapped.root().expect("the root").label(), "OTHR");
    }

    /// `GetLabel` (0x004D51D0) reads the template's own label, which a template with no fields still has: the view's
    /// first-field pointer (0x004D9D2B) plays no part.
    #[test]
    fn a_root_template_with_no_fields_keeps_its_label() {
        let none: &[Field] = &[];
        let gff = Gff4::parse(&file(&[(b"PSAV", 4, none)], &data(&[0]))).expect("a GFF4 file");
        let root = gff.root().expect("the root");
        assert_eq!(root.label(), "PSAV");
        assert_eq!(root.int(100), None);
    }

    /// The root's offset is 0 (0x004DAAC6): its fields are read from the start of the data block, each at its own
    /// offset from there.
    #[test]
    fn the_root_starts_at_the_start_of_the_data() {
        let fields: &[Field] = &[(100, U32, 0), (101, U32, 4)];
        let gff = Gff4::parse(&file(&[(b"ROOT", 8, fields)], &data(&[9, 5]))).expect("a GFF4 file");
        let root = gff.root().expect("the root");
        assert_eq!(root.int(100), Some(9));
        assert_eq!(root.int(101), Some(5));
    }

    /// The root names the file it was taken from (this+0x30 stored at 0x004DAAC4): two files of the same layout give
    /// roots that each read their own data.
    #[test]
    fn the_root_reads_its_own_file() {
        let fields: &[Field] = &[(100, U32, 0)];
        let a = Gff4::parse(&file(&[(b"ROOT", 4, fields)], &data(&[3]))).expect("a GFF4 file");
        let b = Gff4::parse(&file(&[(b"ROOT", 4, fields)], &data(&[8]))).expect("a GFF4 file");
        assert_eq!(a.root().expect("a's root").int(100), Some(3));
        assert_eq!(b.root().expect("b's root").int(100), Some(8));
    }
}

#[cfg(test)]
mod gff4_get_uint8_tests {
    //! `Gff4::BlockRef::GetUInt8` (0x0062AB60): a field the struct's template lists answers its byte in the struct's
    //! data; one it does not list answers the caller's default. Here the reader is
    //! [`Gff4Node::int`](super::Gff4Node::int) and the caller gives the default where it answers `None`, as
    //! [`get_uint8`] does.
    use super::gff4_has_field_tests::{Field, file};
    use super::{Gff4, Gff4Node};

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned byte (`Element::U8`).
    const U8: u32 = super::Element::U8 as u32;

    /// The read as the exe's callers make it: the field's byte, or the default handed in.
    fn get_uint8(node: &Gff4Node<'_>, field: u32, default: u8) -> u8 {
        node.int(field).map_or(default, |v| v as u8)
    }

    /// The top struct lists byte fields 100, 101 and 102 at offsets 0, 1 and 3, and at offset 4 field 200, a struct of
    /// template 1, which lists byte fields 100, 103 and 104 at offsets 0, 2 and 3 of its own.
    fn sample() -> Gff4 {
        let root: &[Field] = &[(100, U8, 0), (101, U8, 1), (102, U8, 3), (200, 1 | (STRUCT << 16), 4)];
        let item: &[Field] = &[(100, U8, 0), (103, U8, 2), (104, U8, 3)];
        let data = [0x11, 0x22, 0x00, 0x33, 0x44, 0x00, 0x55, 0xFF];
        Gff4::parse(&file(&[(b"ROOT", 8, root), (b"ITEM", 4, item)], &data)).expect("a GFF4 file")
    }

    /// A listed field answers the byte stored for it (0x0062AB8A to 0x0062AB9D), whatever default the caller passed and
    /// wherever the field sits in the template.
    #[test]
    fn get_uint8_0x0062ab60_a_listed_field_answers_its_byte() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert_eq!(get_uint8(&root, 100, 9), 0x11);
        assert_eq!(get_uint8(&root, 101, 9), 0x22);
        assert_eq!(get_uint8(&root, 102, 9), 0x33);
    }

    /// A field the template does not list answers the caller's default (`JZ` at 0x0062AB88, the byte read at
    /// 0x0062ABAD), whichever default that is, even next to fields the template lists.
    #[test]
    fn get_uint8_0x0062ab60_an_unlisted_field_answers_the_default() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert_eq!(get_uint8(&root, 103, 9), 9);
        assert_eq!(get_uint8(&root, 99, 0), 0);
        assert_eq!(get_uint8(&root, 99, 0xFF), 0xFF);
    }

    /// The byte is read at the struct's own offset plus the field's (`ADD ECX,EAX` at 0x0062AB98): a struct that starts
    /// 4 bytes into the data reads its fields from there, not from the top struct's bytes, and by its own template.
    #[test]
    fn get_uint8_0x0062ab60_the_byte_is_at_the_structs_offset_plus_the_fields() {
        let gff = sample();
        let item = gff.root().and_then(|r| r.child(200)).expect("the inner struct");
        assert_eq!(get_uint8(&item, 100, 9), 0x44);
        assert_eq!(get_uint8(&item, 103, 9), 0x55);
        // 101 is the top struct's field, not this template's.
        assert_eq!(get_uint8(&item, 101, 9), 9);
    }

    /// The answer is the template's, then the data's: a listed field holding 0 answers 0, not the default (the default
    /// is read only on the `JZ` at 0x0062AB88).
    #[test]
    fn get_uint8_0x0062ab60_a_listed_field_holding_zero_answers_zero() {
        let zero: &[Field] = &[(100, U8, 0)];
        let gff = Gff4::parse(&file(&[(b"ROOT", 4, zero)], &[0, 7, 7, 7])).expect("a GFF4 file");
        assert_eq!(get_uint8(&gff.root().expect("the top struct"), 100, 9), 0);
    }

    /// The byte is unsigned (`uchar`, `MOV AL` at 0x0062A1AB): 0xFF answers 255, not -1.
    #[test]
    fn get_uint8_0x0062ab60_the_byte_is_unsigned() {
        let gff = sample();
        let item = gff.root().and_then(|r| r.child(200)).expect("the inner struct");
        assert_eq!(item.int(104), Some(255));
        assert_eq!(get_uint8(&item, 104, 9), 0xFF);
    }
}

#[cfg(test)]
mod gff4_get_list_element_dword_tests {
    //! `Gff4::BlockRef::GetListElementDword` (0x0067D330): element n of a struct's 32-bit list, as its raw bits; 0
    //! where the struct has no list or the element lies past it. Paragon reads the list whole
    //! ([`super::Gff4Node::numbers`]).
    use super::{Element, Gff4, Gff4Node};

    /// A GFF4 field's flag: the field holds a list (DAOLib dao/core/Gff4.h `kList`).
    const LIST: u32 = 0x8000;
    /// A GFF4 field's types: unsigned and signed 32-bit numbers (`Element::U32`, `Element::S32`).
    const U32: u32 = Element::U32 as u32;
    const S32: u32 = Element::S32 as u32;
    /// What a list's slot holds when the struct has no list (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;
    /// The list fields of the top struct [`with_list`] writes.
    const VALUES: u32 = 100;
    const MISSING: u32 = 101;

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    fn file(templates: &[(&[u8; 4], u32, &[(u32, u32, u32)])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in *list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// A file whose top struct has field [`VALUES`], a list of `element` holding `values` (no list where `None`), and
    /// field [`MISSING`], a list slot holding [`NULL`].
    fn with_list(element: u32, values: Option<&[u32]>) -> Gff4 {
        let root: &[(u32, u32, u32)] = &[
            (VALUES, element | (LIST << 16), 0),
            (MISSING, element | (LIST << 16), 4),
        ];
        let mut data = Vec::new();
        data.extend(values.map_or(NULL, |_| 8).to_le_bytes());
        data.extend(NULL.to_le_bytes());
        if let Some(values) = values {
            data.extend((values.len() as u32).to_le_bytes());
            for v in values {
                data.extend(v.to_le_bytes());
            }
        }
        Gff4::parse(&file(&[(b"ROOT", 8, root)], &data)).expect("a GFF4 file")
    }

    fn root(file: &Gff4) -> Gff4Node<'_> {
        file.root().expect("the top struct")
    }

    /// A list the struct does not have gives nothing (FindChild 0x004D9DB0 finds no block; 0x0067D380 returns 0): a
    /// slot holding the null offset, and a field the template does not list.
    #[test]
    fn get_list_element_dword_0x0067d330_a_list_the_struct_lacks_gives_nothing() {
        let file = with_list(U32, None);
        let root = root(&file);
        assert!(root.numbers(VALUES).is_empty());
        assert!(root.numbers(MISSING).is_empty());
        assert!(root.numbers(999).is_empty());
    }

    /// Element n is the little-endian value at 4 + 4n in the list's block, past its count (0x0067D361, 0x0067D36C).
    #[test]
    fn get_list_element_dword_0x0067d330_element_n_is_the_nth_value_past_the_count() {
        let file = with_list(U32, Some(&[7, 0x0102_0304, 0]));
        let list = root(&file).numbers(VALUES);
        assert_eq!(list[0], 7);
        assert_eq!(list[1], 0x0102_0304);
        assert_eq!(list[2], 0);
    }

    /// The stride is the element type's size (GetTypeSize 0x004DA630): a U32 and an S32 list both step 4 bytes, so each
    /// element is its own value, in the list's order.
    #[test]
    fn get_list_element_dword_0x0067d330_u32_and_s32_lists_step_four_bytes() {
        let values = [10, 20, 30, 40];
        for element in [U32, S32] {
            let file = with_list(element, Some(&values));
            assert_eq!(root(&file).numbers(VALUES), values);
        }
    }

    /// An element past the list: `ReadUint32Checked` (0x00479A90) answers 0 when the element's 4 bytes end beyond the
    /// block's size (`CMP EDX, [ECX + 0xC]; JA` at 0x00479A97, EAX cleared at 0x00479AA9). Paragon's list holds its
    /// count's elements alone, so an index past it gives none.
    #[test]
    fn get_list_element_dword_0x0067d330_nothing_past_the_list_is_read() {
        let file = with_list(U32, Some(&[5, 6]));
        let list = root(&file).numbers(VALUES);
        assert_eq!(list.len(), 2);
        assert_eq!(list.get(2), None);
        let empty = with_list(U32, Some(&[]));
        assert!(root(&empty).numbers(VALUES).is_empty());
    }

    /// The value is the raw 32 bits, unsigned: an S32 list's -1 and minimum come back as their two's-complement
    /// patterns.
    #[test]
    fn get_list_element_dword_0x0067d330_a_negative_s32_comes_back_as_its_bits() {
        let file = with_list(S32, Some(&[(-1i32) as u32, i32::MIN as u32, 3]));
        assert_eq!(root(&file).numbers(VALUES), [0xFFFF_FFFF, 0x8000_0000, 3]);
    }
}

#[cfg(test)]
mod gff4_read_list_by_id_tests {
    //! `Gff4::StructReader::ReadListById` (0x00456B40): a struct's list by field id. The template view
    //! (`GetTemplateView` 0x004D54D0) finds the field (`FindFieldById` 0x004D5230), and `ReadList` (0x00456990) gives
    //! the list at the file's data block plus the offset the struct holds, as the field's type. A field the template
    //! does not list, or a slot holding -1, gives an empty list. Paragon reads the list whole
    //! ([`super::Gff4Node::list`], [`super::Gff4Node::numbers`], [`super::Gff4Node::list_bytes`]).
    use super::{Element, Gff4, Gff4Node};

    /// A GFF4 field's flags: a list, and a struct (DAOLib dao/core/Gff4.h `kList`, `kStruct`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    const U32: u32 = Element::U32 as u32;
    /// What a list's slot holds when the struct has no list (`CMP EAX, -0x1` at 0x004569A5).
    const NULL: u32 = 0xFFFF_FFFF;
    /// The top struct's fields in [`sample`]: a list of numbers, a list slot holding [`NULL`], a list of structs and a
    /// plain number.
    const NUMBERS: u32 = 10;
    const MISSING: u32 = 11;
    const STRUCTS: u32 = 12;
    const PLAIN: u32 = 13;
    /// The field of each struct in the [`STRUCTS`] list.
    const ELEMENT_VALUE: u32 = 1;

    type Field = (u32, u32, u32);

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in *list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// The top struct (16 bytes) holds [`NUMBERS`], a U32 list of 5 and 6 at data offset 16; [`MISSING`], [`NULL`];
    /// [`STRUCTS`], a list of two ELEM structs (template 1) at data offset 28, whose [`ELEMENT_VALUE`] fields hold 70
    /// and 80; and [`PLAIN`], 9. The struct-list field is listed first, so fields are found by id, not by place.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (STRUCTS, 1 | ((LIST | STRUCT) << 16), 8),
            (NUMBERS, U32 | (LIST << 16), 0),
            (MISSING, U32 | (LIST << 16), 4),
            (PLAIN, U32, 12),
        ];
        let element: &[Field] = &[(ELEMENT_VALUE, U32, 0)];
        let mut data = Vec::new();
        for v in [16u32, NULL, 28, 9, 2, 5, 6, 2, 70, 80] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"ELEM", 4, element)], &data)).expect("a GFF4 file")
    }

    fn root(file: &Gff4) -> Gff4Node<'_> {
        file.root().expect("the top struct")
    }

    /// A listed field whose slot is not -1 gives its list: the elements at the data block plus the slot's offset
    /// (0x004569AE to 0x004569BE), past the count.
    #[test]
    fn read_list_by_id_a_listed_field_gives_its_list() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.numbers(NUMBERS), [5, 6]);
        let structs = root.list(STRUCTS);
        assert_eq!(structs.len(), 2);
        assert_eq!(structs[0].int(ELEMENT_VALUE), Some(70));
        assert_eq!(structs[1].int(ELEMENT_VALUE), Some(80));
    }

    /// The list is read as the field's type (`MOVZX ESI, word ptr [EDX + 0x4]` at 0x004569AA): a U32 list's elements
    /// are 4 bytes each, little-endian; a struct list's elements are structs of the template the field names.
    #[test]
    fn read_list_by_id_the_list_takes_the_fields_type() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.list_bytes(NUMBERS, Element::U32), [5, 0, 0, 0, 6, 0, 0, 0]);
        assert!(root.list(STRUCTS).iter().all(|s| s.label() == "ELEM"));
    }

    /// An id the template does not list gives an empty list (`FindFieldById` returns null; `JZ` at 0x0045699A).
    #[test]
    fn read_list_by_id_an_unlisted_id_gives_an_empty_list() {
        let file = sample();
        let root = root(&file);
        for id in [0, 14, 99, u32::MAX] {
            assert!(root.numbers(id).is_empty());
            assert!(root.list(id).is_empty());
            assert!(root.list_bytes(id, Element::U32).is_empty());
        }
    }

    /// A listed field whose slot holds -1 gives an empty list (`CMP EAX, -0x1; JZ` at 0x004569A5).
    #[test]
    fn read_list_by_id_a_slot_holding_minus_one_gives_an_empty_list() {
        let file = sample();
        let root = root(&file);
        assert!(root.numbers(MISSING).is_empty());
        assert!(root.list_bytes(MISSING, Element::U32).is_empty());
    }

    /// The field is found by its id among the struct's others (0x00456B4B to 0x00456B5A), wherever the template lists
    /// it: each id gives its own list, and a plain field beside them is still read as itself.
    #[test]
    fn read_list_by_id_each_id_finds_its_own_field() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.numbers(NUMBERS), [5, 6]);
        assert_eq!(root.list(STRUCTS).len(), 2);
        assert!(root.numbers(MISSING).is_empty());
        assert_eq!(root.int(PLAIN), Some(9));
    }
}

#[cfg(test)]
mod gff4_list_element_byte_tests {
    //! `Gff4::BlockRef::GetListElementByte` (0x0047C940): element i of a list is the byte at 4 + i * the element type's
    //! size in the list's block, 0 where the struct has no such list or the byte lies past the block. Paragon reads the
    //! list whole ([`Gff4Node::list_bytes`]) and its callers take element i from it.
    use super::{Element, Gff4};

    /// A template's field: (id, type | flags << 16, offset).
    type Field = (u32, u32, u32);

    /// A GFF4 file (of type CONV, which nothing here reads): the header, each template (label, size, fields), then the
    /// data block, the root struct at its start.
    fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  CONVV0.2".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in *list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// A GFF4 field's flag: the field holds a list (DAOLib dao/core/Gff4.h `kList`).
    const LIST: u32 = 0x8000;
    /// The byte list's field id, the 16-bit list's, and one the root does not list.
    const BYTES: u32 = 100;
    const WORDS: u32 = 101;
    const ABSENT: u32 = 102;

    /// A file whose root holds a U8 list of `bytes` (field 100) and a U16 list of `words` (field 101). Each field's
    /// slot is the list's offset in the data; a list is its count dword, then its elements. The words' list follows the
    /// bytes'.
    fn with_lists(bytes: &[u8], words: &[u16]) -> Gff4 {
        let root: &[Field] = &[
            (BYTES, Element::U8 as u32 | (LIST << 16), 0),
            (WORDS, Element::U16 as u32 | (LIST << 16), 4),
        ];
        let bytes_at = 8u32;
        let words_at = bytes_at + 4 + bytes.len() as u32;
        let mut data = bytes_at.to_le_bytes().to_vec();
        data.extend(words_at.to_le_bytes());
        data.extend((bytes.len() as u32).to_le_bytes());
        data.extend_from_slice(bytes);
        data.extend((words.len() as u32).to_le_bytes());
        for w in words {
            data.extend(w.to_le_bytes());
        }
        Gff4::parse(&file(&[(b"ROOT", 8, root)], &data)).expect("a GFF4 file")
    }

    /// Element i as a caller takes it from the list read whole: the byte at i, 0 where the list has none.
    fn element(list: &[u8], i: usize) -> u8 {
        list.get(i).copied().unwrap_or(0)
    }

    /// A list the struct does not have (`FindChild` 0x004D9DB0 false, JZ at 0x0047C95E) reads 0 at every index
    /// (XOR AL,AL at 0x0047C990).
    #[test]
    fn get_list_element_byte_0x0047c940_a_missing_list_reads_zero() {
        let gff = with_lists(&[5, 6, 7], &[]);
        let root = gff.root().expect("the top struct");
        let absent = root.bytes(ABSENT);
        assert!(absent.is_empty());
        for i in 0..7 {
            assert_eq!(element(&absent, i), 0);
        }
    }

    /// Element i is the byte at 4 + i * size (IMUL at 0x0047C971, ADD EAX,0x4 at 0x0047C97C): the count dword is
    /// skipped, so element 0 is the first byte saved, not the count.
    #[test]
    fn get_list_element_byte_0x0047c940_skips_the_count_dword() {
        let gff = with_lists(&[5, 6, 7], &[]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list, [5, 6, 7]);
        assert_eq!(element(&list, 0), 5);
        assert_eq!(element(&list, 2), 7);
    }

    /// The stride is the list's element type's size (`GetTypeSizeFwd` 0x004DAB10 on the ref's type): a byte list's
    /// elements are consecutive bytes, and a 16-bit list's element i starts at byte 2 * i, its low byte first.
    #[test]
    fn get_list_element_byte_0x0047c940_strides_by_the_element_type_size() {
        let gff = with_lists(&[1, 2, 3, 4], &[0x0102, 0x0304]);
        let root = gff.root().expect("the top struct");
        let bytes = root.bytes(BYTES);
        for i in 0..4 {
            assert_eq!(element(&bytes, i), i as u8 + 1);
        }
        let words = root.list_bytes(WORDS, Element::U16);
        assert_eq!(words, [0x02, 0x01, 0x04, 0x03]);
        assert_eq!(element(&words, 2), 0x04);
    }

    /// A byte past the list's block reads 0 (`ReadByteChecked` 0x00479AB0: offset + 1 > block size, JA at 0x00479ABA,
    /// XOR AL,AL at 0x00479AC9), never the count or the elements of the list that follows it in the file. An empty list
    /// reads 0 at index 0.
    #[test]
    fn get_list_element_byte_0x0047c940_past_the_list_reads_zero() {
        let gff = with_lists(&[9, 8], &[0x0707, 0x0707]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list.len(), 2);
        for i in 2..7 {
            assert_eq!(element(&list, i), 0);
        }
        let empty = with_lists(&[], &[0x0707]);
        let none = empty.root().expect("the top struct").bytes(BYTES);
        assert!(none.is_empty());
        assert_eq!(element(&none, 0), 0);
    }

    /// An element in range is its stored byte unchanged, every value included: 0xFF reads 0xFF and 0 reads 0 (the
    /// byte `ReadByte` 0x0062A1A0 loads at 0x0062A1AB, returned in AL).
    #[test]
    fn get_list_element_byte_0x0047c940_returns_the_stored_byte_unchanged() {
        let gff = with_lists(&[0xFF, 0, 0x80, 0x7F], &[]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list, [0xFF, 0, 0x80, 0x7F]);
        assert_eq!(element(&list, 0), 0xFF);
        assert_eq!(element(&list, 1), 0);
    }
}

#[cfg(test)]
mod room_anim_tree_tests {
    //! A room's animation tree (core's anb::RoomTreeOf), as room model creation (0x0053A510) plays a placed model's
    //! DefaultAnimation from its BlendTreeName + ".anb".
    use super::{RoomAnimNode, RoomAnimTree};

    /// Fixture: Redcliffe's water-wheel room's tree as the game ships it (lak100d_4_4_0.anb), with a third node added
    /// that plays once at half speed, to tell Speed and NoLoop from their defaults.
    const TREE: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\r\n<!-- Exported by EditorLvl --><ModelAnimationTree Name=\"lak100d_4_4_0\">\r\n",
        "\t<AnimationTree Name=\"VectorBlend\" Type=\"Vector3\">\r\n",
        "\t\t<AnimationNode Name=\"RootAnimationNode\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\">\r\n",
        "\t\t\t<AnimationNode Name=\"FHE_WtrWhl_0.Turn\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\" NoLoop=\"False\" Animation=\"FHE_WtrWhl_0.Turn.ani\"/>\r\n",
        "\t\t\t<AnimationNode Name=\"prp_rowboat01_0.boat\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\" NoLoop=\"False\" Animation=\"prp_rowboat01_0.boat.ani\"/>\r\n",
        "\t\t\t<AnimationNode Name=\"once\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"0.5\" NoLoop=\"True\" Animation=\"once.ani\"/>\r\n",
        "\t\t</AnimationNode>\r\n\t</AnimationTree>\r\n</ModelAnimationTree>"
    );

    /// A placed model's DefaultAnimation names its node in any case, and the node gives its clip, its Speed and whether
    /// it loops.
    #[test]
    fn a_default_animation_finds_its_node_in_any_case() {
        let tree = RoomAnimTree::parse(TREE.as_bytes()).expect("a room tree");
        let wheel = RoomAnimNode {
            clip: "FHE_WtrWhl_0.Turn.ani".into(),
            speed: 1.0,
            no_loop: false,
        };
        assert_eq!(tree.find("fhe_wtrwhl_0.turn"), Some(wheel));
        let once = tree.find("ONCE").expect("the node that plays once");
        assert_eq!((once.clip.as_str(), once.speed, once.no_loop), ("once.ani", 0.5, true));
    }

    /// A node with no clip of its own (the tree's root, which holds the others) is no animation to play, and a name no
    /// node has finds none.
    #[test]
    fn a_node_without_a_clip_or_a_name_not_there_is_none() {
        let tree = RoomAnimTree::parse(TREE.as_bytes()).expect("a room tree");
        assert_eq!(tree.find("RootAnimationNode"), None);
        assert_eq!(tree.find("fhec_windmillwhl_0.wind"), None);
    }

    /// Text that is no ModelAnimationTree is refused, rather than taken as a tree with no nodes.
    #[test]
    fn text_that_is_no_room_tree_is_refused() {
        assert!(RoomAnimTree::parse(b"<MaterialObject Name=\"x\"/>").is_err());
    }
}

#[cfg(test)]
mod select_technique_tests {
    //! `MaterialLogicBlock::SelectTechnique` (0x005073C0), the walk [`Materials::semantics`] and
    //! [`Materials::pass_loaded`] choose a semantic's technique by (core's `mat::Select`), on a shader model 3 device.
    //! Each test writes its own materials.erf of one definition under the temporary directory; none reads the install.
    use super::Materials;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Fixture: the definition each archive holds, and its one semantic.
    const DEFINITION: &str = "M.mat";
    const SEMANTIC: &str = "S";
    /// Fixture: the shader of a technique whose passes do not load (`ValidatePasses` 0x00506E40 false).
    const GONE: &str = "gone";
    /// Fixture: the shader of a technique whose passes load.
    const THERE: &str = "there";

    /// A version 2.0 archive of one file (DAOLib dao/core/Erf.cpp: "ERF V2.0" as UTF-16, the count at 16, entries of 72
    /// bytes from 32: the name as 32 UTF-16 units, where the bytes start, how many).
    fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
        let utf16 = |text: &str, units: usize| {
            let mut out: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            out.resize(units * 2, 0);
            out
        };
        let mut out = utf16("ERF V2.0", 8);
        out.extend(1u32.to_le_bytes());
        out.extend([0u8; 12]);
        out.extend(utf16(name, 32));
        out.extend(104u32.to_le_bytes());
        out.extend(u32::try_from(bytes.len()).expect("a small file").to_le_bytes());
        assert_eq!(out.len(), 104);
        out.extend(bytes);
        out
    }

    /// The technique the semantic of a definition whose tree is `logic` draws with at `detail`, and whether the
    /// semantic is valid; "" for no technique. A shader named [`GONE`] is not found, every other is.
    fn chosen(logic: &str, detail: i32) -> (String, bool) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let game: PathBuf = std::env::temp_dir().join(format!(
            "paragon_select_technique_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let data = game.join("packages").join("core").join("data");
        std::fs::create_dir_all(&data).expect("a temporary directory");
        let xml = format!(r#"<Material Name="M"><Semantic Name="{SEMANTIC}">{logic}</Semantic></Material>"#);
        std::fs::write(
            data.join("materials.erf"),
            archive(&format!("{DEFINITION}.xml").to_ascii_lowercase(), xml.as_bytes()),
        )
        .expect("the archive written");
        let found = {
            let materials = Materials::open(&game).expect("the archive opened");
            materials.set_detail(detail);
            let exists = |resource: &str| !resource.starts_with(GONE);
            let semantics = materials
                .semantics(DEFINITION, Some(&exists))
                .unwrap_or_else(|e| panic!("{logic}: {e:?}"));
            assert_eq!(semantics.len(), 1, "{logic}");
            assert_eq!(semantics[0].name, SEMANTIC);
            (semantics[0].technique.clone(), semantics[0].valid)
        };
        let _ = std::fs::remove_dir_all(&game);
        found
    }

    /// A technique called `name` of one pass whose two shaders are `shader`'s.
    fn technique(name: &str, shader: &str) -> String {
        format!(
            r#"<Technique Name="{name}"><Pass Name="P" VertexShader="{shader}.vsh" PixelShader="{shader}.psh" State="a.sta"/></Technique>"#
        )
    }

    /// A block with the test `test` ("" for none) holding the technique `name`, whose passes load.
    fn leaf(test: &str, name: &str) -> String {
        leaf_of(test, name, THERE)
    }

    /// [`leaf`] with the technique's shaders named `shader`.
    fn leaf_of(test: &str, name: &str, shader: &str) -> String {
        let test = if test.is_empty() {
            String::new()
        } else {
            format!("<LogicTest {test}/>")
        };
        format!("<Logic>{test}{}</Logic>", technique(name, shader))
    }

    /// A block whose tests fail gives nothing and the blocks inside it are not walked (0x005073D0): a shader model 2
    /// block fails on the shader model 3 device above detail 0 (`TestsPass` 0x00507280), with the block inside that
    /// would have given a technique; at detail 0 the same tree gives it.
    #[test]
    fn select_technique_0x005073c0_a_block_whose_tests_fail_gives_nothing_with_its_blocks() {
        let tree = format!(r#"<Logic><LogicTest ShaderModel="2"/>{}</Logic>"#, leaf("", "inner"));
        assert_eq!(chosen(&tree, 3), (String::new(), false));
        assert_eq!(chosen(&tree, 0), ("inner".to_owned(), true));
    }

    /// A block whose tests pass gives its own technique when its passes load (0x005073EC), with a test or with none.
    #[test]
    fn select_technique_0x005073c0_a_block_gives_its_technique_when_its_passes_load() {
        assert_eq!(chosen(&leaf(r#"ShaderModel="3""#, "own"), 3), ("own".to_owned(), true));
        assert_eq!(chosen(&leaf("", "own"), 3), ("own".to_owned(), true));
    }

    /// A block whose technique's passes do not load gives nothing (0x005073E0 to 0x005073E9), and the semantic is left
    /// without a technique.
    #[test]
    fn select_technique_0x005073c0_a_technique_whose_passes_do_not_load_gives_nothing() {
        assert_eq!(chosen(&leaf_of("", "own", GONE), 3), (String::new(), false));
        assert_eq!(
            chosen(&leaf_of(r#"ShaderModel="3""#, "own", GONE), 3),
            (String::new(), false)
        );
    }

    /// A block with no technique gives the first technique the blocks inside it give, in the file's order; one whose
    /// tests fail and one whose passes do not load do not stop the ones after them (0x00507437 to 0x00507440).
    #[test]
    fn select_technique_0x005073c0_the_first_inner_block_that_gives_a_technique_is_taken() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
            leaf("", "first"),
            leaf("", "second"),
        );
        assert_eq!(chosen(&tree, 3), ("first".to_owned(), true));
    }

    /// The walk goes into a block inside a block (the call to itself at 0x00507432): the inner one's technique comes
    /// back through both, ahead of a later block of the root; an inner block none of whose own gives one hands on to
    /// the root's next.
    #[test]
    fn select_technique_0x005073c0_an_inner_blocks_inner_block_is_walked() {
        let tree = format!(
            r#"<Logic><Logic><LogicTest ShaderModel="3"/>{}{}</Logic>{}</Logic>"#,
            leaf_of("", "unloaded", GONE),
            leaf("", "deep"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("deep".to_owned(), true));
        let tree = format!(
            "<Logic><Logic>{}{}</Logic>{}</Logic>",
            leaf_of("", "unloaded", GONE),
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("later".to_owned(), true));
    }

    /// A block with no technique, none of whose inner blocks gives one, gives nothing (0x00507442 to 0x00507446), and
    /// the semantic it is the tree of is not valid.
    #[test]
    fn select_technique_0x005073c0_no_inner_block_giving_one_gives_nothing() {
        let tree = format!(
            "<Logic>{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
        );
        assert_eq!(chosen(&tree, 3), (String::new(), false));
    }

    /// The blocks are taken by `TestsPass` 0x00507280 at the graphics detail: of blocks for HIGH, MEDIUM, LOW and
    /// shader model 2 in that order, detail 3 takes the first, 2 the MEDIUM one (HIGH is admitted at 3 alone), 1 the
    /// LOW one, and 0, where every detail test and shader model 3 test fails, the shader model 2 one.
    #[test]
    fn select_technique_0x005073c0_the_detail_level_picks_the_first_block_it_admits() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="3" Detail="HIGH""#, "high"),
            leaf(r#"ShaderModel="3" Detail="MEDIUM""#, "medium"),
            leaf(r#"ShaderModel="3" Detail="LOW""#, "low"),
            leaf(r#"ShaderModel="2""#, "sm2"),
        );
        for (detail, wanted) in [(3, "high"), (2, "medium"), (1, "low"), (0, "sm2")] {
            assert_eq!(chosen(&tree, detail), (wanted.to_owned(), true), "detail {detail}");
        }
    }
}
