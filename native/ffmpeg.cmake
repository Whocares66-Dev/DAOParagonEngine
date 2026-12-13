# Standalone, LGPL-only static FFmpeg 7.1.2 built with Bink video/audio decoding alone
# (demuxer=bink, decoders=bink,binkaudio_rdft,binkaudio_dct, protocol=file) — matching
# Windows' native/vcpkg-ports/ffmpeg configuration so macOS/Linux binaries link libavformat,
# libavcodec, and libavutil statically with zero external dylib dependencies.
include(ExternalProject)
include(ProcessorCount)

ProcessorCount(_ffmpeg_jobs)
if(NOT _ffmpeg_jobs OR _ffmpeg_jobs LESS 1)
    set(_ffmpeg_jobs 4)
endif()

set(_ffmpeg_configure_args
    "--prefix=${CMAKE_INSTALL_PREFIX}"
    "--enable-static"
    "--disable-shared"
    "--enable-pic"
    "--disable-doc"
    "--disable-programs"
    "--disable-network"
    "--disable-debug"
    "--disable-autodetect"
    "--disable-everything"
    "--disable-avdevice"
    "--disable-avfilter"
    "--disable-swscale"
    "--disable-swresample"
    "--enable-avcodec"
    "--enable-avformat"
    "--enable-avutil"
    "--enable-demuxer=bink"
    "--enable-decoder=bink,binkaudio_rdft,binkaudio_dct"
    "--enable-protocol=file"
    "--disable-x86asm"
    "--cc=${CMAKE_C_COMPILER}"
)

if(APPLE)
    if(CMAKE_OSX_ARCHITECTURES)
        set(_ffmpeg_arch "${CMAKE_OSX_ARCHITECTURES}")
    else()
        set(_ffmpeg_arch "${CMAKE_SYSTEM_PROCESSOR}")
    endif()
    list(APPEND _ffmpeg_configure_args "--target-os=darwin" "--arch=${_ffmpeg_arch}")
    if(NOT _ffmpeg_arch STREQUAL CMAKE_HOST_SYSTEM_PROCESSOR)
        list(APPEND _ffmpeg_configure_args "--enable-cross-compile")
    endif()
    set(_ffmpeg_cflags "-arch ${_ffmpeg_arch} -ffile-prefix-map=${CMAKE_BINARY_DIR}=/ffmpeg-build")
    if(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL "")
        string(APPEND _ffmpeg_cflags " -ffile-prefix-map=$ENV{HOME}=/build")
    endif()
    set(_ffmpeg_ldflags "-arch ${_ffmpeg_arch}")
    if(CMAKE_OSX_DEPLOYMENT_TARGET)
        string(APPEND _ffmpeg_cflags " -mmacosx-version-min=${CMAKE_OSX_DEPLOYMENT_TARGET}")
        string(APPEND _ffmpeg_ldflags " -mmacosx-version-min=${CMAKE_OSX_DEPLOYMENT_TARGET}")
    endif()
    if(CMAKE_OSX_SYSROOT)
        string(APPEND _ffmpeg_cflags " -isysroot ${CMAKE_OSX_SYSROOT}")
        string(APPEND _ffmpeg_ldflags " -isysroot ${CMAKE_OSX_SYSROOT}")
    endif()
    list(APPEND _ffmpeg_configure_args
        "--extra-cflags=${_ffmpeg_cflags}"
        "--extra-ldflags=${_ffmpeg_ldflags}"
    )
elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    list(APPEND _ffmpeg_configure_args "--target-os=linux" "--enable-pthreads")
    if(CMAKE_SYSTEM_PROCESSOR)
        list(APPEND _ffmpeg_configure_args "--arch=${CMAKE_SYSTEM_PROCESSOR}")
    endif()
endif()

ExternalProject_Add(paragon_ffmpeg
    URL https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/refs/tags/n7.1.2
    URL_HASH SHA256=8cb1bb8cfa9aeae13279b4da42ae8307ae6777456d4270f2e603c95aa08ca8ef
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE
    PREFIX "${CMAKE_CURRENT_BINARY_DIR}/ffmpeg-ep"
    CONFIGURE_COMMAND <SOURCE_DIR>/configure ${_ffmpeg_configure_args}
    BUILD_COMMAND make -j${_ffmpeg_jobs}
    INSTALL_COMMAND make install
    BUILD_BYPRODUCTS
        "${CMAKE_INSTALL_PREFIX}/lib/libavformat.a"
        "${CMAKE_INSTALL_PREFIX}/lib/libavcodec.a"
        "${CMAKE_INSTALL_PREFIX}/lib/libavutil.a"
)

ExternalProject_Get_Property(paragon_ffmpeg SOURCE_DIR)
install(FILES "${SOURCE_DIR}/COPYING.LGPLv2.1" DESTINATION licenses RENAME FFmpeg-LGPL-2.1.txt)
