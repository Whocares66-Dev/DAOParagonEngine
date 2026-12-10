# Paragon Modding Guide

Paragon mods are native Bevy ECS plugins that depend directly on `paragon-engine` and `paragon-plugin`. Because the entire engine is a library crate (`paragon-engine`) and `paragon` is only a thin launcher binary, mods have direct native access to every functional engine subsystem—world, camera, movement/physics, pathfinding, input, audio, conversation, creature animation/appearance, rendering, screenshots, save/load, scripting, and Scaleform GUI—without shadow proxy wrappers.

## 1. Crate Architecture

```
paragon (thin launcher binary: main.rs)
  ├── paragon-engine (full engine library: all real ECS resources, components, messages, system sets)
  ├── mods/turn_based (depends directly on paragon-engine + paragon-plugin)
  └── mods/photo_cam  (depends directly on paragon-engine + paragon-plugin)
```

Every mod implements `ParagonMod` and optionally ships a `mod.toml` manifest:

```toml
[mod]
id = "my_mod"
name = "My Mod"
version = "0.1.0"
author = "Author"
description = "Short summary."
dependencies = []
load_after = []
override_dir = "override"
entry_point = "builtin"
```

```rust
use paragon_engine::camera::GameCamera;
use paragon_engine::input::{Inputs, UnderCursor};
use paragon_plugin::prelude::*;

pub struct MyMod;

impl ParagonMod for MyMod {
    fn metadata(&self) -> ModMetadata {
        ModMetadata {
            id: "my_mod".into(),
            name: "My Mod".into(),
            version: "0.1.0".into(),
            ..Default::default()
        }
    }

    fn register(&self, app: &mut App) {
        app.add_systems(Update, my_tick.in_set(ModStage::PostWorldTick));
    }
}
```

## 2. Frame Lifecycle (`ModStage`)

Systems registered in `Update` can attach to any stage of Paragon's frame loop (or directly before/after any engine `SystemSet`):

1. `ModStage::PreInput` — before window/action input dispatch
2. `ModStage::InputDispatch` — read `Inputs`, `ModKeyActionFired`, `PauseKeyPressed`
3. `ModStage::PreWorldTick` — before `paragon-core` rules step; `ModActions` flushed at end
4. `ModStage::WorldTick` — core simulation tick
5. `ModStage::PostWorldTick` — after rules step; read typed gameplay messages (`DamageDealt`, `SpellCast`, `EffectApplied`, `EffectRemoved`, `CreatureDied`, `CommandEnded`, `CooldownStarted`, `AreaChanged`, `CombatStateChanged`, `DialogueLine`, `GameLoaded`); `ModActions` flushed at end
6. `ModStage::ModeUpdate` — after `GameMode` transitions
7. `ModStage::FrameStep` — camera, animations, options sync
8. `ModStage::InterfaceUpdate` — Scaleform movie state & invokes
9. `ModStage::OnSaveCapture` (gated by `.run_if(on_save_capture)`) — write to `ModCoSave`
10. `ModStage::OnSaveRestore` (gated by `.run_if(on_save_restore)`) — read from `ModCoSave`

## 3. Direct Engine ECS Access (`paragon-engine` + `paragon-core`)

Mods read and mutate real engine ECS types directly with standard Bevy `Res`, `ResMut`, `Query`, and `MessageReader`/`MessageWriter`:

- **Simulation & Objects (`paragon-core`)**: `WorldClock`, `ActiveHero`, `ActiveParty`, `PartyData`, `Objects`, `ParagonObjects`, `CreatureData`, `Place`, `Orders`, `EffectList`, `Abilities`, `Stats`, `ParagonWorld`.
- **Camera (`paragon_engine::camera`)**: `GameCamera` (`is_on`, `is_placed`, `is_tactical_view`, `eye`, `heading`, `pitch`, `fov_degrees`, `rig`, `controller`), `CameraTarget`, plus Bevy's own `Camera` & `GlobalTransform`.
- **Physics & Pathfinding (`paragon_engine::movement`)**: `ground::Ground` (`ground_height`, `first_cast`, `line_of_sight`, `ray_clear`, `sphere_clear`, `cursor_hits`, `camera_sweep`, `box_overlaps`, `room_of`, `rooms_seen`), `walk::{LevelGrid, find_path, room_shown, current, shown_grid_in}`, `follow::Controlled`.
- **Input (`paragon_engine::input`)**: `ActionKeys`, `Inputs` (`is_down`, `is_custom_down`, `axis_pair`), `UnderCursor`, `KeyMessage`, `MouseButtons`, `MouseOptions`, `Orbit`, `ContextCommands`, `ModeContext`.
- **Audio, Dialogue & Cutscenes (`paragon_engine::{audio, conversation}`)**: `Music`, `MusicCommand`, `Mixer`, `Voices`, `InterfaceSounds`, `Talks`, `StartConversation`, `Cutscenes`, `CutsceneSound`.
- **Rendering, Screenshots & Portraits (`paragon_engine::{render, ui}`)**: `render::screenshot::{ScreenshotRequest, Screenshots}`, `render::grade::AreaGradeSetting`, `render::render_path::AreaLight`, `ui::loadscreen::LoadScreen`, `ui::portrait::{Studio, PortraitNames, Registered}`.
- **Assets & Layering (`paragon_engine::world::level::Install`)**: `Install` (`Arc<paragon_assets::Index>`) supports `add_override_folder`, `remove_override_folder`, `reload_override_folders`, and `add_virtual_file` (`DAOLib` parity—always resolved behind the user's `override/` folder and ahead of add-ins, packages, and archives, including additive `*.gda` M2DA tables).

## 4. Multi-Mod Composition Coordinators (`paragon-plugin`)

Where multiple mods could conflict over a shared resource, `paragon-plugin` provides keyed, prioritized coordinators:

- **Command & NWScript Interception**: `ModHooks::add_command_gate_keyed` (`Allow` / `Block` / `HoldConjure`) and `ModHooks::add_script_interceptor_keyed` (`Allow` / `Block` / `Handled` on NWScript VM calls).
- **Camera Priority Stack**: `ModCameraDirector` (`focus_creature_for`, `pan_to_for`, `set_free_view_for`—lowest priority wins; automatically saves & restores prior rig pose and FOV when a free-fly view ends).
- **Ref-Counted Host Overrides**: `ModPauseGate`, `ModSpeedOverride`, `ModHudOverrides` (`set_suppress_pause_indicator`, `set_hide_hud`), and `ModWorldDraw` (3D ground decal & path overlays).
- **Native Scaleform GUI & Options**:
  - `ModScaleform`: standalone `.swf` movies (`ModMovieSpec { name, swf, scale_mode, visible, is_hud, hide_in_screenshots }` with synchronous transitive `ImportAssets`/`ImportAssets2` inlining for Frame 1 GFx parity), child `.swf` injection (`register_child_swf` + `load_into`), prioritized bytecode patching (`paragon_gui::patch`), `ExternalInterface`/`fscommand` handlers, custom `img://` providers, and `queue_invoke`.
  - `ModOptionsRegistry`: declarative toggles, choices, and global or modal keybindings (`keybind_in_keymap` + `set_keymap_active`) patched directly into `optionsmenu.swf` and persisted to `<config>/mods/<mod_id>.ini` and `KeyBindings.ini`.
  - `ModCoSave`: per-save JSON mod state (`<save>.cosave.json`) automatically captured and restored alongside save files.

## 5. Inspection & Live Reload

When built with `--features remote` and `PARAGON_REMOTE=15702`, call `paragon/mods` to inspect loaded mods, options, active keymaps, Scaleform movies/patches/handlers, hooks, and mounted override folders. Pass `{"reload": true}` to rescan mounted `override/` folders and bump movie patch generations without restarting.

See `mods/turn_based` and `mods/photo_cam` for complete reference mods.
