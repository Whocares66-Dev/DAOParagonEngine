//! Bevy 0.20 UI for the Dragon Age: Origins — Paragon Launcher.

use std::path::Path;
use std::sync::{Arc, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::picking::Pickable;
use bevy::picking::events::{PointerClick, PointerOut, PointerOver, PointerPress, PointerRelease};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource};
use bevy::ui::{BackgroundGradient, ColorStop, LinearGradient};
use bevy::window::{EnabledButtons, Monitor, MonitorSelection, PresentMode, PrimaryMonitor, WindowPosition};

use crate::config::{ConfigPaths, LauncherConfig, build_resolution_list, env_game_dir, env_options_file};
use crate::folder_picker::{FolderPickerHandle, spawn_folder_picker};
use crate::install::{InstallStatus, LaunchPlan, prepare_launch, validate_install};

/// Shared slot populated when the user clicks Play so `lib::run` can hand off to `paragon` after the window closes.
#[derive(Resource, Clone, Default)]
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

/// Launcher window width in logical pixels (matches the 765×538 Orzammar concept art aspect ratio).
pub const WINDOW_WIDTH: u32 = 880;
/// Launcher window height in logical pixels.
pub const WINDOW_HEIGHT: u32 = 620;
/// Launcher window title.
pub const WINDOW_TITLE: &str = "Dragon Age: Origins — Paragon Launcher";

const BACKGROUND_PNG: &[u8] = include_bytes!("../assets/orzammar_concept.png");

// Dragon Age / Orzammar dark-stone & antique-gold palette.
const GOLD_TITLE: Color = Color::srgb(0.93, 0.82, 0.55);
const GOLD_SUBTITLE: Color = Color::srgb(0.78, 0.66, 0.44);
const GOLD_ACCENT: Color = Color::srgba(0.84, 0.68, 0.37, 0.85);
const GOLD_BORDER: Color = Color::srgba(0.75, 0.60, 0.33, 0.72);
const GOLD_BORDER_HOVER: Color = Color::srgba(0.96, 0.82, 0.48, 0.96);
const GOLD_RULE: Color = Color::srgba(0.82, 0.67, 0.36, 0.52);

const TEXT_PARCHMENT: Color = Color::srgb(0.92, 0.88, 0.79);
const TEXT_MUTED: Color = Color::srgb(0.70, 0.65, 0.57);
const TEXT_SHADOW: Color = Color::srgba(0.02, 0.015, 0.01, 0.88);

const PLAY_BG: Color = Color::srgba(0.42, 0.27, 0.09, 0.92);
const PLAY_BG_HOVER: Color = Color::srgba(0.56, 0.37, 0.13, 0.96);
const PLAY_BG_PRESS: Color = Color::srgba(0.30, 0.19, 0.06, 0.96);

const STONE_BG: Color = Color::srgba(0.075, 0.062, 0.052, 0.86);
const STONE_BG_HOVER: Color = Color::srgba(0.155, 0.125, 0.095, 0.92);
const STONE_BG_PRESS: Color = Color::srgba(0.045, 0.038, 0.032, 0.95);

const STEPPER_BG: Color = Color::srgba(0.11, 0.092, 0.076, 0.92);
const STEPPER_BG_HOVER: Color = Color::srgba(0.21, 0.17, 0.125, 0.96);
const STEPPER_BG_PRESS: Color = Color::srgba(0.07, 0.058, 0.048, 0.96);

const PANEL_BACKDROP: Color = Color::srgba(0.02, 0.016, 0.013, 0.72);
const PANEL_BG: Color = Color::srgba(0.062, 0.052, 0.044, 0.95);
const CARD_BG: Color = Color::srgba(0.095, 0.080, 0.068, 0.90);
const STATUS_BAR_BG: Color = Color::srgba(0.045, 0.038, 0.032, 0.88);

const BADGE_VALID: Color = Color::srgb(0.45, 0.86, 0.58);
const BADGE_WARN: Color = Color::srgb(0.95, 0.72, 0.28);
const BADGE_ERROR: Color = Color::srgb(0.96, 0.45, 0.38);

/// Builds the launcher's centered, non-fullscreen Bevy `Window` configuration.
pub fn launcher_window() -> Window {
    Window {
        title: WINDOW_TITLE.to_owned(),
        resolution: UVec2::new(WINDOW_WIDTH, WINDOW_HEIGHT).into(),
        present_mode: PresentMode::Fifo,
        resizable: false,
        enabled_buttons: EnabledButtons {
            maximize: false,
            ..default()
        },
        position: WindowPosition::Centered(MonitorSelection::Primary),
        ..default()
    }
}

/// Registers launcher state, startup scene construction, and interactive systems.
pub struct LauncherUiPlugin;

impl Plugin for LauncherUiPlugin {
    fn build(&self, app: &mut App) {
        let paths = ConfigPaths::resolve(env_options_file().as_deref());
        let env_game = env_game_dir();
        let initial = LauncherConfig::load_from_disk(paths.as_ref(), env_game.as_deref());
        let status = validate_install(&initial.paragon.game_dir);
        let resolutions = build_resolution_list(&[], None, Some(initial.options.resolution));

        app.insert_resource(ClearColor(Color::srgb(0.03, 0.025, 0.02)))
            .insert_resource(LauncherState {
                paths,
                committed: initial.clone(),
                committed_status: status.clone(),
                draft: initial,
                draft_status: status,
                draft_game_dir_edited: false,
                resolutions,
                monitor_queried: false,
                configure_open: false,
                main_notice: None,
                modal_notice: None,
                picker: None,
                dirty: true,
            })
            .add_systems(Startup, setup_ui)
            .add_observer(on_button_over)
            .add_observer(on_button_out)
            .add_observer(on_button_press)
            .add_observer(on_button_release)
            .add_observer(on_button_click)
            .add_systems(
                Update,
                (
                    sync_monitor_resolutions,
                    poll_folder_picker,
                    handle_keyboard,
                    refresh_ui,
                )
                    .chain(),
            );
    }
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
    fn color(self) -> Color {
        match self {
            Self::Info => BADGE_VALID,
            Self::Warning => BADGE_WARN,
            Self::Error => BADGE_ERROR,
        }
    }
}

#[derive(Resource)]
struct LauncherState {
    paths: Option<ConfigPaths>,
    committed: LauncherConfig,
    committed_status: InstallStatus,
    draft: LauncherConfig,
    draft_status: InstallStatus,
    draft_game_dir_edited: bool,
    resolutions: Vec<(u32, u32)>,
    monitor_queried: bool,
    configure_open: bool,
    main_notice: Option<Notice>,
    modal_notice: Option<Notice>,
    picker: Option<FolderPickerHandle>,
    dirty: bool,
}

impl LauncherState {
    fn open_configure(&mut self) {
        self.draft = self.committed.clone();
        self.draft_status = validate_install(&self.draft.paragon.game_dir);
        self.draft_game_dir_edited = false;
        self.modal_notice = None;
        self.configure_open = true;
        self.dirty = true;
    }

    fn cancel_configure(&mut self) {
        self.draft = self.committed.clone();
        self.draft_status = self.committed_status.clone();
        self.draft_game_dir_edited = false;
        self.modal_notice = None;
        self.configure_open = false;
        self.dirty = true;
    }

    fn save_configure(&mut self) -> Result<(), String> {
        let Some(paths) = self.paths.as_ref() else {
            return Err("Could not determine Paragon settings directory.".to_owned());
        };
        let (saved_options, saved_paragon) = self
            .draft
            .save_changes_to_disk(&self.committed, self.draft_game_dir_edited, paths)
            .map_err(|err| format!("Failed to save settings: {err}"))?;
        self.committed = self.draft.clone();
        self.committed_status = validate_install(&self.committed.paragon.game_dir);
        self.draft_status = self.committed_status.clone();
        self.draft_game_dir_edited = false;
        self.configure_open = false;
        self.modal_notice = None;
        self.main_notice = match (saved_options, saved_paragon) {
            (true, true) => Some(Notice {
                text: "Settings saved to options.ini & paragon.ini".to_owned(),
                kind: NoticeKind::Info,
            }),
            (true, false) => Some(Notice {
                text: "Settings saved to options.ini".to_owned(),
                kind: NoticeKind::Info,
            }),
            (false, true) => Some(Notice {
                text: "Settings saved to paragon.ini".to_owned(),
                kind: NoticeKind::Info,
            }),
            (false, false) => None,
        };
        self.dirty = true;
        Ok(())
    }

    /// Validates the committed install folder and prepares a launch plan without rewriting
    /// `options.ini` or `paragon.ini` (Configure -> Save already persists user-edited settings).
    fn request_play_with(&mut self, prepare: impl FnOnce(&Path) -> Result<LaunchPlan, String>) -> Option<LaunchPlan> {
        self.committed_status = validate_install(&self.committed.paragon.game_dir);
        if !self.committed_status.is_valid() {
            self.main_notice = Some(Notice {
                text: "Select a valid Dragon Age: Origins install folder in Configure first.".to_owned(),
                kind: NoticeKind::Warning,
            });
            self.dirty = true;
            return None;
        }
        match prepare(&self.committed.paragon.game_dir) {
            Ok(plan) => Some(plan),
            Err(err) => {
                self.main_notice = Some(Notice {
                    text: err,
                    kind: NoticeKind::Error,
                });
                self.dirty = true;
                None
            }
        }
    }

    fn step_setting(&mut self, setting: SettingId, delta: isize) {
        match setting {
            SettingId::Resolution => {
                if !self.resolutions.is_empty() {
                    let len = self.resolutions.len() as isize;
                    let idx = self
                        .resolutions
                        .iter()
                        .position(|&r| r == self.draft.options.resolution)
                        .unwrap_or(0) as isize;
                    let next = (idx + delta).rem_euclid(len) as usize;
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
                self.draft.options.msaa = self.draft.options.msaa.cycle(delta);
            }
            SettingId::GraphicsDetail => {
                self.draft.options.graphics_detail = self.draft.options.graphics_detail.cycle(delta);
            }
            SettingId::TextureDetail => {
                self.draft.options.texture_detail = self.draft.options.texture_detail.cycle(delta);
            }
            SettingId::Sound => {
                self.draft.options.sound_enabled = !self.draft.options.sound_enabled;
            }
            SettingId::LodDistance => {
                self.draft.paragon.lod_distance = self.draft.paragon.lod_distance.cycle(delta);
            }
            SettingId::Smaa => {
                self.draft.paragon.smaa = !self.draft.paragon.smaa;
            }
            SettingId::Ao => {
                self.draft.paragon.ao = self.draft.paragon.ao.cycle(delta);
            }
            SettingId::Bloom => {
                self.draft.paragon.bloom = self.draft.paragon.bloom.cycle(delta);
            }
            SettingId::ControlledTactics => {
                self.draft.paragon.controlled_tactics = !self.draft.paragon.controlled_tactics;
            }
            SettingId::ShowStats => {
                self.draft.paragon.show_stats = !self.draft.paragon.show_stats;
            }
        }
        self.dirty = true;
    }

    fn setting_value_text(&self, setting: SettingId) -> String {
        match setting {
            SettingId::Resolution => {
                let (w, h) = self.draft.options.resolution;
                format!("{w} x {h}")
            }
            SettingId::DisplayMode => self.draft.options.display_mode.label().to_owned(),
            SettingId::VSync => on_off(self.draft.options.vsync).to_owned(),
            SettingId::Msaa => self.draft.options.msaa.label().to_owned(),
            SettingId::GraphicsDetail => self.draft.options.graphics_detail.label().to_owned(),
            SettingId::TextureDetail => self.draft.options.texture_detail.label().to_owned(),
            SettingId::Sound => on_off(self.draft.options.sound_enabled).to_owned(),
            SettingId::LodDistance => self.draft.paragon.lod_distance.label().to_owned(),
            SettingId::Smaa => on_off(self.draft.paragon.smaa).to_owned(),
            SettingId::Ao => self.draft.paragon.ao.label().to_owned(),
            SettingId::Bloom => self.draft.paragon.bloom.label().to_owned(),
            SettingId::ControlledTactics => on_off(self.draft.paragon.controlled_tactics).to_owned(),
            SettingId::ShowStats => on_off(self.draft.paragon.show_stats).to_owned(),
        }
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingId {
    Resolution,
    DisplayMode,
    VSync,
    Msaa,
    GraphicsDetail,
    TextureDetail,
    Sound,
    LodDistance,
    Smaa,
    Ao,
    Bloom,
    ControlledTactics,
    ShowStats,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonAction {
    Play,
    OpenConfigure,
    Quit,
    BrowseInstall,
    SaveConfigure,
    CancelConfigure,
    StepSetting(SettingId, isize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonVisualState {
    Idle,
    Hovered,
    Pressed,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonStyle {
    PrimaryGold,
    Stone,
    Stepper,
}

impl ButtonStyle {
    fn colors(self, state: ButtonVisualState) -> (Color, Color) {
        match (self, state) {
            (Self::PrimaryGold, ButtonVisualState::Pressed) => (PLAY_BG_PRESS, GOLD_BORDER_HOVER),
            (Self::PrimaryGold, ButtonVisualState::Hovered) => (PLAY_BG_HOVER, GOLD_BORDER_HOVER),
            (Self::PrimaryGold, ButtonVisualState::Idle) => (PLAY_BG, GOLD_ACCENT),
            (Self::Stone, ButtonVisualState::Pressed) => (STONE_BG_PRESS, GOLD_BORDER_HOVER),
            (Self::Stone, ButtonVisualState::Hovered) => (STONE_BG_HOVER, GOLD_BORDER_HOVER),
            (Self::Stone, ButtonVisualState::Idle) => (STONE_BG, GOLD_BORDER),
            (Self::Stepper, ButtonVisualState::Pressed) => (STEPPER_BG_PRESS, GOLD_BORDER_HOVER),
            (Self::Stepper, ButtonVisualState::Hovered) => (STEPPER_BG_HOVER, GOLD_BORDER_HOVER),
            (Self::Stepper, ButtonVisualState::Idle) => (STEPPER_BG, Color::srgba(0.66, 0.54, 0.32, 0.45)),
        }
    }
}

#[derive(Component)]
struct MainActionColumn;

#[derive(Component)]
struct MainStatusPathText;

#[derive(Component)]
struct MainStatusDot;

#[derive(Component)]
struct MainStatusBadgeText;

#[derive(Component)]
struct MainNoticeBox;

#[derive(Component)]
struct MainNoticeText;

#[derive(Component)]
struct ConfigureOverlay;

#[derive(Component)]
struct ModalPathText;

#[derive(Component)]
struct ModalStatusDot;

#[derive(Component)]
struct ModalStatusText;

#[derive(Component)]
struct BrowseButtonLabel;

#[derive(Component)]
struct ModalNoticeText;

#[derive(Component)]
struct SettingValueLabel(SettingId);

fn load_background_image() -> Image {
    Image::from_buffer(
        BACKGROUND_PNG,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("embedded orzammar_concept.png must decode cleanly")
}

fn text_font(size: f32) -> TextFont {
    TextFont {
        font: FontSource::default(),
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn setup_ui(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn(Camera2d);
    let bg_handle = images.add(load_background_image());

    commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            position_type: PositionType::Relative,
            overflow: Overflow::clip(),
            ..default()
        })
        .with_children(|root| {
            // Layer 0: Full-bleed Orzammar concept art background.
            root.spawn((
                Pickable::IGNORE,
                ImageNode::new(bg_handle),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));

            // Layer 1a: Top-left title scrim (subtle dark vignette so gold title is razor sharp).
            root.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(62.0),
                    height: Val::Px(150.0),
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_bottom_right(vec![
                    ColorStop::percent(Color::srgba(0.02, 0.015, 0.012, 0.82), 0.0),
                    ColorStop::percent(Color::srgba(0.02, 0.015, 0.012, 0.34), 48.0),
                    ColorStop::percent(Color::srgba(0.02, 0.015, 0.012, 0.0), 100.0),
                ])),
            ));

            // Layer 1b: Right-hand vertical scrim behind the button column.
            root.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(330.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_right(vec![
                    ColorStop::percent(Color::srgba(0.02, 0.016, 0.012, 0.0), 0.0),
                    ColorStop::percent(Color::srgba(0.02, 0.016, 0.012, 0.56), 55.0),
                    ColorStop::percent(Color::srgba(0.02, 0.016, 0.012, 0.84), 100.0),
                ])),
            ));

            // Layer 1c: Bottom scrim above the status bar.
            root.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Px(110.0),
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_bottom(vec![
                    ColorStop::percent(Color::srgba(0.02, 0.016, 0.012, 0.0), 0.0),
                    ColorStop::percent(Color::srgba(0.02, 0.016, 0.012, 0.72), 62.0),
                    ColorStop::percent(Color::srgba(0.02, 0.016, 0.012, 0.92), 100.0),
                ])),
            ));

            // Layer 2a: Top-left title lockup.
            spawn_title_lockup(root);

            // Layer 2b: Right-hand vertical action button stack.
            spawn_main_buttons(root);

            // Layer 2c: Bottom status bar with current path & live validation badge.
            spawn_bottom_status_bar(root);

            // Layer 3: Configure modal overlay (hidden initially).
            spawn_configure_modal(root);
        });
}

fn spawn_title_lockup(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(32.0),
                top: Val::Px(26.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .with_children(|col| {
            // Title with crisp dark offset shadow for contrast over artwork.
            col.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Relative,
                    ..default()
                },
            ))
            .with_children(|title_wrap| {
                title_wrap.spawn((
                    Pickable::IGNORE,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(2.0),
                        top: Val::Px(2.0),
                        ..default()
                    },
                    Text::new("DRAGON AGE: ORIGINS"),
                    text_font(26.0),
                    TextColor(TEXT_SHADOW),
                ));
                title_wrap.spawn((
                    Pickable::IGNORE,
                    Text::new("DRAGON AGE: ORIGINS"),
                    text_font(26.0),
                    TextColor(GOLD_TITLE),
                ));
            });

            // Thin antique-gold divider line.
            col.spawn((
                Pickable::IGNORE,
                Node {
                    width: Val::Px(292.0),
                    height: Val::Px(2.0),
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_right(vec![
                    ColorStop::percent(GOLD_ACCENT, 0.0),
                    ColorStop::percent(GOLD_RULE, 65.0),
                    ColorStop::percent(Color::srgba(0.82, 0.67, 0.36, 0.0), 100.0),
                ])),
            ));

            col.spawn((
                Pickable::IGNORE,
                Text::new("P A R A G O N   E N G I N E"),
                text_font(12.0),
                TextColor(GOLD_SUBTITLE),
            ));
        });
}

fn spawn_main_buttons(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            MainActionColumn,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(34.0),
                top: Val::Px(176.0),
                width: Val::Px(224.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(12.0),
                ..default()
            },
        ))
        .with_children(|col| {
            spawn_action_button(
                col,
                "PLAY",
                ButtonAction::Play,
                ButtonStyle::PrimaryGold,
                Val::Percent(100.0),
                50.0,
                17.0,
            );
            spawn_action_button(
                col,
                "CONFIGURE",
                ButtonAction::OpenConfigure,
                ButtonStyle::Stone,
                Val::Percent(100.0),
                44.0,
                14.5,
            );
            spawn_action_button(
                col,
                "QUIT",
                ButtonAction::Quit,
                ButtonStyle::Stone,
                Val::Percent(100.0),
                44.0,
                14.5,
            );

            // Inline status / error box right beneath the buttons.
            col.spawn((
                MainNoticeBox,
                Pickable::IGNORE,
                Node {
                    display: Display::None,
                    width: Val::Percent(100.0),
                    margin: UiRect::top(Val::Px(4.0)),
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.04, 0.035, 0.90)),
                BorderColor::all(GOLD_BORDER),
            ))
            .with_children(|notice| {
                notice.spawn((
                    MainNoticeText,
                    Pickable::IGNORE,
                    Text::new(""),
                    text_font(11.5),
                    TextColor(BADGE_WARN),
                ));
            });
        });
}

fn spawn_action_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    action: ButtonAction,
    style: ButtonStyle,
    width: Val,
    height: f32,
    font_size: f32,
) {
    let (bg, border) = style.colors(ButtonVisualState::Idle);
    let text_color = match style {
        ButtonStyle::PrimaryGold => GOLD_TITLE,
        ButtonStyle::Stone | ButtonStyle::Stepper => TEXT_PARCHMENT,
    };

    parent
        .spawn((
            action,
            style,
            Node {
                width,
                height: Val::Px(height),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
        ))
        .with_children(|btn| {
            btn.spawn((
                Pickable::IGNORE,
                Text::new(label),
                text_font(font_size),
                TextColor(text_color),
            ));
        });
}

fn spawn_bottom_status_bar(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                bottom: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Px(44.0),
                padding: UiRect::axes(Val::Px(20.0), Val::Px(0.0)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                border: UiRect::top(Val::Px(1.0)),
                column_gap: Val::Px(16.0),
                ..default()
            },
            BackgroundColor(STATUS_BAR_BG),
            BorderColor::all(GOLD_RULE),
        ))
        .with_children(|bar| {
            // Left: install path readout.
            bar.spawn((
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    max_width: Val::Px(430.0),
                    overflow: Overflow::clip_x(),
                    ..default()
                },
            ))
            .with_children(|left| {
                left.spawn((
                    Pickable::IGNORE,
                    Text::new("INSTALL"),
                    text_font(10.5),
                    TextColor(GOLD_SUBTITLE),
                ));
                left.spawn((
                    MainStatusPathText,
                    Pickable::IGNORE,
                    Text::new(""),
                    text_font(11.5),
                    TextColor(TEXT_MUTED),
                ));
            });

            // Right: live validation badge.
            bar.spawn((
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    ..default()
                },
            ))
            .with_children(|right| {
                right.spawn((
                    MainStatusDot,
                    Pickable::IGNORE,
                    Node {
                        width: Val::Px(8.0),
                        height: Val::Px(8.0),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(BADGE_WARN),
                ));
                right.spawn((
                    MainStatusBadgeText,
                    Pickable::IGNORE,
                    Text::new(""),
                    text_font(11.5),
                    TextColor(BADGE_WARN),
                ));
            });
        });
}

fn spawn_configure_modal(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            ConfigureOverlay,
            GlobalZIndex(50),
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(PANEL_BACKDROP),
        ))
        .with_children(|backdrop| {
            backdrop
                .spawn((
                    Node {
                        width: Val::Px(820.0),
                        height: Val::Px(564.0),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::SpaceBetween,
                        padding: UiRect::axes(Val::Px(24.0), Val::Px(18.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        row_gap: Val::Px(12.0),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(GOLD_BORDER),
                ))
                .with_children(|modal| {
                    // Header
                    modal
                        .spawn((
                            Pickable::IGNORE,
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(6.0),
                                ..default()
                            },
                        ))
                        .with_children(|header| {
                            header
                                .spawn((
                                    Pickable::IGNORE,
                                    Node {
                                        width: Val::Percent(100.0),
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Baseline,
                                        ..default()
                                    },
                                ))
                                .with_children(|row| {
                                    row.spawn((
                                        Pickable::IGNORE,
                                        Text::new("CONFIGURE PARAGON"),
                                        text_font(18.0),
                                        TextColor(GOLD_TITLE),
                                    ));
                                    row.spawn((
                                        Pickable::IGNORE,
                                        Text::new("Saved to options.ini & paragon.ini"),
                                        text_font(11.0),
                                        TextColor(TEXT_MUTED),
                                    ));
                                });
                            header.spawn((
                                Pickable::IGNORE,
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Px(1.0),
                                    ..default()
                                },
                                BackgroundColor(GOLD_RULE),
                            ));
                        });

                    // Game install directory card
                    spawn_install_dir_card(modal);

                    // Two-column settings grid
                    modal
                        .spawn(Node {
                            width: Val::Percent(100.0),
                            flex_grow: 1.0,
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(18.0),
                            ..default()
                        })
                        .with_children(|columns| {
                            spawn_settings_column(
                                columns,
                                "DISPLAY & AUDIO",
                                "options.ini",
                                &[
                                    ("Resolution", SettingId::Resolution),
                                    ("Display Mode", SettingId::DisplayMode),
                                    ("V-Sync", SettingId::VSync),
                                    ("Anti-Aliasing", SettingId::Msaa),
                                    ("Graphics Detail", SettingId::GraphicsDetail),
                                    ("Texture Detail", SettingId::TextureDetail),
                                    ("Sound", SettingId::Sound),
                                ],
                            );
                            spawn_settings_column(
                                columns,
                                "PARAGON OPTIONS",
                                "paragon.ini",
                                &[
                                    ("LOD Distance", SettingId::LodDistance),
                                    ("SMAA Anti-Aliasing", SettingId::Smaa),
                                    ("Ambient Occlusion", SettingId::Ao),
                                    ("Bloom", SettingId::Bloom),
                                    ("Controlled Tactics", SettingId::ControlledTactics),
                                    ("Show Stats", SettingId::ShowStats),
                                ],
                            );
                        });

                    // Footer: error/hint on left, Cancel & Save on right.
                    modal
                        .spawn(Node {
                            width: Val::Percent(100.0),
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::top(Val::Px(8.0)),
                            border: UiRect::top(Val::Px(1.0)),
                            ..default()
                        })
                        .insert(BorderColor::all(Color::srgba(0.75, 0.60, 0.33, 0.28)))
                        .with_children(|footer| {
                            footer.spawn((
                                ModalNoticeText,
                                Pickable::IGNORE,
                                Text::new("Press Esc to cancel"),
                                text_font(11.5),
                                TextColor(TEXT_MUTED),
                            ));

                            footer
                                .spawn(Node {
                                    flex_direction: FlexDirection::Row,
                                    column_gap: Val::Px(10.0),
                                    ..default()
                                })
                                .with_children(|btns| {
                                    spawn_action_button(
                                        btns,
                                        "CANCEL",
                                        ButtonAction::CancelConfigure,
                                        ButtonStyle::Stone,
                                        Val::Px(112.0),
                                        36.0,
                                        13.0,
                                    );
                                    spawn_action_button(
                                        btns,
                                        "SAVE",
                                        ButtonAction::SaveConfigure,
                                        ButtonStyle::PrimaryGold,
                                        Val::Px(124.0),
                                        36.0,
                                        13.0,
                                    );
                                });
                        });
                });
        });
}

fn spawn_install_dir_card(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                row_gap: Val::Px(7.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(Color::srgba(0.75, 0.60, 0.33, 0.35)),
        ))
        .with_children(|card| {
            card.spawn((
                Pickable::IGNORE,
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|top| {
                top.spawn((
                    Pickable::IGNORE,
                    Text::new("GAME INSTALL PATH"),
                    text_font(11.5),
                    TextColor(GOLD_SUBTITLE),
                ));
                top.spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(7.0),
                        ..default()
                    },
                ))
                .with_children(|badge| {
                    badge.spawn((
                        ModalStatusDot,
                        Pickable::IGNORE,
                        Node {
                            width: Val::Px(8.0),
                            height: Val::Px(8.0),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(BADGE_WARN),
                    ));
                    badge.spawn((
                        ModalStatusText,
                        Pickable::IGNORE,
                        Text::new(""),
                        text_font(11.5),
                        TextColor(BADGE_WARN),
                    ));
                });
            });

            card.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_grow: 1.0,
                        height: Val::Px(32.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
                        align_items: AlignItems::Center,
                        overflow: Overflow::clip_x(),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.034, 0.028, 0.95)),
                    BorderColor::all(Color::srgba(0.65, 0.54, 0.34, 0.35)),
                ))
                .with_children(|box_node| {
                    box_node.spawn((
                        ModalPathText,
                        Pickable::IGNORE,
                        Text::new(""),
                        text_font(12.0),
                        TextColor(TEXT_PARCHMENT),
                    ));
                });

                row.spawn(compact_button(
                    ButtonAction::BrowseInstall,
                    ButtonStyle::Stone,
                    108.0,
                    32.0,
                ))
                .with_children(|btn| {
                    btn.spawn((
                        BrowseButtonLabel,
                        Pickable::IGNORE,
                        Text::new("Browse..."),
                        text_font(12.0),
                        TextColor(GOLD_TITLE),
                    ));
                });
            });
        });
}

fn spawn_settings_column(parent: &mut ChildSpawnerCommands, title: &str, file_hint: &str, rows: &[(&str, SettingId)]) {
    parent
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(Val::Px(14.0), Val::Px(12.0)),
                row_gap: Val::Px(8.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(Color::srgba(0.75, 0.60, 0.33, 0.32)),
        ))
        .with_children(|col| {
            col.spawn((
                Pickable::IGNORE,
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Baseline,
                    padding: UiRect::bottom(Val::Px(5.0)),
                    border: UiRect::bottom(Val::Px(1.0)),
                    ..default()
                },
                BorderColor::all(Color::srgba(0.75, 0.60, 0.33, 0.28)),
            ))
            .with_children(|hdr| {
                hdr.spawn((
                    Pickable::IGNORE,
                    Text::new(title),
                    text_font(12.0),
                    TextColor(GOLD_TITLE),
                ));
                hdr.spawn((
                    Pickable::IGNORE,
                    Text::new(file_hint),
                    text_font(10.5),
                    TextColor(TEXT_MUTED),
                ));
            });

            for &(label, setting) in rows {
                spawn_setting_row(col, label, setting);
            }
        });
}

fn spawn_setting_row(parent: &mut ChildSpawnerCommands, label: &str, setting: SettingId) {
    parent
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Px(32.0),
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Pickable::IGNORE,
                Text::new(label),
                text_font(12.5),
                TextColor(TEXT_PARCHMENT),
            ));

            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|ctrl| {
                // Clicking the value also steps forward.
                for (label, delta, width) in [(Some("<"), -1, 26.0), (None, 1, 116.0), (Some(">"), 1, 26.0)] {
                    let action = ButtonAction::StepSetting(setting, delta);
                    ctrl.spawn(compact_button(action, ButtonStyle::Stepper, width, 26.0))
                        .with_children(|btn| {
                            if let Some(label) = label {
                                btn.spawn((
                                    Pickable::IGNORE,
                                    Text::new(label),
                                    text_font(12.0),
                                    TextColor(GOLD_TITLE),
                                ));
                            } else {
                                btn.spawn((
                                    SettingValueLabel(setting),
                                    Pickable::IGNORE,
                                    Text::new(""),
                                    text_font(12.0),
                                    TextColor(TEXT_PARCHMENT),
                                ));
                            }
                        });
                }
            });
        });
}

fn compact_button(action: ButtonAction, style: ButtonStyle, width: f32, height: f32) -> impl Bundle {
    let (bg, border) = style.colors(ButtonVisualState::Idle);
    (
        action,
        style,
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(bg),
        BorderColor::all(border),
    )
}

fn sync_monitor_resolutions(mut state: ResMut<LauncherState>, monitors: Query<&Monitor, With<PrimaryMonitor>>) {
    if state.monitor_queried {
        return;
    }
    let Ok(monitor) = monitors.single() else {
        return;
    };
    state.monitor_queried = true;
    let modes: Vec<(u32, u32)> = monitor
        .video_modes
        .iter()
        .map(|mode| (mode.physical_size.x, mode.physical_size.y))
        .collect();
    let native = (monitor.physical_width > 0 && monitor.physical_height > 0)
        .then_some((monitor.physical_width, monitor.physical_height));
    state.resolutions = build_resolution_list(&modes, native, Some(state.committed.options.resolution));
    state.dirty = true;
}

fn poll_folder_picker(mut state: ResMut<LauncherState>) {
    let Some(result) = state.picker.as_ref().and_then(FolderPickerHandle::try_take) else {
        return;
    };
    state.picker = None;
    if let Some(chosen) = result {
        state.draft.paragon.game_dir = chosen;
        state.draft_status = validate_install(&state.draft.paragon.game_dir);
        state.draft_game_dir_edited = true;
        state.modal_notice = None;
    }
    state.dirty = true;
}

fn handle_keyboard(keys: Res<ButtonInput<KeyCode>>, mut state: ResMut<LauncherState>) {
    if state.configure_open && keys.just_pressed(KeyCode::Escape) {
        state.cancel_configure();
    }
}

fn set_button_visual(
    entity: Entity,
    visual: ButtonVisualState,
    buttons: &mut Query<(&ButtonStyle, &mut BackgroundColor, &mut BorderColor), With<ButtonAction>>,
) {
    if let Ok((&style, mut bg, mut border)) = buttons.get_mut(entity) {
        let (fill, edge) = style.colors(visual);
        *bg = BackgroundColor(fill);
        *border = BorderColor::all(edge);
    }
}

fn on_button_over(
    event: On<PointerOver>,
    mut buttons: Query<(&ButtonStyle, &mut BackgroundColor, &mut BorderColor), With<ButtonAction>>,
) {
    set_button_visual(event.entity, ButtonVisualState::Hovered, &mut buttons);
}

fn on_button_out(
    event: On<PointerOut>,
    mut buttons: Query<(&ButtonStyle, &mut BackgroundColor, &mut BorderColor), With<ButtonAction>>,
) {
    set_button_visual(event.entity, ButtonVisualState::Idle, &mut buttons);
}

fn on_button_press(
    event: On<PointerPress>,
    mut buttons: Query<(&ButtonStyle, &mut BackgroundColor, &mut BorderColor), With<ButtonAction>>,
) {
    if event.button == PointerButton::Primary {
        set_button_visual(event.entity, ButtonVisualState::Pressed, &mut buttons);
    }
}

fn on_button_release(
    event: On<PointerRelease>,
    mut buttons: Query<(&ButtonStyle, &mut BackgroundColor, &mut BorderColor), With<ButtonAction>>,
) {
    if event.button == PointerButton::Primary {
        set_button_visual(event.entity, ButtonVisualState::Hovered, &mut buttons);
    }
}

fn on_button_click(
    mut event: On<PointerClick>,
    actions: Query<&ButtonAction>,
    mut state: ResMut<LauncherState>,
    pending_launch: Option<Res<PendingLaunch>>,
    mut exit: MessageWriter<AppExit>,
) {
    if event.button != PointerButton::Primary {
        return;
    }
    let Ok(&action) = actions.get(event.entity) else {
        return;
    };
    event.propagate(false);
    match action {
        ButtonAction::Play => {
            if let Some(plan) = state.request_play_with(prepare_launch) {
                if let Some(pending) = pending_launch {
                    pending.set(plan);
                }
                exit.write(AppExit::Success);
            }
        }
        ButtonAction::OpenConfigure => {
            state.open_configure();
        }
        ButtonAction::Quit => {
            exit.write(AppExit::Success);
        }
        ButtonAction::BrowseInstall => {
            if state.picker.is_none() {
                let initial = (!state.draft.paragon.game_dir.as_os_str().is_empty())
                    .then(|| state.draft.paragon.game_dir.clone());
                state.picker = Some(spawn_folder_picker(initial));
                state.dirty = true;
            }
        }
        ButtonAction::SaveConfigure => {
            if let Err(err) = state.save_configure() {
                state.modal_notice = Some(Notice {
                    text: err,
                    kind: NoticeKind::Error,
                });
                state.dirty = true;
            }
        }
        ButtonAction::CancelConfigure => {
            state.cancel_configure();
        }
        ButtonAction::StepSetting(setting, delta) => {
            state.step_setting(setting, delta);
        }
    }
}

type UiTextQueries<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<MainStatusPathText>>,
        Query<'static, 'static, (&'static mut Text, &'static mut TextColor), With<MainStatusBadgeText>>,
        Query<'static, 'static, (&'static mut Text, &'static mut TextColor), With<MainNoticeText>>,
        Query<'static, 'static, &'static mut Text, With<ModalPathText>>,
        Query<'static, 'static, (&'static mut Text, &'static mut TextColor), With<ModalStatusText>>,
        Query<'static, 'static, &'static mut Text, With<BrowseButtonLabel>>,
        Query<'static, 'static, (&'static mut Text, &'static mut TextColor), With<ModalNoticeText>>,
        Query<'static, 'static, (&'static SettingValueLabel, &'static mut Text)>,
    ),
>;

fn refresh_ui(
    mut state: ResMut<LauncherState>,
    mut main_col: Query<
        &mut Node,
        (
            With<MainActionColumn>,
            Without<ConfigureOverlay>,
            Without<MainNoticeBox>,
        ),
    >,
    mut configure_overlay: Query<
        &mut Node,
        (
            With<ConfigureOverlay>,
            Without<MainActionColumn>,
            Without<MainNoticeBox>,
        ),
    >,
    mut main_notice_box: Query<
        (&mut Node, &mut BorderColor),
        (
            With<MainNoticeBox>,
            Without<MainActionColumn>,
            Without<ConfigureOverlay>,
        ),
    >,
    mut main_dot: Query<&mut BackgroundColor, (With<MainStatusDot>, Without<ModalStatusDot>)>,
    mut modal_dot: Query<&mut BackgroundColor, (With<ModalStatusDot>, Without<MainStatusDot>)>,
    mut texts: UiTextQueries,
) {
    if !state.dirty {
        return;
    }
    state.dirty = false;

    if let Ok(mut node) = main_col.single_mut() {
        node.display = if state.configure_open {
            Display::None
        } else {
            Display::Flex
        };
    }
    if let Ok(mut node) = configure_overlay.single_mut() {
        node.display = if state.configure_open {
            Display::Flex
        } else {
            Display::None
        };
    }

    // Main bottom bar path + badge.
    let committed_color = status_color(&state.committed_status);
    if let Ok(mut text) = texts.p0().single_mut() {
        text.0 = display_install_path(&state.committed.paragon.game_dir, 54);
    }
    if let Ok(mut dot) = main_dot.single_mut() {
        *dot = BackgroundColor(committed_color);
    }
    if let Ok((mut text, mut color)) = texts.p1().single_mut() {
        text.0 = state.committed_status.summary();
        *color = TextColor(committed_color);
    }

    // Main inline notice banner.
    if let Ok((mut box_node, mut box_border)) = main_notice_box.single_mut() {
        if let Some(notice) = &state.main_notice {
            box_node.display = Display::Flex;
            *box_border = BorderColor::all(notice.kind.color());
            if let Ok((mut text, mut color)) = texts.p2().single_mut() {
                text.0.clone_from(&notice.text);
                *color = TextColor(notice.kind.color());
            }
        } else {
            box_node.display = Display::None;
        }
    }

    // Configure modal install path + live badge + browse label.
    let draft_color = status_color(&state.draft_status);
    if let Ok(mut text) = texts.p3().single_mut() {
        text.0 = display_install_path(&state.draft.paragon.game_dir, 72);
    }
    if let Ok(mut dot) = modal_dot.single_mut() {
        *dot = BackgroundColor(draft_color);
    }
    if let Ok((mut text, mut color)) = texts.p4().single_mut() {
        text.0 = state.draft_status.summary();
        *color = TextColor(draft_color);
    }
    if let Ok(mut text) = texts.p5().single_mut() {
        text.0 = if state.picker.is_some() {
            "Browsing...".to_owned()
        } else {
            "Browse...".to_owned()
        };
    }
    if let Ok((mut text, mut color)) = texts.p6().single_mut() {
        if let Some(notice) = &state.modal_notice {
            text.0.clone_from(&notice.text);
            *color = TextColor(notice.kind.color());
        } else {
            text.0 = "Press Esc to cancel".to_owned();
            *color = TextColor(TEXT_MUTED);
        }
    }

    // Configure modal setting value labels.
    for (marker, mut text) in &mut texts.p7() {
        text.0 = state.setting_value_text(marker.0);
    }
}

fn status_color(status: &InstallStatus) -> Color {
    if status.is_valid() { BADGE_VALID } else { BADGE_WARN }
}

fn display_install_path(path: &Path, max_chars: usize) -> String {
    if path.as_os_str().is_empty() {
        return "Not configured".to_owned();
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
    use super::*;

    #[test]
    fn embedded_orzammar_background_decodes_with_expected_dimensions() {
        let image = load_background_image();
        assert_eq!(image.size(), UVec2::new(765, 538));
    }

    #[test]
    fn launcher_window_matches_spec() {
        let window = launcher_window();
        assert_eq!(window.title, WINDOW_TITLE);
        assert_eq!(window.resolution.width(), WINDOW_WIDTH as f32);
        assert_eq!(window.resolution.height(), WINDOW_HEIGHT as f32);
        assert!(!window.resizable);
    }

    #[test]
    fn launcher_labels_have_exclusive_roles_and_refresh_only_on_dirty_frames() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(LauncherUiPlugin);
        {
            let mut state = app.world_mut().resource_mut::<LauncherState>();
            state.committed.paragon.game_dir = "original".into();
            state.draft.paragon.game_dir = "draft".into();
            state.committed_status = InstallStatus::Unset;
            state.draft_status = InstallStatus::InvalidDir;
            state.main_notice = Some(Notice {
                text: "notice".into(),
                kind: NoticeKind::Info,
            });
            state.modal_notice = Some(Notice {
                text: "error".into(),
                kind: NoticeKind::Error,
            });
        }
        app.update();

        let world = app.world_mut();
        assert!(!world.resource::<LauncherState>().dirty);
        let mut texts = world.query_filtered::<EntityRef, With<Text>>();
        let mut roles = [0; 8];
        let mut ticks = Vec::new();
        let expected = [
            "original".to_owned(),
            InstallStatus::Unset.summary(),
            "notice".to_owned(),
            "draft".to_owned(),
            InstallStatus::InvalidDir.summary(),
            "Browse...".to_owned(),
            "error".to_owned(),
        ];
        for label in texts.iter(world) {
            let markers = [
                label.contains::<MainStatusPathText>(),
                label.contains::<MainStatusBadgeText>(),
                label.contains::<MainNoticeText>(),
                label.contains::<ModalPathText>(),
                label.contains::<ModalStatusText>(),
                label.contains::<BrowseButtonLabel>(),
                label.contains::<ModalNoticeText>(),
                label.contains::<SettingValueLabel>(),
            ];
            let Some(role) = markers.iter().position(|&present| present) else {
                continue;
            };
            assert_eq!(markers.into_iter().filter(|&present| present).count(), 1);
            roles[role] += 1;
            let text = label.get_ref::<Text>().unwrap();
            if let Some(setting) = label.get::<SettingValueLabel>() {
                assert_eq!(text.0, world.resource::<LauncherState>().setting_value_text(setting.0));
            } else {
                assert_eq!(text.0, expected[role]);
            }
            ticks.push((label.id(), text.last_changed()));
        }
        assert_eq!(roles, [1, 1, 1, 1, 1, 1, 1, 13]);

        app.update();
        for &(id, tick) in &ticks {
            assert_eq!(app.world().entity(id).get_ref::<Text>().unwrap().last_changed(), tick);
        }
        app.world_mut().resource_mut::<LauncherState>().dirty = true;
        app.update();
        for (id, tick) in ticks {
            assert_ne!(app.world().entity(id).get_ref::<Text>().unwrap().last_changed(), tick);
        }
    }

    #[test]
    fn stepper_buttons_keep_their_order_and_forward_value_action() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>().add_systems(Startup, setup_ui);
        app.update();
        let world = app.world_mut();
        let mut values = world.query::<(&SettingValueLabel, &ChildOf)>();
        assert_eq!(values.iter(world).count(), 13);
        for (setting, pill) in values.iter(world) {
            let row = world.get::<ChildOf>(pill.parent()).unwrap().parent();
            let buttons = world.get::<Children>(row).unwrap();
            assert_eq!(buttons.len(), 3);
            assert_eq!(buttons[1], pill.parent());
            for (&id, (delta, width)) in buttons.into_iter().zip([(-1, 26.0), (1, 116.0), (1, 26.0)]) {
                let button = world.entity(id);
                assert_eq!(
                    button.get::<ButtonAction>(),
                    Some(&ButtonAction::StepSetting(setting.0, delta))
                );
                let node = button.get::<Node>().unwrap();
                assert_eq!((node.width, node.height), (Val::Px(width), Val::Px(26.0)));
                let text = button.get::<Children>().unwrap()[0];
                assert_eq!(world.get::<Pickable>(text), Some(&Pickable::IGNORE));
            }
        }
    }

    #[test]
    fn configure_cancel_reverts_and_save_persists_draft_changes() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-ui-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ConfigPaths::resolve(Some(&dir.join("options.ini"))).unwrap();

        let initial = LauncherConfig::default();
        let mut state = LauncherState {
            paths: Some(paths.clone()),
            committed: initial.clone(),
            committed_status: InstallStatus::Unset,
            draft: initial,
            draft_status: InstallStatus::Unset,
            draft_game_dir_edited: false,
            resolutions: build_resolution_list(&[], None, Some((1024, 768))),
            monitor_queried: false,
            configure_open: false,
            main_notice: None,
            modal_notice: None,
            picker: None,
            dirty: false,
        };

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

        let mut state = LauncherState {
            paths: Some(paths.clone()),
            committed: initial.clone(),
            committed_status: status.clone(),
            draft: initial,
            draft_status: status,
            draft_game_dir_edited: false,
            resolutions: build_resolution_list(&[], None, Some((1024, 768))),
            monitor_queried: false,
            configure_open: false,
            main_notice: None,
            modal_notice: None,
            picker: None,
            dirty: false,
        };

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
        let mut state = LauncherState {
            paths: Some(paths.clone()),
            committed: initial.clone(),
            committed_status: status.clone(),
            draft: initial,
            draft_status: status,
            draft_game_dir_edited: false,
            resolutions: build_resolution_list(&[], None, Some((1024, 768))),
            monitor_queried: false,
            configure_open: false,
            main_notice: None,
            modal_notice: None,
            picker: None,
            dirty: false,
        };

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
