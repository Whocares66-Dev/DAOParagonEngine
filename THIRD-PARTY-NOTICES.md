# Third-party notices

Paragon is GPL-3.0-or-later (`LICENSE`). It links or builds on the software below, each under its own licence, which is GPL-compatible. No file of the game is in this repository.

## FFmpeg

- What: FFmpeg's libavformat, libavcodec and libavutil, linked statically into Paragon's native shim (`native/video.cpp`) to play the game's Bink movies (`.bik`).
- Version: 7.1.2 (release tag `n7.1.2`).
- Licence: GNU Lesser General Public License, version 2.1 or later (LGPL-2.1-or-later); the text is `licenses/LGPL-2.1.txt`, FFmpeg's own `COPYING.LGPLv2.1`. As FFmpeg's `LICENSE.md` says, "Most files in FFmpeg are under the GNU Lesser General Public License version 2.1 or later (LGPL v2.1+) ... In combination the LGPL v2.1+ applies to FFmpeg." This build has no GPL part (no `--enable-gpl`, no `--enable-version3`, no `--enable-nonfree`, no libpostproc, no external library). Combined with Paragon, the GPL applies to the whole, as the LGPL's section 3 allows.
- Copyright: the FFmpeg developers (https://ffmpeg.org/about.html, `CREDITS` in the source). The parts Paragon uses carry the notices of their authors: the Bink demuxer, `libavformat/bink.c`, Copyright (c) 2008-2010 Peter Ross and (c) 2009 Daniel Verkamp; the Bink video decoder, `libavcodec/bink.c`, Copyright (c) 2009 Konstantin Shishkov and (c) 2011 Peter Ross; the Bink audio decoders, `libavcodec/binkaudio.c`, Copyright (c) 2007-2011 Peter Ross and (c) 2009 Daniel Verkamp; and the libraries' other files theirs, among them Fabrice Bellard and Michael Niedermayer. FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project.
- Source: the upstream release, https://github.com/FFmpeg/FFmpeg at tag `n7.1.2` (https://ffmpeg.org/releases/ffmpeg-7.1.2.tar.xz; project site https://ffmpeg.org), unmodified except for the patches of vcpkg's own `ffmpeg` port (build fixes for MSVC; listed in `native/vcpkg-ports/ffmpeg/`, `0*.patch`). Paragon does not patch FFmpeg's code otherwise.
- Build: on Windows, `native/vcpkg-ports/ffmpeg/` is vcpkg's `ffmpeg` port at the registry baseline `native/vcpkg-configuration.json` pins (port version 7.1.2#3), used as an overlay port with the configuration cut to what Bink playback uses; on macOS and Linux, `native/ffmpeg.cmake` builds the same minimal static LGPL configuration directly from the upstream `n7.1.2` source tarball. The configure flags beyond the platform defaults (`--enable-pic --disable-doc --disable-autodetect`, `--enable-avcodec --enable-avformat --enable-avutil --disable-avdevice --disable-avfilter --disable-swresample --disable-swscale`, and all external libraries disabled):

  ```
  --disable-everything --disable-programs --disable-network --disable-debug
  --enable-demuxer=bink --enable-decoder=bink,binkaudio_rdft,binkaudio_dct --enable-protocol=file
  ```

  On Windows, the full list the build used is in vcpkg's `buildtrees/ffmpeg/build-*-config.log`. To change or replace the library: edit the overlay port (or `native/ffmpeg.cmake`) and rebuild, or point the build at another FFmpeg 7.x of the same licence; Paragon's source is complete and public, so relinking is possible.

## NVIDIA PhysX SDK (native queries and character controller)

- What: CPU geometry queries, triangle-mesh cooking, standalone BVHs and the SDK capsule character controller, linked statically through `native/physx_queries.cpp`. The controller uses the CPU core/scene, extensions and PVD support libraries; gameplay rigid-body simulation is not stepped and no PVD connection is opened. No CUDA, GPU binaries or Omniverse runtime is linked.
- Version: 5.9.1 (based on upstream release `110.3-omni-and-physx-5.9.1`), built from our fork `Whocares66-Dev/PhysX` branch `dao-paragon` (upstream 5.9.1 plus macOS arm64 build fixes listed in `PARAGON.md`).
- Licence: Apache-2.0, as specified by this revision's `physx/LICENSE.md` and SDK source headers (the repository root has a separate BSD text). The complete SDK license is `licenses/PhysX-Apache-2.0.txt`, also installed into the native install's `licenses/` directory.
- Copyright: (c) 2008-2026 NVIDIA CORPORATION & AFFILIATES; SDK files also retain (c) 2001-2004 NovodeX AG and (c) 2004-2008 AGEIA Technologies, Inc., where present in upstream headers and source.
- Source: https://github.com/Whocares66-Dev/PhysX/tree/dao-paragon (forked from https://github.com/NVIDIA-Omniverse/PhysX). `native/physx.cmake` pins the archive's commit and SHA-256 and disables GPU projects, snippets and PVD runtime builds. Our adapter and build integration are separate from upstream source.

## SDL (controllers)

- What: Simple DirectMedia Layer 3, its gamepad support alone, linked statically and called from `crates/paragon-native/src/gamepad.rs` to read controllers. `native/sdl3.cmake` turns its window, sound, renderer, camera, sensor and haptic subsystems off.
- Version: 3.4.22 (release tag `release-3.4.22`), unmodified.
- Licence: zlib; the text is `licenses/SDL3-Zlib.txt`, SDL's own `LICENSE.txt`, also installed into the native prebuilt's `licenses/` directory. SDL includes HIDAPI, Copyright (c) 2009 Alan Ott, Signal 11 Software, taken under its original licence (`src/hidapi/LICENSE-orig.txt`): use for any reason while the source files keep their copyright notice.
- Copyright: (C) 1997-2026 Sam Lantinga.
- Source: https://github.com/libsdl-org/SDL at tag `release-3.4.22`; `native/sdl3.cmake` pins the archive and its SHA-256.

## AMD FidelityFX SDK (FSR 3.1 upscaling)

- What: AMD FidelityFX Super Resolution 3.1.4 upscaler (`ffx_fsr3upscaler`) and its Vulkan backend (`ffx_backend_vk`), compiled from source by `native/fsr3.cmake` and linked statically through `native/fsr3.cpp` when building on Windows or Linux with the Vulkan SDK installed. Only the temporal upscaler and RCAS sharpening passes are compiled (frame generation and swapchain replacement are excluded).
- Version: 1.1.4 (release tag `v1.1.4`, FSR 3.1.4).
- Licence: MIT, compatible with the GPL-3.0-or-later whole. The SDK's `LICENSE.txt` is installed into the native prebuilt's `licenses/FidelityFX-MIT.txt` directory.
- Copyright: (c) 2024 Advanced Micro Devices, Inc.
- Source: https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK at tag `v1.1.4` (`native/fsr3.cmake` pins the tarball URL and SHA-256). Paragon does not patch upstream FidelityFX source.

## Apple MetalFX (macOS upscaling)

- What: Apple's system `MetalFX.framework` (`MTLFXTemporalScaler`), dynamically linked at runtime on macOS 13+ through the MIT/Apache-2.0 `objc2-metal-fx` Rust bindings. Permitted under GPL-3.0's System Libraries exception; no Apple binary or SDK code is distributed in this repository.

## Ruffle

- What: the Flash player, as a git dependency of `crates/paragon-gui` (the `gui` feature), played over Bevy's wgpu device to show the game's `.gfx` interface movies. Paragon uses our fork, https://github.com/Whocares66-Dev/ruffle at the revision `Cargo.toml` names, of upstream https://github.com/ruffle-rs/ruffle.
- Licence: MIT or Apache-2.0, at the user's option (Paragon takes it as MIT/Apache-2.0 under the GPL-3.0-or-later whole). Copyright (c) 2018-2022 Ruffle LLC and Ruffle contributors. The licence texts are `LICENSE.md` in the fork's root, and in each crate Cargo fetches.

## winit

- What: the windowing library under Bevy, version 0.30.13, patched (a monitor that is gone answers defaults instead of panicking, #221) and wired in by `[patch.crates-io]` as a git dependency on our fork, https://github.com/Whocares66-Dev/winit, branch `paragon-0.30.13` at the revision `Cargo.toml` names: upstream's `v0.30.13` tag plus one commit, whose `PARAGON.md` lists every change, each marked `// Paragon:`.
- Licence: Apache License 2.0, the text is `licenses/Apache-2.0-winit.txt` (winit's own `LICENSE`, also in the fork's root); compatible with the GPL-3.0-or-later whole.
- Copyright: the winit contributors (https://github.com/rust-windowing/winit).
- Source: https://github.com/rust-windowing/winit at `v0.30.13` (the commit crates.io's 0.30.13 was published from), otherwise unmodified.

## Rust crates

Bevy and the other crates Cargo fetches (`Cargo.lock` lists them with their versions) are used under their own licences, which are permissive (mostly MIT or Apache-2.0, at the user's option); each crate's source carries its licence text.

## Artwork and icons

- **Paragon application icon** (`crates/paragon/assets/paragon_icon.png`, `crates/paragon/assets/paragon.ico`): derived from the dwarven Paragon statue image on the Dragon Age Wiki (https://dragonage.fandom.com/wiki/Paragon), cropped and stylized into a square icon focused on the statue's head and torso. Dragon Age Wiki content is made available under the Creative Commons Attribution-ShareAlike 3.0 Unported licence (CC-BY-SA 3.0); the underlying *Dragon Age: Origins* statue design and intellectual property belong to BioWare / Electronic Arts. No game asset file is included in this repository.
