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

use paragon_assets::BindlessMode;
use paragon_types::display::{format_resolution, resolution_choices};

use crate::config::{BloomOption, ConfigPaths, DisplayModeOption, LauncherConfig, env_game_dir, env_options_file};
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
const STEPPER_BORDER: Color32 = rgba(166, 94, 68, 120);

const TEXT_PARCHMENT: Color32 = Color32::from_rgb(240, 224, 214);
const TEXT_MUTED: Color32 = Color32::from_rgb(184, 154, 142);
const TEXT_SHADOW: Color32 = rgba(6, 1, 1, 232);

const PLAY_BG: Color32 = rgba(122, 43, 28, 238);
const PLAY_BG_HOVER: Color32 = rgba(158, 59, 38, 245);
const PLAY_BG_PRESS: Color32 = rgba(89, 29, 19, 245);

const STONE_BG: Color32 = rgba(24, 9, 8, 224);
const STONE_BG_HOVER: Color32 = rgba(54, 21, 18, 238);
const STONE_BG_PRESS: Color32 = rgba(15, 5, 5, 244);

const STEPPER_BG: Color32 = rgba(31, 12, 11, 235);
const STEPPER_BG_HOVER: Color32 = rgba(64, 26, 22, 245);
const STEPPER_BG_PRESS: Color32 = rgba(20, 8, 7, 245);
const STEPPER_DISABLED_BG: Color32 = rgba(22, 9, 8, 155);
const STEPPER_DISABLED_BORDER: Color32 = rgba(120, 66, 52, 58);
const TEXT_DISABLED: Color32 = rgba(145, 118, 108, 112);

const TOGGLE_ACTIVE_BG: Color32 = rgba(122, 43, 28, 228);
const TOGGLE_ACTIVE_BG_HOVER: Color32 = rgba(153, 56, 36, 238);

const DROPDOWN_BG: Color32 = rgba(20, 7, 6, 252);
const DROPDOWN_ITEM_HOVER: Color32 = rgba(66, 26, 22, 245);
const DROPDOWN_ITEM_SELECTED: Color32 = rgba(107, 38, 25, 235);

const PANEL_BACKDROP: Color32 = rgba(8, 2, 2, 192);
const PANEL_BG: Color32 = rgba(20, 8, 7, 244);
const CARD_BG: Color32 = rgba(30, 12, 11, 232);
const PATH_BOX_BG: Color32 = rgba(12, 4, 4, 244);
const PATH_BOX_BORDER: Color32 = rgba(166, 94, 68, 96);
const STATUS_BAR_BG: Color32 = rgba(13, 4, 4, 228);
const NOTICE_BOX_BG: Color32 = rgba(18, 6, 6, 234);

const LINK_COLOR: Color32 = Color32::from_rgb(235, 154, 110);
const LINK_COLOR_HOVER: Color32 = Color32::from_rgb(252, 194, 156);

const BADGE_VALID: Color32 = Color32::from_rgb(115, 219, 148);
const BADGE_WARN: Color32 = Color32::from_rgb(242, 184, 71);
const BADGE_ERROR: Color32 = Color32::from_rgb(245, 115, 97);

const DISPLAY_AUDIO_ROWS: [(&str, SettingId); 8] = [
    ("Language", SettingId::Language),
    ("Resolution", SettingId::Resolution),
    ("Display Mode", SettingId::DisplayMode),
    ("V-Sync", SettingId::VSync),
    ("Anti-Aliasing", SettingId::Msaa),
    ("Graphics Detail", SettingId::GraphicsDetail),
    ("Texture Detail", SettingId::TextureDetail),
    ("Sound", SettingId::Sound),
];

const BINDLESS_MODES: [BindlessMode; 3] = [BindlessMode::Disabled, BindlessMode::Auto, BindlessMode::Enabled];

const PARAGON_OPTION_ROWS: [(&str, SettingId); 9] = [
    ("LOD Distance", SettingId::LodDistance),
    ("Upscaling", SettingId::Upscaling),
    ("SMAA Anti-Aliasing", SettingId::Smaa),
    ("Ambient Occlusion", SettingId::Ao),
    ("Bloom", SettingId::Bloom),
    ("Bindless Rendering", SettingId::Bindless),
    ("Controlled Tactics", SettingId::ControlledTactics),
    ("Detailed Stats", SettingId::DetailedStats),
    ("Show Stats", SettingId::ShowStats),
];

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DropdownKind {
    Language,
    Resolution,
    DisplayMode,
    Bloom,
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
        self.modal_notice = None;
        self.about_open = false;
        self.configure_open = true;
        self.refresh_resolutions();
    }

    fn open_about(&mut self) {
        self.main_locale_open = false;
        self.open_dropdown = None;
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

    fn step_setting(&mut self, setting: SettingId, delta: isize) {
        match setting {
            SettingId::Language => {
                let all = LocaleOption::ALL;
                let max = (all.len() - 1) as isize;
                let idx = all.iter().position(|&l| l == self.draft.options.locale).unwrap_or(0) as isize;
                let next = (idx + delta).clamp(0, max) as usize;
                let locale = all[next];
                self.draft.options.locale = locale;
                self.set_active_catalog(locale);
            }
            SettingId::Resolution => {
                if !self.resolutions.is_empty() {
                    let max = (self.resolutions.len() - 1) as isize;
                    let idx = self
                        .resolutions
                        .iter()
                        .position(|&r| r == self.draft.options.resolution)
                        .unwrap_or(0) as isize;
                    let next = (idx + delta).clamp(0, max) as usize;
                    self.draft.options.resolution = self.resolutions[next];
                }
            }
            SettingId::DisplayMode => {
                self.draft.options.display_mode = self.draft.options.display_mode.toggle();
            }
            SettingId::VSync => {
                self.draft.options.vsync = !self.draft.options.vsync;
            }
            SettingId::Msaa => {
                self.draft.options.msaa = self.draft.options.msaa.step(delta);
            }
            SettingId::GraphicsDetail => {
                self.draft.options.graphics_detail = self.draft.options.graphics_detail.step(delta);
            }
            SettingId::TextureDetail => {
                self.draft.options.texture_detail = self.draft.options.texture_detail.step(delta);
            }
            SettingId::Sound => {
                self.draft.options.sound_enabled = !self.draft.options.sound_enabled;
            }
            SettingId::LodDistance => {
                self.draft.paragon.lod_distance = self.draft.paragon.lod_distance.step(delta);
            }
            SettingId::Upscaling => {
                self.draft.paragon.upscaling = self.draft.paragon.upscaling.step(delta);
            }
            SettingId::Smaa => {
                self.draft.paragon.smaa = !self.draft.paragon.smaa;
            }
            SettingId::Ao => {
                self.draft.paragon.ao = self.draft.paragon.ao.step(delta);
            }
            SettingId::Bloom => {
                self.draft.paragon.bloom = self.draft.paragon.bloom.step(delta);
            }
            SettingId::Bindless => {
                self.draft.paragon.bindless =
                    crate::config::step_clamped(&BINDLESS_MODES, self.draft.paragon.bindless, delta);
            }
            SettingId::ControlledTactics => {
                self.draft.paragon.controlled_tactics = !self.draft.paragon.controlled_tactics;
            }
            SettingId::DetailedStats => {
                self.draft.paragon.detailed_stats = !self.draft.paragon.detailed_stats;
            }
            SettingId::ShowStats => {
                self.draft.paragon.show_stats = !self.draft.paragon.show_stats;
            }
        }
    }

    fn can_step_setting(&self, setting: SettingId, delta: isize) -> bool {
        match setting {
            SettingId::Msaa => self.draft.options.msaa.can_step(delta),
            SettingId::GraphicsDetail => self.draft.options.graphics_detail.can_step(delta),
            SettingId::TextureDetail => self.draft.options.texture_detail.can_step(delta),
            SettingId::LodDistance => self.draft.paragon.lod_distance.can_step(delta),
            SettingId::Upscaling => self.draft.paragon.upscaling.can_step(delta),
            SettingId::Ao => self.draft.paragon.ao.can_step(delta),
            SettingId::Bindless => crate::config::can_step_slice(&BINDLESS_MODES, self.draft.paragon.bindless, delta),
            _ => true,
        }
    }

    fn setting_bool(&self, setting: SettingId) -> Option<bool> {
        match setting {
            SettingId::VSync => Some(self.draft.options.vsync),
            SettingId::Sound => Some(self.draft.options.sound_enabled),
            SettingId::Smaa => Some(self.draft.paragon.smaa),
            SettingId::ControlledTactics => Some(self.draft.paragon.controlled_tactics),
            SettingId::DetailedStats => Some(self.draft.paragon.detailed_stats),
            SettingId::ShowStats => Some(self.draft.paragon.show_stats),
            _ => None,
        }
    }

    fn set_setting_bool(&mut self, setting: SettingId, value: bool) {
        match setting {
            SettingId::VSync => self.draft.options.vsync = value,
            SettingId::Sound => self.draft.options.sound_enabled = value,
            SettingId::Smaa => self.draft.paragon.smaa = value,
            SettingId::ControlledTactics => self.draft.paragon.controlled_tactics = value,
            SettingId::DetailedStats => self.draft.paragon.detailed_stats = value,
            SettingId::ShowStats => self.draft.paragon.show_stats = value,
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
            SettingId::DisplayMode => self.catalog.tr(self.draft.options.display_mode.label()).to_owned(),
            SettingId::VSync => self.catalog.tr(on_off(self.draft.options.vsync)).to_owned(),
            SettingId::Msaa => self.catalog.tr(self.draft.options.msaa.label()).to_owned(),
            SettingId::GraphicsDetail => self.catalog.tr(self.draft.options.graphics_detail.label()).to_owned(),
            SettingId::TextureDetail => self.catalog.tr(self.draft.options.texture_detail.label()).to_owned(),
            SettingId::Sound => self.catalog.tr(on_off(self.draft.options.sound_enabled)).to_owned(),
            SettingId::LodDistance => self.catalog.tr(self.draft.paragon.lod_distance.label()).to_owned(),
            SettingId::Upscaling => self.catalog.tr(self.draft.paragon.upscaling.label()).to_owned(),
            SettingId::Smaa => self.catalog.tr(on_off(self.draft.paragon.smaa)).to_owned(),
            SettingId::Ao => self.catalog.tr(self.draft.paragon.ao.label()).to_owned(),
            SettingId::Bloom => self.catalog.tr(self.draft.paragon.bloom.label()).to_owned(),
            SettingId::Bindless => self.catalog.tr(self.draft.paragon.bindless.label()).to_owned(),
            SettingId::ControlledTactics => self
                .catalog
                .tr(on_off(self.draft.paragon.controlled_tactics))
                .to_owned(),
            SettingId::DetailedStats => self.catalog.tr(on_off(self.draft.paragon.detailed_stats)).to_owned(),
            SettingId::ShowStats => self.catalog.tr(on_off(self.draft.paragon.show_stats)).to_owned(),
        }
    }
}

const fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SettingId {
    Language,
    Resolution,
    DisplayMode,
    VSync,
    Msaa,
    GraphicsDetail,
    TextureDetail,
    Sound,
    LodDistance,
    Upscaling,
    Smaa,
    Ao,
    Bloom,
    Bindless,
    ControlledTactics,
    DetailedStats,
    ShowStats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonStyle {
    PrimaryGold,
    Stone,
    Stepper,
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
            (Self::Stepper, true, _) => (STEPPER_BG_PRESS, GOLD_BORDER_HOVER),
            (Self::Stepper, false, true) => (STEPPER_BG_HOVER, GOLD_BORDER_HOVER),
            (Self::Stepper, false, false) => (STEPPER_BG, STEPPER_BORDER),
        };
        let text = match self {
            Self::PrimaryGold => GOLD_TITLE,
            Self::Stone | Self::Stepper => TEXT_PARCHMENT,
        };
        let (stroke_w, radius) = match self {
            Self::PrimaryGold | Self::Stone => (1.5, 4),
            Self::Stepper => (1.0, 3),
        };
        (bg, border, text, stroke_w, radius)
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
            if self.state.configure_open {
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
        // Full-window darkened backdrop (consumes pointer events behind the modal).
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
            // Header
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

            // Footer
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
        // Full-window darkened backdrop (consumes pointer events behind the modal).
        ui.painter().rect_filled(rect, 0.0, PANEL_BACKDROP);
        let _ = ui.allocate_rect(rect, Sense::click());

        let modal_rect = Rect::from_center_size(rect.center(), vec2(820.0, 564.0));
        ui.painter().rect(
            modal_rect,
            CornerRadius::same(6),
            PANEL_BG,
            Stroke::new(1.5, GOLD_BORDER),
            StrokeKind::Inside,
        );

        let inner = modal_rect.shrink2(vec2(24.0, 18.0));
        let configure_title = self.state.catalog.tr("CONFIGURE PARAGON").to_owned();
        let saved_hint = self.state.catalog.tr("Saved to DragonAge.ini & paragon.ini").to_owned();
        let display_audio_title = self.state.catalog.tr("DISPLAY & AUDIO").to_owned();
        let paragon_options_title = self.state.catalog.tr("PARAGON OPTIONS").to_owned();
        let esc_cancel = self.state.catalog.tr("Press Esc to cancel").to_owned();
        let cancel_label = self.state.catalog.tr("CANCEL").to_owned();
        let save_label = self.state.catalog.tr("SAVE").to_owned();
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            // Header
            let header_h = 30.0;
            let (header_rect, _) = ui.allocate_exact_size(vec2(inner.width(), header_h), Sense::hover());
            let painter = ui.painter();
            painter.text(
                pos2(header_rect.left(), header_rect.top() + 2.0),
                Align2::LEFT_TOP,
                &configure_title,
                FontId::proportional(18.0),
                GOLD_TITLE,
            );
            painter.text(
                pos2(header_rect.right(), header_rect.top() + 7.0),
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

            ui.add_space(12.0);
            self.paint_install_dir_card(ui, inner.width());

            ui.add_space(12.0);
            // Two equal-width columns for Display & Audio and Paragon Options.
            let footer_h = 48.0;
            let columns_h = (inner.bottom() - footer_h - 12.0 - ui.cursor().top()).max(260.0);
            let gap = 18.0;
            let col_w = (inner.width() - gap) * 0.5;
            let col_top = ui.cursor().top();
            let left_rect = Rect::from_min_size(pos2(inner.left(), col_top), vec2(col_w, columns_h));
            let right_rect = Rect::from_min_size(pos2(inner.left() + col_w + gap, col_top), vec2(col_w, columns_h));

            let mut dropdown_anchor: Option<(DropdownKind, Rect)> = None;
            let mut dropdown_toggled = false;
            self.paint_settings_column(
                ui,
                left_rect,
                &display_audio_title,
                "DragonAge.ini",
                &DISPLAY_AUDIO_ROWS,
                &mut dropdown_anchor,
                &mut dropdown_toggled,
            );
            self.paint_settings_column(
                ui,
                right_rect,
                &paragon_options_title,
                "paragon.ini",
                &PARAGON_OPTION_ROWS,
                &mut dropdown_anchor,
                &mut dropdown_toggled,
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
                pos2(footer_rect.left(), footer_rect.top() + 28.0),
                Align2::LEFT_CENTER,
                notice_text,
                FontId::proportional(11.5),
                notice_color,
            );

            let btns_rect = Rect::from_min_size(
                pos2(footer_rect.right() - 112.0 - 10.0 - 124.0, footer_rect.top() + 10.0),
                vec2(246.0, 36.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(btns_rect), |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
                    if styled_button(ui, &cancel_label, ButtonStyle::Stone, vec2(112.0, 36.0), 13.0, None).clicked() {
                        self.state.cancel_configure();
                    }
                    if styled_button(ui, &save_label, ButtonStyle::PrimaryGold, vec2(124.0, 36.0), 13.0, None).clicked()
                        && let Err(err) = self.state.save_configure()
                    {
                        self.state.modal_notice = Some(Notice {
                            text: err,
                            kind: NoticeKind::Error,
                        });
                    }
                });
            });

            if let Some((kind, anchor)) = dropdown_anchor {
                self.paint_open_dropdown(ui, modal_rect, kind, anchor, dropdown_toggled);
            }
        });
    }

    fn paint_install_dir_card(&mut self, ui: &mut egui::Ui, width: f32) {
        let card_h = 74.0;
        let (card_rect, _) = ui.allocate_exact_size(vec2(width, card_h), Sense::hover());
        ui.painter().rect(
            card_rect,
            CornerRadius::same(4),
            CARD_BG,
            Stroke::new(1.0, CARD_BORDER),
            StrokeKind::Inside,
        );

        let inner = card_rect.shrink2(vec2(14.0, 10.0));
        let painter = ui.painter();
        painter.text(
            pos2(inner.left(), inner.top() + 6.0),
            Align2::LEFT_CENTER,
            self.state.catalog.tr("GAME INSTALL PATH"),
            FontId::proportional(11.5),
            GOLD_SUBTITLE,
        );

        let status_col = status_color(&self.state.draft_status);
        let summary = self.state.draft_status.summary_in(&self.state.catalog);
        let summary_galley = painter.layout_no_wrap(summary, FontId::proportional(11.5), status_col);
        let badge_x = inner.right() - summary_galley.size().x;
        painter.galley(
            pos2(badge_x, inner.top() + 6.0 - summary_galley.size().y * 0.5),
            summary_galley,
            status_col,
        );
        painter.circle_filled(pos2(badge_x - 11.0, inner.top() + 6.0), 4.0, status_col);

        let browse_w = 108.0;
        let row_y = inner.bottom() - 32.0;
        let path_rect = Rect::from_min_size(pos2(inner.left(), row_y), vec2(inner.width() - browse_w - 10.0, 32.0));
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
            FontId::monospace(12.0),
            TEXT_PARCHMENT,
        );

        let browse_rect = Rect::from_min_size(pos2(inner.right() - browse_w, row_y), vec2(browse_w, 32.0));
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
                vec2(browse_w, 32.0),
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

    #[allow(clippy::too_many_arguments)]
    fn paint_settings_column(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        title: &str,
        file_hint: &str,
        rows: &[(&str, SettingId)],
        dropdown_anchor: &mut Option<(DropdownKind, Rect)>,
        dropdown_toggled: &mut bool,
    ) {
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            CARD_BG,
            Stroke::new(1.0, CARD_BORDER),
            StrokeKind::Inside,
        );
        let inner = rect.shrink2(vec2(14.0, 12.0));
        let painter = ui.painter();
        painter.text(
            pos2(inner.left(), inner.top() + 7.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(12.0),
            GOLD_TITLE,
        );
        painter.text(
            pos2(inner.right(), inner.top() + 7.0),
            Align2::RIGHT_CENTER,
            file_hint,
            FontId::monospace(10.5),
            TEXT_MUTED,
        );
        let sep_y = inner.top() + 21.0;
        painter.line_segment(
            [pos2(inner.left(), sep_y), pos2(inner.right(), sep_y)],
            Stroke::new(1.0, GOLD_RULE_SUBTLE),
        );

        let row_step = 35.0;
        let ctrl_w = 184.0;
        let off_label = self.state.catalog.tr("Off").to_owned();
        let on_label = self.state.catalog.tr("On").to_owned();
        let mut y = sep_y + 8.0;
        for &(label_key, setting) in rows {
            let label = self.state.catalog.tr(label_key);
            let row_rect = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 30.0));
            ui.painter().text(
                pos2(row_rect.left(), row_rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.5),
                TEXT_PARCHMENT,
            );

            let ctrl_rect = Rect::from_min_size(
                pos2(row_rect.right() - ctrl_w, row_rect.center().y - 13.0),
                vec2(ctrl_w, 26.0),
            );
            if setting == SettingId::Bindless {
                ui.interact(row_rect, ui.scope_id().with("bindless_help"), Sense::hover()).on_hover_text(
                    self.state.catalog.tr(
                        "Auto disables bindless rendering on AMD Vulkan GPUs to avoid crashes. Enabled requires GPU support.",
                    ),
                );
            }
            let value_text = self.state.setting_value_text(setting);
            ui.scope_builder(UiBuilder::new().id_salt(setting).max_rect(ctrl_rect), |ui| {
                if let Some(kind) = dropdown_kind(setting) {
                    let is_open = self.state.open_dropdown == Some(kind);
                    let resp = if kind == DropdownKind::Language {
                        locale_dropdown_trigger(ui, self.state.draft.options.locale, is_open, vec2(ctrl_w, 26.0))
                    } else {
                        dropdown_trigger(ui, &value_text, is_open, vec2(ctrl_w, 26.0))
                    };
                    if resp.clicked() {
                        self.state.open_dropdown = if is_open { None } else { Some(kind) };
                        *dropdown_toggled = true;
                    }
                    if self.state.open_dropdown == Some(kind) {
                        *dropdown_anchor = Some((kind, resp.rect));
                    }
                } else if let Some(current) = self.state.setting_bool(setting) {
                    if let Some(next) = segmented_toggle(ui, current, &off_label, &on_label, vec2(ctrl_w, 26.0)) {
                        self.state.set_setting_bool(setting, next);
                    }
                } else {
                    let can_dec = self.state.can_step_setting(setting, -1);
                    let can_inc = self.state.can_step_setting(setting, 1);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                        if stepper_arrow_button(ui, "<", can_dec, vec2(26.0, 26.0)).clicked() {
                            self.state.step_setting(setting, -1);
                        }
                        stepper_value_box(ui, &value_text, vec2(ctrl_w - 60.0, 26.0));
                        if stepper_arrow_button(ui, ">", can_inc, vec2(26.0, 26.0)).clicked() {
                            self.state.step_setting(setting, 1);
                        }
                    });
                }
            });
            y += row_step;
        }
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
            DropdownKind::DisplayMode => DisplayModeOption::ALL.len(),
            DropdownKind::Bloom => BloomOption::ALL.len(),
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
                                DropdownKind::DisplayMode => {
                                    let current = self.state.draft.options.display_mode;
                                    for mode in DisplayModeOption::ALL {
                                        let label = self.state.catalog.tr(mode.label()).to_owned();
                                        if dropdown_item(ui, &label, mode == current, vec2(inner_w, item_h)).clicked() {
                                            self.state.draft.options.display_mode = mode;
                                            self.state.open_dropdown = None;
                                        }
                                    }
                                }
                                DropdownKind::Bloom => {
                                    let current = self.state.draft.paragon.bloom;
                                    for bloom in BloomOption::ALL {
                                        let label = self.state.catalog.tr(bloom.label()).to_owned();
                                        if dropdown_item(ui, &label, bloom == current, vec2(inner_w, item_h)).clicked()
                                        {
                                            self.state.draft.paragon.bloom = bloom;
                                            self.state.open_dropdown = None;
                                        }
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
        SettingId::DisplayMode => Some(DropdownKind::DisplayMode),
        SettingId::Bloom => Some(DropdownKind::Bloom),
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
        STEPPER_BG_PRESS
    } else if hovered || is_open {
        STEPPER_BG_HOVER
    } else {
        STEPPER_BG
    };
    let border = if hovered || is_open || pressed {
        GOLD_BORDER_HOVER
    } else {
        STEPPER_BORDER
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
        FontId::proportional(12.0),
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
        STEPPER_BG_PRESS
    } else if hovered || is_open {
        STEPPER_BG_HOVER
    } else {
        STEPPER_BG
    };
    let border = if hovered || is_open || pressed {
        GOLD_BORDER_HOVER
    } else {
        STEPPER_BORDER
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
        FontId::proportional(12.0),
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

fn segmented_toggle(ui: &mut egui::Ui, value: bool, off_label: &str, on_label: &str, size: Vec2) -> Option<bool> {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let half_w = (rect.width() - 4.0) * 0.5;
    let off_rect = Rect::from_min_size(rect.min, vec2(half_w, rect.height()));
    let on_rect = Rect::from_min_size(
        pos2(rect.left() + half_w + 4.0, rect.top()),
        vec2(half_w, rect.height()),
    );

    let mut result = None;
    for (seg_rect, label, target_val) in [(off_rect, off_label, false), (on_rect, on_label, true)] {
        let resp = ui.interact(seg_rect, ui.scope_id().with(target_val), Sense::click());
        let active = value == target_val;
        let hovered = resp.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let (bg, border, text_col) = match (active, hovered) {
            (true, true) => (TOGGLE_ACTIVE_BG_HOVER, GOLD_BORDER_HOVER, GOLD_TITLE),
            (true, false) => (TOGGLE_ACTIVE_BG, GOLD_ACCENT, GOLD_TITLE),
            (false, true) => (STEPPER_BG_HOVER, GOLD_BORDER_HOVER, TEXT_PARCHMENT),
            (false, false) => (STEPPER_BG, STEPPER_BORDER, TEXT_MUTED),
        };
        let painter = ui.painter();
        painter.rect(
            seg_rect,
            CornerRadius::same(3),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        painter.text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.0),
            text_col,
        );
        if resp.clicked() && !active {
            result = Some(target_val);
        }
    }
    result
}

fn stepper_arrow_button(ui: &mut egui::Ui, label: &str, enabled: bool, size: Vec2) -> egui::Response {
    if !enabled {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(3),
            STEPPER_DISABLED_BG,
            Stroke::new(1.0, STEPPER_DISABLED_BORDER),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.0),
            TEXT_DISABLED,
        );
        return response;
    }
    styled_button(ui, label, ButtonStyle::Stepper, size, 12.0, Some(GOLD_TITLE))
}

fn stepper_value_box(ui: &mut egui::Ui, label: &str, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(3),
        STEPPER_BG,
        Stroke::new(1.0, STEPPER_BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        TEXT_PARCHMENT,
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
        // Explicit icon is set so eframe never replaces it with the built-in egui logo.
        assert!(opts.viewport.icon.is_some());
    }

    #[test]
    fn settings_columns_cover_all_seventeen_settings_uniquely() {
        let all: Vec<SettingId> = DISPLAY_AUDIO_ROWS
            .iter()
            .chain(PARAGON_OPTION_ROWS.iter())
            .map(|&(_, id)| id)
            .collect();
        assert_eq!(all.len(), 17);
        let unique: HashSet<SettingId> = all.into_iter().collect();
        assert_eq!(unique.len(), 17);
    }

    #[test]
    fn headless_egui_renders_main_and_configure_views_across_all_locales() {
        let ctx = egui::Context::default();
        let mut app = LauncherApp {
            state: test_state(None, LauncherConfig::default(), InstallStatus::Unset),
            pending_launch: PendingLaunch::default(),
            background: None,
            applied_title_locale: None,
        };
        let mut raw = egui::RawInput {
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
        assert!(app.state.about_open);
        assert!(!app.state.configure_open);
        let mut about_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
        assert!(!about_out.shapes.is_empty());
        about_out.textures_delta.clear();
        app.state.close_about();
        assert!(!app.state.about_open);

        app.state.open_configure();
        raw.screen_rect = Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32),
        ));
        let mut modal_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
        assert!(!modal_out.shapes.is_empty());
        modal_out.textures_delta.clear();

        // Also render with each dropdown open so popup areas & scroll layouts are exercised.
        for kind in [
            DropdownKind::Language,
            DropdownKind::Resolution,
            DropdownKind::DisplayMode,
            DropdownKind::Bloom,
        ] {
            app.state.open_dropdown = Some(kind);
            let mut drop_out = ctx.run_ui(raw.clone(), |ui| app.render(ui));
            assert!(!drop_out.shapes.is_empty());
            drop_out.textures_delta.clear();
        }
    }

    #[test]
    fn locale_selection_updates_catalog_and_persists_game_options_locale() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-locale-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("DragonAge.ini"))).unwrap();

        let mut state = test_state(Some(paths.clone()), LauncherConfig::default(), InstallStatus::Unset);
        assert_eq!(state.catalog.tr("PLAY"), "PLAY");

        // Main screen locale selection switches launcher UI to Russian and persists `[GameOptions] Locale=ru-ru`.
        state.select_main_locale(LocaleOption::RuRu);
        assert_eq!(state.committed.options.locale, LocaleOption::RuRu);
        assert_eq!(state.catalog.tr("PLAY"), "ИГРАТЬ");
        let saved = std::fs::read_to_string(&paths.options_ini).unwrap();
        assert!(saved.contains("[GameOptions]"));
        assert!(saved.contains("Locale=ru-ru"));
        assert!(!paths.paragon_ini.exists());

        // Previewing another locale in Configure and clicking Cancel reverts both draft and catalog.
        state.open_configure();
        state.draft.options.locale = LocaleOption::PlPl;
        state.set_active_catalog(LocaleOption::PlPl);
        assert_eq!(state.catalog.tr("PLAY"), "GRAJ");
        state.cancel_configure();
        assert_eq!(state.committed.options.locale, LocaleOption::RuRu);
        assert_eq!(state.catalog.tr("PLAY"), "ИГРАТЬ");

        // Changing locale in Configure and saving persists the new locale.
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
    fn stepper_settings_clamp_at_bounds_without_rollaround() {
        let mut state = test_state(None, LauncherConfig::default(), InstallStatus::Unset);
        state.open_configure();

        let bindless = SettingId::Bindless;
        assert_eq!(state.setting_value_text(bindless), "Auto");
        state.step_setting(bindless, 1);
        assert_eq!(state.setting_value_text(bindless), "Enabled");
        assert!(!state.can_step_setting(bindless, 1));
        state.step_setting(bindless, -1);
        state.step_setting(bindless, -1);
        assert_eq!(state.setting_value_text(bindless), "Disabled");
        assert!(!state.can_step_setting(bindless, -1));

        // MSAA starts at Off; stepping down stays at Off, stepping past max stays at max.
        assert!(!state.can_step_setting(SettingId::Msaa, -1));
        state.step_setting(SettingId::Msaa, -1);
        assert_eq!(state.setting_value_text(SettingId::Msaa), "Off");
        for _ in 0..10 {
            state.step_setting(SettingId::Msaa, 1);
        }
        assert!(!state.can_step_setting(SettingId::Msaa, 1));
        assert!(state.can_step_setting(SettingId::Msaa, -1));
        let max_label = state.setting_value_text(SettingId::Msaa);
        state.step_setting(SettingId::Msaa, 1);
        assert_eq!(state.setting_value_text(SettingId::Msaa), max_label);

        // Upscaling clamps from Off through 2x without rollaround.
        assert!(!state.can_step_setting(SettingId::Upscaling, -1));
        assert_eq!(state.setting_value_text(SettingId::Upscaling), "Off");
        state.step_setting(SettingId::Upscaling, 1);
        assert_eq!(state.setting_value_text(SettingId::Upscaling), "1x");
        state.step_setting(SettingId::Upscaling, 1);
        assert_eq!(state.setting_value_text(SettingId::Upscaling), "1.5x");
        state.step_setting(SettingId::Upscaling, 1);
        assert_eq!(state.setting_value_text(SettingId::Upscaling), "2x");
        assert!(!state.can_step_setting(SettingId::Upscaling, 1));
        state.step_setting(SettingId::Upscaling, 1);
        assert_eq!(state.setting_value_text(SettingId::Upscaling), "2x");

        // Resolution includes 4K 16:10 and ultrawide presets formatted with their aspect ratios.
        state.draft.options.resolution = (3840, 2400);
        assert_eq!(state.setting_value_text(SettingId::Resolution), "3840 x 2400 (16:10)");
        state.draft.options.resolution = (5120, 1440);
        assert_eq!(state.setting_value_text(SettingId::Resolution), "5120 x 1440 (32:9)");
    }

    #[test]
    fn configure_cancel_reverts_and_save_persists_draft_changes() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-ui-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("DragonAge.ini"))).unwrap();

        let mut state = test_state(Some(paths.clone()), LauncherConfig::default(), InstallStatus::Unset);

        // Open Configure, tweak settings, then Cancel -> draft reverts to committed.
        state.open_configure();
        assert!(state.configure_open);
        state.step_setting(SettingId::VSync, 1);
        state.step_setting(SettingId::ShowStats, 1);
        assert!(state.draft.options.vsync);
        assert!(state.draft.paragon.show_stats);
        state.cancel_configure();
        assert!(!state.configure_open);
        assert!(!state.committed.options.vsync);
        assert!(!state.draft.options.vsync);

        // Open Configure, tweak settings, then Save -> persists to disk and updates committed.
        state.open_configure();
        state.step_setting(SettingId::VSync, 1);
        state.step_setting(SettingId::LodDistance, 1);
        state.step_setting(SettingId::ControlledTactics, 1);
        state.save_configure().expect("save configure");
        assert!(!state.configure_open);
        assert!(state.committed.options.vsync);
        assert!(state.committed.paragon.controlled_tactics);
        assert_eq!(
            state.main_notice.as_ref().unwrap().text,
            "Settings saved to DragonAge.ini & paragon.ini"
        );

        let disk_options = std::fs::read_to_string(&paths.options_ini).unwrap();
        let disk_paragon = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(disk_options.contains("UseVSync=1"));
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

        // Load with a one-off PARAGON_GAME override and no existing options.ini / paragon.ini.
        let initial = LauncherConfig::load_from_disk(Some(&paths), Some(&game_dir));
        assert_eq!(initial.paragon.game_dir, game_dir);
        let status = validate_install(&initial.paragon.game_dir);
        assert!(status.is_valid());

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

        // Pre-existing minimal files must also remain untouched across Play.
        let existing_options = "[GameOptions]\nDifficultyLevel=2\n";
        let existing_paragon = "[UI]\nui_scale = Large (115%)\n";
        std::fs::write(&paths.options_ini, existing_options).unwrap();
        std::fs::write(&paths.paragon_ini, existing_paragon).unwrap();

        let plan2 = state
            .request_play_with(|dir| {
                Ok(LaunchPlan {
                    binary: std::path::PathBuf::from("paragon"),
                    game_dir: dir.to_path_buf(),
                })
            })
            .expect("valid install produces launch plan");
        assert_eq!(plan2.game_dir, game_dir);
        assert_eq!(std::fs::read_to_string(&paths.options_ini).unwrap(), existing_options);
        assert_eq!(std::fs::read_to_string(&paths.paragon_ini).unwrap(), existing_paragon);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn configure_save_preserves_unedited_files_and_persists_explicit_game_dir_only() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-selective-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_dir = dir.join("cfg");
        let env_game = dir.join("env-dao");
        let picked_game = dir.join("picked-dao");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(env_game.join("packages").join("core")).unwrap();
        std::fs::create_dir_all(picked_game.join("packages").join("core")).unwrap();
        let paths = ConfigPaths::resolve(Some(&cfg_dir.join("options.ini"))).unwrap();

        let initial = LauncherConfig::load_from_disk(Some(&paths), Some(&env_game));
        let status = validate_install(&initial.paragon.game_dir);
        let mut state = test_state(Some(paths.clone()), initial, status);

        // Toggling only ShowStats in Configure does not touch options.ini or persist PARAGON_GAME.
        state.open_configure();
        state.step_setting(SettingId::ShowStats, 1);
        state.save_configure().unwrap();
        assert!(!paths.options_ini.exists());
        let paragon_text = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(paragon_text.contains("ShowStats = true"));
        assert!(!paragon_text.contains("GameDir"));

        // Explicitly picking a folder in Configure persists GameDir to paragon.ini.
        state.open_configure();
        state.draft.paragon.game_dir = picked_game.clone();
        state.draft_game_dir_edited = true;
        state.save_configure().unwrap();
        let paragon_text = std::fs::read_to_string(&paths.paragon_ini).unwrap();
        assert!(paragon_text.contains(&format!("GameDir = {}", picked_game.display())));
        assert!(!paths.options_ini.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
