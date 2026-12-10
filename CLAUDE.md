# DAOParagonEngine -- project context

Dragon Age: Origins reimplemented on Bevy: 64-bit, a modern renderer, reading the game's own files from the player's install. Feature parity first, then improvement, unless an improvement is obvious and free. `dev/FEASIBILITY.md` covers the technical architecture and format coverage.

Markdown here is not hard-wrapped: one line per paragraph or list item.

## Sibling repositories

Read any sibling repository for reference; write in none except new notes under its `dev/`.

- `C:\project\DAOLib`: reference documentation under `dev/` (script commands, message handlers, AI, saves, files, GUI). Paragon is independent of DAOLib: all game file formats are read and written in pure Rust in `crates/paragon-formats` and `crates/paragon-assets`, with zero C++ DAOLib or DirectXTex build dependencies.
- `C:\project\DAOAddressLibrary`: function IDs and addresses per build (`tools/addrlib.py lookup`). Record newly identified exe names as one line: `ID-or-0xADDR<TAB>name`, kind, summary, evidence.
- `C:\project\DAOElgaraShaders`: vanilla D3D9 renderer reference and HLSL shader decompiler (`tools/shader_hlsl.py`) for rendering parity.
- `C:\project\DAOEluvianMCP`: Eluvian (the running game over MCP, used as the parity oracle) and ghilana (game files over MCP).
- `c:\modding\bevy`: Bevy checkout. Paragon is pinned to `=0.20.0` from crates.io; read the checkout at its tag (`git show v0.20.0:<path>`).

## Layout

The workspace contains 22 packages (`crates/*` and `mods/*`):

```
native/                     paragon_native: standalone C ABI holding only PhysX 5.9.1 collision/CCT geometry queries (paragon_native.h/cpp, physx_queries.h/cpp, physx.cmake, prebuilt/) and FFmpeg Bink video decoding (video.cpp; Windows via vcpkg overlay port vcpkg-ports/ffmpeg, macOS via Homebrew ffmpeg)
crates/paragon/             paragon: thin launcher binary (`src/main.rs`) wiring `paragon-engine` with the built-in mods (`turn-based`, `photo-cam`)
crates/paragon-engine/      paragon-engine: the Bevy engine library crate exposing all runtime subsystems directly as Bevy ECS resources, components, messages, and system sets, one folder per subsystem under `src/`: `app/`, `audio/`, `camera/`, `conversation/`, `creature/`, `frame/`, `input/`, `modes.rs`, `mods/`, `movement/`, `remote/` (behind `remote` feature), `render/` (single forward linear-HDR vanilla-parity path with shaders ported family by family in `render/shaders/`, optional modern enhancements in `render/enhancements.rs`, trees baked by `tools/spt_bake`, GPU/CPU `vfx/` and `cloth/`), `save/`, `scripting/`, `ui/` (Ruffle host and screen sync behind `gui` feature), `world/`; `build.rs` compiles `tools/spt_bake` on Windows
crates/paragon-core/        paragon-core: headless game-rules crate depending only on `bevy_ecs`, `bevy_state`, and the extracted pure/headless crates below (no renderer, window, audio device, or file I/O): scripting VM and commands, world, game (combat, effects, items, party, commands), ai, animation, audio, camera, conversation, frame, game_modes, gui, input, modding, rendering, save, tables, app, and re-exports of `paragon-math`, `paragon-physics`, and `paragon-video`
crates/paragon-formats/     paragon-formats: pure-Rust, zero-dependency readers and writers for the game's file formats (bytes in, plain values out): ERF/RIM, GFF3, GFF4 + GFF4 writer, GDA/M2DA, TLK, DDS, MMH, MSH, MAO, ANI/EVT, GAD, ANB, ARL/RML, ARE, DLG, MOR, PLO, CUT, STG, CIF, WND, PWK, FaceFX (`.fxe`/`.fxa`), FMOD (`.fev`/`.fsb`), NCS, LDF, XML, AddIns, saves
crates/paragon-assets/      paragon-assets: pure-Rust install index, game asset wrappers, and profile/options/save path helpers over `paragon-formats` (optionally re-exports `paragon-native` behind the default `native` feature); `tests/` and `examples/` over the real install
crates/paragon-data/        paragon-data: bridges `paragon-core` with `paragon-assets` and `paragon-formats` with no Bevy (`install_data.rs`, talk tables, templates, clips, sound files, world maps); script inspection examples (`disasm`, `calls`, `census`, `coverage`, `event`, etc. via `cargo run -p paragon-data --example <name>`) and `tests/` over the real install
crates/paragon-native/      paragon-native: CMake/FFI bindings for `native/` (`paragon_native`: PhysX 5.9.1 collision/CCT queries and FFmpeg Bink decoding; `build.rs` prebuilds PhysX once per recipe hash into `../native-build/physx-<key>`)
crates/paragon-gui/         paragon-gui: Scaleform `.gfx` to plain SWF conversion (cutting external images from install atlases) and Ruffle AS2 playback on Bevy's wgpu device behind the `ruffle` feature, with an injected AS2 bridge for `SetVariable`/`GetVariable`/`Invoke` and `fscommand`
crates/paragon-plugin/      paragon-plugin: Bevy-native mod SDK, engine crate re-exports and prelude, dependency-validated `ModRegistry`, `ParagonMod`/`AppModExt` registration, ordered `ModStage` hooks in `Update`, `UiScale`, `ModOptionsRegistry`, optional `native` feature
crates/paragon-convert/     paragon-convert: texture conversions and face bakes (`opt-level = 3` in the dev profile)
crates/paragon-math/        paragon-math: pure math (`Vec2`/`3`/`4`, `Quat`, `Mat4`, `Angle`, easing), MSVC RNG and sort, geodesic sphere, CRT numeric/trim parsers, polygon point-in-poly, millisecond timing, export tags
crates/paragon-types/       paragon-types: shared Bevy ECS/state vocabulary (`GameMode`, `ModeSlots`, `ExploreOrCombat`, `CutsceneLight`, effect duration and atmosphere/glow constants)
crates/paragon-anim/        paragon-anim: pure headless animation primitives (body overlays, clip sets, clip timing, channel controllers, facial animation)
crates/paragon-audio/       paragon-audio: headless audio rules (categories, ducking, emitters, mixer, music controller/themes/ducks, occlusion, reverb, sound manager/objects/sets, voice)
crates/paragon-camera/      paragon-camera: headless camera controller, camera rig, shake, and look latch rules
crates/paragon-input/       paragon-input: pure headless input tables, bindings, input modes, cursor rules, key names, and clicks
crates/paragon-pathfinding/ paragon-pathfinding: pure headless walkgrid, HPA* map abstraction, A* pathfinder, search environment, area-effect marks, and path smoothing
crates/paragon-physics/     paragon-physics: headless cloth simulation, wind, physics actor/scene stepping, and object nodes
crates/paragon-rendering/   paragon-rendering: headless rendering rules (atmosphere, display gamma, emitters, frame effects, lights, material instances, model nodes, remote materials, scene camera/object, shadows, tree LOD, vignette, visual effects, weapon trails)
crates/paragon-video/       paragon-video: headless Bink movie playback and keyframe/audio rules (zero deps)
mods/turn_based/            turn-based: built-in Bevy-native tactical turn-based combat mod depending on `paragon-engine` and `paragon-plugin`
mods/photo_cam/             photo-cam: built-in Bevy-native free-fly photo camera mod depending on `paragon-engine` and `paragon-plugin`
tools/spt_bake/             x86 C++ SpeedTree baker that loads the player's `speedtreert.dll` and writes baked `.spt` geometry/wind tables to a local cache; built by `crates/paragon-engine/build.rs` on Windows
tools/build.ps1             runs cargo inside Visual Studio's x64 environment (`tools/env.ps1`: CMake, Ninja, cl) on Windows
tools/check.ps1             rustfmt, lint check, clippy (`-D warnings`), `paragon-core` intra-doc link check, workspace tests, and workspace build
tools/chain/                automation and gate scripts (`drive.py`, `kinds/`, `port.py`, `packet.py`, `lint.py`, `gate.sh`)
tools/paragon_mcp.py        remote-control MCP server (`.mcp.json`'s `paragon`): launch, screenshot, camera, compare, creatures, command, event, talk, dialogue, choose, pause, trace, cutscene
dev/                        architecture and coverage docs (`FEASIBILITY.md`, `FEATURES.md`, `BASELINE.md`, `COVERAGE.md`, `PHYSX.md`, `AUDIO.md`, `plan.md`, `exe_ledger.csv`, `ledger_notes.csv`)
scratch/                    ignored: extracted files, screenshots, local instances
```

## Building and running

On Windows, run cargo through `tools/build.ps1` (which initializes the VS x64 toolchain for `paragon-native`). On macOS/Linux, invoke `cargo` directly (with Homebrew `ffmpeg` and `cmake`/`ninja` installed).

```powershell
.\tools\check.ps1                                          # format, clippy -D warnings, core doc links, tests, build (-Check: fail on format)
.\tools\build.ps1                                          # cargo build (first build compiles PhysX and FFmpeg, then Bevy)
.\tools\build.ps1 test -p paragon-core                     # headless game-rules tests (no native build needed)
.\tools\build.ps1 test -p paragon-assets                   # install/asset/physics/video tests over the local install
.\tools\build.ps1 run -p paragon                           # launch the game: start-up movies, then start menu
.\tools\build.ps1 run -p paragon -- lak303d                # standalone level, free camera (WASD, QE, right mouse)
.\tools\build.ps1 run -p paragon -- bhm100ar_tower_level_1 # full area: level, placeables, and creatures
.\tools\build.ps1 build -p paragon --features remote       # enable local remote control on 127.0.0.1 when PARAGON_REMOTE=<port> is set
.\tools\build.ps1 build -p paragon --no-default-features   # build without the Ruffle Flash UI
```

The native CMake tree is `build/native` (configured once; delete it to reconfigure). PhysX is prebuilt once per recipe hash into `../native-build/physx-<key>` (`crates/paragon-native/build.rs`).

### Runtime environment switches (`PARAGON_*`)

- **Install, profile, and saves**: `PARAGON_GAME` names the DAO install directory (defaults to GOG's Windows path, or `~/game/dao` on Unix if present). `PARAGON_DOCUMENTS` overrides the player's `Dragon Age` documents folder (`DragonAge.ini`, `AddIns.xml`, `override/`, original saves). `PARAGON_ADDINS` points to player-decrypted add-in archive copies (defaults to `%LOCALAPPDATA%\Paragon\addins` if present). `PARAGON_SAVES` overrides Paragon's save and profile directory (defaults to `%LOCALAPPDATA%\Paragon\saves`, storing `.das` + `.das.met` + `screen.dds` + `.cosave.json` co-save slots under `Characters/` and `Profile.json` for achievements). `PARAGON_OPTIONS` overrides Paragon's `options.ini` path.
- **Startup, gameplay, and remote**: `PARAGON_NEW_GAME="race,gender,class,background[,name]"` starts a new game directly without the chargen screen (race 1 dwarf, 2 elf, 3 human; class 1 warrior, 2 mage, 3 rogue; background 1 Dalish, 2 commoner, 3 city, 4 Circle, 5 noble). `PARAGON_LOAD=<character>/<slot>` loads an original save (e.g. `Hero/Slot_4`) or a Paragon `.das` save (`own:<character>/<slot>`) at startup. `PARAGON_CHARACTER` spawns a model or creature template (e.g. `gen00fl_alistair`) in standalone level mode; `PARAGON_APPEARANCE` overrides its `apr_base` row; `PARAGON_WALK`, `PARAGON_START="x,y"`, and `PARAGON_FACING` configure its walk clip, position, and facing degrees; `PARAGON_NO_CHARACTER` skips spawning the hero. `PARAGON_MOVE="tag,x,y"` issues a move command to a tagged creature after startup. `PARAGON_TALK="tag"` starts a conversation with a tagged creature after startup. `PARAGON_NO_GROUND` disables PhysX ground collision in favour of walk-grid heights. `PARAGON_OVERLAY` draws the walk-grid overlay, and `PARAGON_ROUTE="x1,y1,x2,y2"` computes a route at startup. `PARAGON_REMOTE=<port>` starts the local remote-control server (requires `--features remote`).
- **Window, camera, and capture**: `PARAGON_SIZE="w,h"` overrides window dimensions (defaults to `DragonAge.ini`). `PARAGON_CAMERA="x,y,z,tx,ty,tz"` places the camera in Bevy coordinates. `PARAGON_FOV` overrides vertical field of view in degrees (default 60°). `PARAGON_FOLLOW` enables the explore follow camera; `PARAGON_DEBUG_CAMERA` allows `F` to toggle free camera. `PARAGON_SCREENSHOT=<png>` captures a frame after `PARAGON_SCREENSHOT_DELAY` seconds (default 8 s) and exits.
- **Rendering, lighting, and enhancements**: `PARAGON_AREA_ID` picks the `areadata.gda` row for colour grading in standalone level mode (e.g. `54` for `lak303d`). `PARAGON_AMBIENT="r,g,b"` overrides room ambient colour. `PARAGON_NO_LIGHTMAPS` disables lightmaps; `PARAGON_NO_SUN_SHADOWS` disables sun shadow maps. `PARAGON_OCCLUSION_CULLING=0|false` disables GPU two-phase Hi-Z occlusion culling (on by default). `PARAGON_SHADOW_COMPUTE=0|false` disables GPU compute prefiltering of the near shadow cascade (on by default). `PARAGON_GPU_CLOTH=0` and `PARAGON_GPU_VFX=0` fall back to CPU simulation/quad building for cloth and VFX. `PARAGON_VFX_SKIP="node1,node2"` skips named VFX emitter nodes. `PARAGON_SPT_BAKE` overrides the path to `spt_bake` (baked trees cache in `<temp>/paragon-trees`, keyed by `.spt` bytes). `PARAGON_TEXTURE_CACHE_MB` overrides the cross-load GPU texture LRU cache budget in MiB. `PARAGON_LOAD_SYNC=1` decodes and bakes level textures synchronously on the main thread. Optional modern graphics enhancement overrides (also exposed on the Video options tab): `PARAGON_AO`, `PARAGON_AF`, `PARAGON_RELIEF`, `PARAGON_BLOOM`, `PARAGON_SHADOWS`, `PARAGON_DOF`, `PARAGON_SMAA`, `PARAGON_SHARPENING`.
- **Audio and voice**: `PARAGON_SOUND=off` disables game sound effects and music. `PARAGON_VOICE=off|tone` silences conversation voice or substitutes a test tone instead of reading install banks.
- **UI and Scaleform**: `PARAGON_GUI=<movie>[,<movie>]` overrides the default `.gfx` movie set (`hud`, preceded by `startmenu2,credits,prccontentmanager,chargen` at the front end; `off` disables Flash UI for Paragon stand-ins). `PARAGON_UI_SCALE` overrides UI scaling (`original`/`legacy`/`off`, `auto`, or numeric scale factor). `PARAGON_GUI_CLICK="x,y[,secs]"` injects a scripted click into the first movie. `PARAGON_GUI_TEXT=<text>` sets fixed `GUI.TooltipText`. `PARAGON_GUI_QUALITY` overrides Ruffle quality (`low`, `medium`, `high`, `best`, `8x8`, `16x16`). `PARAGON_GUI_REPLAY=1` replays all GUI movies every frame. `PARAGON_GUI_DEBUG`, `PARAGON_GUI_TRACE_MOUSE`, and `PARAGON_GUI_FAKE_LOOT` enable GUI diagnostics and test helpers.
- **Diagnostics and profiling**: `PARAGON_LOG_JSON=<file>` writes structured JSON log lines to a file. `PARAGON_PROFILE=1` prints area-load phase timings and picture hashes. `PARAGON_FPS=1` and `PARAGON_GPU=1` log frame rate and GPU render-pass diagnostics. `PARAGON_SCRIPT_TRACE=1`, `PARAGON_ANIM_TRACE=1`, `PARAGON_SLICE_PROFILE=1`, and `PARAGON_ORDER_CHECK=1` trace script commands, animation stepping, AI time-slice budgets, and unordered ECS world writers. `PARAGON_PORTRAIT_DUMP=<dir>` and `PARAGON_MASK_DUMP=<png>` dump portrait and minimap fog-mask PNGs.

## Builds

Bevy's fast-build setup (`.cargo/config.toml`) and `sccache` keep workspace rebuilds fast across multiple target directories.

- On Windows, the linker is `rust-lld.exe` (`.cargo/config.toml`).
- Dependencies are compiled at `opt-level = 3` with `debug = false` in `[profile.dev.package."*"]`; workspace crates keep debug info, and hot simulation/conversion crates (`paragon-core`, `paragon-convert`, `paragon-gui`, and the extracted headless crates) compile at `opt-level = 3` in dev and `opt-level = 1` in test (`Cargo.toml`).
- `tools/env.ps1` configures `RUSTC_WRAPPER=sccache` (`SCCACHE_DIR=C:\project\sccache`, `SCCACHE_CACHE_SIZE=120G`) when `sccache` is installed; set `PARAGON_NO_SCCACHE=1` to disable it.
- `sccache` caches dependencies while workspace crates compile incrementally in dev; `tools/env.ps1` unsets `CARGO_INCREMENTAL=1` when `sccache` is active (`CARGO_INCREMENTAL=0` disables incremental builds, as in `tools/chain/gate.sh`).
- Separate target directories (`CARGO_TARGET_DIR`) avoid lock contention across concurrent builds; `tools/build.ps1` forwards `--target-dir` explicitly so `sccache` keys remain shared. Reuse or copy warm target directories rather than creating cold ones unnecessarily, and delete target directories once work is complete to reclaim `debug/incremental` disk space.
- `sccache` does not cache crates with build scripts (`OUT_DIR` varies per target directory), proc macros, or final binaries.

## Issues

The repository is https://github.com/Whocares66-Dev/DAOParagonEngine. Open an issue when hitting a crash, rendering defect, or blocker. Every issue body uses these four headings in order:

```
# Problem
# Analysis
# Solution
# References
```

Problem states what happens and where (error, machine, switches). Analysis records the investigation and findings. Solution states the fix or plan (`Open` until resolved). References list files, commits, upstream code, and docs. Never commit screenshot images to a branch; attach them via GitHub issue/comment uploads. Labels: `⭐ feature`, `🏎️ perf`, `🐛 bug`, `🔨 improve`, `🧪 experiment`.

## Rules

- **Pipeline discipline**: follow `.claude/skills/pipeline/SKILL.md` (batch first, go wide, nothing twice, nothing built while writing, three points of checking, cheapest first, warnings are errors, whole feedback, nothing expensive redone).
- **Toolchain and lints**: Rust toolchain is pinned in `rust-toolchain.toml`, Bevy in `Cargo.toml`. `tools/check.ps1` fails on any warning; rustfmt uses 120 columns.
- **Exe and game files are the authority**: verify behaviour against DAOLib's `dev/` readings and the running game via Eluvian. Parity is judged side by side with vanilla.
- **Read before port**: do not port gameplay behaviour until the underlying exe function is decompiled (`ghidra-dao` MCP server, `DAOrigins.exe`), looked up via `DAOAddressLibrary/tools/addrlib.py lookup`, and cited by GOG address in code. Ports must be idiomatic Rust and Bevy rather than line-by-line C++ translations. Where Bevy or an idiomatic design replaces an exe function, record it in `dev/ledger_notes.csv` (`replaced` or `not-needed`), which `tools/coverage.py` propagates into `dev/exe_ledger.csv`.
- **Ghidra fixes and inferences**: keep Ghidra database corrections as data in `DAOAddressLibrary` (`data/addresses.csv`, `data/ghidra_fixes.csv`; never check in `game/ghidra`). Mark unread assumptions as `inferred` in code and track them in `dev/inferences.csv` / issue #169. Verify ported behaviour against the running game with Eluvian (`snapshot` / `snapshot_diff`).
- **Consult sibling projects first**: before implementing a feature or requesting a reading, check `DAOLib`'s `dev/` docs, `DAOTurnBased` (`dev/DESIGN.md`, `dev/UI.md`, `src/core`, `src/game`), `DAOEluvianMCP`, and `DAOAddressLibrary`, and cite sources in commits or notes.
- **Decompiled functions are the spec**: port function by function with the decompiled code in front of you. Document any unported detail in the function's doc comment. No hardcoded table copies, no unexplained magic numbers, no partial workarounds.
- **Game logic lives in core (#392)**: `crates/paragon-core` and the extracted pure/headless crates (`paragon-math`, `paragon-types`, `paragon-anim`, `paragon-audio`, `paragon-camera`, `paragon-input`, `paragon-pathfinding`, `paragon-physics`, `paragon-rendering`, `paragon-video`) hold every rule that needs no renderer, window, audio device, or file I/O (using `bevy_ecs` and `bevy_state`). `crates/paragon-engine` holds only the Bevy runtime integration (rendering, audio playback, input, UI hosting, asset wiring), and `crates/paragon` is the thin launcher binary. Move rules to core when modifying them; do not add game logic to `paragon-engine`.
- **Coordinate convention**: the game is Z-up and Bevy is Y-up; loaded geometry is spawned under a root rotated -90° about X so transforms match the game's files.
- **No game files in the repository**: Paragon reads the player's install directly.
- **Licence**: GPL-3.0-or-later.
- **Shaders**: port shader families from `DAOElgaraShaders` (`tools/shader_hlsl.py`) into `crates/paragon-engine/src/render/shaders/`, citing the decompiled listing at the shader head. The forward camera renders in linear HDR (`render/render_path.rs`), applying the game's frame effects and per-area colour grading (`render/frame.rs`, `render/grade.rs`) with optional modern enhancements (`render/enhancements.rs`).
