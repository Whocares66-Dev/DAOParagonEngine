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

## Ruffle

- What: the Flash player, as a git dependency of `crates/paragon-gui` (the `gui` feature), played over Bevy's wgpu device to show the game's `.gfx` interface movies. Paragon uses our fork, https://github.com/Whocares66-Dev/ruffle at the revision `Cargo.toml` names, of upstream https://github.com/ruffle-rs/ruffle.
- Licence: MIT or Apache-2.0, at the user's option (Paragon takes it as MIT/Apache-2.0 under the GPL-3.0-or-later whole). Copyright (c) 2018-2022 Ruffle LLC and Ruffle contributors. The licence texts are `LICENSE.md` in the fork's root, and in each crate Cargo fetches.

## Rust crates

Bevy and the other crates Cargo fetches (`Cargo.lock` lists them with their versions) are used under their own licences, which are permissive (mostly MIT or Apache-2.0, at the user's option); each crate's source carries its licence text.
