# Third-party notices

Paragon is GPL-3.0-or-later (`LICENSE`). It links or builds on the software below, each under its own licence, which is GPL-compatible. No file of the game is in this repository.

## FFmpeg

- What: FFmpeg's libavformat, libavcodec and libavutil, linked statically into Paragon's native shim (`native/video.cpp`) to play the game's Bink movies (`.bik`).
- Version: 7.1.2 (release tag `n7.1.2`).
- Licence: GNU Lesser General Public License, version 2.1 or later (LGPL-2.1-or-later); the text is `licenses/LGPL-2.1.txt`, FFmpeg's own `COPYING.LGPLv2.1`. As FFmpeg's `LICENSE.md` says, "Most files in FFmpeg are under the GNU Lesser General Public License version 2.1 or later (LGPL v2.1+) ... In combination the LGPL v2.1+ applies to FFmpeg." This build has no GPL part (no `--enable-gpl`, no `--enable-version3`, no `--enable-nonfree`, no libpostproc, no external library). Combined with Paragon, the GPL applies to the whole, as the LGPL's section 3 allows.
- Copyright: the FFmpeg developers (https://ffmpeg.org/about.html, `CREDITS` in the source). The parts Paragon uses carry the notices of their authors: the Bink demuxer, `libavformat/bink.c`, Copyright (c) 2008-2010 Peter Ross and (c) 2009 Daniel Verkamp; the Bink video decoder, `libavcodec/bink.c`, Copyright (c) 2009 Konstantin Shishkov and (c) 2011 Peter Ross; the Bink audio decoders, `libavcodec/binkaudio.c`, Copyright (c) 2007-2011 Peter Ross and (c) 2009 Daniel Verkamp; and the libraries' other files theirs, among them Fabrice Bellard and Michael Niedermayer. FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project.
- Source: the upstream release, https://github.com/FFmpeg/FFmpeg at tag `n7.1.2` (https://ffmpeg.org/releases/ffmpeg-7.1.2.tar.xz; project site https://ffmpeg.org), unmodified except for the patches of vcpkg's own `ffmpeg` port (build fixes for MSVC; listed in `native/vcpkg-ports/ffmpeg/`, `0*.patch`). Paragon does not patch FFmpeg's code otherwise.
- Build: `native/vcpkg-ports/ffmpeg/` is vcpkg's `ffmpeg` port at the registry baseline `native/vcpkg-configuration.json` pins (port version 7.1.2#3), used as an overlay port, with the configuration cut to what Bink playback uses. The configure flags it passes, beyond the port's own (`--enable-pic --disable-doc --enable-runtime-cpudetect --disable-autodetect --target-os=win32 --enable-w32threads --toolchain=msvc`, `--enable-avcodec --enable-avformat --disable-avdevice --disable-avfilter --disable-swresample --disable-swscale --disable-postproc` and the `--disable-` of every external library):

  ```
  --disable-everything --disable-programs --disable-network --disable-debug
  --enable-demuxer=bink --enable-decoder=bink,binkaudio_rdft,binkaudio_dct --enable-protocol=file
  ```

  The full list the build used is in vcpkg's `buildtrees/ffmpeg/build-*-config.log`. To change or replace the library: edit the overlay port and rebuild (`cmake -S native -B build/native`), or point the build at another FFmpeg 7.x of the same licence; Paragon's source is complete and public, so relinking is possible.

## DirectXTex

- What: Microsoft's DirectXTex texture library, from vcpkg (port `directxtex`, release 2025-10-27), linked statically into the native shim for the game's DDS textures.
- Licence: MIT. Copyright (c) Microsoft Corporation.
- Source: https://github.com/microsoft/DirectXTex

```
MIT License

Copyright (c) Microsoft Corporation.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## NVIDIA PhysX SDK (native queries and character controller)

- What: CPU geometry queries, triangle-mesh cooking, standalone BVHs and the SDK capsule character controller, linked statically through `native/physx_queries.cpp`. The controller uses the CPU core/scene, extensions and PVD support libraries; gameplay rigid-body simulation is not stepped and no PVD connection is opened. No CUDA, GPU binaries or Omniverse runtime is linked.
- Version: 5.9.1, release `110.3-omni-and-physx-5.9.1`, commit `4f5f47733d72bc0966af6b1e469eb76acbae7d69`.
- Licence: Apache-2.0, as specified by this revision's `physx/LICENSE.md` and SDK source headers (the repository root has a separate BSD text). The complete SDK license is `licenses/PhysX-Apache-2.0.txt`, also installed into the native install's `licenses/` directory.
- Copyright: (c) 2008-2026 NVIDIA CORPORATION & AFFILIATES; SDK files also retain (c) 2001-2004 NovodeX AG and (c) 2004-2008 AGEIA Technologies, Inc., where present in upstream headers and source.
- Source: https://github.com/NVIDIA-Omniverse/PhysX/tree/4f5f47733d72bc0966af6b1e469eb76acbae7d69/physx, unmodified. `native/physx.cmake` pins the archive's SHA-256 and disables GPU projects, snippets and PVD runtime builds. Our adapter and build integration are separate from upstream source.

## NVIDIA PhysX (its character controller port)

- What: the character controller's move, ported to Rust in `crates/paragon/src/ground/controller.rs`: `SweepTest::moveCharacter`, `SweepTest::doSweepTest`, `collisionResponse` and `computeReflexionVector` of `physx/source/physxcharacterkinematic/src/CctCharacterController.cpp`, `decomposeVector` and `testSlope` of its `CctUtils.h`, and `Controller::move`'s second run and other controllers as obstacles; changed where Dragon Age's own PhysX 2.8 behaves otherwise (the file's head lists each). This earlier BSD-licensed port is distinct from the Apache-licensed SDK dependency above.
- Licence: BSD 3-Clause (`LICENSE.md` in PhysX's root). Copyright (c) 2008-2025, NVIDIA Corporation.
- Source: https://github.com/NVIDIA-Omniverse/PhysX at commit b97365c6ddb32fda8469bc788ec18024862b0368.

```
BSD 3-Clause License

Copyright (c) 2008-2025, NVIDIA Corporation
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

 * Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
   
 * Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.
   
 * Neither the name of NVIDIA CORPORATION nor the names of its
   contributors may be used to endorse or promote products derived
   from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS "AS IS" AND ANY
EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY
OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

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
