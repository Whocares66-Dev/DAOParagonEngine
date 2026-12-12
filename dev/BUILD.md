# Building & Setting Up DAOParagonEngine

Paragon reads all game assets, scripts, audio, and DLC directly from your own copy of **Dragon Age: Origins - Ultimate Edition** (GOG recommended). None of the game's files are distributed with this repository.

---

## macOS Setup (Apple Silicon & Intel)

### 1. Install Prerequisites

Install Xcode Command Line Tools, Rust, and the required Homebrew packages:

```bash
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Install build and asset-unpacking dependencies with [Homebrew](https://brew.sh):

```bash
brew install cmake ninja innoextract mingw-w64
brew install --cask --no-quarantine wine-stable
```

- `cmake`, `ninja` — required to build Paragon's statically linked native libraries (PhysX 5.9.1 and minimal LGPL Bink-only FFmpeg 7.1.2, both fetched and compiled automatically).
- `innoextract` — unpacks the GOG Windows installer without running Windows.
- `mingw-w64` (`i686-w64-mingw32-g++`) & `wine-stable` — used **once** during SpeedTree baking to run the game's 32-bit `speedtreert.dll`. Paragon itself runs 100% natively on macOS (Metal / Bevy) and never invokes Wine during gameplay.

### 2. Download Dragon Age: Origins from GOG

Sign in to [gog.com](https://www.gog.com), open **Dragon Age: Origins - Ultimate Edition** in your library, and expand **Download Offline Backup Game Installers**:

- Download all parts of **Dragon Age: Origins - Ultimate Edition (`1.05 CompatCfg`, ~25 GB)** into a single folder (for example, `~/Downloads/dao-gog/`):
  - `setup_dragon_age_origins_-_ultimate_edition_...exe` (Part 1)
  - All accompanying `setup_dragon_age_origins_-_ultimate_edition_...-N.bin` files

> **Note:** You do **not** need the standalone `Patch (...)` downloads — the full `1.05 CompatCfg` installer already includes them. If you already downloaded the **(Classic) PART 1–7** files instead, `./tools/unpack_dao.sh` supports them identically (both are Inno Setup multi-part archives).

### 3. Unpack the Game Files

Run [`tools/unpack_dao.sh`](../tools/unpack_dao.sh) pointing at the folder containing your downloaded `.exe` + `.bin` files:

```bash
./tools/unpack_dao.sh ~/Downloads/dao-gog
```

This script:
1. Unpacks the full GOG install into `~/Games/Dragon Age Origins` (Paragon's default auto-detected macOS install path; pass a second argument or set `PARAGON_GAME` if you prefer a different location).
2. Verifies `packages/core`, `bin_ship/DAOrigins.exe`, and `bin_ship/speedtreert.dll`.
3. Initializes the classic Mac DAO user profile directories under `~/Documents/BioWare/Dragon Age/` and seeds default `DragonAge.ini`, `AddIns.xml`, and `offers.xml` (without overwriting any existing files).

### 4. Bake SpeedTree Data

Dragon Age: Origins stores trees, bushes, and grass as SpeedTree 4.1 `.spt` files that require the game's 32-bit `bin_ship/speedtreert.dll` to expand into geometry and wind tables. Pre-bake them once into `<game>/paragon/speedtree`:

```bash
./tools/bake_speedtree.sh
```

This compiles [`tools/spt_bake/spt_bake.cpp`](../tools/spt_bake/spt_bake.cpp) via `i686-w64-mingw32-g++`, bakes all `.spt` meshes (`.ptree`) and `.wnd` wind tables (`.pwnd`) in parallel using Wine, and caches the result permanently inside `~/Games/Dragon Age Origins/paragon/speedtree/`. Once baked, Wine is no longer needed to play.

### 5. Build Paragon (or Package `Paragon.app` / `.dmg`)

Build the engine and launcher in release mode (`CARGO_INCREMENTAL=0` is recommended for faster, cleaner release builds):

```bash
CARGO_INCREMENTAL=0 cargo build --release -p paragon -p paragon-launcher
```

To build a self-contained **`Paragon.app`** bundle (containing both `paragon-launcher` and `paragon`, with zero Homebrew runtime dependencies) and a drag-to-Applications **`.dmg`** under `target/macos/`:

```bash
./tools/package_macos.sh
```

Pass `--app-only` to build `target/macos/Paragon.app` without creating the `.dmg`, or `--no-build` to package already-built release binaries.

### 6. Run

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
| Baked SpeedTree cache | `~/Games/Dragon Age Origins/paragon/speedtree/` |
| Game & Paragon configs (`DragonAge.ini`, `KeyBindings.ini`, `options.ini`, `paragon.ini`, `Profile.json`) | `~/Documents/BioWare/Dragon Age/Settings/` |
| Mod overrides (loose `.erf`, `.gda`, `.ncs` files) | `~/Documents/BioWare/Dragon Age/packages/core/override/` |
| Installed `.dazip` DLC / add-ons & manifest | `~/Documents/BioWare/Dragon Age/AddIns/` and `~/Documents/BioWare/Dragon Age/Settings/AddIns.xml` |
| Character saves & portraits | `~/Documents/BioWare/Dragon Age/Characters/` |
| Screenshots | `~/Documents/BioWare/Dragon Age/Screenshots/User/` |
| Legacy Cider Wine prefix (`~/Library/Preferences/Dragon Age Origins Preferences/`) | *Not used* — Paragon is a native macOS app. |

> **Upgrading from an older Paragon macOS build:** On first launch, Paragon automatically copies any existing saves, `Profile.json`, `options.ini`, `paragon.ini`, `KeyBindings.ini`, and `mods/` from `~/Library/Application Support/Paragon/` into `~/Documents/BioWare/Dragon Age/` without overwriting existing files.

---

## Windows Setup (Quick Reference)

1. Install **Visual Studio 2022** with *Desktop development with C++* (including **x86** build tools for `tools/spt_bake`), **Rust**, **CMake**, **Ninja**, and **FFmpeg** via `vcpkg`.
2. Install **Dragon Age: Origins - Ultimate Edition** (default auto-detected path: `C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins`).
3. Build with `.\tools\build.ps1` or:
   ```powershell
   $env:CARGO_INCREMENTAL = "0"
   cargo build --release -p paragon -p paragon-launcher
   ```
4. Optionally pre-bake all SpeedTree caches up front (on Windows, Paragon can also bake trees on demand natively without Wine):
   ```powershell
   cargo run --release -p paragon-engine --bin bake_speedtree
   ```

---

## Environment Variables

| Variable | Description |
|---|---|
| `PARAGON_GAME` | Overrides the Dragon Age: Origins install directory (takes precedence over `[Launcher] GameDir` in `paragon.ini` and platform defaults). |
| `PARAGON_DOCUMENTS` | Overrides the BioWare profile folder (default: `~/Documents/BioWare/Dragon Age`). |
| `PARAGON_SAVES` | Overrides the save root directory (default on macOS: `~/Documents/BioWare/Dragon Age`, storing characters in `Characters/`). |
| `PARAGON_OPTIONS` | Overrides the path to Paragon's `options.ini` (with sibling `paragon.ini` and `KeyBindings.ini`). |
| `PARAGON_WINE` | Overrides the `wine` executable used by SpeedTree baking on macOS/Linux. |
| `PARAGON_SPT_BAKE` | Overrides the path to the 32-bit `spt_bake.exe` binary. |
