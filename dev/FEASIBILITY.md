# Feasibility and Architecture: Dragon Age: Origins in Bevy

Dragon Age: Origins reimplemented on Bevy (64-bit, modern renderer, reading the game's own files from the player's install), targeting feature parity with the original game before layering optional modern improvements.

Markdown here is not hard-wrapped: one line per paragraph or list item.

## Verdict

**Feasible and proven end to end, with exe-behaviour coverage as the ongoing work.** All core game file formats (ERF/RIM, GFF3, GFF4, GDA/M2DA, models, rooms, lightmaps, materials, textures, animations, blend trees, talk tables, conversations, cutscenes, templates, saves, FaceFX `.fxe`/`.fxa`, FMOD `.fev`/`.fsb`, and NCS bytecode) are read in pure Rust in `paragon-formats` and `paragon-assets`, with zero DAOLib C++ or DirectXTex build dependencies. Outdoor terrain is baked into ordinary meshes, so no separate heightfield terrain engine is required. Gameplay logic is driven by the shipped `.ncs` scripts (2,913 compiled scripts) executing in `paragon-core`'s Rust VM alongside engine subsystems verified against the original executable and running game.

The native C/C++ footprint is minimal: `paragon-native` wraps only PhysX 5.9.1 (for collision/geometry queries and character controller parity) and FFmpeg (for Bink `.bik` video decoding). SpeedTree `.spt` geometry and wind tables are baked locally on Windows via `tools/spt_bake` invoking the player's own `speedtreert.dll`.

## Reference sources and verification tools

- **DAOLib documentation** (`C:\project\DAOLib\dev\`): reference documentation for script commands, message handlers, AI, GUI calls, saves, files, and audio. Used as documentation only; Paragon does not build or link DAOLib's C++ code.
- **Eluvian and ghilana** (`C:\project\DAOEluvianMCP`): live game inspection over MCP (Eluvian) as the parity oracle for comparing saves, areas, commands, and screenshots, plus archive inspection (ghilana).
- **Ghidra and DAOAddressLibrary** (`C:\project\DAOAddressLibrary`): decompiled `DAOrigins.exe` (`ghidra-dao` MCP server) and symbol/address table (`tools/addrlib.py lookup`).
- **DAOElgaraShaders** (`C:\project\DAOElgaraShaders`): D3D9 renderer reference and HLSL shader decompiler (`tools/shader_hlsl.py`) for porting material shader families.
- **xoreos** (`C:\Modding\xoreos`, GPLv3): secondary reference for NCS opcodes and BioWare formats.

## Game content census (GOG install)

235,316 resources across 10,612 archives, plus FMOD banks and Bink movies on disk:

| Type | Count | Format | Paragon status |
|---|---|---|---|
| `.fxe` / `.fxa` facial animation | 67,141 | FaceFX 1.7 binary | Pure Rust (`paragon-formats::face_fx`) |
| `.dds` textures | 40,358 | DDS | Pure Rust (`paragon-formats::dds`) + `paragon-convert` |
| `.mmh` model hierarchies | 19,117 | GFF4 `MMH` | Pure Rust (`paragon-formats::model`) |
| `.phy` collision | 19,090 | GFF4 `PHY` | Pure Rust (`paragon-formats::collision`) + PhysX 5.9.1 (`paragon-native`) |
| `.msh` meshes | 13,492 | GFF4 `MESH` | Pure Rust (`paragon-formats::mesh`) |
| `.mao` materials | 10,602 | XML | Pure Rust (`paragon-formats::mao`, `material_definition`) |
| `.rml` rooms | 9,553 | GFF4 `RML` | Pure Rust (`paragon-formats::level`) |
| `.ani` animations | 5,789 | GFF4 `ANI` | Pure Rust (`paragon-formats::clip`, all packed rotation formats decoded) |
| `.gad`, `.evt`, `.anb` | 5,789 / 4,165 / 1,589 | GFF4 / XML | Pure Rust (`paragon-formats::{gad, clip, anb}`) |
| `.cut` + `.cub` cutscenes | 3,700 each | GFF4 `CUT`, `ANBT` | Pure Rust (`paragon-formats::cutscene`) |
| `.gda` tables | 3,521 | GFF4 | Pure Rust (`paragon-formats::{gda, m2da}`) |
| `.utc` `.utp` `.uti` `.utt` `.utm` templates | 3,471 / 2,806 / 2,199 / 947 / 72 | GFF3 | Pure Rust (`paragon-formats::template`) |
| `.ncs` compiled scripts | 2,913 | `NCS V1.0` | Pure Rust parser (`paragon-formats::ncs`) + VM (`paragon-core::scripting`) |
| `.dlg` conversations | 1,840 | GFF4 | Pure Rust (`paragon-formats::conversation`) |
| `.mor` morphs | 1,651 | GFF4 | Pure Rust (`paragon-formats::morph`) |
| `.tlk` talk tables | 1,484 | GFF4 | Pure Rust (`paragon-formats::{tlk, talk_tables}`) |
| `.plo` plots | 1,401 | GFF4 | Pure Rust (`paragon-formats::plot`) |
| `.stg` cutscene stages | 700 | GFF4 `STG` | Pure Rust (`paragon-formats::stage`) |
| `.spt` SpeedTree | 685 | SpeedTree 4 binary (`__IdvSpt`) | Baked locally via `tools/spt_bake` (`speedtreert.dll` on Windows) into `<temp>/paragon-trees` |
| `.fxo` compiled shaders | 571 | D3D9 effects | Decompiled via `DAOElgaraShaders` and ported to WESL (`paragon-engine`) |
| `.pwk` placeable walkmeshes | 618 | GFF4 `PWK` | Pure Rust (`paragon-formats::walk_grid`) |
| `.tnt`, `.mal`, `.mtx`, `.wnd` | 441 / 252 / 955 / 115 | GFF4 / text | Pure Rust (`paragon-formats`) |
| `.are` areas, `.arl` area layouts | 349 / 213 | GFF3 / GFF4 | Pure Rust (`paragon-formats::{area, level, walk_grid}`) |
| `.gfx` UI movies | 68 | Scaleform GFx (`CFX` v8, AS2) | Patched to plain SWF and played on Ruffle/wgpu (`paragon-gui`) |
| `.fsb` sound banks | 9,052 on disk | FMOD Ex FSB4 (MPEG / IMA ADPCM) | Pure Rust (`paragon-formats::fsb`) |
| `.fev` sound events | 9,020 on disk | FMOD Designer event data | Pure Rust (`paragon-formats::fev`) |
| `.bik` movies | 85 on disk | Bink 1 | Decoded via FFmpeg (`paragon-native`), playback rules in `paragon-video` |

Outdoor levels (such as Denerim's `env/den000d/`) combine an `.arl` layout with tiled `.rml` rooms, `.rim`/`.gpu.rim` archives, `.spt` trees, and `.wnd` wind files; terrain is represented as ordinary static meshes and lightmaps.

## Architectural decisions

- **Pinned Bevy release**: Bevy is pinned to `=0.20.0` from crates.io in `Cargo.toml`; upgrades are deliberate standalone steps.
- **Pure-Rust formats with minimal native bindings**: all BioWare, FaceFX, and FMOD formats are decoded in pure Rust in `paragon-formats`. Only PhysX 5.9.1 collision/CCT queries and FFmpeg Bink decoding live in `paragon-native`, and SpeedTree `.spt` baking uses `tools/spt_bake` against the player's installed `speedtreert.dll` on Windows.
- **Headless game rules on `bevy_ecs`**: `paragon-core` and its extracted pure/headless sibling crates (`paragon-math`, `paragon-types`, `paragon-anim`, `paragon-audio`, `paragon-camera`, `paragon-input`, `paragon-pathfinding`, `paragon-physics`, `paragon-rendering`, `paragon-video`) hold all gameplay rules without any renderer, window, audio device, or file I/O.
- **Saves**: Paragon imports original `.das` saves (`PARAGON_LOAD`) and writes either Paragon's JSON save format (default) or original `.das` GFF4 saves (`PARAGON_SAVE_FORMAT=das`, using `paragon-formats::gff4_writer`).
- **Shipped `.ncs` execution**: compiled `.ncs` bytecode runs directly in `paragon-core`'s Rust VM so both vanilla content and community mods execute without recompiling `.nss` sources.
- **Single vanilla-parity render path with toggleable enhancements**: `paragon-engine` runs one forward linear-HDR render path (`render/render_path.rs`) porting the game's shader families and frame effects (`da_hsvmatrix` colour grade, bloom, distortion, depth of field, sun shadows) for visual parity. Optional modern Bevy upgrades (`render/enhancements.rs`: XeGTAO ambient occlusion, up to 16× anisotropic filtering, normal-map relief & specular AA, HDR bloom, high-res Vogel-disk sun shadows, bokeh/Gaussian DoF, SMAA, CAS sharpening) toggle live from the Video options tab or via `PARAGON_*` env variables.
- **Main campaign and add-ins**: `paragon-assets::Index` resolves resources in the engine's own package/override/add-in priority order. Encrypted DLC ERF V2.2 archives can be supplied via player-decrypted copies under `PARAGON_ADDINS`.

## Subsystem overview

| Subsystem | Game format / mechanism | Paragon implementation |
|---|---|---|
| Resources & install index | ERF/RIM archives, packages, add-ins, `override/` | `paragon-formats::{erf, resources}` + `paragon-assets::Index` |
| Static meshes, rooms, areas | `.mmh`, `.msh`, `.rml`, `.are`, `.arl` | `paragon-formats::{model, mesh, level, area}` + `paragon-engine::world` |
| Textures & face bakes | DDS (DXT1/5, A4R4G4B4, tint masks) | `paragon-formats::dds` + `paragon-convert` + parallel decode/bake in `paragon-engine` |
| Materials & lighting | `.mao`, `.mat`, lightmaps, probes, lights, fog, frame effects | `paragon-rendering` + ported WESL shaders & `render/enhancements.rs` in `paragon-engine` |
| Skinned characters & morphs | `.mmh` skeletons, `.mor` head morphs, `.tnt` tints | `paragon-formats::{character, morph}` + `paragon-engine::creature` |
| Animation & facial sync | `.ani`, `.anb`, `.evt`, `.gad`, `.fxe`/`.fxa` | `paragon-anim` + `paragon-formats::{clip, anb, gad, face_fx}` + `paragon-engine::creature` |
| Collision, cloth, wind | `.phy`, `.pwk`, PhysX queries, `.wnd` | `paragon-physics` + `paragon-native` (PhysX 5.9.1, see `dev/PHYSX.md`) + GPU/CPU cloth in `paragon-engine` |
| Pathfinding | `.arl` walk grids, `.pwk` patches, HPA* sectors | `paragon-pathfinding` + `paragon-engine::movement` |
| Scripts, combat, AI, effects | `.ncs` bytecode, engine commands, command queue, AI slices | `paragon-core::{scripting, world, game, ai}` + `paragon-data` + `paragon-engine::scripting` |
| Dialogue & cutscenes | `.dlg`, `.cut`/`.cub`, `.stg` | `paragon-core::conversation` + `paragon-engine::conversation` |
| UI | 68 Scaleform `.gfx` AS2 movies, `img://` atlases | `paragon-gui` (SWF patching + Ruffle on wgpu) + `paragon-core::gui` + `paragon-engine::ui` |
| Audio | FMOD `.fev` events, `.fsb` banks (MPEG / IMA ADPCM) | `paragon-audio` + `paragon-formats::{fev, fsb}` + `paragon-engine::audio` (rodio) |
| Trees | SpeedTree 4 `.spt` | `tools/spt_bake` (`speedtreert.dll` cache) + `paragon-rendering` + `paragon-engine::render::trees` |
| Video | Bink 1 `.bik` | `paragon-video` + `paragon-native` (FFmpeg) + `paragon-engine` |
| Saves | `.das` / `.das.met` GFF4 saves | `paragon-formats::{save, gff4_writer}` + `paragon-core::save` + `paragon-engine::save` |
| Modding | Built-in and external Bevy-native mods | `paragon-plugin` + `mods/turn_based` + `mods/photo_cam` |

## Workspace architecture

The workspace comprises 22 packages organized into clear dependency layers:

- **Pure-Rust format and data layer**: `paragon-formats` (zero dependencies) -> `paragon-assets` (install index, asset wrappers, optional `native` feature) -> `paragon-data` (install data bridge to `paragon-core`, no Bevy).
- **Minimal native layer**: `paragon-native` builds `native/` (`paragon_native`) via CMake for PhysX 5.9.1 collision/CCT geometry queries and FFmpeg Bink decoding only.
- **Headless game-rules layer**: `paragon-core` (`bevy_ecs` + `bevy_state`) built over the extracted pure/headless crates: `paragon-math`, `paragon-types`, `paragon-anim`, `paragon-audio`, `paragon-camera`, `paragon-input`, `paragon-pathfinding`, `paragon-physics`, `paragon-rendering`, and `paragon-video`.
- **Bevy engine, UI, and modding layer**: `paragon-convert` (texture/face baking), `paragon-gui` (Scaleform `.gfx` -> SWF + Ruffle/wgpu), `paragon-plugin` (Bevy-native mod SDK), `paragon-engine` (Bevy engine library exposing live ECS resources/components/system sets), `paragon` (thin launcher binary), plus built-in mods `mods/turn_based` (`turn-based`) and `mods/photo_cam` (`photo-cam`).
- **Licence**: GPL-3.0-or-later. All dependencies (Bevy, Ruffle, rodio, PhysX 5 BSD-3-Clause, FFmpeg LGPL/GPL) are compatible. No game files are stored in the repository.

## Platform advantages

Benefits gained natively from Bevy and 64-bit Rust without altering vanilla gameplay parity:

- **64-bit address space**: eliminates the original 32-bit memory ceiling and heap fragmentation crashes.
- **Multi-threaded loading and GPU compute**: parallel texture decoding/face baking, cross-load GPU texture LRU cache, GPU two-phase Hi-Z occlusion culling, and GPU compute paths for cloth, VFX quads, and shadow prefiltering.
- **Modern display and UI support**: high resolutions, resolution-independent UI scaling (`UiScale`), and optional live-toggleable graphics enhancements (XeGTAO, 16× AF, normal-map relief, HDR bloom, 2K/4K Vogel-disk shadows, bokeh/Gaussian DoF, SMAA, CAS sharpening).

## Key technical findings

- **Visual parity comparison**: `tools/paragon_mcp.py`'s `paragon_compare` loads the same save in both Paragon and vanilla DA:O (via Eluvian + photo-cam) with matching camera eye, target, FOV (`PARAGON_FOV`), and aspect (`PARAGON_SIZE`), producing side-by-side renders and per-channel difference metrics. Game facing `f` points along `(-sin f, -cos f)` in Z-up coordinates, mapped to Bevy `(x, z, -y)`.
- **Dim base light lifted by per-area colour grading**: the original engine renders relatively dark base lighting and lifts midtones through `da_hsvmatrix` (an HSV matrix plus a per-area 256×1 `cc_<area>.dds` LUT from `areadata.gda`). Matching this grade is essential for vanilla brightness and colour parity.
- **Enciphered DLC archives**: certain DLC ERF V2.2 archives use Blowfish encryption; the main campaign archives are unencrypted. Decrypted DLC copies can be provided via `PARAGON_ADDINS`.
- **Bounded shader port**: the game's 475 `.mat` XML files and 1,496 semantics map to ~170 Shader Model 3 pixel shaders grouped into ~25 families, each decompilable to HLSL via `DAOElgaraShaders/tools/shader_hlsl.py` and ported to WESL.
- **Level and area structure**: an area combines a GFF3 `.are` (placed objects, triggers, scripts, music) with a GFF4 `.arl` layout (rooms, sky dome, sun, fog, wind, trees, frame effects, and `EnvAreaPathfindExport` 0.5 m walk grid with hierarchical A* sectors). Room lighting lives in `<level>_<room>_ll.mmh` / `_lc.mmh` (point lights, ambient, and light probes).
- **Pipeline warm-up for captures**: Bevy compiles render pipelines asynchronously; automated captures use `PARAGON_SCREENSHOT_DELAY` (default 8 s) so all material pipelines are ready before saving a frame.
- **Ongoing tracking**: feature status is tracked in `dev/FEATURES.md`, subsystem exe coverage in `dev/BASELINE.md` and `dev/COVERAGE.md`, and PhysX integration details in `dev/PHYSX.md`.
