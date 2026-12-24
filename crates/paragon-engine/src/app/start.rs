use crate::{conversation, creature, render, save, scripting, ui, world};
use bevy::prelude::*;
use paragon_assets::{Index, Materials};
use std::path::PathBuf;
use std::sync::Arc;

/// How the game starts. The game starts at its start menu (GameModePregame shows StartMenu, DAOLib dev/GUI.md): so does
/// Paragon, run with no level named and none of the developer's shortcuts (PARAGON_LOAD, PARAGON_NEW_GAME,
/// PARAGON_GUI).
pub(super) struct Start {
    /// PARAGON_GUI: the interface's movies named, where it is set.
    #[cfg(feature = "gui")]
    gui_named: Option<String>,
    /// The game starts at its start menu.
    pub(super) start_menu: bool,
    /// The start menu or character creation is among the interface's movies: with no level named, the stage they are
    /// played over is char_stage, the area the game's creation screen is behind (gui_stage.rs).
    pub(super) front_end: bool,
}

impl Start {
    pub(super) fn new(settings: &crate::settings::Settings) -> Self {
        let shortcut =
            std::env::args().nth(1).is_some() || settings.startup.load.is_some() || settings.startup.new_game.is_some();
        let gui_named = settings.gui.movies.clone();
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
    pub(super) fn gui_movies(self) -> Option<Vec<String>> {
        let movie = self.gui_named.unwrap_or_else(|| {
            if self.start_menu {
                "startmenu2,newgame,credits,prccontentmanager,chargen,hud"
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
                    "battlemenu",
                    "radialquickbar",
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
                    "guicommunityfeatures",
                    "guiachievementunlocked",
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
pub(super) fn read_install(
    game: &std::path::Path,
    options: &mut paragon_core::gui::panels::options::Options,
    settings: &crate::settings::Settings,
) -> Result<Arc<Index>, String> {
    // The archives' directories are kept between runs (core's install::Options::cache).
    let cache = std::env::temp_dir().join("paragon-index");
    // The player's plain copies of the add-ins' archives core cannot read (DAOLib #211's archiveCopies):
    // PARAGON_ADDINS, else `%LOCALAPPDATA%\Paragonddins` where it exists. Laid out <uid>/<the archive's path,
    // full name>/<file>; made by the player outside Paragon, which only reads it.
    let addins = settings.startup.addins.clone().or_else(|| {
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
    let installed = paragon_core::app::language::installed_code(paragon_assets::setup_language);
    let settled = paragon_assets::settled_languages(
        game,
        options.locale(),
        options.vo_language(),
        paragon_core::app::language::locale_name(&installed).unwrap_or_default(),
    );
    if options.settle_languages(&settled.locale, &settled.voice) {
        ui::options::commit_to(options, settings.options_file.as_deref());
    }
    paragon_assets::set_language(&settled.locale);
    paragon_assets::set_voice(&settled.voice);
    let mut i18n_dirs = Vec::new();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    if let Some(dir) = exe_dir.as_deref() {
        i18n_dirs.push(dir);
    }
    let paragon_profile_dir = documents.as_deref().map(|d| d.join("Paragon"));
    if let Some(dir) = paragon_profile_dir.as_deref() {
        i18n_dirs.push(dir);
    }
    paragon_core::i18n::set_locale(&settled.locale, &i18n_dirs);
    Index::build_with_copies(game, documents.as_deref(), Some(&cache), addins.as_deref())
        .map(Arc::new)
        .map_err(|e| format!("no install read at {}: {e}", game.display()))
}

/// What the shim keeps once it is asked (the merged tables, the animation trees, the table files) is asked for beside
/// the rest of the start, by drawing a creature of the core's that nothing is made of: the first creature of an area
/// took the time otherwise (issue #93). The area waits for it (world::level::spawn_area).
pub(super) fn warm_up(index: Arc<Index>) -> std::thread::JoinHandle<()> {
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
pub(super) fn read_area(
    index: &Index,
    level: String,
    loaded: Option<&save::savegame::LoadedGame>,
    settings: &crate::settings::Settings,
) -> (String, Option<world::area::Area>) {
    let Ok(mut area) = world::area::Area::read(index, &level) else {
        return (level, None);
    };
    // The creatures the graphics detail chooses (VideoOptions.GraphicsDetailLevel, ClientOptions +0x4F0; #438).
    let detail = render::shadow::graphics_detail_from(settings.options_file.as_deref());
    let saved = loaded.and_then(|l| l.save.area(&area.tag));
    let raw = saved.and_then(|_| loaded.and_then(|l| l.raw.clone()));
    area.apply_saved_or_select(saved, raw, detail);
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
pub(super) fn read_materials(
    game: &std::path::Path,
    settings: &crate::settings::Settings,
) -> Result<Materials, String> {
    let materials =
        Materials::open(game).map_err(|e| format!("no material definitions read at {}: {e}", game.display()))?;
    materials.set_detail(render::shadow::graphics_detail_from(settings.options_file.as_deref()));
    Ok(materials)
}

/// The area's colour grade (the frame's last pass on the vanilla path): the area's own AREA_ID, or PARAGON_AREA_ID's
/// for a level shown alone (lak303d, the mage origin's tower, is 54).
pub(super) fn area_grade(
    index: &Index,
    area: Option<&world::area::Area>,
    override_id: Option<i32>,
) -> Option<render::grade::AreaGrade> {
    area.and_then(|a| a.area_id).or(override_id).and_then(|id| {
        let _phase = paragon_assets::profile::phase("render::grade::of_area");
        render::grade::of_area(index, id)
            .map_err(|e| eprintln!("area {id}: no grade: {e}"))
            .ok()
    })
}

/// The script world the game starts with: a loaded game's, its load asked for, or the campaign's, a new game's module
/// load asked for where `new_game`; its `Random` seeded and the movie mode's no-movies byte set.
pub(super) fn script_world(
    game: &std::path::Path,
    index: &Index,
    talks: &conversation::dialogue::talks::Talks,
    loaded: Option<&save::savegame::LoadedGame>,
    new_game: bool,
    options: &paragon_core::gui::panels::options::Options,
    settings: &crate::settings::Settings,
) -> Result<paragon_core::world::World, String> {
    let profile = save::profile::profile_file_from(settings.saves_dir.as_deref());
    let client_options = paragon_core::gui::ClientOptionsState::from_options(options);
    let mut world = if let Some(l) = loaded {
        // `world_with_profile` enters `GameMode::Loading` (9) via `ask_game_load` + `update_game_mode`
        // before running `restore_world` (`UpdateGameLoad` 0x006C76F0), so synchronous load-time scripts
        // and the startup area build both execute in the loading mode with the from-a-save mark set.
        let world = l.world_with_profile(
            game,
            index,
            talks,
            (0.0, None),
            &scripting::ScriptCache::default(),
            &profile,
            client_options,
        );
        if world.interface().loading_error != 0 {
            return Err(format!("PARAGON_LOAD: failed to restore the hero of {}", l.name));
        }
        world
    } else {
        let mut world = scripting::world_of_campaign_with_profile(game, index, &profile);
        world.interface_mut().apply_client_options_state(client_options);
        // Initialize the menu/new-game timer here. A direct save load already restored its
        // clock (WorldTimer::Load, 0x00A36010) before queuing the module and party events.
        paragon_core::world::state::timer::world_timer(world.clock_mut(), microseconds());
        // A new game's module load asked for (`LoadModule` 0x005D95C0, a kind 8 request) where an area is built for
        // it and the start menu does not hold the module back: the controller takes it before the area is built
        // ([`super::take_the_load`]), so the module's start and the area's arrival are the loading mode's, as New Game's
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
    Ok(world)
}

/// `Clock::Microseconds` as `EngineServices::GetMicroseconds` (0x004BFF40) reads it: `QueryPerformanceCounter`
/// times 1,000,000 over `QueryPerformanceFrequency`, 0 where either call fails. The counter runs from Windows' start.
fn microseconds() -> i64 {
    use paragon_core::ai::ai_slice::get_microseconds;
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn QueryPerformanceCounter(count: *mut i64) -> i32;
            fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
        }
        let (mut count, mut frequency) = (0i64, 0i64);
        // SAFETY: each call writes one i64 through a pointer to a local that outlives it.
        let ok = unsafe { QueryPerformanceCounter(&mut count) != 0 && QueryPerformanceFrequency(&mut frequency) != 0 };
        get_microseconds(ok.then_some((count, frequency)))
    }
    #[cfg(not(windows))]
    {
        get_microseconds(None)
    }
}
