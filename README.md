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

### Hardware ray tracing and FSR 3 on Windows

Build with `tools\build.ps1 build --locked --release -p paragon`. The Windows build picks up `VULKAN_SDK` or looks under `C:\VulkanSDK` for a complete SDK to build AMD FSR 3.1.4. The Vulkan runtime alone supports ray queries on compatible hardware.

- **Play-RT.cmd** starts the separate Paragon executable with `PARAGON_RT=1`. Choose upscaling in the game.
- **Play-RT-FSR3.cmd** also forces FSR Quality (1.5x) for that session.
- **paragon.exe** uses standard screen-space AO unless `PARAGON_RT=1` is set.

Both scripts read `E:\steam\steamapps\common\Dragon Age Ultimate Edition` by default. Set `PARAGON_GAME` to use another installation. Paragon shares the usual Documents save and profile folders. No files need to be installed in the game directory.

Under **Options → Paragon**, choose the following settings.

| Setting | Effect |
|---|---|
| Ambient occlusion | Original screen-space AO. Choose Off, Low, Medium or High when ray tracing is unchecked. |
| Ray traced ambient occlusion (checkbox) | Available with the RT launchers on compatible GPUs. Checked by default. Uncheck to return to the original AO setting and turn off path tracing. |
| Ray traced ambient occlusion (slider) | Directly under Ambient occlusion. Low, Medium and High trace 2, 4 or 8 ambient rays per working pixel. Only the active slider can move. Both quality settings are saved independently. |
| Ray traced global illumination | Off by default. Low, Medium and High trace 1, 2 or 4 diffuse paths per working pixel. Higher settings reduce sampling noise. Requires ray traced AO and hardware hit vertex return. Turning AO off suspends GI and remembers its quality. Setting GI to Off disables path tracing. |
| Path-traced indirect lighting | Adds a second bounce to GI. Checking this enables ray traced AO and raises GI to Low if it was Off. Unchecking leaves one-bounce GI active. Off by default. |
| Disable baked lighting | Experimental, unchecked by default. With path tracing active, replaces the normal diffuse lighting on level meshes, terrain, vegetation, distant vistas and characters with traced sun, sky and point lighting. In this mode, diffuse paths account for occlusion directly. The separate AO ray count applies again when baked lighting returns. Opaque player and NPC surfaces keep the intensity of the original figure lamps and ambient rim fill alongside traced lighting. The fill uses the material colour. Blended and cutout passes keep their transparency or coverage alpha. Leave this unchecked for the full original character lighting alongside ray traced AO and GI. The checkbox remembers your preference. Turning path tracing off restores normal lighting immediately. |
| Ray tracing denoiser | Off keeps the engine filter. Choose REBLUR or RELAX at Low, Medium or High for traced lighting, occlusion and water reflection hits. Requires ray traced AO. Start with REBLUR Medium. |
| Upscaling | Off, 1x native AA, 1.5x Quality or 2x Performance. FSR 3.1 includes temporal upscaling and sharpening. Frame generation is outside this integration. |

The optional Windows Vulkan denoiser uses [NVIDIA NRD](https://github.com/NVIDIA-RTX/NRD). Run `tools/build-nrd.ps1` from PowerShell with Git, CMake and Visual Studio C++ tools to build the pinned SDK and install ParagonNRD.dll, NRD.dll and NRI.dll beside the release executable. If unavailable, the engine retains its usual filter. The two denoising contexts use additional GPU memory, especially at native 4K.

Low, Medium and High accumulate up to 8, 16 and 30 frames. Medium and High enable firefly suppression. RELAX uses 3, 4 or 5 spatial iterations. Lighting uses motion vectors when available and falls back to camera reprojection. Water uses camera reprojection. The renderer reconstructs normals from depth and estimates hit distances for AO and mixed baked lighting. Moving surfaces can still leave trails. Add `-Denoiser "REBLUR Medium"` or `-Denoiser "RELAX High"` to the capture command below to check NRD dispatches.

The final depth-aware lighting filter stabilizes subpixel changes with short, motion-limited history. With NRD enabled, it rejects that history for camera displacement of two lighting pixels or more. Only indirect light, ambient occlusion and traced reflections accumulate in NRD. To check for drifting shadows, run `tools/test-ray-tracing.ps1 -Alienage Run -PathTracing -DisableBakedLighting -Denoiser "REBLUR Medium"` and compare the 24 frames against the same run with `-Denoiser Off`. Look at shadow edges relative to the cobblestones as the camera advances.

For the stationary shimmer regression, run `tools/test-ray-tracing.ps1 -Alienage Road -CheckFlicker -RayQuality High -GiQuality High -PathTracing -DisableBakedLighting -Denoiser "REBLUR Medium"`. This requires Python with Pillow. The test compares 12 consecutive 4K frames at FSR Quality. It flags runs where more than 0.04% of the sampled pixels in either the play area or the distant street change brightness by at least 12 out of 255 per frame on average. This threshold is specific to this view and settings.

Ray-traced trees and bushes use a stable 3D mesh within 160 metres, independent of camera billboard changes. Grass keeps the shorter 48 metre range. Dense forests can still reach the dynamic geometry budget.

Still water, NoSpec surfaces and flowing water use animated waves, depth-dependent absorption and angle-dependent reflections. With ray traced AO enabled, the RT launchers also trace reflections against the world, animated characters and foliage. Reflections use the resolved scene colour at visible hits and approximate diffuse lighting for hidden geometry. Misses retain the water shader’s screen-space or environment reflection. Set `PARAGON_RT_REFLECTIONS=0` before launching to compare with hardware reflections disabled. `PARAGON_SSR=0` disables the shared water capture including hardware reflections.

To check the Elven Alienage, run `tools/test-ray-tracing.ps1 -Alienage Road -GiQuality High -PathTracing -DisableBakedLighting` with `PARAGON_GAME` set. Repeat with `Step` for the view two metres forward, `Bridge` for shallow water, `Gate` for shallow-angle reflections and a front-facing character, `Bank` for the pool edge against the dark stone wall, or `Torch` for an 18-frame sequence.

To capture the same view in Redcliffe, run `tools/test-ray-tracing.ps1 -Water Lake` or `-Water Falls` with `PARAGON_GAME` set. Add `-NoReflections` for a comparison with the same water material.

For a lighting comparison, enable **Ray traced ambient occlusion**, **Path-traced indirect lighting** and **Disable baked lighting** in Options → Paragon. Toggle the last checkbox to compare. In this mode the renderer uses the surface colour before lighting and omits the usual baked illumination, probe fills and material highlights on supported surfaces. Small room fires and candles without a nearby lamp supply approximate warm point lights for direct visibility and diffuse bounces. They vary with particle age and the animation clock, including a low-amplitude flicker when particle updates are culled. The renderer uses their placed position, scale and fire tint. Rooms lit entirely by lightmaps can still be very dark. The sky, fog, water, effects and interface still use their own rendering paths. This is a diffuse lighting preview, with rasterized primary visibility and approximate off-screen reflectance.

In the default mode the ray pass supplements shadow maps with short-range sun shadows and visibility rays to local lights. A spatial hierarchy includes steady and flickering room lamps, dynamic level lights and standalone character effects. Each hit checks the lights whose authored radius covers it. Character-only static fills stay in the figure renderer. Existing lightmaps and probes remain in the rasterized scene. It includes rigid architecture, terrain, skinned meshes and wind-deformed SpeedTree geometry. Rays sample leaf and frond alpha at triangle hits. Characters use bone transforms without extra cloth or facial morph deformation. The dynamic budget prioritizes nearby meshes, up to 600,000 triangles, four foliage alpha atlases, 60 m for skinned meshes and 48 m for vegetation. Distant billboard impostors are excluded.

With baked lighting enabled, the ray pass uses the stronger of contact shadowing and ambient occlusion at each sample to avoid darkening the same blocker twice.

Path tracing is experimental. The camera view remains rasterized. Secondary hits use visible frame colors to estimate diffuse reflectance, with neutral reflectance off screen. Each bounce tests visibility to the sun and local lights. Additional bounced colour from baked lighting and emissive materials is estimated at depth-matched visible hits only. GI fades from 20 to 40 metres from the camera. Traced lighting uses depth-aware spatial filtering and a short history reprojected from the previous camera. Camera cuts and depth mismatches discard old samples. Thin silhouettes and moving shadows can still show noise, particularly on Low. Use Medium as a starting point and reduce GI quality before AO quality if the two-bounce mode is too expensive. For automated tests, `PARAGON_PATH_TRACING=1` enables this setting and `PARAGON_UPSCALING=quality` selects FSR Quality. Environment overrides take priority over the menu.

To check for shadow flicker, use a fixed camera with `PARAGON_SCREENSHOT` and set `PARAGON_SCREENSHOT_FRAMES=18` to save consecutive frames (maximum 32). The first uses the requested filename, followed by `-01`, `-02` and so on. Repeat with `PARAGON_RT_HISTORY=0` to isolate the temporal filter. Compare the same surfaces after the scene has finished loading.

Run `tools\test-ray-tracing.ps1 -Game "E:\steam\steamapps\common\Dragon Age Ultimate Edition" -PathTracing` for an isolated outdoor capture and render-log checks on compatible hardware. Use `-GiQuality Medium` to test GI, `-Indoor` for the interior test or `-Store -GiQuality Medium -PathTracing -Upscaling off` to verify the seven room lights in Alarith’s Store with original AO disabled. Add `-DisableBakedLighting` to exercise the lighting override. Each run writes a new profile, screenshot and log under `scratch`.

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
