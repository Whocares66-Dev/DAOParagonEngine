//! Dragon Age–styled performance stats overlay HUD and its **Paragon → Debug → Show stats** option.
//!
//! Renders a translucent rounded parchment-gold info card anchored at the middle-right edge above the
//! 3D scene and Scaleform HUD (avoiding the bottom-right creature/object hover tooltip). Completely
//! non-interactive, throttled to ~4 Hz while enabled, and zero-cost when disabled (nodes are spawned
//! lazily on first enable and hidden with `Display::None` when turned off).

mod metrics;

use std::fmt::Write;
use std::time::{Duration, Instant};

use bevy::diagnostic::{Diagnostic, DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::ecs::entity::Entities;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource, LineHeight};
use bevy::window::PrimaryWindow;
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};

use crate::world::level::Install;
use crate::world::level::pictures::PictureStats;
use metrics::{MetricsSnapshot, SystemMetricsSampler};

/// Mod ID used to register and persist Paragon's built-in Debug options (`[Debug]` in `paragon.ini`).
pub const DEBUG_MOD_ID: &str = "paragon_debug";
/// Option key for toggling the performance stats overlay HUD.
pub const KEY_SHOW_STATS: &str = "ShowStats";

const FONT_FILE: &str = "nogard_text.ttf";
const REFRESH_INTERVAL: Duration = Duration::from_millis(250);
const FPS_EMA_ALPHA: f64 = 0.1;

/// Above Scaleform HUD/menus (`1000..2000`) and below fullscreen pre-rendered video (`i32::MAX - 10`).
const OVERLAY_Z_INDEX: i32 = 20_000;
/// Dedicated high-order 2D camera so the stats card composites strictly above Core3d's `interface_over_frame`
/// (Scaleform HUD/menus/letterboxes/loading covers) and any lower-order UI cameras.
const OVERLAY_CAMERA_ORDER: isize = 100;

/// Classic Dragon Age info-box palette: dark translucent charcoal card with warm parchment gold text.
const CARD_BG: Color = Color::srgba(0.04, 0.03, 0.025, 0.82);
const CARD_BORDER: Color = Color::srgba(0.71, 0.61, 0.39, 0.22);
const TEXT_GOLD: Color = Color::srgb(0.875, 0.808, 0.608);
const DIVIDER_COLOR: Color = Color::srgba(0.875, 0.808, 0.608, 0.42);

const BASE_MARGIN: f32 = 16.0;
const BASE_PAD_X: f32 = 16.0;
const BASE_PAD_Y: f32 = 12.0;
const BASE_RADIUS: f32 = 10.0;
const BASE_MIN_WIDTH: f32 = 232.0;
const BASE_TITLE_SIZE: f32 = 18.0;
const BASE_BODY_SIZE: f32 = 14.0;
const BASE_DIVIDER_TOP: f32 = 6.0;
const BASE_DIVIDER_BOTTOM: f32 = 8.0;

/// Controls whether Paragon's performance stats overlay HUD is displayed.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatsOverlayConfig {
    pub enabled: bool,
}

/// Installs the performance stats overlay HUD.
pub struct StatsOverlayPlugin;

impl Plugin for StatsOverlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StatsOverlayConfig>()
            .init_resource::<StatsOverlayState>()
            .add_systems(Update, update_stats_overlay.after(paragon_plugin::ModStage::FrameStep));
    }
}

/// Registers the native **Debug → Show stats** checkbox in the left column of the Paragon options tab.
pub(crate) fn register_options(registry: Option<ResMut<ModOptionsRegistry>>) {
    let Some(mut registry) = registry else {
        return;
    };
    registry.register_section(ModOptionSection {
        mod_id: DEBUG_MOD_ID.to_owned(),
        title: "Debug".to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Left),
        entries: vec![ModOptionEntry::toggle(
            KEY_SHOW_STATS,
            "Show stats",
            "Show performance stats, e.g. FPS",
            false,
        )],
    });
}

/// Synchronizes **Debug → Show stats** from [`ModOptionsRegistry`] into [`StatsOverlayConfig`] live.
pub(crate) fn sync_option(registry: Option<Res<ModOptionsRegistry>>, config: Option<ResMut<StatsOverlayConfig>>) {
    let (Some(registry), Some(mut config)) = (registry, config) else {
        return;
    };
    let Some(enabled) = registry.get_bool(DEBUG_MOD_ID, KEY_SHOW_STATS) else {
        return;
    };
    if config.enabled != enabled {
        config.enabled = enabled;
    }
}

#[derive(Component)]
struct StatsOverlayCamera;

#[derive(Component)]
struct StatsOverlayRoot;

#[derive(Component)]
struct StatsOverlayCard;

#[derive(Component)]
struct StatsOverlayTitle;

#[derive(Component)]
struct StatsOverlayDivider;

#[derive(Component)]
struct StatsOverlayBody;

#[derive(Resource, Default)]
struct StatsOverlayState {
    font: Option<Handle<Font>>,
    font_loaded: bool,
    camera: Option<Entity>,
    root: Option<Entity>,
    card: Option<Entity>,
    title: Option<Entity>,
    divider: Option<Entity>,
    body: Option<Entity>,
    visible: bool,
    applied_scale: f32,
    smoothed_dt: Option<f64>,
    last_refresh: Option<Instant>,
    sampler: SystemMetricsSampler,
}

impl StatsOverlayState {
    fn load_font_once(&mut self, install: Option<&Install>, fonts: Option<&mut Assets<Font>>) -> Option<Handle<Font>> {
        if !self.font_loaded {
            self.font_loaded = true;
            if let (Some(install), Some(fonts)) = (install, fonts)
                && let Ok(bytes) = install.0.read(FONT_FILE)
            {
                self.font = Some(fonts.add(Font::from_bytes(bytes)));
            }
        }
        self.font.clone()
    }

    fn record_frame_dt(&mut self, dt_secs: f64) {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return;
        }
        self.smoothed_dt = Some(match self.smoothed_dt {
            Some(prev) => prev + FPS_EMA_ALPHA * (dt_secs - prev),
            None => dt_secs,
        });
    }
}

struct StatsDisplay {
    frame_time_ms: Option<f64>,
    fps: Option<f64>,
    metrics: MetricsSnapshot,
    textures: Option<(usize, usize)>,
    entities: u32,
}

fn compute_overlay_scale(window: Option<&Window>, ui_scale: Option<&paragon_plugin::gui::UiScale>) -> f32 {
    let Some(window) = window else {
        return 1.0;
    };
    let (w, h) = (window.physical_width(), window.physical_height());
    let dpi = f64::from(window.scale_factor());
    if w == 0 || h == 0 || !dpi.is_finite() || dpi <= 0.0 {
        return 1.0;
    }
    let scale = ui_scale.copied().unwrap_or_default().factor_for((w, h)) / dpi;
    if scale.is_finite() {
        (scale as f32).clamp(0.75, 2.0)
    } else {
        1.0
    }
}

fn spawn_overlay(
    commands: &mut Commands,
    font: Option<Handle<Font>>,
    scale: f32,
) -> (Entity, Entity, Entity, Entity, Entity, Entity) {
    let font_source = font.map_or_else(FontSource::default, FontSource::Handle);
    let mut card_entity = Entity::PLACEHOLDER;
    let mut title_entity = Entity::PLACEHOLDER;
    let mut divider_entity = Entity::PLACEHOLDER;
    let mut body_entity = Entity::PLACEHOLDER;

    let camera = commands
        .spawn((
            StatsOverlayCamera,
            Camera2d,
            bevy::render::view::Msaa::Off,
            Camera {
                order: OVERLAY_CAMERA_ORDER,
                clear_color: ClearColorConfig::None,
                ..default()
            },
        ))
        .id();

    let root = commands
        .spawn((
            StatsOverlayRoot,
            bevy::ui::UiTargetCamera(camera),
            GlobalZIndex(OVERLAY_Z_INDEX),
            Pickable::IGNORE,
            root_node(scale, true),
            Visibility::Inherited,
        ))
        .with_children(|container| {
            card_entity = container
                .spawn((
                    StatsOverlayCard,
                    Pickable::IGNORE,
                    card_node(scale),
                    BackgroundColor(CARD_BG),
                    BorderColor::all(CARD_BORDER),
                ))
                .with_children(|card| {
                    title_entity = card
                        .spawn((
                            StatsOverlayTitle,
                            Pickable::IGNORE,
                            Text::new("Performance"),
                            TextFont {
                                font: font_source.clone(),
                                font_size: FontSize::Px((BASE_TITLE_SIZE * scale).round()),
                                ..default()
                            },
                            TextColor(TEXT_GOLD),
                        ))
                        .id();
                    divider_entity = card
                        .spawn((
                            StatsOverlayDivider,
                            Pickable::IGNORE,
                            divider_node(scale),
                            BackgroundColor(DIVIDER_COLOR),
                        ))
                        .id();
                    body_entity = card
                        .spawn((
                            StatsOverlayBody,
                            Pickable::IGNORE,
                            Text::new(""),
                            TextFont {
                                font: font_source,
                                font_size: FontSize::Px((BASE_BODY_SIZE * scale).round()),
                                ..default()
                            },
                            LineHeight::RelativeToFont(1.35),
                            TextColor(TEXT_GOLD),
                        ))
                        .id();
                })
                .id();
        })
        .id();

    (camera, root, card_entity, title_entity, divider_entity, body_entity)
}

fn root_node(scale: f32, visible: bool) -> Node {
    Node {
        display: if visible { Display::Flex } else { Display::None },
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        right: Val::Px(0.0),
        top: Val::Px(0.0),
        bottom: Val::Px(0.0),
        justify_content: JustifyContent::FlexEnd,
        align_items: AlignItems::Center,
        padding: UiRect::right(Val::Px((BASE_MARGIN * scale).round())),
        ..default()
    }
}

fn card_node(scale: f32) -> Node {
    Node {
        display: Display::Flex,
        min_width: Val::Px((BASE_MIN_WIDTH * scale).round()),
        flex_direction: FlexDirection::Column,
        padding: UiRect::axes(
            Val::Px((BASE_PAD_X * scale).round()),
            Val::Px((BASE_PAD_Y * scale).round()),
        ),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px((BASE_RADIUS * scale).round())),
        ..default()
    }
}

fn divider_node(scale: f32) -> Node {
    Node {
        width: Val::Percent(100.0),
        height: Val::Px(1.0),
        margin: UiRect {
            top: Val::Px((BASE_DIVIDER_TOP * scale).round()),
            bottom: Val::Px((BASE_DIVIDER_BOTTOM * scale).round()),
            ..default()
        },
        ..default()
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct OverlayNodes<'w, 's> {
    cameras: Query<'w, 's, &'static mut Camera, With<StatsOverlayCamera>>,
    roots: Query<
        'w,
        's,
        (&'static mut Node, &'static mut Visibility),
        (
            With<StatsOverlayRoot>,
            Without<StatsOverlayCard>,
            Without<StatsOverlayDivider>,
        ),
    >,
    cards: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<StatsOverlayCard>,
            Without<StatsOverlayRoot>,
            Without<StatsOverlayDivider>,
        ),
    >,
    dividers: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<StatsOverlayDivider>,
            Without<StatsOverlayRoot>,
            Without<StatsOverlayCard>,
        ),
    >,
    title_fonts: Query<'w, 's, &'static mut TextFont, (With<StatsOverlayTitle>, Without<StatsOverlayBody>)>,
    body_query:
        Query<'w, 's, (&'static mut Text, &'static mut TextFont), (With<StatsOverlayBody>, Without<StatsOverlayTitle>)>,
}

fn update_stats_overlay(
    mut commands: Commands,
    config: Res<StatsOverlayConfig>,
    mut state: ResMut<StatsOverlayState>,
    time: Option<Res<Time<Real>>>,
    diagnostics: Option<Res<DiagnosticsStore>>,
    picture_stats: Option<Res<PictureStats>>,
    entities: &Entities,
    install: Option<Res<Install>>,
    mut fonts: Option<ResMut<Assets<Font>>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Option<Res<paragon_plugin::gui::UiScale>>,
    mut nodes: OverlayNodes,
) {
    if !config.enabled {
        if state.visible {
            state.visible = false;
            state.smoothed_dt = None;
            state.last_refresh = None;
            state.sampler.reset();
            if let Some(camera) = state.camera
                && let Ok(mut camera) = nodes.cameras.get_mut(camera)
            {
                camera.is_active = false;
            }
            if let Some(root) = state.root
                && let Ok((mut node, mut vis)) = nodes.roots.get_mut(root)
            {
                node.display = Display::None;
                *vis = Visibility::Hidden;
            }
        }
        return;
    }

    let scale = compute_overlay_scale(windows.single().ok(), ui_scale.as_deref());

    let just_enabled = !state.visible;
    if state.root.is_none() {
        let font = state.load_font_once(install.as_deref(), fonts.as_deref_mut());
        let (camera, root, card, title, divider, body) = spawn_overlay(&mut commands, font, scale);
        state.camera = Some(camera);
        state.root = Some(root);
        state.card = Some(card);
        state.title = Some(title);
        state.divider = Some(divider);
        state.body = Some(body);
        state.applied_scale = scale;
        state.visible = true;
    } else if just_enabled {
        state.visible = true;
        if let Some(camera) = state.camera
            && let Ok(mut camera) = nodes.cameras.get_mut(camera)
        {
            camera.is_active = true;
        }
        if let Some(root) = state.root
            && let Ok((mut node, mut vis)) = nodes.roots.get_mut(root)
        {
            node.display = Display::Flex;
            *vis = Visibility::Inherited;
        }
    }

    if (scale - state.applied_scale).abs() > 0.01 {
        state.applied_scale = scale;
        if let Some(root) = state.root
            && let Ok((mut node, _)) = nodes.roots.get_mut(root)
        {
            *node = root_node(scale, true);
        }
        if let Some(card) = state.card
            && let Ok(mut node) = nodes.cards.get_mut(card)
        {
            *node = card_node(scale);
        }
        if let Some(divider) = state.divider
            && let Ok(mut node) = nodes.dividers.get_mut(divider)
        {
            *node = divider_node(scale);
        }
        if let Some(title) = state.title
            && let Ok(mut tf) = nodes.title_fonts.get_mut(title)
        {
            tf.font_size = FontSize::Px((BASE_TITLE_SIZE * scale).round());
        }
        if let Some(body) = state.body
            && let Ok((_, mut tf)) = nodes.body_query.get_mut(body)
        {
            tf.font_size = FontSize::Px((BASE_BODY_SIZE * scale).round());
        }
    }

    if let Some(time) = time.as_deref() {
        state.record_frame_dt(time.delta_secs_f64());
    }

    let now = Instant::now();
    let due = just_enabled
        || state
            .last_refresh
            .is_none_or(|last| now.saturating_duration_since(last) >= REFRESH_INTERVAL);
    if !due {
        return;
    }

    let Some(body_entity) = state.body else {
        return;
    };
    let Ok((mut body_text, _)) = nodes.body_query.get_mut(body_entity) else {
        // Newly spawned card hasn't flushed its `Commands` yet; populate on the very next frame.
        return;
    };

    state.last_refresh = Some(now);
    let (fps, frame_time_ms) = resolve_fps_and_frame_time(state.smoothed_dt, diagnostics.as_deref());
    let display = StatsDisplay {
        frame_time_ms,
        fps,
        metrics: state.sampler.sample(now),
        textures: picture_stats.as_deref().map(PictureStats::cache_usage),
        entities: entities.count_spawned(),
    };
    let formatted = format_stats_body(&display);
    if body_text.0 != formatted {
        body_text.0 = formatted;
    }
}

fn resolve_fps_and_frame_time(
    smoothed_dt: Option<f64>,
    diagnostics: Option<&DiagnosticsStore>,
) -> (Option<f64>, Option<f64>) {
    if let Some(dt) = smoothed_dt
        && dt > 0.0
    {
        return (Some(1.0 / dt), Some(dt * 1000.0));
    }
    let Some(store) = diagnostics else {
        return (None, None);
    };
    let fps = store
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(Diagnostic::smoothed);
    let ms = store
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(Diagnostic::smoothed);
    (fps, ms)
}

fn format_stats_body(stats: &StatsDisplay) -> String {
    let mut out = String::with_capacity(192);

    match (stats.fps, stats.frame_time_ms) {
        (Some(fps), Some(ms)) => {
            let _ = writeln!(out, "FPS: {fps:.1} ({ms:.1} ms)");
        }
        (Some(fps), None) => {
            let _ = writeln!(out, "FPS: {fps:.1}");
        }
        _ => {
            let _ = writeln!(out, "FPS: --");
        }
    }

    let total_ram = stats
        .metrics
        .system_ram_bytes
        .map(|(_, total)| total)
        .or_else(paragon_assets::cache::system_ram_bytes);

    if let Some(rss) = stats.metrics.process_rss_bytes {
        if let Some(total) = total_ram.filter(|&t| t > 0) {
            let pct = (rss as f64 / total as f64) * 100.0;
            let _ = writeln!(out, "Memory: {} ({pct:.1}%)", format_bytes(rss));
        } else {
            let _ = writeln!(out, "Memory: {}", format_bytes(rss));
        }
    }

    if let Some((used, total)) = stats.metrics.system_ram_bytes
        && total > 0
    {
        let pct = ((used as f64 / total as f64) * 100.0).round();
        let _ = writeln!(
            out,
            "System RAM: {} / {} ({pct:.0}%)",
            format_gib(used),
            format_gib(total)
        );
    }

    match (stats.metrics.process_cpu_pct, stats.metrics.system_cpu_pct) {
        (Some(proc_cpu), Some(sys_cpu)) => {
            let _ = writeln!(out, "CPU: {proc_cpu:.1}% (Sys {sys_cpu:.0}%)");
        }
        (Some(proc_cpu), None) => {
            let _ = writeln!(out, "CPU: {proc_cpu:.1}%");
        }
        (None, Some(sys_cpu)) => {
            let _ = writeln!(out, "CPU: -- (Sys {sys_cpu:.0}%)");
        }
        (None, None) => {
            let _ = writeln!(out, "CPU: --");
        }
    }

    if let Some((used, budget)) = stats.textures
        && budget > 0
    {
        let pct = ((used as f64 / budget as f64) * 100.0).round();
        let _ = writeln!(
            out,
            "Textures: {} / {} ({pct:.0}%)",
            format_bytes(used as u64),
            format_bytes(budget as u64)
        );
    }

    let _ = write!(out, "Entities: {}", format_count(stats.entities));
    out
}

fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else {
        format!("{:.0} MiB", b / MIB)
    }
}

fn format_gib(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    format!("{:.1} GiB", bytes as f64 / GIB)
}

fn format_count(n: u32) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn debug_option_registers_on_paragon_tab_left_column_and_syncs_live_and_restores_defaults() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<StatsOverlayConfig>()
            .add_systems(Startup, register_options)
            .add_systems(Update, sync_option);

        app.update();
        assert!(!app.world().resource::<StatsOverlayConfig>().enabled);

        let registry = app.world().resource::<ModOptionsRegistry>();
        let section = registry
            .sections()
            .iter()
            .find(|s| s.mod_id == DEBUG_MOD_ID)
            .expect("Debug section registered");
        assert_eq!(section.title, "Debug");
        assert_eq!(section.tab, ModOptionsTab::Paragon);
        assert_eq!(section.column, Some(ModOptionsColumn::Left));
        assert_eq!(registry.get_bool(DEBUG_MOD_ID, KEY_SHOW_STATS), Some(false));

        // Toggle on and verify live sync.
        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_bool(DEBUG_MOD_ID, KEY_SHOW_STATS, true);
        app.update();
        assert!(app.world().resource::<StatsOverlayConfig>().enabled);

        // Restore Defaults on Paragon tab resets Show stats back to false.
        let retained = app
            .world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .restore_tab_defaults(ModOptionsTab::Paragon, true);
        assert!(retained.is_empty());
        app.update();
        assert!(!app.world().resource::<StatsOverlayConfig>().enabled);
    }

    #[test]
    fn overlay_spawns_lazily_and_toggles_visibility_false_true_false() {
        let mut app = App::new();
        app.add_plugins(StatsOverlayPlugin);

        // Disabled by default: nothing spawned, zero UI nodes or overlay cameras allocated.
        app.update();
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<StatsOverlayRoot>>()
                .iter(app.world())
                .count(),
            0
        );
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<StatsOverlayCamera>>()
                .iter(app.world())
                .count(),
            0
        );

        // Flip false -> true: spawns dedicated high-order Camera2d + card on first frame, populates stats text on next.
        app.world_mut().resource_mut::<StatsOverlayConfig>().enabled = true;
        app.update();
        app.update();

        let (cam_entity, cam) = app
            .world_mut()
            .query_filtered::<(Entity, &Camera), With<StatsOverlayCamera>>()
            .single(app.world())
            .expect("stats overlay camera spawned");
        assert_eq!(cam.order, OVERLAY_CAMERA_ORDER);
        assert!(matches!(cam.clear_color, ClearColorConfig::None));
        assert!(cam.is_active);

        let (node, vis, z, pickable, target_cam) = app
            .world_mut()
            .query_filtered::<(&Node, &Visibility, &GlobalZIndex, &Pickable, &bevy::ui::UiTargetCamera), With<StatsOverlayRoot>>()
            .single(app.world())
            .expect("stats overlay root spawned");
        assert_eq!(node.display, Display::Flex);
        assert_eq!(node.justify_content, JustifyContent::FlexEnd);
        assert_eq!(node.align_items, AlignItems::Center);
        assert_eq!(*vis, Visibility::Inherited);
        assert_eq!(z.0, OVERLAY_Z_INDEX);
        assert_eq!(*pickable, Pickable::IGNORE);
        assert_eq!(target_cam.entity(), cam_entity);

        let card = app
            .world_mut()
            .query_filtered::<&Node, With<StatsOverlayCard>>()
            .single(app.world())
            .expect("stats overlay card spawned inside middle-right wrapper");
        assert_eq!(card.bottom, Val::Auto);
        assert_eq!(card.flex_direction, FlexDirection::Column);

        let body = app
            .world_mut()
            .query_filtered::<&Text, With<StatsOverlayBody>>()
            .single(app.world())
            .expect("stats overlay body spawned");
        assert!(body.0.contains("FPS:"), "body missing FPS row: {}", body.0);
        assert!(body.0.contains("Entities:"), "body missing Entities row: {}", body.0);

        // Flip true -> false: hides cleanly and deactivates camera without despawning.
        app.world_mut().resource_mut::<StatsOverlayConfig>().enabled = false;
        app.update();
        let cam = app
            .world_mut()
            .query_filtered::<&Camera, With<StatsOverlayCamera>>()
            .single(app.world())
            .expect("stats overlay camera stays cached while hidden");
        assert!(!cam.is_active);
        let (node, vis) = app
            .world_mut()
            .query_filtered::<(&Node, &Visibility), With<StatsOverlayRoot>>()
            .single(app.world())
            .expect("stats overlay root stays cached while hidden");
        assert_eq!(node.display, Display::None);
        assert_eq!(*vis, Visibility::Hidden);

        // Flip false -> true again: reuses the exact same entities and re-activates camera immediately.
        app.world_mut().resource_mut::<StatsOverlayConfig>().enabled = true;
        app.update();
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<StatsOverlayRoot>>()
                .iter(app.world())
                .count(),
            1
        );
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<StatsOverlayCamera>>()
                .iter(app.world())
                .count(),
            1
        );
        let cam = app
            .world_mut()
            .query_filtered::<&Camera, With<StatsOverlayCamera>>()
            .single(app.world())
            .expect("stats overlay camera re-activated");
        assert!(cam.is_active);
        let (node, vis) = app
            .world_mut()
            .query_filtered::<(&Node, &Visibility), With<StatsOverlayRoot>>()
            .single(app.world())
            .expect("stats overlay root re-shown");
        assert_eq!(node.display, Display::Flex);
        assert_eq!(*vis, Visibility::Inherited);
    }

    #[test]
    fn format_stats_body_renders_all_rows_and_handles_missing_fields() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;

        let full = format_stats_body(&StatsDisplay {
            fps: Some(59.95),
            frame_time_ms: Some(16.68),
            metrics: MetricsSnapshot {
                process_rss_bytes: Some((1.42 * GIB as f64) as u64),
                system_ram_bytes: Some(((18.2 * GIB as f64) as u64, 32 * GIB)),
                process_cpu_pct: Some(12.4),
                system_cpu_pct: Some(26.2),
            },
            textures: Some(((412 * MIB) as usize, (2 * GIB) as usize)),
            entities: 4_812,
        });
        assert_eq!(
            full,
            "\
FPS: 60.0 (16.7 ms)
Memory: 1.42 GiB (4.4%)
System RAM: 18.2 GiB / 32.0 GiB (57%)
CPU: 12.4% (Sys 26%)
Textures: 412 MiB / 2.00 GiB (20%)
Entities: 4,812"
        );

        let minimal = format_stats_body(&StatsDisplay {
            fps: None,
            frame_time_ms: None,
            metrics: MetricsSnapshot::default(),
            textures: None,
            entities: 42,
        });
        assert_eq!(
            minimal,
            "\
FPS: --
CPU: --
Entities: 42"
        );
    }

    #[test]
    fn format_count_adds_thousands_separators() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000), "1,000");
        assert_eq!(format_count(12_345), "12,345");
        assert_eq!(format_count(1_234_567), "1,234,567");
    }

    #[test]
    fn loads_dragon_age_font_from_game_install_when_available() {
        let Some(game_dir) = std::env::var_os("PARAGON_GAME").map(PathBuf::from) else {
            return;
        };
        let index = paragon_assets::Index::build(&game_dir, None, None).expect("open game install");
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .insert_resource(Install(std::sync::Arc::new(index)))
            .add_plugins(StatsOverlayPlugin);

        app.world_mut().resource_mut::<StatsOverlayConfig>().enabled = true;
        app.update();

        let font_id = app
            .world()
            .resource::<StatsOverlayState>()
            .font
            .as_ref()
            .expect("nogard_text.ttf loaded from game install")
            .id();
        let font = app
            .world()
            .resource::<Assets<Font>>()
            .get(font_id)
            .expect("font asset inserted into Assets<Font>");
        assert!(!font.data.as_ref().is_empty());

        let title_font = app
            .world_mut()
            .query_filtered::<&TextFont, With<StatsOverlayTitle>>()
            .single(app.world())
            .expect("title TextFont");
        assert!(
            matches!(&title_font.font, FontSource::Handle(h) if h.id() == font_id),
            "title should use loaded Dragon Age font"
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn paragon_tab_places_gameplay_and_debug_left_and_graphics_right_in_optionsmenu() {
        let Some(game_dir) = std::env::var_os("PARAGON_GAME").map(PathBuf::from) else {
            return;
        };
        let index = paragon_assets::Index::build(&game_dir, None, None).expect("open game install");
        let bytes = index.read("optionsmenu.gfx").expect("read optionsmenu.gfx");
        let (swf, _) = paragon_gui::gfx::to_swf(&bytes, &mut |_| None).expect("convert optionsmenu.gfx");
        let prepared = paragon_gui::options_movie::prepare_paragon_tab(&swf).expect("prepare Paragon tab");

        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .insert_resource(crate::render::enhancements::GraphicsEnhancements::default())
            .add_systems(
                Startup,
                (
                    crate::mods::gameplay_options::register_options,
                    crate::ui::ui_scale::register_options,
                    register_options,
                    crate::render::enhancements::register_graphics_options,
                )
                    .chain(),
            );
        app.update();

        let original_gamma =
            paragon_gui::patch::find_instance(&prepared, "OptGamma_mc").expect("original Video Gamma control");
        let original_vsync =
            paragon_gui::patch::find_instance(&prepared, "OptVSync_mc").expect("original Video VSync control");
        let original_fbfx =
            paragon_gui::patch::find_instance(&prepared, "OptFBFX_mc").expect("original Video FBFX control");

        let sections = app.world().resource::<ModOptionsRegistry>().native_option_sections();
        assert_eq!(sections.len(), 4);
        let (patched, shown) =
            paragon_gui::options_movie::add_sections(&prepared, &sections).expect("patch Paragon sections");
        assert_eq!(shown, vec![true, true, true, true], "all 4 Paragon sections must fit");

        // Video tab must stay untouched when no sections target ModOptionsTab::Video.
        let patched_gamma =
            paragon_gui::patch::find_instance(&patched, "OptGamma_mc").expect("Video Gamma control preserved");
        let patched_vsync =
            paragon_gui::patch::find_instance(&patched, "OptVSync_mc").expect("Video VSync control preserved");
        let patched_fbfx =
            paragon_gui::patch::find_instance(&patched, "OptFBFX_mc").expect("Video FBFX control preserved");
        assert_eq!(
            (patched_gamma.sprite, patched_gamma.x, patched_gamma.y),
            (original_gamma.sprite, original_gamma.x, original_gamma.y)
        );
        assert_eq!(
            (patched_vsync.sprite, patched_vsync.x, patched_vsync.y),
            (original_vsync.sprite, original_vsync.x, original_vsync.y)
        );
        assert_eq!(
            (patched_fbfx.sprite, patched_fbfx.x, patched_fbfx.y),
            (original_fbfx.sprite, original_fbfx.x, original_fbfx.y)
        );

        let gameplay = paragon_gui::patch::find_instance(&patched, "OptControlledCharacterTactics_mc")
            .expect("Gameplay checkbox placed");
        let ui_scale =
            paragon_gui::patch::find_instance(&patched, "Optui_scale_mc").expect("Interface UI Scale dropdown placed");
        let show_stats =
            paragon_gui::patch::find_instance(&patched, "OptShowStats_mc").expect("Debug Show stats checkbox placed");
        assert_eq!(
            gameplay.sprite, ui_scale.sprite,
            "Gameplay and Interface should share the Paragon left column"
        );
        assert_eq!(
            gameplay.sprite, show_stats.sprite,
            "Gameplay, Interface, and Debug should share the Paragon left column"
        );
        assert!(
            ui_scale.y > gameplay.y && show_stats.y > ui_scale.y,
            "Interface ({}) should sit below Gameplay ({}) and above Debug ({})",
            ui_scale.y,
            gameplay.y,
            show_stats.y
        );

        let hdr = paragon_gui::patch::find_instance(&patched, "OptHdrOutput_mc").expect("HDR toggle placed");
        let smaa = paragon_gui::patch::find_instance(&patched, "OptEnhancedSmaa_mc")
            .expect("SMAA anti-aliasing toggle placed");
        let lod_slider =
            paragon_gui::patch::find_instance(&patched, "OptLodDistance_mc").expect("LOD distance slider placed");
        let bloom_slider =
            paragon_gui::patch::find_instance(&patched, "OptEnhancedBloom_mc").expect("Bloom slider placed");
        let sharpening_slider =
            paragon_gui::patch::find_instance(&patched, "OptEnhancedSharpening_mc").expect("Sharpening slider placed");
        assert_ne!(
            gameplay.sprite, smaa.sprite,
            "Graphics should live in the opposite (right) Paragon column"
        );
        assert_eq!(hdr.sprite, smaa.sprite);
        assert_eq!(smaa.sprite, lod_slider.sprite);
        assert_eq!(smaa.sprite, bloom_slider.sprite);
        assert_eq!(smaa.sprite, sharpening_slider.sprite);
        assert!(hdr.y < smaa.y, "HDR toggle should sit above SMAA");
        assert!(
            lod_slider.y > smaa.y && bloom_slider.y > lod_slider.y && sharpening_slider.y > bloom_slider.y,
            "Graphics sliders should stack cleanly beneath the SMAA toggle"
        );
    }
}
