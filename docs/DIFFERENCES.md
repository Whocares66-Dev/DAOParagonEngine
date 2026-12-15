# Differences Between Paragon and Vanilla Dragon Age: Origins

This document records intentional differences between Paragon and the original 2009 Dragon Age: Origins engine. Unintentional behavioral discrepancies are tracked as bugs rather than listed here.

## Graphics

- **16-bit floating-point linear HDR rendering pipeline**: Vanilla Dragon Age: Origins renders in Direct3D 9 into 8-bit-per-channel gamma-encoded buffers, clamping bright values at `1.0` and performing lighting and blending in gamma space. Paragon renders the 3D scene into 16-bit floating-point (`Rgba16Float`) linear HDR targets using a pure power-law `γ = 2.2` working transfer (preserving `albedo * lightmap` parity into deep shadows without IEC sRGB's linear toe crush while keeping headroom above `1.0` for lighting, bloom, depth of field, ambient occlusion, and highlight roll-off). Authored-space spell particles, reticles, and character highlights are composited in a dedicated half-float authored-space pass at their original draw order so vanilla blend density is preserved without clipping HDR highlights, before converting to display-referred IEC sRGB or HDR output at the end of the frame.
- **Native HDR display output**: Paragon supports native HDR display output (`Rgba16Float` extended-range Metal, DXGI scRGB, and Wayland linear surfaces) with automatic display headroom detection and SDR white-level alignment for UI and movies. Controlled via **Options → Paragon → Graphics → HDR Output** (enabled by default on capable displays; automatically falls back to SDR otherwise).
- **No per-mesh dynamic light-slot cap & practical point-light shadows**: Vanilla restricts dynamic point lights to small per-mesh shader slots, causing lights to pop on/off across chunk seams and leaving terrain and foliage unlit by many nearby lights. Paragon evaluates dynamic scene lights per pixel via a shared GPU light buffer across world geometry, terrain, and foliage, and casts dynamic 1024×1024 cube shadow maps from up to 4 dominant nearby indoor/night practical lights (campfires, braziers, torches).
- **Upgraded directional sun shadows**: Three texel-stabilized 2048×2048 shadow cascades (14 m / 42 m / 105 m base reaches, scaled with LOD Distance and tactical zoom, with smooth cascade overlap and per-cascade texel-scaled normal-offset bias) using 16-tap Vogel-disk hardware PCF, true outdoor sun elevation (lifting vanilla's 50° sun-angle clamp), and dynamic shadow casting from characters, simulated cloth (banners, flags, tent cloth), alpha-tested SpeedTree foliage, near grass, opaque outdoor architecture, and terrain chunks. Within cascade reach on sunlit outdoor levels, real-time shadows replace BioWare's low-resolution baked lightmap sun-shadow channel (`lightmap.a`), eliminating chunk-border shadow seams while preserving baked RGB indirect bounce and smoothly blending back to baked shadows beyond cascade reach or when shadows are disabled.
- **SpeedTree canopy character shading**: BioWare's baked room light probes did not capture SpeedTree foliage, leaving characters brightly lit beneath dense tree canopies. Paragon computes dynamic SpeedTree canopy irradiance and direct-sun occlusion for characters while preserving ground bounce and authored character fills.
- **Screen-Space Water Reflections (SSR)**: Water and flowing-water shaders ray-march real-time screen-space reflections against the linear HDR opaque scene and depth buffer, smoothly falling back to DAO's room probe cubemap on screen edges or misses (`PARAGON_SSR`, enabled by default).
- **Toggleable modern graphics enhancements (`Options → Paragon → Graphics`)**: Configurable live in-game (and via `PARAGON_*` environment variables for direct A/B comparison against vanilla):
  - **LOD Distance** (`1x`, `2x` default, `4x`, `8x`, `Max`): Unified distance multiplier across SpeedTree foliage, creatures, and exterior chunk-tile static models.
  - **Ambient Occlusion (XeGTAO)**: Multi-pass cosine-weighted horizon-based ambient occlusion on the main 3D depth buffer (MSAA-compatible, with emissive protection).
  - **Sun Shafts**: Half-resolution radial volumetric sunlight shafts with bilateral depth-aware upsampling and Mie forward scattering.
  - **Anisotropic Filtering**: Up to 16× anisotropic texture filtering across 2D mipmapped world, character, and terrain textures.
  - **Normal-Map Relief & Specular AA**: Modulates baked lightmaps and per-vertex ambient probes with tangent-space normal-map tilt and widens grazing specular lobes (Tokuyoshi–Kaplanyan) to reduce specular aliasing.
  - **HDR Bloom**: Energy-conserving mipchain bloom (`Vanilla`, `Natural`, `Highlights`) running in linear HDR prior to DAO color grading, replacing vanilla's 7-tap `DABloom`.
  - **SMAA**: Post-process Subpixel Morphological Anti-Aliasing (`High`) smoothing alpha-tested foliage, hair cards, and specular edges after tonemapping.
  - **Sharpening (CAS)**: AMD FidelityFX Contrast-Adaptive Sharpening applied after anti-aliasing and before the Flash UI.

## Loading, Saving, & Importing

- **Cross-campaign resource & talk-table lookup for character imports**: In vanilla DAO, importing a character into a standalone DLC (e.g., *Awakening*, *Golems of Amgarrak*, *Witch Hunt*) only resolves `.uti` item templates and `.tlk` strings within the active campaign's resource tree, causing items from Origins, other DLCs, or custom modules to lose their templates, visuals, or localized names. Paragon searches the active campaign, add-ins, and overrides first, and on a miss falls back across enabled inactive campaigns, add-ins, offers, and custom modules/packages (`read_with_campaign_fallback` and `fallback_talk_table_stems`) so imported items resolve cleanly across campaigns.
- **Merged M2DA reads by default**: Multi-worksheet `.gda` tables (appearances, items, sounds, area data, etc.) are read through merged views by default rather than single-file lookups that can miss DLC or mod extension rows.
- **No 500-slot manual save limit**: Vanilla caps manual saves at 500 slots (`Slot_1`–`Slot_500`). Paragon removes this cap so manual save slots are unbounded.
- **Dedicated Paragon save storage with vanilla save compatibility**: Paragon reads existing vanilla saves and keeps the original `.das` save format, while writing its own saves to a Paragon-managed directory on Windows/Linux (or `PARAGON_SAVES`, and `~/Documents/BioWare/Dragon Age/Characters/` on macOS) to avoid overwriting an existing vanilla save collection.
- **Mod co-save support**: Save slots support an accompanying `ModCoSave` payload so native Paragon mods can persist structured state alongside standard `.das` files without breaking compatibility with the vanilla save format.
- **Readiness-gated save screenshots & asynchronous save opening**: Save thumbnails wait until the active area is fully loaded and rendered before capturing, avoiding blank/mid-load thumbnails, and save files open asynchronously on the loading screen.

## Gameplay & UI

- **Controlled character tactics**: Vanilla never executes tactics on the currently player-controlled party member. Paragon adds an optional **Options → Paragon → Gameplay → Controlled character tactics** toggle (off by default) allowing combat tactics to run automatically on the controlled character as well.
- **Native Paragon Options tab**: Adds a **Paragon** tab inside the in-game Options menu (persisted to `paragon.ini` with live updates and per-tab Restore Defaults) housing Paragon's graphics/gameplay settings and any options registered by native mods.

## Platform, Architecture, & Modding

- **64-bit native & cross-platform**: Vanilla DAO is a 32-bit Windows DirectX 9 executable subject to 2–4 GB address-space limits. Paragon is a 64-bit native Rust application on Bevy 0.20 targeting macOS (Metal), Windows (DX12/Vulkan), and Linux (Vulkan/Wayland/X11).
- **Modern middleware replacements**:
  - **UI**: Runs the game's original Scaleform `.gfx` Flash interfaces on [Ruffle](https://ruffle.rs) instead of legacy Scaleform GFx.
  - **Video**: Decodes Bink (`.bik`) cinematics via FFmpeg instead of proprietary Bink libraries.
  - **Physics**: Runs on modern NVIDIA PhysX 5 rather than legacy 32-bit Ageia PhysX 2.8.
- **Native Bevy ECS modding API**: Alongside traditional DAO `override/` files, ERF/RIM packages, add-ins, and DAScript `.ncs` scripts, Paragon exposes `paragon-engine` and `paragon-plugin` so native Rust mods can hook directly into Bevy ECS stages, typed gameplay events, rendering, input, camera, UI options, runtime virtual asset overlays, and co-saves (see [modding.md](modding.md)).
