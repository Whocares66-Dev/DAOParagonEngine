# DAOParagonEngine -- project context

Dragon Age: Origins reimplemented on Bevy: 64-bit, a modern renderer, the game's own files read from the player's install. Feature parity first, then improvement, unless an improvement is obvious and free (the user, 2026-10-17). `dev/FEASIBILITY.md` is the study, the decisions, the roadmap and the log: read it first.

Markdown here is not hard-wrapped: one line per paragraph or list item.

## The siblings, and whose each is

Each repository has one keeper session; read any of them, write in none but a new note under its `dev/` (the user's rule, recorded in DAOAddressLibrary's CLAUDE.md).

- `C:\project\DAOLib` (lib-agent): reference repository for DAOLib's `dev/` documentation (script commands, message handlers, AI, saves, files, the GUI). Paragon is independent of DAOLib: all game file formats are read in pure Rust in `crates/paragon-formats` and `crates/paragon-assets`, with zero C++ DAOLib or DirectXTex build dependencies.
- `C:\project\DAOAddressLibrary` (addr-lib-agent): every function's ID and address per build. A name found while reading the exe goes to it as one line: `ID-or-0xADDR<TAB>name`, kind, a sentence, the evidence.
- `C:\project\DAOElgaraShaders` (elgara-agent): the vanilla renderer as read and patched; the reference for rendering parity.
- `C:\project\DAOEluvianMCP` (eluvian-agent): Eluvian, the running game over MCP (the oracle Paragon is compared with), and ghilana, the game's files over MCP.
- `c:\modding\bevy`: Bevy's main. Paragon is pinned to `=0.20.0` from crates.io (the user's decision: pin Bevy); read the checkout at its tag, `git show v0.20.0:<path>`.

## Layout

```
native/             paragon_native: standalone C ABI for PhysX 5.9.1 collision/geometry queries (paragon_native.h/cpp, physx_queries.h/cpp) and FFmpeg Bink video decoding (video.cpp; on Windows via overlay port vcpkg-ports/ffmpeg, on macOS via Homebrew ffmpeg)
crates/paragon-native/ CMake/FFI bindings for PhysX 5.9.1 collision/geometry queries and FFmpeg Bink video decoding (`build.rs` builds `native/paragon_native`)
crates/paragon-assets/  pure-Rust install index and game asset wrappers over paragon-formats (re-exports `paragon-native` behind the optional default `native` feature); tests/ over the real install;
                    examples/ rooms and model: a level's rooms and a model's chunks printed, for looking at data
crates/paragon/     the game, what needs Bevy (the install's files are read by paragon-data), one folder per subsystem under src/ (#350), each folder's .rs saying what it holds:
                    render/ (one path: the game's shaders ported family by family, material.rs with material/, a file a family, and render/shaders/;
                    trees.rs, baked by tools/spt_bake; vfx.rs), world/
                    (level.rs with level/, a file a stage of the load; area.rs, rooms, doors, transitions), movement/ (walkgrid.rs, the level's grid read for core's walk grid,
                    walk.rs, the controller in ground/), creature/ (character.rs over core's character::Resolve, anim.rs,
                    face, look-at), input/ (camera.rs, controls.rs, keymap.rs), audio/, conversation/ (dialogue,
                    cutscene), save/, ui/ (gui.rs with gui/, the Ruffle host a file a job, and a file per screen); scripting.rs, the script
                    world's side, and remote.rs (with remote/, a file a family of methods) stay at the root
crates/paragon-convert/ paragon-convert: the textures' conversions and the faces' bakes (opt-level 3 in the dev profile, issue #93)
crates/paragon-math/      paragon-math: pure math (Vec2/3/4, Quat, Mat4, Angle, easing), MSVC RNG, geodesic sphere, CRT numeric/trim parsers, polygon point-in-poly, millisecond timing, and export tags
crates/paragon-types/     paragon-types: shared Bevy ECS/state vocabulary (GameMode, ModeSlots, ExploreOrCombat, CutsceneLight, effect duration and atmosphere/glow constants)
crates/paragon-video/     paragon-video: headless Bink movie playback and keyframe/audio rules (zero deps)
crates/paragon-physics/   paragon-physics: headless cloth simulation, wind, physics actor/scene stepping, and object nodes
crates/paragon-anim/      paragon-anim: pure headless animation primitives (body overlays, clip sets, clip timing, channel controllers, facial animation)
crates/paragon-audio/     paragon-audio: headless audio rules (categories, ducking, emitters, mixer, music controller/themes/ducks, occlusion, reverb, sound manager/objects/sets, voice)
crates/paragon-camera/    paragon-camera: headless camera controller, camera rig, shake, and look latch rules
crates/paragon-input/     paragon-input: pure headless input tables, bindings, input modes, cursor rules, key names, and clicks
crates/paragon-pathfinding/ paragon-pathfinding: pure headless walkgrid, HPA* map abstraction, A* pathfinder, search environment, area-effect marks, and path smoothing
crates/paragon-rendering/ paragon-rendering: headless rendering rules (atmosphere, display gamma, emitters, frame effects, lights, material instances, model nodes, remote materials, scene camera/object, shadows, tree LOD, vignette, visual effects, weapon trails)
crates/paragon-plugin/ paragon-plugin: Bevy-native mod SDK, engine crate re-exports and prelude, dependency-validated ModRegistry, ParagonMod/AppModExt registration, and ordered ModStage hooks in Update; save hooks need host run conditions, the host installs core World in its ECS; native assets opt in with `native`
crates/paragon-core/        paragon-core: the remaining game logic, headless (on `bevy_ecs`, `bevy_state`, and the extracted subsystem crates above, re-exporting them under their subsystem paths for compatibility): scripting VM, world, combat, effects, items, AI, animation, conversation, input, gui, game_modes, save, app, and thin `World`-bridging adapters for audio/camera/rendering
crates/paragon-formats/     paragon-formats: the game's file formats read in Rust with no dependencies (bytes in, plain values out), Paragon's own
                    readers taking over from DAOLib's core and the shim family by family; each tested alone on bytes made in the test
crates/paragon-data/        paragon-data: where core meets DAOLib, the install's files read into core's plain values with no Bevy (depends on core and paragon-assets): install_data.rs (core's data trait over the install), the talk tables, the templates, a placeable's type, the clips; the script examples (disasm,
                    calls, census, coverage, event: `cargo run -p paragon-data --example disasm`) and tests/ over the real install
crates/paragon-gui/ the game's interface: its .gfx movies made plain SWF (external images cut from the install's atlases),
                    played by Ruffle on Bevy's wgpu device behind the `ruffle` feature, an injected AS2 bridge for the
                    engine's SetVariable/GetVariable/Invoke and fscommand (#19)
tools/spt_bake/     the tree baker: a small x86 C++ tool that loads the player's speedtreert.dll and writes each .spt's
                    geometry to a cache outside the repository; built by crates/paragon/build.rs (the file's head says the format)
tools/build.ps1     cargo inside Visual Studio's x64 environment (tools/env.ps1: CMake, Ninja and cl for build.rs)
tools/check.ps1     rustfmt, clippy with warnings as errors, the tests: before a merge
tools/chain/        the pipeline's tools (the pipeline skill says how they are run): drive.py the driver of any kind of
                    job, kinds/ each kind's gather and record, port.py the port kind's (port-pipeline), packet.py an
                    exe function's reference, lint.py a patch's guess words, gate.sh the checks and the train
tools/paragon_mcp.py  the remote control as MCP tools (.mcp.json's "paragon"): launch, screenshot, camera, compare, creatures,
                    command, event, talk, dialogue, choose, pause, trace, cutscene
dev/                the study (FEASIBILITY.md); plan.md, the behaviour and scripting engine's plan; BASELINE.md, the
                    engine read whole by subsystem and Paragon counted against it
scratch/            ignored: extracted files, screenshots
```

## Building and running

```powershell
.\tools\check.ps1                              # format, clippy -D warnings, tests (-Check: fail on format)
.\tools\build.ps1                              # cargo build (the first build compiles PhysX and vcpkg's FFmpeg, then Bevy)
.\tools\build.ps1 test -p paragon-assets           # the install/asset/physics/video tests over this machine's install
.\tools\build.ps1 run -p paragon               # the game: the start-up movies, then the start menu
.\tools\build.ps1 run -p paragon -- lak303d    # a level, free camera: WASD, QE, right mouse
.\tools\build.ps1 run -p paragon -- bhm100ar_tower_level_1   # an area: its level, placeables and creatures
.\tools\build.ps1 build -p paragon --features remote          # with the remote control (issue #16), on 127.0.0.1 when
                                                               # PARAGON_REMOTE=<port> is set; tools/paragon_mcp.py drives it
.\tools\build.ps1 build -p paragon --no-default-features  # without the game's interface (Ruffle is a default: its first
                                                           # build is long, then cached)
```

`PARAGON_GAME` names the install (GOG's by default), `PARAGON_SCREENSHOT=<png>` saves a frame after `PARAGON_SCREENSHOT_DELAY` seconds (8: Bevy compiles pipelines in the background) and quits, `PARAGON_CAMERA="x,y,z,tx,ty,tz"` places the camera in Bevy's space, `PARAGON_NO_LIGHTMAPS` leaves them off, `PARAGON_AMBIENT="r,g,b"` gives the ambient colour in place of the room layouts' own. `PARAGON_AREA_ID` gives the area whose colour grade the vanilla path ends with when a level is shown alone (54 for lak303d, the mage origin's tower; an area gives its own), `PARAGON_CHARACTER` (a model, or a creature template such as gen00fl_alistair), `PARAGON_WALK` and `PARAGON_START="x,y"` choose the creature walked, its walk cycle and where, `PARAGON_FACING` its facing in the game's degrees (as Eluvian reads a creature's: 0 along -y), `PARAGON_FOLLOW` gives the game's explore camera (camera.rs: close behind the creature, the wheel out to the tactical view, the right button turning; on in a new game and a loaded one, #180; with `PARAGON_DEBUG_CAMERA` set, F gives the free camera back), `PARAGON_SCRIPT_TRACE` logs each creature's commands as they begin and end, `PARAGON_LOG_JSON=<file>` writes the log to that file too, one JSON line per event, whole (log_json.rs, #86; the remote control's `paragon/log` reads it filtered, and tools/paragon_mcp.py's launches write one beside their log), `PARAGON_MOVE="tag,x,y"` gives the creature of that tag a move there (the game's coordinates) after 3 s, `PARAGON_NEW_GAME="race,gender,class,background[,name]"` makes the hero as character creation does (race 1 dwarf, 2 elf, 3 human; class 1 warrior, 2 mage, 3 rogue; background 1 Dalish, 2 commoner, 3 city, 4 Circle, 5 noble; DAOLib dev/CHARGEN.md), `PARAGON_LOAD=<character>/<slot>` loads a saved game of the original from the player's profile (`Documents\BioWare\Dragon Age\Characters\<character>\Saves\<slot>`, as `Hero/Slot_4`, `Hero/AutoSave_1`; found as DragonAge.ini is, PARAGON_DOCUMENTS being the `Dragon Age` folder) at its area, and the remote control's `paragon/load` does it in a running game (savegame.rs, #20; a save in an add-in's area, or items of an add-in, cannot be read: the area is refused, the items kept without their template), `PARAGON_TALK="tag"` opens that creature's conversation after 3 s (T talks to the nearest within 4 m; 1 to 9 choose, Space goes on), `PARAGON_OVERLAY` shows the walk grid and `PARAGON_ROUTE="x1,y1,x2,y2"` finds a route at the start (the game's coordinates), `PARAGON_GUI=<movie>[,<movie>]` plays those of the game's interface movies over the frame instead of its HUD's set, which plays by default (`hud`, after `startmenu2,credits,chargen` when no level, PARAGON_LOAD or PARAGON_NEW_GAME is given: the game then starts at its start menu, after DragonAge.ini's start-up movies unless DisableIntroMovies; `off` leaves Paragon's stand-ins; `mainmenu`, `quickbar`; `PARAGON_GUI_SET`, `PARAGON_GUI_INVOKE` and `PARAGON_GUI_CLICK` drive it, `PARAGON_GUI_DEBUG` traces it), `PARAGON_VOICE=off|tone` silences the conversations' voice or puts a test tone in its place (the install's banks otherwise), `PARAGON_SPT_BAKE` names another tree baker than the one the build made (crates/paragon/build.rs compiles tools/spt_bake with Visual Studio's x86 compiler, found by the `cc` crate; without it the build goes on and no trees are drawn); the baked trees are kept in `%TEMP%\paragon-trees`, keyed by each .spt's bytes (delete it to bake again), `PARAGON_PROFILE=1` prints an area load's phases (self time, main thread and the load's own threads apart, slow frames, the main schedules' marks) once the first frame begins and at the end of a transition, and `PARAGON_LOAD_SYNC=1` makes the load's pictures in place instead of on those threads (the same pictures: the profile's picture hash says so; issue #93), `PARAGON_SIZE="w,h"` sizes the window (else DragonAge.ini's ResolutionWidth and ResolutionHeight, as the game sizes its own; the interface is drawn unscaled against it) and `PARAGON_FOV` overrides the game's 60°, for matching a picture of the game (dev/FEASIBILITY.md, "Compared with the game", says how one is taken). The native tree is `build/native` and is configured once; delete it to reconfigure. PhysX is prebuilt once per `native/prebuilt/CMakeLists.txt` hash into `../native-build/physx-<key>` (`crates/paragon-assets/build.rs`).

## Builds

Bevy's own fast-build setup (its `.cargo/config_fast_builds.toml`), and sccache for the many target directories.

- The linker is rust-lld (`.cargo/config.toml`); every native library links with it, none needed /GL off.
- Dependencies are optimised and carry no debug info in the dev profile (Cargo.toml); our own crates keep theirs.
- tools/env.ps1 (so build.ps1 and check.ps1) sets, where sccache is installed (`cargo install sccache --locked`), `RUSTC_WRAPPER=sccache` with `SCCACHE_DIR=C:\project\sccache` and `SCCACHE_CACHE_SIZE=120G`; `PARAGON_NO_SCCACHE=1` turns it off. Plain `cargo` outside the scripts is as before.
- sccache and incremental compilation together (#503): sccache caches the dependencies, and the workspace's own crates compile incrementally (the dev profile's default; cargo never makes a dependency incremental), so one edit in core, then the app's build, takes about 30 to 50 s on a warm target directory instead of 4 to 6 minutes. sccache refuses every compile while `CARGO_INCREMENTAL=1` is set, so env.ps1 drops that variable when sccache is on; `CARGO_INCREMENTAL=0` turns incremental off, as the gate (tools/chain/gate.sh) does for its builds.
- Each helper has its own target directory, `C:\project\core-target-<name>` or `C:\project\build-<name>`, set as `CARGO_TARGET_DIR`: builds in different directories do not wait on one another's lock, and sccache shares the dependencies' compiles between them. With sccache on, build.ps1 passes it to cargo as `--target-dir` after the subcommand and hides the variable from that cargo (sccache hashes every CARGO_* variable, so the variable alone made each directory miss); call cargo through build.ps1 or check.ps1, or pass `--target-dir` yourself.
- No fresh worktree or target directory unless it must be fresh (the user, 2026-11-13): reuse an idle one, or copy a warm one (`robocopy <warm target> <new> /E /MT:16`; for a worktree, a built tree's `build\native\vcpkg_installed`). A cold directory rebuilds our crates whole and has no incremental cache: 290 to 365 s before the first edit's build, against 22 to 48 s for an edit after (#503).
- sccache cannot share the crates with build scripts (their OUT_DIR is in the target directory), proc macros or the binaries; those compile per directory.
- Delete a target directory when its work is done. Its `debug\incremental` holds about 9 GB for each configuration of our crates it has built (rustc keeps only a crate's latest session), and dozens of kept directories once filled C:; clearing `debug\incremental` alone costs only a slower next build.

## Issues

The repository is https://github.com/Whocares66-Dev/DAOParagonEngine. A problem met while working (a crash, a wrong picture, a blocker) gets an issue there, opened when it is met, not only a line in a commit or the study (the user, 2026-10-17). Every issue's body has these four headings, in this order:

```
# Problem
# Analysis
# Solution
# References
```

Problem says what happens and where (the error, the machine, the switches). Analysis is the investigation: what was tried and what it showed. Solution is the fix or the plan, "Open" until there is one. References are files, commits, upstream code and documents. While an investigation goes on, its findings may come as comments on the issue instead of edits to the body. Images are uploaded into the issue or comment through GitHub's own attachment upload (Claude in Chrome), never committed to a branch to be linked. Labels are DAOTurnBased's: ⭐ feature, 🏎️ perf, 🐛 bug, 🔨 improve, 🧪 experiment.

## Rules

- **Agent work follows the principles of the pipeline skill** (`.claude/skills/pipeline/SKILL.md`): batch first, go wide, nothing twice, nothing built while writing, three points of checking, cheapest first, warnings are errors, whole feedback, nothing expensive redone. Every job (porting, migration, refactoring, a fork's fix) and every brief keeps them; they are written there once.
- **Rust**, the toolchain pinned in `rust-toolchain.toml`, Bevy in `Cargo.toml`; each moved on deliberately. Workspace lints are correctness and cost, `tools/check.ps1` fails on any warning, rustfmt at 120 columns.
- **The game's files and the exe are the authority**, with DAOLib's reading and the running game (Eluvian) to check against. Parity is judged side by side with vanilla.
- **Read before port** (the user, 2026-10-22: the accuracy needed cannot come from guessing what the game does through its logs). No behaviour is ported until the exe's function behind it has been read: decompiled (the ghidra-dao MCP server, DAOrigins.exe), the reading written down (DAOLib `dev/`, the address library's names: look a name up with DAOAddressLibrary's `tools/addrlib.py lookup` before citing it, and give the GOG address), and the code citing the address. The port may work from the decompiled code, but is idiomatic Rust and Bevy, never a line-by-line translation (the user, 2026-10-31). Where Bevy makes an engine function unnecessary, or a more idiomatic design stands for a function-by-function translation, do that and say so in the ledger: a row in `dev/ledger_notes.csv` (gog, decision `replaced` or `not-needed`, a note of how or why), which `tools/coverage.py` carries into `dev/exe_ledger.csv` (the user, 2026-11-05).
- **What Ghidra gets wrong is fixed in its database, so it gets less wrong** (the user, 2026-10-31). addr-lib-agent is its one writer; everyone else reads only. A reading's hand-back sends its corrections with its names, one item each: the address, plus the calling convention, the signature, the stack cleanup (`ret N`) or the misleading label to clear. They are kept as data in DAOAddressLibrary (`data/addresses.csv`, `data/ghidra_fixes.csv`) and applied by its `tools/ghidra_sync.py`, which rebuilds the database from a fresh import of the GOG exe. The database itself (DAOLib's ignored `game/ghidra`) holds the exe's bytes and is never checked in. What cannot be read yet is marked `inferred` in the code and listed on #169, to be paid off by a reading; a hand-back lists every inference it adds. A behaviour read is checked against the running game where it can be: the same save and the same inputs in Eluvian and in Paragon, the state compared (Eluvian's `snapshot` and `snapshot_diff`).
- **What the siblings know comes first** (the user, 2026-10-19: the existing projects, DAOLib, DAOTurnBased and Eluvian, have already solved many of the problems, and are to be consulted). Before a feature is built or a reading asked for, look at DAOLib's `dev/` (on `origin/master`) and core, which Paragon calls through the shim rather than reimplementing; at `C:\project\DAOTurnBased` (`dev/DESIGN.md`, `dev/UI.md`, `src/core`, `src/game`), which has met combat turns, perception, the party, portraits, the camera and its own movies in the real engine and seen them in play; at Eluvian's tools (`C:\project\DAOEluvianMCP`), whose code says where each live value sits in the running game; and at the address library's names. Say in the commit or the note what was taken from where. A subagent's brief names them.
- **The decompiled functions are the only spec, and nothing is ported without the function's code in front of the porter** (2026-11-12). The work is done function by function as the port-pipeline skill says. What is left unported has its reason in the fn's doc. No table values copied in, no magic numbers (a number a reader would wonder about is named, with where it comes from), no partial rule, no workaround shaped to our own code.
- **Game logic lives in core** (#392): crates/paragon-core holds every rule that needs no renderer, window, device or file (it may use `bevy_ecs` and `bevy_state`: entities, components, resources, messages, states); the app (crates/paragon) holds only what needs Bevy (systems, queries, components, rendering, input, playing clips). A change to a rule in the app moves the rule to core; no game logic is added to the app (the user, 2026-11-14).
- **The game is Z up, Bevy Y up**: everything read is spawned under one root turned -90° about X, so transforms are the files' own.
- **No game file goes into the repository.** Paragon reads the player's install.
- **Licence**: GPL-3.0-or-later.
- **A shader family is ported from the game's own**, decompiled by elgara-agent's `tools/shader_hlsl.py` (DAOElgaraShaders): in the game's gamma space, textures bound as stored, its colour written as gamma: the vanilla path's frame is 8-bit gamma (CompositingSpace::Srgb, frame_space.rs), blended and clamped as the game's backbuffer is, and turned linear once at the end (#104); the listing it came from named at the shader's head.
