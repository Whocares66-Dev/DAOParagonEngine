# Standalone, MIT-licensed AMD FidelityFX FSR 3.1.4 Upscaler (Vulkan backend only)
# from GPUOpen-LibrariesAndSDKs/FidelityFX-SDK v1.1.4.
#
# Built once per target+toolchain key into ../native-build/fsr3-<target>-<key>.
# Only the 8 C++ host/Vulkan backend files and 10 FSR 3.1.4 Upscaler GLSL compute
# shaders are compiled (no DX12, no samples, no frame-interpolation swapchain).
include(FetchContent)
if(POLICY CMP0169)
    cmake_policy(SET CMP0169 OLD)
endif()

find_package(Vulkan QUIET)
if(NOT Vulkan_FOUND)
    message(STATUS "paragon_fsr3: Vulkan SDK/headers not found; skipping FSR 3.1 native build")
    file(WRITE "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" "disabled\n")
    install(FILES "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" DESTINATION .)
    return()
endif()

if(NOT WIN32)
    find_program(_ffx_glslang NAMES glslangValidator glslang)
    if(NOT _ffx_glslang)
        message(STATUS "paragon_fsr3: glslangValidator not found (install glslang-tools or Vulkan SDK); skipping FSR 3.1 native build")
        file(WRITE "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" "disabled\n")
        install(FILES "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" DESTINATION .)
        return()
    endif()
endif()

FetchContent_Declare(paragon_ffx
    URL https://codeload.github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tar.gz/refs/tags/v1.1.4
    URL_HASH SHA256=25c46398a656150397597f78d44bf7cb445e9e177dd116b309bbfdf50d50cc9f
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE
)
FetchContent_Populate(paragon_ffx)

set(_ffx_sdk "${paragon_ffx_SOURCE_DIR}/sdk")
set(_ffx_include "${_ffx_sdk}/include")
set(_ffx_host "${_ffx_include}/FidelityFX/host")
set(_ffx_gpu "${_ffx_include}/FidelityFX/gpu")
set(_ffx_shared "${_ffx_sdk}/src/shared")
set(_ffx_backends "${_ffx_sdk}/src/backends")
set(_ffx_vk "${_ffx_backends}/vk")
set(_ffx_components "${_ffx_sdk}/src/components")
set(_ffx_sc "${_ffx_sdk}/tools/binary_store/FidelityFX_SC.exe")
set(_ffx_posix_dir "${CMAKE_CURRENT_LIST_DIR}/fsr3_posix")

if(WIN32)
    if(NOT EXISTS "${_ffx_sc}")
        message(STATUS "paragon_fsr3: FidelityFX_SC.exe missing from SDK; skipping FSR 3.1 native build")
        file(WRITE "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" "disabled\n")
        install(FILES "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" DESTINATION .)
        return()
    endif()
    set(_ffx_sc_cmd "${_ffx_sc}")
    set(_ffx_sc_workdir "${_ffx_sdk}/tools/binary_store")
    set(_ffx_sc_extra_args "")
    set(_ffx_sc_depends "")
else()
    # Build AMD's FidelityFX_SC natively for the GLSL/Vulkan path using the SDK's own
    # sources (ffx_sc.cpp, glsl_compiler.cpp, MD5, SPIRV-Reflect, tiny-process-library)
    # and the minimal POSIX shims in native/fsr3_posix/.
    # Copy the 5 GLSL-path files into a staging directory so quoted `#include "pch.hpp"`
    # and `#include "hlsl_compiler.h"` resolve to our POSIX shims instead of the Windows
    # headers sitting alongside them in the SDK tree.
    find_package(Threads REQUIRED)
    set(_ffx_sc_dir "${_ffx_sdk}/tools/ffx_shader_compiler")
    set(_ffx_sc_stage "${CMAKE_CURRENT_BINARY_DIR}/ffx_sc_src")
    file(MAKE_DIRECTORY "${_ffx_sc_stage}")
    foreach(_f IN ITEMS ffx_sc.cpp glsl_compiler.cpp glsl_compiler.h compiler.h utils.h)
        configure_file("${_ffx_sc_dir}/src/${_f}" "${_ffx_sc_stage}/${_f}" COPYONLY)
    endforeach()
    # Fix AMD's MD5HashString bug (`snprintf(out_ptr, 32, "%02x", ...)` into an advancing
    # pointer within `char out[33]`), which trips glibc `_FORTIFY_SOURCE` on Linux.
    file(READ "${_ffx_sc_stage}/glsl_compiler.cpp" _ffx_glsl_src)
    string(REPLACE "std::snprintf(out_ptr, 32, \"%02x\"" "std::snprintf(out_ptr, 3, \"%02x\"" _ffx_glsl_src "${_ffx_glsl_src}")
    file(WRITE "${_ffx_sc_stage}/glsl_compiler.cpp" "${_ffx_glsl_src}")
    add_executable(paragon_ffx_sc
        "${_ffx_sc_stage}/ffx_sc.cpp"
        "${_ffx_sc_stage}/glsl_compiler.cpp"
        "${_ffx_sc_dir}/libs/MD5/md5.cpp"
        "${_ffx_sc_dir}/libs/SPIRV-Reflect/spirv_reflect.c"
        "${_ffx_sc_dir}/libs/tiny-process-library/process.cpp"
        "${_ffx_sc_dir}/libs/tiny-process-library/process_unix.cpp"
        "${_ffx_posix_dir}/sc_utils.cpp"
    )
    target_compile_features(paragon_ffx_sc PRIVATE cxx_std_17)
    target_include_directories(paragon_ffx_sc PRIVATE
        "${_ffx_posix_dir}/sc_shims"
        "${_ffx_sc_stage}"
        "${_ffx_sc_dir}/libs/MD5"
        "${_ffx_sc_dir}/libs/SPIRV-Reflect"
        "${_ffx_sc_dir}/libs/tiny-process-library"
    )
    target_compile_options(paragon_ffx_sc PRIVATE -Wno-unused-result -Wno-sign-compare -Wno-format)
    target_link_libraries(paragon_ffx_sc PRIVATE Threads::Threads)

    set(_ffx_sc_cmd $<TARGET_FILE:paragon_ffx_sc>)
    set(_ffx_sc_workdir "${CMAKE_CURRENT_BINARY_DIR}")
    set(_ffx_sc_extra_args "-glslangexe=${_ffx_glslang}")
    set(_ffx_sc_depends paragon_ffx_sc)
endif()

set(_ffx_shader_out "${CMAKE_CURRENT_BINARY_DIR}/ffx_shaders")
file(MAKE_DIRECTORY "${_ffx_shader_out}")

# Match FidelityFX-SDK's CMakeShadersFSR3Upscaler.txt + CMakeCompileFSR3UpscalerShaders.txt
# so every permutation header included by ffx_fsr3upscaler_shaderblobs.cpp is generated.
set(_ffx_sc_base_args
    -reflection -deps=gcc -DFFX_GPU=1
    -DFFX_FSR3UPSCALER_OPTION_UPSAMPLE_SAMPLERS_USE_DATA_HALF=0
    -DFFX_FSR3UPSCALER_OPTION_ACCUMULATE_SAMPLERS_USE_DATA_HALF=0
    -DFFX_FSR3UPSCALER_OPTION_REPROJECT_SAMPLERS_USE_DATA_HALF=1
    -DFFX_FSR3UPSCALER_OPTION_POSTPROCESSLOCKSTATUS_SAMPLERS_USE_DATA_HALF=0
    -DFFX_FSR3UPSCALER_OPTION_UPSAMPLE_USE_LANCZOS_TYPE=2
    -compiler=glslang -e CS --target-env vulkan1.2 -S comp -Os -DFFX_GLSL=1
    "-DFFX_FSR3UPSCALER_OPTION_REPROJECT_USE_LANCZOS_TYPE={0,1}"
    "-DFFX_FSR3UPSCALER_OPTION_HDR_COLOR_INPUT={0,1}"
    "-DFFX_FSR3UPSCALER_OPTION_LOW_RESOLUTION_MOTION_VECTORS={0,1}"
    "-DFFX_FSR3UPSCALER_OPTION_JITTERED_MOTION_VECTORS={0,1}"
    "-DFFX_FSR3UPSCALER_OPTION_INVERTED_DEPTH={0,1}"
    "-DFFX_FSR3UPSCALER_OPTION_APPLY_SHARPENING={0,1}"
    "-I${_ffx_gpu}"
    "-I${_ffx_gpu}/fsr3upscaler"
)

file(GLOB _ffx_fsr3_shaders "${_ffx_vk}/shaders/fsr3upscaler/*.glsl")
set(_ffx_shader_outputs "")
foreach(_shader IN LISTS _ffx_fsr3_shaders)
    get_filename_component(_stem "${_shader}" NAME_WE)
    foreach(_variant IN ITEMS
        ":0"
        "_wave64:0"
        "_16bit:1"
        "_wave64_16bit:1"
    )
        string(REPLACE ":" ";" _parts "${_variant}")
        list(GET _parts 0 _suffix)
        list(GET _parts 1 _half)
        set(_out_hdr "${_ffx_shader_out}/${_stem}${_suffix}_permutations.h")
        add_custom_command(
            OUTPUT "${_out_hdr}"
            COMMAND "${_ffx_sc_cmd}" ${_ffx_sc_extra_args} ${_ffx_sc_base_args}
                "-name=${_stem}${_suffix}"
                "-DFFX_HALF=${_half}"
                "-output=${_ffx_shader_out}"
                "${_shader}"
            WORKING_DIRECTORY "${_ffx_sc_workdir}"
            DEPENDS "${_shader}" ${_ffx_sc_depends}
            DEPFILE "${_out_hdr}.d"
            COMMENT "Compiling FSR 3.1 shader ${_stem}${_suffix}"
        )
        list(APPEND _ffx_shader_outputs "${_out_hdr}")
    endforeach()
endforeach()

add_custom_target(paragon_ffx_fsr3_shaders DEPENDS ${_ffx_shader_outputs})

# Patch AMD FidelityFX-SDK v1.1.4's `findMemoryTypeIndex` in `ffx_vk.cpp`:
# On UMA / integrated GPUs (e.g., Steam Deck, ROG Ally Z1 Extreme), ReBAR-only heaps, and
# software Vulkan (Lavapipe), every `DEVICE_LOCAL` memory type can also carry `HOST_VISIBLE`.
# The upstream loop skips `HOST_VISIBLE` whenever `DEVICE_LOCAL` alone is requested, leaving
# `bestCandidate == UINT32_MAX` and failing `CreateResourceVK` with `FFX_ERROR_BACKEND_API_ERROR`.
# Prefer a non-host-visible heap when present, but fall back to host-visible device-local memory.
set(_ffx_vk_patched "${CMAKE_CURRENT_BINARY_DIR}/ffx_vk_patched.cpp")
file(READ "${_ffx_vk}/ffx_vk.cpp" _ffx_vk_src)
set(_ffx_vk_old
"            // if just device-local memory is requested, make sure this is the invisible heap to prevent over-subscribing the local heap
            if (requestedProperties == VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT && (memProperties.memoryTypes[i].propertyFlags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT))
                continue;")
set(_ffx_vk_new
"            // if just device-local memory is requested, prefer a non-host-visible heap when available,
            // but fall back to host-visible device-local memory on UMA / ReBAR / software Vulkan devices.
            if (requestedProperties == VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT && (memProperties.memoryTypes[i].propertyFlags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT)) {
                if (bestCandidate == UINT32_MAX) {
                    bestCandidate = i;
                    outProperties = memProperties.memoryTypes[i].propertyFlags;
                }
                continue;
            }")
string(FIND "${_ffx_vk_src}" "${_ffx_vk_old}" _ffx_vk_match_pos)
if(_ffx_vk_match_pos EQUAL -1)
    message(FATAL_ERROR "paragon_fsr3: expected findMemoryTypeIndex pattern not found in ffx_vk.cpp")
endif()
string(REPLACE "${_ffx_vk_old}" "${_ffx_vk_new}" _ffx_vk_src "${_ffx_vk_src}")
file(WRITE "${_ffx_vk_patched}" "${_ffx_vk_src}")

add_library(paragon_ffx_fsr3 STATIC
    "${_ffx_shared}/ffx_assert.cpp"
    "${_ffx_shared}/ffx_breadcrumbs_list.cpp"
    "${_ffx_shared}/ffx_message.cpp"
    "${_ffx_shared}/ffx_object_management.cpp"
    "${_ffx_components}/fsr3upscaler/ffx_fsr3upscaler.cpp"
    "${_ffx_backends}/shared/ffx_shader_blobs.cpp"
    "${_ffx_backends}/shared/blob_accessors/ffx_fsr3upscaler_shaderblobs.cpp"
    "${_ffx_vk_patched}"
)
add_dependencies(paragon_ffx_fsr3 paragon_ffx_fsr3_shaders)
target_compile_features(paragon_ffx_fsr3 PRIVATE cxx_std_17)
target_compile_definitions(paragon_ffx_fsr3 PRIVATE FFX_FSR3UPSCALER)
if(WIN32)
    target_compile_definitions(paragon_ffx_fsr3 PRIVATE
        _UNICODE
        UNICODE
        _DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR
        NOMINMAX
        WIN32_LEAN_AND_MEAN
    )
endif()
if(MSVC)
    target_compile_options(paragon_ffx_fsr3 PRIVATE /W3 /GR- /utf-8 /wd4100 /wd4189 /wd4244 /wd4267 /wd4458)
    set(_ffx_install_include "${_ffx_include}")
else()
    # On Linux, `wchar_t` is 4 bytes (vs. 2 bytes on Windows), which enlarges
    # `FfxFsr3UpscalerContext_Private` beyond the Windows-sized 512 KiB opaque buffer.
    # Stage the public FidelityFX headers into the build tree with a 1 MiB default context
    # size so both `paragon_ffx_fsr3` and `paragon_native` share the exact same ABI.
    set(_ffx_install_include "${CMAKE_CURRENT_BINARY_DIR}/ffx_include")
    file(COPY "${_ffx_include}/FidelityFX" DESTINATION "${_ffx_install_include}")
    file(READ "${_ffx_install_include}/FidelityFX/host/ffx_types.h" _ffx_types_h)
    string(REPLACE "#define FFX_SDK_DEFAULT_CONTEXT_SIZE (1024 * 128)"
                   "#define FFX_SDK_DEFAULT_CONTEXT_SIZE (1024 * 256)"
                   _ffx_types_h "${_ffx_types_h}")
    file(WRITE "${_ffx_install_include}/FidelityFX/host/ffx_types.h" "${_ffx_types_h}")

    target_compile_options(paragon_ffx_fsr3 PRIVATE
        -fPIC
        -include "${_ffx_posix_dir}/ffx_sdk_compat.h"
        -Wno-deprecated-declarations
        -Wno-missing-field-initializers
        -Wno-unused-parameter
        -Wno-unused-variable
        -Wno-sign-compare
        "-ffile-prefix-map=${paragon_ffx_SOURCE_DIR}=/ffx-sdk"
        "-ffile-prefix-map=${CMAKE_CURRENT_BINARY_DIR}=/ffx-build"
        "-ffile-prefix-map=${CMAKE_CURRENT_LIST_DIR}=/paragon-native"
    )
    if(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL "")
        target_compile_options(paragon_ffx_fsr3 PRIVATE "-ffile-prefix-map=$ENV{HOME}=/build")
    endif()
endif()
target_include_directories(paragon_ffx_fsr3 PRIVATE
    "${_ffx_install_include}"
    "${_ffx_shared}"
    "${_ffx_backends}/shared"
    "${_ffx_components}"
    "${_ffx_shader_out}"
)
target_link_libraries(paragon_ffx_fsr3 PRIVATE Vulkan::Vulkan)

install(TARGETS paragon_ffx_fsr3 ARCHIVE DESTINATION lib)
install(DIRECTORY "${_ffx_install_include}/FidelityFX" DESTINATION include)
install(FILES "${_ffx_sdk}/LICENSE.txt" DESTINATION licenses RENAME FidelityFX-MIT.txt)
file(WRITE "${CMAKE_BINARY_DIR}/fsr3_enabled.txt" "enabled\n")
install(FILES "${CMAKE_BINARY_DIR}/fsr3_enabled.txt" DESTINATION .)
