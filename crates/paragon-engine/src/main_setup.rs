#[path = "app/diagnostics.rs"]
mod diagnostics;
#[path = "app/full_screen.rs"]
pub(crate) mod full_screen;
#[path = "app/plugins.rs"]
pub(crate) mod plugins;
#[path = "app/start.rs"]
mod start;
#[path = "app/viewer.rs"]
mod viewer;
#[path = "app/window.rs"]
mod window;

use crate::settings::{Settings, unicode};
use crate::world::level::{Install, LevelBounds, LevelName, MaterialDefinitions};
use crate::{
    audio, camera, conversation, creature, frame, input, modes, render, resolve_game_dir, save, scripting, ui, world,
};
use bevy::prelude::*;
use diagnostics::{ProcessStart, add_start_marks, load_report};
use paragon_core::game_modes::game_mode_controller::{GameModeController, NoHost};
use paragon_core::world::World as RulesWorld;
use plugins::{add_engine_plugins, add_game_plugins};
use start::{Start, area_grade, read_area, read_install, read_materials, script_world, warm_up};
use std::sync::Arc;
use viewer::spawn_camera;

#[cfg(feature = "gui")]
pub(crate) use window::apply_window_mode;
pub use window::{Platform, create_main_window};

/// The game's app: the start's files read (a save asked for, the install, the area, the materials, the talk tables,
/// the script world), then the engine's plugins and the game's, the level's resources and the start's own, in that
/// order, followed by the supplied [`paragon_plugin::ParagonMod`]s. An error names what the start failed on.
pub fn build_app(mods: &[&dyn paragon_plugin::ParagonMod]) -> Result<App, String> {
    let settings = Settings::from_env();
    let start = Start::new(&settings);
    // PARAGON_LOAD=<character>/<slot>: a saved game of the original, loaded at its area (issue #20).
    let loaded = match unicode(settings.startup.load.as_deref()) {
        Some(name) => Some(save::savegame::open(name).map_err(|e| format!("PARAGON_LOAD: {e}"))?),
        None => None,
    };
    let level = loaded
        .as_ref()
        .map(|l| l.save.campaign.entry_area.clone())
        .or_else(|| std::env::args().nth(1))
        .unwrap_or_else(|| if start.front_end { "char_stage" } else { "den000d" }.into());
    let game = resolve_game_dir(settings.startup.game.as_deref(), settings.options_file.as_deref());
    let began = std::time::Instant::now();
    let initial_campaign = loaded.as_ref().map_or_else(
        || "Single Player".to_owned(),
        |l| scripting::normalize_index_campaign(&l.save.campaign.resource),
    );
    paragon_assets::set_campaign(&initial_campaign);
    let mut options = ui::options::load_from(settings.options_file.as_deref());
    let index = read_install(&game, &mut options, &settings)?;
    let warm = warm_up(index.clone());
    let (level, area) = read_area(&index, level, loaded.as_ref(), &settings);
    let materials = read_materials(&game, &settings)?;
    let area_grade = area_grade(&index, area.as_ref(), settings.startup.area_id);
    // The talk tables before the world: a load reads the journal's texts (save::savegame::world_from_save).
    let talks = {
        let _phase = paragon_assets::profile::phase("Talks::new");
        conversation::dialogue::talks::Talks::new(index.clone())
    };
    let new_game = area.is_some() && !start.start_menu;
    let script_world = script_world(&game, &index, &talks, loaded.as_ref(), new_game, &options, &settings)?;
    if paragon_assets::profile::enabled() {
        eprintln!(
            "the app begun {:.2} s after the index began",
            began.elapsed().as_secs_f32()
        );
    }
    let ambient = settings.graphics.ambient.unwrap_or_default();
    let voice = settings.voice;
    let mut app = App::new();
    app.insert_resource(settings);
    app.insert_resource(ProcessStart(began));
    app.set_error_handler(creature::figure::entity_gone_is_not_fatal);
    // The world's clock steps at most 0.1 s a frame, as the engine's (EC::WorldTimer::Update 0x00A358F0): below 10 fps
    // its world runs slow rather than leaping. Bevy's own cap is 0.25 s; TimePlugin keeps a Time<Virtual> already
    // there.
    app.insert_resource(frame::world_clock());
    add_engine_plugins(&mut app);
    add_game_plugins(&mut app, &game);
    let settings = app.world().resource::<Settings>();
    let picture_stats =
        world::level::pictures::PictureStats::new(settings.graphics.texture_cache_mb, settings.load_sync);
    let keys = input::ActionKeys::load_with_options(&index, settings.options_file.as_deref());
    app.insert_resource(render::grade::AreaGradeSetting(area_grade))
        .insert_resource(Install(index.clone()))
        .insert_resource(save::savegame::loading::ActiveCampaign(initial_campaign))
        .insert_resource(keys)
        .insert_resource(world::level::WarmUp(std::sync::Mutex::new(Some(warm))))
        .insert_resource(world::level::GameDir(game.clone()))
        .insert_resource(MaterialDefinitions(Arc::new(materials)))
        .insert_resource(LevelName(level))
        .init_resource::<LevelBounds>()
        .insert_resource(picture_stats)
        .insert_resource(render::render_path::AreaLight { ambient })
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(world::level::AreaToShow(area));
    scripting::rules::rules_into(app.world_mut(), script_world);
    // The game mode's state, in the mode the script world starts in.
    app.add_plugins(modes::ModesPlugin)
        .insert_resource(talks)
        .insert_resource({
            let _phase = paragon_assets::profile::phase("Voices::from_env");
            audio::Voices::from_install(voice, index.clone())
        });
    if let Some(mut mixer) = app.world_mut().get_resource_mut::<audio::mixer::Mixer>() {
        mixer.bank = Arc::new(audio::soundbank::SoundBank::from_install(index));
    }
    app.add_systems(
        Startup,
        (
            take_the_load,
            (|| None)
                .pipe(world::level::layout::spawn_level)
                .in_set(world::level::SpawnLevelSet),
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
    // Register built-in and external WASM mods unless disabled via PARAGON_NO_MODS.
    let no_mods = app.world().resource::<Settings>().no_mods;
    if no_mods {
        info!("PARAGON_NO_MODS set: skipping built-in and external WASM mods");
    } else {
        if !mods.is_empty() {
            paragon_plugin::AppModExt::register_paragon_mods(&mut app, mods)
                .map_err(|e| format!("mod registration failed: {e}"))?;
        }
        let loaded_external = paragon_wasm::load_discovered_mods(app.world_mut());
        if loaded_external > 0 {
            info!("loaded {loaded_external} external mod(s) from disk");
        }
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
    viewer::add_screenshot_system(&mut app);
    Ok(app)
}

/// PARAGON_LOAD's load, or a new game's module load, taken by the controller before the area is built
/// (`GameModeController::Update` 0x00641F90, the switch at its head), so the area is built in the loading mode with the
/// from-a-save mark set, as a load from the game's own screens builds it. With no load asked for, nothing waits and
/// nothing changes. The switch is published as the frame's head publishes its own ([`modes::publish_switch`]).
fn take_the_load(world: &mut World) {
    if !world.resource::<GameModeController>().has_loading_request() {
        return;
    }
    if let Some(switch) = RulesWorld::from_ecs_mut(world).update_game_mode(&mut NoHost) {
        modes::publish_switch(world, switch);
    }
}

/// Where the game starts: a loaded game's hero where the save left it, facing as it did, its module's events and its
/// save tree; or the start menu, with no module loaded, the game's camera on and the start-up movies before it.
fn insert_start(app: &mut App, loaded: Option<save::savegame::LoadedGame>, start_menu: bool) {
    if let Some(l) = loaded {
        info!("loaded game {}", l.name);
        let path = save::savegame::save_path(&l.name);
        save::savegame::loading::install_saved_game(app.world_mut(), l);
        // As in finish_save_load, restore mod state after building the area and before the first Update.
        app.add_systems(PostStartup, move |world: &mut World| {
            crate::mods::cosave::load_cosave(world, path.as_deref());
        });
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::{GameMode, Interface, mode_effects::LoadKind};

    #[test]
    fn startup_load_keeps_hero_and_companion_animations_before_their_first_draw() {
        use paragon_core::world::state::object::ObjectType;
        use paragon_formats::save::{Save, SavedCreature, SavedParty};

        let mut app = App::new();
        let rules = RulesWorld::install(app.world_mut());
        let companion = rules.add(
            ObjectType::Creature,
            "companion",
            "companion",
            rules.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let saved = |id, row| SavedCreature {
            id: Some(id),
            looping_animation: Some(row),
            ..default()
        };
        let mut file = Save::from_parts(
            default(),
            saved(rules.hero(), 912),
            SavedParty {
                pool: vec![saved(companion, 802)],
                ..default()
            },
            vec![],
            0,
            companion,
        );
        let loaded = save::savegame::LoadedGame {
            name: "startup".into(),
            save: file.clone().into(),
            raw: None,
        };
        insert_start(&mut app, Some(loaded), false);

        file.hero.as_mut().unwrap().looping_animation = None;
        file.party.as_mut().unwrap().pool[0].looping_animation = None;
        save::capture::looping::snapshot(app.world()).apply_save(&mut file);
        assert_eq!(file.hero.unwrap().looping_animation, Some(912));
        assert_eq!(file.party.unwrap().pool[0].looping_animation, Some(802));
    }

    #[test]
    fn startup_load_signals_mod_restore_after_startup_even_without_a_sidecar() {
        use paragon_core::modding::ModCoreEvents;
        use paragon_plugin::hooks::ModSaveLifecycle;
        use paragon_plugin::options::ModCoSave;

        let mut app = App::new();
        let loaded = save::savegame::LoadedGame {
            name: "no-sidecar".into(),
            save: default(),
            raw: None,
        };
        insert_start(&mut app, Some(loaded), false);
        app.init_resource::<ModSaveLifecycle>().init_resource::<ModCoreEvents>();
        let mut prior = ModCoSave::default();
        prior.write("prior", &true).unwrap();
        app.insert_resource(prior);

        app.world_mut().run_schedule(PostStartup);

        assert!(app.world().resource::<ModSaveLifecycle>().restoring);
        assert!(app.world().resource::<ModCoSave>().entries().is_empty());
        assert!(app.world_mut().resource_mut::<ModCoreEvents>().take_game_loaded());
    }

    #[test]
    fn direct_load_keeps_the_saved_clock_and_immediate_events_due_through_startup() {
        use paragon_core::scripting::events::EventData;
        let mut rules = RulesWorld::default();
        rules.set_clocks(450_383, 661_687, 17.0);
        rules.ask_game_load();
        rules.add_event_now(rules.module(), EventData::new(20));
        let mut app = App::new();
        app.add_plugins(creature::update_gate::UpdateGatePlugin);
        scripting::rules::rules_into(app.world_mut(), rules);
        app.add_plugins(modes::ModesPlugin);
        app.add_systems(Startup, take_the_load);
        app.world_mut().run_schedule(Startup);
        let rules = RulesWorld::from_ecs_mut(app.world_mut());
        assert_eq!(rules.world_timer(), (450_383, 661_687));
        assert_eq!(rules.next_due().unwrap().event.kind, 20);
    }

    #[test]
    fn startup_publishes_the_save_load_before_building_the_level() {
        let mut rules = RulesWorld::default();
        rules.ask_game_load();
        let mut app = App::new();
        scripting::rules::rules_into(app.world_mut(), rules);
        app.add_plugins(modes::ModesPlugin);

        let before_level = |mode: Res<State<GameMode>>, interface: Res<Interface>| {
            assert_eq!(*mode.get(), GameMode::Loading);
            assert_eq!(interface.loading_kind, LoadKind::GameLoad as i32);
        };
        app.add_systems(Startup, (take_the_load, before_level).chain());
        app.world_mut().run_schedule(Startup);
    }
}
