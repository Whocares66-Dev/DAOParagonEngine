use super::*;

#[test]
fn dalish_camp_arrival_keeps_the_uphill_follower_on_the_ground() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = crate::world::area::Area::read(&install, "ntb100ar_dalish_camp").expect("camp");
    let ground = crate::test_support::shared_ground(&area.layout).expect("camp collision");
    let mut grid =
        crate::movement::walkgrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl")).expect("grid");
    // The uphill slot at ntb100wp_from_forest starts at the waypoint height.
    let spot = paragon_core::math::Vec3::new(318.24353, 274.01898, 6.254103);
    let (row, col) = grid.cell_of(spot.xy());
    assert!(!grid.walkable(row, col));
    // Isolate the fallback. Without the scene's doors and other actors a
    // ring search on the bare grid can instead find a distant empty cell.
    grid.bytes.fill(8);
    let mut rules = paragon_core::world::World::default();
    let area = rules.add(
        paragon_core::world::state::object::ObjectType::Area,
        "camp",
        "",
        rules.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let types = paragon_data::placeable_types::InstallPlaceableTypes::new(install);
    rules.set_walk_grid(area, grid, std::sync::Arc::new(types));
    let scene = crate::movement::walkgrid::SceneOf(Some(&ground));
    let landed = paragon_core::world::transition::arrival_spot(
        &rules,
        &paragon_core::game::NoTables,
        area,
        rules.hero(),
        spot,
        &scene,
    )
    .expect("slot grounded");
    assert_eq!(landed.xy(), spot.xy());
    assert!((landed.z - ground.height(landed.to_array())).abs() < 0.01);
    assert!(landed.z > spot.z + 0.75, "{landed:?}");
}

#[test]
fn level_teardown_removes_hero_drawings_paperdolls_and_all_vfx_before_next_scene() {
    let mut world = World::new();
    let root = world.spawn(LevelRoot).id();
    let attached_hero = world.spawn((Player, ChildOf(root))).id();
    let detached_hero = world.spawn(Player).id();
    #[cfg(feature = "gui")]
    let paperdoll = world
        .spawn(crate::world::level::Paperdoll {
            look: None,
            appearance: 0,
            gender: 1,
            at: Vec3::ZERO,
            turn: Quat::IDENTITY,
            drawn: true,
        })
        .id();
    let overlay = world.spawn(crate::movement::walk::grid_overlay::Overlay).id();
    let vfx_root = world.spawn(ChildOf(root)).id();
    let orphaned_vfx = world
        .spawn(crate::render::vfx::playing::VisualEffect::bare(
            [None, None, None, None],
            vfx_root,
        ))
        .id();
    let retained = world.spawn_empty().id();
    let disabled_vfx = world
        .spawn((
            crate::render::vfx::playing::VisualEffect::bare(default(), retained),
            bevy::ecs::entity_disabling::Disabled,
        ))
        .id();
    let live_vfx = world
        .spawn(crate::render::vfx::playing::VisualEffect::bare(
            [None, None, None, None],
            retained,
        ))
        .id();

    despawn_level(&mut world);

    assert!(world.get_entity(root).is_err());
    assert!(world.get_entity(attached_hero).is_err());
    assert!(world.get_entity(detached_hero).is_err());
    #[cfg(feature = "gui")]
    assert!(world.get_entity(paperdoll).is_err());
    assert!(world.get_entity(overlay).is_err());
    assert!(world.get_entity(orphaned_vfx).is_err());
    assert!(world.get_entity(live_vfx).is_err());
    assert!(world.get_entity(disabled_vfx).is_err());
    assert!(world.get_entity(retained).is_ok());
}

#[test]
fn despawn_level_resets_room_visibility_and_clears_pending_hero_placement() {
    let mut world = World::new();
    world.insert_resource(crate::world::rooms::RoomVisibility(
        paragon_core::world::rooms::RoomVisibility {
            engaged: true,
            level: "lak307d".into(),
            ..Default::default()
        },
    ));
    world.init_resource::<crate::world::rooms::RoomParty>();
    let mut orders = paragon_core::app::host_orders::HostOrders::default();
    orders.place_hero(paragon_core::math::Vec3::new(255.0, 282.0, 42.0));
    world.insert_resource(orders);

    despawn_level(&mut world);

    let vis = world.resource::<crate::world::rooms::RoomVisibility>();
    assert!(!vis.engaged);
    assert!(vis.level.is_empty());

    let mut rules = paragon_core::world::World::default();
    let hero = rules.hero();
    let arrived = paragon_core::math::Vec3::new(129.0, 165.0, 26.0);
    rules.place_mut(hero).unwrap().position = arrived;
    world
        .resource_mut::<paragon_core::app::host_orders::HostOrders>()
        .apply(&mut rules);
    assert_eq!(
        rules.place(hero).unwrap().position,
        arrived,
        "despawn_level must clear any stale HostOrders::place_hero"
    );
}

#[test]
fn despawn_level_removes_ground_resource() {
    let mut world = World::new();
    world.insert_resource(crate::movement::ground::Ground::empty());
    assert!(world.contains_resource::<crate::movement::ground::Ground>());

    despawn_level(&mut world);

    assert!(
        !world.contains_resource::<crate::movement::ground::Ground>(),
        "despawn_level must drop Res<Ground> on level teardown"
    );
}

fn minimal_loading_app(with_load_screen: bool) -> App {
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .add_plugins((
            bevy::state::app::StatesPlugin,
            crate::frame::FrameOrderPlugin,
            TransitionPlugin,
        ))
        .init_state::<GameMode>();
    if with_load_screen {
        app.add_plugins(crate::ui::loadscreen::LoadScreenPlugin);
    }
    let mut rules_world = paragon_core::world::World::default();
    rules_world
        .game_mode_controller_mut()
        .set_mode_for_test(GameMode::Explore);
    rules::rules_into(app.world_mut(), rules_world);
    app.insert_resource(AreaToShow(None));
    app
}

#[test]
fn pending_load_consumes_opened_save_and_reuses_the_active_campaign() {
    use crate::save::savegame::{LoadedGame, loading::ActiveCampaign};
    use paragon_formats::save::{Save, SavedCampaign};

    let mut app = minimal_loading_app(false);
    let world = app.world_mut();
    world.insert_resource(Install(crate::test_support::empty_install()));
    world.init_resource::<ActiveCampaign>();
    let campaign = SavedCampaign {
        resource: "Single Player".into(),
        entry_area: "missing".into(),
        ..default()
    };
    // A newer `PendingLoad` replaces any earlier pending save atomically.
    world.insert_resource(PendingLoad::ByName("superseded".into()));
    world.insert_resource(PendingLoad::Opened(LoadedGame {
        name: "opened".into(),
        save: Save::from_parts(campaign, default(), default(), vec![], 0, 0).into(),
        raw: None,
    }));
    let id = world
        .resource_mut::<LoadTracker>()
        .queue("opened".into(), "missing".into());
    begin_save_load(world);
    assert!(!world.contains_resource::<PendingLoad>());
    assert!(matches!(&world.resource::<ActiveLoad>().job,
        LoadJob::GameLoad { request_id: Some(request), target: PendingLoad::Opened(loaded), .. }
        if loaded.name == "opened" && *request == id));
    // An unchanged campaign returns Ok(false). The next phase must still start.
    step_active_load(world, true);
    assert_eq!(world.resource::<ActiveLoad>().stage(), LoadStage::BackgroundPrep);
    assert_eq!(
        world.resource::<LoadTracker>().latest().unwrap().outcome,
        LoadOutcome::InProgress
    );
}

#[test]
fn preparation_failure_takes_precedence_over_missing_save_state() {
    let mut app = minimal_loading_app(false);
    let world = app.world_mut();
    let id = world.resource_mut::<LoadTracker>().queue("slot".into(), "area".into());
    world.resource_mut::<LoadTracker>().take_pending();
    finish_save_load_job(
        world,
        Some(id),
        None,
        PendingLoad::ByName("slot".into()),
        Err("grid failed".into()),
    );
    assert_eq!(world.resource::<Interface>().loading_error, FAIL_LOAD_AREA);
    assert_eq!(
        world.resource::<LoadTracker>().latest().unwrap().outcome,
        LoadOutcome::Failed {
            code: FAIL_LOAD_AREA,
            error: "grid failed".into()
        }
    );
}

#[test]
fn missing_hero_aborts_the_swap_and_reports_character_load_failure() {
    use crate::save::savegame::LoadedGame;
    use paragon_core::gui::mode_effects::FAIL_CHARACTER;
    use paragon_formats::save::{Save, SavedCreature};

    let mut app = minimal_loading_app(false);
    let world = app.world_mut();
    let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let index = crate::test_support::fresh_empty_install();
    index.add_virtual_file("fixture", "destination.are", probe_area("destination"));
    index.add_virtual_file("fixture", "probe_layout.arl", paragon_formats::save::blank());
    let area = Area::read(&index, "destination").unwrap();
    let prepared = PreparedAreaLoad::prepare_level(&index, None, area, false).unwrap();
    world.insert_resource(GameDir(game));
    world.insert_resource(crate::conversation::dialogue::talks::Talks::new(index.clone()));
    world.insert_resource(Install(index));
    world.init_resource::<Time<crate::frame::Frame>>();
    let old_level = world.spawn(LevelRoot).id();
    let hero = SavedCreature {
        id: Some(9001),
        template: Some("missing".into()),
        ..default()
    };
    let loaded = LoadedGame {
        name: "broken".into(),
        save: Save::from_parts(default(), hero, default(), vec![], 0, 0).into(),
        raw: None,
    };
    let id = world
        .resource_mut::<LoadTracker>()
        .queue("broken".into(), "destination".into());
    world.resource_mut::<LoadTracker>().take_pending();
    finish_save_load_job(world, Some(id), None, PendingLoad::Opened(loaded), Ok(prepared));

    // Following `GameModeLoading::UpdateGameLoad` (0x006C76F0) + `FailLoad` (0x006C5A60):
    // `GameLoadUnloadModule` tears down the old level before step 0xB, and a missing hero template
    // unloads the partial module, records `FAIL_CHARACTER`, and queues `GameMode::Pregame` without
    // advancing to the area-list step.
    assert!(world.get_entity(old_level).is_err());
    assert!(rules::rules(world).get(9001).is_none());
    assert!(
        world
            .resource::<GameModeController>()
            .requests()
            .iter()
            .any(|req| req.mode == GameMode::Pregame)
    );
    assert_eq!(world.resource::<Interface>().loading_error, FAIL_CHARACTER);
    assert!(matches!(
        world.resource::<LoadTracker>().latest().unwrap().outcome,
        LoadOutcome::Failed {
            code: FAIL_CHARACTER,
            ..
        }
    ));
}

fn enter_loading(app: &mut App) {
    let rules_world = rules::rules_mut(app.world_mut());
    let switch = rules_world
        .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost)
        .expect("mode switches into Loading");
    assert_eq!(switch.entered, GameMode::Loading);
    paragon_core::game_modes::game_mode_controller::publish_switch(app.world_mut(), switch);
}

/// Before any heavy load phase begins, `LoadScreen.next` is chosen (`Kind::Light` for same-list,
/// `Kind::Town` for list swap), `LoadScreen.up` becomes true on frame 0, and `ActiveLoad` yields
/// `SCREEN_WAIT_FRAMES` rendered frames before starting `BackgroundPrep` / heavy phases.
#[test]
fn load_screen_kind_is_chosen_and_rendered_before_heavy_phases_start() {
    for (same_list, expected_kind) in [(true, LoadScreenKind::Light), (false, LoadScreenKind::Town)] {
        let mut app = minimal_loading_app(true);
        app.world_mut().resource_mut::<ModuleLists>().current_list = Some("list_a".into());
        app.world_mut()
            .resource_mut::<AreaListIndex>()
            .0
            .insert("target_area".into(), if same_list { "list_a" } else { "list_b" }.into());
        rules::rules_mut(app.world_mut()).ask_area_transition("target_area", "wp_start", 0);
        enter_loading(&mut app);

        // Frame 0: `prepare_load_screen` sets `screen.next`, `LoadScreenPlugin` puts the screen up with
        // the right kind, and `run_world_load` yields in `WaitForScreen` (rendered_frames = 1).
        app.update();
        let screen = app.world().resource::<LoadScreen>();
        assert!(screen.up, "screen must be up on the first loading frame");
        assert_eq!(screen.kind, expected_kind, "same_list={same_list}");
        let active = app.world().resource::<ActiveLoad>();
        assert_eq!(
            active.stage(),
            LoadStage::WaitForScreen,
            "frame 0 must yield for screen rendering"
        );

        // Frame 1: second rendered frame of the loading screen, still waiting before heavy work.
        app.update();
        assert_eq!(
            app.world().resource::<ActiveLoad>().stage(),
            LoadStage::WaitForScreen,
            "frame 1 must yield the second screen frame"
        );
        assert!(
            app.world().resource::<Interface>().loading.active,
            "loading mode stays active while waiting for screen"
        );
    }
}

/// Headless apps without `LoadScreenPlugin` must not stall in `WaitForScreen`.
#[test]
fn headless_without_load_screen_skips_screen_wait() {
    let mut app = minimal_loading_app(false);
    let area = rules::rules_mut(app.world_mut()).add(
        paragon_core::world::state::object::ObjectType::Area,
        "char_stage",
        "char_stage",
        0,
        paragon_core::math::Vec3::ZERO,
    );
    app.world_mut().resource_mut::<crate::world::level::ShownArea>().0 = Some(area);
    rules::rules_mut(app.world_mut()).ask_new_game();
    enter_loading(&mut app);

    // Without `LoadScreen`, frame 0 skips `WaitForScreen` and advances straight through `NewSave`
    // to `AreaListAndFinish` without stalling.
    app.update();
    assert_eq!(
        app.world().resource::<ActiveLoad>().stage(),
        LoadStage::NewGameAreaListAndFinish
    );
    assert!(
        app.world().resource::<Interface>().loading.is_interruptible(),
        "NewSave sets interruptible for a plain new game (#463)"
    );

    // Frame 1 runs `AreaListAndFinish`, clearing interruptible and finishing `ActiveLoad`.
    app.update();
    assert!(!app.world().contains_resource::<ActiveLoad>());
    assert!(!app.world().resource::<Interface>().loading.is_interruptible());
    assert_eq!(
        app.world().resource::<Interface>().loading_kind,
        LoadKind::AreaLoadSteps as i32
    );
}

/// `BackgroundPrep` polling does not block the main thread while incomplete, and cleanly fails to
/// `Pregame` while releasing `ActiveLoad` when background prep returns an error.
#[test]
fn background_prep_polls_non_blockingly_and_cleans_up_on_error() {
    let mut world = World::new();
    let mut rules_world = paragon_core::world::World::default();
    rules_world.ask_area_transition("missing_area", "wp", 0);
    rules_world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    rules_world.move_into(&mut world);
    let level = world.spawn(LevelRoot).id();

    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let task = ComputeTaskPool::get_or_init(Default::default).spawn(async move {
        let _ = rx.recv();
        Err::<PreparedAreaLoad, String>("missing .are fixture".into())
    });
    insert_active_load(
        &mut world,
        LoadJob::AreaTransition {
            tag: "missing_area".into(),
            waypoint: "wp".into(),
            same_list: false,
            started: Instant::now(),
        },
        LoadStep::BackgroundPrep { task },
    );

    // While the task is blocked on `rx`, stepping must return immediately without blocking.
    let t0 = Instant::now();
    step_active_load(&mut world, false);
    assert!(
        t0.elapsed() < std::time::Duration::from_millis(200),
        "BackgroundPrep polling must not block the main thread"
    );
    assert_eq!(
        world.resource::<ActiveLoad>().stage(),
        LoadStage::BackgroundPrep,
        "still polling while incomplete"
    );
    assert!(world.resource::<Interface>().loading.active);

    // Release the background task and wait briefly for worker completion.
    tx.send(()).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while world.contains_resource::<ActiveLoad>() && Instant::now() < deadline {
        step_active_load(&mut world, false);
        if world.contains_resource::<ActiveLoad>() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    assert!(
        !world.contains_resource::<ActiveLoad>(),
        "ActiveLoad must be removed on BackgroundPrep failure"
    );
    assert!(
        world.get_entity(level).is_ok(),
        "old level stays standing on prep failure"
    );
    let ui = world.resource::<Interface>();
    assert!(ui.loading.is_finished());
    assert_eq!(ui.loading_kind, 0);
    assert_eq!(ui.loading_error, FAIL_LOAD_AREA);
    assert_eq!(
        world.resource::<GameModeController>().requests().back().map(|r| r.mode),
        Some(GameMode::Pregame),
        "failure queues Pregame"
    );
}

/// `PARAGON_LOAD_SYNC` (`Settings::load_sync = true`) runs a load synchronously in one tick even
/// when `LoadScreen` is present and not yet up.
#[test]
fn load_sync_runs_new_game_to_completion_in_one_tick() {
    let mut app = minimal_loading_app(false);
    app.world_mut().init_resource::<LoadScreen>();
    app.world_mut().insert_resource(crate::settings::Settings {
        load_sync: true,
        ..Default::default()
    });
    let area = rules::rules_mut(app.world_mut()).add(
        paragon_core::world::state::object::ObjectType::Area,
        "char_stage",
        "char_stage",
        0,
        paragon_core::math::Vec3::ZERO,
    );
    app.world_mut().resource_mut::<crate::world::level::ShownArea>().0 = Some(area);
    rules::rules_mut(app.world_mut()).ask_new_game();
    enter_loading(&mut app);

    app.update();
    assert!(!app.world().contains_resource::<ActiveLoad>());
    assert!(!app.world().resource::<Interface>().loading.is_interruptible());
    assert_eq!(
        app.world().resource::<Interface>().loading_kind,
        LoadKind::AreaLoadSteps as i32
    );
}

/// During a plain new game's `LoadPhase::NewSave` yielded frame, if a stacked mode request interrupts
/// `GameMode::Loading`, `step_active_load` cleanly aborts `ActiveLoad` and clears `interruptible`.
#[test]
fn new_game_interrupted_during_new_save_cleans_up_active_load() {
    let mut app = minimal_loading_app(false);
    let area = rules::rules_mut(app.world_mut()).add(
        paragon_core::world::state::object::ObjectType::Area,
        "char_stage",
        "char_stage",
        0,
        paragon_core::math::Vec3::ZERO,
    );
    app.world_mut().resource_mut::<crate::world::level::ShownArea>().0 = Some(area);
    rules::rules_mut(app.world_mut()).ask_new_game();
    enter_loading(&mut app);

    // Frame 0: enters `NewSave` (`interruptible = true`) and yields before `AreaList`.
    app.update();
    assert!(app.world().resource::<Interface>().loading.is_interruptible());
    assert_eq!(
        app.world().resource::<ActiveLoad>().stage(),
        LoadStage::NewGameAreaListAndFinish
    );

    // A stacked Movie request filed during `NewSave` interrupts `GameMode::Loading`.
    {
        let rules_world = rules::rules_mut(app.world_mut());
        rules_world.set_game_mode(GameMode::Movie, false);
        let switch = rules_world
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost)
            .expect("interruptible NewSave yields to stacked Movie");
        assert_eq!(switch.entered, GameMode::Movie);
        paragon_core::game_modes::game_mode_controller::publish_switch(app.world_mut(), switch);
    }

    // Next tick sees mode != Loading, cleans up ActiveLoad and clears interruptible.
    app.update();
    assert!(!app.world().contains_resource::<ActiveLoad>());
    assert!(!app.world().resource::<Interface>().loading.is_interruptible());
}

/// Under `--features remote`, `LoadGate` stays open for the entire lifetime of `ActiveLoad` (answering
/// `paragon/status` with `loading: true` and holding other requests) and closes cleanly on completion
/// or failure, returning held requests to the mailbox.
#[cfg(feature = "remote")]
#[test]
fn load_gate_stays_open_across_phases_and_closes_on_finish_or_error() {
    let mut app = App::new();
    app.add_plugins(bevy::remote::RemotePlugin::default());
    app.world_mut().run_schedule(PreStartup);
    let world = app.world_mut();
    let mut rules_world = paragon_core::world::World::default();
    rules_world.ask_area_transition("missing_area", "wp", 0);
    rules_world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    rules_world.move_into(world);
    world.init_resource::<Time<Virtual>>();
    world.insert_resource(AreaToShow(None));
    world.init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>();
    world.init_resource::<crate::conversation::cutscene::Cutscenes>();

    let sender = (**world.resource::<bevy::remote::BrpSender>()).clone();
    let receiver = (**world.resource::<bevy::remote::BrpReceiver>()).clone();

    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let task = ComputeTaskPool::get_or_init(Default::default).spawn(async move {
        let _ = rx.recv();
        Err::<PreparedAreaLoad, String>("boom".into())
    });
    insert_active_load(
        world,
        LoadJob::AreaTransition {
            tag: "missing_area".into(),
            waypoint: "wp".into(),
            same_list: false,
            started: Instant::now(),
        },
        LoadStep::BackgroundPrep { task },
    );
    assert!(
        world.resource::<ActiveLoad>().has_gate(),
        "LoadGate opens when remote mailbox is present"
    );

    // Send a status request and a non-status request while `ActiveLoad` is polling.
    let (status_tx, status_rx) = async_channel::bounded(1);
    sender
        .try_send(bevy::remote::BrpMessage {
            method: "paragon/status".into(),
            params: None,
            sender: status_tx,
        })
        .unwrap();
    let (other_tx, _other_rx) = async_channel::bounded(1);
    sender
        .try_send(bevy::remote::BrpMessage {
            method: "paragon/custom".into(),
            params: None,
            sender: other_tx,
        })
        .unwrap();

    // Status is answered immediately by the open LoadGate thread with `loading: true`.
    let status = block_on(status_rx.recv()).unwrap().unwrap();
    assert_eq!(status["loading"], serde_json::json!(true));

    // Step once while still incomplete: LoadGate stays open.
    step_active_load(world, false);
    assert!(world.resource::<ActiveLoad>().has_gate());

    // Finish with error: ActiveLoad closes LoadGate and returns the held request to the mailbox.
    tx.send(()).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while world.contains_resource::<ActiveLoad>() && Instant::now() < deadline {
        step_active_load(world, false);
        if world.contains_resource::<ActiveLoad>() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    assert!(!world.contains_resource::<ActiveLoad>());
    let returned = receiver.try_recv().expect("held request returned when LoadGate closes");
    assert_eq!(returned.method, "paragon/custom");
}

#[test]
fn new_save_interrupt_runs_frame_switched_once() {
    use crate::scripting::world_pass::{ClientPass, FrameSwitched, world_frame};
    #[derive(Resource, Default)]
    struct Observed {
        switches: Vec<GameMode>,
        clients: usize,
    }
    let mut app = minimal_loading_app(false);
    rules::rules_mut(app.world_mut()).ask_new_game();
    enter_loading(&mut app);
    app.update();
    assert!(app.world().resource::<Interface>().loading.is_interruptible());
    assert_eq!(
        app.world().resource::<ActiveLoad>().stage(),
        LoadStage::NewGameAreaListAndFinish
    );

    let game = std::env::temp_dir().join(format!("paragon-interrupt-{}", std::process::id()));
    std::fs::create_dir_all(&game).unwrap();
    let index = paragon_assets::Index::build(&game, None, None).unwrap();
    std::fs::remove_dir_all(game).unwrap();
    app.insert_resource(Install(std::sync::Arc::new(index)))
        .init_resource::<Time<crate::frame::Frame>>()
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<Observed>()
        .add_systems(Update, world_frame.in_set(crate::frame::WorldPassSet))
        .add_systems(
            FrameSwitched,
            |mode: Res<State<GameMode>>, mut seen: ResMut<Observed>| seen.switches.push(*mode.get()),
        )
        .add_systems(ClientPass, |mut seen: ResMut<Observed>| seen.clients += 1);
    let w = rules::rules_mut(app.world_mut());
    w.add_event_now(w.module(), paragon_core::scripting::events::EventData::new(1001));
    w.play_movie("intro");
    app.update();
    let world = app.world();
    assert_eq!(world.resource::<State<GameMode>>().get(), &GameMode::Movie);
    assert!(!world.contains_resource::<ActiveLoad>());
    assert!(!world.resource::<Interface>().loading.is_interruptible());
    assert!(rules::rules(world).has_queued(1001));
    assert_eq!(world.resource::<Observed>().clients, 0);
    assert_eq!(world.resource::<Observed>().switches, [GameMode::Movie]);
}

use crate::world::area::{Area, KeptArea, KeptAreas};
use crate::world::level::{GameDir, MaterialDefinitions, ShownArea, module_events::ModuleLoaded};
use paragon_core::math::Vec3 as Point;
use paragon_core::world::state::object::ObjectType;
use std::sync::Arc;

/// An otherwise empty ARE with a script, so the same fixture can run on both campaign indexes. The script is a ResRef
/// (GFF type 11, a length byte and its characters), the one type `CCArea::ReadAreaFields` (0x00682A70) takes for
/// `ScriptResRefID` (`CResGFF::ReadFieldCResRef` 0x00A37130 refuses any other); the tag and layout are Strings (10).
fn probe_area(tag: &str) -> Vec<u8> {
    let fields = [
        ("Tag", tag, 10),
        ("Layout", "probe_layout", 10),
        ("ScriptResRefID", "probe_arrival", 11),
    ];
    let mut bytes = b"ARE V3.2".to_vec();
    let mut data = Vec::new();
    let mut descriptors = Vec::new();
    for (i, (_, value, kind)) in fields.iter().enumerate() {
        descriptors.extend([*kind, i as u32, data.len() as u32]);
        if *kind == 11 {
            data.push(value.len() as u8);
        } else {
            data.extend((value.len() as u32).to_le_bytes());
        }
        data.extend(value.as_bytes());
    }
    let end = 152 + data.len() as u32;
    for word in [
        56,
        1,
        68,
        3,
        104,
        3,
        152,
        data.len() as u32,
        end,
        12,
        end + 12,
        0,
        u32::MAX,
        0,
        3,
    ]
    .into_iter()
    .chain(descriptors)
    {
        bytes.extend(word.to_le_bytes());
    }
    for (label, _, _) in fields {
        bytes.extend(label.as_bytes());
        bytes.resize(bytes.len() + 16 - label.len(), 0);
    }
    bytes.extend(data);
    for i in 0..3u32 {
        bytes.extend(i.to_le_bytes());
    }
    bytes
}

/// Install the asset stores consumed by the production level and area systems without starting a renderer.
fn area_app() -> Option<App> {
    use crate::render::{
        material::*,
        render_path::{AreaLight, AreaLook},
    };
    let game = crate::test_support::game()?;
    let index = paragon_assets::Index::build_for_campaign(
        &game,
        None,
        Some(&std::env::temp_dir().join("paragon-index")),
        "Single Player",
    )
    .unwrap();
    for tag in ["destination", "char_stage"] {
        index.add_virtual_file("fixture", &format!("{tag}.are"), probe_area(tag));
    }
    index.add_virtual_file("fixture", "probe_layout.arl", paragon_formats::save::blank());
    let mut app = minimal_loading_app(false);
    app.insert_resource(Install(Arc::new(index)))
        .insert_resource(MaterialDefinitions(Arc::new(
            paragon_assets::Materials::open(&game).unwrap(),
        )))
        .insert_resource(GameDir(game))
        .insert_resource(crate::settings::Settings {
            load_sync: true,
            no_ground: true,
            no_character: false,
            ..default()
        })
        .insert_resource(DefaultTextures {
            black: default(),
            black_zero: default(),
            gray50: default(),
            white: default(),
            flat_normal: default(),
            specular_mask: default(),
            black_cube: default(),
            missing: default(),
            gore: default(),
        })
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<crate::scripting::performer::play_rows::LoopingRows>()
        .init_resource::<crate::world::level::loader::AreaRenderCache>()
        .init_resource::<crate::world::level::pictures::PictureStats>()
        .init_resource::<crate::movement::walk::grid_overlay::Route>()
        .init_resource::<crate::movement::walk::LevelGrid>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .init_resource::<crate::render::trees::WindCounter>()
        .init_resource::<crate::render::frame::AreaFrameEffects>()
        .init_resource::<crate::render::grade::AreaGradeSetting>()
        .init_resource::<AreaLight>()
        .init_resource::<AreaLook>()
        .init_resource::<ClearColor>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<static_mesh::DaoStatic>>()
        .init_resource::<static_mesh::StaticInstances>()
        .init_resource::<static_mesh::SceneLights>()
        .init_resource::<tree::TreeInstances>()
        .init_resource::<Assets<tree::DaoTree>>()
        .init_resource::<Assets<terrain::DaoTerrain>>()
        .init_resource::<Assets<terrain::DaoVista>>()
        .init_resource::<Assets<sky::DaoSky>>()
        .init_resource::<Assets<sky::DaoClouds>>()
        .init_resource::<Assets<distortion::DaoDistortion>>()
        .init_resource::<Assets<water::DaoWater>>()
        .init_resource::<Assets<water::DaoFlowingWater>>()
        .init_resource::<Assets<water::DaoLava>>()
        .init_resource::<Assets<character::DaoCharacter>>()
        .add_message::<crate::camera::CameraTarget>();
    Some(app)
}

/// The synchronous handler copies GetPosition(GetHero()) to a marker, then moves the hero.
fn arrival_script(marker: u32) -> crate::scripting::ScriptCache {
    use paragon_core::scripting::commands::names::{GET_HERO, GET_POSITION, SET_POSITION};
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;
    let action = |command, args| Op::Action { command, args };
    crate::scripting::ScriptCache::holding(Script::assemble(
        "probe_arrival",
        vec![
            Op::Const(Value::Int(0)),
            action(GET_HERO, 0),
            action(GET_POSITION, 1),
            Op::Const(Value::Object(marker)),
            action(SET_POSITION, 3),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(12.)),
            Op::Const(Value::Float(10.)),
            Op::Const(Value::Float(0.)),
            action(GET_HERO, 0),
            action(SET_POSITION, 3),
            Op::Retn,
        ],
    ))
}

fn queued_area_events(world: &mut World, area: u32) -> Vec<i32> {
    let w = rules::rules_mut(world);
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(to, _)| *to == area)
        .map(|(_, q)| q.event.kind)
        .collect()
}

fn start_travel(app: &mut App) -> u32 {
    let world = app.world_mut();
    world.resource_mut::<ModuleLoaded>().sent = true;
    let area = Area::read(&world.resource::<Install>().0, "destination").unwrap();
    let w = rules::rules_mut(world);
    let old = w.add(ObjectType::Area, "old", "old", w.module(), Point::ZERO);
    let dest = w.add(ObjectType::Area, "destination", "destination", w.module(), Point::ZERO);
    w.script_state_mut(dest).unwrap().script = area.script.clone();
    w.set_area_lists([("old".into(), "both".into()), ("destination".into(), "both".into())]);
    paragon_core::world::area::enter_area(w, old);
    paragon_core::game::party::membership::join_new_game(w);
    let hero = w.hero();
    w.place_mut(hero).unwrap().position = Point::new(1., 1., 0.);
    w.add(ObjectType::Waypoint, "entry", "entry", dest, Point::new(10., 10., 0.));
    w.ask_area_transition("destination", "entry", 0);
    world.resource_mut::<ShownArea>().0 = Some(old);
    world.resource_mut::<KeptAreas>().0.insert(
        dest,
        KeptArea {
            area,
            outlines: vec![],
            sounds: vec![],
        },
    );
    enter_loading(app);
    dest
}

#[test]
fn loading_a_save_in_play_sends_module_load_once_before_hero_entry() {
    use crate::save::savegame::LoadedGame;
    use paragon_core::scripting::event_types::{enter, module_load};
    use paragon_formats::save::{Save, SavedCreature};

    let Some(mut app) = area_app() else { return };
    app.add_message::<crate::conversation::dialogue::StartConversation>()
        .init_resource::<crate::conversation::dialogue::open_conversation::OpenAt>()
        .init_resource::<crate::camera::GameCamera>()
        .init_resource::<Time<crate::frame::Frame>>();
    rules::rules_mut(app.world_mut()).ask_game_load();
    enter_loading(&mut app);
    let world = app.world_mut();
    let install = world.resource::<Install>().0.clone();
    world.insert_resource(crate::conversation::dialogue::talks::Talks::new(install.clone()));
    let area = Area::read(&install, "destination").unwrap();
    let hero = SavedCreature {
        id: Some(9001),
        template: Some("default_player".into()),
        ..default()
    };
    let loaded = LoadedGame {
        name: "restored".into(),
        save: Save::from_parts(default(), hero, default(), vec![], 0, 9001).into(),
        raw: None,
    };
    teardown_and_level_from_save(world, loaded, area, None, None).unwrap();
    assert!(world.run_system_cached_with(area_contents::build_area, None).unwrap());
    assert!(world.resource::<ShownArea>().0.is_some());
    assert_eq!(module_events(world), [module_load::LOAD, enter::KIND]);
}

#[test]
fn starting_directly_in_an_area_sends_hero_entry_after_module_start() {
    use paragon_core::scripting::event_types::{enter, module_load};
    let Some(mut app) = area_app() else { return };
    rules::rules_mut(app.world_mut()).ask_new_game();
    enter_loading(&mut app);
    let world = app.world_mut();
    let area = Area::read(&world.resource::<Install>().0, "destination").unwrap();
    world.spawn(LevelRoot);
    world.insert_resource(LevelName(area.layout.clone()));
    world.insert_resource(AreaToShow(Some(area)));
    assert!(world.run_system_cached_with(area_contents::build_area, None).unwrap());
    assert!(world.resource::<ShownArea>().0.is_some());
    assert_eq!(
        module_events(world),
        [module_load::LOAD, module_load::START, enter::KIND]
    );
}

fn module_events(world: &World) -> Vec<i32> {
    use paragon_core::scripting::event_types::{enter, module_load};
    let w = rules::rules(world);
    w.pending_events()
        .into_iter()
        .filter(|(to, q)| {
            *to == w.module() && matches!(q.event.kind, module_load::LOAD | module_load::START | enter::KIND)
        })
        .map(|(_, q)| q.event.kind)
        .collect()
}

#[test]
fn special_observes_arrival_and_keeps_script_move() {
    let Some(mut app) = area_app() else { return };
    let dest = start_travel(&mut app);
    let world = app.world_mut();
    let marker = rules::rules_mut(world).add(ObjectType::Waypoint, "marker", "", dest, Point::ZERO);
    world.insert_resource(arrival_script(marker));
    let mut prepared = block_on(spawn_area_background_prep(world, "destination")).unwrap();
    prepared.walk_grid.grid = Some(crate::movement::walkgrid::tests::test_grid(vec![1; 4096], 64));
    finish_area_transition(world, "destination", "entry", true, Instant::now(), Ok(prepared));
    assert_eq!(world.resource::<ShownArea>().0, Some(dest));
    let w = rules::rules(world);
    assert_eq!(
        (w.place(marker).unwrap().position, w.place(w.hero()).unwrap().position),
        (Point::new(10., 10., 0.), Point::new(12., 10., 0.))
    );
    // ENTER and PRELOADEXIT; POSTLOADEXIT is made by core's frame after the load's world update (step 8).
    assert_eq!(queued_area_events(world, dest), [8, 38]);
}

#[test]
fn corrupt_destination_arl_fails_before_area_teardown() {
    let Some(mut app) = area_app() else { return };
    let dest = start_travel(&mut app);
    let world = app.world_mut();
    let root = world.spawn(LevelRoot).id();
    let player = world.spawn((Player, ChildOf(root))).id();
    let marker = rules::rules_mut(world).add(ObjectType::Waypoint, "marker", "", dest, Point::ZERO);
    world.insert_resource(arrival_script(marker));
    let gridless = block_on(spawn_area_background_prep(world, "destination")).unwrap();
    assert!(gridless.walk_grid.grid.is_none());
    world
        .resource::<Install>()
        .0
        .add_virtual_file("fixture", "probe_layout.arl", b"GFF V4".to_vec());
    run_world_load(world);
    assert_eq!(world.resource::<Interface>().loading_error, FAIL_LOAD_AREA);
    assert!(world.get_entity(root).is_ok() && world.get_entity(player).is_ok());
    assert_eq!(rules::rules(world).place(marker).unwrap().position, Point::ZERO);
    assert!(queued_area_events(world, dest).is_empty());
}

#[cfg(feature = "gui")]
#[test]
fn rebuilt_new_game_arrives_in_live_stage() {
    use crate::save::savegame::loading::ActiveCampaign;
    let Some(mut app) = area_app() else { return };
    app.add_message::<crate::conversation::dialogue::StartConversation>()
        .init_resource::<crate::conversation::dialogue::open_conversation::OpenAt>();
    let world = app.world_mut();
    let install = world.resource::<Install>().0.clone();
    let game = &world.resource::<GameDir>().0;
    let base = crate::scripting::world_of_campaign(game, &install);
    rules::rules_into(world, base);
    world.insert_resource(ActiveCampaign("Single Player".into()));
    world.insert_resource(crate::conversation::dialogue::talks::Talks::new(install.clone()));
    world.resource_mut::<ModuleLoaded>().held = true;
    world.spawn(LevelRoot);
    world.insert_resource(LevelName("probe_layout".into()));
    world.insert_resource(AreaToShow(Some(Area::read(&install, "char_stage").unwrap())));
    world.run_system_cached(crate::world::level::spawn_area).unwrap();
    let old = world.resource::<ShownArea>().0.unwrap();
    assert_eq!(rules::rules(world).get(old).unwrap().tag, "char_stage");
    let tree = crate::ui::gui::SharedTree::default();
    tree.lock().requested_module = Some("DAO_PRC_EP_1".into());
    world.insert_resource(tree);
    rules::rules_mut(world).ask_new_game();
    enter_loading(&mut app);
    let world = app.world_mut();
    assert!(new_game_module_and_player(world));
    assert_eq!(world.resource::<ActiveCampaign>().0, "DAO_PRC_EP_1");
    world.insert_resource(arrival_script(u32::MAX));
    new_game_area_list_and_finish(world);
    let stage = world.resource::<ShownArea>().0.expect("shown stage");
    let w = rules::rules(world);
    assert!(
        w.get(stage)
            .is_some_and(|o| o.kind == ObjectType::Area && o.tag == "char_stage")
    );
    assert_eq!(
        paragon_core::game::party::selection::get_controlled_creature_area(w),
        Some(stage)
    );
    assert_eq!(
        w.place(w.hero()).unwrap().position,
        Point::new(12., 10., 0.),
        "synchronous SPECIAL"
    );
    // ENTER and PRELOADEXIT; POSTLOADEXIT is made by core's frame after the load's world update (step 8).
    assert_eq!(queued_area_events(world, stage), [8, 38]);
}

/// INV53-C2: `spawn_area_background_prep` overlays the destination from `SaveTree` once off-thread
/// (including `saved_file`), so `prepare_arrival` returns the already-overlaid area directly without
/// re-reading `SaveTree` on the main thread.
#[test]
fn area_background_prep_overlays_save_tree_once_and_prepare_arrival_reuses_it() {
    use crate::save::savegame::SaveTree;
    use paragon_formats::save::{Save, SavedArea};

    let mut app = minimal_loading_app(false);
    let world = app.world_mut();
    let index = crate::test_support::fresh_empty_install();
    index.add_virtual_file("fixture", "destination.are", probe_area("destination"));
    index.add_virtual_file("fixture", "probe_layout.arl", paragon_formats::save::blank());
    world.insert_resource(Install(index));

    let saved = SavedArea {
        tag: "destination".into(),
        id: 777,
        rooms_viewed: vec![4, 9],
        ..default()
    };
    let save = Save::from_parts(default(), default(), default(), vec![saved], 0, 0);
    let raw_bytes: Arc<[u8]> = Arc::from(paragon_formats::save::write::write_save(&save));
    let (_, raw_file) = paragon_data::savegame::parse_with_file(raw_bytes).unwrap();
    world.insert_resource(SaveTree::of_file(Arc::new(save), raw_file));

    let prepared = block_on(spawn_area_background_prep(world, "destination")).unwrap();
    assert_eq!(prepared.area.saved_id, Some(777));
    assert_eq!(prepared.area.saved_rooms_seen, [4, 9]);
    assert!(prepared.area.saved_file.is_some());
    assert!(prepared.area.min_importance.is_some());

    // Mutate `SaveTree` with a different saved ID to prove `prepare_arrival` does NOT re-read/re-overlay it.
    let mut replacement = SaveTree::default();
    replacement.write(SavedArea {
        tag: "destination".into(),
        id: 999,
        ..default()
    });
    world.insert_resource(replacement);

    let arrived = world
        .run_system_cached_with(crate::world::area::prepare_arrival, prepared.area)
        .unwrap();
    assert_eq!(arrived.saved_id, Some(777));
    assert_eq!(arrived.saved_rooms_seen, [4, 9]);
    assert!(arrived.saved_file.is_some());
}
