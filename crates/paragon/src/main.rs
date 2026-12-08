//! Paragon: Dragon Age: Origins on Bevy (dev/FEASIBILITY.md).
//!
//! For now a level viewer: `paragon [level]` shows `env/<level>` from the
//! game's files with a free camera (WASD, QE, right mouse to look).
//! PARAGON_GAME names the install, else GOG's. PARAGON_SCREENSHOT=<file.png>
//! saves one frame once the level is up and quits, for a look without a window
//! watched (PARAGON_CAMERA="x,y,z,tx,ty,tz" places the camera, in Bevy's space;
//! PARAGON_SIZE="w,h" sizes the window, to match a picture of the game's).

mod audio;
mod camera;
mod conversation;
mod coords;
mod creature;
mod frame;
mod input;
mod log_json;
mod modes;
mod movement;
mod render;
mod save;
mod transforms;
mod ui;
mod vector;
mod world;
use paragon_convert as convert;
#[cfg(feature = "remote")]
mod remote;
mod scripting;
#[cfg(test)]
mod test_support;

use bevy::camera::Exposure;
use bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use paragon_assets::{Index, Materials};
use paragon_core::app::platform::{CursorClip, WindowMessage};
use std::path::PathBuf;
use std::sync::Arc;
use world::level::{Install, LevelBounds, LevelName, MaterialDefinitions};

const GOG_INSTALL: &str = r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins";

pub(crate) fn default_game_install() -> PathBuf {
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME") {
        let mac_default = PathBuf::from(home).join("game").join("dao");
        if mac_default.exists() {
            return mac_default;
        }
    }
    PathBuf::from(GOG_INSTALL)
}

/// When the process began its work, for the load report.
#[derive(Resource)]
struct ProcessStart(std::time::Instant);

/// PARAGON_PROFILE: the load phases' table once the first frame has begun, and each frame over a quarter of a second
/// in the first minute (the pipelines compiling, the assets reaching the GPU).
fn load_report(
    mut frames: Local<u32>,
    time: Res<Time<Real>>,
    images: Res<Assets<Image>>,
    start: Res<ProcessStart>,
    mut picture_stats: ResMut<world::level::pictures::PictureStats>,
) {
    if !paragon_assets::profile::enabled() {
        return;
    }
    let at = start.0.elapsed().as_secs_f32();
    if *frames == 0 {
        info!(
            "first frame begins {at:.2} s after the index began
{}",
            paragon_assets::profile::take_report()
        );
        // What the load made, as one number: every picture's size, format and bytes, in no order; a figure's bake
        // shared with another figure's counted as often as it was asked for (world::level::pictures::PictureStats).
        let reused: Vec<&Image> = std::mem::take(&mut picture_stats.reused_bakes)
            .into_iter()
            .filter_map(|id| images.get(id))
            .collect();
        let sum = images
            .iter()
            .map(|(_, image)| image)
            .chain(reused.iter().copied())
            .fold(0u64, |sum, image| {
                sum.wrapping_add(world::level::pictures::picture_hash(image))
            });
        info!(
            "{} pictures ({} of them shared bakes asked again), hash {sum:016x}",
            images.len() + reused.len(),
            reused.len()
        );
        world::level::pictures::report_pictures(&picture_stats, "at the first frame");
    } else if time.delta_secs() > 0.25 && at < 120.0 {
        info!("frame {} took {:.2} s (at {at:.1} s)", *frames, time.delta_secs());
        info!("{}", paragon_assets::profile::take_report());
    }
    *frames += 1;
}

/// PARAGON_PROFILE: a schedule between two of the main schedule's, to time what runs between marks.
#[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Mark(&'static str);

/// Timing shared by the profiling schedules within one app.
#[derive(Resource, Default)]
struct StageTimings {
    last: Option<std::time::Instant>,
    sums: Vec<(&'static str, f64)>,
    frames: u32,
}

/// PARAGON_PROFILE: logs a main schedule that took over a quarter of a second, by the marks about it.
fn stage_marks(app: &mut App) {
    use bevy::app::{First, Last, PostUpdate, PreUpdate, Update};
    use bevy::ecs::schedule::ScheduleLabel;
    fn mark(app: &mut App, after: impl ScheduleLabel + Clone, name: &'static str) {
        app.add_schedule(Schedule::new(Mark(name)));
        app.add_systems(Mark(name), move |mut timings: ResMut<StageTimings>| {
            let StageTimings { last, sums, frames } = &mut *timings;
            let now = std::time::Instant::now();
            if let Some(before) = last.replace(now) {
                let took = now.duration_since(before).as_secs_f32();
                if took > 0.25 {
                    info!("{name} came {took:.2} s after the mark before");
                }
                match sums.iter_mut().find(|(n, _)| *n == name) {
                    Some(entry) => entry.1 += f64::from(took),
                    None => sums.push((name, f64::from(took))),
                }
                if name == "after Last" {
                    *frames += 1;
                    if *frames >= 120 {
                        let line: Vec<String> = sums
                            .iter()
                            .map(|(n, t)| format!("{n} {:.2} ms", t * 1000.0 / f64::from(*frames)))
                            .collect();
                        info!("stages, mean of {} frames: {}", *frames, line.join(", "));
                        sums.clear();
                        *frames = 0;
                    }
                }
            }
        });
        app.world_mut()
            .resource_mut::<bevy::app::MainScheduleOrder>()
            .insert_after(after, Mark(name));
    }
    app.init_resource::<StageTimings>();
    mark(app, First, "after First");
    mark(app, PreUpdate, "after PreUpdate");
    mark(app, Update, "after Update");
    mark(app, PostUpdate, "after PostUpdate");
    mark(app, Last, "after Last");
}

/// PARAGON_LOAD's load, or a new game's module load, taken by the controller before the area is built
/// (`GameModeController::Update` 0x00641F90, the switch at its head), so the area is built in the loading mode with the
/// from-a-save mark set, as a load from the game's own screens builds it. With no load asked for, nothing waits and
/// nothing changes. The switch is published as the frame's head publishes its own ([`modes::publish_switch`]).
fn take_the_load(world: &mut World) {
    if !scripting::rules::rules(world)
        .game_mode_controller()
        .has_loading_request()
    {
        return;
    }
    let switch = scripting::rules::rules_mut(world)
        .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    if let Some(switch) = switch {
        modes::publish_switch(world, switch);
    }
}

/// PARAGON_GPU: Bevy's render diagnostics, added after the render plugins that they record into.
struct GpuDiagnostics;

impl Plugin for GpuDiagnostics {
    fn build(&self, app: &mut App) {
        if std::env::var_os("PARAGON_GPU").is_some() {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
        }
    }
}

fn main() -> AppExit {
    match build_app() {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}

/// The game's app: the start's files read (a save asked for, the install, the area, the materials, the talk tables,
/// the script world), then the engine's plugins and the game's, the level's resources and the start's own, in that
/// order. An error names what the start failed on.
fn build_app() -> Result<App, String> {
    let start = Start::from_env();
    // PARAGON_LOAD=<character>/<slot>: a saved game of the original, loaded at its area (issue #20).
    let loaded = match std::env::var("PARAGON_LOAD") {
        Ok(name) => Some(save::savegame::open(&name).map_err(|e| format!("PARAGON_LOAD: {e}"))?),
        Err(_) => None,
    };
    let level = loaded
        .as_ref()
        .map(|l| l.save.campaign.entry_area.clone())
        .or_else(|| std::env::args().nth(1))
        .unwrap_or_else(|| if start.front_end { "char_stage" } else { "den000d" }.into());
    let game = std::env::var("PARAGON_GAME").map_or_else(|_| default_game_install(), PathBuf::from);
    let began = std::time::Instant::now();
    let mut options = ui::options::load();
    let index = read_install(&game, &mut options)?;
    let warm = warm_up(index.clone());
    let (level, area) = read_area(&index, level, loaded.as_ref());
    let materials = read_materials(&game)?;
    let area_grade = area_grade(&index, area.as_ref());
    // The talk tables before the world: a load reads the journal's texts (save::savegame::world_from_save).
    let talks = {
        let _phase = paragon_assets::profile::phase("Talks::new");
        conversation::dialogue::talks::Talks::new(index.clone())
    };
    let new_game = area.is_some() && !start.start_menu;
    let script_world = script_world(&game, &index, &talks, loaded.as_ref(), new_game, &options);
    if paragon_assets::profile::enabled() {
        eprintln!(
            "the app begun {:.2} s after the index began",
            began.elapsed().as_secs_f32()
        );
    }
    let mut app = App::new();
    app.insert_resource(ProcessStart(began));
    app.set_error_handler(creature::figure::entity_gone_is_not_fatal);
    // The world's clock steps at most 0.1 s a frame, as the engine's (EC::WorldTimer::Update 0x00A358F0): below 10 fps
    // its world runs slow rather than leaping. Bevy's own cap is 0.25 s; TimePlugin keeps a Time<Virtual> already
    // there.
    app.insert_resource(frame::world_clock());
    add_engine_plugins(&mut app);
    add_game_plugins(&mut app, &game);
    app.insert_resource(render::grade::AreaGradeSetting(area_grade))
        .insert_resource(Install(index.clone()))
        .insert_resource(input::ActionKeys::load(&index))
        .insert_resource(world::level::WarmUp(std::sync::Mutex::new(Some(warm))))
        .insert_resource(world::level::GameDir(game.clone()))
        .insert_resource(MaterialDefinitions(Arc::new(materials)))
        .insert_resource(LevelName(level))
        .init_resource::<LevelBounds>()
        .init_resource::<world::level::pictures::PictureStats>()
        .insert_resource(render::render_path::AreaLight {
            ambient: world::level::lights::ambient_override(),
        })
        .insert_resource(ClearColor(Color::srgb(0.35, 0.45, 0.6)))
        .insert_resource(world::level::AreaToShow(area));
    scripting::rules::rules_into(app.world_mut(), script_world);
    // The game mode's state, in the mode the script world starts in.
    app.add_plugins(modes::ModesPlugin)
        .insert_resource(talks)
        .insert_resource({
            let _phase = paragon_assets::profile::phase("Voices::from_env");
            audio::Voices::from_env(&game)
        })
        .add_systems(
            Startup,
            (
                take_the_load,
                world::level::layout::spawn_level,
                world::level::area_contents::spawn_area,
                spawn_camera,
            )
                .chain(),
        );
    insert_start(&mut app, loaded, start.start_menu);
    #[cfg(feature = "gui")]
    if let Some(movies) = start.gui_movies() {
        app.add_plugins(ui::gui::GuiPlugin(movies));
    }
    app.add_systems(Update, load_report);
    // The scripts' floaty requests, where no floaty layer takes them (ui/floaty.rs).
    app.add_systems(
        Last,
        ui::drop_floaty_requests.run_if(not(resource_exists::<ui::FloatyLayerPlayed>)),
    );
    if paragon_assets::profile::enabled() {
        add_start_marks(&mut app);
    }
    if let Some(screenshot) = ScreenshotConfig::from_env() {
        app.insert_resource(screenshot);
    }
    app.add_systems(Update, screenshot_and_quit.run_if(resource_exists::<ScreenshotConfig>));
    Ok(app)
}

/// How the game starts. The game starts at its start menu (GameModePregame shows StartMenu, DAOLib dev/GUI.md): so does
/// Paragon, run with no level named and none of the developer's shortcuts (PARAGON_LOAD, PARAGON_NEW_GAME,
/// PARAGON_GUI).
struct Start {
    /// PARAGON_GUI: the interface's movies named, where it is set.
    #[cfg(feature = "gui")]
    gui_named: Option<String>,
    /// The game starts at its start menu.
    start_menu: bool,
    /// The start menu or character creation is among the interface's movies: with no level named, the stage they are
    /// played over is char_stage, the area the game's creation screen is behind (gui_stage.rs).
    front_end: bool,
}

impl Start {
    fn from_env() -> Self {
        let shortcut = std::env::args().nth(1).is_some()
            || std::env::var_os("PARAGON_LOAD").is_some()
            || std::env::var_os("PARAGON_NEW_GAME").is_some();
        let gui_named = std::env::var("PARAGON_GUI").ok();
        let start_menu = cfg!(feature = "gui")
            && match &gui_named {
                Some(g) => g.split(',').any(|m| m.trim() == "startmenu2"),
                None => !shortcut,
            };
        let front_end = start_menu
            || gui_named
                .as_deref()
                .is_some_and(|g| g.split(',').any(|m| m.trim() == "chargen"));
        Self {
            #[cfg(feature = "gui")]
            gui_named,
            start_menu,
            front_end,
        }
    }

    /// The game's Flash movies over the frame (issue #19, Ruffle): its HUD's set ("hud") unless PARAGON_GUI names
    /// others, the start menu and creation before it when the game starts at the menu; none where PARAGON_GUI=off
    /// leaves them out for Paragon's stand-ins.
    #[cfg(feature = "gui")]
    fn gui_movies(self) -> Option<Vec<String>> {
        let movie = self.gui_named.unwrap_or_else(|| {
            if self.start_menu {
                "startmenu2,credits,chargen,hud"
            } else {
                "hud"
            }
            .to_owned()
        });
        if movie.trim() == "off" {
            return None;
        }
        // "hud" is the game's HUD: the quickbar, the portraits and the minimap.
        let movies = movie
            .split(',')
            .flat_map(|m| match m.trim() {
                "hud" => [
                    // The floaty layer (scene 0x2F, layer 0, under the rest): names, health bars, damage numbers,
                    // barks' lines, plot icons and the arrows at the edge (ui/floaty.rs, #356).
                    "floatylayer",
                    "quickbar",
                    "portraits",
                    "minimap",
                    "navbar",
                    "notifications",
                    "conversation",
                    "slideshow",
                    "inventory",
                    "characterrecord",
                    "levelup",
                    // The book the full-screen screens are read in: its backing (scene 0x3B, layer 2, under the pages)
                    // and its front (0x3C, layer 4).
                    "bookback",
                    "bookfront",
                    "tooltips",
                    "load_town",
                    "load_light",
                    "mainmenu",
                    "deathscreen",
                    "saveload",
                    "journal",
                    "map",
                    "worldmap",
                    "optionsmenu",
                    "store",
                    "partypicker",
                    "chanters",
                    "tactics",
                    "crafting",
                    "itemupgrade",
                    "fademap",
                    // The cover the party picker's exit shows (scene 0x22, ui/party.rs).
                    "load_fade",
                    "abilities",
                    "itemexamine",
                    // The plot-action bar (the HUD scene ArmyControl, 0x1C; gui_army.rs, #282).
                    "armycontrol",
                    "popuplayer",
                    // The Saving scene, layer 8 over the popups' 7 (GUI.md's scene table).
                    "savescreen",
                ]
                .map(str::to_owned)
                .to_vec(),
                other => vec![other.to_owned()],
            })
            .collect();
        Some(movies)
    }
}

/// The install's index at `game`, read with what the player's options choose before any file is: the texture quality
/// and the two languages, which are saved where they changed.
fn read_install(
    game: &std::path::Path,
    options: &mut paragon_core::gui::panels::options::Options,
) -> Result<Arc<Index>, String> {
    // The archives' directories are kept between runs (core's install::Options::cache).
    let cache = std::env::temp_dir().join("paragon-index");
    // The player's plain copies of the add-ins' archives core cannot read (DAOLib #211's archiveCopies):
    // PARAGON_ADDINS, else `%LOCALAPPDATA%\Paragonddins` where it exists. Laid out <uid>/<the archive's path,
    // full name>/<file>; made by the player outside Paragon, which only reads it.
    let addins = std::env::var_os("PARAGON_ADDINS").map(PathBuf::from).or_else(|| {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("Paragon").join("addins"))
            .filter(|d| d.is_dir())
    });
    if let Some(addins) = &addins {
        eprintln!("add-ins' archive copies from {}", addins.display());
    }
    // The player's Documents\BioWare\Dragon Age (PARAGON_DOCUMENTS names another), as the game reads it: its
    // AddIns.xml (which add-ins are enabled) and its override folder. None where it isn't there.
    let documents = paragon_assets::profile_folder().filter(|d| d.is_dir());
    // The texture quality option (VideoOptions.TexturePack, the client options' +0x4A0) before the index and any
    // picture: it chooses the textures folder (BuildTextureFolders 0x005FB800) and the mips dropped (SetTextureQuality
    // 0x00459060), given as read, unclamped (core's Options::texture_quality, EclipseGame::InitializeGraphics
    // 0x0040E4F0).
    paragon_assets::set_texture_quality(options.texture_quality());
    // The two languages, the text's (Locale, the options' +0x118: the locale folders and the talk tables) and the
    // voice's (VOLanguage, +0x140: the voice folders), as `EclipseGame::SetUpFileAliases` (0x0040F000) settles them
    // against the install before any file is read, and saves them (with the subtitles it may turn on) where they
    // changed. The campaign stays "Single Player" (core's default) until a module says otherwise.
    let settled = paragon_assets::settled_languages(
        game,
        options.locale(),
        options.vo_language(),
        &paragon_assets::setup_language(),
    );
    if options.settle_languages(&settled.locale, &settled.voice) {
        ui::options::commit(options);
    }
    paragon_assets::set_language(&settled.locale);
    paragon_assets::set_voice(&settled.voice);
    Index::build_with_copies(game, documents.as_deref(), Some(&cache), addins.as_deref())
        .map(Arc::new)
        .map_err(|e| format!("no install read at {}: {e}", game.display()))
}

/// What the shim keeps once it is asked (the merged tables, the animation trees, the table files) is asked for beside
/// the rest of the start, by drawing a creature of the core's that nothing is made of: the first creature of an area
/// took the time otherwise (issue #93). The area waits for it (world::level::spawn_area).
fn warm_up(index: Arc<Index>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        paragon_assets::profile::on_pool(|| {
            let _phase = paragon_assets::profile::phase("warm-up");
            let _ = creature::character::assemble(&index, "gen00fl_alistair");
            let _ = index.anim_clip(1, 1, 1);
        });
    })
}

/// The level to show and its area: an area (`<name>.are`) is shown on its level, with what it places (a loaded game's
/// as the save has it); any other name is a level, with no area.
fn read_area(
    index: &Index,
    level: String,
    loaded: Option<&save::savegame::LoadedGame>,
) -> (String, Option<world::area::Area>) {
    let Ok(mut area) = world::area::Area::read(index, &level) else {
        return (level, None);
    };
    // The creatures the graphics detail chooses (VideoOptions.GraphicsDetailLevel, ClientOptions +0x4F0; #438).
    let detail = render::shadow::graphics_detail();
    if let Some(saved) = loaded.and_then(|l| l.save.area(&area.tag)) {
        save::savegame::area_overlay::overlay_area(&mut area, &saved, detail);
    } else {
        area.select_creatures(detail);
    }
    info!(
        "area {}: level {}, {} creatures, {} placeables, {} waypoints",
        area.tag,
        area.layout,
        area.creatures.len(),
        area.placeables.len(),
        area.waypoints.len()
    );
    (area.layout.to_ascii_lowercase(), Some(area))
}

/// The material definitions, each material's technique chosen by the graphics detail (SelectTechnique, DAOLib #298),
/// clamped to 0 to 3 as the start-up's reader does (0x0040E4F0), as the shadow maps' size is (render/shadow.rs).
fn read_materials(game: &std::path::Path) -> Result<Materials, String> {
    let materials =
        Materials::open(game).map_err(|e| format!("no material definitions read at {}: {e}", game.display()))?;
    materials.set_detail(render::shadow::graphics_detail());
    Ok(materials)
}

/// The area's colour grade (the frame's last pass on the vanilla path): the area's own AREA_ID, or PARAGON_AREA_ID's
/// for a level shown alone (lak303d, the mage origin's tower, is 54).
fn area_grade(index: &Index, area: Option<&world::area::Area>) -> Option<render::grade::AreaGrade> {
    area.and_then(|a| a.area_id)
        .or_else(|| {
            std::env::var("PARAGON_AREA_ID")
                .ok()
                .and_then(|s| s.parse::<i32>().ok())
        })
        .and_then(|id| {
            let _phase = paragon_assets::profile::phase("render::grade::of_area");
            render::grade::of_area(index, id)
                .map_err(|e| eprintln!("area {id}: no grade: {e}"))
                .ok()
        })
}

/// The script world the game starts with: a loaded game's, its load asked for, or the campaign's, a new game's module
/// load asked for where `new_game`; its `Random` seeded and the movie mode's no-movies byte set.
fn script_world(
    game: &std::path::Path,
    index: &Index,
    talks: &conversation::dialogue::talks::Talks,
    loaded: Option<&save::savegame::LoadedGame>,
    new_game: bool,
    options: &paragon_core::gui::panels::options::Options,
) -> paragon_core::world::World {
    let mut world = if let Some(l) = loaded {
        // The saved game's load asked for (`LoadModule` 0x005D95C0), which the controller takes before the area is
        // built ([`take_the_load`]): the area's build is the load's routine, in the loading mode.
        let mut world = l.world(game, index, talks, 0.0, None);
        world.ask_game_load();
        world
    } else {
        let mut world = scripting::world_of_campaign(game, index);
        // A new game's module load asked for (`LoadModule` 0x005D95C0, a kind 8 request) where an area is built for
        // it and the start menu does not hold the module back: the controller takes it before the area is built
        // ([`take_the_load`]), so the module's start and the area's arrival are the loading mode's, as New Game's
        // are.
        if new_game {
            world.ask_new_game();
        }
        world
    };
    // The scripts' `Random` is seeded from entropy once, at launch (0x004E7510); every later world goes on from it.
    *world.random_mut() = paragon_core::random::Randoms::from_entropy();
    // The movie mode's no-movies byte, its constructor's copy of `[DebugOptions] DisableMovies` (0x006DC62D), made with
    // the controller's modes once the options are read (`GameModeController::Initialize` 0x00641870).
    world.interface_mut().movie.disabled = options.disable_movies();
    world
}

/// The engine's plugins and the window's: Bevy's (its audio and gamepads left out, the log, the renderer on Vulkan, the
/// main window), the diagnostics asked for, Bevy's picking switched off, and the platform's systems over the window.
fn add_engine_plugins(app: &mut App) {
    // PARAGON_FPS: the frame rate in the log, once a second; PARAGON_GPU: and each render pass's time on the GPU and
    // the CPU (Bevy's render diagnostics, which need the adapter's timestamp queries; the interface's own passes,
    // Ruffle's, are not among them).
    if std::env::var_os("PARAGON_FPS").is_some() || std::env::var_os("PARAGON_GPU").is_some() {
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::LogDiagnosticsPlugin::default(),
        ));
    }
    app.add_plugins(
        DefaultPlugins
            .build()
            // audio_device.rs plays in its place and survives the output going (#221).
            .disable::<bevy::audio::AudioPlugin>()
            // The game's devices are the keyboard and the mouse (`RawInputWin32::Poll` 0x008804F0): no gamepad is
            // polled.
            .disable::<bevy::gilrs::GilrsPlugin>()
            .set(bevy::log::LogPlugin {
                // Bevy warns once that a 3D camera's request for the sRGB compositing space resolves to linear;
                // frame_space.rs sets it right after.
                filter: format!("{},bevy_render::view::composition=error", bevy::log::DEFAULT_FILTER),
                // PARAGON_LOG_JSON=<file>: the log as JSON lines too, whole, for paragon/log (#86).
                custom_layer: log_json::layer,
                ..default()
            })
            // Vulkan, the backend wgpu has picked on Windows in every run (issue #93: all 876 logs kept), unless
            // WGPU_BACKEND names another. Bevy's default asks for every backend, and wgpu then makes a D3D12 device on
            // each adapter and an OpenGL context to compare them before taking Vulkan's: 0.4 s on a quiet machine, 4 to
            // 6 s when other games hold the GPU, which made the start 10 to 12 s in place of 5 to 6.
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::WgpuSettings {
                    backends: Some(bevy::render::settings::Backends::from_env().unwrap_or(
                        if cfg!(target_os = "macos") {
                            bevy::render::settings::Backends::METAL
                        } else {
                            bevy::render::settings::Backends::VULKAN
                        },
                    )),
                    // TEXADD_BORDER, which the game's states name (Sky.sta's smpCelestialBody, the shadow maps'): the
                    // pictures' samplers take it from their pass (render/state.rs's Sampler).
                    features: bevy::render::settings::WgpuFeatures::ADDRESS_MODE_CLAMP_TO_BORDER,
                    ..default()
                }
                .into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(create_main_window(window_size(), ui::options::load().vsync())),
                ..default()
            }),
    )
    .add_plugins(GpuDiagnostics)
    // Bevy's picking (input.rs says why the cursor's pick is not one of its backends) is left with nothing to do: no
    // pointer input, no hover map, and the interface's nodes asked only under a marker no camera carries.
    .insert_resource(bevy::picking::PickingSettings {
        is_enabled: false,
        ..default()
    })
    .insert_resource(bevy::picking::input::PointerInputSettings {
        is_mouse_enabled: false,
        is_touch_enabled: false,
    })
    .insert_resource(bevy::ui::picking_backend::UiPickingSettings { require_markers: true })
    .insert_resource(Platform::from_options(&ui::options::load()))
    .add_systems(First, ((on_window_message, pump_messages).chain(), on_activate_app))
    .add_systems(
        Update,
        (
            make_window_position.run_if(not(resource_exists::<WindowPositioned>)),
            start_device_window.run_if(not(resource_exists::<DeviceWindowStarted>)),
        )
            .chain(),
    );
}

/// The game's plugins, in the order the frame's systems are added in.
fn add_game_plugins(app: &mut App, game: &std::path::Path) {
    app.add_plugins(render::distortion_mask::DistortionMaskPlugin)
        .add_plugins(render::dynamic_mesh::DynamicMeshPlugin)
        .add_plugins((
            FreeCameraPlugin,
            audio::audio_device::AudioDevicePlugin,
            render::material::DaoMaterialPlugin,
            render::render_path::RenderPathPlugin,
            render::draw_order::DrawOrderPlugin,
            render::frame::FramePlugin,
            movement::walk::WalkPlugin,
            scripting::ScriptPlugin,
            creature::lookat::LookAtPlugin,
            conversation::dialogue::DialoguePlugin,
            world::transition::TransitionPlugin,
            world::interact::InteractPlugin,
            conversation::cutscene::CutscenePlugin,
            movement::follow::FollowPlugin,
            #[cfg(feature = "remote")]
            remote::ParagonRemotePlugin,
        ))
        .add_plugins((
            creature::model_lod::ModelLodPlugin,
            creature::clip_events::ClipEventsPlugin,
            creature::root_motion::RootMotionPlugin,
            creature::gore::GorePlugin,
            render::vignette::VignettePlugin,
            render::pillarbox::PillarboxPlugin,
            save::saving::SavingPlugin,
        ))
        .add_plugins(render::screenshot::ScreenshotPlugin)
        .add_plugins((
            ui::hud::HudPlugin,
            render::frame_space::FrameSpacePlugin,
            ui::video::VideoPlugin,
            creature::face::FacePlugin,
            ui::loadscreen::LoadScreenPlugin,
            render::shadow::SunShadowPlugin,
            creature::tilt::TiltPlugin,
            render::sky::SkyPlugin,
            world::doors::DoorsPlugin,
            world::rooms::RoomsPlugin,
            (
                camera::GameCameraPlugin,
                input::controls::ControlsPlugin,
                input::InputPlugin,
                input::cursor::CursorPlugin,
                render::glow::GlowPlugin,
                input::aim::AimPlugin,
            ),
            audio::SoundPlugin,
            audio::gamesound::GameSoundPlugin(game.to_path_buf()),
            render::vfx::VfxPlugin,
            render::arrows::ArrowsPlugin,
        ))
        .add_plugins(render::display_gamma::DisplayGammaPlugin)
        .add_plugins(frame::FrameOrderPlugin)
        .add_plugins(creature::clipset::ClipSetPlugin)
        .add_plugins(creature::pose_gate::PoseGatePlugin)
        .add_plugins((
            render::trails::TrailsPlugin,
            render::cloth::ClothPlugin,
            render::trees::TreesPlugin,
            camera::CameraFadePlugin,
            render::lights::SceneLightsPlugin,
            world::room_anim::RoomAnimationPlugin,
        ));
}

/// Where the game starts: a loaded game's hero where the save left it, facing as it did, its module's events and its
/// save tree; or the start menu, with no module loaded, the game's camera on and the start-up movies before it.
fn insert_start(app: &mut App, loaded: Option<save::savegame::LoadedGame>, start_menu: bool) {
    if let Some(l) = loaded {
        // The hero starts where the save left it, facing as it did.
        info!("loaded game {}", l.name);
        let h = &l.save.hero;
        app.insert_resource(world::level::StartAt(
            Some(Vec2::new(h.position[0], h.position[1])),
            Some(save::savegame::saved_objects::hero_turn(h.orientation)),
        ));
        app.insert_resource(world::level::module_events::ModuleLoaded {
            sent: false,
            held: false,
        });
        app.insert_resource(save::savegame::SaveTree::of(l.save.clone()));
        app.insert_resource(l);
    } else if start_menu {
        // No module is loaded under the start menu: New Game's LoadModule sends its events (gui.rs), and the game's
        // explore camera follows the hero creation makes.
        app.insert_resource(world::level::module_events::ModuleLoaded {
            held: true,
            ..default()
        });
        app.world_mut().resource_mut::<camera::GameCamera>().set_on(true);
        // The start-up movies ([Movies] 0 to 9 of DragonAge.ini unless DisableIntroMovies), before the menu.
        ui::video::start_up(app.world_mut());
    }
}

/// PARAGON_PROFILE: the main schedules' marks ([`stage_marks`]) and where the start's time goes outside the phases: the
/// app's plugins made, the renderer waited for, the start-up schedules run.
fn add_start_marks(app: &mut App) {
    stage_marks(app);
    let at = |start: Res<ProcessStart>| start.0.elapsed().as_secs_f32();
    app.add_systems(PreStartup, move |start: Res<ProcessStart>| {
        info!("start-up schedules begin {:.2} s after the index began", at(start));
    });
    app.add_systems(PostStartup, move |start: Res<ProcessStart>| {
        info!("start-up schedules end {:.2} s after the index began", at(start));
    });
    let start = app.world().resource::<ProcessStart>();
    info!(
        "the app's plugins built {:.2} s after the index began",
        start.0.elapsed().as_secs_f32()
    );
}

/// The main window's title, the string at 0x00AE0758: `Eclipse::PlatformWin32::CreateMainWindow` sets it with
/// `SetWindowTextW` (0x004168AD) once the window is made. The class name at 0x00AE0034, "DragonAge", which
/// `MakeWindow` (0x00413B10) creates the window with, is not what the title bar is left showing.
const MAIN_WINDOW_TITLE: &str = "Dragon Age";

/// `Eclipse::PlatformWin32::CreateMainWindow` (0x00416760): the main window, its client area `size` (the client
/// options' ResolutionWidth +0x420 by ResolutionHeight +0x430, the width given first, 0x00416814-0x00416824;
/// `window_size`) and its title [`MAIN_WINDOW_TITLE`]. `vsync` is the game's PresentationInterval (`Options::vsync`):
/// Fifo waits for the refresh, as DEFAULT does; IMMEDIATE is Bevy's AutoNoVsync.
///
/// The window `MakeWindow` (0x00413B10) makes: the style 0x80CA0000 (pushed at 0x00413BA1), WS_POPUP, WS_CAPTION,
/// WS_SYSMENU and WS_MINIMIZEBOX, with no WS_THICKFRAME and no WS_MAXIMIZEBOX: a title bar with close and minimise,
/// which cannot be resized or maximised; placed at the centre of the desktop's client rectangle. Bevy's `Centered`
/// places it first, by its client area and never past the desktop's corner; [`make_window_position`] then gives it the
/// exe's place, by its whole rectangle, once winit has made it and its frame is known. The window is always made
/// windowed, as `MakeWindow` makes it; FullScreen takes it to exclusive full screen with the device,
/// [`start_device_window`].
///
/// Left to Bevy and winit, which make the window: the Win32 class registered once (+0x5C, 0x00416794-0x004167FC), the
/// handle and the size kept on the platform (+0x48, +0x50, +0x54), and the false returned when the class or the window
/// cannot be made (0x004167F5). The options' +0x410 byte copied to the platform's +0x5F (0x00416854) is
/// [`Platform::full_screen`]. The cursors the exe loads next (`LoadCursors` 0x004158C0, at 0x004168B5) are
/// input/cursor.rs's Startup system, which needs no window handle.
pub fn create_main_window(size: UVec2, vsync: bool) -> Window {
    Window {
        title: MAIN_WINDOW_TITLE.into(),
        resolution: size.into(),
        present_mode: if vsync {
            bevy::window::PresentMode::Fifo
        } else {
            bevy::window::PresentMode::AutoNoVsync
        },
        resizable: false,
        enabled_buttons: bevy::window::EnabledButtons {
            maximize: false,
            ..default()
        },
        position: bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary),
        ..default()
    }
}

/// Marker inserted once [`make_window_position`] has centred the primary window.
#[derive(Resource)]
struct WindowPositioned;

/// Marker inserted once [`start_device_window`] has set the primary window's display mode.
#[derive(Resource)]
struct DeviceWindowStarted;

/// `MakeWindow` (0x00413B10)'s place for the primary window ([`paragon_core::app::platform::make_window_position`]),
/// set once winit has made the window: its outer size (the client and the frame and title bar winit gave it, as
/// `AdjustWindowRectEx` gives the exe's) centred on the primary monitor, the desktop window's client rectangle. Bevy's
/// `Centered` centres the client area alone and stops at the monitor's corner, so a window of the desktop's size had
/// its frame on the screen's left edge and its last columns off the right, where the screen's edge pan (`ReadInput`
/// 0x007EE515) could not reach them (#496).
fn make_window_position(
    mut commands: Commands,
    mut primary: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    let Ok((entity, mut window)) = primary.single_mut() else {
        return;
    };
    let sizes = bevy::winit::WINIT_WINDOWS.with_borrow(|winit| {
        let made = winit.get_window(entity)?;
        let desktop = made.primary_monitor()?.size().cast::<i32>();
        let outer = made.outer_size().cast::<i32>();
        Some(([desktop.width, desktop.height], [outer.width, outer.height]))
    });
    let Some((desktop, outer)) = sizes else {
        return;
    };
    commands.insert_resource(WindowPositioned);
    let [x, y] = paragon_core::app::platform::make_window_position(desktop, outer);
    window.position = bevy::window::WindowPosition::At(IVec2::new(x, y));
}

/// The device `EclipseGame::InitializeGraphics` (0x0040E4F0) makes once the window is:
/// `IGraphicsInternal::StartRenderer` (0x00529C70) asks `AcquireGraphicsDriver` (0x00865860) for one at the window's
/// size (the options' resolution, or the command line's at +0x210 and +0x214 in its place, 0x0040E5B7 to 0x0040E5CF:
/// `window_size`'s PARAGON_SIZE), windowed unless FullScreen (+0x410, the option
/// [`paragon_core::app::platform::Platform::full_screen`] holds), on the default adapter, the primary display. Core's
/// `device_window` with the start's `WindowedSize::Kept` says which window that is ([`set_device_window`]): with
/// FullScreen set, exclusive full screen at the display's mode nearest the size (#575). It waits for winit to have
/// listed the displays, as the device waits for the window. It is the window's own, made whether or not the game's
/// interface plays (it was the options screen's, which only the `gui` feature builds).
///
/// Left to winit, which makes the full-screen window as Direct3D 9's exclusive swap chain does (the display switched to
/// the mode, `ChangeDisplaySettingsExW`, and the window over the whole display): the full-screen style
/// `ApplyWindowStyle` (0x00869BD0) sets, WS_POPUP | WS_VISIBLE | WS_SYSMENU (0x90080000).
fn start_device_window(
    mut commands: Commands,
    platform: Res<Platform>,
    mut primary: Query<&mut Window, With<PrimaryWindow>>,
    monitor: Query<&bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
) {
    let (Ok(mut window), Ok(monitor)) = (primary.single_mut(), monitor.single()) else {
        return;
    };
    commands.insert_resource(DeviceWindowStarted);
    let asked = paragon_core::gui::panels::options::DisplayMode {
        width: window.resolution.physical_width(),
        height: window.resolution.physical_height(),
        windowed: !platform.0.full_screen,
    };
    let device = paragon_core::app::platform::device_window(
        asked,
        paragon_core::app::platform::WindowedSize::Kept,
        &listed_modes(monitor),
        monitor.refresh_rate_millihertz,
    );
    set_device_window(&mut window, device, asked);
}

/// The display's modes as winit lists them, for core's `device_window`.
pub(crate) fn listed_modes(monitor: &bevy::window::Monitor) -> Vec<paragon_core::gui::panels::options::ListedMode> {
    monitor
        .video_modes
        .iter()
        .map(|v| paragon_core::gui::panels::options::ListedMode {
            width: v.physical_size.x,
            height: v.physical_size.y,
            bits: v.bit_depth,
            refresh_millihertz: v.refresh_rate_millihertz,
        })
        .collect()
}

/// The window core's `device_window` answered `asked` with, given to the primary window: windowed at the back buffer's
/// size in pixels, or Bevy's exclusive full screen (`WindowMode::Fullscreen`) on the primary display at the listed
/// mode, which winit finds among the display's modes by its size, depth and rate. None (the display lists no mode of
/// the format) leaves the window as it is.
pub(crate) fn set_device_window(
    window: &mut Window,
    device: Option<paragon_core::app::platform::DeviceWindow>,
    asked: paragon_core::gui::panels::options::DisplayMode,
) {
    use bevy::window::WindowMode;
    use paragon_core::app::platform::DeviceWindow;
    match device {
        Some(DeviceWindow::Windowed { width, height }) => {
            if window.mode != WindowMode::Windowed {
                window.mode = WindowMode::Windowed;
            }
            if (window.resolution.physical_width(), window.resolution.physical_height()) != (width, height) {
                window.resolution.set_physical_resolution(width, height);
            }
        }
        Some(DeviceWindow::FullScreen(m)) => {
            info!(
                "display: full screen {}x{} at {} mHz",
                m.width, m.height, m.refresh_millihertz
            );
            window.mode = exclusive_window_mode(m);
        }
        None => warn!(
            "display: no full-screen mode of the format near {}x{}; the window kept",
            asked.width, asked.height
        ),
    }
}

/// Bevy's exclusive full screen on the primary display at a listed mode.
fn exclusive_window_mode(m: paragon_core::gui::panels::options::ListedMode) -> bevy::window::WindowMode {
    use bevy::window::{MonitorSelection, VideoMode, VideoModeSelection, WindowMode};
    WindowMode::Fullscreen(
        MonitorSelection::Primary,
        VideoModeSelection::Specific(VideoMode {
            physical_size: UVec2::new(m.width, m.height),
            bit_depth: m.bits,
            refresh_rate_millihertz: m.refresh_millihertz,
        }),
    )
}

/// The listed mode of a window made exclusive by [`exclusive_window_mode`], None for any other window.
fn exclusive_mode(mode: &bevy::window::WindowMode) -> Option<paragon_core::gui::panels::options::ListedMode> {
    use bevy::window::{VideoModeSelection, WindowMode};
    let WindowMode::Fullscreen(_, VideoModeSelection::Specific(v)) = mode else {
        return None;
    };
    Some(paragon_core::gui::panels::options::ListedMode {
        width: v.physical_size.x,
        height: v.physical_size.y,
        bits: v.bit_depth,
        refresh_millihertz: v.refresh_rate_millihertz,
    })
}

/// The Direct3D 9 runtime's part of an exclusive device across the app's focus (core's `ExclusiveDevice`, #576), which
/// winit's exclusive full screen does not do: the primary window's focus lost with the device exclusive, the display is
/// given back the desktop's mode (Bevy's `WindowMode::Windowed`, winit's `ChangeDisplaySettingsExW(NULL)`) and the
/// window minimised; the focus regained with the device lost, the window is shown again (un-minimised, where the user's
/// alt-tab or taskbar click has not already restored it) and made exclusive at the mode it was lost at, as
/// `ResetDevice` (0x0086B030) resets it with the creation parameters kept and `ApplyWindowStyle` (0x00869BD0) shows it.
/// Bevy's focus is winit's, from WM_SETFOCUS and WM_KILLFOCUS, for the one window the app has, which WM_ACTIVATEAPP's
/// change of the active app comes with.
///
/// Left to Bevy: the device's resources lost and restored around the reset (`ResetDevice`'s resetables, the textures
/// reloaded by `RecoverDevice` 0x00459400): wgpu's surface is reconfigured for the window's new size and nothing else
/// is lost.
fn on_activate_app(
    mut focused: MessageReader<bevy::window::WindowFocused>,
    mut device: Local<paragon_core::app::platform::ExclusiveDevice>,
    mut primary: Query<(Entity, &mut Window), With<PrimaryWindow>>,
) {
    use paragon_core::app::platform::ExclusiveFocus;
    let Ok((entity, mut window)) = primary.single_mut() else {
        return;
    };
    for m in focused.read().filter(|m| m.window == entity) {
        match device.on_activate_app(m.focused, exclusive_mode(&window.mode)) {
            Some(ExclusiveFocus::Leave) => {
                info!("display: focus lost in full screen, the desktop's mode given back");
                window.mode = bevy::window::WindowMode::Windowed;
                window.set_minimized(true);
            }
            Some(ExclusiveFocus::Restore(mode)) => {
                info!(
                    "display: focus regained, full screen {}x{} at {} mHz again",
                    mode.width, mode.height, mode.refresh_millihertz
                );
                window.set_minimized(false);
                window.mode = exclusive_window_mode(mode);
            }
            None => {}
        }
    }
}

/// The platform's cursor clip state ([`paragon_core::app::platform::Platform`]) as the app's resource.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Platform(pub paragon_core::app::platform::Platform);

impl Platform {
    /// The platform as `CreateMainWindow` (0x00416760) leaves it: the full-screen option read, nothing clipped yet.
    pub fn from_options(options: &paragon_core::gui::panels::options::Options) -> Self {
        Self(paragon_core::app::platform::Platform {
            full_screen: options.number("VideoOptions.FullScreen") != 0.0,
            clipped: false,
        })
    }
}

/// Bevy's grab mode for the platform's clip.
fn grab_mode(clip: CursorClip) -> CursorGrabMode {
    match clip {
        CursorClip::Confined => CursorGrabMode::Confined,
        CursorClip::None => CursorGrabMode::None,
    }
}

/// `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the cursor's part
/// ([`paragon_core::app::platform::Platform::on_window_message`]) for the primary window's messages as Bevy reports
/// them: a move or a resize, and a focus change, which winit has from WM_ACTIVATE then WM_SETFOCUS or WM_KILLFOCUS. A
/// hold let go is the orbit's ([`camera::release_cursor`]).
fn on_window_message(
    (mut moved, mut resized, mut focused): (
        MessageReader<bevy::window::WindowMoved>,
        MessageReader<bevy::window::WindowResized>,
        MessageReader<bevy::window::WindowFocused>,
    ),
    mut platform: ResMut<Platform>,
    mut camera: Option<ResMut<camera::GameCamera>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    primary: Query<Entity, With<PrimaryWindow>>,
) {
    if moved.is_empty() && resized.is_empty() && focused.is_empty() {
        return;
    }
    let mut messages = Vec::new();
    messages.extend(moved.read().map(|m| (m.window, WindowMessage::Move)));
    messages.extend(resized.read().map(|m| (m.window, WindowMessage::Size)));
    for m in focused.read() {
        if m.focused {
            messages.extend([
                (m.window, WindowMessage::Activate(true)),
                (m.window, WindowMessage::SetFocus),
            ]);
        } else {
            messages.extend([
                (m.window, WindowMessage::Activate(false)),
                (m.window, WindowMessage::KillFocus),
            ]);
        }
    }
    for (window, message) in messages {
        if !primary.contains(window) {
            continue;
        }
        let mut held = camera.as_ref().is_some_and(|c| c.cursor_held);
        let mode = platform.0.on_window_message(message, &mut held).map(grab_mode);
        if let Some(game) = camera.as_mut().filter(|c| c.cursor_held && !held) {
            camera::release_cursor(game, platform.0, &mut cursor);
        }
        let Some(mode) = mode else {
            continue;
        };
        for mut options in &mut cursor {
            if options.grab_mode != mode {
                options.grab_mode = mode;
            }
        }
    }
}

/// `Eclipse::PlatformWin32::PumpMessages` (0x004147B0), the frame's first act: the cursor's clip
/// ([`paragon_core::app::platform::Platform::pump_cursor`]) given to the primary window. The rest is Bevy's and
/// winit's, which run before the frame's schedule: the typed characters cleared (`RawInputWin32::ClearTypedInput`
/// 0x0087EE60: Bevy's keyboard messages are the frame's), the thread's messages peeked, translated and dispatched until
/// none is left (false returned), and WM_QUIT (0x12) asking the worker threads to stop
/// (`ThreadManager::RequestShutdown` 0x004BC3A0) and handing its wParam back as the exit code (true returned): winit's
/// loop exit, Bevy's `AppExit`.
fn pump_messages(
    mut platform: ResMut<Platform>,
    camera: Option<Res<camera::GameCamera>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let held = camera.is_some_and(|c| c.cursor_held);
    let Some(mode) = platform.0.pump_cursor(held).map(grab_mode) else {
        return;
    };
    for mut options in &mut cursor {
        if options.grab_mode != mode {
            options.grab_mode = mode;
        }
    }
}

/// PARAGON_SIZE="w,h", else the game's: DragonAge.ini's resolution
/// (paragon_core::gui::panels::options::Options::resolution, 0x00416760). The interface is drawn unscaled against the
/// window (NoScale) from 1024 by 768 up, and scaled down below that as the engine's view is
/// (paragon_gui::player::view_scale); measured the same as the game's at 1280 by 800 and 1920 by 1080 (the HUD and the
/// inventory), so a window of another size than the game's shows it larger or smaller only as a picture of another size
/// does.
fn window_size() -> UVec2 {
    std::env::var("PARAGON_SIZE")
        .ok()
        .and_then(|s| {
            let v: Vec<u32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            (v.len() == 2).then(|| UVec2::new(v[0], v[1]))
        })
        .unwrap_or_else(|| ui::options::load().resolution().into())
}

fn spawn_camera(mut commands: Commands, bounds: Res<LevelBounds>) {
    let placed: Option<Vec<f32>> = std::env::var("PARAGON_CAMERA")
        .ok()
        .map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect());
    let (eye, target) = if let Some([x, y, z, tx, ty, tz]) = placed.as_deref() {
        (Vec3::new(*x, *y, *z), Vec3::new(*tx, *ty, *tz))
    } else {
        // From above the box's south side, looking at its middle.
        let centre = (bounds.min + bounds.max) / 2.0;
        let size = (bounds.max - bounds.min).max_element().max(10.0);
        (centre + Vec3::new(0.0, size * 0.6, size * 0.6), centre)
    };
    commands.spawn((
        // The depth buffer is read after the main pass by da_dof (dof.rs).
        Camera3d {
            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into(),
            ..default()
        },
        // Exposure 1 (1 cd per m2 is 1.0): the game's lightmaps and colours mean what they say. The
        // rest of the camera is the render path's (render_path.rs).
        Exposure {
            ev100: (1.0f32 / 1.2).log2(),
        },
        render::render_path::PathCamera,
        // The game's vertical field of view, 60 degrees (DAOPhotoCam's play test through DAOLib's
        // dao::camera::FieldOfView; matched against a picture of the game, 2026-10-17).
        // PARAGON_FOV gives another, in degrees. Near 0.15 and far 4000, the game's in explore (its
        // projection read in play, DAOLib dao/Camera.cpp CurrentProjection); Bevy's depth is reversed
        // and infinite, so the far plane bounds only the frustum's culling.
        Projection::Perspective(PerspectiveProjection {
            fov: std::env::var("PARAGON_FOV")
                .ok()
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(60.0)
                .to_radians(),
            near: paragon_core::camera::AREA_NEAR,
            far: camera::projection::AREA_FAR,
            ..default()
        }),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        FreeCamera {
            walk_speed: 10.0,
            run_speed: 40.0,
            ..default()
        },
    ));
}

/// Startup configuration for taking a screenshot and quitting (`PARAGON_SCREENSHOT`, `PARAGON_SCREENSHOT_DELAY`).
#[derive(Resource)]
struct ScreenshotConfig {
    path: String,
    delay: f32,
}

impl ScreenshotConfig {
    fn from_env() -> Option<Self> {
        std::env::var_os("PARAGON_SCREENSHOT")?;
        let path = std::env::var("PARAGON_SCREENSHOT").unwrap_or_default();
        let delay = std::env::var("PARAGON_SCREENSHOT_DELAY")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8.0);
        Some(Self { path, delay })
    }
}

/// Saves a frame once the shaders have compiled (Bevy builds pipelines in the background and draws
/// nothing with one not ready: a frame taken early shows some materials and not others), then quits.
/// PARAGON_SCREENSHOT_DELAY is the wait in seconds, 8 unless said.
fn screenshot_and_quit(
    mut commands: Commands,
    time: Res<Time<Real>>,
    config: Res<ScreenshotConfig>,
    mut taken: Local<Option<f32>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    match *taken {
        None if now >= config.delay => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(config.path.clone()));
            *taken = Some(now);
        }
        Some(at) if now >= at + 1.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiling_marks_share_state_within_each_app() {
        let mut first = App::new();
        stage_marks(&mut first);
        let mut second = App::new();
        stage_marks(&mut second);
        first.update();
        let timings = first.world().resource::<StageTimings>();
        assert_eq!(timings.frames, 1);
        assert_eq!(timings.sums.len(), 4);
        assert!(second.world().resource::<StageTimings>().last.is_none());
        second.update();
        assert_eq!(second.world().resource::<StageTimings>().frames, 1);
        for _ in 1..120 {
            first.update();
        }
        let timings = first.world().resource::<StageTimings>();
        assert_eq!(timings.frames, 0);
        assert!(timings.sums.is_empty());
        assert_eq!(second.world().resource::<StageTimings>().frames, 1);
    }

    fn platform(full_screen: bool, clipped: bool) -> Platform {
        Platform(paragon_core::app::platform::Platform { full_screen, clipped })
    }

    /// +0x5F is `VideoOptions.FullScreen` (client options +0x410, copied by `CreateMainWindow` at 0x00416854); the
    /// option's start value is 1, so a file without it is full screen.
    #[test]
    fn full_screen_is_the_fullscreen_option_and_defaults_on() {
        let read = |text: &str| {
            Platform::from_options(&paragon_core::gui::panels::options::Options::from_texts(
                Some(text),
                None,
            ))
        };
        assert_eq!(read("[VideoOptions]\nFullScreen=0\n"), platform(false, false));
        assert_eq!(read("[VideoOptions]\nFullScreen=1\n"), platform(true, false));
        assert_eq!(read("[VideoOptions]\nResolutionWidth=800\n"), platform(true, false));
    }

    /// The system: the primary window's focus lost (WM_ACTIVATE inactive then WM_KILLFOCUS) ends the orbit's hold
    /// through ReleaseCursor (0x00414700: the cursor shown) and frees the cursor; a focus gained on full screen
    /// confines it.
    #[test]
    fn a_focus_loss_ends_the_orbits_hold_and_shows_the_cursor() {
        let mut app = App::new();
        app.add_message::<bevy::window::WindowMoved>()
            .add_message::<bevy::window::WindowResized>()
            .add_message::<bevy::window::WindowFocused>()
            .insert_resource(platform(true, true))
            .insert_resource(camera::GameCamera::default())
            .add_systems(Update, on_window_message);
        app.world_mut().resource_mut::<camera::GameCamera>().cursor_held = true;
        let window = app
            .world_mut()
            .spawn((
                Window::default(),
                CursorOptions {
                    visible: false,
                    grab_mode: CursorGrabMode::Locked,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: false });
        app.update();
        assert!(!app.world().resource::<camera::GameCamera>().cursor_held);
        let options = app.world().get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::None);
        assert!(!app.world().resource::<Platform>().0.clipped);
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: true });
        app.update();
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            CursorGrabMode::Confined
        );
        assert!(app.world().resource::<Platform>().0.clipped);
    }

    /// `CreateMainWindow` (0x00416760) makes the client area the resolution, the width first and the height second
    /// (MakeWindow 0x00413B10's arguments, pushed at 0x00416821 and 0x00416819).
    #[test]
    fn the_main_window_is_the_resolution_width_by_height() {
        let w = create_main_window(UVec2::new(1600, 900), true);
        assert_eq!((w.resolution.width(), w.resolution.height()), (1600.0, 900.0));
        // The width is not taken for the height, nor the other way round.
        let w = create_main_window(UVec2::new(700, 1000), false);
        assert_eq!((w.resolution.width(), w.resolution.height()), (700.0, 1000.0));
    }

    /// MakeWindow (0x00413B10) gives CreateWindowExW the style 0x80CA0000 (0x00413BA1): no WS_THICKFRAME (0x40000) and
    /// no WS_MAXIMIZEBOX (0x10000), so the window cannot be resized or maximised; close and minimise stay; centred.
    #[test]
    fn make_window_0x00413b10_cannot_be_resized_or_maximised() {
        let w = create_main_window(UVec2::new(1600, 900), true);
        assert!(!w.resizable);
        assert!(!w.enabled_buttons.maximize);
        assert!(w.enabled_buttons.minimize && w.enabled_buttons.close);
        assert_eq!(
            w.position,
            bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary)
        );
    }

    /// Its title is the string at 0x00AE0758 (`SetWindowTextW` at 0x004168AD), "Dragon Age", not the class name
    /// "DragonAge" (0x00AE0034) that CreateWindowExW was given; whatever the size or the vsync.
    #[test]
    fn the_main_windows_title_is_dragon_age() {
        let w = create_main_window(UVec2::new(1024, 768), false);
        assert_eq!(w.title, MAIN_WINDOW_TITLE);
        assert_eq!(w.title, "Dragon Age");
        assert_eq!(create_main_window(UVec2::new(1600, 900), true).title, MAIN_WINDOW_TITLE);
    }
}
