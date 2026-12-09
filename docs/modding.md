# Paragon Modding Guide

Paragon mods are native Bevy ECS plugins built on `paragon-plugin`. Mods read live engine components and resources directly (enabling parallel Bevy scheduling), compose cleanly with other mods through keyed/prioritized hooks, integrate with Dragon Age's native Scaleform `.swf`/`.gfx` UI, and persist settings and per-save state automatically.

## 1. Registering a Mod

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

Systems registered in `Update` can attach to any stage of Paragon's frame loop:

1. `ModStage::PreInput` — before window/action input dispatch
2. `ModStage::InputDispatch` — read `ModKeyActionFired`, `ModHeldActions`, `PauseKeyPressed`
3. `ModStage::PreWorldTick` — before `paragon-core` rules step; `ModActions` flushed at end
4. `ModStage::WorldTick` — core simulation tick
5. `ModStage::PostWorldTick` — after rules step; read typed gameplay messages (`DamageDealt`, `SpellCast`, `EffectApplied`, `EffectRemoved`, `CreatureDied`, `CommandEnded`, `CooldownStarted`, `AreaChanged`, `CombatStateChanged`, `DialogueLine`, `GameLoaded`); `ModActions` flushed at end
6. `ModStage::ModeUpdate` — after `GameMode` transitions
7. `ModStage::FrameStep` — camera, animations, options sync
8. `ModStage::InterfaceUpdate` — Scaleform movie state & invokes
9. `ModStage::OnSaveCapture` (gated by `.run_if(on_save_capture)`) — write to `ModCoSave`
10. `ModStage::OnSaveRestore` (gated by `.run_if(on_save_restore)`) — read from `ModCoSave`

## 3. Direct ECS Resources & Hooks

- **World & Objects**: `WorldClock`, `ActiveHero`, `ActiveParty`, `PartyData`, `Objects`, `ParagonObjects`, `CreatureData`, `Place`, `Orders`, `EffectList`, `Abilities`, `Stats`.
- **Command & Script Interception**: `ModHooks::add_command_gate_keyed` (Allow / Block / HoldConjure) and `ModHooks::add_script_interceptor_keyed` (Allow / Block / Handled on NWScript VM calls).
- **Physics & Pathfinding**: `ModPhysics` (`ground_height`, `trace_ground_surface`, `line_of_sight`, `raycast`) and `ModPathfinder` (`find_path`, `line_of_sight`, `room_shown`).
- **Camera**: `ModCameraState` (live pose, FOV, tactical/loading flags, `project_to_screen`) and `ModCameraDirector` (`focus_creature_for`, `pan_to_for`, `set_free_view_for` for direct free-fly camera control).
- **Actions**: `ModActions` (`clear_commands`, `select_controlled`, `queue_attack`, `queue_use_ability`, `spawn_vfx`, `remove_vfx`, `play_creature_animation`, `set_animation_frozen`, `set_paused`, `take_screenshot`, etc.).
- **Asset Layering (`DAOLib` parity)**: `Install` (`Arc<paragon_assets::Index>`) supports `add_override_folder`, `remove_override_folder`, `reload_override_folders`, and `add_virtual_file`, always resolved behind the user's `override/` folder and ahead of add-ins, packages, and ERF/RIM archives (including additive `.gda` M2DA tables).

## 4. Native Scaleform GUI & Options

- **Standalone & Child `.swf` Movies**: Register standalone movies via `ModScaleform::register_movie` (`ModMovieSpec { name, swf, scale_mode, visible, is_hud, hide_in_screenshots }`) or inject child `.swf` clips into vanilla movies via `register_child_swf` + `load_into("navbar", "MyClip_mc", "my_child.swf")`.
- **Bytecode Patching & Bridges**: Use `add_movie_patch` (powered by `paragon_gui::patch`), `add_external_handler`, `add_fscommand_handler`, `add_image_provider`, and `queue_invoke`.
- **Options & Modal Keymaps**: Register a `ModOptionSection` in `ModOptionsRegistry`. Toggles and choices patch directly into `optionsmenu.swf` and persist to `<config>/mods/<mod_id>.ini`. Keybinds patch into Controls → Key Bindings and persist to `KeyBindings.ini`. Use `ModOptionEntry::keybind_in_keymap` + `ModOptionsRegistry::set_keymap_active` for modal bindings (like Photo Cam flight keys) that never conflict with vanilla keys when inactive.

## 5. Inspection & Live Reload

When built with `--features remote` and `PARAGON_REMOTE=15702`, call `paragon/mods` to inspect loaded mods, options, active keymaps, Scaleform movies/patches/handlers, hooks, and mounted override folders. Pass `{"reload": true}` to rescan mounted `override/` folders and bump movie patch generations without restarting.

See `mods/turn_based` and `mods/photo_cam` for complete reference mods.
