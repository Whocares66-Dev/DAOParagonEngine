//! Persistent configuration model for `DragonAge.ini` and `paragon.ini`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use paragon_types::options::{
    AoMode, BindlessMode, BloomMode, FontScalePreset, FpsLimit, KEY_AO, KEY_BINDLESS, KEY_BLOOM, KEY_BORDERLESS,
    KEY_CONTROLLED_TACTICS, KEY_DETAILED_STATS, KEY_DISTANT_FOG, KEY_ENABLE_CONSOLE, KEY_FONT_SCALE, KEY_FPS_LIMIT,
    KEY_HDR_OUTPUT, KEY_LENS_FLARE, KEY_LOD_DISTANCE, KEY_REALTIME_SHADOWS, KEY_SHARPENING, KEY_SHOW_STATS, KEY_SMAA,
    KEY_TAP_TO_HIGHLIGHT, KEY_UI_SCALE, KEY_UPSCALING, LodDistanceMode, SECTION_DEBUG, SECTION_GAMEPLAY,
    SECTION_GRAPHICS, SharpeningMode, SuperResolutionMode, UiScalePreset, borderless_from_ini, borderless_ini_value,
};

use crate::i18n::LocaleOption;
use crate::ini::{IniDocument, unquote_profile_value};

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
    pub const SUPPORTED: &'static [Self] = &[Self::Off, Self::X2, Self::X4];
    #[cfg(not(target_os = "macos"))]
    pub const SUPPORTED: &'static [Self] = &[Self::Off, Self::X2, Self::X4, Self::X8];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::X2 => "2x MSAA",
            Self::X4 => "4x MSAA",
            Self::X8 => "8x MSAA",
        }
    }

    pub const fn ini_value(self) -> &'static str {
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

    pub fn to_choice(self) -> usize {
        Self::SUPPORTED.iter().position(|&item| item == self).unwrap_or(0)
    }

    pub fn from_choice(index: usize) -> Self {
        Self::SUPPORTED
            .get(index)
            .copied()
            .unwrap_or_else(|| *Self::SUPPORTED.last().unwrap_or(&Self::Off))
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
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::VeryHigh];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::VeryHigh => "Very High",
        }
    }

    pub const fn ini_value(self) -> &'static str {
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

    pub const fn to_choice(self) -> usize {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
            Self::VeryHigh => 3,
        }
    }

    pub const fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Low,
            1 => Self::Medium,
            2 => Self::High,
            _ => Self::VeryHigh,
        }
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
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    pub const fn ini_value(self) -> &'static str {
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

    pub const fn to_choice(self) -> usize {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
        }
    }

    pub const fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Low,
            1 => Self::Medium,
            _ => Self::High,
        }
    }
}

/// Display, audio, language, and intro-movie settings backed by `DragonAge.ini`
/// (`[GameOptions]`, `[VideoOptions]`, `[AudioOptions]`, `[Movies]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionsConfig {
    pub locale: LocaleOption,
    pub resolution: (u32, u32),
    pub full_screen: bool,
    pub vsync: bool,
    pub msaa: MsaaLevel,
    pub graphics_detail: GraphicsDetail,
    pub texture_detail: TextureDetail,
    pub sound_enabled: bool,
    pub skip_intro_movies: bool,
}

impl Default for OptionsConfig {
    fn default() -> Self {
        Self {
            locale: LocaleOption::EnUs,
            resolution: (1024, 768),
            full_screen: true,
            vsync: false,
            msaa: MsaaLevel::Off,
            graphics_detail: GraphicsDetail::VeryHigh,
            texture_detail: TextureDetail::Medium,
            sound_enabled: true,
            skip_intro_movies: true,
        }
    }
}

/// Paragon engine & launcher settings backed by `paragon.ini`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParagonConfig {
    pub game_dir: PathBuf,
    /// Full screen as a borderless window over the display (`true`), or exclusive.
    pub borderless: bool,
    pub fps_limit: FpsLimit,
    pub bindless: BindlessMode,
    // Gameplay
    pub controlled_tactics: bool,
    pub detailed_stats: bool,
    pub tap_to_highlight: bool,
    // Interface ([UI])
    pub ui_scale: UiScalePreset,
    pub font_scale: FontScalePreset,
    // Debug
    pub show_stats: bool,
    pub enable_console: bool,
    // Graphics
    pub smaa: bool,
    pub hdr_output: bool,
    pub lens_flare: bool,
    pub realtime_shadows: bool,
    pub distant_fog: bool,
    pub lod_distance: LodDistanceMode,
    pub ao: AoMode,
    pub bloom: BloomMode,
    pub sharpening: SharpeningMode,
    pub upscaling: SuperResolutionMode,
}

impl ParagonConfig {
    fn write_bindless(&self, doc: &mut IniDocument) {
        if self.bindless == BindlessMode::Auto {
            doc.remove("Launcher", KEY_BINDLESS);
        } else {
            doc.set("Launcher", KEY_BINDLESS, self.bindless.label(), true);
        }
    }

    fn write_borderless(&self, doc: &mut IniDocument) {
        if let Some(val) = borderless_ini_value(self.borderless) {
            doc.set("Launcher", KEY_BORDERLESS, val, true);
        } else {
            doc.remove("Launcher", KEY_BORDERLESS);
        }
    }

    fn write_fps_limit(&self, doc: &mut IniDocument) {
        if let Some(val) = self.fps_limit.ini_value() {
            doc.set("Launcher", KEY_FPS_LIMIT, &val, true);
        } else {
            doc.remove("Launcher", KEY_FPS_LIMIT);
        }
    }
}

impl Default for ParagonConfig {
    fn default() -> Self {
        Self {
            game_dir: PathBuf::new(),
            borderless: true,
            fps_limit: FpsLimit::Off,
            bindless: BindlessMode::Auto,
            controlled_tactics: false,
            detailed_stats: false,
            tap_to_highlight: false,
            ui_scale: UiScalePreset::default(),
            font_scale: FontScalePreset::default(),
            show_stats: false,
            enable_console: false,
            smaa: true,
            hdr_output: true,
            lens_flare: true,
            realtime_shadows: true,
            distant_fog: true,
            lod_distance: LodDistanceMode::default(),
            ao: AoMode::default(),
            bloom: BloomMode::default(),
            sharpening: SharpeningMode::default(),
            upscaling: SuperResolutionMode::default(),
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
    /// Resets the **Display & Audio** tab options to defaults while preserving language, install path, and Paragon tab settings.
    pub fn reset_display_audio_defaults(&mut self) {
        let defaults = OptionsConfig::default();
        self.options.resolution = defaults.resolution;
        self.options.full_screen = defaults.full_screen;
        self.options.vsync = defaults.vsync;
        self.options.msaa = defaults.msaa;
        self.options.graphics_detail = defaults.graphics_detail;
        self.options.texture_detail = defaults.texture_detail;
        self.options.sound_enabled = defaults.sound_enabled;
        let paragon = ParagonConfig::default();
        self.paragon.borderless = paragon.borderless;
        self.paragon.fps_limit = paragon.fps_limit;
    }

    /// Resets the **Paragon** tab options to defaults while preserving install path, language, and Display & Audio tab settings.
    pub fn reset_paragon_defaults(&mut self) {
        let game_dir = self.paragon.game_dir.clone();
        let borderless = self.paragon.borderless;
        let fps_limit = self.paragon.fps_limit;
        self.paragon = ParagonConfig {
            game_dir,
            borderless,
            fps_limit,
            ..ParagonConfig::default()
        };
        self.options.skip_intro_movies = OptionsConfig::default().skip_intro_movies;
    }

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
            && let Some(full_screen) = parse_fullscreen_ini(&raw)
        {
            config.options.full_screen = full_screen;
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
        if let Some(raw) = read_opt("Movies", "DisableIntroMovies")
            && let Some(skip) = parse_numeric_bool(&raw)
        {
            config.options.skip_intro_movies = skip;
        }

        if let Some(paragon_text) = paragon_ini {
            let doc = IniDocument::parse(paragon_text);
            if let Some(dir) = doc.get("Launcher", "GameDir").map(str::trim).filter(|s| !s.is_empty()) {
                config.paragon.game_dir = PathBuf::from(dir);
            }
            if let Some(raw) = doc.get("Launcher", KEY_BINDLESS) {
                config.paragon.bindless = BindlessMode::from_ini(raw);
            }
            config.paragon.borderless = borderless_from_ini(doc.get("Launcher", KEY_BORDERLESS));
            if let Some(raw) = doc.get("Launcher", KEY_FPS_LIMIT)
                && let Some(limit) = FpsLimit::from_ini(raw)
            {
                config.paragon.fps_limit = limit;
            }
            // Gameplay
            if let Some(raw) = doc.get(SECTION_GAMEPLAY, KEY_CONTROLLED_TACTICS)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.controlled_tactics = enabled;
            }
            if let Some(raw) = doc.get(SECTION_GAMEPLAY, KEY_DETAILED_STATS)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.detailed_stats = enabled;
            }
            if let Some(raw) = doc.get(SECTION_GAMEPLAY, KEY_TAP_TO_HIGHLIGHT)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.tap_to_highlight = enabled;
            }
            // UI
            if let Some(raw) = doc.get("UI", KEY_UI_SCALE)
                && let Some(scale) = UiScalePreset::from_ini(raw)
            {
                config.paragon.ui_scale = scale;
            }
            if let Some(raw) = doc.get("UI", KEY_FONT_SCALE)
                && let Some(scale) = FontScalePreset::from_ini(raw)
            {
                config.paragon.font_scale = scale;
            }
            // Debug
            if let Some(raw) = doc.get(SECTION_DEBUG, KEY_SHOW_STATS)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.show_stats = enabled;
            }
            if let Some(raw) = doc.get(SECTION_DEBUG, KEY_ENABLE_CONSOLE)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.enable_console = enabled;
            }
            // Graphics
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_SMAA)
                && let Some(smaa) = parse_bool_ini(raw)
            {
                config.paragon.smaa = smaa;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_HDR_OUTPUT)
                && let Some(hdr) = parse_bool_ini(raw)
            {
                config.paragon.hdr_output = hdr;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_LENS_FLARE)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.lens_flare = enabled;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_REALTIME_SHADOWS)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.realtime_shadows = enabled;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_DISTANT_FOG)
                && let Some(enabled) = parse_bool_ini(raw)
            {
                config.paragon.distant_fog = enabled;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_LOD_DISTANCE)
                && let Some(lod) = LodDistanceMode::from_ini(raw)
            {
                config.paragon.lod_distance = lod;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_AO)
                && let Some(ao) = AoMode::from_ini(raw)
            {
                config.paragon.ao = ao;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_BLOOM)
                && let Some(bloom) = BloomMode::from_ini(raw)
            {
                config.paragon.bloom = bloom;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_SHARPENING)
                && let Some(sharpening) = SharpeningMode::from_ini(raw)
            {
                config.paragon.sharpening = sharpening;
            }
            if let Some(raw) = doc.get(SECTION_GRAPHICS, KEY_UPSCALING)
                && let Some(upscaling) = SuperResolutionMode::from_ini(raw)
            {
                config.paragon.upscaling = upscaling;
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
            if self.options.full_screen { "1" } else { "0" },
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
        doc.set(
            "Movies",
            "DisableIntroMovies",
            if self.options.skip_intro_movies { "1" } else { "0" },
            false,
        );
        doc.render()
    }

    /// Produces updated `paragon.ini` content while preserving comments and all unknown sections/keys.
    pub fn apply_to_paragon_ini(&self, existing: Option<&str>) -> String {
        let mut doc = existing.map_or_default(IniDocument::parse);
        let game_dir_str = self.paragon.game_dir.to_string_lossy();
        let trimmed_dir = game_dir_str.trim();
        if trimmed_dir.is_empty() {
            doc.remove("Launcher", "GameDir");
        } else {
            doc.set("Launcher", "GameDir", trimmed_dir, true);
        }
        self.paragon.write_bindless(&mut doc);
        self.paragon.write_borderless(&mut doc);
        self.paragon.write_fps_limit(&mut doc);
        doc.set(
            SECTION_GAMEPLAY,
            KEY_CONTROLLED_TACTICS,
            bool_str(self.paragon.controlled_tactics),
            true,
        );
        doc.set(
            SECTION_GAMEPLAY,
            KEY_DETAILED_STATS,
            bool_str(self.paragon.detailed_stats),
            true,
        );
        doc.set(
            SECTION_GAMEPLAY,
            KEY_TAP_TO_HIGHLIGHT,
            bool_str(self.paragon.tap_to_highlight),
            true,
        );
        doc.set("UI", KEY_UI_SCALE, self.paragon.ui_scale.label(), true);
        doc.set("UI", KEY_FONT_SCALE, self.paragon.font_scale.label(), true);
        doc.set(SECTION_DEBUG, KEY_SHOW_STATS, bool_str(self.paragon.show_stats), true);
        doc.set(
            SECTION_DEBUG,
            KEY_ENABLE_CONSOLE,
            bool_str(self.paragon.enable_console),
            true,
        );
        doc.set(SECTION_GRAPHICS, KEY_SMAA, bool_str(self.paragon.smaa), true);
        doc.set(
            SECTION_GRAPHICS,
            KEY_HDR_OUTPUT,
            bool_str(self.paragon.hdr_output),
            true,
        );
        doc.set(
            SECTION_GRAPHICS,
            KEY_LENS_FLARE,
            bool_str(self.paragon.lens_flare),
            true,
        );
        doc.set(
            SECTION_GRAPHICS,
            KEY_REALTIME_SHADOWS,
            bool_str(self.paragon.realtime_shadows),
            true,
        );
        doc.set(
            SECTION_GRAPHICS,
            KEY_DISTANT_FOG,
            bool_str(self.paragon.distant_fog),
            true,
        );
        doc.set(
            SECTION_GRAPHICS,
            KEY_LOD_DISTANCE,
            self.paragon.lod_distance.label(),
            true,
        );
        doc.set(SECTION_GRAPHICS, KEY_AO, self.paragon.ao.label(), true);
        doc.set(SECTION_GRAPHICS, KEY_BLOOM, self.paragon.bloom.label(), true);
        doc.set(SECTION_GRAPHICS, KEY_SHARPENING, self.paragon.sharpening.label(), true);
        doc.set(SECTION_GRAPHICS, KEY_UPSCALING, self.paragon.upscaling.label(), true);
        doc.render()
    }

    /// Produces updated `DragonAge.ini` content with only the keys that differ from `baseline`,
    /// preserving all unrelated sections, keys, and comments. Returns `None` when no `DragonAge.ini` option changed.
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
        if self.options.full_screen != baseline.full_screen {
            doc.set(
                "VideoOptions",
                "FullScreen",
                if self.options.full_screen { "1" } else { "0" },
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
        if self.options.skip_intro_movies != baseline.skip_intro_movies {
            doc.set(
                "Movies",
                "DisableIntroMovies",
                if self.options.skip_intro_movies { "1" } else { "0" },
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
        if self.paragon.borderless != baseline.borderless {
            self.paragon.write_borderless(&mut doc);
        }
        if self.paragon.fps_limit != baseline.fps_limit {
            self.paragon.write_fps_limit(&mut doc);
        }
        if self.paragon.controlled_tactics != baseline.controlled_tactics {
            doc.set(
                SECTION_GAMEPLAY,
                KEY_CONTROLLED_TACTICS,
                bool_str(self.paragon.controlled_tactics),
                true,
            );
        }
        if self.paragon.detailed_stats != baseline.detailed_stats {
            doc.set(
                SECTION_GAMEPLAY,
                KEY_DETAILED_STATS,
                bool_str(self.paragon.detailed_stats),
                true,
            );
        }
        if self.paragon.tap_to_highlight != baseline.tap_to_highlight {
            doc.set(
                SECTION_GAMEPLAY,
                KEY_TAP_TO_HIGHLIGHT,
                bool_str(self.paragon.tap_to_highlight),
                true,
            );
        }
        if self.paragon.ui_scale != baseline.ui_scale {
            doc.set("UI", KEY_UI_SCALE, self.paragon.ui_scale.label(), true);
        }
        if self.paragon.font_scale != baseline.font_scale {
            doc.set("UI", KEY_FONT_SCALE, self.paragon.font_scale.label(), true);
        }
        if self.paragon.show_stats != baseline.show_stats {
            doc.set(SECTION_DEBUG, KEY_SHOW_STATS, bool_str(self.paragon.show_stats), true);
        }
        if self.paragon.enable_console != baseline.enable_console {
            doc.set(
                SECTION_DEBUG,
                KEY_ENABLE_CONSOLE,
                bool_str(self.paragon.enable_console),
                true,
            );
        }
        if self.paragon.smaa != baseline.smaa {
            doc.set(SECTION_GRAPHICS, KEY_SMAA, bool_str(self.paragon.smaa), true);
        }
        if self.paragon.hdr_output != baseline.hdr_output {
            doc.set(
                SECTION_GRAPHICS,
                KEY_HDR_OUTPUT,
                bool_str(self.paragon.hdr_output),
                true,
            );
        }
        if self.paragon.lens_flare != baseline.lens_flare {
            doc.set(
                SECTION_GRAPHICS,
                KEY_LENS_FLARE,
                bool_str(self.paragon.lens_flare),
                true,
            );
        }
        if self.paragon.realtime_shadows != baseline.realtime_shadows {
            doc.set(
                SECTION_GRAPHICS,
                KEY_REALTIME_SHADOWS,
                bool_str(self.paragon.realtime_shadows),
                true,
            );
        }
        if self.paragon.distant_fog != baseline.distant_fog {
            doc.set(
                SECTION_GRAPHICS,
                KEY_DISTANT_FOG,
                bool_str(self.paragon.distant_fog),
                true,
            );
        }
        if self.paragon.lod_distance != baseline.lod_distance {
            doc.set(
                SECTION_GRAPHICS,
                KEY_LOD_DISTANCE,
                self.paragon.lod_distance.label(),
                true,
            );
        }
        if self.paragon.ao != baseline.ao {
            doc.set(SECTION_GRAPHICS, KEY_AO, self.paragon.ao.label(), true);
        }
        if self.paragon.bloom != baseline.bloom {
            doc.set(SECTION_GRAPHICS, KEY_BLOOM, self.paragon.bloom.label(), true);
        }
        if self.paragon.sharpening != baseline.sharpening {
            doc.set(SECTION_GRAPHICS, KEY_SHARPENING, self.paragon.sharpening.label(), true);
        }
        if self.paragon.upscaling != baseline.upscaling {
            doc.set(SECTION_GRAPHICS, KEY_UPSCALING, self.paragon.upscaling.label(), true);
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

fn bool_str(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn parse_fullscreen_ini(raw: &str) -> Option<bool> {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<f32>() {
        return Some(num != 0.0);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "false" | "off" | "windowed" => Some(false),
        "true" | "on" | "fullscreen" => Some(true),
        _ => None,
    }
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
                full_screen: false,
                vsync: true,
                msaa: MsaaLevel::X4,
                graphics_detail: GraphicsDetail::High,
                texture_detail: TextureDetail::High,
                sound_enabled: false,
                skip_intro_movies: false,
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
        assert!(rendered.contains("[Movies]\nDisableIntroMovies=0\n"));

        let reloaded = LauncherConfig::load_from_texts(None, Some(&rendered), None);
        assert_eq!(reloaded.options, config.options);
    }

    #[test]
    fn bindless_and_fps_limit_default_cleanly_and_only_edit_launcher_keys() {
        let load = |ini: &str| LauncherConfig::load_from_texts(None, None, Some(ini));
        let mut ini =
            "[Launcher]\nGameDir = /Games/DAO\nBindless = invalid\n[Graphics]\nEnhancedAo = High\n".to_owned();
        assert_eq!(load("").paragon.bindless, BindlessMode::Auto);
        assert_eq!(load("").paragon.fps_limit, FpsLimit::Off);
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

        for limit in [FpsLimit::Limited(60), FpsLimit::Limited(120), FpsLimit::Off] {
            let mut config = load(&ini);
            let baseline = config.paragon.clone();
            config.paragon.fps_limit = limit;
            ini = config.apply_paragon_changes(&baseline, false, Some(&ini)).unwrap();
            assert_eq!(load(&ini).paragon.fps_limit, limit);
            assert_eq!(ini.matches("FpsLimit").count(), usize::from(limit != FpsLimit::Off));
        }

        assert!(load("").paragon.borderless);
        for borderless in [false, true] {
            let mut config = load(&ini);
            let baseline = config.paragon.clone();
            config.paragon.borderless = borderless;
            ini = config.apply_paragon_changes(&baseline, false, Some(&ini)).unwrap();
            assert_eq!(load(&ini).paragon.borderless, borderless);
            assert_eq!(ini.contains("BorderlessFullScreen = false"), !borderless);
            assert_eq!(ini.matches(KEY_BORDERLESS).count(), usize::from(!borderless));
        }
    }

    #[test]
    fn paragon_ini_roundtrips_all_paragon_options_and_preserves_unknown_sections() {
        let existing = "\
# Top comment
[ThirdPartyMod]
CustomFlag = enabled
";
        let config = LauncherConfig {
            options: OptionsConfig::default(),
            paragon: ParagonConfig {
                game_dir: PathBuf::from("/Games/Dragon Age Origins"),
                borderless: false,
                fps_limit: FpsLimit::Limited(75),
                bindless: BindlessMode::Enabled,
                controlled_tactics: true,
                detailed_stats: true,
                tap_to_highlight: true,
                ui_scale: UiScalePreset::P115,
                font_scale: FontScalePreset::X125,
                show_stats: true,
                enable_console: true,
                smaa: false,
                hdr_output: false,
                lens_flare: false,
                realtime_shadows: false,
                distant_fog: false,
                lod_distance: LodDistanceMode::X8,
                ao: AoMode::High,
                bloom: BloomMode::Highlights,
                sharpening: SharpeningMode::Crisp,
                upscaling: SuperResolutionMode::X1_5,
            },
        };

        let rendered = config.apply_to_paragon_ini(Some(existing));
        assert!(rendered.contains("# Top comment\n"));
        assert!(rendered.contains("[ThirdPartyMod]\nCustomFlag = enabled\n"));
        assert!(rendered.contains("GameDir = /Games/Dragon Age Origins\n"));
        assert!(rendered.contains("BorderlessFullScreen = false\n"));
        assert!(rendered.contains("FpsLimit = 75\n"));
        assert!(rendered.contains("ControlledCharacterTactics = true\n"));
        assert!(rendered.contains("TapToHighlight = true\n"));
        assert!(rendered.contains("ui_scale = 115%\n"));
        assert!(rendered.contains("font_scale = 1.25x\n"));
        assert!(rendered.contains("ShowStats = true\n"));
        assert!(rendered.contains("EnableConsole = true\n"));
        assert!(rendered.contains("EnhancedSmaa = false\n"));
        assert!(rendered.contains("HdrOutput = false\n"));
        assert!(rendered.contains("LensFlare = false\n"));
        assert!(rendered.contains("RealtimeShadows = false\n"));
        assert!(rendered.contains("DistantFog = false\n"));
        assert!(rendered.contains("LodDistance = 8x\n"));
        assert!(rendered.contains("EnhancedAo = High\n"));
        assert!(rendered.contains("EnhancedBloom = Highlights\n"));
        assert!(rendered.contains("EnhancedSharpening = Crisp\n"));
        assert!(rendered.contains("Upscaling = 1.5x\n"));

        let reloaded = LauncherConfig::load_from_texts(None, None, Some(&rendered));
        assert_eq!(reloaded.paragon, config.paragon);
    }

    #[test]
    fn reset_defaults_scopes_to_each_tab_and_preserves_install_path_and_locale() {
        let mut cfg = LauncherConfig {
            options: OptionsConfig {
                locale: LocaleOption::RuRu,
                resolution: (2560, 1440),
                full_screen: false,
                vsync: true,
                msaa: MsaaLevel::X4,
                graphics_detail: GraphicsDetail::Low,
                texture_detail: TextureDetail::High,
                sound_enabled: false,
                skip_intro_movies: false,
            },
            paragon: ParagonConfig {
                game_dir: PathBuf::from("/Games/DAO"),
                borderless: false,
                fps_limit: FpsLimit::Limited(60),
                bindless: BindlessMode::Disabled,
                controlled_tactics: true,
                detailed_stats: true,
                tap_to_highlight: true,
                ui_scale: UiScalePreset::P125,
                font_scale: FontScalePreset::X150,
                show_stats: true,
                enable_console: true,
                smaa: false,
                hdr_output: false,
                lens_flare: false,
                realtime_shadows: false,
                distant_fog: false,
                lod_distance: LodDistanceMode::Max,
                ao: AoMode::High,
                bloom: BloomMode::Vanilla,
                sharpening: SharpeningMode::Off,
                upscaling: SuperResolutionMode::X2,
            },
        };

        cfg.reset_display_audio_defaults();
        assert_eq!(cfg.options.locale, LocaleOption::RuRu);
        assert_eq!(cfg.options.resolution, (1024, 768));
        assert!(cfg.options.full_screen);
        assert!(!cfg.options.vsync);
        assert_eq!(cfg.options.msaa, MsaaLevel::Off);
        assert_eq!(cfg.options.graphics_detail, GraphicsDetail::VeryHigh);
        assert_eq!(cfg.options.texture_detail, TextureDetail::Medium);
        assert!(cfg.options.sound_enabled);
        assert!(cfg.paragon.borderless);
        assert_eq!(cfg.paragon.fps_limit, FpsLimit::Off);
        // Paragon tab settings untouched:
        assert!(!cfg.options.skip_intro_movies);
        assert!(cfg.paragon.controlled_tactics);
        assert_eq!(cfg.paragon.game_dir, PathBuf::from("/Games/DAO"));

        cfg.paragon.borderless = false;
        cfg.paragon.fps_limit = FpsLimit::Limited(90);
        cfg.reset_paragon_defaults();
        assert_eq!(cfg.options.locale, LocaleOption::RuRu);
        assert_eq!(cfg.paragon.game_dir, PathBuf::from("/Games/DAO"));
        assert!(!cfg.paragon.borderless);
        assert_eq!(cfg.paragon.fps_limit, FpsLimit::Limited(90));
        assert!(cfg.options.skip_intro_movies);
        assert!(!cfg.paragon.controlled_tactics);
        assert_eq!(cfg.paragon.ui_scale, UiScalePreset::P100);
        assert_eq!(cfg.paragon.font_scale, FontScalePreset::X100);
        assert!(cfg.paragon.smaa);
        assert!(cfg.paragon.distant_fog);
        assert_eq!(cfg.paragon.bindless, BindlessMode::Auto);
    }

    #[test]
    fn clearing_game_dir_removes_empty_launcher_section_while_keeping_other_sections() {
        let existing = "[Launcher]\nGameDir = /old/path\n\n[UI]\nui_scale = 100%\n";
        let config = LauncherConfig::default();
        let rendered = config.apply_to_paragon_ini(Some(existing));
        assert!(!rendered.contains("[Launcher]"));
        assert!(!rendered.contains("GameDir"));
        assert!(rendered.contains("[UI]\nui_scale = 100%\n"));
    }

    #[test]
    fn save_changes_to_disk_writes_only_modified_keys_and_skips_unchanged_files() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-diff-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("options.ini"))).unwrap();

        let mut baseline = LauncherConfig::default();
        baseline.paragon.game_dir = PathBuf::from("/one-off/env-game");

        assert_eq!(
            baseline.save_changes_to_disk(&baseline, false, &paths).unwrap(),
            (false, false)
        );
        assert!(!paths.options_ini.exists());
        assert!(!paths.paragon_ini.exists());

        let mut only_vsync = baseline.clone();
        only_vsync.options.vsync = true;
        assert_eq!(
            only_vsync.save_changes_to_disk(&baseline, false, &paths).unwrap(),
            (true, false)
        );
        let options_text = std::fs::read_to_string(&paths.options_ini).unwrap();
        assert!(options_text.contains("UseVSync=1"));
        assert!(!options_text.contains("ResolutionWidth"));
        assert!(!paths.paragon_ini.exists());

        let mut with_fps = only_vsync.clone();
        with_fps.paragon.fps_limit = FpsLimit::Limited(60);
        assert_eq!(
            with_fps.save_changes_to_disk(&only_vsync, false, &paths).unwrap(),
            (false, true)
        );
        let paragon_text = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(paragon_text.contains("FpsLimit = 60"));
        assert!(!paragon_text.contains("GameDir"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
