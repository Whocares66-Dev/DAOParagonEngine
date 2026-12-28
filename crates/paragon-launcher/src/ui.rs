//! Lightweight `eframe`/`egui` UI for the Dragon Age: Origins — Paragon Launcher.

use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Area, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Frame, Key, Layout, Margin, Mesh,
    Order, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, UiBuilder,
    Vec2, ViewportBuilder, ViewportCommand, pos2, vec2,
};

use paragon_types::display::{format_resolution, resolution_choices};
use paragon_types::options::{
    AoMode, BindlessMode, BloomMode, FontScalePreset, FpsLimit, LABEL_UPSCALING, LodDistanceMode, META_AO,
    META_BINDLESS, META_BLOOM, META_BORDERLESS, META_CONTROLLED_TACTICS, META_DETAILED_STATS, META_DISTANT_FOG,
    META_ENABLE_CONSOLE, META_FONT_SCALE, META_FPS_LIMIT, META_FULL_SCREEN, META_GRAPHICS_DETAIL, META_HDR_OUTPUT,
    META_LANGUAGE, META_LENS_FLARE, META_LOD_DISTANCE, META_MSAA, META_REALTIME_SHADOWS, META_RESOLUTION,
    META_SHARPENING, META_SHOW_STATS, META_SKIP_INTRO_MOVIES, META_SMAA, META_SOUND, META_TAP_TO_HIGHLIGHT,
    META_TEXTURE_DETAIL, META_UI_SCALE, META_VSYNC, OptionMeta, SECTION_AUDIO, SECTION_DEBUG, SECTION_DETAIL,
    SECTION_GAMEPLAY, SECTION_GRAPHICS, SECTION_INTERFACE, SECTION_LANGUAGE, SECTION_SCREEN, SharpeningMode,
    SuperResolutionMode, UiScalePreset, platform_upscaling_tooltip,
};

use crate::config::{
    ConfigPaths, GraphicsDetail, LauncherConfig, MsaaLevel, TextureDetail, env_game_dir, env_options_file,
};
use crate::folder_picker::{FolderPickerHandle, spawn_folder_picker};
use crate::i18n::{Catalog, LocaleOption};
use crate::install::{InstallStatus, LaunchPlan, prepare_launch_in, validate_install};

/// Launcher window width in logical pixels.
pub const WINDOW_WIDTH: u32 = 880;
/// Launcher window height in logical pixels.
pub const WINDOW_HEIGHT: u32 = 620;
/// Launcher window title.
pub const WINDOW_TITLE: &str = "Dragon Age: Origins — Paragon Launcher";
/// Launcher / engine package version shown in the About dialog.
pub const LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Project GitHub repository URL linked from the About dialog.
pub const REPOSITORY_URL: &str = "https://github.com/Whocares66-Dev/daoparagonengine";

const BACKGROUND_PNG: &[u8] = include_bytes!("../assets/orzammar.png");

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

// Orzammar forge-ember, burnished copper, and volcanic basalt palette matched to orzammar.png.
const GOLD_TITLE: Color32 = Color32::from_rgb(245, 206, 174);
const GOLD_SUBTITLE: Color32 = Color32::from_rgb(209, 148, 114);
const GOLD_ACCENT: Color32 = rgba(217, 134, 92, 224);
const GOLD_BORDER: Color32 = rgba(186, 108, 76, 184);
const GOLD_BORDER_HOVER: Color32 = rgba(242, 162, 118, 245);
const GOLD_RULE: Color32 = rgba(186, 108, 76, 138);
const GOLD_RULE_TRANSPARENT: Color32 = rgba(186, 108, 76, 0);
const GOLD_RULE_SUBTLE: Color32 = rgba(176, 98, 70, 74);
const CARD_BORDER: Color32 = rgba(176, 98, 70, 92);
const CONTROL_BORDER: Color32 = rgba(166, 94, 68, 128);

const TEXT_PARCHMENT: Color32 = Color32::from_rgb(240, 224, 214);
const TEXT_MUTED: Color32 = Color32::from_rgb(184, 154, 142);
const TEXT_SHADOW: Color32 = rgba(6, 1, 1, 232);

const PLAY_BG: Color32 = rgba(122, 43, 28, 238);
const PLAY_BG_HOVER: Color32 = rgba(158, 59, 38, 245);
const PLAY_BG_PRESS: Color32 = rgba(89, 29, 19, 245);

const STONE_BG: Color32 = rgba(24, 9, 8, 224);
const STONE_BG_HOVER: Color32 = rgba(54, 21, 18, 238);
const STONE_BG_PRESS: Color32 = rgba(15, 5, 5, 244);

const CONTROL_BG: Color32 = rgba(31, 12, 11, 235);
const CONTROL_BG_HOVER: Color32 = rgba(64, 26, 22, 245);
const CONTROL_BG_PRESS: Color32 = rgba(20, 8, 7, 245);

const CHECK_ACTIVE_BG: Color32 = rgba(122, 43, 28, 232);
const CHECK_ACTIVE_BG_HOVER: Color32 = rgba(153, 56, 36, 242);

const SLIDER_TRACK_BG: Color32 = rgba(16, 6, 6, 240);
const SLIDER_FILL_BG: Color32 = rgba(158, 66, 40, 235);
const SLIDER_FILL_HOVER: Color32 = rgba(196, 88, 54, 245);
const SLIDER_THUMB_BG: Color32 = Color32::from_rgb(232, 168, 128);
const SLIDER_THUMB_HOVER: Color32 = Color32::from_rgb(252, 214, 182);
const SLIDER_TICK: Color32 = rgba(214, 142, 106, 115);

const DROPDOWN_BG: Color32 = rgba(20, 7, 6, 252);
const DROPDOWN_ITEM_HOVER: Color32 = rgba(66, 26, 22, 245);
const DROPDOWN_ITEM_SELECTED: Color32 = rgba(107, 38, 25, 235);

const PANEL_BACKDROP: Color32 = rgba(8, 2, 2, 192);
const CONFIRM_BACKDROP: Color32 = rgba(6, 2, 2, 170);
const PANEL_BG: Color32 = rgba(20, 8, 7, 244);
const CARD_BG: Color32 = rgba(30, 12, 11, 232);
const TAB_INACTIVE_BG: Color32 = rgba(20, 8, 7, 220);
const TAB_INACTIVE_HOVER: Color32 = rgba(44, 17, 15, 235);
const PATH_BOX_BG: Color32 = rgba(12, 4, 4, 244);
const PATH_BOX_BORDER: Color32 = rgba(166, 94, 68, 96);
const STATUS_BAR_BG: Color32 = rgba(13, 4, 4, 228);
const NOTICE_BOX_BG: Color32 = rgba(18, 6, 6, 234);

const LINK_COLOR: Color32 = Color32::from_rgb(235, 154, 110);
const LINK_COLOR_HOVER: Color32 = Color32::from_rgb(252, 194, 156);

const BADGE_VALID: Color32 = Color32::from_rgb(115, 219, 148);
const BADGE_WARN: Color32 = Color32::from_rgb(242, 184, 71);
const BADGE_ERROR: Color32 = Color32::from_rgb(245, 115, 97);

/// Shared slot populated when the user clicks Play so `lib::run` can hand off to `paragon` after the window closes.
#[derive(Clone, Default)]
pub struct PendingLaunch(Arc<Mutex<Option<LaunchPlan>>>);

impl PendingLaunch {
    fn set(&self, plan: LaunchPlan) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = Some(plan);
        }
    }

    pub fn take(&self) -> Option<LaunchPlan> {
        self.0.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Builds the launcher's centered, fixed-size `eframe::NativeOptions`.
pub fn launcher_native_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size([WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(launcher_window_icon()),
        centered: true,
        persist_window: false,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    }
}

/// Returns the viewport icon: empty [`egui::IconData::default()`] on macOS so `eframe` preserves the
/// `.app` bundle's native `AppIcon.icns` instead of overwriting the Dock icon with the default egui logo,
/// and a square center crop of the embedded Orzammar artwork on Windows/Linux.
fn launcher_window_icon() -> egui::IconData {
    #[cfg(target_os = "macos")]
    {
        egui::IconData::default()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let image = load_background_image();
        let [w, h] = image.resolution();
        let side = w.min(h);
        let x0 = (w - side) / 2;
        let y0 = (h - side) / 2;
        let mut rgba = Vec::with_capacity(side * side * 4);
        let pixels = image.pixels();
        for y in y0..(y0 + side) {
            for x in x0..(x0 + side) {
                let c = pixels[y * w + x];
                rgba.extend_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
            }
        }
        egui::IconData {
            rgba,
            width: side as u32,
            height: side as u32,
        }
    }
}

/// Runs the native launcher window and returns the chosen [`LaunchPlan`] if Play was clicked.
pub fn run_ui() -> Result<Option<LaunchPlan>, String> {
    let pending = PendingLaunch::default();
    let pending_for_app = pending.clone();
    eframe::run_native(
        WINDOW_TITLE,
        launcher_native_options(),
        Box::new(move |cc| Ok(Box::new(LauncherApp::new(cc, pending_for_app)))),
    )
    .map_err(|err| format!("Failed to start Paragon Launcher: {err}"))?;
    Ok(pending.take())
}

#[derive(Clone, Debug)]
struct Notice {
    text: String,
    kind: NoticeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Warning,
    Error,
}

impl NoticeKind {
    const fn color(self) -> Color32 {
        match self {
            Self::Info => BADGE_VALID,
            Self::Warning => BADGE_WARN,
            Self::Error => BADGE_ERROR,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum ConfigureTab {
    #[default]
    DisplayAudio,
    Paragon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DropdownKind {
    Language,
    Resolution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SettingId {
    // Display & Audio
    Language,
    Resolution,
    FullScreen,
    Borderless,
    VSync,
    FpsLimit,
    GraphicsDetail,
    Msaa,
    TextureDetail,
    Sound,
    // Paragon -> Gameplay
    ControlledTactics,
    DetailedStats,
    TapToHighlight,
    // Paragon -> Interface
    SkipIntroMovies,
    UiScale,
    FontScale,
    // Paragon -> Debug
    ShowStats,
    EnableConsole,
    // Paragon -> Graphics
    Smaa,
    HdrOutput,
    LensFlare,
    RealtimeShadows,
    DistantFog,
    LodDistance,
    Ao,
    Bloom,
    Sharpening,
    Upscaling,
    Bindless,
}

struct SectionSpec {
    title_key: &'static str,
    rows: &'static [SettingId],
}

const DISPLAY_AUDIO_LEFT_SECTIONS: &[SectionSpec] = &[
    SectionSpec {
        title_key: SECTION_SCREEN,
        rows: &[
            SettingId::Resolution,
            SettingId::FullScreen,
            SettingId::Borderless,
            SettingId::VSync,
            SettingId::FpsLimit,
        ],
    },
    SectionSpec {
        title_key: SECTION_LANGUAGE,
        rows: &[SettingId::Language],
    },
];

const DISPLAY_AUDIO_RIGHT_SECTIONS: &[SectionSpec] = &[
    SectionSpec {
        title_key: SECTION_DETAIL,
        rows: &[SettingId::GraphicsDetail, SettingId::Msaa, SettingId::TextureDetail],
    },
    SectionSpec {
        title_key: SECTION_AUDIO,
        rows: &[SettingId::Sound],
    },
];

const PARAGON_LEFT_SECTIONS: &[SectionSpec] = &[
    SectionSpec {
        title_key: SECTION_GAMEPLAY,
        rows: &[
            SettingId::ControlledTactics,
            SettingId::DetailedStats,
            SettingId::TapToHighlight,
        ],
    },
    SectionSpec {
        title_key: SECTION_INTERFACE,
        rows: &[SettingId::SkipIntroMovies, SettingId::UiScale, SettingId::FontScale],
    },
    SectionSpec {
        title_key: SECTION_DEBUG,
        rows: &[SettingId::ShowStats, SettingId::EnableConsole],
    },
];

const PARAGON_RIGHT_SECTIONS: &[SectionSpec] = &[SectionSpec {
    title_key: SECTION_GRAPHICS,
    rows: &[
        SettingId::Smaa,
        SettingId::HdrOutput,
        SettingId::LensFlare,
        SettingId::RealtimeShadows,
        SettingId::DistantFog,
        SettingId::LodDistance,
        SettingId::Ao,
        SettingId::Bloom,
        SettingId::Sharpening,
        SettingId::Upscaling,
        SettingId::Bindless,
    ],
}];

fn setting_meta(setting: SettingId) -> OptionMeta {
    match setting {
        SettingId::Language => META_LANGUAGE,
        SettingId::Resolution => META_RESOLUTION,
        SettingId::FullScreen => META_FULL_SCREEN,
        SettingId::Borderless => META_BORDERLESS,
        SettingId::VSync => META_VSYNC,
        SettingId::FpsLimit => META_FPS_LIMIT,
        SettingId::GraphicsDetail => META_GRAPHICS_DETAIL,
        SettingId::Msaa => META_MSAA,
        SettingId::TextureDetail => META_TEXTURE_DETAIL,
        SettingId::Sound => META_SOUND,
        SettingId::ControlledTactics => META_CONTROLLED_TACTICS,
        SettingId::DetailedStats => META_DETAILED_STATS,
        SettingId::TapToHighlight => META_TAP_TO_HIGHLIGHT,
        SettingId::SkipIntroMovies => META_SKIP_INTRO_MOVIES,
        SettingId::UiScale => META_UI_SCALE,
        SettingId::FontScale => META_FONT_SCALE,
        SettingId::ShowStats => META_SHOW_STATS,
        SettingId::EnableConsole => META_ENABLE_CONSOLE,
        SettingId::Smaa => META_SMAA,
        SettingId::HdrOutput => META_HDR_OUTPUT,
        SettingId::LensFlare => META_LENS_FLARE,
        SettingId::RealtimeShadows => META_REALTIME_SHADOWS,
        SettingId::DistantFog => META_DISTANT_FOG,
        SettingId::LodDistance => META_LOD_DISTANCE,
        SettingId::Ao => META_AO,
        SettingId::Bloom => META_BLOOM,
        SettingId::Sharpening => META_SHARPENING,
        SettingId::Upscaling => OptionMeta {
            label: LABEL_UPSCALING,
            tooltip: platform_upscaling_tooltip(),
        },
        SettingId::Bindless => META_BINDLESS,
    }
}

struct LauncherState {
    paths: Option<ConfigPaths>,
    committed: LauncherConfig,
    committed_status: InstallStatus,
    draft: LauncherConfig,
    draft_status: InstallStatus,
    draft_game_dir_edited: bool,
    catalog: Catalog,
    monitor_size: Option<(u32, u32)>,
    resolutions: Vec<(u32, u32)>,
    configure_open: bool,
    configure_tab: ConfigureTab,
    confirm_reset_open: bool,
    about_open: bool,
    main_locale_open: bool,
    open_dropdown: Option<DropdownKind>,
    main_notice: Option<Notice>,
    modal_notice: Option<Notice>,
    picker: Option<FolderPickerHandle>,
}

impl LauncherState {
    fn from_disk() -> Self {
        let paths = ConfigPaths::resolve(env_options_file().as_deref());
        let env_game = env_game_dir();
        let initial = LauncherConfig::load_from_disk(paths.as_ref(), env_game.as_deref());
        let status = validate_install(&initial.paragon.game_dir);
        let resolutions = resolution_choices(None, Some(initial.options.resolution));
        let catalog = Catalog::load(initial.options.locale);
        Self {
            paths,
            committed: initial.clone(),
            committed_status: status.clone(),
            draft: initial,
            draft_status: status,
            draft_game_dir_edited: false,
            catalog,
            monitor_size: None,
            resolutions,
            configure_open: false,
            configure_tab: ConfigureTab::DisplayAudio,
            confirm_reset_open: false,
            about_open: false,
            main_locale_open: false,
            open_dropdown: None,
            main_notice: None,
            modal_notice: None,
            picker: None,
        }
    }

    fn set_monitor_size(&mut self, size: (u32, u32)) {
        if self.monitor_size == Some(size) {
            return;
        }
        self.monitor_size = Some(size);
        self.refresh_resolutions();
    }

    fn refresh_resolutions(&mut self) {
        let current = if self.configure_open {
            self.draft.options.resolution
        } else {
            self.committed.options.resolution
        };
        self.resolutions = resolution_choices(self.monitor_size, Some(current));
    }

    fn set_active_catalog(&mut self, locale: LocaleOption) {
        if self.catalog.locale() != locale {
            self.catalog = Catalog::load(locale);
        }
    }

    fn select_main_locale(&mut self, locale: LocaleOption) {
        self.main_locale_open = false;
        if self.committed.options.locale == locale {
            return;
        }
        let mut updated = self.committed.clone();
        updated.options.locale = locale;
        if let Some(paths) = self.paths.as_ref()
            && let Err(err) = updated.save_changes_to_disk(&self.committed, false, paths)
        {
            self.set_active_catalog(locale);
            let err_str = err.to_string();
            self.main_notice = Some(Notice {
                text: self.catalog.trf("Failed to save settings: {0}", &[&err_str]),
                kind: NoticeKind::Error,
            });
            return;
        }
        self.committed.options.locale = locale;
        self.draft.options.locale = locale;
        self.set_active_catalog(locale);
        self.main_notice = None;
    }

    fn open_configure(&mut self) {
        self.draft = self.committed.clone();
        self.draft_status = validate_install(&self.draft.paragon.game_dir);
        self.draft_game_dir_edited = false;
        self.main_locale_open = false;
        self.open_dropdown = None;
        self.confirm_reset_open = false;
        self.modal_notice = None;
        self.about_open = false;
        self.configure_open = true;
        self.refresh_resolutions();
    }

    fn set_configure_tab(&mut self, tab: ConfigureTab) {
        if self.configure_tab != tab {
            self.configure_tab = tab;
            self.open_dropdown = None;
        }
    }

    fn request_reset_defaults(&mut self) {
        self.open_dropdown = None;
        self.confirm_reset_open = true;
    }

    fn cancel_reset_defaults(&mut self) {
        self.confirm_reset_open = false;
    }

    fn confirm_reset_defaults(&mut self) {
        match self.configure_tab {
            ConfigureTab::DisplayAudio => {
                self.draft.reset_display_audio_defaults();
                self.refresh_resolutions();
            }
            ConfigureTab::Paragon => {
                self.draft.reset_paragon_defaults();
            }
        }
        self.confirm_reset_open = false;
    }

    fn open_about(&mut self) {
        self.main_locale_open = false;
        self.open_dropdown = None;
        self.confirm_reset_open = false;
        self.configure_open = false;
        self.about_open = true;
    }

    fn close_about(&mut self) {
        self.about_open = false;
    }

    fn cancel_configure(&mut self) {
        self.draft = self.committed.clone();
        self.draft_status = self.committed_status.clone();
        self.draft_game_dir_edited = false;
        self.set_active_catalog(self.committed.options.locale);
        self.open_dropdown = None;
        self.confirm_reset_open = false;
        self.modal_notice = None;
        self.configure_open = false;
        self.refresh_resolutions();
    }

    fn save_configure(&mut self) -> Result<(), String> {
        let Some(paths) = self.paths.as_ref() else {
            return Err(self
                .catalog
                .tr("Could not determine Paragon settings directory.")
                .to_owned());
        };
        let (saved_options, saved_paragon) = self
            .draft
            .save_changes_to_disk(&self.committed, self.draft_game_dir_edited, paths)
            .map_err(|err| {
                let msg = err.to_string();
                self.catalog.trf("Failed to save settings: {0}", &[&msg])
            })?;
        self.committed = self.draft.clone();
        self.committed_status = validate_install(&self.committed.paragon.game_dir);
        self.draft_status = self.committed_status.clone();
        self.draft_game_dir_edited = false;
        self.set_active_catalog(self.committed.options.locale);
        self.open_dropdown = None;
        self.confirm_reset_open = false;
        self.configure_open = false;
        self.modal_notice = None;
        self.refresh_resolutions();
        self.main_notice = match (saved_options, saved_paragon) {
            (true, true) => Some(Notice {
                text: self
                    .catalog
                    .tr("Settings saved to DragonAge.ini & paragon.ini")
                    .to_owned(),
                kind: NoticeKind::Info,
            }),
            (true, false) => Some(Notice {
                text: self.catalog.tr("Settings saved to DragonAge.ini").to_owned(),
                kind: NoticeKind::Info,
            }),
            (false, true) => Some(Notice {
                text: self.catalog.tr("Settings saved to paragon.ini").to_owned(),
                kind: NoticeKind::Info,
            }),
            (false, false) => None,
        };
        Ok(())
    }

    /// Validates the committed install folder and prepares a launch plan without rewriting
    /// `DragonAge.ini` or `paragon.ini` (Configure -> Save already persists user-edited settings).
    fn request_play_with(&mut self, prepare: impl FnOnce(&Path) -> Result<LaunchPlan, String>) -> Option<LaunchPlan> {
        self.committed_status = validate_install(&self.committed.paragon.game_dir);
        if !self.committed_status.is_valid() {
            self.main_notice = Some(Notice {
                text: self
                    .catalog
                    .tr("Select a valid Dragon Age: Origins install folder in Configure first.")
                    .to_owned(),
                kind: NoticeKind::Warning,
            });
            return None;
        }
        match prepare(&self.committed.paragon.game_dir) {
            Ok(plan) => Some(plan),
            Err(err) => {
                self.main_notice = Some(Notice {
                    text: err,
                    kind: NoticeKind::Error,
                });
                None
            }
        }
    }

    fn poll_folder_picker(&mut self) {
        let Some(result) = self.picker.as_ref().and_then(FolderPickerHandle::try_take) else {
            return;
        };
        self.picker = None;
        if let Some(chosen) = result {
            self.draft.paragon.game_dir = chosen;
            self.draft_status = validate_install(&self.draft.paragon.game_dir);
            self.draft_game_dir_edited = true;
            self.modal_notice = None;
        }
    }

    fn start_browse(&mut self) {
        if self.picker.is_none() {
            let initial =
                (!self.draft.paragon.game_dir.as_os_str().is_empty()).then(|| self.draft.paragon.game_dir.clone());
            self.picker = Some(spawn_folder_picker(initial));
        }
    }

    fn setting_bool(&self, setting: SettingId) -> Option<bool> {
        match setting {
            SettingId::FullScreen => Some(self.draft.options.full_screen),
            SettingId::Borderless => Some(self.draft.paragon.borderless),
            SettingId::VSync => Some(self.draft.options.vsync),
            SettingId::Sound => Some(self.draft.options.sound_enabled),
            SettingId::ControlledTactics => Some(self.draft.paragon.controlled_tactics),
            SettingId::DetailedStats => Some(self.draft.paragon.detailed_stats),
            SettingId::TapToHighlight => Some(self.draft.paragon.tap_to_highlight),
            SettingId::SkipIntroMovies => Some(self.draft.options.skip_intro_movies),
            SettingId::ShowStats => Some(self.draft.paragon.show_stats),
            SettingId::EnableConsole => Some(self.draft.paragon.enable_console),
            SettingId::Smaa => Some(self.draft.paragon.smaa),
            SettingId::HdrOutput => Some(self.draft.paragon.hdr_output),
            SettingId::LensFlare => Some(self.draft.paragon.lens_flare),
            SettingId::RealtimeShadows => Some(self.draft.paragon.realtime_shadows),
            SettingId::DistantFog => Some(self.draft.paragon.distant_fog),
            _ => None,
        }
    }

    fn set_setting_bool(&mut self, setting: SettingId, value: bool) {
        match setting {
            SettingId::FullScreen => self.draft.options.full_screen = value,
            SettingId::Borderless => self.draft.paragon.borderless = value,
            SettingId::VSync => self.draft.options.vsync = value,
            SettingId::Sound => self.draft.options.sound_enabled = value,
            SettingId::ControlledTactics => self.draft.paragon.controlled_tactics = value,
            SettingId::DetailedStats => self.draft.paragon.detailed_stats = value,
            SettingId::TapToHighlight => self.draft.paragon.tap_to_highlight = value,
            SettingId::SkipIntroMovies => self.draft.options.skip_intro_movies = value,
            SettingId::ShowStats => self.draft.paragon.show_stats = value,
            SettingId::EnableConsole => self.draft.paragon.enable_console = value,
            SettingId::Smaa => self.draft.paragon.smaa = value,
            SettingId::HdrOutput => self.draft.paragon.hdr_output = value,
            SettingId::LensFlare => self.draft.paragon.lens_flare = value,
            SettingId::RealtimeShadows => self.draft.paragon.realtime_shadows = value,
            SettingId::DistantFog => self.draft.paragon.distant_fog = value,
            _ => {}
        }
    }

    /// Returns `(current_step, max_step)` for every slider-backed setting.
    fn slider_range(&self, setting: SettingId) -> Option<(usize, usize)> {
        match setting {
            SettingId::FpsLimit => Some((self.draft.paragon.fps_limit.to_choice(), FpsLimit::SLIDER_MAX_STEP)),
            SettingId::GraphicsDetail => Some((
                self.draft.options.graphics_detail.to_choice(),
                GraphicsDetail::ALL.len() - 1,
            )),
            SettingId::Msaa => Some((self.draft.options.msaa.to_choice(), MsaaLevel::SUPPORTED.len() - 1)),
            SettingId::TextureDetail => Some((
                self.draft.options.texture_detail.to_choice(),
                TextureDetail::ALL.len() - 1,
            )),
            SettingId::UiScale => Some((self.draft.paragon.ui_scale.to_choice(), UiScalePreset::ALL.len() - 1)),
            SettingId::FontScale => Some((
                self.draft.paragon.font_scale.to_choice(),
                FontScalePreset::ALL.len() - 1,
            )),
            SettingId::LodDistance => Some((
                self.draft.paragon.lod_distance.to_choice(),
                LodDistanceMode::ALL.len() - 1,
            )),
            SettingId::Ao => Some((self.draft.paragon.ao.to_choice(), AoMode::ALL.len() - 1)),
            SettingId::Bloom => Some((self.draft.paragon.bloom.to_choice(), BloomMode::ALL.len() - 1)),
            SettingId::Sharpening => Some((self.draft.paragon.sharpening.to_choice(), SharpeningMode::ALL.len() - 1)),
            SettingId::Upscaling => Some((
                self.draft.paragon.upscaling.to_choice(),
                SuperResolutionMode::ALL.len() - 1,
            )),
            SettingId::Bindless => Some((self.draft.paragon.bindless.to_choice(), BindlessMode::ALL.len() - 1)),
            _ => None,
        }
    }

    fn set_slider_step(&mut self, setting: SettingId, step: usize) {
        match setting {
            SettingId::FpsLimit => self.draft.paragon.fps_limit = FpsLimit::from_choice(step),
            SettingId::GraphicsDetail => self.draft.options.graphics_detail = GraphicsDetail::from_choice(step),
            SettingId::Msaa => self.draft.options.msaa = MsaaLevel::from_choice(step),
            SettingId::TextureDetail => self.draft.options.texture_detail = TextureDetail::from_choice(step),
            SettingId::UiScale => self.draft.paragon.ui_scale = UiScalePreset::from_choice(step),
            SettingId::FontScale => self.draft.paragon.font_scale = FontScalePreset::from_choice(step),
            SettingId::LodDistance => self.draft.paragon.lod_distance = LodDistanceMode::from_choice(step),
            SettingId::Ao => self.draft.paragon.ao = AoMode::from_choice(step),
            SettingId::Bloom => self.draft.paragon.bloom = BloomMode::from_choice(step),
            SettingId::Sharpening => self.draft.paragon.sharpening = SharpeningMode::from_choice(step),
            SettingId::Upscaling => self.draft.paragon.upscaling = SuperResolutionMode::from_choice(step),
            SettingId::Bindless => self.draft.paragon.bindless = BindlessMode::from_choice(step),
            _ => {}
        }
    }

    fn setting_value_text(&self, setting: SettingId) -> String {
        match setting {
            SettingId::Language => self.draft.options.locale.native_name().to_owned(),
            SettingId::Resolution => {
                let (w, h) = self.draft.options.resolution;
                format_resolution(w, h)
            }
            SettingId::FpsLimit => match self.draft.paragon.fps_limit.fps() {
                None => self.catalog.tr("Off").to_owned(),
                Some(fps) => {
                    let s = fps.to_string();
                    self.catalog.trf("{0} FPS", &[&s])
                }
            },
            SettingId::GraphicsDetail => self.catalog.tr(self.draft.options.graphics_detail.label()).to_owned(),
            SettingId::Msaa => self.catalog.tr(self.draft.options.msaa.label()).to_owned(),
            SettingId::TextureDetail => self.catalog.tr(self.draft.options.texture_detail.label()).to_owned(),
            SettingId::UiScale => self.draft.paragon.ui_scale.label().to_owned(),
            SettingId::FontScale => self.draft.paragon.font_scale.label().to_owned(),
            SettingId::LodDistance => self.catalog.tr(self.draft.paragon.lod_distance.label()).to_owned(),
            SettingId::Ao => self.catalog.tr(self.draft.paragon.ao.label()).to_owned(),
            SettingId::Bloom => self.catalog.tr(self.draft.paragon.bloom.label()).to_owned(),
            SettingId::Sharpening => self.catalog.tr(self.draft.paragon.sharpening.label()).to_owned(),
            SettingId::Upscaling => self.catalog.tr(self.draft.paragon.upscaling.label()).to_owned(),
            SettingId::Bindless => self.catalog.tr(self.draft.paragon.bindless.label()).to_owned(),
            _ => String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonStyle {
    PrimaryGold,
    Stone,
}

impl ButtonStyle {
    const fn colors(self, hovered: bool, pressed: bool) -> (Color32, Color32, Color32, f32, u8) {
        let (bg, border) = match (self, pressed, hovered) {
            (Self::PrimaryGold, true, _) => (PLAY_BG_PRESS, GOLD_BORDER_HOVER),
            (Self::PrimaryGold, false, true) => (PLAY_BG_HOVER, GOLD_BORDER_HOVER),
            (Self::PrimaryGold, false, false) => (PLAY_BG, GOLD_ACCENT),
            (Self::Stone, true, _) => (STONE_BG_PRESS, GOLD_BORDER_HOVER),
            (Self::Stone, false, true) => (STONE_BG_HOVER, GOLD_BORDER_HOVER),
            (Self::Stone, false, false) => (STONE_BG, GOLD_BORDER),
        };
        let text = match self {
            Self::PrimaryGold => GOLD_TITLE,
            Self::Stone => TEXT_PARCHMENT,
        };
        (bg, border, text, 1.5, 4)
    }
}

fn load_background_image() -> ColorImage {
    let mut decoder = png::Decoder::new(Cursor::new(BACKGROUND_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .expect("embedded orzammar.png header must decode cleanly");
    let mut buf = vec![0u8; reader.output_buffer_size().expect("PNG output buffer size")];
    let info = reader
        .next_frame(&mut buf)
        .expect("embedded orzammar.png frame must decode cleanly");
    let pixels = &buf[..info.buffer_size()];
    let size = [info.width as usize, info.height as usize];
    match info.color_type {
        png::ColorType::Rgb => ColorImage::from_rgb(size, pixels),
        png::ColorType::Rgba => ColorImage::from_rgba_unmultiplied(size, pixels),
        other => panic!("unexpected orzammar.png color type: {other:?}"),
    }
}

/// Computes centered aspect-fill (`cover`) UVs so a backdrop texture fills `rect_size` without stretching.
fn cover_uv(tex_size: Vec2, rect_size: Vec2) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let rect_aspect = rect_size.x / rect_size.y;
    if tex_aspect > rect_aspect {
        let u_span = rect_aspect / tex_aspect;
        let u_margin = (1.0 - u_span) * 0.5;
        Rect::from_min_max(pos2(u_margin, 0.0), pos2(1.0 - u_margin, 1.0))
    } else {
        let v_span = tex_aspect / rect_aspect;
        let v_margin = (1.0 - v_span) * 0.5;
        Rect::from_min_max(pos2(0.0, v_margin), pos2(1.0, 1.0 - v_margin))
    }
}

struct LauncherApp {
    state: LauncherState,
    pending_launch: PendingLaunch,
    background: Option<TextureHandle>,
    applied_title_locale: Option<LocaleOption>,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>, pending_launch: PendingLaunch) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(10, 3, 3);
        visuals.override_text_color = Some(TEXT_PARCHMENT);
        visuals.window_fill = DROPDOWN_BG;
        visuals.window_stroke = Stroke::new(1.0, GOLD_BORDER);
        visuals.window_corner_radius = CornerRadius::same(4);
        visuals.popup_shadow = egui::epaint::Shadow::NONE;
        cc.egui_ctx.set_visuals(visuals);

        let state = LauncherState::from_disk();
        let background = Some(cc.egui_ctx.load_texture(
            "orzammar_backdrop",
            load_background_image(),
            TextureOptions::LINEAR,
        ));
        Self {
            state,
            pending_launch,
            background,
            applied_title_locale: None,
        }
    }

    fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(size) = ctx.input(|i| i.viewport().monitor_size) {
            let ppp = ctx.pixels_per_point();
            let physical = ((size.x * ppp).round() as u32, (size.y * ppp).round() as u32);
            if physical.0 > 0 && physical.1 > 0 {
                self.state.set_monitor_size(physical);
            }
        }
        let active_locale = self.state.catalog.locale();
        if self.applied_title_locale != Some(active_locale) {
            self.applied_title_locale = Some(active_locale);
            ctx.send_viewport_cmd(ViewportCommand::Title(self.state.catalog.tr(WINDOW_TITLE).to_owned()));
        }

        self.state.poll_folder_picker();
        if self.state.picker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.state.confirm_reset_open {
                self.state.cancel_reset_defaults();
            } else if self.state.configure_open {
                if self.state.open_dropdown.is_some() {
                    self.state.open_dropdown = None;
                } else {
                    self.state.cancel_configure();
                }
            } else if self.state.about_open {
                self.state.close_about();
            } else if self.state.main_locale_open {
                self.state.main_locale_open = false;
            }
        }

        let full_rect = ui.max_rect();
        self.paint_background_and_scrims(ui, full_rect);
        paint_title_lockup(ui, full_rect);
        self.paint_bottom_status_bar(ui, full_rect);

        if self.state.configure_open {
            self.paint_configure_modal(ui, full_rect);
            if self.state.confirm_reset_open {
                self.paint_reset_confirm_modal(ui, full_rect);
            }
        } else if self.state.about_open {
            self.paint_about_modal(ui, full_rect);
        } else {
            self.paint_main_buttons(ui, full_rect);
            self.paint_main_locale_switcher(ui, full_rect);
        }
    }

    fn paint_background_and_scrims(&self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter();
        if let Some(bg) = &self.background {
            let uv = cover_uv(bg.resolution_vec2(), rect.size());
            painter.image(bg.id(), rect, uv, Color32::WHITE);
        } else {
            painter.rect_filled(rect, 0.0, Color32::from_rgb(10, 3, 3));
        }

        // Top-left title vignette.
        let top_left = Rect::from_min_size(rect.min, vec2(rect.width() * 0.62, 150.0));
        paint_gradient_quad(
            painter,
            top_left,
            rgba(8, 2, 2, 214),
            rgba(8, 2, 2, 64),
            rgba(8, 2, 2, 64),
            rgba(8, 2, 2, 0),
        );

        // Right-hand vertical scrim behind the button column.
        let right_scrim = Rect::from_min_max(pos2(rect.right() - 330.0, rect.top()), rect.max);
        paint_horizontal_gradient(
            painter,
            right_scrim,
            rgba(8, 2, 2, 0),
            rgba(8, 2, 2, 148),
            rgba(8, 2, 2, 220),
            0.55,
        );

        // Bottom scrim above the status bar.
        let bottom_scrim = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 110.0), rect.max);
        paint_vertical_gradient(
            painter,
            bottom_scrim,
            rgba(8, 2, 2, 0),
            rgba(8, 2, 2, 188),
            rgba(8, 2, 2, 238),
            0.62,
        );
    }

    fn paint_main_buttons(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let col_rect = Rect::from_min_size(
            pos2(rect.right() - 34.0 - 224.0, rect.top() + 156.0),
            vec2(224.0, rect.height() - 210.0),
        );
        let play_label = self.state.catalog.tr("PLAY").to_owned();
        let configure_label = self.state.catalog.tr("CONFIGURE").to_owned();
        let about_label = self.state.catalog.tr("ABOUT").to_owned();
        let quit_label = self.state.catalog.tr("QUIT").to_owned();
        ui.scope_builder(UiBuilder::new().max_rect(col_rect), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 12.0);
            if styled_button(ui, &play_label, ButtonStyle::PrimaryGold, vec2(224.0, 50.0), 17.0, None).clicked() {
                let catalog = self.state.catalog.clone();
                if let Some(plan) = self.state.request_play_with(|dir| prepare_launch_in(dir, &catalog)) {
                    self.pending_launch.set(plan);
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            }
            if styled_button(ui, &configure_label, ButtonStyle::Stone, vec2(224.0, 44.0), 14.5, None).clicked() {
                self.state.open_configure();
            }
            if styled_button(ui, &about_label, ButtonStyle::Stone, vec2(224.0, 44.0), 14.5, None).clicked() {
                self.state.open_about();
            }
            if styled_button(ui, &quit_label, ButtonStyle::Stone, vec2(224.0, 44.0), 14.5, None).clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }

            if let Some(notice) = &self.state.main_notice {
                ui.add_space(4.0);
                Frame::NONE
                    .fill(NOTICE_BOX_BG)
                    .stroke(Stroke::new(1.0, notice.kind.color()))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(200.0);
                        ui.label(
                            RichText::new(&notice.text)
                                .font(FontId::proportional(11.5))
                                .color(notice.kind.color()),
                        );
                    });
            }
        });
    }

    fn paint_main_locale_switcher(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let trigger_w = 168.0;
        let trigger_h = 32.0;
        let trigger_rect = Rect::from_min_size(
            pos2(rect.right() - 34.0 - trigger_w, rect.top() + 28.0),
            vec2(trigger_w, trigger_h),
        );
        let is_open = self.state.main_locale_open;
        let current = self.state.committed.options.locale;
        let mut toggled = false;
        let anchor = ui
            .scope_builder(
                UiBuilder::new().id_salt("main_locale_switcher").max_rect(trigger_rect),
                |ui| {
                    let resp = locale_dropdown_trigger(ui, current, is_open, vec2(trigger_w, trigger_h));
                    if resp.clicked() {
                        self.state.main_locale_open = !is_open;
                        toggled = true;
                    }
                    resp.rect
                },
            )
            .inner;

        if !self.state.main_locale_open {
            return;
        }

        let item_h = 26.0;
        let pad = 4.0;
        let popup_pos = pos2(anchor.left(), anchor.bottom() + 4.0);
        let area_resp = Area::new(ui.make_persistent_id("main_locale_dropdown"))
            .order(Order::Foreground)
            .fixed_pos(popup_pos)
            .show(ui.ctx(), |ui| {
                Frame::NONE
                    .fill(DROPDOWN_BG)
                    .stroke(Stroke::new(1.0, GOLD_BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(pad as i8))
                    .show(ui, |ui| {
                        let inner_w = trigger_w - pad * 2.0;
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        for locale in LocaleOption::ALL {
                            if locale_dropdown_item(ui, locale, locale == current, vec2(inner_w, item_h)).clicked() {
                                self.state.select_main_locale(locale);
                            }
                        }
                    });
            });

        if !toggled
            && self.state.main_locale_open
            && ui.ctx().input(|i| i.pointer.any_pressed())
            && let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos())
            && !area_resp.response.rect.contains(pos)
            && !anchor.contains(pos)
        {
            self.state.main_locale_open = false;
        }
    }

    fn paint_bottom_status_bar(&self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter();
        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 44.0), rect.max);
        painter.rect_filled(bar, 0.0, STATUS_BAR_BG);
        painter.line_segment(
            [pos2(bar.left(), bar.top() + 0.5), pos2(bar.right(), bar.top() + 0.5)],
            Stroke::new(1.0, GOLD_RULE),
        );

        let cy = bar.center().y;
        let install_galley = painter.layout_no_wrap(
            self.state.catalog.tr("INSTALL").to_owned(),
            FontId::proportional(10.5),
            GOLD_SUBTITLE,
        );
        let install_x = bar.left() + 20.0;
        let path_x = install_x + install_galley.size().x + 10.0;
        painter.galley(
            pos2(install_x, cy - install_galley.size().y * 0.5),
            install_galley,
            GOLD_SUBTITLE,
        );

        let path_text = display_install_path(&self.state.committed.paragon.game_dir, 54, &self.state.catalog);
        painter.text(
            pos2(path_x, cy),
            Align2::LEFT_CENTER,
            path_text,
            FontId::monospace(11.5),
            TEXT_MUTED,
        );

        let badge_color = status_color(&self.state.committed_status);
        let summary = self.state.committed_status.summary_in(&self.state.catalog);
        let badge_galley = painter.layout_no_wrap(summary, FontId::proportional(11.5), badge_color);
        let badge_x = bar.right() - 20.0 - badge_galley.size().x;
        painter.galley(
            pos2(badge_x, cy - badge_galley.size().y * 0.5),
            badge_galley,
            badge_color,
        );
        painter.circle_filled(pos2(badge_x - 12.0, cy), 4.0, badge_color);
    }

    fn paint_about_modal(&mut self, ui: &mut egui::Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, PANEL_BACKDROP);
        let _ = ui.allocate_rect(rect, Sense::click());

        let modal_rect = Rect::from_center_size(rect.center(), vec2(490.0, 192.0));
        ui.painter().rect(
            modal_rect,
            CornerRadius::same(6),
            PANEL_BG,
            Stroke::new(1.5, GOLD_BORDER),
            StrokeKind::Inside,
        );

        let inner = modal_rect.shrink2(vec2(24.0, 18.0));
        let about_title = self.state.catalog.tr("ABOUT PARAGON").to_owned();
        let credits_label = self.state.catalog.tr("CREDITS").to_owned();
        let github_label = self.state.catalog.tr("GITHUB").to_owned();
        let esc_close = self.state.catalog.tr("Press Esc to close").to_owned();
        let close_label = self.state.catalog.tr("CLOSE").to_owned();
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            let header_h = 30.0;
            let (header_rect, _) = ui.allocate_exact_size(vec2(inner.width(), header_h), Sense::hover());
            let painter = ui.painter();
            painter.text(
                pos2(header_rect.left(), header_rect.top() + 2.0),
                Align2::LEFT_TOP,
                &about_title,
                FontId::proportional(18.0),
                GOLD_TITLE,
            );
            painter.text(
                pos2(header_rect.right(), header_rect.top() + 6.0),
                Align2::RIGHT_TOP,
                format!("v{LAUNCHER_VERSION}"),
                FontId::monospace(12.0),
                GOLD_SUBTITLE,
            );
            painter.line_segment(
                [
                    pos2(header_rect.left(), header_rect.bottom() - 1.0),
                    pos2(header_rect.right(), header_rect.bottom() - 1.0),
                ],
                Stroke::new(1.0, GOLD_RULE),
            );

            ui.add_space(16.0);
            let label_w = 88.0;
            let row_h = 24.0;

            let (credits_row, _) = ui.allocate_exact_size(vec2(inner.width(), row_h), Sense::hover());
            ui.painter().text(
                pos2(credits_row.left(), credits_row.center().y),
                Align2::LEFT_CENTER,
                &credits_label,
                FontId::proportional(11.0),
                GOLD_SUBTITLE,
            );
            ui.painter().text(
                pos2(credits_row.left() + label_w, credits_row.center().y),
                Align2::LEFT_CENTER,
                "Whocares66",
                FontId::proportional(13.0),
                TEXT_PARCHMENT,
            );

            ui.add_space(6.0);
            let (github_row, _) = ui.allocate_exact_size(vec2(inner.width(), row_h), Sense::hover());
            ui.painter().text(
                pos2(github_row.left(), github_row.center().y),
                Align2::LEFT_CENTER,
                &github_label,
                FontId::proportional(11.0),
                GOLD_SUBTITLE,
            );
            let link_galley =
                ui.painter()
                    .layout_no_wrap(REPOSITORY_URL.to_owned(), FontId::monospace(11.5), LINK_COLOR);
            let link_min = pos2(
                github_row.left() + label_w,
                github_row.center().y - link_galley.size().y * 0.5,
            );
            let link_rect = Rect::from_min_size(link_min, link_galley.size() + vec2(0.0, 2.0));
            let link_resp = ui.interact(link_rect, ui.scope_id().with("about_github_link"), Sense::click());
            let color = if link_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                LINK_COLOR_HOVER
            } else {
                LINK_COLOR
            };
            ui.painter().text(
                link_rect.left_top(),
                Align2::LEFT_TOP,
                REPOSITORY_URL,
                FontId::monospace(11.5),
                color,
            );
            ui.painter().line_segment(
                [
                    pos2(link_rect.left(), link_rect.bottom() - 1.0),
                    pos2(link_rect.right(), link_rect.bottom() - 1.0),
                ],
                Stroke::new(1.0, color),
            );
            if link_resp.clicked() {
                open_external_url(REPOSITORY_URL);
            }

            let footer_rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 40.0), inner.max);
            ui.painter().line_segment(
                [
                    pos2(footer_rect.left(), footer_rect.top()),
                    pos2(footer_rect.right(), footer_rect.top()),
                ],
                Stroke::new(1.0, GOLD_RULE_SUBTLE),
            );
            ui.painter().text(
                pos2(footer_rect.left(), footer_rect.center().y + 2.0),
                Align2::LEFT_CENTER,
                &esc_close,
                FontId::proportional(11.5),
                TEXT_MUTED,
            );
            let close_rect = Rect::from_min_size(
                pos2(footer_rect.right() - 108.0, footer_rect.top() + 8.0),
                vec2(108.0, 32.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(close_rect), |ui| {
                if styled_button(
                    ui,
                    &close_label,
                    ButtonStyle::PrimaryGold,
                    vec2(108.0, 32.0),
                    12.5,
                    None,
                )
                .clicked()
                {
                    self.state.close_about();
                }
            });
        });
    }

    fn paint_configure_modal(&mut self, ui: &mut egui::Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, PANEL_BACKDROP);
        let _ = ui.allocate_rect(rect, Sense::click());

        let modal_rect = Rect::from_center_size(rect.center(), vec2(836.0, 580.0));
        ui.painter().rect(
            modal_rect,
            CornerRadius::same(6),
            PANEL_BG,
            Stroke::new(1.5, GOLD_BORDER),
            StrokeKind::Inside,
        );

        let inner = modal_rect.shrink2(vec2(22.0, 16.0));
        let configure_title = self.state.catalog.tr("CONFIGURE PARAGON").to_owned();
        let saved_hint = self.state.catalog.tr("Saved to DragonAge.ini & paragon.ini").to_owned();
        let display_audio_tab = self.state.catalog.tr("DISPLAY & AUDIO").to_owned();
        let paragon_tab = self.state.catalog.tr("PARAGON").to_owned();
        let esc_cancel = self.state.catalog.tr("Press Esc to cancel").to_owned();
        let default_label = self.state.catalog.tr("DEFAULT").to_owned();
        let cancel_label = self.state.catalog.tr("CANCEL").to_owned();
        let save_label = self.state.catalog.tr("SAVE").to_owned();
        let interact_enabled = !self.state.confirm_reset_open;

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            if !interact_enabled {
                ui.disable();
            }

            // Header
            let header_h = 28.0;
            let (header_rect, _) = ui.allocate_exact_size(vec2(inner.width(), header_h), Sense::hover());
            let painter = ui.painter();
            painter.text(
                pos2(header_rect.left(), header_rect.top() + 1.0),
                Align2::LEFT_TOP,
                &configure_title,
                FontId::proportional(17.5),
                GOLD_TITLE,
            );
            painter.text(
                pos2(header_rect.right(), header_rect.top() + 6.0),
                Align2::RIGHT_TOP,
                &saved_hint,
                FontId::proportional(11.0),
                TEXT_MUTED,
            );
            painter.line_segment(
                [
                    pos2(header_rect.left(), header_rect.bottom() - 1.0),
                    pos2(header_rect.right(), header_rect.bottom() - 1.0),
                ],
                Stroke::new(1.0, GOLD_RULE),
            );

            ui.add_space(10.0);
            self.paint_install_dir_card(ui, inner.width());

            ui.add_space(10.0);
            // Compact left-aligned folder tabs that merge seamlessly into the full-width page below.
            let tab_h = 32.0;
            let (tab_bar_rect, _) = ui.allocate_exact_size(vec2(inner.width(), tab_h), Sense::hover());
            let footer_h = 46.0;
            let page_top = tab_bar_rect.bottom() - 1.0;
            let page_h = (inner.bottom() - footer_h - 8.0 - page_top).max(240.0);
            let page_rect = Rect::from_min_size(pos2(inner.left(), page_top), vec2(inner.width(), page_h));

            let tab_font = FontId::proportional(12.5);
            let measure_tab_w = |text: &str| {
                let w = ui
                    .painter()
                    .layout_no_wrap(text.to_owned(), tab_font.clone(), GOLD_TITLE)
                    .size()
                    .x;
                (w + 36.0).clamp(132.0, 260.0)
            };
            let da_w = measure_tab_w(&display_audio_tab);
            let pg_w = measure_tab_w(&paragon_tab);
            let tab_gap = 4.0;
            let tabs = [
                (
                    ConfigureTab::DisplayAudio,
                    &display_audio_tab,
                    Rect::from_min_size(tab_bar_rect.min, vec2(da_w, tab_h)),
                ),
                (
                    ConfigureTab::Paragon,
                    &paragon_tab,
                    Rect::from_min_size(
                        pos2(tab_bar_rect.left() + da_w + tab_gap, tab_bar_rect.top()),
                        vec2(pg_w, tab_h),
                    ),
                ),
            ];

            // Paint the full-width page card first so the active tab can seamlessly cover its top seam.
            let page_radius = CornerRadius {
                nw: if self.state.configure_tab == ConfigureTab::DisplayAudio {
                    0
                } else {
                    4
                },
                ne: 4,
                sw: 4,
                se: 4,
            };
            ui.painter().rect(
                page_rect,
                page_radius,
                CARD_BG,
                Stroke::new(1.0, GOLD_BORDER),
                StrokeKind::Inside,
            );

            // Paint inactive tab first, then active tab so the active tab owns the full panel below.
            for pass_active in [false, true] {
                for (tab_kind, label, tab_rect) in tabs {
                    let active = self.state.configure_tab == tab_kind;
                    if active != pass_active {
                        continue;
                    }
                    let visual_rect = if active {
                        tab_rect
                    } else {
                        Rect::from_min_max(
                            pos2(tab_rect.left(), tab_rect.top() + 3.0),
                            pos2(tab_rect.right(), page_top + 1.0),
                        )
                    };
                    let resp = ui.interact(
                        visual_rect,
                        ui.scope_id().with(("config_tab", tab_kind)),
                        Sense::click(),
                    );
                    let hovered = resp.hovered();
                    if hovered && !active {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let tab_radius = CornerRadius {
                        nw: 4,
                        ne: 4,
                        sw: 0,
                        se: 0,
                    };
                    let painter = ui.painter();
                    if active {
                        // Fill active tab down 1px past page_top to erase the page card's top border under this tab.
                        let fill_rect = Rect::from_min_max(visual_rect.min, pos2(visual_rect.right(), page_top + 2.0));
                        painter.rect_filled(fill_rect, tab_radius, CARD_BG);
                        // Top copper-gold accent bar + crisp left & right borders continuing into the page card.
                        painter.rect_filled(
                            Rect::from_min_size(
                                pos2(visual_rect.left() + 1.0, visual_rect.top() + 1.0),
                                vec2(visual_rect.width() - 2.0, 2.0),
                            ),
                            0.0,
                            GOLD_ACCENT,
                        );
                        let border_stroke = Stroke::new(1.0, GOLD_BORDER);
                        painter.line_segment(
                            [
                                pos2(visual_rect.left() + 0.5, visual_rect.top() + 2.0),
                                pos2(visual_rect.left() + 0.5, page_top + 1.0),
                            ],
                            border_stroke,
                        );
                        painter.line_segment(
                            [
                                pos2(visual_rect.right() - 0.5, visual_rect.top() + 2.0),
                                pos2(visual_rect.right() - 0.5, page_top + 1.0),
                            ],
                            border_stroke,
                        );
                        painter.line_segment(
                            [
                                pos2(visual_rect.left() + 2.0, visual_rect.top() + 0.5),
                                pos2(visual_rect.right() - 2.0, visual_rect.top() + 0.5),
                            ],
                            Stroke::new(1.0, GOLD_ACCENT),
                        );
                    } else {
                        let bg = if hovered { TAB_INACTIVE_HOVER } else { TAB_INACTIVE_BG };
                        let border = if hovered { GOLD_BORDER } else { CARD_BORDER };
                        painter.rect(
                            visual_rect,
                            tab_radius,
                            bg,
                            Stroke::new(1.0, border),
                            StrokeKind::Inside,
                        );
                        // Keep the page card's top border continuous beneath the inactive tab.
                        painter.line_segment(
                            [
                                pos2(visual_rect.left(), page_top + 0.5),
                                pos2(visual_rect.right(), page_top + 0.5),
                            ],
                            Stroke::new(1.0, GOLD_BORDER),
                        );
                    }
                    painter.text(
                        pos2(visual_rect.center().x, visual_rect.center().y + 1.0),
                        Align2::CENTER_CENTER,
                        label,
                        tab_font.clone(),
                        if active {
                            GOLD_TITLE
                        } else if hovered {
                            TEXT_PARCHMENT
                        } else {
                            TEXT_MUTED
                        },
                    );
                    if resp.clicked() {
                        self.state.set_configure_tab(tab_kind);
                    }
                }
            }

            // Show the active tab's backing config filename on the right side of the tab bar.
            let active_file_hint = match self.state.configure_tab {
                ConfigureTab::DisplayAudio => "DragonAge.ini",
                ConfigureTab::Paragon => "paragon.ini",
            };
            ui.painter().text(
                pos2(tab_bar_rect.right() - 4.0, tab_bar_rect.center().y + 2.0),
                Align2::RIGHT_CENTER,
                active_file_hint,
                FontId::monospace(10.5),
                GOLD_SUBTITLE,
            );

            let (left_sections, right_sections) = match self.state.configure_tab {
                ConfigureTab::DisplayAudio => (DISPLAY_AUDIO_LEFT_SECTIONS, DISPLAY_AUDIO_RIGHT_SECTIONS),
                ConfigureTab::Paragon => (PARAGON_LEFT_SECTIONS, PARAGON_RIGHT_SECTIONS),
            };

            let mut dropdown_anchor: Option<(DropdownKind, Rect)> = None;
            let mut dropdown_toggled = false;
            let page_inner = page_rect.shrink2(vec2(16.0, 11.0));
            ui.scope_builder(
                UiBuilder::new()
                    .id_salt(("config_page", self.state.configure_tab))
                    .max_rect(page_inner),
                |ui| {
                    let gap = 24.0;
                    let col_w = ((page_inner.width() - gap) * 0.5).max(200.0);
                    let start_top = page_inner.top();
                    let start_left = page_inner.left();

                    let left_h = self.paint_section_column(
                        ui,
                        pos2(start_left, start_top),
                        col_w,
                        left_sections,
                        &mut dropdown_anchor,
                        &mut dropdown_toggled,
                    );
                    let right_h = self.paint_section_column(
                        ui,
                        pos2(start_left + col_w + gap, start_top),
                        col_w,
                        right_sections,
                        &mut dropdown_anchor,
                        &mut dropdown_toggled,
                    );
                    let content_h = left_h.max(right_h);
                    debug_assert!(
                        content_h <= page_inner.height() + 0.5,
                        "configure tab {:?} column height ({content_h:.1}px) exceeds page_inner ({:.1}px)",
                        self.state.configure_tab,
                        page_inner.height(),
                    );
                    let _ = content_h;
                    let divider_x = start_left + col_w + gap * 0.5;
                    ui.painter().line_segment(
                        [
                            pos2(divider_x, page_inner.top() + 2.0),
                            pos2(divider_x, page_inner.bottom() - 2.0),
                        ],
                        Stroke::new(1.0, GOLD_RULE_SUBTLE),
                    );
                },
            );

            // Footer pinned to bottom of modal.
            let footer_rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - footer_h), inner.max);
            ui.painter().line_segment(
                [
                    pos2(footer_rect.left(), footer_rect.top() + 0.5),
                    pos2(footer_rect.right(), footer_rect.top() + 0.5),
                ],
                Stroke::new(1.0, GOLD_RULE_SUBTLE),
            );

            let (notice_text, notice_color) = self.state.modal_notice.as_ref().map_or_else(
                || (esc_cancel.clone(), TEXT_MUTED),
                |n| (n.text.clone(), n.kind.color()),
            );
            ui.painter().text(
                pos2(footer_rect.left(), footer_rect.top() + 27.0),
                Align2::LEFT_CENTER,
                notice_text,
                FontId::proportional(11.5),
                notice_color,
            );

            let default_w = 118.0;
            let cancel_w = 110.0;
            let save_w = 120.0;
            let btn_gap = 10.0;
            let total_btns_w = default_w + btn_gap + cancel_w + btn_gap + save_w;
            let btns_rect = Rect::from_min_size(
                pos2(footer_rect.right() - total_btns_w, footer_rect.top() + 10.0),
                vec2(total_btns_w, 34.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(btns_rect), |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = vec2(btn_gap, 0.0);
                    if styled_button(
                        ui,
                        &default_label,
                        ButtonStyle::Stone,
                        vec2(default_w, 34.0),
                        12.5,
                        None,
                    )
                    .clicked()
                    {
                        self.state.request_reset_defaults();
                    }
                    if styled_button(ui, &cancel_label, ButtonStyle::Stone, vec2(cancel_w, 34.0), 12.5, None).clicked()
                    {
                        self.state.cancel_configure();
                    }
                    if styled_button(
                        ui,
                        &save_label,
                        ButtonStyle::PrimaryGold,
                        vec2(save_w, 34.0),
                        12.5,
                        None,
                    )
                    .clicked()
                        && let Err(err) = self.state.save_configure()
                    {
                        self.state.modal_notice = Some(Notice {
                            text: err,
                            kind: NoticeKind::Error,
                        });
                    }
                });
            });

            if interact_enabled && let Some((kind, anchor)) = dropdown_anchor {
                self.paint_open_dropdown(ui, modal_rect, kind, anchor, dropdown_toggled);
            }
        });
    }

    fn paint_reset_confirm_modal(&mut self, ui: &egui::Ui, rect: Rect) {
        Area::new(ui.make_persistent_id("reset_defaults_confirm_modal"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                ui.painter().rect_filled(rect, 0.0, CONFIRM_BACKDROP);
                let _ = ui.allocate_rect(rect, Sense::click());

                let modal_rect = Rect::from_center_size(rect.center(), vec2(460.0, 174.0));
                ui.painter().rect(
                    modal_rect,
                    CornerRadius::same(6),
                    PANEL_BG,
                    Stroke::new(1.5, GOLD_BORDER),
                    StrokeKind::Inside,
                );

                let inner = modal_rect.shrink2(vec2(22.0, 16.0));
                let title = self.state.catalog.tr("RESTORE DEFAULTS").to_owned();
                let message = match self.state.configure_tab {
                    ConfigureTab::DisplayAudio => self
                        .state
                        .catalog
                        .tr("Reset Display & Audio settings to their default values?")
                        .to_owned(),
                    ConfigureTab::Paragon => self
                        .state
                        .catalog
                        .tr("Reset Paragon settings to their default values?")
                        .to_owned(),
                };
                let esc_cancel = self.state.catalog.tr("Press Esc to cancel").to_owned();
                let cancel_label = self.state.catalog.tr("CANCEL").to_owned();
                let reset_label = self.state.catalog.tr("RESET").to_owned();

                ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                    let header_h = 26.0;
                    let (header_rect, _) = ui.allocate_exact_size(vec2(inner.width(), header_h), Sense::hover());
                    ui.painter().text(
                        pos2(header_rect.left(), header_rect.top() + 1.0),
                        Align2::LEFT_TOP,
                        &title,
                        FontId::proportional(16.0),
                        GOLD_TITLE,
                    );
                    ui.painter().line_segment(
                        [
                            pos2(header_rect.left(), header_rect.bottom() - 1.0),
                            pos2(header_rect.right(), header_rect.bottom() - 1.0),
                        ],
                        Stroke::new(1.0, GOLD_RULE),
                    );

                    ui.add_space(16.0);
                    ui.label(
                        RichText::new(&message)
                            .font(FontId::proportional(13.0))
                            .color(TEXT_PARCHMENT),
                    );

                    let footer_rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 40.0), inner.max);
                    ui.painter().line_segment(
                        [
                            pos2(footer_rect.left(), footer_rect.top() + 0.5),
                            pos2(footer_rect.right(), footer_rect.top() + 0.5),
                        ],
                        Stroke::new(1.0, GOLD_RULE_SUBTLE),
                    );
                    ui.painter().text(
                        pos2(footer_rect.left(), footer_rect.top() + 24.0),
                        Align2::LEFT_CENTER,
                        &esc_cancel,
                        FontId::proportional(11.0),
                        TEXT_MUTED,
                    );

                    let cancel_w = 104.0;
                    let reset_w = 112.0;
                    let gap = 10.0;
                    let btns_rect = Rect::from_min_size(
                        pos2(footer_rect.right() - cancel_w - gap - reset_w, footer_rect.top() + 8.0),
                        vec2(cancel_w + gap + reset_w, 32.0),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(btns_rect), |ui| {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                            if styled_button(ui, &cancel_label, ButtonStyle::Stone, vec2(cancel_w, 32.0), 12.5, None)
                                .clicked()
                            {
                                self.state.cancel_reset_defaults();
                            }
                            if styled_button(
                                ui,
                                &reset_label,
                                ButtonStyle::PrimaryGold,
                                vec2(reset_w, 32.0),
                                12.5,
                                None,
                            )
                            .clicked()
                            {
                                self.state.confirm_reset_defaults();
                            }
                        });
                    });
                });
            });
    }

    fn paint_install_dir_card(&mut self, ui: &mut egui::Ui, width: f32) {
        let card_h = 66.0;
        let (card_rect, _) = ui.allocate_exact_size(vec2(width, card_h), Sense::hover());
        ui.painter().rect(
            card_rect,
            CornerRadius::same(4),
            CARD_BG,
            Stroke::new(1.0, CARD_BORDER),
            StrokeKind::Inside,
        );

        let inner = card_rect.shrink2(vec2(14.0, 8.0));
        let painter = ui.painter();
        painter.text(
            pos2(inner.left(), inner.top() + 6.0),
            Align2::LEFT_CENTER,
            self.state.catalog.tr("GAME INSTALL PATH"),
            FontId::proportional(11.0),
            GOLD_SUBTITLE,
        );

        let status_col = status_color(&self.state.draft_status);
        let summary = self.state.draft_status.summary_in(&self.state.catalog);
        let summary_galley = painter.layout_no_wrap(summary, FontId::proportional(11.0), status_col);
        let badge_x = inner.right() - summary_galley.size().x;
        painter.galley(
            pos2(badge_x, inner.top() + 6.0 - summary_galley.size().y * 0.5),
            summary_galley,
            status_col,
        );
        painter.circle_filled(pos2(badge_x - 11.0, inner.top() + 6.0), 4.0, status_col);

        let browse_w = 108.0;
        let row_y = inner.bottom() - 30.0;
        let path_rect = Rect::from_min_size(pos2(inner.left(), row_y), vec2(inner.width() - browse_w - 10.0, 30.0));
        painter.rect(
            path_rect,
            CornerRadius::same(3),
            PATH_BOX_BG,
            Stroke::new(1.0, PATH_BOX_BORDER),
            StrokeKind::Inside,
        );
        let path_clip = painter.with_clip_rect(path_rect.shrink2(vec2(10.0, 0.0)));
        path_clip.text(
            pos2(path_rect.left() + 10.0, path_rect.center().y),
            Align2::LEFT_CENTER,
            display_install_path(&self.state.draft.paragon.game_dir, 72, &self.state.catalog),
            FontId::monospace(11.5),
            TEXT_PARCHMENT,
        );

        let browse_rect = Rect::from_min_size(pos2(inner.right() - browse_w, row_y), vec2(browse_w, 30.0));
        let browse_label = if self.state.picker.is_some() {
            self.state.catalog.tr("Browsing...").to_owned()
        } else {
            self.state.catalog.tr("Browse...").to_owned()
        };
        ui.scope_builder(UiBuilder::new().max_rect(browse_rect), |ui| {
            if styled_button(
                ui,
                &browse_label,
                ButtonStyle::Stone,
                vec2(browse_w, 30.0),
                12.0,
                Some(GOLD_TITLE),
            )
            .clicked()
            {
                self.state.open_dropdown = None;
                self.state.start_browse();
            }
        });
    }

    /// Paints a vertical stack of titled option sections in one column, returning the total height consumed.
    fn paint_section_column(
        &mut self,
        ui: &mut egui::Ui,
        origin: egui::Pos2,
        width: f32,
        sections: &[SectionSpec],
        dropdown_anchor: &mut Option<(DropdownKind, Rect)>,
        dropdown_toggled: &mut bool,
    ) -> f32 {
        let mut y = origin.y;
        for (idx, section) in sections.iter().enumerate() {
            if idx > 0 {
                y += 10.0;
            }
            let title = self.state.catalog.tr(section.title_key).to_ascii_uppercase();
            let heading_h = 20.0;
            ui.painter().text(
                pos2(origin.x, y + 7.0),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(11.5),
                GOLD_TITLE,
            );
            ui.painter().line_segment(
                [
                    pos2(origin.x, y + heading_h - 2.0),
                    pos2(origin.x + width, y + heading_h - 2.0),
                ],
                Stroke::new(1.0, GOLD_RULE_SUBTLE),
            );
            y += heading_h + 4.0;

            for &setting in section.rows {
                let meta = setting_meta(setting);
                let label = self.state.catalog.tr(meta.label).to_owned();
                let tooltip = self.state.catalog.tr(meta.tooltip).to_owned();

                if let Some(current) = self.state.setting_bool(setting) {
                    let row_h = 24.0;
                    let row_rect = Rect::from_min_size(pos2(origin.x, y), vec2(width, row_h));
                    let resp = ui
                        .scope_builder(UiBuilder::new().id_salt(setting).max_rect(row_rect), |ui| {
                            checkbox_row(ui, &label, current, vec2(width, row_h))
                        })
                        .inner;
                    if resp.clicked() {
                        self.state.open_dropdown = None;
                        self.state.set_setting_bool(setting, !current);
                    }
                    resp.on_hover_text(&tooltip);
                    y += row_h + 2.0;
                } else if let Some(kind) = dropdown_kind(setting) {
                    let row_h = 28.0;
                    let ctrl_w = 202.0;
                    let row_rect = Rect::from_min_size(pos2(origin.x, y), vec2(width, row_h));
                    let label_rect = Rect::from_min_size(pos2(origin.x, y), vec2(width - ctrl_w - 8.0, row_h));
                    paint_option_label(ui, label_rect, setting, &label, &tooltip);

                    let value_text = self.state.setting_value_text(setting);
                    let ctrl_rect = Rect::from_min_size(
                        pos2(row_rect.right() - ctrl_w, row_rect.center().y - 12.0),
                        vec2(ctrl_w, 24.0),
                    );
                    let is_open = self.state.open_dropdown == Some(kind);
                    ui.scope_builder(UiBuilder::new().id_salt(setting).max_rect(ctrl_rect), |ui| {
                        let resp = if kind == DropdownKind::Language {
                            locale_dropdown_trigger(ui, self.state.draft.options.locale, is_open, vec2(ctrl_w, 24.0))
                        } else {
                            dropdown_trigger(ui, &value_text, is_open, vec2(ctrl_w, 24.0))
                        };
                        if resp.clicked() {
                            self.state.open_dropdown = if is_open { None } else { Some(kind) };
                            *dropdown_toggled = true;
                        }
                        if self.state.open_dropdown == Some(kind) {
                            *dropdown_anchor = Some((kind, resp.rect));
                        }
                    });
                    y += row_h + 4.0;
                } else if let Some((current, max_step)) = self.state.slider_range(setting) {
                    let row_h = 25.0;
                    let ctrl_w = 202.0;
                    let row_rect = Rect::from_min_size(pos2(origin.x, y), vec2(width, row_h));
                    let label_rect = Rect::from_min_size(pos2(origin.x, y), vec2(width - ctrl_w - 8.0, row_h));
                    paint_option_label(ui, label_rect, setting, &label, &tooltip);

                    let value_text = self.state.setting_value_text(setting);
                    let ctrl_rect =
                        Rect::from_min_size(pos2(row_rect.right() - ctrl_w, row_rect.top()), vec2(ctrl_w, row_h));
                    let show_ticks = max_step <= FpsLimit::SLIDER_MAX_STEP;
                    let next = ui
                        .scope_builder(UiBuilder::new().id_salt(setting).max_rect(ctrl_rect), |ui| {
                            option_slider(ui, current, max_step, &value_text, show_ticks, vec2(ctrl_w, row_h))
                        })
                        .inner;
                    if let Some(step) = next {
                        self.state.open_dropdown = None;
                        self.state.set_slider_step(setting, step);
                    }
                    y += row_h + 2.0;
                }
            }
        }
        y - origin.y
    }

    fn paint_open_dropdown(
        &mut self,
        ui: &egui::Ui,
        modal_rect: Rect,
        kind: DropdownKind,
        anchor: Rect,
        toggled_this_frame: bool,
    ) {
        let item_h = 26.0;
        let pad = 4.0;
        let max_list_h = 240.0;

        let item_count = match kind {
            DropdownKind::Language => LocaleOption::ALL.len(),
            DropdownKind::Resolution => self.state.resolutions.len(),
        };
        let list_h = ((item_count as f32) * item_h).min(max_list_h);
        let popup_h = list_h + pad * 2.0;
        let popup_w = anchor.width();
        let popup_y = if anchor.bottom() + 2.0 + popup_h <= modal_rect.bottom() - 8.0 {
            anchor.bottom() + 2.0
        } else {
            (anchor.top() - 2.0 - popup_h).max(modal_rect.top() + 8.0)
        };
        let popup_pos = pos2(anchor.left(), popup_y);

        let area_resp = Area::new(ui.make_persistent_id(("launcher_dropdown", kind)))
            .order(Order::Foreground)
            .fixed_pos(popup_pos)
            .show(ui.ctx(), |ui| {
                Frame::NONE
                    .fill(DROPDOWN_BG)
                    .stroke(Stroke::new(1.0, GOLD_BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(pad as i8))
                    .show(ui, |ui| {
                        let inner_w = popup_w - pad * 2.0;
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                        ScrollArea::vertical()
                            .id_salt(("launcher_dropdown_scroll", kind))
                            .max_height(max_list_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| match kind {
                                DropdownKind::Language => {
                                    let current = self.state.draft.options.locale;
                                    let mut chosen = None;
                                    for locale in LocaleOption::ALL {
                                        if locale_dropdown_item(ui, locale, locale == current, vec2(inner_w, item_h))
                                            .clicked()
                                        {
                                            chosen = Some(locale);
                                        }
                                    }
                                    if let Some(locale) = chosen {
                                        self.state.draft.options.locale = locale;
                                        self.state.set_active_catalog(locale);
                                        self.state.open_dropdown = None;
                                    }
                                }
                                DropdownKind::Resolution => {
                                    let current = self.state.draft.options.resolution;
                                    let mut chosen = None;
                                    for &(w, h) in &self.state.resolutions {
                                        let label = format_resolution(w, h);
                                        if dropdown_item(ui, &label, (w, h) == current, vec2(inner_w, item_h)).clicked()
                                        {
                                            chosen = Some((w, h));
                                        }
                                    }
                                    if let Some(res) = chosen {
                                        self.state.draft.options.resolution = res;
                                        self.state.open_dropdown = None;
                                    }
                                }
                            });
                    });
            });

        if !toggled_this_frame
            && self.state.open_dropdown.is_some()
            && ui.ctx().input(|i| i.pointer.any_pressed())
            && let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos())
            && !area_resp.response.rect.contains(pos)
            && !anchor.contains(pos)
        {
            self.state.open_dropdown = None;
        }
    }
}

const fn dropdown_kind(setting: SettingId) -> Option<DropdownKind> {
    match setting {
        SettingId::Language => Some(DropdownKind::Language),
        SettingId::Resolution => Some(DropdownKind::Resolution),
        _ => None,
    }
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }
}

/// Opens an external HTTP(S) URL in the user's default web browser.
fn open_external_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();

    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn paint_title_lockup(ui: &egui::Ui, rect: Rect) {
    let painter = ui.painter();
    let origin = pos2(rect.left() + 32.0, rect.top() + 26.0);
    let title_font = FontId::proportional(26.0);
    painter.text(
        origin + vec2(2.0, 2.0),
        Align2::LEFT_TOP,
        "DRAGON AGE: ORIGINS",
        title_font.clone(),
        TEXT_SHADOW,
    );
    painter.text(origin, Align2::LEFT_TOP, "DRAGON AGE: ORIGINS", title_font, GOLD_TITLE);

    let rule_rect = Rect::from_min_size(origin + vec2(0.0, 34.0), vec2(292.0, 2.0));
    paint_horizontal_gradient(painter, rule_rect, GOLD_ACCENT, GOLD_RULE, GOLD_RULE_TRANSPARENT, 0.65);

    painter.text(
        origin + vec2(0.0, 42.0),
        Align2::LEFT_TOP,
        "P A R A G O N   E N G I N E",
        FontId::proportional(12.0),
        GOLD_SUBTITLE,
    );
}

fn paint_option_label(ui: &egui::Ui, rect: Rect, setting: SettingId, label: &str, tooltip: &str) {
    let resp = ui.interact(rect, ui.scope_id().with(("opt_label", setting)), Sense::hover());
    let text_color = if resp.hovered() { GOLD_TITLE } else { TEXT_PARCHMENT };
    let clipped = ui.painter().with_clip_rect(rect);
    clipped.text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        text_color,
    );
    resp.on_hover_text(tooltip);
}

fn checkbox_row(ui: &mut egui::Ui, label: &str, checked: bool, size: Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let box_side = 15.0;
    let box_rect = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - box_side * 0.5),
        vec2(box_side, box_side),
    );
    let (bg, border) = match (checked, hovered) {
        (true, true) => (CHECK_ACTIVE_BG_HOVER, GOLD_BORDER_HOVER),
        (true, false) => (CHECK_ACTIVE_BG, GOLD_ACCENT),
        (false, true) => (CONTROL_BG_HOVER, GOLD_BORDER_HOVER),
        (false, false) => (CONTROL_BG, CONTROL_BORDER),
    };
    let painter = ui.painter();
    painter.rect(
        box_rect,
        CornerRadius::same(3),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if checked {
        let p0 = pos2(box_rect.left() + 3.5, box_rect.center().y + 0.3);
        let p1 = pos2(box_rect.left() + 6.4, box_rect.bottom() - 3.6);
        let p2 = pos2(box_rect.right() - 3.2, box_rect.top() + 3.6);
        painter.line_segment([p0, p1], Stroke::new(1.8, GOLD_TITLE));
        painter.line_segment([p1, p2], Stroke::new(1.8, GOLD_TITLE));
    }

    let text_rect = Rect::from_min_max(pos2(box_rect.right() + 8.0, rect.top()), rect.max);
    painter.with_clip_rect(text_rect).text(
        pos2(text_rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if hovered { GOLD_TITLE } else { TEXT_PARCHMENT },
    );
    response
}

/// Orzammar-styled discrete slider with optional tick dots and right-aligned value readout.
fn option_slider(
    ui: &mut egui::Ui,
    current: usize,
    max_step: usize,
    value_text: &str,
    show_ticks: bool,
    size: Vec2,
) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let value_w = 72.0;
    let gap = 8.0;
    let track_hit = Rect::from_min_size(rect.min, vec2((rect.width() - value_w - gap).max(60.0), rect.height()));
    let value_rect = Rect::from_min_max(pos2(track_hit.right() + gap, rect.top()), rect.max);

    let resp = ui.interact(track_hit, ui.scope_id().with("slider_track"), Sense::click_and_drag());
    let hovered = resp.hovered();
    let dragging = resp.dragged();
    if dragging {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let thumb_r = 6.0;
    let rail_left = track_hit.left() + thumb_r;
    let rail_right = track_hit.right() - thumb_r;
    let rail_span = (rail_right - rail_left).max(1.0);
    let cy = track_hit.center().y;

    let mut next_step = None;
    if (resp.clicked() || dragging)
        && max_step > 0
        && let Some(pointer) = resp.interact_pointer_pos()
    {
        let t = ((pointer.x - rail_left) / rail_span).clamp(0.0, 1.0);
        let mapped = (t * max_step as f32).round() as usize;
        if mapped != current {
            next_step = Some(mapped);
        }
    }

    let shown_step = next_step.unwrap_or(current);
    let frac = if max_step == 0 {
        0.0
    } else {
        (shown_step.min(max_step) as f32) / (max_step as f32)
    };
    let thumb_x = rail_left + rail_span * frac;

    let rail_h = 5.0;
    let rail_rect = Rect::from_min_max(pos2(rail_left, cy - rail_h * 0.5), pos2(rail_right, cy + rail_h * 0.5));
    let painter = ui.painter();
    painter.rect(
        rail_rect,
        CornerRadius::same(2),
        SLIDER_TRACK_BG,
        Stroke::new(
            1.0,
            if hovered || dragging {
                GOLD_BORDER
            } else {
                CONTROL_BORDER
            },
        ),
        StrokeKind::Inside,
    );

    if thumb_x > rail_left + 1.0 {
        let fill_rect = Rect::from_min_max(
            pos2(rail_left + 1.0, rail_rect.top() + 1.0),
            pos2(thumb_x, rail_rect.bottom() - 1.0),
        );
        painter.rect_filled(
            fill_rect,
            CornerRadius::same(2),
            if hovered || dragging {
                SLIDER_FILL_HOVER
            } else {
                SLIDER_FILL_BG
            },
        );
    }

    if show_ticks && max_step > 0 {
        for i in 0..=max_step {
            let tx = rail_left + rail_span * (i as f32 / max_step as f32);
            painter.circle_filled(pos2(tx, cy), 1.5, SLIDER_TICK);
        }
    }

    let thumb_col = if hovered || dragging {
        SLIDER_THUMB_HOVER
    } else {
        SLIDER_THUMB_BG
    };
    let thumb_stroke = Stroke::new(
        1.2,
        if hovered || dragging {
            GOLD_BORDER_HOVER
        } else {
            PLAY_BG_PRESS
        },
    );
    painter.circle(pos2(thumb_x, cy), thumb_r, thumb_col, thumb_stroke);

    painter.with_clip_rect(value_rect).text(
        pos2(value_rect.right(), cy),
        Align2::RIGHT_CENTER,
        value_text,
        FontId::proportional(11.5),
        if hovered || dragging {
            GOLD_TITLE
        } else {
            TEXT_PARCHMENT
        },
    );

    next_step
}

fn styled_button(
    ui: &mut egui::Ui,
    label: &str,
    style: ButtonStyle,
    size: Vec2,
    font_size: f32,
    text_override: Option<Color32>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let (bg, border, default_text, stroke_w, radius) = style.colors(hovered, pressed);
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(radius),
        bg,
        Stroke::new(stroke_w, border),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(font_size),
        text_override.unwrap_or(default_text),
    );
    response
}

fn dropdown_trigger(ui: &mut egui::Ui, label: &str, is_open: bool, size: Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if pressed {
        CONTROL_BG_PRESS
    } else if hovered || is_open {
        CONTROL_BG_HOVER
    } else {
        CONTROL_BG
    };
    let border = if hovered || is_open || pressed {
        GOLD_BORDER_HOVER
    } else {
        CONTROL_BORDER
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(3),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let text_clip = painter.with_clip_rect(Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top()),
        pos2(rect.right() - 22.0, rect.bottom()),
    ));
    text_clip.text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        if is_open { GOLD_TITLE } else { TEXT_PARCHMENT },
    );
    paint_chevron(painter, pos2(rect.right() - 12.0, rect.center().y), is_open, GOLD_TITLE);
    response
}

fn dropdown_item(ui: &mut egui::Ui, label: &str, selected: bool, size: Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if hovered {
        DROPDOWN_ITEM_HOVER
    } else if selected {
        DROPDOWN_ITEM_SELECTED
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(2), bg);
    }
    painter.text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if selected { GOLD_TITLE } else { TEXT_PARCHMENT },
    );
    response
}

fn paint_chevron(painter: &egui::Painter, center: egui::Pos2, point_up: bool, color: Color32) {
    let hw = 4.0;
    let hh = 2.5;
    let points = if point_up {
        vec![
            pos2(center.x - hw, center.y + hh),
            pos2(center.x, center.y - hh),
            pos2(center.x + hw, center.y + hh),
        ]
    } else {
        vec![
            pos2(center.x - hw, center.y - hh),
            pos2(center.x + hw, center.y - hh),
            pos2(center.x, center.y + hh),
        ]
    };
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

fn locale_dropdown_trigger(ui: &mut egui::Ui, locale: LocaleOption, is_open: bool, size: Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if pressed {
        CONTROL_BG_PRESS
    } else if hovered || is_open {
        CONTROL_BG_HOVER
    } else {
        CONTROL_BG
    };
    let border = if hovered || is_open || pressed {
        GOLD_BORDER_HOVER
    } else {
        CONTROL_BORDER
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(3),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let flag_rect = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(18.0, 12.0));
    paint_locale_flag(painter, flag_rect, locale);
    let text_clip = painter.with_clip_rect(Rect::from_min_max(
        pos2(flag_rect.right() + 6.0, rect.top()),
        pos2(rect.right() - 22.0, rect.bottom()),
    ));
    text_clip.text(
        pos2(flag_rect.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        locale.native_name(),
        FontId::proportional(11.5),
        if is_open { GOLD_TITLE } else { TEXT_PARCHMENT },
    );
    paint_chevron(painter, pos2(rect.right() - 12.0, rect.center().y), is_open, GOLD_TITLE);
    response
}

fn locale_dropdown_item(ui: &mut egui::Ui, locale: LocaleOption, selected: bool, size: Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if hovered {
        DROPDOWN_ITEM_HOVER
    } else if selected {
        DROPDOWN_ITEM_SELECTED
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(2), bg);
    }
    let flag_rect = Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(18.0, 12.0));
    paint_locale_flag(painter, flag_rect, locale);
    painter.text(
        pos2(flag_rect.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        locale.native_name(),
        FontId::proportional(12.0),
        if selected { GOLD_TITLE } else { TEXT_PARCHMENT },
    );
    response
}

/// Paints a crisp miniature color flag for `locale` inside `rect` (egui's default monochrome glyph atlas cannot
/// render regional-indicator color flag ligatures, so vector flags guarantee clear recognition on every OS).
fn paint_locale_flag(painter: &egui::Painter, rect: Rect, locale: LocaleOption) {
    let w = rect.width();
    let h = rect.height();
    let l = rect.left();
    let t = rect.top();
    let r = rect.right();
    let b = rect.bottom();

    let hband = |idx: usize, count: usize, color: Color32| {
        let y0 = t + h * (idx as f32 / count as f32);
        let y1 = t + h * ((idx + 1) as f32 / count as f32);
        painter.rect_filled(Rect::from_min_max(pos2(l, y0), pos2(r, y1)), 0.0, color);
    };
    let vband = |idx: usize, count: usize, color: Color32| {
        let x0 = l + w * (idx as f32 / count as f32);
        let x1 = l + w * ((idx + 1) as f32 / count as f32);
        painter.rect_filled(Rect::from_min_max(pos2(x0, t), pos2(x1, b)), 0.0, color);
    };

    match locale {
        LocaleOption::EnUs => {
            let red = Color32::from_rgb(178, 34, 52);
            let white = Color32::from_rgb(245, 245, 245);
            let navy = Color32::from_rgb(60, 59, 110);
            for i in 0..7 {
                hband(i, 7, if i % 2 == 0 { red } else { white });
            }
            let canton = Rect::from_min_max(pos2(l, t), pos2(l + w * 0.44, t + h * (4.0 / 7.0)));
            painter.rect_filled(canton, 0.0, navy);
            for row in 0..2 {
                for col in 0..3 {
                    let sx = canton.left() + canton.width() * ((col as f32 + 0.5) / 3.0);
                    let sy = canton.top() + canton.height() * ((row as f32 + 0.5) / 2.0);
                    painter.circle_filled(pos2(sx, sy), 0.75, white);
                }
            }
        }
        LocaleOption::FrFr => {
            vband(0, 3, Color32::from_rgb(0, 85, 164));
            vband(1, 3, Color32::from_rgb(245, 245, 245));
            vband(2, 3, Color32::from_rgb(239, 65, 53));
        }
        LocaleOption::DeDe => {
            hband(0, 3, Color32::from_rgb(18, 18, 18));
            hband(1, 3, Color32::from_rgb(221, 0, 0));
            hband(2, 3, Color32::from_rgb(255, 206, 0));
        }
        LocaleOption::ItIt => {
            vband(0, 3, Color32::from_rgb(0, 146, 70));
            vband(1, 3, Color32::from_rgb(245, 245, 245));
            vband(2, 3, Color32::from_rgb(206, 43, 55));
        }
        LocaleOption::EsEs => {
            let red = Color32::from_rgb(170, 21, 27);
            let gold = Color32::from_rgb(241, 191, 0);
            painter.rect_filled(Rect::from_min_max(pos2(l, t), pos2(r, t + h * 0.25)), 0.0, red);
            painter.rect_filled(
                Rect::from_min_max(pos2(l, t + h * 0.25), pos2(r, t + h * 0.75)),
                0.0,
                gold,
            );
            painter.rect_filled(Rect::from_min_max(pos2(l, t + h * 0.75), pos2(r, b)), 0.0, red);
            let crest = Rect::from_center_size(pos2(l + w * 0.30, rect.center().y), vec2(2.6, 3.6));
            painter.rect_filled(crest, 0.5, Color32::from_rgb(160, 32, 32));
        }
        LocaleOption::CsCz => {
            hband(0, 2, Color32::from_rgb(245, 245, 245));
            hband(1, 2, Color32::from_rgb(215, 20, 26));
            painter.add(Shape::convex_polygon(
                vec![pos2(l, t), pos2(l + w * 0.48, rect.center().y), pos2(l, b)],
                Color32::from_rgb(17, 69, 126),
                Stroke::NONE,
            ));
        }
        LocaleOption::HuHu => {
            hband(0, 3, Color32::from_rgb(206, 41, 57));
            hband(1, 3, Color32::from_rgb(245, 245, 245));
            hband(2, 3, Color32::from_rgb(71, 112, 80));
        }
        LocaleOption::PlPl => {
            hband(0, 2, Color32::from_rgb(245, 245, 245));
            hband(1, 2, Color32::from_rgb(220, 20, 60));
        }
        LocaleOption::RuRu => {
            hband(0, 3, Color32::from_rgb(245, 245, 245));
            hband(1, 3, Color32::from_rgb(0, 57, 166));
            hband(2, 3, Color32::from_rgb(213, 43, 30));
        }
    }
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(0.75, rgba(255, 255, 255, 72)),
        StrokeKind::Inside,
    );
}

fn paint_gradient_quad(painter: &egui::Painter, rect: Rect, tl: Color32, tr: Color32, bl: Color32, br: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), tl);
    mesh.colored_vertex(rect.right_top(), tr);
    mesh.colored_vertex(rect.right_bottom(), br);
    mesh.colored_vertex(rect.left_bottom(), bl);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

fn paint_horizontal_gradient(
    painter: &egui::Painter,
    rect: Rect,
    left: Color32,
    mid: Color32,
    right: Color32,
    mid_t: f32,
) {
    let mid_x = rect.left() + rect.width() * mid_t;
    let first = Rect::from_min_max(rect.min, pos2(mid_x, rect.bottom()));
    let second = Rect::from_min_max(pos2(mid_x, rect.top()), rect.max);
    paint_gradient_quad(painter, first, left, mid, left, mid);
    paint_gradient_quad(painter, second, mid, right, mid, right);
}

fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    mid: Color32,
    bottom: Color32,
    mid_t: f32,
) {
    let mid_y = rect.top() + rect.height() * mid_t;
    let first = Rect::from_min_max(rect.min, pos2(rect.right(), mid_y));
    let second = Rect::from_min_max(pos2(rect.left(), mid_y), rect.max);
    paint_gradient_quad(painter, first, top, top, mid, mid);
    paint_gradient_quad(painter, second, mid, mid, bottom, bottom);
}

fn status_color(status: &InstallStatus) -> Color32 {
    if status.is_valid() { BADGE_VALID } else { BADGE_WARN }
}

fn display_install_path(path: &Path, max_chars: usize, catalog: &Catalog) -> String {
    if path.as_os_str().is_empty() {
        return catalog.tr("Not configured").to_owned();
    }
    let text = path.to_string_lossy();
    let count = text.chars().count();
    if count <= max_chars || max_chars < 8 {
        return text.into_owned();
    }
    let keep = max_chars - 3;
    let tail: String = text.chars().skip(count - keep).collect();
    format!("...{tail}")
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn test_state(paths: Option<ConfigPaths>, initial: LauncherConfig, status: InstallStatus) -> LauncherState {
        let catalog = Catalog::load_with_dir(initial.options.locale, None);
        let resolutions = resolution_choices(None, Some(initial.options.resolution));
        LauncherState {
            paths,
            committed: initial.clone(),
            committed_status: status.clone(),
            draft: initial,
            draft_status: status,
            draft_game_dir_edited: false,
            catalog,
            monitor_size: None,
            resolutions,
            configure_open: false,
            configure_tab: ConfigureTab::DisplayAudio,
            confirm_reset_open: false,
            about_open: false,
            main_locale_open: false,
            open_dropdown: None,
            main_notice: None,
            modal_notice: None,
            picker: None,
        }
    }

    #[test]
    fn launcher_resolutions_filter_to_monitor_size_consistently_with_game() {
        let mut initial = LauncherConfig::default();
        initial.options.resolution = (1920, 1080);
        let mut state = test_state(None, initial, InstallStatus::Unset);
        state.set_monitor_size((1920, 1080));
        assert_eq!(state.resolutions, vec![(1280, 720), (1600, 900), (1920, 1080)]);

        state.set_monitor_size((3440, 1440));
        assert_eq!(
            state.resolutions,
            resolution_choices(Some((3440, 1440)), Some((1920, 1080)))
        );
    }

    #[test]
    fn embedded_orzammar_background_decodes_with_expected_dimensions() {
        let image = load_background_image();
        assert_eq!(image.resolution(), [1270, 700]);
        let uv = cover_uv(vec2(1270.0, 700.0), vec2(WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32));
        assert_eq!(uv.top(), 0.0);
        assert_eq!(uv.bottom(), 1.0);
        assert!((uv.left() + uv.right() - 1.0).abs() < 1e-6);
        assert!(uv.left() > 0.0 && uv.right() < 1.0);
    }

    #[test]
    fn launcher_window_matches_spec() {
        let opts = launcher_native_options();
        assert_eq!(opts.viewport.title.as_deref(), Some(WINDOW_TITLE));
        assert_eq!(
            opts.viewport.inner_size,
            Some(vec2(WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32))
        );
        assert_eq!(opts.viewport.resizable, Some(false));
        assert_eq!(opts.viewport.maximize_button, Some(false));
        assert!(opts.centered);
        assert!(opts.viewport.icon.is_some());
    }

    #[test]
    fn tabs_cover_all_twenty_nine_settings_uniquely_with_non_empty_hovertext() {
        let all: Vec<SettingId> = DISPLAY_AUDIO_LEFT_SECTIONS
            .iter()
            .chain(DISPLAY_AUDIO_RIGHT_SECTIONS.iter())
            .chain(PARAGON_LEFT_SECTIONS.iter())
            .chain(PARAGON_RIGHT_SECTIONS.iter())
            .flat_map(|s| s.rows.iter().copied())
            .collect();
        assert_eq!(all.len(), 29);
        let unique: HashSet<SettingId> = all.iter().copied().collect();
        assert_eq!(unique.len(), 29);

        let state = test_state(None, LauncherConfig::default(), InstallStatus::Unset);
        for id in all {
            let meta = setting_meta(id);
            assert!(!meta.label.is_empty(), "{id:?} missing label");
            assert!(!meta.tooltip.is_empty(), "{id:?} missing hovertext");
            let is_bool = state.setting_bool(id).is_some();
            let is_dropdown = dropdown_kind(id).is_some();
            let is_slider = state.slider_range(id).is_some();
            assert_eq!(
                usize::from(is_bool) + usize::from(is_dropdown) + usize::from(is_slider),
                1,
                "{id:?} must map to exactly one control kind"
            );
        }
    }

    #[test]
    fn headless_egui_renders_both_tabs_dropdowns_and_reset_confirm_across_all_locales() {
        let ctx = egui::Context::default();
        let mut app = LauncherApp {
            state: test_state(None, LauncherConfig::default(), InstallStatus::Unset),
            pending_launch: PendingLaunch::default(),
            background: None,
            applied_title_locale: None,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32),
            )),
            ..Default::default()
        };

        for locale in LocaleOption::ALL {
            app.state.select_main_locale(locale);
            app.state.main_locale_open = true;
            let mut main_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
            assert!(!main_out.shapes.is_empty(), "{locale:?} main view");
            main_out.textures_delta.clear();
            app.state.main_locale_open = false;
        }

        app.state.open_about();
        let mut about_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
        assert!(!about_out.shapes.is_empty());
        about_out.textures_delta.clear();
        app.state.close_about();

        app.state.open_configure();
        for tab in [ConfigureTab::DisplayAudio, ConfigureTab::Paragon] {
            app.state.set_configure_tab(tab);
            let mut tab_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
            assert!(!tab_out.shapes.is_empty(), "{tab:?}");
            tab_out.textures_delta.clear();

            // Render with reset confirmation modal open on each tab.
            app.state.request_reset_defaults();
            let mut confirm_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
            assert!(!confirm_out.shapes.is_empty(), "{tab:?} reset confirm");
            confirm_out.textures_delta.clear();
            app.state.cancel_reset_defaults();
        }

        app.state.set_configure_tab(ConfigureTab::DisplayAudio);
        for kind in [DropdownKind::Language, DropdownKind::Resolution] {
            app.state.open_dropdown = Some(kind);
            let mut drop_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
            assert!(!drop_out.shapes.is_empty());
            drop_out.textures_delta.clear();
        }
    }

    #[test]
    fn sliders_and_fps_limit_roundtrip_all_bounds_and_reset_confirm_updates_active_tab_only() {
        let mut state = test_state(None, LauncherConfig::default(), InstallStatus::Unset);
        state.open_configure();

        assert_eq!(state.setting_value_text(SettingId::FpsLimit), "Off");
        let (_, max_fps_step) = state.slider_range(SettingId::FpsLimit).unwrap();
        assert_eq!(max_fps_step, FpsLimit::PRESETS.len() - 1);
        state.set_slider_step(SettingId::FpsLimit, 1);
        assert_eq!(state.setting_value_text(SettingId::FpsLimit), "30 FPS");
        state.set_slider_step(SettingId::FpsLimit, FpsLimit::Limited(60).to_choice());
        assert_eq!(state.setting_value_text(SettingId::FpsLimit), "60 FPS");
        state.set_slider_step(SettingId::FpsLimit, FpsLimit::Limited(72).to_choice());
        assert_eq!(state.setting_value_text(SettingId::FpsLimit), "72 FPS");
        state.set_slider_step(SettingId::FpsLimit, max_fps_step);
        assert_eq!(state.setting_value_text(SettingId::FpsLimit), "120 FPS");

        state.set_slider_step(SettingId::Bloom, 2);
        assert_eq!(state.setting_value_text(SettingId::Bloom), "Highlights");
        state.set_slider_step(SettingId::Bindless, 2);
        assert_eq!(state.setting_value_text(SettingId::Bindless), "Enabled");

        // Reset defaults on Display & Audio resets FPS Limit but keeps Paragon Bloom/Bindless.
        state.set_configure_tab(ConfigureTab::DisplayAudio);
        state.request_reset_defaults();
        assert!(state.confirm_reset_open);
        state.confirm_reset_defaults();
        assert!(!state.confirm_reset_open);
        assert_eq!(state.draft.paragon.fps_limit, FpsLimit::Off);
        assert_eq!(state.draft.paragon.bloom, BloomMode::Highlights);
        assert_eq!(state.draft.paragon.bindless, BindlessMode::Enabled);

        // Reset defaults on Paragon resets Bloom/Bindless.
        state.set_configure_tab(ConfigureTab::Paragon);
        state.request_reset_defaults();
        state.confirm_reset_defaults();
        assert_eq!(state.draft.paragon.bloom, BloomMode::Natural);
        assert_eq!(state.draft.paragon.bindless, BindlessMode::Auto);
    }

    #[test]
    fn locale_selection_updates_catalog_and_persists_game_options_locale() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-locale-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("DragonAge.ini"))).unwrap();

        let mut state = test_state(Some(paths.clone()), LauncherConfig::default(), InstallStatus::Unset);
        assert_eq!(state.catalog.tr("PLAY"), "PLAY");

        state.select_main_locale(LocaleOption::RuRu);
        assert_eq!(state.committed.options.locale, LocaleOption::RuRu);
        assert_eq!(state.catalog.tr("PLAY"), "ИГРАТЬ");
        let saved = std::fs::read_to_string(&paths.options_ini).unwrap();
        assert!(saved.contains("[GameOptions]"));
        assert!(saved.contains("Locale=ru-ru"));
        assert!(!paths.paragon_ini.exists());

        state.open_configure();
        state.draft.options.locale = LocaleOption::PlPl;
        state.set_active_catalog(LocaleOption::PlPl);
        assert_eq!(state.catalog.tr("PLAY"), "GRAJ");
        state.cancel_configure();
        assert_eq!(state.committed.options.locale, LocaleOption::RuRu);
        assert_eq!(state.catalog.tr("PLAY"), "ИГРАТЬ");

        state.open_configure();
        state.draft.options.locale = LocaleOption::CsCz;
        state.set_active_catalog(LocaleOption::CsCz);
        state.save_configure().expect("save locale");
        assert_eq!(state.committed.options.locale, LocaleOption::CsCz);
        assert_eq!(state.catalog.tr("PLAY"), "HRÁT");
        let saved = std::fs::read_to_string(&paths.options_ini).unwrap();
        assert!(saved.contains("Locale=cs-cz"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn configure_cancel_reverts_and_save_persists_draft_changes() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-ui-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("DragonAge.ini"))).unwrap();

        let mut state = test_state(Some(paths.clone()), LauncherConfig::default(), InstallStatus::Unset);

        state.open_configure();
        state.set_setting_bool(SettingId::VSync, true);
        state.set_setting_bool(SettingId::ShowStats, true);
        state.cancel_configure();
        assert!(!state.configure_open);
        assert!(!state.committed.options.vsync);
        assert!(!state.draft.options.vsync);

        state.open_configure();
        state.set_setting_bool(SettingId::VSync, true);
        state.set_slider_step(SettingId::FpsLimit, FpsLimit::Limited(60).to_choice()); // 60 FPS
        state.set_setting_bool(SettingId::ControlledTactics, true);
        state.set_setting_bool(SettingId::Borderless, false);
        state.save_configure().expect("save configure");
        assert!(!state.configure_open);
        assert!(state.committed.options.vsync);
        assert_eq!(state.committed.paragon.fps_limit, FpsLimit::Limited(60));
        assert!(state.committed.paragon.controlled_tactics);
        assert_eq!(
            state.main_notice.as_ref().unwrap().text,
            "Settings saved to DragonAge.ini & paragon.ini"
        );

        let disk_options = std::fs::read_to_string(&paths.options_ini).unwrap();
        let disk_paragon = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(disk_options.contains("UseVSync=1"));
        assert!(disk_paragon.contains("FpsLimit = 60"));
        assert!(disk_paragon.contains("BorderlessFullScreen = false"));
        assert!(disk_paragon.contains("ControlledCharacterTactics = true"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn play_without_edits_does_not_rewrite_options_or_persist_env_game() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-play-noop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_dir = dir.join("cfg");
        let game_dir = dir.join("env-dao-install");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(game_dir.join("packages").join("core")).unwrap();
        let paths = ConfigPaths::resolve(Some(&cfg_dir.join("options.ini"))).unwrap();

        let initial = LauncherConfig::load_from_disk(Some(&paths), Some(&game_dir));
        let status = validate_install(&initial.paragon.game_dir);
        let mut state = test_state(Some(paths.clone()), initial, status);

        let plan = state
            .request_play_with(|dir| {
                Ok(LaunchPlan {
                    binary: std::path::PathBuf::from("paragon"),
                    game_dir: dir.to_path_buf(),
                })
            })
            .expect("valid install produces launch plan");
        assert_eq!(plan.game_dir, game_dir);
        assert!(!paths.options_ini.exists(), "Play must not create options.ini");
        assert!(
            !paths.paragon_ini.exists(),
            "Play must not persist PARAGON_GAME to paragon.ini"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
