# Paragon Modding Guide (WASM + Reflection-Driven Bevy ECS)

Paragon supports portable, sandboxed **WebAssembly Component Model (`.wasm`)** mods that plug directly into Paragon's Bevy ECS schedule, read-only reflected components and resources, cross-mod shared state, engine action/hook coordinators, Scaleform UI, options/keybindings, camera director, and asset override layering.

A single compiled `.wasm` mod runs identically on macOS (Apple Silicon / Intel), Windows x64, and Linux x64 without recompiling `paragon`. Every mod system runs as a real non-exclusive Bevy `System` (`SystemAccess::Shared(FilteredAccessSet)`)—never a `&mut World` barrier—so Bevy's multi-threaded scheduler executes non-conflicting mod and engine systems in parallel, and traps or runaway loops are isolated and automatically cleaned up without crashing the game.

---

## 1. Installing & Discovering Mods

Paragon discovers mods automatically from immediate subdirectories containing a `modinfo.json` across these roots (in precedence order—later roots override earlier mods with the same folder name):

1. `<exe_dir>/mods/` (the mods that come with Paragon, or portable ones; `Contents/Resources/mods/` in the macOS app)
2. `<profile>/Paragon/Mods/` (`~/Documents/BioWare/Dragon Age/Paragon/Mods/` on macOS; `<Documents>\BioWare\Dragon Age\Paragon\Mods\` on Windows)
3. `PARAGON_MODS` environment variable (path-separated list of directories for local development and testing)

Set `PARAGON_NO_MODS=1` to disable all external and built-in mods for clean vanilla parity comparisons.

### Mod Directory Layout

```text
<mods_dir>/photocam/
├── modinfo.json              # Mod metadata displayed in Downloadable Content -> Paragon Mods
├── icon.png                  # Optional preview image referenced by `image` in `modinfo.json`
├── photo_cam.wasm            # Auto-detected single WebAssembly Component (`wasm32-wasip2`)
├── ui/                       # Mod-local assets read via `assets::read_mod_file`
│   ├── photocam.swf
│   └── photocam_navbar.swf
└── override/                 # Optional DAO overrides (.gda, .ncs, .dds, .erf, .pak) auto-mounted on Install
```

### Asset-only mods and `.pak` archives

Textures, models, tables and scripts need no code: put `modinfo.json` beside an `override/` folder that holds loose files, `.erf` archives, or `.pak` archives. [`PBR.md`](PBR.md) lists the names of PBR textures.

```text
<mods_dir>/dark_ice_blade/
├── modinfo.json
└── override/
    ├── gen_im_wep_mel_lsw_rev_pbr_base.dds
    ├── gen_im_wep_mel_lsw_rev_pbr_orm.dds
    └── gen_im_wep_mel_lsw_rev_pbr_normal.dds
```

For large asset packs (such as multi-gigabyte BC7 PBR overhauls), you can package files into a **`.pak` archive**—a standard ZIP or ZIP64 archive using `STORE` (0), `DEFLATE` (8), or `ZSTD` (93) compression. Paragon reads `.pak` archives directly on Windows, macOS, and Linux with no extraction step:

- **Single-file asset mod:** drop `<mods_dir>/dark_ice_blade.pak` directly into `Paragon/Mods/` containing `modinfo.json`, an optional preview `icon.png`/`icon.dds`, and `override/...` inside the archive. Its filename stem (`dark_ice_blade`) is its mod ID; an unpacked folder with the same ID takes precedence over the `.pak`.
- **Archive inside `override/`:** place one or more `*.pak` (or `*.erf`) archives inside `packages/core/override/` or `<mods_dir>/<mod>/override/`. Loose files in a folder always take precedence over `.pak`/`.erf` archives in that same folder, and later alphabetical archives override earlier ones.

Paragon takes each file from the first place that has it: the player's own `packages/core/override/`, then the enabled mods, then add-ins and the game's files.

### `modinfo.json`

```json
{
  "name": "Photo Cam",
  "version": "0.1.0",
  "author": "Whocares66-Dev",
  "link": "https://github.com/Whocares66-Dev/DAOPhotoCam",
  "image": "icon.png",
  "description": "Free-flying camera for Dragon Age: Origins"
}
```

- **Folder name as ID**: The mod folder's name (e.g. `photocam/`) is the mod's internal ID.
- **On or off by default**: A mod is on as soon as it is installed, unless its `modinfo.json` has `"disabled_default": true`. The mods that come with Paragon have it, so the game plays as the original until you turn them on.
- **Alphabetical load order**: Mods load in case-insensitive alphabetical order by folder name—later mods override earlier ones (matching DAOLib's plugin order, with no dependency graph or cycles).
- **Convention over config**: Place at most one `*.wasm` component in the mod root (omit for asset-only mods) and an optional `override/` directory; both are detected automatically. WIT ABI compatibility (`paragon:modding@0.1.0`) is enforced by Wasmtime at instantiation.
- **In-game management**: Open **Downloadable Content -> Paragon Mods** from the Start Menu to inspect mod details and toggle mods on/off live. Your choices are kept in `<profile>/Settings/mods.json` (`{"disabled": ["my_textures"], "enabled": ["photocam"]}`): `disabled` holds the mods you turned off, `enabled` only those with `disabled_default` that you turned on. A mod in neither list follows its `disabled_default`.

---

## 2. Writing a WASM Mod in Rust (`paragon-mod-sdk`)

Mods depend **only** on `paragon-mod-sdk` (never on `paragon-engine`, `paragon-core`, or `bevy`), targeting `wit/paragon-mod.wit` (`package paragon:modding@0.1.0`):

```rust
use paragon_mod_sdk::{
    CapabilityFlags, ModStage, ParagonWasmMod, SystemSpec, Vec3, ecs, export_paragon_mod, log, schedule,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct PlaceView {
    area: u32,
    position: Vec3,
}

#[derive(Default)]
pub struct MyMod;

impl ParagonWasmMod for MyMod {
    fn init(&mut self) {
        schedule::register_system(
            SystemSpec::new("tick", ModStage::PostWorldTick)
                .read_resource("ActiveHero")
                .read_component("Place")
                .with_capabilities(CapabilityFlags::OBJECTS | CapabilityFlags::SHARED_STATE),
        );
        log::info("my_mod initialized");
    }

    fn run_system(&mut self, name: &str) {
        if name == "tick" {
            let hero_id: Option<u32> = ecs::get_resource("ActiveHero");
            if let Some(hero) = hero_id.and_then(ecs::entity_from_object) {
                if let Some(place) = ecs::get_component::<PlaceView>(hero, "Place") {
                    ecs::set_shared("my_mod:area", &place.area);
                    let _ = place.position;
                }
            }
        }
    }
}

export_paragon_mod!(MyMod);
```

### Building a Mod

`rust-toolchain.toml` includes the `wasm32-wasip2` target automatically. Build one or all built-in mods:

```sh
python3 tools/build_wasm_mod.py --all          # all mods/* crates (Windows/macOS/Linux)
python3 tools/build_wasm_mod.py mods/photocam  # single mod
```

This compiles each mod with `cargo build --target wasm32-wasip2 --release` (with `--remap-path-prefix` path scrubbing) and places the resulting `<pkg>.wasm` next to `modinfo.json` (gitignored). `tools/package.py` and `tools/release.py` invoke this automatically when packaging releases.

---

## 3. Reflection-Driven Bevy ECS & Parallel Scheduling

Engine ECS data structures (`Object`, `Place`, `CreatureData`, `Orders`, `Effects`, `Abilities`, `Holdings`, `ItemData`, `ScriptState`, `Placeable`, `Trigger`, `Waypoint`, `WorldClock`, `ActiveHero`, `PartyData`, `State<GameMode>`, `GameCamera`, `LoadScreen`, `WasmInputFrame`, etc.) are exposed **automatically** through Bevy's `Reflect` + `AppTypeRegistry` with zero hand-mirrored WIT boilerplate. Any new reflected `Component` or `Resource` registered in `paragon-core` or `paragon-engine` becomes immediately discoverable and usable by mods.

### Read-Only Reflected ECS, Shared Mod State & Introspection

- **Introspection**: Call `ecs::list_types()` to enumerate all reflected components and resources, and `ecs::describe_type("Place")` to fetch a JSON schema listing the type's kind, fields, and enum variants.
- **Read-only native ECS**: Any reflected `Component` or `Resource` registered in `AppTypeRegistry` (matched by full Rust path or unique short name, e.g. `"Place"`, `"WorldClock"`, `"State<GameMode>"`, `"GameCamera"`) can be declared in `read_component(...)` / `read_resource(...)` and deserialized with `ecs::get_component::<T>` / `ecs::ComponentBatch::read` (batched single-FFI read) / `ecs::get_resource::<T>`. Static 2DA (`m2da_*`) and `talk_string` reads are cached automatically inside `paragon-mod-sdk`.
- **Safe mutations only via engine APIs**: Reflected Bevy components and resources are strictly read-only so mods cannot bypass engine invariants (physics/walk-mesh stamps, perception, script state, combat rules). All gameplay, camera, UI, and world mutations go through the explicit coordinator interfaces below (`host-actions`, `host-hooks`, `host-camera`, `host-hud`, `host-scaleform`, etc.).
- **Cross-mod shared state**: Mods that want to publish lightweight JSON state to other mods (for example `photocam` publishing `"photo_cam:active"`) declare `CapabilityFlags::SHARED_STATE` and use `ecs::get_shared::<T>` / `ecs::set_shared` / `ecs::remove_shared_state`.
- **Zero-cost when unused**: If no `.wasm` mods are loaded, `WasmModsPlugin` installs **zero** systems into `Update`.

### Composable Multi-Mod Coordinators (`CapabilityFlags`)

Thin hand-curated WIT interfaces remain only for non-reflectable capabilities and multi-mod conflict resolution (automatically scoped to `mod_id` for clean unload/fault recovery):

- `host-schedule`: register named systems on `Startup`, `PreInput`, `InputDispatch`, `PreWorldTick`, `WorldTick`, `PostWorldTick`, `ModeUpdate`, `FrameStep`, `InterfaceUpdate`, `OnSaveCapture`, and `OnSaveRestore` with host-evaluated run conditions (`ALWAYS`, `EXPLORE_OR_COMBAT`, `ON_SAVE_CAPTURE`, `ON_SAVE_RESTORE`).
- `host-camera` (`ModCameraDirector`): `set_free_view`, `focus_creature`, `pan_to`, `release`.
- `host-hud` (`ModHudOverrides`, `ModPauseGate`, `ModSpeedOverride`): `set_hide_hud`, `set_suppress_pause_indicator`, `set_pause_intercept`, `set_speed_override`.
- `host-actions` (`ModActions`, `ScreenshotRequest`): `set_paused`, `take_screenshot`, `clear_commands`, `select_controlled`, `poke_ai`, `queue_attack`, `queue_use_ability`, `queue_move_to_object`, `display_floaty`, `signal_module_event`, `set_cooldown`, `remove_effect_type`, `set_animation_frozen`, `face_target`, `spawn_vfx`, `remove_vfx`, `play_creature_animation`, `set_local_var`, `set_plot_flag`, `apply_effect`, `spawn_object`, `destroy_object`, `give_item`, `set_ability`, `run_script`.
- `host-hooks` (`ModHooks`, `EffectClockControl`): optional synchronous `command-gate-guest` (`export_paragon_mod!(MyMod, command_gate)`) and `effect-gate-guest` (`export_paragon_mod!(MyMod, effect_gate)`) hooks with zero-overhead atomic enable/disable toggles, damage scaling, script pause suppression, and per-creature effect/regen/cooldown clocks.
- `host-combat`: `is_hostile`, `attack_approach`, `find_path`, `room_shown`, `request_portrait`, `active_step_timing`, `creature_anim_seconds`.
- `host-options` (`ModOptionsRegistry`, `ModCoSave`): declarative toggles, choices, global keybinds, modal keymaps patched into `optionsmenu.swf` + persisted to `Settings/mods/<mod_id>.ini` & `KeyBindings.ini`, plus per-save `<save>.cosave.json` co-saves.
- `host-scaleform` (`ModScaleform`): standalone `.swf` movies (`hide_in_screenshots`), child `.swf` injection (`load_into`), `queue_invoke`, GUI sounds, and synchronous `ExternalInterface` / `fscommand` prefix handlers.
- `host-events`: per-stage snapshotted typed gameplay events (`damage_dealt`, `spell_cast`, `effect_applied`, `effect_removed`, `creature_died`, `command_ended`, `cooldown_started`, `area_changed`, `combat_state_changed`, `dialogue_line`, `game_loaded`).
- `host-world-draw` (`ModWorldDraw`): 3D ground paths, rings, markers, and decals in Dragon Age Z-up coordinates.
- `host-assets`: sandboxed `read_mod_file` (confined strictly to `<mod_root>/`) and `add_virtual_override`.
- `host-remote`: register custom MCP / remote tools (`remote::register_tool`) handled synchronously on the main thread via `ParagonWasmMod::on_remote_tool`, exposed automatically over `paragon/mod_tools` & `paragon/mod_tool` and dynamically surfaced to AI agents by `tools/paragon_mcp.py`.

---

## 4. Sandboxing, Fault Isolation & Hot-Reload

- **Sandboxing**: WASI Preview 2 runs with no preopened host directories, no network access, and a per-call fuel budget (`PARAGON_MOD_FUEL`, default `50_000_000`).
- **Crash isolation**: If a mod traps or runs out of fuel, Paragon catches the error, logs the Wasmtime backtrace, marks the mod `faulted`, and automatically releases its camera/HUD/pause/speed overrides, hooks, modal keymaps, and Scaleform movies/handlers via deferred commands.
- **Inspection & live reload**: With `--features remote` and `PARAGON_REMOTE=<port>`, call `paragon/mods` to inspect loaded WASM mods, registered systems, options, Scaleform movies/handlers, and fault status. Pass `{"reload": true}` to cleanly unload and reload both `.wasm` mods and `override/` folders from disk without restarting Paragon.

See [`mods/photocam`](../mods/photocam) for the complete reference WASM mod.
