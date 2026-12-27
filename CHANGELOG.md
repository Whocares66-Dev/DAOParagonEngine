# Changelog

## Unreleased

- **Vanilla console UI:** Controller mode plays the Xbox 360 game's own interface files, Awakening's and the DLC campaigns' included. Install them again as [CONTROLLER.md](docs/CONTROLLER.md) says; the *Ferelden on the Couch* files are no longer used. (#662)

## 0.2.0

- **Linux support:** Native 64-bit Vulkan build for X11 and Wayland, with automatic Steam (including Flatpak, Snap, and Steam Deck) and Heroic GOG install detection.
- **Native controller support & console UI:** Full controller support across Windows, macOS, and Linux with console UI, Paragon Options/Mods menus, and seamless keyboard/mouse hot-switching.
- **WASM modding & bundled mods:** Parallel WebAssembly modding runtime and in-game Mods UI, shipping **Turn-Based Combat** and **Photo Cam** (disabled by default).
- **PBR & parallax height maps:** Optional PBR materials and parallax height maps for terrain, walls, and props.
- **Detailed Stats:** Mod-aware ability and item formula breakdowns in tooltips.
- **Graphics & display:** Optical daytime sun lens flare, ultrawide fullscreen aspect-ratio and dialog flicker fixes, and VFX/helmet/paperdoll parity fixes.
- **Localization & QoL:** 9-locale UI and Scaleform font support, launcher locale selector, Tap-to-Highlight, Skip intro movies, DPI-scaled custom cursors, and process/device stats overlay.
- **Performance:** Major 4K/GPU and UI optimizations (specialized vanilla/PBR shaders, MetalFX compression preservation, GPU Bink conversion, point-shadow culling, GTAO and UI overlay caching, faster UI/font loading).
- **Compatibility & fixes:** Disabled Vulkan bindless materials by default on AMD GPUs, direct `DragonAge.ini` settings persistence, and animation, look-at, audio, and save-loading fixes.

## 0.1.0

Initial release.
