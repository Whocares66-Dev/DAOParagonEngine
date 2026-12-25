# DAOParagonEngine

A modern, open-source 64-bit engine reimplementation of **Dragon Age: Origins**, built in Rust on [Bevy](https://bevyengine.org).

## Overview

Paragon reads directly from your existing installation of *Dragon Age: Origins* — including its assets, scripts, audio, DLC, mods, and saves — to play the game faithfully on modern hardware while lifting the limits of the 2009 32-bit Direct3D 9 engine.

It supports the original menus, character creation, areas, combat, conversations, cutscenes, Flash UI, and saves, alongside an optional standalone configuration launcher (`paragon-launcher`). Work is ongoing to reach full parity with every part of the original engine.

## Features

- **Native 64-bit (Windows, macOS & Linux):** Eliminates the 32-bit 4 GB memory crash ceiling and runs natively on Windows, Apple Silicon / Intel macOS and Linux.
- **Modern Graphics APIs:** Renders with **Vulkan** on Windows and Linux and **Metal** on macOS in place of Direct3D 9.
- **High Resolutions, Ultrawide, & High FPS:** Plays smoothly at 1440p, 4K, and ultrawide resolutions with high frame rates and crisp UI/portrait scaling.
- **Upgraded Graphics (Toggleable In-Game):** Linear HDR rendering and native HDR display output, temporal upscaling (**MetalFX** on macOS, **AMD FSR 3.1** on Windows), real-time cascaded sun and practical point-light shadows, screen-space water reflections, ambient occlusion, sun shafts, 16× anisotropic filtering, HDR bloom, SMAA, sharpening, and extended LOD draw distance — all toggleable under **Options → Paragon**.
- **[PBR textures](docs/PBR.md)**
- **Native Controller Support & Console UI:** Built-in Xbox and PlayStation controller support on Windows and macOS with seamless keyboard/mouse hot-switching and full console UI support via Ferelden on the Couch — see **[docs/CONTROLLER.md](docs/CONTROLLER.md)** for setup and controls.
- **Vanilla Save & Mod Compatibility:** Shares your standard `Documents/BioWare/Dragon Age/` save and `override/` mod folders directly with vanilla *Dragon Age: Origins*.

See **[docs/DIFFERENCES.md](docs/DIFFERENCES.md)** for a full list of intentional improvements over the original engine.

## Requirements

- **A legally owned copy of *Dragon Age: Origins* (Ultimate Edition recommended)** from **GOG**, **Steam**, or **EA App**.
- **OS:** 64-bit Windows 10/11 (Vulkan-capable GPU), macOS 13+ (Apple Silicon or Intel, Metal), or 64-bit Linux (X11 or Wayland, Vulkan-capable GPU and driver).

## Setup

### Windows

1. Install *Dragon Age: Origins* via **GOG**, **Steam**, or **EA App**.
2. Run **`paragon.exe`** directly — Paragon automatically detects standard GOG, Steam, and EA App installs, reads DLC keys from your installed executable's unencrypted `.rdata`, and shares your existing `Documents\BioWare\Dragon Age\` saves and `override/` mods.
3. *(Optional)* Run **`paragon-launcher.exe`** whenever you want to choose a custom game folder, change display resolution, or tweak video/audio settings outside the game. You do not need to go through the launcher every time you play.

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
2. **Play:** launch **`DAOParagon.app`** (or `./target/release/paragon`). Open **`DAOParagonLauncher.app`** (or `./target/release/paragon-launcher`) anytime you want to point to a custom install folder or configure display settings.
   - *First-launch Gatekeeper note (downloaded `.dmg`):* Prebuilt macOS releases are currently ad-hoc signed rather than Apple-notarized. If macOS blocks the first launch, allow it via **System Settings → Privacy & Security → Open Anyway**, or run:
     ```bash
     xattr -dr com.apple.quarantine /Applications/DAOParagon.app /Applications/DAOParagonLauncher.app
     ```

### Linux

There is no prebuilt Linux release yet: [build it from source](#building) first.

1. **Get the game files** (choose one):
   - **From Steam:** install the game as usual (for the Windows version, turn on Proton under the game's **Properties → Compatibility**). Paragon finds it in every Steam library, including Flatpak and Snap Steam and a Steam Deck's SD card.
   - **From GOG with [Heroic](https://heroicgameslauncher.com):** found in Heroic's default folder, `~/Games/Heroic/Dragon Age Origins`.
   - **From GOG's offline installer:** install `innoextract` from your package manager and run `./tools/unpack_dao.sh ~/Downloads/dao-gog`, which unpacks into `~/Games/Dragon Age Origins`.
   - **Anywhere else** (Lutris, Bottles, the EA App, a copied Windows install): choose the folder that holds `packages/` in `paragon-launcher`, or set `PARAGON_GAME` to it.
2. **Play:** run `./target/release/paragon`. Run `./target/release/paragon-launcher` to choose the game folder or change display settings.
3. *(Optional)* **Share saves and mods with the original.** Paragon keeps them in `~/Documents/BioWare/Dragon Age`, but the original, run through Wine or Proton, keeps them inside its own prefix. To use the same folder, link to it before Paragon's first run. For Steam:
   ```bash
   mkdir -p ~/Documents
   ln -s ~/.local/share/Steam/steamapps/compatdata/47810/pfx/drive_c/users/steamuser/Documents/BioWare ~/Documents/BioWare
   ```
   `47810` is the Ultimate Edition (`17450` is the Standard Edition). For another launcher, link to `Documents/BioWare` in the game's Wine prefix.

## Building

**[dev/BUILD.md](dev/BUILD.md)** lists what each platform needs installed first: Rust, a C++20 compiler and a few tools, which build Paragon's small `native/` shim (CPU-only **NVIDIA PhysX 5.9.1** and Bink-only **FFmpeg 7.1.2**). All game file formats are implemented in pure Rust with no DAOLib or DirectXTex dependency.

**Windows (PowerShell):**

```powershell
.\tools\build.ps1 build --release -p paragon -p paragon-launcher
```

**macOS:**

```bash
CARGO_INCREMENTAL=0 cargo build --release -p paragon -p paragon-launcher
./tools/package_macos.sh   # builds DAOParagon.app, DAOParagonLauncher.app, and a .dmg
```

**Linux:**

```bash
CARGO_INCREMENTAL=0 cargo build --release -p paragon -p paragon-launcher
```

**[dev/BUILD.md](dev/BUILD.md)** also covers environment variables (`PARAGON_GAME`, `PARAGON_SAVES`, etc.) and test commands.

## Legal Disclaimer

- **No copyrighted game data is included.** This repository contains no game assets, no game binaries, no DRM circumvention, and no DLC encryption keys.
- **Legally owned copy required.** Running Paragon requires a legitimate copy of *Dragon Age: Origins*.
- **No affiliation.** This is an independent community project and is not affiliated with, endorsed by, or sponsored by BioWare or Electronic Arts. *Dragon Age* and all related marks, names, and assets are the property of their respective owners.

## License

This project is licensed under the **GNU General Public License v3.0 or later** — see **[LICENSE](LICENSE)** for details.

Third-party libraries and artwork attributions (including FFmpeg, NVIDIA PhysX, Ruffle, winit, and the application icon) are listed in **[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)**.
