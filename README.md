# DAOParagonEngine

Dragon Age: Origins reimplemented on [Bevy](https://bevyengine.org): 64-bit, a modern renderer, the game's own files read from your install. Parity with the game comes first, improvement after. Early days: today it draws a level from the game's files. `dev/FEASIBILITY.md` is the study and the roadmap.

## Building

Windows, Visual Studio 2022 with the C++ tools, vcpkg at `C:\vcpkg` (or `VCPKG_ROOT`), rustup, and a checkout of [DAOLib](../DAOLib) beside this one (or `DAOLIB_DIR`), whose core reads the game's formats.

```powershell
.\tools\build.ps1 run -p paragon -- lak303d    # the Circle tower; WASD, QE, right mouse to look
.\tools\check.ps1                              # format, lint and test, as before a merge
```

The game is read from GOG's install unless `PARAGON_GAME` names another. No file of the game is in this repository.

The first native configure downloads a checksum-pinned PhysX 5.9.1 source archive. Its CPU geometry, cooking and BVH queries are linked statically for collision, static/animated-body picking, camera obstruction and near fading; CUDA and an NVIDIA GPU are not required. `dev/PHYSX.md` records the migration's current scope and remaining work.

Movement uses the SDK capsule controller by default (`PARAGON_CONTROLLER=physx`). `PARAGON_CONTROLLER=dao` selects the previous DAO-compatible Rust controller for comparison. The SDK source remains unmodified; game-specific displacement, masks and dimensions are supplied by the engine.

## Licence

GPL-3.0-or-later (`LICENSE`), as DAOLib's core, which Paragon links, is.

Paragon links [FFmpeg](https://ffmpeg.org) (LGPL-2.1-or-later, built with the Bink demuxer and decoders alone) to play the game's Bink movies, and DirectXTex and Ruffle; `THIRD-PARTY-NOTICES.md` gives each one's licence, version and source, and `licenses/` the LGPL text.
