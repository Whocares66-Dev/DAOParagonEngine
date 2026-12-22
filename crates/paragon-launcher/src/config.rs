//! Persistent configuration model for `DragonAge.ini` and `paragon.ini`, plus resolution list assembly.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::i18n::LocaleOption;
use crate::ini::{IniDocument, unquote_profile_value};
use paragon_assets::BindlessMode;

/// Standard desktop resolutions matching the game's built-in `ScreenResList` (`options/video.rs`).
pub const STANDARD_RESOLUTIONS: [(u32, u32); 14] = [
    (1280, 720),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 1080),
    (3840, 1200),
    (3840, 1600),
    (3840, 2160),
    (3840, 2400),
    (5120, 1440),
    (5120, 2160),
    (7680, 2160),
];

/// Formats a resolution with the same standard aspect-ratio suffix as the in-game Options screen.
pub fn format_resolution(w: u32, h: u32) -> String {
    let suffix = if h == 0 {
        ""
    } else {
        let ratio = (w as f32) / (h as f32);
        let matches = |target: f32| (ratio - target).abs() < 1e-3;
        if matches(5.0 / 4.0) {
            " (5:4)"
        } else if matches(4.0 / 3.0) {
            " (4:3)"
        } else if matches(16.0 / 10.0) {
            " (16:10)"
        } else if matches(16.0 / 9.0) {
            " (16:9)"
        } else if matches(21.0 / 9.0) || matches(64.0 / 27.0) || matches(43.0 / 18.0) || matches(12.0 / 5.0) {
            " (21:9)"
        } else if matches(32.0 / 10.0) {
            " (32:10)"
        } else if matches(32.0 / 9.0) {
            " (32:9)"
        } else {
            ""
        }
    };
    format!("{w} x {h}{suffix}")
}

/// Paths to Paragon's real config files (`DragonAge.ini` and `paragon.ini`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPaths {
    pub options_ini: PathBuf,
    pub paragon_ini: PathBuf,
}

impl ConfigPaths {
    /// Resolves `DragonAge.ini` and `paragon.ini`, respecting an explicit `PARAGON_OPTIONS` override when provided.
    pub fn resolve(options_override: Option<&Path>) -> Option<Self> {
        if let Some(override_path) = options_override.filter(|p| !p.as_os_str().is_empty()) {
            let options_ini = override_path.to_path_buf();
            let paragon_ini = options_ini.parent()?.join("paragon.ini");
            return Some(Self {
                options_ini,
                paragon_ini,
            });
        }
        let options_ini = paragon_assets::profile_folder()
            .map(|dir| dir.join("Settings").join("DragonAge.ini"))
            .or_else(|| paragon_assets::save::app_data_dir().map(|dir| dir.join("DragonAge.ini")))?;
        let paragon_ini = paragon_assets::save::app_data_dir()
            .map(|dir| dir.join("paragon.ini"))
            .or_else(|| options_ini.parent().map(|dir| dir.join("paragon.ini")))?;
        Some(Self {
            options_ini,
            paragon_ini,
        })
    }
}

/// Reads `PARAGON_OPTIONS` from the environment if set and non-empty.
pub fn env_options_file() -> Option<PathBuf> {
    std::env::var_os("PARAGON_OPTIONS")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Reads `PARAGON_GAME` from the environment if set and non-empty.
pub fn env_game_dir() -> Option<PathBuf> {
    std::env::var_os("PARAGON_GAME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Display mode persisted in `[VideoOptions] FullScreen` (`0` = Windowed, `1` = Full Screen).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayModeOption {
    Windowed,
    #[default]
    FullScreen,
}

impl DisplayModeOption {
    pub const ALL: [Self; 2] = [Self::FullScreen, Self::Windowed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Windowed => "Windowed",
            Self::FullScreen => "Full Screen",
        }
    }

    pub fn ini_value(self) -> &'static str {
        match self {
            Self::Windowed => "0",
            Self::FullScreen => "1",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if let Ok(num) = trimmed.parse::<f32>() {
            return Some(if num == 0.0 { Self::Windowed } else { Self::FullScreen });
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "false" | "off" | "windowed" => Some(Self::Windowed),
            "true" | "on" | "fullscreen" => Some(Self::FullScreen),
            _ => None,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Windowed => Self::FullScreen,
            Self::FullScreen => Self::Windowed,
        }
    }
}

/// MSAA level persisted in `[VideoOptions] AntialiasingLevel` (`0`, `2`, `4`, `8`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MsaaLevel {
    #[default]
    Off,
    X2,
    X4,
    X8,
}

impl MsaaLevel {
    #[cfg(target_os = "macos")]
    const SUPPORTED: [Self; 3] = [Self::Off, Self::X2, Self::X4];
    #[cfg(not(target_os = "macos"))]
    const SUPPORTED: [Self; 4] = [Self::Off, Self::X2, Self::X4, Self::X8];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::X2 => "2x MSAA",
            Self::X4 => "4x MSAA",
            Self::X8 => "8x MSAA",
        }
    }

    pub fn ini_value(self) -> &'static str {
        match self {
            Self::Off => "0",
            Self::X2 => "2",
            Self::X4 => "4",
            Self::X8 => "8",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        let n = raw.trim().parse::<f32>().ok()? as i32;
        Some(match n {
            ..=0 => Self::Off,
            1..=2 => Self::X2,
            3..=4 => Self::X4,
            #[cfg(target_os = "macos")]
            _ => Self::X4,
            #[cfg(not(target_os = "macos"))]
            _ => Self::X8,
        })
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::SUPPORTED, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::SUPPORTED, self, delta)
    }
}

/// Graphics detail level persisted in `[VideoOptions] GraphicsDetailLevel` (`0`..=`3`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphicsDetail {
    Low,
    Medium,
    High,
    #[default]
    VeryHigh,
}

impl GraphicsDetail {
    const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::VeryHigh];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::VeryHigh => "Very High",
        }
    }

    pub fn ini_value(self) -> &'static str {
        match self {
            Self::Low => "0",
            Self::Medium => "1",
            Self::High => "2",
            Self::VeryHigh => "3",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        let n = raw.trim().parse::<f32>().ok()? as i32;
        Some(match n {
            ..=0 => Self::Low,
            1 => Self::Medium,
            2 => Self::High,
            _ => Self::VeryHigh,
        })
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::ALL, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::ALL, self, delta)
    }
}

/// Texture detail level persisted in `[VideoOptions] TexturePack` (`0`..=`2`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextureDetail {
    Low,
    #[default]
    Medium,
    High,
}

impl TextureDetail {
    const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    pub fn ini_value(self) -> &'static str {
        match self {
            Self::Low => "0",
            Self::Medium => "1",
            Self::High => "2",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        let n = raw.trim().parse::<f32>().ok()? as i32;
        Some(match n {
            ..=0 => Self::Low,
            1 => Self::Medium,
            _ => Self::High,
        })
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::ALL, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::ALL, self, delta)
    }
}

/// Paragon LOD distance multiplier persisted in `[Graphics] LodDistance`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LodDistance {
    X1,
    #[default]
    X2,
    X4,
    X8,
    Max,
}

impl LodDistance {
    const ALL: [Self; 5] = [Self::X1, Self::X2, Self::X4, Self::X8, Self::Max];

    pub fn label(self) -> &'static str {
        match self {
            Self::X1 => "1x",
            Self::X2 => "2x",
            Self::X4 => "4x",
            Self::X8 => "8x",
            Self::Max => "Max",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "1x" => Some(Self::X1),
            "1" | "2x" => Some(Self::X2),
            "2" | "4x" => Some(Self::X4),
            "3" | "8x" => Some(Self::X8),
            "4" | "max" | "unlimited" => Some(Self::Max),
            _ => None,
        }
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::ALL, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::ALL, self, delta)
    }
}

/// Paragon Upscaling mode persisted in `[Graphics] Upscaling` (MetalFX on macOS, FSR 3.1 on Vulkan).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpscalingOption {
    #[default]
    Off,
    X1,
    X1_5,
    X2,
}

impl UpscalingOption {
    const ALL: [Self; 4] = [Self::Off, Self::X1, Self::X1_5, Self::X2];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::X1 => "1x",
            Self::X1_5 => "1.5x",
            Self::X2 => "2x",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "none" => Some(Self::Off),
            "1" | "1x" | "on" | "true" | "native" => Some(Self::X1),
            "1.5" | "1.5x" | "quality" => Some(Self::X1_5),
            "2" | "2x" | "performance" => Some(Self::X2),
            _ => None,
        }
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::ALL, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::ALL, self, delta)
    }
}

/// Paragon Ambient Occlusion preset persisted in `[Graphics] EnhancedAo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AoLevel {
    Off,
    Low,
    #[default]
    Medium,
    High,
}

impl AoLevel {
    const ALL: [Self; 4] = [Self::Off, Self::Low, Self::Medium, Self::High];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Off),
            "1" | "low" => Some(Self::Low),
            "2" | "medium" | "med" | "on" | "true" => Some(Self::Medium),
            "3" | "high" => Some(Self::High),
            _ => None,
        }
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::ALL, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::ALL, self, delta)
    }
}

/// Paragon Bloom preset persisted in `[Graphics] EnhancedBloom`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BloomOption {
    Vanilla,
    #[default]
    Natural,
    Highlights,
}

impl BloomOption {
    pub const ALL: [Self; 3] = [Self::Vanilla, Self::Natural, Self::Highlights];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Natural => "Natural",
            Self::Highlights => "Highlights",
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "vanilla" | "off" | "false" => Some(Self::Vanilla),
            "1" | "natural" | "on" | "true" => Some(Self::Natural),
            "2" | "highlights" | "hdr" | "additive" => Some(Self::Highlights),
            _ => None,
        }
    }

    pub fn step(self, delta: isize) -> Self {
        step_clamped(&Self::ALL, self, delta)
    }

    pub fn can_step(self, delta: isize) -> bool {
        can_step_slice(&Self::ALL, self, delta)
    }
}

pub(crate) fn step_clamped<T: Copy + PartialEq>(all: &[T], current: T, delta: isize) -> T {
    let max = (all.len() - 1) as isize;
    let idx = all.iter().position(|&item| item == current).unwrap_or(0) as isize;
    let next = (idx + delta).clamp(0, max) as usize;
    all[next]
}

pub(crate) fn can_step_slice<T: Copy + PartialEq>(all: &[T], current: T, delta: isize) -> bool {
    let max = (all.len() - 1) as isize;
    let idx = all.iter().position(|&item| item == current).unwrap_or(0) as isize;
    let next = (idx + delta).clamp(0, max);
    next != idx
}

/// Display, audio, and language settings backed by `DragonAge.ini` (`[GameOptions]`, `[VideoOptions]`, `[AudioOptions]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionsConfig {
    pub locale: LocaleOption,
    pub resolution: (u32, u32),
    pub display_mode: DisplayModeOption,
    pub vsync: bool,
    pub msaa: MsaaLevel,
    pub graphics_detail: GraphicsDetail,
    pub texture_detail: TextureDetail,
    pub sound_enabled: bool,
}

impl Default for OptionsConfig {
    fn default() -> Self {
        Self {
            locale: LocaleOption::EnUs,
            resolution: (1024, 768),
            display_mode: DisplayModeOption::FullScreen,
            vsync: false,
            msaa: MsaaLevel::Off,
            graphics_detail: GraphicsDetail::VeryHigh,
            texture_detail: TextureDetail::Medium,
            sound_enabled: true,
        }
    }
}

/// Paragon engine & launcher settings backed by `paragon.ini`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParagonConfig {
    pub game_dir: PathBuf,
    pub lod_distance: LodDistance,
    pub upscaling: UpscalingOption,
    pub smaa: bool,
    pub ao: AoLevel,
    pub bloom: BloomOption,
    pub bindless: BindlessMode,
    pub controlled_tactics: bool,
    pub show_stats: bool,
}

impl ParagonConfig {
    fn write_bindless(&self, doc: &mut IniDocument) {
        if self.bindless == BindlessMode::Auto {
            doc.remove("Launcher", "Bindless");
        } else {
            doc.set("Launcher", "Bindless", self.bindless.label(), true);
        }
    }
}

impl Default for ParagonConfig {
    fn default() -> Self {
        Self {
            game_dir: PathBuf::new(),
            lod_distance: LodDistance::default(),
            upscaling: UpscalingOption::default(),
            smaa: true,
            ao: AoLevel::default(),
            bloom: BloomOption::default(),
            bindless: BindlessMode::Auto,
            controlled_tactics: false,
            show_stats: false,
        }
    }
}

/// Full launcher configuration spanning `DragonAge.ini` and `paragon.ini`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LauncherConfig {
    pub options: OptionsConfig,
    pub paragon: ParagonConfig,
}

impl LauncherConfig {
    /// Parses configuration from raw INI text sources: optional vanilla `DragonAge.ini` base,
    /// an optional `PARAGON_OPTIONS` overlay, and `paragon.ini`.
    pub fn load_from_texts(game_ini: Option<&str>, options_ini: Option<&str>, paragon_ini: Option<&str>) -> Self {
        let mut config = Self::default();

        let game_doc = game_ini.map(IniDocument::parse);
        let own_doc = options_ini.map(IniDocument::parse);
        let read_opt = |section: &str, key: &str| -> Option<String> {
            own_doc
                .as_ref()
                .and_then(|d| d.get(section, key))
                .or_else(|| game_doc.as_ref().and_then(|d| d.get(section, key)))
                .map(|raw| unquote_profile_value(raw).trim().to_owned())
                .filter(|s| !s.is_empty())
        };

        if let Some(raw) = read_opt("GameOptions", "Locale")
            && let Some(locale) = LocaleOption::from_ini(&raw)
        {
            config.options.locale = locale;
        }
        let width = read_opt("VideoOptions", "ResolutionWidth")
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&w| w >= 200);
        let height = read_opt("VideoOptions", "ResolutionHeight")
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&h| h >= 200);
        if let (Some(w), Some(h)) = (width, height) {
            config.options.resolution = (w, h);
        }
        if let Some(raw) = read_opt("VideoOptions", "FullScreen")
            && let Some(mode) = DisplayModeOption::from_ini(&raw)
        {
            config.options.display_mode = mode;
        }
        if let Some(raw) = read_opt("VideoOptions", "UseVSync")
            && let Some(vsync) = parse_numeric_bool(&raw)
        {
            config.options.vsync = vsync;
        }
        if let Some(raw) = read_opt("VideoOptions", "AntialiasingLevel")
            && let Some(msaa) = MsaaLevel::from_ini(&raw)
        {
            config.options.msaa = msaa;
        }
        if let Some(raw) = read_opt("VideoOptions", "GraphicsDetailLevel")
            && let Some(detail) = GraphicsDetail::from_ini(&raw)
        {
            config.options.graphics_detail = detail;
        }
        if let Some(raw) = read_opt("VideoOptions", "TexturePack")
            && let Some(tex) = TextureDetail::from_ini(&raw)
        {
            config.options.texture_detail = tex;
        }
        if let Some(raw) = read_opt("AudioOptions", "SoundDisabled")
            && let Some(disabled) = parse_numeric_bool(&raw)
        {
            config.options.sound_enabled = !disabled;
        }

        if let Some(paragon_text) = paragon_ini {
            let doc = IniDocument::parse(paragon_text);
            if let Some(dir) = doc.get("Launcher", "GameDir").map(str::trim).filter(|s| !s.is_empty()) {
                config.paragon.game_dir = PathBuf::from(dir);
            }
            if let Some(raw) = doc.get("Launcher", "Bindless") {
                config.paragon.bindless = BindlessMode::from_ini(raw);
            }
            if let Some(raw) = doc.get("Graphics", "LodDistance")
                && let Some(lod) = LodDistance::from_ini(raw)
            {
                config.paragon.lod_distance = lod;
            }
            if let Some(raw) = doc.get("Graphics", "Upscaling")
                && let Some(upscaling) = UpscalingOption::from_ini(raw)
            {
                config.paragon.upscaling = upscaling;
            }
            if let Some(raw) = doc.get("Graphics", "EnhancedSmaa")
                && let Some(smaa) = parse_bool_ini(raw)
            {
                config.paragon.smaa = smaa;
            }
            if let Some(raw) = doc.get("Graphics", "EnhancedAo")
                && let Some(ao) = AoLevel::from_ini(raw)
            {
                config.paragon.ao = ao;
            }
            if let Some(raw) = doc.get("Graphics", "EnhancedBloom")
                && let Some(bloom) = BloomOption::from_ini(raw)
            {
                config.paragon.bloom = bloom;
            }
            if let Some(raw) = doc.get("Gameplay", "ControlledCharacterTactics")
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.controlled_tactics = enabled;
            }
            if let Some(raw) = doc.get("Debug", "ShowStats")
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.show_stats = enabled;
            }
        }

        config
    }

    /// Loads config from disk (`DragonAge.ini` + `paragon.ini`), applying an optional `PARAGON_GAME` override or
    /// auto-detected install folder when `GameDir` is unset.
    pub fn load_from_disk(paths: Option<&ConfigPaths>, env_game: Option<&Path>) -> Self {
        let default_game_ini = paragon_assets::profile_folder().map(|dir| dir.join("Settings").join("DragonAge.ini"));
        let game_ini = default_game_ini
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok());
        let options_ini = paths
            .filter(|p| default_game_ini.as_deref() != Some(p.options_ini.as_path()))
            .and_then(|p| std::fs::read_to_string(&p.options_ini).ok());
        let paragon_ini = paths.and_then(|p| std::fs::read_to_string(&p.paragon_ini).ok());

        let mut config = Self::load_from_texts(game_ini.as_deref(), options_ini.as_deref(), paragon_ini.as_deref());
        let has_ini_locale = [&options_ini, &game_ini].into_iter().flatten().any(|text| {
            IniDocument::parse(text)
                .get("GameOptions", "Locale")
                .map(|raw| unquote_profile_value(raw).trim().to_owned())
                .is_some_and(|v| LocaleOption::from_ini(&v).is_some())
        });
        if !has_ini_locale && let Some(installed_locale) = LocaleOption::from_installed_registry() {
            config.options.locale = installed_locale;
        }
        if let Some(override_dir) = env_game.filter(|p| !p.as_os_str().is_empty()) {
            config.paragon.game_dir = override_dir.to_path_buf();
        } else if config.paragon.game_dir.as_os_str().is_empty()
            && let Some(detected) = paragon_assets::detect_install()
        {
            config.paragon.game_dir = detected;
        }
        config
    }

    /// Produces updated `DragonAge.ini` content while preserving all unrelated sections, keys, and comments.
    pub fn apply_to_options_ini(&self, existing: Option<&str>) -> String {
        let mut doc = existing.map_or_default(IniDocument::parse);
        doc.set("GameOptions", "Locale", self.options.locale.ini_value(), false);
        let (width, height) = self.options.resolution;
        doc.set("VideoOptions", "ResolutionWidth", &width.to_string(), false);
        doc.set("VideoOptions", "ResolutionHeight", &height.to_string(), false);
        doc.set(
            "VideoOptions",
            "FullScreen",
            self.options.display_mode.ini_value(),
            false,
        );
        doc.set(
            "VideoOptions",
            "UseVSync",
            if self.options.vsync { "1" } else { "0" },
            false,
        );
        doc.set(
            "VideoOptions",
            "AntialiasingLevel",
            self.options.msaa.ini_value(),
            false,
        );
        doc.set(
            "VideoOptions",
            "GraphicsDetailLevel",
            self.options.graphics_detail.ini_value(),
            false,
        );
        doc.set(
            "VideoOptions",
            "TexturePack",
            self.options.texture_detail.ini_value(),
            false,
        );
        doc.set(
            "AudioOptions",
            "SoundDisabled",
            if self.options.sound_enabled { "0" } else { "1" },
            false,
        );
        doc.render()
    }

    /// Produces updated `paragon.ini` content while preserving `[UI]`, comments, and all unknown sections/keys.
    pub fn apply_to_paragon_ini(&self, existing: Option<&str>) -> String {
        let mut doc = existing.map_or_default(IniDocument::parse);
        let game_dir_str = self.paragon.game_dir.to_string_lossy();
        let trimmed_dir = game_dir_str.trim();
        if trimmed_dir.is_empty() {
            doc.remove("Launcher", "GameDir");
        } else {
            doc.set("Launcher", "GameDir", trimmed_dir, true);
        }
        doc.set(
            "Gameplay",
            "ControlledCharacterTactics",
            bool_str(self.paragon.controlled_tactics),
            true,
        );
        doc.set("Graphics", "EnhancedSmaa", bool_str(self.paragon.smaa), true);
        doc.set("Graphics", "LodDistance", self.paragon.lod_distance.label(), true);
        doc.set("Graphics", "Upscaling", self.paragon.upscaling.label(), true);
        doc.set("Graphics", "EnhancedAo", self.paragon.ao.label(), true);
        doc.set("Graphics", "EnhancedBloom", self.paragon.bloom.label(), true);
        self.paragon.write_bindless(&mut doc);
        doc.set("Debug", "ShowStats", bool_str(self.paragon.show_stats), true);
        doc.render()
    }

    /// Produces updated `DragonAge.ini` content with only the keys that differ from `baseline`,
    /// preserving all unrelated sections, keys, and comments. Returns `None` when no display/audio option changed.
    pub fn apply_options_changes(&self, baseline: &OptionsConfig, existing: Option<&str>) -> Option<String> {
        if self.options == *baseline {
            return None;
        }
        let mut doc = existing.map_or_default(IniDocument::parse);
        if self.options.locale != baseline.locale {
            doc.set("GameOptions", "Locale", self.options.locale.ini_value(), false);
        }
        if self.options.resolution != baseline.resolution {
            let (width, height) = self.options.resolution;
            doc.set("VideoOptions", "ResolutionWidth", &width.to_string(), false);
            doc.set("VideoOptions", "ResolutionHeight", &height.to_string(), false);
        }
        if self.options.display_mode != baseline.display_mode {
            doc.set(
                "VideoOptions",
                "FullScreen",
                self.options.display_mode.ini_value(),
                false,
            );
        }
        if self.options.vsync != baseline.vsync {
            doc.set(
                "VideoOptions",
                "UseVSync",
                if self.options.vsync { "1" } else { "0" },
                false,
            );
        }
        if self.options.msaa != baseline.msaa {
            doc.set(
                "VideoOptions",
                "AntialiasingLevel",
                self.options.msaa.ini_value(),
                false,
            );
        }
        if self.options.graphics_detail != baseline.graphics_detail {
            doc.set(
                "VideoOptions",
                "GraphicsDetailLevel",
                self.options.graphics_detail.ini_value(),
                false,
            );
        }
        if self.options.texture_detail != baseline.texture_detail {
            doc.set(
                "VideoOptions",
                "TexturePack",
                self.options.texture_detail.ini_value(),
                false,
            );
        }
        if self.options.sound_enabled != baseline.sound_enabled {
            doc.set(
                "AudioOptions",
                "SoundDisabled",
                if self.options.sound_enabled { "0" } else { "1" },
                false,
            );
        }
        Some(doc.render())
    }

    /// Produces updated `paragon.ini` content with only the keys that differ from `baseline`
    /// (writing `[Launcher] GameDir` only when `game_dir_edited` or `game_dir` changed so a one-off
    /// `PARAGON_GAME` env var or auto-detected folder is never persisted implicitly).
    pub fn apply_paragon_changes(
        &self,
        baseline: &ParagonConfig,
        game_dir_edited: bool,
        existing: Option<&str>,
    ) -> Option<String> {
        let write_game_dir = game_dir_edited || self.paragon.game_dir != baseline.game_dir;
        if !write_game_dir && self.paragon == *baseline {
            return None;
        }
        let mut doc = existing.map_or_default(IniDocument::parse);
        if write_game_dir {
            let game_dir_str = self.paragon.game_dir.to_string_lossy();
            let trimmed_dir = game_dir_str.trim();
            if trimmed_dir.is_empty() {
                doc.remove("Launcher", "GameDir");
            } else {
                doc.set("Launcher", "GameDir", trimmed_dir, true);
            }
        }
        if self.paragon.bindless != baseline.bindless {
            self.paragon.write_bindless(&mut doc);
        }
        if self.paragon.controlled_tactics != baseline.controlled_tactics {
            doc.set(
                "Gameplay",
                "ControlledCharacterTactics",
                bool_str(self.paragon.controlled_tactics),
                true,
            );
        }
        if self.paragon.smaa != baseline.smaa {
            doc.set("Graphics", "EnhancedSmaa", bool_str(self.paragon.smaa), true);
        }
        if self.paragon.lod_distance != baseline.lod_distance {
            doc.set("Graphics", "LodDistance", self.paragon.lod_distance.label(), true);
        }
        if self.paragon.upscaling != baseline.upscaling {
            doc.set("Graphics", "Upscaling", self.paragon.upscaling.label(), true);
        }
        if self.paragon.ao != baseline.ao {
            doc.set("Graphics", "EnhancedAo", self.paragon.ao.label(), true);
        }
        if self.paragon.bloom != baseline.bloom {
            doc.set("Graphics", "EnhancedBloom", self.paragon.bloom.label(), true);
        }
        if self.paragon.show_stats != baseline.show_stats {
            doc.set("Debug", "ShowStats", bool_str(self.paragon.show_stats), true);
        }
        Some(doc.render())
    }

    /// Atomically writes only the settings that changed relative to `baseline`, returning
    /// `(wrote_options_ini, wrote_paragon_ini)`.
    pub fn save_changes_to_disk(
        &self,
        baseline: &Self,
        game_dir_edited: bool,
        paths: &ConfigPaths,
    ) -> std::io::Result<(bool, bool)> {
        let mut wrote_options = false;
        if self.options != baseline.options {
            let existing_options = std::fs::read_to_string(&paths.options_ini).ok();
            if let Some(updated_options) = self.apply_options_changes(&baseline.options, existing_options.as_deref()) {
                write_file_atomic(&paths.options_ini, &updated_options)?;
                wrote_options = true;
            }
        }

        let mut wrote_paragon = false;
        if game_dir_edited || self.paragon != baseline.paragon {
            let existing_paragon = std::fs::read_to_string(&paths.paragon_ini).ok();
            if let Some(updated_paragon) =
                self.apply_paragon_changes(&baseline.paragon, game_dir_edited, existing_paragon.as_deref())
            {
                write_file_atomic(&paths.paragon_ini, &updated_paragon)?;
                wrote_paragon = true;
            }
        }

        Ok((wrote_options, wrote_paragon))
    }

    /// Atomically writes `DragonAge.ini` and `paragon.ini`, preserving unrelated content in both files.
    pub fn save_to_disk(&self, paths: &ConfigPaths) -> std::io::Result<()> {
        let existing_options = std::fs::read_to_string(&paths.options_ini).ok();
        let updated_options = self.apply_to_options_ini(existing_options.as_deref());
        write_file_atomic(&paths.options_ini, &updated_options)?;

        let existing_paragon = std::fs::read_to_string(&paths.paragon_ini).ok();
        let updated_paragon = self.apply_to_paragon_ini(existing_paragon.as_deref());
        write_file_atomic(&paths.paragon_ini, &updated_paragon)?;

        Ok(())
    }
}

/// Builds a deduplicated, ascending-sorted resolution list matching the game's built-in
/// [`STANDARD_RESOLUTIONS`] plus any currently configured custom resolution.
pub fn build_resolution_list(configured: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    let mut set = BTreeSet::new();
    for &(w, h) in &STANDARD_RESOLUTIONS {
        set.insert((w, h));
    }
    if let Some((w, h)) = configured
        && w >= 200
        && h >= 200
    {
        set.insert((w, h));
    }
    set.into_iter().collect()
}

fn bool_str(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn parse_numeric_bool(raw: &str) -> Option<bool> {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<f32>() {
        return Some(num != 0.0);
    }
    parse_bool_ini(trimmed)
}

fn parse_bool_ini(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "0" | "false" | "off" | "no" => Some(false),
        "1" | "true" | "on" | "yes" => Some(true),
        _ => None,
    }
}

/// Atomically writes `text` to `path` via a sibling temporary file and rename.
pub fn write_file_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("config.ini");
    let temp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    if let Err(err) = std::fs::write(&temp, text) {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_display_and_audio_path_is_dragon_age_ini() {
        if let Some(profile) = paragon_assets::profile_folder() {
            let paths = ConfigPaths::resolve(None).unwrap();
            assert_eq!(paths.options_ini, profile.join("Settings").join("DragonAge.ini"));
        }
    }

    #[test]
    fn options_ini_roundtrips_and_preserves_unrelated_sections_and_keys() {
        let existing = "\
# Existing player overrides
[GameOptions]
DifficultyLevel=2
ShowGore=1

[VideoOptions]
Gamma=0.65
EnableShadows=1
ResolutionWidth=1024
ResolutionHeight=768

[AudioOptions]
MusicVolume=8
SoundDisabled=0

[CustomSection]
KeepMe=yes
";
        let config = LauncherConfig {
            options: OptionsConfig {
                locale: LocaleOption::RuRu,
                resolution: (2560, 1440),
                display_mode: DisplayModeOption::Windowed,
                vsync: true,
                msaa: MsaaLevel::X4,
                graphics_detail: GraphicsDetail::High,
                texture_detail: TextureDetail::High,
                sound_enabled: false,
            },
            paragon: ParagonConfig::default(),
        };

        let rendered = config.apply_to_options_ini(Some(existing));
        assert!(rendered.contains("# Existing player overrides\n"));
        assert!(rendered.contains("[GameOptions]\nDifficultyLevel=2\nShowGore=1\nLocale=ru-ru\n"));
        assert!(rendered.contains("Gamma=0.65\n"));
        assert!(rendered.contains("EnableShadows=1\n"));
        assert!(rendered.contains("MusicVolume=8\n"));
        assert!(rendered.contains("[CustomSection]\nKeepMe=yes\n"));

        let reloaded = LauncherConfig::load_from_texts(None, Some(&rendered), None);
        assert_eq!(reloaded.options, config.options);
    }

    #[test]
    fn bindless_defaults_to_auto_and_only_edits_the_launcher_key() {
        let load = |ini: &str| LauncherConfig::load_from_texts(None, None, Some(ini));
        let mut ini =
            "[Launcher]\nGameDir = /Games/DAO\nBindless = invalid\n[Graphics]\nEnhancedAo = High\n".to_owned();
        assert_eq!(load("").paragon.bindless, BindlessMode::Auto);
        assert_eq!(load(&ini).paragon.bindless, BindlessMode::Auto);
        for mode in [BindlessMode::Enabled, BindlessMode::Disabled, BindlessMode::Auto] {
            let mut config = load(&ini);
            let baseline = config.paragon.clone();
            config.paragon.bindless = mode;
            ini = config.apply_paragon_changes(&baseline, false, Some(&ini)).unwrap();
            assert_eq!(load(&ini).paragon, config.paragon);
            assert!(ini.contains("GameDir = /Games/DAO"));
            assert!(ini.contains("EnhancedAo = High"));
            assert_eq!(ini.matches("Bindless").count(), usize::from(mode != BindlessMode::Auto));
            assert_eq!(config.apply_paragon_changes(&config.paragon, false, Some(&ini)), None);
        }
    }

    #[test]
    fn paragon_ini_roundtrips_and_preserves_ui_comments_and_unknown_sections() {
        let existing = "\
# Top comment
[UI]
# Keep the interface the same visual size regardless of game resolution.
ui_scale = Large (115%)

[ThirdPartyMod]
CustomFlag = enabled
";
        let config = LauncherConfig {
            options: OptionsConfig::default(),
            paragon: ParagonConfig {
                game_dir: PathBuf::from("/Games/Dragon Age Origins"),
                lod_distance: LodDistance::X8,
                upscaling: UpscalingOption::X1_5,
                smaa: false,
                ao: AoLevel::High,
                bloom: BloomOption::Highlights,
                bindless: BindlessMode::Enabled,
                controlled_tactics: true,
                show_stats: true,
            },
        };

        let rendered = config.apply_to_paragon_ini(Some(existing));
        assert!(rendered.contains("# Top comment\n"));
        assert!(rendered.contains(
            "[UI]\n# Keep the interface the same visual size regardless of game resolution.\nui_scale = Large (115%)\n"
        ));
        assert!(rendered.contains("[ThirdPartyMod]\nCustomFlag = enabled\n"));
        assert!(rendered.contains("[Launcher]\nGameDir = /Games/Dragon Age Origins\n"));
        assert!(rendered.contains("ControlledCharacterTactics = true\n"));
        assert!(rendered.contains("EnhancedSmaa = false\n"));
        assert!(rendered.contains("LodDistance = 8x\n"));
        assert!(rendered.contains("Upscaling = 1.5x\n"));
        assert!(rendered.contains("EnhancedAo = High\n"));
        assert!(rendered.contains("EnhancedBloom = Highlights\n"));
        assert!(rendered.contains("ShowStats = true\n"));

        let reloaded = LauncherConfig::load_from_texts(None, None, Some(&rendered));
        assert_eq!(reloaded.paragon, config.paragon);
    }

    #[test]
    fn clearing_game_dir_removes_empty_launcher_section_while_keeping_other_sections() {
        let existing = "[Launcher]\nGameDir = /old/path\n\n[UI]\nui_scale = Default (100%)\n";
        let config = LauncherConfig::default();
        let rendered = config.apply_to_paragon_ini(Some(existing));
        assert!(!rendered.contains("[Launcher]"));
        assert!(!rendered.contains("GameDir"));
        assert!(rendered.contains("[UI]\nui_scale = Default (100%)\n"));
    }

    #[test]
    fn resolution_list_matches_game_presets_and_preserves_custom_configured_resolution() {
        let standard = build_resolution_list(None);
        assert_eq!(standard, STANDARD_RESOLUTIONS.to_vec());
        assert!(standard.windows(2).all(|w| w[0] < w[1]));
        assert!(standard.contains(&(1920, 1200)));
        assert!(standard.contains(&(2560, 1080)));
        assert!(standard.contains(&(3440, 1440)));
        assert!(standard.contains(&(3840, 1080)));
        assert!(standard.contains(&(3840, 1200)));
        assert!(standard.contains(&(3840, 1600)));
        assert!(standard.contains(&(3840, 2160)));
        assert!(standard.contains(&(3840, 2400)));
        assert!(standard.contains(&(5120, 1440)));
        assert!(standard.contains(&(5120, 2160)));
        assert!(standard.contains(&(7680, 2160)));
        assert!(!standard.contains(&(800, 600)));
        assert!(!standard.contains(&(1366, 768)));

        let with_custom = build_resolution_list(Some((3024, 1964)));
        assert!(with_custom.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(with_custom.len(), STANDARD_RESOLUTIONS.len() + 1);
        assert!(with_custom.contains(&(3024, 1964)));

        // Duplicate standard resolution does not add a second entry.
        assert_eq!(build_resolution_list(Some((5120, 1440))), STANDARD_RESOLUTIONS.to_vec());
        // Bogus tiny resolution is ignored.
        assert_eq!(build_resolution_list(Some((100, 100))), STANDARD_RESOLUTIONS.to_vec());
    }

    #[test]
    fn format_resolution_appends_standard_aspect_ratios() {
        assert_eq!(format_resolution(1280, 1024), "1280 x 1024 (5:4)");
        assert_eq!(format_resolution(1024, 768), "1024 x 768 (4:3)");
        assert_eq!(format_resolution(1920, 1200), "1920 x 1200 (16:10)");
        assert_eq!(format_resolution(3840, 2400), "3840 x 2400 (16:10)");
        assert_eq!(format_resolution(3840, 2160), "3840 x 2160 (16:9)");
        assert_eq!(format_resolution(2560, 1080), "2560 x 1080 (21:9)");
        assert_eq!(format_resolution(3440, 1440), "3440 x 1440 (21:9)");
        assert_eq!(format_resolution(3840, 1600), "3840 x 1600 (21:9)");
        assert_eq!(format_resolution(5120, 2160), "5120 x 2160 (21:9)");
        assert_eq!(format_resolution(3840, 1200), "3840 x 1200 (32:10)");
        assert_eq!(format_resolution(3840, 1080), "3840 x 1080 (32:9)");
        assert_eq!(format_resolution(5120, 1440), "5120 x 1440 (32:9)");
        assert_eq!(format_resolution(7680, 2160), "7680 x 2160 (32:9)");
        assert_eq!(format_resolution(3024, 1964), "3024 x 1964");
    }

    #[test]
    fn ordered_settings_clamp_without_rollaround() {
        assert_eq!(MsaaLevel::Off.step(-1), MsaaLevel::Off);
        assert!(!MsaaLevel::Off.can_step(-1));
        assert!(MsaaLevel::Off.can_step(1));
        #[cfg(target_os = "macos")]
        {
            assert_eq!(MsaaLevel::X4.step(1), MsaaLevel::X4);
            assert!(!MsaaLevel::X4.can_step(1));
            assert!(MsaaLevel::X4.can_step(-1));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(MsaaLevel::X8.step(1), MsaaLevel::X8);
            assert!(!MsaaLevel::X8.can_step(1));
            assert!(MsaaLevel::X8.can_step(-1));
        }

        assert_eq!(GraphicsDetail::Low.step(-1), GraphicsDetail::Low);
        assert_eq!(GraphicsDetail::VeryHigh.step(1), GraphicsDetail::VeryHigh);
        assert_eq!(TextureDetail::Low.step(-1), TextureDetail::Low);
        assert_eq!(TextureDetail::High.step(1), TextureDetail::High);
        assert_eq!(LodDistance::X1.step(-1), LodDistance::X1);
        assert_eq!(LodDistance::Max.step(1), LodDistance::Max);
        assert_eq!(UpscalingOption::Off.step(-1), UpscalingOption::Off);
        assert!(!UpscalingOption::Off.can_step(-1));
        assert!(UpscalingOption::Off.can_step(1));
        assert_eq!(UpscalingOption::X2.step(1), UpscalingOption::X2);
        assert!(!UpscalingOption::X2.can_step(1));
        assert!(UpscalingOption::X2.can_step(-1));
        assert_eq!(AoLevel::Off.step(-1), AoLevel::Off);
        assert_eq!(AoLevel::High.step(1), AoLevel::High);
        assert_eq!(BloomOption::Vanilla.step(-1), BloomOption::Vanilla);
        assert_eq!(BloomOption::Highlights.step(1), BloomOption::Highlights);
    }

    #[test]
    fn options_overlay_overrides_dragon_age_ini_and_falls_back_to_defaults() {
        let game_ini = "\
[VideoOptions]
ResolutionWidth=1600
ResolutionHeight=900
FullScreen=0
UseVSync=1
AntialiasingLevel=2
GraphicsDetailLevel=2
TexturePack=2

[AudioOptions]
SoundDisabled=1
";
        let own_options = "\
[VideoOptions]
ResolutionWidth=1920
ResolutionHeight=1080
AntialiasingLevel=4
";
        let loaded = LauncherConfig::load_from_texts(Some(game_ini), Some(own_options), None);
        assert_eq!(loaded.options.resolution, (1920, 1080));
        assert_eq!(loaded.options.display_mode, DisplayModeOption::Windowed);
        assert!(loaded.options.vsync);
        assert_eq!(loaded.options.msaa, MsaaLevel::X4);
        assert_eq!(loaded.options.graphics_detail, GraphicsDetail::High);
        assert_eq!(loaded.options.texture_detail, TextureDetail::High);
        assert!(!loaded.options.sound_enabled);
    }

    #[test]
    fn save_to_disk_preserves_existing_sections_in_both_files_and_resolves_paths() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-disk-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let options_override = dir.join("options.ini");
        let paths = ConfigPaths::resolve(Some(&options_override)).expect("resolve explicit options.ini");
        assert_eq!(paths.options_ini, dir.join("options.ini"));
        assert_eq!(paths.paragon_ini, dir.join("paragon.ini"));

        std::fs::write(&paths.options_ini, "[GameOptions]\nDifficultyLevel=3\n").unwrap();
        std::fs::write(&paths.paragon_ini, "[UI]\nui_scale = Compact (85%)\n").unwrap();

        let config = LauncherConfig {
            options: OptionsConfig {
                locale: LocaleOption::PlPl,
                resolution: (1920, 1200),
                display_mode: DisplayModeOption::Windowed,
                vsync: true,
                msaa: MsaaLevel::X2,
                graphics_detail: GraphicsDetail::VeryHigh,
                texture_detail: TextureDetail::High,
                sound_enabled: true,
            },
            paragon: ParagonConfig {
                game_dir: PathBuf::from("/Games/DAO"),
                lod_distance: LodDistance::Max,
                upscaling: UpscalingOption::X2,
                smaa: true,
                ao: AoLevel::Medium,
                bloom: BloomOption::Natural,
                bindless: BindlessMode::Disabled,
                controlled_tactics: true,
                show_stats: false,
            },
        };
        config.save_to_disk(&paths).unwrap();

        let saved_options = std::fs::read_to_string(&paths.options_ini).unwrap();
        let saved_paragon = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(saved_options.contains("[GameOptions]\nDifficultyLevel=3\nLocale=pl-pl\n"));
        assert!(saved_paragon.contains("[UI]\nui_scale = Compact (85%)\n"));

        let reloaded = LauncherConfig::load_from_texts(None, Some(&saved_options), Some(&saved_paragon));
        assert_eq!(reloaded, config);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_changes_to_disk_writes_only_modified_keys_and_skips_unchanged_files() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-diff-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("options.ini"))).unwrap();

        let mut baseline = LauncherConfig::default();
        baseline.paragon.game_dir = PathBuf::from("/one-off/env-game");

        // No changes -> writes neither file.
        assert_eq!(
            baseline.save_changes_to_disk(&baseline, false, &paths).unwrap(),
            (false, false)
        );
        assert!(!paths.options_ini.exists());
        assert!(!paths.paragon_ini.exists());

        // Toggling only VSync writes only UseVSync to options.ini (leaving DragonAge.ini keys unmasked)
        // and does not create paragon.ini or persist GameDir.
        let mut only_vsync = baseline.clone();
        only_vsync.options.vsync = true;
        assert_eq!(
            only_vsync.save_changes_to_disk(&baseline, false, &paths).unwrap(),
            (true, false)
        );
        let options_text = std::fs::read_to_string(&paths.options_ini).unwrap();
        assert!(options_text.contains("UseVSync=1"));
        assert!(!options_text.contains("ResolutionWidth"));
        assert!(!options_text.contains("FullScreen"));
        assert!(!options_text.contains("SoundDisabled"));
        assert!(!paths.paragon_ini.exists());

        // Toggling only ShowStats writes only ShowStats to paragon.ini without persisting GameDir.
        let mut only_stats = only_vsync.clone();
        only_stats.paragon.show_stats = true;
        assert_eq!(
            only_stats.save_changes_to_disk(&only_vsync, false, &paths).unwrap(),
            (false, true)
        );
        let paragon_text = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(paragon_text.contains("ShowStats = true"));
        assert!(!paragon_text.contains("GameDir"));
        assert!(!paragon_text.contains("LodDistance"));
        assert!(!paragon_text.contains("Upscaling"));

        // Changing Upscaling writes only Upscaling while preserving ShowStats.
        let mut with_upscaling = only_stats.clone();
        with_upscaling.paragon.upscaling = UpscalingOption::X1_5;
        assert_eq!(
            with_upscaling.save_changes_to_disk(&only_stats, false, &paths).unwrap(),
            (false, true)
        );
        let paragon_text = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(paragon_text.contains("ShowStats = true"));
        assert!(paragon_text.contains("Upscaling = 1.5x"));
        assert!(!paragon_text.contains("GameDir"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
