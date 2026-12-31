//! End-to-end tests for `paragon-wasm` including reflection-driven ECS access and live execution
//! of `mods/photocam/photo_cam.wasm`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy_app::App;
use bevy_ecs::message::Messages;
use bevy_ecs::reflect::{AppTypeRegistry, ReflectResource};
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::Schedules;
use bevy_ecs::world::CommandQueue;
use bevy_ecs::world::unsafe_world_cell::UnsafeWorldCell;
use bevy_input::ButtonInput;
use bevy_input::keyboard::KeyCode;
use bevy_input::mouse::{AccumulatedMouseMotion, MouseButton, MouseScrollUnit, MouseWheel};
use bevy_reflect::Reflect;
use bevy_state::app::StatesPlugin;
use bevy_state::prelude::AppExtStates;
use bevy_state::state::{NextState, State};
use bevy_time::{Real, Time};
use paragon_core::camera::{CameraController, CameraRig};
use paragon_core::world::World as ParagonWorld;
use paragon_core::world::state::object::place::Place;
use paragon_math::math::{Quat, Vec3};
use paragon_plugin::ModRegistry;
use paragon_plugin::actions::{ModAction, ModActions};
use paragon_plugin::camera::{CameraFocusTarget, ModCameraDirector};
use paragon_plugin::gui::{ModScaleform, ModSoundRequest, PointerOverGui, ScaleformValue};
use paragon_plugin::hooks::{ModHudOverrides, ModKeyActionFired, ModPauseGate};
use paragon_plugin::options::ModOptionsRegistry;
use paragon_types::GameMode;

use crate::{
    EngineHostAdapter, HostEngineAdapter, ModSharedResources, WasmModConfig, WasmModManager, WasmModStatus,
    WasmModsPlugin, call_discovered_mod_tool, load_discovered_mods, reload_discovered_mods, resolve_sandboxed_mod_file,
    set_discovered_mod_enabled,
};

#[derive(Default)]
struct MockEngineState {
    held_actions: HashSet<String>,
    screenshots: Vec<bool>,
}

#[derive(Clone, Default)]
struct MockEngineAdapter(Arc<Mutex<MockEngineState>>);

impl EngineHostAdapter for MockEngineAdapter {
    unsafe fn is_custom_action_down(&self, _world: UnsafeWorldCell<'_>, action: &str) -> bool {
        self.0.lock().unwrap().held_actions.contains(action)
    }

    fn queue_screenshot(&self, commands: &mut CommandQueue, hide_mod_ui: bool) {
        let state = Arc::clone(&self.0);
        commands.push(move |_world: &mut bevy_ecs::world::World| {
            state.lock().unwrap().screenshots.push(hide_mod_ui);
        });
    }
}

/// Headless reflected stand-in for `paragon_engine::camera::GameCamera` using the real `CameraRig`/`CameraController`.
#[derive(Resource, Default, Reflect)]
#[reflect(Resource)]
struct GameCamera {
    controller: CameraController,
    rig: CameraRig,
    on: bool,
    placed: bool,
}

/// Headless reflected stand-in for `paragon_engine::ui::loadscreen::LoadScreen`.
#[derive(Resource, Default, Reflect)]
#[reflect(Resource)]
struct LoadScreen {
    up: bool,
    kind: String,
    outro: bool,
    movie: bool,
}

fn workspace_mods_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join("mods")
}

/// Ensures `mods/<mod_folder>/<wasm_name>` is compiled up to date via `cargo build --target wasm32-wasip2 --release`
/// so `cargo test --workspace` works on a fresh checkout with no prebuilt `.wasm` blobs checked into git.
fn ensure_built_wasm_mod(mod_folder: &str, wasm_name: &str) -> PathBuf {
    static BUILD_LOCK: Mutex<()> = Mutex::new(());
    let _guard = BUILD_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let mod_dir = workspace_mods_dir().join(mod_folder);
    let manifest = mod_dir.join("Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = std::process::Command::new(&cargo)
        .args(["build", "--manifest-path"])
        .arg(&manifest)
        .args(["--target", "wasm32-wasip2", "--release", "--target-dir"])
        // The mod's own folder, where the component is read from below, whatever CARGO_TARGET_DIR the tests run under.
        .arg(mod_dir.join("target"))
        .status()
        .expect("failed to invoke cargo for WASM mod build");
    assert!(status.success(), "cargo build failed for {}", manifest.display());

    let built = mod_dir.join("target/wasm32-wasip2/release").join(wasm_name);
    assert!(built.is_file(), "expected compiled component at {}", built.display());
    let wasm_out = mod_dir.join(wasm_name);
    std::fs::copy(&built, &wasm_out).expect("failed to copy compiled .wasm into mod directory");
    wasm_out
}

/// Discovers the shipped mods, which start off, and turns on `mod_ids`.
fn load_and_enable(app: &mut App, mod_ids: &[&str]) {
    assert_eq!(
        load_discovered_mods(app.world_mut()),
        0,
        "shipped mods must be off by default"
    );
    for mod_id in mod_ids {
        assert_eq!(
            set_discovered_mod_enabled(app.world_mut(), mod_id, true),
            Ok(WasmModStatus::Active),
            "expected {mod_id} to load"
        );
    }
}

#[test]
fn mods_follow_disabled_default_until_the_player_chooses() {
    let dir = std::env::temp_dir().join(format!("paragon_wasm_choices_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mods_dir = dir.join("mods");
    for (id, info) in [
        ("Shipped", r#"{"name": "Shipped", "disabled_default": true}"#),
        ("Installed", r#"{"name": "Installed"}"#),
        ("Explicit", r#"{"name": "Explicit", "disabled_default": false}"#),
    ] {
        std::fs::create_dir_all(mods_dir.join(id)).unwrap();
        std::fs::write(mods_dir.join(id).join("modinfo.json"), info).unwrap();
    }
    let state_file = dir.join("Settings/mods.json");
    let start = || {
        let mut app = App::new();
        app.add_plugins(WasmModsPlugin::with_config(WasmModConfig {
            search_dirs: vec![mods_dir.clone()],
            state_file: Some(state_file.clone()),
            fuel_per_call: crate::DEFAULT_CALL_FUEL,
        }));
        load_discovered_mods(app.world_mut());
        app
    };
    let on = |app: &App| {
        // An explicit `false` is the same as no value.
        let status = app.world().resource::<WasmModManager>().status_of("Explicit");
        assert_eq!(status, Some(WasmModStatus::AssetOnly));
        ["Shipped", "Installed"].map(|id| {
            let status = app.world().resource::<WasmModManager>().status_of(id).unwrap();
            status == WasmModStatus::AssetOnly
        })
    };

    // No mods.json: each mod's own default.
    let mut app = start();
    assert_eq!(on(&app), [false, true]);

    // The player's choices override both defaults and are remembered at the next start.
    set_discovered_mod_enabled(app.world_mut(), "Shipped", true).unwrap();
    set_discovered_mod_enabled(app.world_mut(), "Installed", false).unwrap();
    assert_eq!(on(&app), [true, false]);
    let saved =
        || -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap() };
    assert_eq!(
        saved(),
        serde_json::json!({"disabled": ["installed"], "enabled": ["shipped"]})
    );
    let mut app = start();
    assert_eq!(on(&app), [true, false]);

    // And they can be reversed. A mod that is on by default needs no `enabled` entry.
    set_discovered_mod_enabled(app.world_mut(), "Shipped", false).unwrap();
    set_discovered_mod_enabled(app.world_mut(), "Installed", true).unwrap();
    assert_eq!(saved(), serde_json::json!({"disabled": ["shipped"]}));
    assert_eq!(on(&start()), [false, true]);

    // A mods.json written before there was an `enabled` list still turns its mods off, and no others.
    std::fs::write(&state_file, r#"{"disabled": ["installed"]}"#).unwrap();
    assert_eq!(on(&start()), [false, false]);
    std::fs::write(&state_file, r#"{"disabled": ["shipped"]}"#).unwrap();
    assert_eq!(on(&start()), [false, true]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sandboxed_mod_file_rejects_traversal_and_absolute_paths() {
    let dir = std::env::temp_dir().join(format!("paragon_wasm_sandbox_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ui")).unwrap();
    std::fs::write(dir.join("ui/ok.txt"), b"hello").unwrap();

    assert!(resolve_sandboxed_mod_file(&dir, "ui/ok.txt").is_ok());
    assert!(resolve_sandboxed_mod_file(&dir, "").is_err());
    assert!(resolve_sandboxed_mod_file(&dir, "../etc/passwd").is_err());
    assert!(resolve_sandboxed_mod_file(&dir, "ui/../../outside").is_err());
    assert!(resolve_sandboxed_mod_file(&dir, "/etc/passwd").is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reflection_introspection_and_serialization_work_on_core_types() {
    use crate::reflect_ecs::{describe_type_schema, list_ecs_types, resolve_type_registration, serialize_reflect};

    let mut app = App::new();
    app.add_plugins((
        StatesPlugin,
        WasmModsPlugin::with_config(WasmModConfig {
            search_dirs: Vec::new(),
            state_file: None,
            fuel_per_call: crate::DEFAULT_CALL_FUEL,
        }),
    ))
    .init_state::<GameMode>();
    ParagonWorld::install(app.world_mut());

    let atr = app.world().resource::<AppTypeRegistry>().0.clone();

    // 1. Core components and resources appear automatically in `list_ecs_types`.
    let types = {
        let reg = atr.read();
        list_ecs_types(&reg)
    };
    assert!(types.iter().any(|t| t.ends_with("::Place")), "types: {types:?}");
    assert!(types.iter().any(|t| t.ends_with("::Object")), "types: {types:?}");
    assert!(types.iter().any(|t| t.ends_with("::WorldClock")), "types: {types:?}");
    assert!(
        types.iter().any(|t| t.ends_with("::WasmInputFrame")),
        "types: {types:?}"
    );
    assert!(types.iter().any(|t| t.contains("GameMode")), "types: {types:?}");

    // 2. Schema introspection reports `Place` as a component and `WorldClock` as a resource.
    {
        let reg = atr.read();
        let place_reg = resolve_type_registration(&reg, "Place").expect("Place registered");
        let place_schema: serde_json::Value = serde_json::from_str(&describe_type_schema(place_reg)).unwrap();
        assert_eq!(place_schema["is_component"], true);
        assert!(place_schema["fields"]["position"].is_string());

        let clock_reg = resolve_type_registration(&reg, "WorldClock").expect("WorldClock registered");
        let clock_schema: serde_json::Value = serde_json::from_str(&describe_type_schema(clock_reg)).unwrap();
        assert_eq!(clock_schema["is_resource"], true);
    }

    // 3. `State<GameMode>` serializes cleanly as a JSON string ("Explore").
    {
        let reg = atr.read();
        let mode_state = app.world().resource::<State<GameMode>>();
        let json = serialize_reflect(mode_state, &reg).unwrap();
        let parsed: String = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, "Explore");
    }
}

#[test]
fn photocam_wasm_mod_runs_end_to_end_in_bevy_ecs() {
    let mods_dir = workspace_mods_dir();
    let wasm_file = ensure_built_wasm_mod("photocam", "photo_cam.wasm");
    assert!(wasm_file.is_file());

    let mock = MockEngineAdapter::default();

    // Camera positioned at (10, 20, 3) looking along +X (heading = 0, pitch = 0) with 55 deg FOV.
    // Note: `Quat::y_axis()` is camera forward, so rotating +Y by -90 deg around Z gives +X.
    let mut cam = GameCamera {
        on: true,
        placed: true,
        ..GameCamera::default()
    };
    cam.rig.place = [10.0, 20.0, 3.0, 1.0];
    let half = -std::f32::consts::FRAC_PI_4;
    cam.rig.orientation = Quat::from_xyzw(0.0, 0.0, half.sin(), half.cos());
    cam.rig.fov = 55.0;

    let mut app = App::new();
    app.add_plugins((
        StatesPlugin,
        WasmModsPlugin::with_config(WasmModConfig {
            search_dirs: vec![mods_dir],
            state_file: None,
            fuel_per_call: crate::DEFAULT_CALL_FUEL,
        }),
    ))
    .init_state::<GameMode>()
    .insert_resource(HostEngineAdapter(Arc::new(mock.clone())))
    .insert_resource(cam)
    .insert_resource(LoadScreen {
        up: false,
        kind: "Town".to_owned(),
        outro: false,
        movie: false,
    })
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<AccumulatedMouseMotion>()
    .init_resource::<PointerOverGui>()
    .init_resource::<Time<Real>>()
    .add_message::<MouseWheel>();
    ParagonWorld::install(app.world_mut());

    // Dynamically discover & initialize photo_cam.wasm from disk.
    load_and_enable(&mut app, &["photocam"]);

    assert_eq!(
        app.world().resource::<WasmModManager>().status_of("photocam"),
        Some(WasmModStatus::Active)
    );
    assert!(app.world().resource::<ModRegistry>().get("photocam").is_some());

    // Verify options & modal keymap registration.
    {
        let opts = app.world().resource::<ModOptionsRegistry>();
        assert!(opts.get_keybind("photocam", "PhotoCamToggle").is_some());
        assert!(opts.get_keybind("photocam", "PhotoCamForward").is_some());
        assert!(opts.get_keybind("photocam", "PhotoCamExit").is_some());
    }

    // Verify Scaleform standalone movie & navbar child SWF loaded via sandboxed host-assets.
    {
        let sf = app.world().resource::<ModScaleform>();
        let movies = sf.movies_snapshot();
        let panel = movies
            .iter()
            .find(|m| m.name == "photocam")
            .expect("photocam movie registered");
        assert!(panel.hide_in_screenshots);
        assert!(!panel.visible);
        assert!(panel.swf.len() > 1000);
        assert!(sf.child_swf("photocam_navbar.swf").is_some());
        assert!(!sf.child_loads_for("navbar").is_empty());

        // Synchronous ExternalInterface query works immediately before activation.
        assert_eq!(
            sf.handle_external("photocam", "PhotoCam_GetState", &[]),
            Some(ScaleformValue::String("off".to_owned()))
        );
    }

    // Verify dynamic shared resource published by the WASM mod.
    assert_eq!(
        app.world().resource::<ModSharedResources>().get("photo_cam:active"),
        Some("false")
    );

    // Trigger Photo Cam via F8 hotkey (`ModKeyActionFired`) in Explore mode.
    app.world_mut()
        .resource_mut::<Messages<ModKeyActionFired>>()
        .write(ModKeyActionFired {
            action: "PhotoCamToggle".to_owned(),
        });
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(100));
    app.update();

    assert!(app.world().resource::<ModHudOverrides>().is_hud_hidden());
    assert!(
        app.world()
            .resource::<ModHudOverrides>()
            .is_pause_indicator_suppressed()
    );
    assert!(app.world().resource::<ModPauseGate>().is_intercepted());
    assert!(
        app.world()
            .resource::<ModOptionsRegistry>()
            .is_keymap_active("photo_cam")
    );
    assert_eq!(
        app.world().resource::<ModSharedResources>().get("photo_cam:active"),
        Some("true")
    );
    assert!(
        app.world_mut()
            .resource_mut::<ModActions>()
            .drain()
            .contains(&ModAction::SetPaused {
                paused: true,
                by_player: false,
            })
    );

    let initial_pose = match app.world().resource::<ModCameraDirector>().target() {
        Some(CameraFocusTarget::Free(pose)) => pose,
        other => panic!("expected FreeCameraPose, got {other:?}"),
    };
    assert!((initial_pose.eye.x - 10.0).abs() < 1e-4);
    assert!((initial_pose.fov_degrees - 55.0).abs() < 1e-4);

    // Synchronous ExternalInterface state reflects active session.
    {
        let sf = app.world().resource::<ModScaleform>();
        assert!(sf.is_movie_visible("photocam"));
        let state = sf
            .handle_external("photocam", "PhotoCam_GetState", &[])
            .expect("PhotoCam_GetState reply");
        assert!(
            state.as_str().is_some_and(|s| s.starts_with("0|55.000|")),
            "unexpected state: {state:?}"
        );
        let invokes = sf.drain_invokes();
        assert!(invokes.iter().any(|i| i.movie == "photocam" && i.method == "setShown"));
        assert!(invokes.iter().any(|i| i.movie == "photocam" && i.method == "refresh"));
    }

    // Hold forward + Shift+wheel zoom + right-mouse look and step one 0.1s frame.
    mock.0.lock().unwrap().held_actions.insert("PhotoCamForward".to_owned());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    *app.world_mut().resource_mut::<AccumulatedMouseMotion>() = bevy_math_vec2(100.0, 0.0);
    app.world_mut()
        .resource_mut::<Messages<MouseWheel>>()
        .write(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 1.0,
            window: bevy_ecs::entity::Entity::PLACEHOLDER,
            phase: bevy_input::touch::TouchPhase::Moved,
        });
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(100));
    app.update();

    let moved_pose = match app.world().resource::<ModCameraDirector>().target() {
        Some(CameraFocusTarget::Free(pose)) => pose,
        other => panic!("expected FreeCameraPose, got {other:?}"),
    };
    assert!(moved_pose.hold_cursor, "right mouse drag should hold cursor");
    assert!(
        moved_pose.heading < -0.1,
        "mouse right should turn clockwise (-heading)"
    );
    assert!(
        (moved_pose.fov_degrees - 50.0).abs() < 1e-4,
        "Shift+wheel should narrow FOV to 50"
    );
    assert!(
        (moved_pose.eye - initial_pose.eye).length() > 0.3,
        "forward flight should move camera"
    );

    // Exercise Scaleform ExternalInterface commands: lock, set FOV, set speed, clean capture.
    {
        let sf = app.world().resource::<ModScaleform>();
        sf.handle_external("photocam", "PhotoCam_SetLocked", &[ScaleformValue::Bool(true)]);
        sf.handle_external("photocam", "PhotoCam_SetFov", &[ScaleformValue::Number(35.0)]);
        sf.handle_external("photocam", "PhotoCam_SetSpeed", &[ScaleformValue::Number(12.0)]);
        sf.handle_external("photocam", "PhotoCam_Capture", &[]);
    }
    *app.world_mut().resource_mut::<AccumulatedMouseMotion>() = bevy_math_vec2(0.0, 0.0);
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(100));
    app.update();

    assert_eq!(mock.0.lock().unwrap().screenshots, vec![true]);
    let locked_pose = match app.world().resource::<ModCameraDirector>().target() {
        Some(CameraFocusTarget::Free(pose)) => pose,
        other => panic!("expected FreeCameraPose, got {other:?}"),
    };
    assert!(!locked_pose.hold_cursor, "locked camera releases cursor");
    assert!((locked_pose.fov_degrees - 35.0).abs() < 1e-4);
    assert!(
        (locked_pose.eye - moved_pose.eye).length() < 1e-5,
        "locked camera must not move even while PhotoCamForward is held"
    );

    // Exit Photo Cam via ExternalInterface -> all host overrides restored cleanly.
    app.world()
        .resource::<ModScaleform>()
        .handle_external("photocam", "PhotoCam_Exit", &[]);
    app.update();

    assert!(app.world().resource::<ModCameraDirector>().target().is_none());
    assert!(!app.world().resource::<ModHudOverrides>().is_hud_hidden());
    assert!(
        !app.world()
            .resource::<ModHudOverrides>()
            .is_pause_indicator_suppressed()
    );
    assert!(!app.world().resource::<ModPauseGate>().is_intercepted());
    assert!(
        !app.world()
            .resource::<ModOptionsRegistry>()
            .is_keymap_active("photo_cam")
    );
    assert!(!app.world().resource::<ModScaleform>().is_movie_visible("photocam"));
    assert_eq!(
        app.world().resource::<ModSharedResources>().get("photo_cam:active"),
        Some("false")
    );
    assert!(
        app.world()
            .resource::<ModScaleform>()
            .drain_sounds()
            .contains(&ModSoundRequest::GuiSound {
                row: 4,
                column: "Click".to_owned(),
            })
    );
    assert!(
        app.world_mut()
            .resource_mut::<ModActions>()
            .drain()
            .contains(&ModAction::SetPaused {
                paused: false,
                by_player: false,
            })
    );

    // Start again, then verify auto-exit when leaving Explore/Combat (e.g. entering Dialog).
    app.world()
        .resource::<ModScaleform>()
        .handle_external("photocam", "PhotoCam_Toggle", &[]);
    app.update();
    assert!(app.world().resource::<ModCameraDirector>().is_free_view());

    app.world_mut()
        .resource_mut::<NextState<GameMode>>()
        .set(GameMode::Dialog);
    app.update();
    assert!(
        app.world().resource::<ModCameraDirector>().target().is_none(),
        "leaving explore/combat must auto-exit Photo Cam"
    );

    // Verify hot-reload cleans up old state/movies and reloads cleanly.
    let reloaded = reload_discovered_mods(app.world_mut());
    assert!(reloaded >= 1);
    assert_eq!(
        app.world().resource::<WasmModManager>().status_of("photocam"),
        Some(WasmModStatus::Active)
    );
    assert_eq!(
        app.world().resource::<ModSharedResources>().get("photo_cam:active"),
        Some("false")
    );

    // Return to Explore mode so Photo Cam MCP tools see an available camera.
    app.world_mut()
        .resource_mut::<NextState<GameMode>>()
        .set(GameMode::Explore);
    app.update();

    // Verify remote / MCP tool registration and live execution (photocam_state, toggle, pose, move, lock).
    {
        let tools = app.world().resource::<WasmModManager>().remote_tools();
        let names: Vec<&str> = tools
            .iter()
            .filter(|t| t.mod_id == "photocam")
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "photocam_lock",
                "photocam_move",
                "photocam_pose",
                "photocam_state",
                "photocam_toggle"
            ]
        );
        assert!(tools.iter().find(|t| t.name == "photocam_state").unwrap().read_only);
        assert!(!tools.iter().find(|t| t.name == "photocam_pose").unwrap().read_only);

        let st = call_discovered_mod_tool(app.world_mut(), "photocam_state", "{}").unwrap();
        assert_eq!(st["available"], true);
        assert_eq!(st["on"], false);

        let started = call_discovered_mod_tool(app.world_mut(), "photocam_toggle", r#"{"on": true}"#).unwrap();
        assert_eq!(started["on"], true);
        assert!(app.world().resource::<ModCameraDirector>().is_free_view());
        assert!(app.world().resource::<ModHudOverrides>().is_hud_hidden());

        // Aim at the real hero object ID (`ActiveHero`) via `lookAt` + `distance`.
        let hero_id = ParagonWorld::from_ecs(app.world()).hero();
        let hero_entity = ParagonWorld::from_ecs(app.world()).entity_of(hero_id).unwrap();
        app.world_mut()
            .entity_mut(hero_entity)
            .insert(Place::new(1, Vec3::new(5.0, 5.0, 0.0)));
        let posed = call_discovered_mod_tool(
            app.world_mut(),
            "photocam_pose",
            &format!(
                r#"{{"lookAt": "0x{hero_id:x}", "distance": 4.0, "facingDegrees": 0.0, "pitchDegrees": 0.0, "fovDegrees": 40.0}}"#
            ),
        )
        .unwrap();
        assert!((posed["eye"]["x"].as_f64().unwrap() - 5.0).abs() < 1e-3);
        assert!((posed["eye"]["y"].as_f64().unwrap() - 9.0).abs() < 1e-3);
        assert!((posed["eye"]["z"].as_f64().unwrap() - 1.5).abs() < 1e-3);
        assert!((posed["fovDegrees"].as_f64().unwrap() - 40.0).abs() < 1e-3);

        let moved = call_discovered_mod_tool(app.world_mut(), "photocam_move", r#"{"up": 1.0}"#).unwrap();
        assert!((moved["eye"]["z"].as_f64().unwrap() - 2.5).abs() < 1e-3);

        let locked = call_discovered_mod_tool(app.world_mut(), "photocam_lock", r#"{"locked": true}"#).unwrap();
        assert_eq!(locked["locked"], true);

        let stopped = call_discovered_mod_tool(app.world_mut(), "photocam_toggle", r#"{"on": false}"#).unwrap();
        assert_eq!(stopped["on"], false);
        assert!(app.world().resource::<ModCameraDirector>().target().is_none());
    }

    // Verify disabling unloads the mod cleanly (including removing its MCP tools) and re-enabling brings it back.
    assert_eq!(
        set_discovered_mod_enabled(app.world_mut(), "photocam", false),
        Ok(WasmModStatus::Disabled)
    );
    assert!(
        !app.world()
            .resource::<WasmModManager>()
            .remote_tools()
            .iter()
            .any(|t| t.mod_id == "photocam")
    );
    assert!(app.world().resource::<ModRegistry>().get("photocam").is_none());
    assert!(
        app.world()
            .resource::<ModOptionsRegistry>()
            .get_keybind("photocam", "PhotoCamToggle")
            .is_none()
    );
    assert!(
        !app.world()
            .resource::<ModScaleform>()
            .movies_snapshot()
            .iter()
            .any(|m| m.name == "photocam")
    );

    assert_eq!(
        set_discovered_mod_enabled(app.world_mut(), "photocam", true),
        Ok(WasmModStatus::Active)
    );
    assert!(app.world().resource::<ModRegistry>().get("photocam").is_some());
    assert!(
        app.world()
            .resource::<ModOptionsRegistry>()
            .get_keybind("photocam", "PhotoCamToggle")
            .is_some()
    );
    assert!(
        app.world()
            .resource::<ModScaleform>()
            .movies_snapshot()
            .iter()
            .any(|m| m.name == "photocam")
    );
}

#[test]
fn fault_cleanup_releases_all_mod_overrides_scaleform_and_entities() {
    use crate::host::OwnedModHandles;
    use crate::runtime::cleanup_mod_resources;
    use paragon_plugin::camera::FreeCameraPose;
    use paragon_plugin::gui::{ModMovieSpec, ScaleformScaleMode};
    use paragon_plugin::hooks::ModSpeedOverride;
    use paragon_plugin::options::{ModOptionSection, ModOptionsTab};

    let mut app = App::new();
    app.add_plugins(paragon_plugin::ParagonModHostPlugin);
    let world = app.world_mut();

    world.resource_mut::<ModCameraDirector>().set_free_view_for(
        "bad_mod",
        -50,
        FreeCameraPose {
            eye: Vec3::ZERO,
            heading: 0.0,
            pitch: 0.0,
            fov_degrees: 60.0,
            hold_cursor: true,
        },
    );
    world.resource_mut::<ModHudOverrides>().set_hide_hud("bad_mod", true);
    world
        .resource_mut::<ModHudOverrides>()
        .set_suppress_pause_indicator("bad_mod", true);
    world.resource_mut::<ModPauseGate>().set_intercept("bad_mod", true);
    world
        .resource_mut::<ModSpeedOverride>()
        .set_for("bad_mod", 0, Some(2.0));
    {
        let mut opts = world.resource_mut::<ModOptionsRegistry>();
        opts.register_section(ModOptionSection {
            mod_id: "bad_mod".to_owned(),
            title: "Bad".to_owned(),
            tab: ModOptionsTab::Game,
            column: None,
            entries: Vec::new(),
        });
        opts.set_keymap_active("bad_km", true);
    }
    {
        let sf = world.resource::<ModScaleform>();
        sf.register_movie(ModMovieSpec {
            name: "bad_movie".to_owned(),
            swf: vec![1, 2, 3],
            scale_mode: ScaleformScaleMode::NoScale,
            visible: true,
            is_hud: false,
            hide_in_screenshots: true,
        });
        sf.register_child_swf("bad_child.swf", vec![4, 5, 6]);
        sf.load_into("navbar", "Bad_mc", "bad_child.swf");
        sf.add_external_handler("wasm:bad_mod:ext:Bad_", 0, Arc::new(|_, _, _| None));
    }

    let mut owned = OwnedModHandles::default();
    owned.movies.insert("bad_movie".to_owned());
    owned.child_swfs.insert("bad_child.swf".to_owned());
    owned.child_loads.insert(("navbar".to_owned(), "Bad_mc".to_owned()));
    owned.external_handler_ids.insert("wasm:bad_mod:ext:Bad_".to_owned());
    owned.active_keymaps.insert("bad_km".to_owned());
    owned.registered_options = true;

    cleanup_mod_resources(world, "bad_mod", &owned);

    assert!(world.resource::<ModCameraDirector>().target().is_none());
    assert!(!world.resource::<ModHudOverrides>().is_hud_hidden());
    assert!(!world.resource::<ModHudOverrides>().is_pause_indicator_suppressed());
    assert!(!world.resource::<ModPauseGate>().is_intercepted());
    assert!(!world.resource::<ModSpeedOverride>().is_active());
    assert!(!world.resource::<ModOptionsRegistry>().is_keymap_active("bad_km"));
    assert!(
        world
            .resource::<ModOptionsRegistry>()
            .sections()
            .iter()
            .all(|s| s.mod_id != "bad_mod")
    );
    let sf = world.resource::<ModScaleform>();
    assert!(sf.movies_snapshot().is_empty());
    assert!(sf.child_swf("bad_child.swf").is_none());
    assert!(sf.child_loads_for("navbar").is_empty());
    assert!(sf.external_handler_descriptors().is_empty());
}

#[test]
fn wasm_systems_use_shared_parallel_access_and_add_zero_barriers_when_empty() {
    use crate::abi::types::{CapabilityFlags as Cap, ModStage, SystemRunCondition as Cond};
    use crate::host::RegisteredWasmSystem;
    use crate::system::{WasmModSystemsSet, resolve_and_build_access};
    use bevy_app::Update;
    use bevy_ecs::schedule::SystemSet;

    // 1. With zero mods loaded, WasmModsPlugin adds ZERO systems to Update.
    let mut app = App::new();
    app.add_plugins(WasmModsPlugin::with_config(WasmModConfig {
        search_dirs: Vec::new(),
        state_file: None,
        fuel_per_call: crate::DEFAULT_CALL_FUEL,
    }));
    assert_eq!(load_discovered_mods(app.world_mut()), 0);
    app.update();
    let has_wasm_systems = app
        .world()
        .get_resource::<Schedules>()
        .and_then(|s| s.get(Update))
        .and_then(|sched| sched.graph().systems_in_set(WasmModSystemsSet.intern()).ok())
        .is_some_and(|keys| !keys.is_empty());
    assert!(
        !has_wasm_systems,
        "empty mod set must schedule zero WASM systems in Update"
    );

    // 2. Two WASM systems declaring read-only ECS access + disjoint capabilities have compatible
    // `FilteredAccessSet`s, proving Bevy's multi-threaded scheduler runs them in parallel.
    let spec_camera_mod = RegisteredWasmSystem {
        name: "camera_tick".to_owned(),
        stage: ModStage::FrameStep,
        condition: Cond::ALWAYS,
        read_resources: vec!["WorldClock".to_owned()],
        read_components: vec!["Place".to_owned()],
        capabilities: Cap::CAMERA_DIRECTOR,
    };
    let spec_draw_mod = RegisteredWasmSystem {
        name: "draw_tick".to_owned(),
        stage: ModStage::FrameStep,
        condition: Cond::ALWAYS,
        read_resources: vec!["WorldClock".to_owned()],
        read_components: vec!["Place".to_owned(), "Waypoint".to_owned()],
        capabilities: Cap::WORLD_DRAW,
    };
    let (_, access_a) = resolve_and_build_access(app.world_mut(), "mod_a", &spec_camera_mod);
    let (_, access_b) = resolve_and_build_access(app.world_mut(), "mod_b", &spec_draw_mod);
    assert!(
        access_a.is_compatible(&access_b),
        "disjoint capability writers sharing read-only ECS components/resources must be parallel-compatible"
    );

    // 3. Two WASM systems declaring the same writable capability (`SHARED_STATE`) properly conflict.
    let spec_shared_1 = RegisteredWasmSystem {
        name: "shared_1".to_owned(),
        stage: ModStage::FrameStep,
        condition: Cond::ALWAYS,
        read_resources: Vec::new(),
        read_components: Vec::new(),
        capabilities: Cap::SHARED_STATE,
    };
    let spec_shared_2 = RegisteredWasmSystem {
        name: "shared_2".to_owned(),
        stage: ModStage::FrameStep,
        condition: Cond::ALWAYS,
        read_resources: Vec::new(),
        read_components: Vec::new(),
        capabilities: Cap::SHARED_STATE,
    };
    let (_, access_s1) = resolve_and_build_access(app.world_mut(), "mod_s1", &spec_shared_1);
    let (_, access_s2) = resolve_and_build_access(app.world_mut(), "mod_s2", &spec_shared_2);
    assert!(
        !access_s1.is_compatible(&access_s2),
        "two systems writing ModSharedResources via SHARED_STATE must be serialized by Bevy"
    );
}

fn bevy_math_vec2(x: f32, y: f32) -> bevy_input::mouse::AccumulatedMouseMotion {
    let mut m = bevy_input::mouse::AccumulatedMouseMotion::default();
    m.delta.x = x;
    m.delta.y = y;
    m
}

#[test]
fn turnbased_wasm_mod_runs_end_to_end_in_bevy_ecs() {
    use paragon_core::game::commands::CommandData;
    use paragon_core::modding::{CommandDecision, CommandSource, EffectClockControl, ModHooks};
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::{ActiveHero, ActiveModule};
    use paragon_plugin::gui::PortraitNames;

    let wasm_path = ensure_built_wasm_mod("turnbased", "turn_based.wasm");

    let temp_dir = std::env::temp_dir().join(format!(
        "paragon_wasm_turnbased_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mod_dir = temp_dir.join("turnbased");
    std::fs::create_dir_all(&mod_dir).unwrap();
    std::fs::copy(&wasm_path, mod_dir.join("turn_based.wasm")).unwrap();
    std::fs::write(
        mod_dir.join("modinfo.json"),
        r#"{
            "name": "Turn-Based Combat",
            "version": "0.1.0",
            "author": "Whocares66-Dev",
            "link": "https://github.com/Whocares66-Dev/DAOParagonEngine/mods/turnbased",
            "image": "icon.png",
            "description": "Play Dragon Age: Origins fights in tactical turns."
        }"#,
    )
    .unwrap();

    let mut app = App::new();
    app.add_plugins((
        StatesPlugin,
        WasmModsPlugin::with_config(WasmModConfig {
            search_dirs: vec![temp_dir.clone()],
            state_file: None,
            fuel_per_call: crate::DEFAULT_CALL_FUEL,
        }),
    ))
    .init_state::<GameMode>()
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<AccumulatedMouseMotion>()
    .init_resource::<PointerOverGui>()
    .init_resource::<PortraitNames>()
    .init_resource::<Time<Real>>()
    .add_message::<MouseWheel>();
    ParagonWorld::install(app.world_mut());

    // Dynamically discover & initialize turn_based.wasm from disk.
    let loaded = load_discovered_mods(app.world_mut());
    assert_eq!(loaded, 1, "expected turn_based.wasm to load");
    assert_eq!(
        app.world().resource::<WasmModManager>().status_of("turnbased"),
        Some(WasmModStatus::Active)
    );
    assert!(
        app.world().resource::<ModHooks>().has_command_gates(),
        "turnbased WASM mod must install its synchronous CommandGate"
    );

    // Verify options, Scaleform movies, and MCP tools registered cleanly.
    {
        let opts = app.world().resource::<ModOptionsRegistry>();
        assert_eq!(opts.get_bool("turnbased", "TurnBasedCombat"), Some(true));
        assert!(opts.get_keybind("turnbased", "TurnBasedEndTurn").is_some());

        let sf = app.world().resource::<ModScaleform>();
        assert!(sf.movies_snapshot().iter().any(|m| m.name == "turnorder"));
        assert!(sf.child_swf("turnbased_tactics.swf").is_some());
        assert!(!sf.child_loads_for("tactics").is_empty());

        let tools = app.world().resource::<WasmModManager>().remote_tools();
        for expected in [
            "turnbased_state",
            "turnbased_toggle",
            "turnbased_end_turn",
            "turnbased_delay",
            "turnbased_pause",
        ] {
            assert!(
                tools.iter().any(|t| t.name == expected),
                "expected MCP tool {expected:?} to be registered"
            );
        }
    }

    // Exercise MCP turnbased_toggle out of combat.
    {
        let toggled = call_discovered_mod_tool(app.world_mut(), "turnbased_toggle", r#"{"enabled":false}"#)
            .expect("turnbased_toggle(false) succeeds out of combat");
        assert_eq!(toggled["enabled"], false);
        assert_eq!(
            app.world()
                .resource::<ModOptionsRegistry>()
                .get_bool("turnbased", "TurnBasedCombat"),
            Some(false)
        );
        let reenabled = call_discovered_mod_tool(app.world_mut(), "turnbased_toggle", r#"{"enabled":true}"#)
            .expect("turnbased_toggle(true) succeeds out of combat");
        assert_eq!(reenabled["enabled"], true);
    }

    // Build a live combat encounter in ParagonWorld (hero + hostile darkspawn within combat radius).
    let (hero, foe) = {
        use paragon_core::game::combat::combat_data::CombatState;
        use paragon_core::game::party::membership;
        let rules = ParagonWorld::from_ecs_mut(app.world_mut());
        let area = rules.add(ObjectType::Area, "test_area", "test_area", 0, Vec3::ZERO);
        let hero = rules.add(ObjectType::Creature, "player", "player", area, Vec3::ZERO);
        let foe = rules.add(
            ObjectType::Creature,
            "darkspawn",
            "darkspawn",
            area,
            Vec3::new(3.0, 0.0, 0.0),
        );
        rules.set_group_id(hero, 0);
        rules.set_group_id(foe, 1);
        membership::set_follower_state(rules, hero, membership::ACTIVE);
        if let Some(a) = rules.activity_mut(hero) {
            a.active = true;
        }
        if let Some(a) = rules.activity_mut(foe) {
            a.active = true;
        }
        if let Some(c) = rules.creature_mut(hero) {
            c.combat.set_state(CombatState::InCombat);
        }
        if let Some(c) = rules.creature_mut(foe) {
            c.combat.set_state(CombatState::InCombat);
        }
        app.world_mut().resource_mut::<ActiveModule>().0 = 999;
        app.world_mut().resource_mut::<ActiveHero>().0 = hero;
        (hero, foe)
    };
    app.world_mut()
        .resource_mut::<PortraitNames>()
        .0
        .insert(hero, "po_hero".to_owned());

    // Step frame: turn-based combat starts, holds effects, populates Scaleform TB_GetView.
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(16));
    app.update();

    let state = call_discovered_mod_tool(app.world_mut(), "turnbased_state", "{}").expect("turnbased_state succeeds");
    assert_eq!(state["in_combat"], true, "expected combat to start: {state}");
    let active_id = state["budget"]["active_id"].as_u64().expect("active_id present") as u32;
    assert!(active_id == hero || active_id == foe);
    let inactive_id = if active_id == hero { foe } else { hero };

    assert!(
        app.world().resource::<EffectClockControl>().is_held(),
        "turn-based combat must hold shared effect clocks"
    );
    assert!(
        app.world().resource::<ModScaleform>().is_movie_visible("turnorder"),
        "turnorder.swf must become visible in combat"
    );

    let view = app
        .world()
        .resource::<ModScaleform>()
        .handle_external("turnorder", "TB_GetView", &[])
        .expect("TB_GetView reply");
    let view_str = view.as_str().expect("TB_GetView returns string");
    assert!(
        view_str.starts_with("14\u{001F}1\u{001F}"),
        "unexpected TB_GetView: {view_str:?}"
    );
    assert!(view_str.contains("po_hero.dds"), "expected portrait name in TB_GetView");

    // Verify synchronous CommandGate blocks the non-active fighter.
    {
        let rules = ParagonWorld::from_ecs(app.world());
        let attack_cmd = CommandData {
            kind: 1,
            objects: vec![active_id],
            ..Default::default()
        };
        let blocked_decision = rules.evaluate_command_gates(
            &paragon_core::world::game::NoTables,
            inactive_id,
            &attack_cmd,
            CommandSource::Script,
        );
        assert_eq!(
            blocked_decision,
            CommandDecision::Block,
            "non-active fighter must be blocked by WASM on-command-gate"
        );
    }

    // Deactivating the sole enemy (e.g. Harrowing spirit wolf `SetObjectActive(false)`) ends combat cleanly.
    {
        let rules = ParagonWorld::from_ecs_mut(app.world_mut());
        if let Some(a) = rules.activity_mut(foe) {
            a.active = false;
        }
    }
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(16));
    app.update();
    let after_deact = call_discovered_mod_tool(app.world_mut(), "turnbased_state", "{}").unwrap();
    assert_eq!(
        after_deact["in_combat"], false,
        "deactivating the last enemy must end turn-based combat: {after_deact}"
    );
    assert!(!app.world().resource::<EffectClockControl>().is_held());
    assert!(!app.world().resource::<ModScaleform>().is_movie_visible("turnorder"));

    // Disabling the mod cleanly removes command gate, releases EffectClockControl, and hides turnorder.swf.
    assert_eq!(
        set_discovered_mod_enabled(app.world_mut(), "turnbased", false).unwrap(),
        WasmModStatus::Disabled
    );
    assert!(!app.world().resource::<ModHooks>().has_command_gates());
    assert!(!app.world().resource::<EffectClockControl>().is_held());
    assert!(
        !app.world()
            .resource::<ModScaleform>()
            .movies_snapshot()
            .iter()
            .any(|m| m.name == "turnorder")
    );
    assert!(app.world().resource::<WasmModManager>().remote_tools().is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn built_in_wasm_mods_localize_options_and_scaleform_words_for_ru_ru() {
    let photo_wasm = ensure_built_wasm_mod("photocam", "photo_cam.wasm");
    let turn_wasm = ensure_built_wasm_mod("turnbased", "turn_based.wasm");
    let mods_src = workspace_mods_dir();

    let temp_dir = std::env::temp_dir().join(format!("paragon_wasm_i18n_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);

    for (id, wasm_path) in [("photocam", &photo_wasm), ("turnbased", &turn_wasm)] {
        let dst = temp_dir.join(id);
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::copy(mods_src.join(id).join("modinfo.json"), dst.join("modinfo.json")).unwrap();
        std::fs::copy(wasm_path, dst.join(wasm_path.file_name().unwrap())).unwrap();
    }

    let mut app = App::new();
    app.add_plugins(WasmModsPlugin::with_config(WasmModConfig {
        search_dirs: vec![temp_dir.clone()],
        state_file: None,
        ..Default::default()
    }))
    .insert_resource(ModOptionsRegistry::default())
    .insert_resource(ModScaleform::default())
    .insert_resource(ModCameraDirector::default())
    .insert_resource(ModActions::default())
    .insert_resource(ModHudOverrides::default())
    .insert_resource(ModPauseGate::default())
    .insert_resource(paragon_core::modding::ModHooks::default())
    .insert_resource(paragon_core::modding::EffectClockControl::default())
    .insert_resource(paragon_plugin::hooks::ModSpeedOverride::default())
    .insert_resource(paragon_plugin::world_draw::ModWorldDraw::default())
    .insert_resource(paragon_plugin::combat::ModTables::default())
    .insert_resource(HostEngineAdapter(Arc::new(MockEngineAdapter::default())));

    app.world_mut()
        .resource_mut::<WasmModManager>()
        .set_locale_override(Some("ru-ru".to_owned()));

    load_and_enable(&mut app, &["photocam", "turnbased"]);

    // Verify localized option titles & entries registered into ModOptionsRegistry.
    {
        let opts = app.world().resource::<ModOptionsRegistry>();
        let sections = opts.sections();
        let photo = sections
            .iter()
            .find(|s| s.mod_id == "photocam")
            .expect("photocam section");
        assert_eq!(photo.title, "Фоторежим");
        assert_eq!(
            photo.entries.iter().find(|e| e.key == "PhotoCamLock").unwrap().label,
            "Закрепить камеру"
        );

        let tb = sections
            .iter()
            .find(|s| s.mod_id == "turnbased")
            .expect("turnbased section");
        assert_eq!(tb.title, "Пошаговый");
        assert_eq!(
            tb.entries.iter().find(|e| e.key == "TurnBasedCombat").unwrap().label,
            "Пошаговый бой"
        );
    }

    // Verify Scaleform ExternalInterface word tables for both mods.
    {
        let sf = app.world().resource::<ModScaleform>();
        let photo_words = sf
            .handle_external("photocam", "PhotoCam_GetWords", &[])
            .expect("PhotoCam_GetWords reply");
        let photo_str = photo_words.as_str().expect("PhotoCam_GetWords returns string");
        assert!(photo_str.contains("Photo Cam\u{001F}Фоторежим"), "got: {photo_str:?}");
        assert!(photo_str.contains("Capture\u{001F}Снимок"), "got: {photo_str:?}");
        assert!(photo_str.contains("{0} m/s\u{001F}{0} м/с"), "got: {photo_str:?}");

        let tb_words = sf
            .handle_external("turnorder", "TB_GetWords", &[])
            .expect("TB_GetWords reply");
        let tb_str = tb_words.as_str().expect("TB_GetWords returns string");
        assert!(tb_str.contains("Delay\u{001F}Отложить"), "got: {tb_str:?}");
        assert!(tb_str.contains("End\u{001F}Конец"), "got: {tb_str:?}");
        assert!(
            tb_str.contains("Use when turn-based\u{001F}Использовать в пошаговом бою"),
            "got: {tb_str:?}"
        );
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn batched_components_script_state_plot_flag_step_timing_and_effect_gate_cleanup() {
    use crate::abi::{host_combat, host_ecs};
    use crate::host::{OwnedModHandles, WasmModStoreData, with_scoped_world};
    use crate::runtime::cleanup_mod_resources;
    use paragon_core::game::carry_out::{Entry, SubAction};
    use paragon_core::modding::{EffectDecision, EffectGate, ModHooks};
    use paragon_core::world::state::object::ObjectType;

    struct DummyEffectGate;
    impl EffectGate for DummyEffectGate {
        fn on_effect(
            &self,
            _: &ParagonWorld,
            _: &dyn paragon_core::world::game::Data,
            _: u32,
            _: &paragon_core::game::effects::EffectData,
        ) -> EffectDecision {
            EffectDecision::Allow
        }
    }

    let mut app = App::new();
    app.add_plugins((
        StatesPlugin,
        WasmModsPlugin::with_config(WasmModConfig {
            search_dirs: Vec::new(),
            state_file: None,
            fuel_per_call: crate::DEFAULT_CALL_FUEL,
        }),
    ))
    .init_state::<GameMode>();
    ParagonWorld::install(app.world_mut());

    let (npc, npc_entity) = {
        let rules = ParagonWorld::from_ecs_mut(app.world_mut());
        let area = rules.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let npc = rules.add(ObjectType::Creature, "npc", "npc", area, Vec3::new(1.0, 2.0, 3.0));
        let ss = rules.script_state_mut(npc).unwrap();
        ss.script = "npc_ai".to_owned();
        ss.locals.ints.insert("HP_PHASE".to_owned(), 2);
        let mut wait_entry = Entry::new(SubAction::Wait { ms: 2000 }, true);
        wait_entry.spent_ms = 500;
        wait_entry.length_ms = 2000;
        rules.orders_mut(npc).unwrap().sub_actions.push(wait_entry);
        rules
            .plots_mut()
            .manager
            .load(&[("plot_demo".to_owned(), [1 << 5, 0, 0, 0])]);
        let ent = rules.entity_of(npc).unwrap();
        (npc, ent)
    };

    // Exercise host-ecs::get_components, get_plot_flag, and host-combat::query_active_step directly.
    let engine = wasmtime::Engine::default();
    let mut store = wasmtime::Store::new(
        &engine,
        WasmModStoreData::new("test_mod".to_owned(), PathBuf::new(), "en-us".to_owned()),
    );
    with_scoped_world(&mut store, app.world_mut(), |store| {
        let data = store.data_mut();
        let batch = host_ecs::Host::get_components(
            data,
            npc_entity.to_bits(),
            vec!["Place".to_owned(), "ScriptState".to_owned(), "ItemData".to_owned()],
        );
        assert_eq!(batch.len(), 3);
        let place_val: serde_json::Value = serde_json::from_str(batch[0].as_deref().unwrap()).unwrap();
        assert_eq!(place_val["position"]["x"], 1.0);
        let ss_val: serde_json::Value = serde_json::from_str(batch[1].as_deref().unwrap()).unwrap();
        assert_eq!(ss_val["script"], "npc_ai");
        assert!(batch[2].is_none(), "creature does not have ItemData");

        assert!(host_ecs::Host::get_plot_flag(data, "plot_demo".to_owned(), 5));
        assert!(!host_ecs::Host::get_plot_flag(data, "plot_demo".to_owned(), 6));

        host_ecs::Host::set_shared_state(data, "test_mod:flag".to_owned(), "true".to_owned());
        assert_eq!(
            host_ecs::Host::get_shared_state(data, "test_mod:flag".to_owned()).as_deref(),
            Some("true")
        );
        assert!(host_ecs::Host::remove_shared_state(data, "test_mod:flag".to_owned()));
        assert!(!host_ecs::Host::remove_shared_state(data, "test_mod:flag".to_owned()));
        assert_eq!(host_ecs::Host::get_shared_state(data, "test_mod:flag".to_owned()), None);

        let timing = host_combat::Host::query_active_step(data, npc).expect("active Wait sub-action");
        assert_eq!(timing.step_kind, paragon_core::game::commands::SUBACTION_WAIT);
        assert_eq!(timing.spent_ms, 500);
        assert_eq!(timing.length_ms, 2000);
        assert!(timing.uninterruptible);
    });

    // Verify effect gate cleanup removes mod-registered effect gates on unload/fault.
    app.world_mut()
        .resource_mut::<ModHooks>()
        .add_effect_gate_keyed("bad_mod", 0, Arc::new(DummyEffectGate));
    assert!(app.world().resource::<ModHooks>().has_effect_gates());
    let owned = OwnedModHandles {
        has_effect_gate: true,
        ..OwnedModHandles::default()
    };
    cleanup_mod_resources(app.world_mut(), "bad_mod", &owned);
    assert!(!app.world().resource::<ModHooks>().has_effect_gates());
}

#[test]
fn single_file_pak_asset_mod_loads_and_toggles_cleanly() {
    let dir = std::env::temp_dir().join(format!("paragon_wasm_pak_mod_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let game = dir.join("game");
    let mods_dir = dir.join("mods");
    let state_file = dir.join("mods.json");
    std::fs::create_dir_all(game.join("packages/core/data")).unwrap();
    std::fs::create_dir_all(&mods_dir).unwrap();

    let pak_bytes = paragon_assets::pak::build_test_pak(
        &[
            (
                "modinfo.json",
                br#"{ "name": "Packed PBR", "version": "1.0.0" }"#,
                paragon_assets::pak::METHOD_DEFLATE,
            ),
            (
                "override/textures/armor_pbr_base.dds",
                b"zstd_bc7_payload",
                paragon_assets::pak::METHOD_ZSTD,
            ),
        ],
        true,
    );
    std::fs::write(mods_dir.join("packed_pbr.pak"), pak_bytes).unwrap();

    let index = Arc::new(paragon_assets::Index::build(&game, None, None).unwrap());
    let mut app = App::new();
    app.add_plugins(WasmModsPlugin::with_config(WasmModConfig {
        search_dirs: vec![mods_dir],
        state_file: Some(state_file),
        fuel_per_call: crate::DEFAULT_CALL_FUEL,
    }));
    app.insert_resource(paragon_plugin::gui::Install(Arc::clone(&index)));

    assert_eq!(load_discovered_mods(app.world_mut()), 1);
    assert_eq!(index.read("armor_pbr_base.dds").unwrap(), b"zstd_bc7_payload");

    assert_eq!(
        set_discovered_mod_enabled(app.world_mut(), "packed_pbr", false).unwrap(),
        WasmModStatus::Disabled
    );
    assert!(index.read("armor_pbr_base.dds").is_err());

    assert_eq!(
        set_discovered_mod_enabled(app.world_mut(), "packed_pbr", true).unwrap(),
        WasmModStatus::AssetOnly
    );
    assert_eq!(index.read("armor_pbr_base.dds").unwrap(), b"zstd_bc7_payload");

    let _ = std::fs::remove_dir_all(&dir);
}
