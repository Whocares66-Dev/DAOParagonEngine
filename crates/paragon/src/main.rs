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
mod movement;
mod render;
mod save;
mod ui;
mod world;
use paragon_convert as convert;
#[cfg(feature = "remote")]
mod remote;
#[cfg(feature = "remote")]
mod remote_input;
mod scripting;
#[cfg(test)]
mod test_support;

use bevy::camera::Exposure;
use bevy::camera_controller::free_camera::{FreeCamera, FreeCameraPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use daolib_sys::{Index, Materials};
use std::path::PathBuf;
use std::sync::Arc;
use world::level::{Install, LevelBounds, LevelName, MaterialDefinitions};

const GOG_INSTALL: &str = r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins";

/// When the process began its work, for the load report.
static PROCESS_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// PARAGON_PROFILE: the load phases' table once the first frame has begun, and each frame over a quarter of a second
/// in the first minute (the pipelines compiling, the assets reaching the GPU).
fn load_report(mut frames: Local<u32>, time: Res<Time<Real>>, images: Res<Assets<Image>>) {
    if !daolib_sys::profile::enabled() {
        return;
    }
    let at = PROCESS_START.get().map_or(0.0, |s| s.elapsed().as_secs_f32());
    if *frames == 0 {
        info!(
            "first frame begins {at:.2} s after the index began
{}",
            daolib_sys::profile::take_report()
        );
        // What the load made, as one number: every picture's size, format and bytes, in no order; a figure's bake shared
        // with another figure's counted as often as it was asked for (world::level::REUSED_BAKES).
        let reused: Vec<&Image> = std::mem::take(&mut *world::level::REUSED_BAKES.lock().unwrap())
            .into_iter()
            .filter_map(|id| images.get(id))
            .collect();
        let sum = images
            .iter()
            .map(|(_, image)| image)
            .chain(reused.iter().copied())
            .fold(0u64, |sum, image| sum.wrapping_add(world::level::picture_hash(image)));
        info!(
            "{} pictures ({} of them shared bakes asked again), hash {sum:016x}",
            images.len() + reused.len(),
            reused.len()
        );
        world::level::report_pictures("at the first frame");
    } else if time.delta_secs() > 0.25 && at < 120.0 {
        info!("frame {} took {:.2} s (at {at:.1} s)", *frames, time.delta_secs());
        info!("{}", daolib_sys::profile::take_report());
    }
    *frames += 1;
}

/// PARAGON_PROFILE: a schedule between two of the main schedule's, to time what runs between marks.
#[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct Mark(&'static str);

/// PARAGON_PROFILE: logs a main schedule that took over a quarter of a second, by the marks about it.
fn stage_marks(app: &mut App) {
    use bevy::app::{First, Last, PostUpdate, PreUpdate, Update};
    use bevy::ecs::schedule::ScheduleLabel;
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    // The steady state: each stage's average time between marks, and the frame's, logged every 120 frames.
    static SUMS: std::sync::Mutex<Vec<(&'static str, f64)>> = std::sync::Mutex::new(Vec::new());
    static FRAMES: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
    fn mark(app: &mut App, after: impl ScheduleLabel + Clone, name: &'static str) {
        app.add_schedule(Schedule::new(Mark(name)));
        app.add_systems(Mark(name), move || {
            let now = std::time::Instant::now();
            let mut last = LAST.lock().unwrap();
            if let Some(before) = last.replace(now) {
                let took = now.duration_since(before).as_secs_f32();
                if took > 0.25 {
                    info!("{name} came {took:.2} s after the mark before");
                }
                let mut sums = SUMS.lock().unwrap();
                match sums.iter_mut().find(|(n, _)| *n == name) {
                    Some(entry) => entry.1 += f64::from(took),
                    None => sums.push((name, f64::from(took))),
                }
                if name == "after Last" {
                    let mut frames = FRAMES.lock().unwrap();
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
    mark(app, First, "after First");
    mark(app, PreUpdate, "after PreUpdate");
    mark(app, Update, "after Update");
    mark(app, PostUpdate, "after PostUpdate");
    mark(app, Last, "after Last");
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
    // The game starts at its start menu (GameModePregame shows StartMenu, DAOLib dev/GUI.md): so does Paragon, run with no
    // level named and none of the developer's shortcuts (PARAGON_LOAD, PARAGON_NEW_GAME, PARAGON_GUI). With the start menu
    // or character creation among the interface's movies and no level named, the stage they are played over: char_stage,
    // the area the game's creation screen is behind (gui_stage.rs).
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
    // PARAGON_LOAD=<character>/<slot>: a saved game of the original, loaded at its area (issue #20).
    let loaded = match std::env::var("PARAGON_LOAD") {
        Ok(name) => match save::savegame::open(&name) {
            Ok(save) => Some(save::savegame::LoadedGame { name, save }),
            Err(e) => {
                eprintln!("PARAGON_LOAD: {e}");
                return AppExit::error();
            }
        },
        Err(_) => None,
    };
    let level = loaded
        .as_ref()
        .map(|l| l.save.campaign.entry_area.clone())
        .or_else(|| std::env::args().nth(1))
        .unwrap_or_else(|| if front_end { "char_stage" } else { "den000d" }.into());
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| GOG_INSTALL.into());
    // The archives' directories are kept between runs (core's install::Options::cache).
    let cache = std::env::temp_dir().join("paragon-index");
    let began = std::time::Instant::now();
    let _ = PROCESS_START.set(began);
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
    let documents = std::env::var_os("PARAGON_DOCUMENTS").map(PathBuf::from).or_else(|| {
        daolib_sys::documents_folder()
            .map(|d| d.join("BioWare").join("Dragon Age"))
            .filter(|d| d.is_dir())
    });
    // The texture quality option (VideoOptions.TexturePack, the client options' +0x4A0) before the index and any picture:
    // it chooses the textures folder (BuildTextureFolders 0x005FB800) and the mips dropped (SetTextureQuality 0x00459060),
    // given as read, unclamped (core's Options::texture_quality, EclipseGame::InitializeGraphics 0x0040E4F0).
    daolib_sys::set_texture_quality(ui::options::load().texture_quality());
    // The language the game takes from DragonAge.ini's Locale (the options' +0x118): the locale and voice folders and the
    // talk tables follow it (core's install::Options::language); en-us where the file has none. The campaign stays
    // "Single Player" (core's default) until a module says otherwise.
    if let Some(locale) = ui::options::game_value("GameOptions.Locale") {
        daolib_sys::set_language(&locale);
    }
    let index = match Index::build_with_copies(&game, documents.as_deref(), Some(&cache), addins.as_deref()) {
        Ok(index) => Arc::new(index),
        Err(e) => {
            eprintln!("no install read at {}: {e}", game.display());
            return AppExit::error();
        }
    };

    // What the shim keeps once it is asked (the merged tables, the animation trees, the table files) is asked for
    // beside the rest of the start, by drawing a creature of the core's that nothing is made of: the first creature of
    // an area took the time otherwise (issue #93). The area waits for it (world::level::spawn_area).
    let warm = {
        let (index, game) = (index.clone(), game.clone());
        std::thread::spawn(move || {
            daolib_sys::profile::on_pool(|| {
                let _phase = daolib_sys::profile::phase("warm-up");
                let _ = creature::character::assemble(&index, "gen00fl_alistair");
                let _ = index.anim_clip(1, 1, 1);
                let _ = game;
            })
        })
    };
    // An area (`<name>.are`) is shown on its level, with what it places; any other name is a level.
    let (level, area) = match world::area::Area::read(&index, &level) {
        Ok(mut area) => {
            // The creatures the graphics detail chooses (VideoOptions.GraphicsDetailLevel, ClientOptions +0x4F0; #438).
            let detail = render::shadow::graphics_detail();
            if let Some(saved) = loaded.as_ref().and_then(|l| l.save.area(&area.tag)) {
                save::savegame::overlay_area(&mut area, &saved, detail);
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
        Err(_) => (level, None),
    };

    let opened = Materials::open(&game);
    let materials = match opened {
        Ok(materials) => {
            // The technique of each material is chosen by the graphics detail (SelectTechnique, DAOLib #298), clamped
            // to 0 to 3 as the start-up's reader does (0x0040E4F0), as the shadow maps' size is (render/shadow.rs).
            materials.set_detail(render::shadow::graphics_detail());
            materials
        }
        Err(e) => {
            eprintln!("no material definitions read at {}: {e}", game.display());
            return AppExit::error();
        }
    };

    // The area's colour grade (the frame's last pass on the vanilla path): the area's own AREA_ID,
    // or PARAGON_AREA_ID's for a level shown alone (lak303d, the mage origin's tower, is 54).
    let area_grade = area
        .as_ref()
        .and_then(|a| a.area_id)
        .or_else(|| {
            std::env::var("PARAGON_AREA_ID")
                .ok()
                .and_then(|s| s.parse::<i32>().ok())
        })
        .and_then(|id| {
            let _phase = daolib_sys::profile::phase("render::grade::of_area");
            render::grade::of_area(&index, id)
                .map_err(|e| eprintln!("area {id}: no grade: {e}"))
                .ok()
        });

    // The talk tables before the world: a load reads the journal's texts (save::savegame::world_from_save).
    let talks = {
        let _phase = daolib_sys::profile::phase("Talks::new");
        conversation::dialogue::Talks::new(index.clone())
    };
    let mut script_world = match &loaded {
        Some(l) => save::savegame::world_from_save(&game, &index, &talks, &l.save, 0.0),
        None => scripting::world_of_campaign(&game, &index),
    };
    // The scripts' `Random` is seeded from entropy once, at launch (0x004E7510); every later world goes on from it.
    script_world.random = paragon_core::random::Randoms::from_entropy();
    if daolib_sys::profile::enabled() {
        eprintln!(
            "the app begun {:.2} s after the index began",
            began.elapsed().as_secs_f32()
        );
    }
    let mut app = App::new();
    app.set_error_handler(creature::figure::entity_gone_is_not_fatal);
    // The world's clock steps at most 0.1 s a frame, as the engine's (EC::WorldTimer::Update 0x00A358F0): below 10 fps
    // its world runs slow rather than leaping. Bevy's own cap is 0.25 s; TimePlugin keeps a Time<Virtual> already there.
    app.insert_resource(frame::world_clock());
    // PARAGON_FPS: the frame rate in the log, once a second; PARAGON_GPU: and each render pass's time on the GPU and the
    // CPU (Bevy's render diagnostics, which need the adapter's timestamp queries; the interface's own passes, Ruffle's, are
    // not among them).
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
            .set(bevy::log::LogPlugin {
                // Bevy warns once that a 3D camera's request for the sRGB compositing space resolves to linear;
                // frame_space.rs sets it right after.
                filter: format!("{},bevy_render::view::composition=error", bevy::log::DEFAULT_FILTER),
                ..default()
            })
            // Vulkan, the backend wgpu has picked on Windows in every run (issue #93: all 876 logs kept), unless
            // WGPU_BACKEND names another. Bevy's default asks for every backend, and wgpu then makes a D3D12 device on
            // each adapter and an OpenGL context to compare them before taking Vulkan's: 0.4 s on a quiet machine, 4 to
            // 6 s when other games hold the GPU, which made the start 10 to 12 s in place of 5 to 6.
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::WgpuSettings {
                    backends: Some(
                        bevy::render::settings::Backends::from_env()
                            .unwrap_or(bevy::render::settings::Backends::VULKAN),
                    ),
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
    .insert_resource(Platform::from_options(&ui::options::load()))
    .add_systems(First, (on_window_message, pump_messages).chain())
    .add_plugins(render::distortion_mask::DistortionMaskPlugin)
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
        creature::node_events::NodeEventsPlugin,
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
        audio::gamesound::GameSoundPlugin(game.clone()),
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
        render::figure_light::FigureLightPlugin,
        render::lamp_flicker::LampFlickerPlugin,
        world::room_anim::RoomAnimationPlugin,
    ))
    .insert_resource(render::grade::AreaGradeSetting(area_grade))
    .insert_resource(Install(index.clone()))
    .insert_resource(input::ActionKeys::load(&index))
    .insert_resource(world::level::WarmUp(std::sync::Mutex::new(Some(warm))))
    .insert_resource(world::level::GameDir(game.clone()))
    .insert_resource(MaterialDefinitions(Arc::new(materials)))
    .insert_resource(LevelName(level))
    .init_resource::<LevelBounds>()
    .insert_resource(render::render_path::AreaLight {
        ambient: world::level::ambient_override(),
    })
    .insert_resource(ClearColor(Color::srgb(0.35, 0.45, 0.6)))
    .insert_resource(world::level::AreaToShow(area))
    .insert_resource(scripting::ScriptWorld(script_world))
    .insert_resource(talks)
    .insert_resource({
        let _phase = daolib_sys::profile::phase("Voices::from_env");
        audio::Voices::from_env(&game)
    })
    .add_systems(
        Startup,
        (world::level::spawn_level, world::level::spawn_area, spawn_camera).chain(),
    );
    if let Some(l) = loaded {
        // The hero starts where the save left it, facing as it did.
        info!("loaded game {}", l.name);
        let h = &l.save.hero;
        app.insert_resource(world::level::StartAt(
            Some(Vec2::new(h.position[0], h.position[1])),
            Some(Quat::from_rotation_z(
                save::savegame::facing_of(h.orientation).to_radians(),
            )),
        ));
        app.insert_resource(world::level::ModuleLoaded {
            sent: false,
            from_save: true,
            held: false,
        });
        app.insert_resource(save::savegame::SaveTree::of(l.save.clone()));
        app.insert_resource(l);
    } else if start_menu {
        // No module is loaded under the start menu: New Game's LoadModule sends its events (gui.rs), and the game's explore
        // camera follows the hero creation makes.
        app.insert_resource(world::level::ModuleLoaded {
            held: true,
            ..default()
        });
        app.world_mut().resource_mut::<camera::GameCamera>().set_on(true);
        // The start-up movies ([Movies] 0 to 9 of DragonAge.ini unless DisableIntroMovies), before the menu.
        ui::video::start_up(app.world_mut());
    }
    // The game's Flash movies over the frame (issue #19, Ruffle): its HUD's set ("hud") unless PARAGON_GUI names
    // others, the start menu and creation before it when the game starts at the menu; PARAGON_GUI=off leaves them out
    // for Paragon's stand-ins.
    #[cfg(feature = "gui")]
    if let movie = gui_named.unwrap_or_else(|| {
        if start_menu {
            "startmenu2,credits,chargen,hud"
        } else {
            "hud"
        }
        .to_owned()
    }) && movie.trim() != "off"
    {
        // "hud" is the game's HUD: the quickbar, the portraits and the minimap.
        let movies = movie
            .split(',')
            .flat_map(|m| match m.trim() {
                "hud" => [
                    // The floaty layer (scene 0x2F, layer 0, under the rest): names, health bars, damage numbers, barks'
                    // lines, plot icons and the arrows at the edge (ui/floaty.rs, #356).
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
        app.add_plugins(ui::gui::GuiPlugin(movies));
    }
    app.add_systems(Update, load_report);
    // The scripts' floaty requests, where no floaty layer takes them (ui/floaty.rs).
    app.add_systems(
        Last,
        ui::drop_floaty_requests.run_if(not(resource_exists::<ui::FloatyLayerPlayed>)),
    );
    app.add_systems(
        Last,
        ui::drop_movie_calls.run_if(not(resource_exists::<ui::PortraitsPlayed>)),
    );
    if daolib_sys::profile::enabled() {
        stage_marks(&mut app);
        // Where the start's time goes outside the phases: the app's plugins made, the renderer waited for, the start-up
        // schedules run.
        let at = || PROCESS_START.get().map_or(0.0, |s| s.elapsed().as_secs_f32());
        app.add_systems(PreStartup, move || {
            info!("start-up schedules begin {:.2} s after the index began", at())
        });
        app.add_systems(PostStartup, move || {
            info!("start-up schedules end {:.2} s after the index began", at())
        });
        info!("the app's plugins built {:.2} s after the index began", at());
    }
    app.add_systems(
        Update,
        screenshot_and_quit.run_if(|| std::env::var_os("PARAGON_SCREENSHOT").is_some()),
    )
    .run()
}

/// The main window's title, the string at 0x00AE0758: `Eclipse::PlatformWin32::CreateMainWindow` sets it with
/// `SetWindowTextW` (0x004168AD) once the window is made. The class name at 0x00AE0034, "DragonAge", which
/// `MakeWindow` (0x00413B10) creates the window with, is not what the title bar is left showing.
const MAIN_WINDOW_TITLE: &str = "Dragon Age";

/// `Eclipse::PlatformWin32::CreateMainWindow` (0x00416760): the main window, its client area `size` (the client options'
/// ResolutionWidth +0x420 by ResolutionHeight +0x430, the width given first, 0x00416814-0x00416824; `window_size`) and
/// its title [`MAIN_WINDOW_TITLE`]. `vsync` is the game's PresentationInterval (`Options::vsync`): Fifo waits for the
/// refresh, as DEFAULT does; IMMEDIATE is Bevy's AutoNoVsync.
///
/// Left to Bevy and winit, which make the window: the Win32 class registered once (+0x5C, 0x00416794-0x004167FC), the
/// handle and the size kept on the platform (+0x48, +0x50, +0x54), and the false returned when the class or the window
/// cannot be made (0x004167F5). The options' +0x410 byte copied to the platform's +0x5F (0x00416854) is
/// [`Platform::full_screen`]. The cursors the exe loads next (`LoadCursors` 0x004158C0, at 0x004168B5) are input/cursor.rs's Startup
/// system, which needs no window handle.
pub fn create_main_window(size: UVec2, vsync: bool) -> Window {
    Window {
        title: MAIN_WINDOW_TITLE.into(),
        resolution: size.into(),
        present_mode: if vsync {
            bevy::window::PresentMode::Fifo
        } else {
            bevy::window::PresentMode::AutoNoVsync
        },
        ..default()
    }
}

/// The platform's cursor clip state (`Eclipse::PlatformWin32`): `full_screen`, the +0x5F byte that `CreateMainWindow`
/// (0x00416760, 0x00416854) copies from the client options' +0x410, `VideoOptions.FullScreen` (its name given at
/// `CClientOptions::CClientOptions` 0x005E7DD0); `clipped`, the +0x5D byte that `ClipCursorToWindow` (0x00413900) sets and
/// `UnclipCursor` (0x004139A0) clears. The cursor held by the orbit (the platform's +0x5E, set by slot 13 0x00414630) is
/// the camera's `cursor_held`.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub full_screen: bool,
    pub clipped: bool,
}

impl Platform {
    /// The platform as `CreateMainWindow` (0x00416760) leaves it: the full-screen option read, nothing clipped yet.
    pub fn from_options(options: &ui::options::Options) -> Self {
        Self {
            full_screen: options.number("VideoOptions.FullScreen") != 0.0,
            clipped: false,
        }
    }

    /// `Eclipse::PlatformWin32::ClipCursorToWindow` (0x00413900, the platform's vtable +0x2C): the cursor clipped to the
    /// window's client area (the window's rect less half the width's border on each side and below, and the client's height
    /// above that, 0x00413927-0x00413959: winit's Confined), unless the cursor is held, when the clip is kept for the
    /// hold's release in place of being applied (+0x5E, 0x0041395B: +0x34 to +0x40 written). The clip is marked set
    /// either way (+0x5D). The grab mode to apply, if any.
    pub fn clip_cursor_to_window(&mut self, held: bool) -> Option<CursorGrabMode> {
        self.clipped = true;
        (!held).then_some(CursorGrabMode::Confined)
    }

    /// `Eclipse::PlatformWin32::UnclipCursor` (0x004139A0, the platform's vtable +0x30): a clip of the platform's own (+0x5D)
    /// is let go (`ClipCursor(NULL)`) unless the cursor is held (+0x5E), and marked gone either way; with none, nothing. The
    /// grab mode to apply, if any.
    pub fn unclip_cursor(&mut self, held: bool) -> Option<CursorGrabMode> {
        if !self.clipped {
            return None;
        }
        self.clipped = false;
        (!held).then_some(CursorGrabMode::None)
    }

    /// The cursor's part of `PumpMessages` (0x004147B0): the window's clip made again each frame when the platform is full
    /// screen (+0x5F set: vtable +0x2C, [`Self::clip_cursor_to_window`]), let go when it is not (+0x30,
    /// [`Self::unclip_cursor`]), 0x004147CB-0x004147DD.
    pub fn pump_cursor(&mut self, held: bool) -> Option<CursorGrabMode> {
        if self.full_screen {
            self.clip_cursor_to_window(held)
        } else {
            self.unclip_cursor(held)
        }
    }

    /// The cursor's part of `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the window procedure, for `message`.
    /// `held` is the orbit's hold (+0x5E), let go here when the window is deactivated. The grab mode to apply, if any.
    ///
    /// - WM_MOVE (3), WM_SIZE (5) and WM_SETFOCUS (7): the cursor clipped to the window when full screen (+0x5F, vtable
    ///   +0x2C, 0x00414B70-0x00414B81), else nothing. WM_CREATE (1) shares the case and does nothing: it comes from
    ///   inside `MakeWindow`, before `CreateMainWindow` copies the option to +0x5F (0x00416854).
    /// - WM_ACTIVATE (6) to active: the same, the client options being there (0x00414A47-0x00414A5D, always here).
    /// - WM_ACTIVATE to inactive (wParam 0): the hold let go (vtable +0x38, `ReleaseCursor` 0x00414700, 0x00414A1D),
    ///   then the platform's clip let go (+0x30, `UnclipCursor` 0x004139A0, 0x00414A26).
    /// - WM_KILLFOCUS (8): the platform's clip let go (+0x30, 0x00414B8A).
    pub fn on_window_message(&mut self, message: WindowMessage, held: &mut bool) -> Option<CursorGrabMode> {
        match message {
            WindowMessage::Move | WindowMessage::Size | WindowMessage::SetFocus | WindowMessage::Activate(true) => {
                self.full_screen.then(|| self.clip_cursor_to_window(*held)).flatten()
            }
            WindowMessage::Activate(false) => {
                // ReleaseCursor gives back the clip kept for the hold, or none (0x00414709-0x00414717), and shows the
                // cursor; UnclipCursor, the hold gone, then lets go of the platform's own clip.
                let released = std::mem::take(held);
                self.unclip_cursor(false).or(released.then_some(CursorGrabMode::None))
            }
            WindowMessage::KillFocus => self.unclip_cursor(*held),
        }
    }
}

/// The window messages whose handling in `OnWindowMessage` (0x00414970) touches the cursor's clip
/// ([`Platform::on_window_message`]). The rest of the window procedure:
///
/// - WM_MOUSEMOVE (0x200) and WM_MOUSELEAVE (0x2A3), the cursor point kept on the raw input device:
///   [`input::bindings::held_cursor_point`].
/// - WM_ACTIVATEAPP (0x1C)'s active byte (+0x61, 0x00414B4E, 0x00414B65): [`audio::audio_device::AppActive`].
/// - Bevy's and winit's, which own the window procedure here: WM_KEYDOWN and WM_KEYUP queued as key events
///   (`QueueKeyEvent` 0x00414860; Bevy's key messages, input/bindings.rs), WM_CHAR's characters other than 0 added to
///   the typed ones (0x00414D9F-0x00414DB3; Bevy's key text, `paragon_gui::keys::typed_characters`), the mouse captured
///   from the left button's press to its release (0x00414F82, 0x00414FB1), the cursor known to be in the client area
///   (+0x9C and the device's +0x178, set at WM_NCHITTEST's first client hit 0x00414A81-0x00414AC0 with the leave
///   tracked, cleared at WM_MOUSELEAVE: the window's cursor being there), the device's +0x29 set on activation
///   (0x00414A43), for which `PollKeyboard` (0x0087FCF0) drops that poll's keys and releases the held ones (Bevy
///   releases them as the focus goes), WM_DESTROY's `PostQuitMessage(0)` (0x004149F5; Bevy's exit when the window is
///   closed), and `DefWindowProcW` for the rest.
///
/// Left, each for its reason:
///
/// - The developer console (WM_CHAR 0x00414C90-0x00414D95: the character at 0x00AF02C0 pushes the "Console" input
///   mode and sets the game's +0x1EE, every character goes to the console's slot +0xC, Enter or a newline pops the
///   mode, and an open console keeps the characters from the typed ones; WM_KEYDOWN 0x00414C19-0x00414C3D: the up
///   and down arrows to its slot +0x18). All of WM_CHAR's part is behind the game's +0x270 byte, which only the
///   command line's option at 0x00ADEB3C sets (`ProcessCommandLineOption` 0x00404B10, 0x00404F56); Paragon takes no
///   such option and has no console object (crates/core/src/interface/console.rs runs its commands only), so the
///   console is never open and every character other than 0 is a typed one.
/// - Alt+Enter (WM_SYSKEYUP 0x105 with VK_RETURN, 0x00414E76-0x00414EE4): `VideoOptions.FullScreen` (+0x410) turned
///   over and `CommitOptionsMessage` sent to the client options. Paragon's window is always windowed and no change of
///   the mode is applied (ui/options.rs), so turning the option over would only confine the cursor
///   ([`Platform::full_screen`]) in a window that stays one.
/// - The print-screen key's hot key (`RegisterHotKey` on activation, 0x00414B48, dropped on deactivation, 0x00414B5F;
///   WM_HOTKEY 0x312 the press of key 0xB7, 0x00415019-0x004150B6, and WM_KEYUP with VK_SNAPSHOT its release,
///   0x00414DD4-0x00414E4E, both through `SetPendingEvent` 0x00413840): a system hot key is a native call Paragon
///   does not make; the key's press and release are Bevy's, as every key's.
/// - WM_SYSCOMMAND's SC_KEYMENU (0xF100) swallowed (0x00414F6B) and WM_ERASEBKGND (0x14) swallowed while the game's
///   +0x1F0 is set (0x00414B9A): winit's window procedure, which Paragon cannot reach without native code.
/// - WM_NCHITTEST's first client hit also sets the window class's cursor (`SetCursor` of +0x90, 0x00414A9E) and asks
///   for the "standard" one (slot +0x3C, `SetCursorByName` 0x00415490, 0x00414AE3): input/cursor.rs asks for the
///   frame's cursor every frame, which the exe's modes do too, so the one set here lasts no longer than the frame.
/// - WM_COPYDATA (0x4A) of type 1, the content installer's completion handed to
///   `OnlineFeatures::HandleContentInstallerComplete` (0x004790D0): Paragon has no content installer to send it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMessage {
    /// WM_MOVE (3).
    Move,
    /// WM_SIZE (5).
    Size,
    /// WM_ACTIVATE (6): active (wParam not 0) or not.
    Activate(bool),
    /// WM_SETFOCUS (7).
    SetFocus,
    /// WM_KILLFOCUS (8).
    KillFocus,
}

/// `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the cursor's part ([`Platform::on_window_message`]) for the
/// primary window's messages as Bevy reports them: a move or a resize, and a focus change, which winit has from WM_ACTIVATE
/// then WM_SETFOCUS or WM_KILLFOCUS. A hold let go is the orbit's ([`camera::release_cursor`]).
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
        let mode = platform.on_window_message(message, &mut held);
        if let Some(game) = camera.as_mut().filter(|c| c.cursor_held && !held) {
            camera::release_cursor(game, &mut cursor);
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

/// `Eclipse::PlatformWin32::PumpMessages` (0x004147B0), the frame's first act: the cursor's clip ([`Platform::pump_cursor`])
/// given to the primary window. The rest is Bevy's and winit's, which run before the frame's schedule: the typed
/// characters cleared (`RawInputWin32::ClearTypedInput` 0x0087EE60: Bevy's keyboard messages are the frame's), the
/// thread's messages peeked, translated and dispatched until none is left (false returned), and WM_QUIT (0x12) asking the
/// worker threads to stop (`ThreadManager::RequestShutdown` 0x004BC3A0) and handing its wParam back as the exit code
/// (true returned): winit's loop exit, Bevy's `AppExit`.
fn pump_messages(
    mut platform: ResMut<Platform>,
    camera: Option<Res<camera::GameCamera>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let held = camera.is_some_and(|c| c.cursor_held);
    let Some(mode) = platform.pump_cursor(held) else {
        return;
    };
    for mut options in &mut cursor {
        if options.grab_mode != mode {
            options.grab_mode = mode;
        }
    }
}

/// PARAGON_SIZE="w,h", else the game's: DragonAge.ini's resolution (ui::options::Options::resolution, 0x00416760). The
/// interface is drawn unscaled against the window (NoScale) from 1024 by 768 up, and scaled down below that as the
/// engine's view is (paragon_gui::player::view_scale); measured the same as the game's at 1280 by 800 and 1920 by 1080
/// (the HUD and the inventory), so a window of another size than the game's shows it larger or smaller only as a
/// picture of another size does.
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
    let (eye, target) = match placed.as_deref() {
        Some([x, y, z, tx, ty, tz]) => (Vec3::new(*x, *y, *z), Vec3::new(*tx, *ty, *tz)),
        // From above the box's south side, looking at its middle.
        _ => {
            let centre = (bounds.min + bounds.max) / 2.0;
            let size = (bounds.max - bounds.min).max_element().max(10.0);
            (centre + Vec3::new(0.0, size * 0.6, size * 0.6), centre)
        }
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
            near: camera::projection::AREA_NEAR,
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

/// Saves a frame once the shaders have compiled (Bevy builds pipelines in the background and draws
/// nothing with one not ready: a frame taken early shows some materials and not others), then quits.
/// PARAGON_SCREENSHOT_DELAY is the wait in seconds, 8 unless said.
fn screenshot_and_quit(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut taken: Local<Option<f32>>,
    mut exit: MessageWriter<AppExit>,
) {
    let delay: f32 = std::env::var("PARAGON_SCREENSHOT_DELAY")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8.0);
    let now = time.elapsed_secs();
    match *taken {
        None if now >= delay => {
            let path = std::env::var("PARAGON_SCREENSHOT").unwrap_or_default();
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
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

    fn platform(full_screen: bool, clipped: bool) -> Platform {
        Platform { full_screen, clipped }
    }

    /// Full screen (+0x5F set): `PumpMessages` (0x004147D5) calls vtable +0x2C, `ClipCursorToWindow` 0x00413900, which
    /// clips the cursor to the window's client area (0x0041398E) and marks the clip (+0x5D, 0x00413995).
    #[test]
    fn full_screen_confines_the_cursor_to_the_window_each_frame() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(false), Some(CursorGrabMode::Confined));
        assert!(p.clipped);
        // Every frame again, not only the first.
        assert_eq!(p.pump_cursor(false), Some(CursorGrabMode::Confined));
        assert!(p.clipped);
    }

    /// With the cursor held (+0x5E), `ClipCursorToWindow` keeps the rect for the hold's release (0x00413971) and applies
    /// no clip, but still marks it (+0x5D, 0x0041397E).
    #[test]
    fn full_screen_with_the_cursor_held_applies_no_clip_but_marks_it() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        assert!(p.clipped);
    }

    /// Not full screen: vtable +0x30, `UnclipCursor` 0x004139A0, lets go of the platform's own clip (`ClipCursor(NULL)`)
    /// and clears the mark.
    #[test]
    fn windowed_lets_go_of_the_platforms_clip() {
        let mut p = platform(false, true);
        assert_eq!(p.pump_cursor(false), Some(CursorGrabMode::None));
        assert!(!p.clipped);
    }

    /// Not full screen, the cursor held: `UnclipCursor` releases nothing (the `CMP [+0x5E]` skips `ClipCursor`), so the
    /// orbit's lock stays, but the mark is cleared.
    #[test]
    fn windowed_with_the_cursor_held_keeps_the_hold_and_clears_the_mark() {
        let mut p = platform(false, true);
        assert_eq!(p.pump_cursor(true), None);
        assert!(!p.clipped);
    }

    /// Not full screen and nothing clipped by the platform: `UnclipCursor` does nothing, so a frame does not touch the
    /// cursor's grab (a grab made elsewhere is not released).
    #[test]
    fn windowed_with_nothing_clipped_leaves_the_cursor_alone() {
        let mut p = platform(false, false);
        assert_eq!(p.pump_cursor(false), None);
        assert_eq!(p.pump_cursor(true), None);
        assert!(!p.clipped);
    }

    /// +0x5F is `VideoOptions.FullScreen` (client options +0x410, copied by `CreateMainWindow` at 0x00416854); the option's
    /// start value is 1, so a file without it is full screen.
    #[test]
    fn full_screen_is_the_fullscreen_option_and_defaults_on() {
        let read = |text: &str| Platform::from_options(&ui::options::Options::from_texts(Some(text), None));
        assert_eq!(read("[VideoOptions]\nFullScreen=0\n"), platform(false, false));
        assert_eq!(read("[VideoOptions]\nFullScreen=1\n"), platform(true, false));
        assert_eq!(read("[VideoOptions]\nResolutionWidth=800\n"), platform(true, false));
    }

    /// The hold and the clip together: a clip marked during a hold is applied on the first frame after the hold ends, and
    /// a windowed frame after a full-screen clip lets it go once only.
    #[test]
    fn a_clip_marked_while_held_is_applied_once_the_hold_ends() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        assert_eq!(p.pump_cursor(false), Some(CursorGrabMode::Confined));
        p.full_screen = false;
        assert_eq!(p.pump_cursor(false), Some(CursorGrabMode::None));
        assert_eq!(p.pump_cursor(false), None);
    }

    /// WM_MOVE, WM_SIZE and WM_SETFOCUS on a full-screen platform: vtable +0x2C (0x00414B70-0x00414B81), the cursor
    /// confined to the window and the clip marked; held, the clip marked but not applied.
    #[test]
    fn move_size_and_set_focus_clip_the_cursor_when_full_screen() {
        for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
            let mut p = platform(true, false);
            let mut held = false;
            assert_eq!(
                p.on_window_message(message, &mut held),
                Some(CursorGrabMode::Confined),
                "{message:?}"
            );
            assert!(p.clipped, "{message:?}");
            let mut p = platform(true, false);
            let mut held = true;
            assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
            assert!(p.clipped && held, "{message:?}");
        }
    }

    /// The same messages on a windowed platform: 0x00414B74 returns at once, nothing clipped or let go.
    #[test]
    fn move_size_and_set_focus_do_nothing_when_windowed() {
        for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
            for clipped in [false, true] {
                let mut p = platform(false, clipped);
                let mut held = false;
                assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
                assert_eq!(p, platform(false, clipped), "{message:?}");
            }
        }
    }

    /// WM_ACTIVATE to active: full screen, vtable +0x2C (0x00414A5D); windowed, nothing (0x00414A54).
    #[test]
    fn activation_clips_the_cursor_only_when_full_screen() {
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(true), &mut held),
            Some(CursorGrabMode::Confined)
        );
        assert!(p.clipped);
        let mut p = platform(false, false);
        assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
        assert!(!p.clipped);
        // Activation never ends a hold.
        let mut p = platform(true, false);
        let mut held = true;
        assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
        assert!(held && p.clipped);
    }

    /// WM_ACTIVATE to inactive: ReleaseCursor (+0x38, 0x00414A1D) ends the hold, then UnclipCursor (+0x30, 0x00414A26),
    /// the hold gone, lets go of the platform's clip: the cursor free and both marks cleared.
    #[test]
    fn deactivation_ends_the_hold_then_lets_go_of_the_clip() {
        for (full_screen, clipped) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut p = platform(full_screen, clipped);
            let mut held = true;
            assert_eq!(
                p.on_window_message(WindowMessage::Activate(false), &mut held),
                Some(CursorGrabMode::None)
            );
            assert!(!held && !p.clipped);
            assert_eq!(p.full_screen, full_screen, "the option is not touched");
        }
        // Not held but clipped: the clip alone let go.
        let mut p = platform(true, true);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(false), &mut held),
            Some(CursorGrabMode::None)
        );
        assert!(!p.clipped);
    }

    /// WM_ACTIVATE to inactive with nothing held and nothing clipped: ReleaseCursor's +0x5E test (0x00414703) and
    /// UnclipCursor's +0x5D test both do nothing, so the grab is left as it is.
    #[test]
    fn deactivation_with_nothing_held_or_clipped_leaves_the_cursor_alone() {
        for full_screen in [false, true] {
            let mut p = platform(full_screen, false);
            let mut held = false;
            assert_eq!(p.on_window_message(WindowMessage::Activate(false), &mut held), None);
            assert_eq!(p, platform(full_screen, false));
        }
    }

    /// WM_KILLFOCUS: +0x30 alone (0x00414B8A): the clip mark cleared, the clip let go unless held, the hold kept.
    #[test]
    fn kill_focus_lets_go_of_the_clip_but_not_the_hold() {
        let mut p = platform(true, true);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::KillFocus, &mut held),
            Some(CursorGrabMode::None)
        );
        assert!(!p.clipped);
        let mut p = platform(true, true);
        let mut held = true;
        assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
        assert!(held && !p.clipped);
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
    }

    /// A deactivation does not stop the frame's clip: on full screen, the next `PumpMessages` (0x004147B0) clips again.
    #[test]
    fn the_next_full_screen_frame_clips_again_after_a_deactivation() {
        let mut p = platform(true, true);
        let mut held = true;
        p.on_window_message(WindowMessage::Activate(false), &mut held);
        p.on_window_message(WindowMessage::KillFocus, &mut held);
        assert!(!p.clipped);
        assert_eq!(p.pump_cursor(held), Some(CursorGrabMode::Confined));
        assert!(p.clipped);
    }

    /// The system: the primary window's focus lost (WM_ACTIVATE inactive then WM_KILLFOCUS) ends the orbit's hold through
    /// ReleaseCursor (0x00414700: the cursor shown) and frees the cursor; a focus gained on full screen confines it.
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
        assert!(!app.world().resource::<Platform>().clipped);
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: true });
        app.update();
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            CursorGrabMode::Confined
        );
        assert!(app.world().resource::<Platform>().clipped);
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
