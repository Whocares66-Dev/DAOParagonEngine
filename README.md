# DAOParagonEngine

A modern, open-source 64-bit engine reimplementation of **Dragon Age: Origins**, built in Rust on [Bevy](https://bevyengine.org).

## Overview

Paragon reads directly from your existing installation of *Dragon Age: Origins* — including its assets, scripts, audio, DLC, mods, and saves — to play the game faithfully on modern hardware while lifting the limits of the 2009 32-bit Direct3D 9 engine.

It supports the original menus, character creation, areas, combat, conversations, cutscenes, Flash UI, and saves, alongside an optional standalone configuration launcher (`paragon-launcher`). Work is ongoing to reach full parity with every part of the original engine.

## Features

- **Native 64-bit (Windows & macOS):** Eliminates the 32-bit 4 GB memory crash ceiling and runs natively on Windows and Apple Silicon / Intel macOS without legacy wrappers.
- **Modern Graphics APIs:** Renders with **Vulkan** on Windows and **Metal** on macOS in place of Direct3D 9.
- **High Resolutions, Ultrawide, & High FPS:** Plays smoothly at 1440p, 4K, and ultrawide resolutions with high frame rates and crisp UI/portrait scaling.
- **Upgraded Graphics (Toggleable In-Game):** Linear HDR rendering and native HDR display output, temporal upscaling (**MetalFX** on macOS, **AMD FSR 3.1** on Vulkan), real-time cascaded sun and practical point-light shadows, screen-space water reflections, ambient occlusion, sun shafts, 16× anisotropic filtering, HDR bloom, SMAA, sharpening, and extended LOD draw distance — all toggleable under **Options → Paragon**.
- **[PBR textures](docs/PBR.md)**
- **Native Controller Support & Console UI:** Built-in Xbox and PlayStation controller support on Windows and macOS with seamless keyboard/mouse hot-switching and full console UI support via Ferelden on the Couch — see **[docs/CONTROLLER.md](docs/CONTROLLER.md)** for setup and controls.
- **Vanilla Save & Mod Compatibility:** Shares your standard `Documents/BioWare/Dragon Age/` save and `override/` mod folders directly with vanilla *Dragon Age: Origins*.

See **[docs/DIFFERENCES.md](docs/DIFFERENCES.md)** for a full list of intentional improvements over the original engine.

## Requirements

- **A legally owned copy of *Dragon Age: Origins* (Ultimate Edition recommended)** from **GOG**, **Steam**, or **EA App**.
- **OS:** 64-bit Windows 10/11 (Vulkan-capable GPU) or macOS 13+ (Apple Silicon or Intel, Metal).

## Setup

### Windows

1. Install *Dragon Age: Origins* via **GOG**, **Steam**, or **EA App**.
2. Run **`paragon.exe`** directly — Paragon automatically detects standard GOG, Steam, and EA App installs, reads DLC keys from your installed executable's unencrypted `.rdata`, and shares your existing `Documents\BioWare\Dragon Age\` saves and `override/` mods.
3. *(Optional)* Run **`paragon-launcher.exe`** whenever you want to choose a custom game folder, change display resolution, or tweak video/audio settings outside the game. You do not need to go through the launcher every time you play.

### Hardware ray tracing on Windows

Run **Play-RT.cmd** from this checkout after building. It starts the separate Paragon executable with `PARAGON_RT=1` and reads the game from `E:\steam\steamapps\common\Dragon Age Ultimate Edition` unless you set `PARAGON_GAME`. Paragon uses the usual shared Documents save and profile folders. Launching Paragon directly without the variable restores the standard screen-space effect.

In **Options → Paragon**, Ambient Occlusion controls the ray pass. Low, Medium and High trace 2, 4 and 8 ambient rays per working pixel. Start with Medium. Off disables both ray AO and the additional light shadows. Standard shadow maps still follow your other settings.

This experimental Vulkan path uses hardware ray queries for ambient occlusion and short-range sun shadows outdoors, or shadows toward the dominant nearby practical light indoors. It traces rigid opaque DAO architecture and terrain, including off-camera surfaces. Animated characters, transparent and alpha-tested materials are excluded as ray occluders. Visible surfaces can receive shading. For indirect color, hits borrow frame color only where the projected depth matches. This is a hybrid effect with no full-scene path tracing. When ray queries are unavailable or the scene is empty, Paragon uses its regular GTAO pass.

### macOS

Because *Dragon Age: Origins* is distributed as a Windows install, macOS setup has a single one-time preparation step (automated by scripts under `tools/`):

1. **Get the game files into `~/Games/Dragon Age Origins`** (choose one):
   - **From Steam** (downloads the Windows depot for App `47810`):
     ```bash
     # Install either SteamCMD (Rosetta 2 on Apple Silicon) or DepotDownloader (native arm64, QR login)
     brew install --cask steamcmd
     ./tools/download_steam_dao.sh --user <your_steam_username>
     ```
     *(With `DepotDownloader` installed via `brew tap steamre/tools && brew install depotdownloader`, run `./tools/download_steam_dao.sh` with no `--user` to sign in via Steam Mobile QR code.)*
   - **From GOG** (download all Offline Backup Installer `.exe` + `.bin` parts into one folder):
     ```bash
     brew install innoextract
     ./tools/unpack_dao.sh ~/Downloads/dao-gog
     ```
   - **From an existing Windows install:** copy your *Dragon Age: Origins* install folder directly to `~/Games/Dragon Age Origins`.
2. **Play:** launch **`DAOParagon.app`** (or `./target/release/paragon`). Open **`DAOParagonLauncher.app`** (or `./target/release/paragon-launcher`) anytime you want to point to a custom install folder or configure display settings. No Wine or pre-baking step is required — SpeedTree foliage and wind are generated natively in memory as areas load.
   - *First-launch Gatekeeper note (downloaded `.dmg`):* Prebuilt macOS releases are currently ad-hoc signed rather than Apple-notarized. If macOS blocks the first launch, allow it via **System Settings → Privacy & Security → Open Anyway**, or run:
     ```bash
     xattr -dr com.apple.quarantine /Applications/DAOParagon.app /Applications/DAOParagonLauncher.app
     ```

## Building

Building from source requires **Rust**, **CMake**, **Ninja**, and a **C++20 compiler** (**Visual Studio 2022** + **vcpkg** on Windows, or **Xcode Command Line Tools** + **Homebrew** on macOS) to build Paragon's small `native/` shim (CPU-only **NVIDIA PhysX 5.9.1** and Bink-only **FFmpeg 7.1.2**). All game file formats are implemented in pure Rust with no DAOLib or DirectXTex dependency.

**Windows (PowerShell):**

```powershell
.\tools\build.ps1 build --release -p paragon -p paragon-launcher
```

**macOS:**

```bash
CARGO_INCREMENTAL=0 cargo build --release -p paragon -p paragon-launcher
./tools/package_macos.sh   # builds DAOParagon.app, DAOParagonLauncher.app, and a .dmg
```

See **[dev/BUILD.md](dev/BUILD.md)** for full step-by-step toolchain setup, environment variables (`PARAGON_GAME`, `PARAGON_SAVES`, etc.), and test commands.

## Legal Disclaimer

- **No copyrighted game data is included.** This repository contains no game assets, no game binaries, no DRM circumvention, and no DLC encryption keys.
- **Legally owned copy required.** Running Paragon requires a legitimate copy of *Dragon Age: Origins*.
- **No affiliation.** This is an independent community project and is not affiliated with, endorsed by, or sponsored by BioWare or Electronic Arts. *Dragon Age* and all related marks, names, and assets are the property of their respective owners.

## License

This project is licensed under the **GNU General Public License v3.0 or later** — see **[LICENSE](LICENSE)** for details.

Third-party libraries and artwork attributions (including FFmpeg, NVIDIA PhysX, Ruffle, winit, and the application icon) are listed in **[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)**.
