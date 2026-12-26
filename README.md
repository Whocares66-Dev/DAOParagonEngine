# DAOParagonEngine

A modern, open-source 64-bit engine reimplementation of **Dragon Age: Origins**, built in Rust on [Bevy](https://bevyengine.org).

<p align="center">
  <img src="docs/screenshots/honnleath.jpg" alt="Honnleath" width="32%">
  <img src="docs/screenshots/redcliffe.jpg" alt="Redcliffe" width="32%">
  <img src="docs/screenshots/brecilian.jpg" alt="Brecilian Forest" width="32%">
</p>

## Overview

Paragon reads directly from your existing installation of *Dragon Age: Origins* — assets, scripts, audio, DLC, mods, and saves — to play the game faithfully on modern hardware without the limits of the 2009 32-bit Direct3D 9 engine.

## Features

- **Native 64-bit (Windows, macOS & Linux):** Eliminates the 32-bit 4 GB memory crash ceiling and renders on **Vulkan** (Windows/Linux) and **Metal** (macOS).
- **4K, Ultrawide & High FPS:** Full ultrawide and high-DPI UI/cursor/portrait scaling with temporal upscaling (**MetalFX** on macOS, **AMD FSR 3.1** on Windows/Linux).
- **Modern Graphics & PBR Textures:** Linear HDR rendering and HDR display output, real-time cascaded sun and point-light shadows, screen-space water reflections, XeGTAO ambient occlusion, sun shafts, optical lens flare, 16× anisotropic filtering, HDR bloom, SMAA, sharpening, extended LOD distance, and optional [PBR & parallax height maps](docs/PBR.md).
- **Native Controller Support & Console UI:** Full [controller](docs/CONTROLLER.md) support with seamless keyboard/mouse hot-switching and console UI.
- **WASM Modding & Bundled Mods:** Parallel [WebAssembly modding](docs/modding.md) runtime and in-game Mods UI, shipping **Turn-Based Combat** and **Photo Cam**.
- **Detailed Stats & Gameplay QoL:** Mod-aware ability/item formula breakdowns in tooltips, tap-to-highlight, skip intro movies, performance stats overlay, and multi-language UI support.
- **Vanilla Save & Mod Compatibility:** Shares your standard `Documents/BioWare/Dragon Age/` saves and `override/` mods directly with *Dragon Age: Origins*.

## Requirements

- **A legally owned copy of *Dragon Age: Origins* (Ultimate Edition recommended)** from **GOG**, **Steam**, or **EA App**.
- **OS:** 64-bit Windows 10/11 (Vulkan-capable GPU), macOS 13+ (Apple Silicon or Intel, Metal), or 64-bit Linux (X11 or Wayland, Vulkan-capable GPU and driver).

## Setup

### Windows

1. Install *Dragon Age: Origins* via **GOG**, **Steam**, or **EA App**.
2. Run **`paragon.exe`** directly — Paragon automatically detects standard GOG, Steam, and EA App installs, loads your installed DLC, and shares your existing `Documents\BioWare\Dragon Age\` saves and `override/` mods.
3. *(Optional)* Run **`paragon-launcher.exe`** to choose a custom game folder or change display/audio settings outside the game.

For experimental Vulkan ray tracing, see the [setup, graphics options and tests](docs/ray-tracing.md).

### macOS

Because *Dragon Age: Origins* is distributed as a Windows install, macOS setup has a one-time preparation step (automated by scripts under `tools/`):

1. **Get the game files into `~/Games/Dragon Age Origins`** (choose one):
   - **From Steam** (downloads the Windows depot for App `47810`):
     ```bash
     # Install either SteamCMD (Rosetta 2 on Apple Silicon) or DepotDownloader (native arm64, QR login)
     brew install --cask steamcmd
     ./tools/download_steam_dao.sh --user <your_steam_username>
     ```
     *(With `DepotDownloader` via `brew tap steamre/tools && brew install depotdownloader`, run `./tools/download_steam_dao.sh` with no `--user` to sign in via Steam Mobile QR code.)*
   - **From GOG** (download all Offline Backup Installer `.exe` + `.bin` parts into one folder):
     ```bash
     brew install innoextract
     ./tools/unpack_dao.sh ~/Downloads/dao-gog
     ```
   - **From an existing Windows install:** copy your *Dragon Age: Origins* install folder directly to `~/Games/Dragon Age Origins`.
2. **Play:** launch **`DAOParagon.app`** (or `paragon`). Open **`DAOParagonLauncher.app`** (or `paragon-launcher`) to point to a custom install folder or configure display settings.
   - *Gatekeeper note:* If macOS blocks a downloaded release on first launch, allow it via **System Settings → Privacy & Security → Open Anyway**, or run:
     ```bash
     xattr -dr com.apple.quarantine /Applications/DAOParagon.app /Applications/DAOParagonLauncher.app
     ```

### Linux

1. **Get the game files** (choose one):
   - **From Steam:** install the game as usual (enable Proton under **Properties → Compatibility**). Paragon detects every Steam library, including Flatpak, Snap, and Steam Deck SD cards.
   - **From GOG with [Heroic](https://heroicgameslauncher.com):** detected automatically in `~/Games/Heroic/Dragon Age Origins`.
   - **From GOG's offline installer:** install `innoextract` and run `./tools/unpack_dao.sh ~/Downloads/dao-gog` to unpack into `~/Games/Dragon Age Origins`.
   - **Anywhere else** (Lutris, Bottles, EA App, copied Windows install): select your *Dragon Age: Origins* install folder in `paragon-launcher`.
2. **Play:** run **`paragon`**. Run **`paragon-launcher`** to choose the game folder or change display settings.
3. *(Optional)* **Share saves and mods with the original:** Paragon uses `~/Documents/BioWare/Dragon Age`, whereas Wine/Proton keeps them inside its prefix. Symlink the folder before first launch to share them (for Steam Ultimate Edition `47810`; Standard Edition is `17450`):
   ```bash
   mkdir -p ~/Documents
   ln -s ~/.local/share/Steam/steamapps/compatdata/47810/pfx/drive_c/users/steamuser/Documents/BioWare ~/Documents/BioWare
   ```

## Building

See [dev/BUILD.md](dev/BUILD.md) for prerequisites and build/test details.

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
./tools/package_linux.sh   # builds a .tar.gz of the game, the launcher and the bundled mods
```

## Legal Disclaimer

- **No copyrighted game data is included.** This repository contains no game assets, no game binaries, no DRM circumvention, and no DLC encryption keys.
- **Legally owned copy required.** Running Paragon requires a legitimate copy of *Dragon Age: Origins*.
- **No affiliation.** This is an independent community project and is not affiliated with, endorsed by, or sponsored by BioWare or Electronic Arts. *Dragon Age* and all related marks, names, and assets are the property of their respective owners.

## License

[GPLv3](LICENSE). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for third-party library licensing.
