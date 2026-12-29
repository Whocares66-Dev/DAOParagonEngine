# Building & Setting Up DAOParagonEngine

Paragon reads all game assets, scripts, audio, and DLC directly from your own copy of **Dragon Age: Origins** (Ultimate Edition recommended, from **GOG**, **Steam**, or **EA App**). None of the game's files are distributed with this repository.

On every platform the build needs **Java** on `PATH` (any current release): Ruffle's build script compiles its Flash classes with it.

---

## macOS Setup (Apple Silicon & Intel)

### 1. Install Prerequisites

Install Xcode Command Line Tools, Rust, and the required Homebrew packages:

```bash
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Install build dependencies with [Homebrew](https://brew.sh):

```bash
brew install cmake ninja openjdk
```

And if you are unpacking a GOG offline installer (see step 2):

```bash
brew install innoextract                              # only needed for GOG offline installers
```

- **Xcode Command Line Tools**, `cmake`, `ninja` — required to build `native/` (Paragon's C++20 shim for statically linked CPU-only NVIDIA PhysX 5.9.1 and minimal LGPL Bink-only FFmpeg 7.1.2, both fetched and compiled automatically; there is no DAOLib, DirectXTex, or Wine/SpeedTree DLL dependency).
- `openjdk` — Java; Homebrew leaves it off `PATH`, so add `$(brew --prefix openjdk)/bin`. Skip it if you have another Java.
- `innoextract` — unpacks the GOG Windows installer without running Windows (not needed for Steam or copied Windows installs).

### 2. Get the Game Files (GOG, Steam, or Existing Copy)

Choose one of the following to place your *Dragon Age: Origins* files into `~/Games/Dragon Age Origins` (Paragon's default macOS install path; pass a custom path or set `PARAGON_GAME` if you prefer another location):

#### Option A: Steam Depot Download

Install either Valve's `steamcmd` (requires Rosetta 2 on Apple Silicon) or `DepotDownloader` (native Apple Silicon, supports Steam Mobile QR login):

```bash
# Option 1: Valve's official steamcmd
brew install --cask steamcmd
./tools/download_steam_dao.sh --user <your_steam_username>

# Option 2: DepotDownloader (native arm64/x64, QR login when --user is omitted)
brew tap steamre/tools && brew install depotdownloader
./tools/download_steam_dao.sh
```

[`tools/download_steam_dao.sh`](../tools/download_steam_dao.sh) downloads the Windows depot for *Dragon Age: Origins - Ultimate Edition* (App `47810`; pass `--app 17450` for Standard Edition) into `~/Games/Dragon Age Origins`, validates `packages/core` and `bin_ship/DAOrigins.exe`, and initializes `~/Documents/BioWare/Dragon Age/`.

#### Option B: GOG Offline Backup Installer

Sign in to [gog.com](https://www.gog.com), open **Dragon Age: Origins - Ultimate Edition** in your library, and expand **Download Offline Backup Game Installers**:

- Download all parts of **Dragon Age: Origins - Ultimate Edition (`1.05 CompatCfg`, ~25 GB)** into a single folder (for example, `~/Downloads/dao-gog/`):
  - `setup_dragon_age_origins_-_ultimate_edition_...exe` (Part 1)
  - All accompanying `setup_dragon_age_origins_-_ultimate_edition_...-N.bin` files

> **Note:** You do **not** need the standalone `Patch (...)` downloads — the full `1.05 CompatCfg` installer already includes them. If you already downloaded the **(Classic) PART 1–7** files instead, `./tools/unpack_dao.sh` supports them identically (both are Inno Setup multi-part archives).

Then unpack with [`tools/unpack_dao.sh`](../tools/unpack_dao.sh):

```bash
./tools/unpack_dao.sh ~/Downloads/dao-gog
```

This unpacks the full GOG install into `~/Games/Dragon Age Origins`, verifies `packages/core` and `bin_ship/DAOrigins.exe`, and initializes `~/Documents/BioWare/Dragon Age/` (seeding default `DragonAge.ini`, `AddIns.xml`, and `offers.xml` without overwriting existing files).

#### Option C: Copy an Existing Windows Install

Copy an existing GOG, Steam, or EA App *Dragon Age: Origins* install folder directly to `~/Games/Dragon Age Origins`.

### 3. Build Paragon (or Package `DAOParagon.app` / `.dmg`)

Build the engine and launcher in release mode (`CARGO_INCREMENTAL=0` is recommended for faster, cleaner release builds):

```bash
CARGO_INCREMENTAL=0 cargo build --release -p paragon -p paragon-launcher
```

To build separate self-contained **`DAOParagon.app`** (launches the game directly) and **`DAOParagonLauncher.app`** (optional configuration app) bundles — both with zero Homebrew runtime dependencies — and a drag-to-Applications **`.dmg`** under `dist/`:

```bash
python3 tools/package.py
```

Pass `--app-only` to build `dist/DAOParagon.app` and `dist/DAOParagonLauncher.app` without creating the `.dmg`, `--out <dir>` to choose another output folder, or `--no-build` to package already-built release binaries.

### 4. Run

Launch via the graphical launcher or run the engine directly:

```bash
# Launcher (lets you configure install path, graphics, resolution, and mods)
./target/release/paragon-launcher

# Or launch the game directly (auto-detects ~/Games/Dragon Age Origins)
./target/release/paragon

# If you unpacked the game to a custom location:
PARAGON_GAME="/path/to/Dragon Age Origins" ./target/release/paragon
```

---

## macOS Directory Layout

Paragon follows the classic Mac Dragon Age: Origins user profile paths for configs, overrides, DLC, and saves (while running natively without the legacy Intel Cider Wine prefix):

| Purpose | Path |
|---|---|
| Game install (default) | `~/Games/Dragon Age Origins/` |
| Game & Paragon configs (`DragonAge.ini`, `KeyBindings.ini`, `paragon.ini`, `Profile.json`) | `~/Documents/BioWare/Dragon Age/Settings/` |
| Mod overrides (loose `.erf`, `.gda`, `.ncs` files) | `~/Documents/BioWare/Dragon Age/packages/core/override/` |
| Installed `.dazip` DLC / add-ons & manifest | `~/Documents/BioWare/Dragon Age/AddIns/` and `~/Documents/BioWare/Dragon Age/Settings/AddIns.xml` |
| Character saves & portraits | `~/Documents/BioWare/Dragon Age/Characters/` |
| Screenshots | `~/Documents/BioWare/Dragon Age/Screenshots/User/` |
| Legacy Cider Wine prefix (`~/Library/Preferences/Dragon Age Origins Preferences/`) | *Not used* — Paragon is a native macOS app. |

Player Profile reads offline achievements and JPEGs in the `User`, `Achievements` and `Story` folders under `Screenshots`.
Title and comment edits go into a `.paragon.json` file beside each JPEG. Confirming Delete moves the image and its notes into a hidden `.deleted-*` folder in the same directory. To restore them, move both files back and reopen Player Profile. Online uploads are unavailable.

> **Upgrading from an older Paragon macOS build:** On first launch, Paragon automatically copies any existing saves, `Profile.json`, `options.ini`, `paragon.ini`, `KeyBindings.ini`, and `mods/` from `~/Library/Application Support/Paragon/` into `~/Documents/BioWare/Dragon Age/` without overwriting existing files.

---

## Linux Setup

Paragon runs on Vulkan, under X11 or Wayland.

### 1. Install Prerequisites

Rust through [rustup](https://rustup.rs) (`rust-toolchain.toml` pins the toolchain), and on Debian or Ubuntu:

```bash
sudo apt install build-essential cmake ninja-build pkg-config curl default-jre-headless libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libvulkan-dev glslang-tools
```

CMake must be 3.24 or newer: on Ubuntu 22.04 or Linux Mint 21, install it with `pip install cmake`. On another distribution, install CMake, Ninja, Java, a C++20 compiler, Vulkan headers (`libvulkan-dev`), `glslangValidator` (`glslang-tools`), and [Bevy's Linux dependencies](https://github.com/bevyengine/bevy/blob/v0.20.0/docs/linux_dependencies.md). PhysX, FFmpeg, and **AMD FidelityFX Super Resolution 3.1 (FSR 3.1)** (`native/fsr3.cmake`) are fetched and compiled by the first build. Without Vulkan headers or `glslangValidator`, the build still succeeds cleanly with FSR 3.1 omitted.

Playing needs a Vulkan driver (`mesa-vulkan-drivers` for AMD and Intel, NVIDIA's own for NVIDIA) and, under X11, `libxkbcommon-x11-0`.

### 2. Get the Game Files

See the [README's Linux setup](../README.md#linux), which also shows how to share saves with the original. The folders searched are under [Where the Install Is Looked For](#where-the-install-is-looked-for).

### 3. Build and Run

```bash
CARGO_INCREMENTAL=0 cargo build --release -p paragon -p paragon-launcher
./target/release/paragon
```

`python3 tools/package.py` builds both and the bundled mods and packs them into `dist/DAOParagon-<version>-linux-<arch>.tar.gz`; `--no-build` packs what is already built.

Paragon's own settings are in `$XDG_DATA_HOME/paragon` (`~/.local/share/paragon`).

---

## Windows Setup

### 1. Install Prerequisites

- **Visual Studio 2022** with the *Desktop development with C++* workload. Its x64 C++20 compiler builds `native/` (Paragon's statically linked shim for CPU-only NVIDIA PhysX 5.9.1 and Bink-only FFmpeg 7.1.2 — no DAOLib or DirectXTex dependency); its *C++ CMake tools for Windows* component supplies the CMake and Ninja that `crates/paragon-native/build.rs` invokes (`-GNinja`); and its Windows SDK `rc.exe` embeds the application icon into `paragon.exe`.
- **Rust** through [rustup](https://rustup.rs). `rust-toolchain.toml` pins the toolchain, and rustup fetches it on the first cargo call.
- **Java**, any current release.
- **vcpkg**: a standalone clone at `C:\vcpkg` is used where there is one, else the one `VCPKG_ROOT` names; `PARAGON_VCPKG_ROOT` names another. The first build has it compile a Bink-only FFmpeg from the overlay port `native/vcpkg-ports/ffmpeg`; nothing is installed by hand.
- **Vulkan SDK**, optional: required to compile **AMD FidelityFX Super Resolution 3.1 (FSR 3.1)** temporal AA and upscaling (`native/fsr3.cmake`, auto-detected via `VULKAN_SDK`). Without the Vulkan SDK the build still succeeds cleanly with FSR 3.1 omitted.
- **sccache**, optional: `tools\build.ps1` uses it when it is on `PATH`.

### 2. Install the Game

Install **Dragon Age: Origins - Ultimate Edition**. An install made by GOG, Steam, EA App, or the game's own installer is found without configuring anything: see [Where the Install Is Looked For](#where-the-install-is-looked-for).

### 3. Build

Every cargo call goes through `tools\build.ps1`, which runs cargo inside Visual Studio's x64 environment; its arguments are cargo's.

```powershell
.\tools\build.ps1 build --release -p paragon -p paragon-launcher
```

The first build compiles PhysX and FFmpeg, then Bevy. It leaves `paragon.exe` and `paragon-launcher.exe` in `target\release`. Play a `--release` build: the `dev` profile is unoptimised, for debugging and tests. SpeedTree foliage and wind are generated natively in memory as areas load.

### 4. Run

```powershell
.\target\release\paragon-launcher.exe                 # the launcher: install folder, resolution, graphics, then Play
.\target\release\paragon.exe                          # the game itself: start-up movies, then the start menu
.\target\release\paragon.exe lak303d                  # one level alone, free camera (WASD, QE, right mouse)
.\target\release\paragon.exe bhm100ar_tower_level_1   # a whole area: level, placeables and creatures
```

### 5. Check and Test

```powershell
python tools/check.py                                            # rustfmt, clippy (a warning is an error), tests, build; --check fails on formatting instead of rewriting
.\tools\build.ps1 test -p paragon-core                           # the headless game rules (no native build)
.\tools\build.ps1 test -p paragon-assets                         # install, asset, physics and video tests over the local install
.\tools\build.ps1 build --release -p paragon --features remote   # with the remote-control server, listening on 127.0.0.1 only when PARAGON_REMOTE=<port> is set
.\tools\build.ps1 build -p paragon --no-default-features         # without the Ruffle Flash interface
```

### How the Windows Build Is Kept Fast

- The linker is `rust-lld.exe` (`.cargo/config.toml`).
- `tools\env.ps1`, which `build.ps1` loads, runs the build at below-normal priority (`PARAGON_BUILD_PRIORITY` names another class) with sixteen compile jobs (`CARGO_BUILD_JOBS`, `CMAKE_BUILD_PARALLEL_LEVEL`), and ends the compilers with the shell that started them (`PARAGON_NO_JOB=1` leaves them).
- With `sccache` on `PATH`, every dependency is compiled once per machine and shared by all target directories (`SCCACHE_DIR`, by default `C:\project\sccache`; `PARAGON_NO_SCCACHE=1` turns it off, which a build that fails with "The filename or extension is too long (os error 206)" needs; the release scripts set it). It does not cache crates with build scripts, proc macros, or the final binaries. The workspace's own crates compile incrementally in `dev`; `CARGO_INCREMENTAL=0` turns that off.
- `CARGO_TARGET_DIR` gives a build its own target directory, so concurrent builds do not wait on one lock; `build.ps1` passes it to cargo as `--target-dir`, which keeps `sccache`'s keys shared.
- The native tree is `build/<target>/native` in the checkout (delete it to configure afresh). PhysX is built once per target and toolchain into `../native-build/physx-<target>-<key>` beside the checkout and shared by every checkout there (`crates/paragon-native/build.rs`).

---

## Where the Install Is Looked For

The game, the launcher, the tools and the tests take the first of:

1. `PARAGON_GAME`.
2. `[Launcher] GameDir` in `paragon.ini`, which the launcher's Configure panel writes.
3. What the machine records. On Windows: GOG, Steam (Ultimate & Standard editions plus all `libraryfolders.vdf` libraries), BioWare / disc, and EA App / Origin registry keys and default install paths. On macOS and Linux: Steam libraries (`libraryfolders.vdf`; on Linux the distribution's, Flatpak's and Snap's Steam) and `~/Games/Dragon Age Origins` (where `tools/unpack_dao.sh` unpacks to). On Linux also `~/Games/Heroic/Dragon Age Origins`, Heroic's default.

A folder is an install when it holds `packages/core`. The lookup is `crates/paragon-assets/src/install/locate.rs`, the one place the folder is named. (The tools and the tests take the first and the third: they do not read `paragon.ini`.)

---

## Environment Variables

| Variable | Description |
|---|---|
| `PARAGON_GAME` | Names the Dragon Age: Origins install directory (see [Where the Install Is Looked For](#where-the-install-is-looked-for)). |
| `PARAGON_DOCUMENTS` | Overrides the BioWare profile folder (`BioWare/Dragon Age` under Documents: `DragonAge.ini`, `AddIns.xml`, `override/`, the original's saves). |
| `PARAGON_ADDINS` | Points to the player's own decrypted copies of the add-in archives (by default `%LOCALAPPDATA%\Paragon\addins` if present). |
| `PARAGON_SAVES` | Overrides Paragon's save and profile directory (by default `<Documents>/BioWare/Dragon Age` on Windows, macOS, and Linux, sharing `Characters/` with vanilla DAO). |
| `PARAGON_OPTIONS` | Redirects `DragonAge.ini` changes to an overlay file, with `paragon.ini` and `KeyBindings.ini` beside it. |
| `PARAGON_MODS` | Extra path-separated mod search directory (in addition to `<profile>/Paragon/Mods/` and `<exe_dir>/mods/`) for discovering mods (`modinfo.json`). |
| `PARAGON_MOD_FUEL` | Per-call Wasmtime fuel budget for sandboxed WASM mods (default `50000000`). |

### Development Switches

For [Windows profiling and interpretation](PERF_WINDOWS.md), build with `.\tools\build.ps1 build --locked --release -p paragon --features 'remote,trace'`. Quote the feature list in PowerShell. Set `PARAGON_REMOTE=<port>`, `PARAGON_FPS=1` and `PARAGON_TRACE_SPANS=1` to sample CPU spans through `paragon/perf`. For GPU timings use `PARAGON_GPU=1`. The pass log separates the non-overlapping sum of instrumented passes from the elapsed span including gaps. Neither measures the entire frame.

Windows uses Vulkan and ignores `WGPU_BACKEND`. Linux defaults to Vulkan and macOS to Metal.

#### Bindless rendering

In the launcher, go to **Configure → Paragon → Graphics → Bindless rendering**. The setting takes effect at startup, including when starting the game directly. It leaves Graphics Detail unchanged.

- **Auto** (default) uses individual bindings for static and character materials on AMD Vulkan adapters to avoid [#621](https://github.com/Whocares66-Dev/DAOParagonEngine/issues/621). Other adapters follow Bevy's capability checks.
- **Enabled** requests bindless materials on any supported adapter. This may reproduce the Radeon crash.
- **Disabled** uses individual bindings on any adapter. This can increase draw calls.

The launcher saves `Bindless = Enabled` or `Bindless = Disabled` under `[Launcher]` in `paragon.ini`. Auto removes the key. Missing or unknown values use Auto. For a single diagnostic run, `PARAGON_BINDLESS=0` forces individual bindings even when the launcher is set to Enabled. Unset it to follow the launcher again.

To compare the two modes, restart with the same save and Graphics Detail and repeat the same camera movement. Check the `AdapterInfo` and `bindless materials` log lines. See [the Radeon test results and shader reproduction](RADEON_621.md).

#### FPS limit

In the launcher, go to **Configure → Display & Audio → Screen → FPS Limit** (`Off`, or `30`–`120` FPS). The launcher saves `FpsLimit = <fps>` under `[Launcher]` in `paragon.ini` and removes the key when `Off`. When vanilla V-Sync (`UseVSync = 1`) is enabled alongside an FPS limit, exclusive full screen selects a matching display refresh rate (or integer multiple) when available and frame pacing locks to display vblank multiples so V-Sync syncs cleanly to the limit. `PARAGON_FPS_LIMIT=<fps|off>` overrides the saved cap for a single run.

#### Other development switches

- **Startup, gameplay, and remote**: `PARAGON_NO_MODS` (set to anything but `0`, `false` or `off`) starts the game with none of its mods registered: the unmodded game, for every comparison with the original. `PARAGON_NEW_GAME="race,gender,class,background[,name]"` starts a new game directly without the chargen screen (race 1 dwarf, 2 elf, 3 human; class 1 warrior, 2 mage, 3 rogue; background 1 Dalish, 2 commoner, 3 city, 4 Circle, 5 noble). `PARAGON_LOAD=<character>/<slot>` loads an original save (e.g. `Hero/Slot_4`) or a Paragon `.das` save (`own:<character>/<slot>`) at startup. `PARAGON_CHARACTER` spawns a model or creature template (e.g. `gen00fl_alistair`) in standalone level mode; `PARAGON_APPEARANCE` overrides its `apr_base` row; `PARAGON_WALK`, `PARAGON_START="x,y"`, and `PARAGON_FACING` configure its walk clip, position, and facing degrees; `PARAGON_NO_CHARACTER` skips spawning the hero. `PARAGON_MOVE="tag,x,y"` issues a move command to a tagged creature after startup. `PARAGON_TALK="tag"` starts a conversation with a tagged creature after startup. `PARAGON_NO_GROUND` disables PhysX ground collision in favour of walk-grid heights. `PARAGON_OVERLAY` draws the walk-grid overlay, and `PARAGON_ROUTE="x1,y1,x2,y2"` computes a route at startup. `PARAGON_REMOTE=<port>` starts the local remote-control server (requires `--features remote`) and makes the launch a background one: the window is made without the system's focus, the app is not activated over the one in use and is kept out of the Dock and the application switcher (the taskbar on Windows), so it is not picked there by mistake for the player's own game, and the window stays a window whatever `FullScreen` says (so does `PARAGON_SCREENSHOT`; a launch with neither is the player's, focused as ever). The remote's input (`paragon/input`, `paragon/gui`) needs no focus and never asks for it: the interface's movies take it as a focused window's.
- **Window, camera, and capture**: `PARAGON_SIZE="w,h"` overrides window dimensions (defaults to `DragonAge.ini`). `PARAGON_CAMERA="x,y,z,tx,ty,tz"` places the camera in Bevy coordinates. `PARAGON_FOV` overrides vertical field of view in degrees (default 60°). `PARAGON_FOLLOW` enables the explore follow camera; `PARAGON_DEBUG_CAMERA` allows `F` to toggle free camera. `PARAGON_SCREENSHOT=<png>` captures a frame after `PARAGON_SCREENSHOT_DELAY` seconds (default 8 s) and exits; its launch is a background one, as `PARAGON_REMOTE`'s is.
- **Rendering, lighting, and enhancements**: `PARAGON_AREA_ID` picks the `areadata.gda` row for colour grading in standalone level mode (e.g. `54` for `lak303d`). `PARAGON_AMBIENT="r,g,b"` overrides room ambient colour. `PARAGON_NO_LIGHTMAPS` disables lightmaps; `PARAGON_NO_SUN_SHADOWS` disables sun shadow maps. `PARAGON_OCCLUSION_CULLING=0|false` disables GPU two-phase Hi-Z occlusion culling (on by default). `PARAGON_SHADOW_COMPUTE=0|false` disables GPU compute prefiltering of the near shadow cascade (on by default). `PARAGON_GPU_CLOTH=0` and `PARAGON_GPU_VFX=0` fall back to CPU simulation/quad building for cloth and VFX. `PARAGON_VFX_SKIP="node1,node2"` skips named VFX emitter nodes. `PARAGON_TEXTURE_CACHE_MB` overrides the cross-load GPU texture LRU cache budget in MiB. `PARAGON_LOAD_SYNC=1` decodes and bakes level textures synchronously on the main thread. Optional modern graphics enhancement overrides (also exposed on the Video options tab): `PARAGON_AO`, `PARAGON_AF`, `PARAGON_RELIEF`, `PARAGON_BLOOM`, `PARAGON_FOG`, `PARAGON_SHADOWS`, `PARAGON_DOF`, `PARAGON_SMAA`, `PARAGON_SHARPENING`, `PARAGON_SUN_SHAFTS`, `PARAGON_LENS_FLARE`.
- **Audio and voice**: `PARAGON_SOUND=off` disables game sound effects and music. `PARAGON_VOICE=off|tone` silences conversation voice or substitutes a test tone instead of reading install banks.
- **UI and Scaleform**: `PARAGON_GUI=<movie>[,<movie>]` overrides the default `.gfx` movie set (`hud`, preceded by `startmenu2,credits,prccontentmanager,chargen` at the front end; `off` disables Flash UI for Paragon stand-ins). `PARAGON_CONTROLLER=<auto|xbox|ps3|off>` configures Bevy controller UI integration and console `.gfx` movie auto-switching (`auto` by default, switching to `gp_*.gfx`, `battlemenu.gfx`, and `radialquickbar.gfx` when present in the install/override folder). `PARAGON_UI_SCALE` overrides UI scaling (`original`/`legacy`/`off`, `auto`, or numeric scale factor). `PARAGON_GUI_CLICK="x,y[,secs]"` injects a scripted click into the first movie. `PARAGON_GUI_TEXT=<text>` sets fixed `GUI.TooltipText`. `PARAGON_GUI_QUALITY` overrides Ruffle quality (`low`, `medium`, `high`, `best`, `8x8`, `16x16`). `PARAGON_GUI_REPLAY=1` replays all GUI movies every frame. `PARAGON_GUI_DEBUG`, `PARAGON_GUI_TRACE_MOUSE`, and `PARAGON_GUI_FAKE_LOOT` enable GUI diagnostics and test helpers.
- **Diagnostics and profiling**: `PARAGON_LOG_JSON=<file>` writes structured JSON log lines to a file. `PARAGON_PROFILE=1` prints area-load phase timings and picture hashes. `PARAGON_FPS=1` and `PARAGON_GPU=1` log frame rate and GPU render-pass diagnostics. `PARAGON_SCRIPT_TRACE=1`, `PARAGON_ANIM_TRACE=1`, `PARAGON_SLICE_PROFILE=1`, and `PARAGON_ORDER_CHECK=1` trace script commands, animation stepping, AI time-slice budgets, and unordered ECS world writers. `PARAGON_PORTRAIT_DUMP=<dir>` and `PARAGON_MASK_DUMP=<png>` dump portrait and minimap fog-mask PNGs.
