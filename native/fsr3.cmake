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
    message(STATUS "paragon_fsr3: Vulkan SDK not found; skipping FSR 3.1 native build")
    file(WRITE "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" "disabled\n")
    install(FILES "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" DESTINATION .)
    return()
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

if(NOT WIN32 OR NOT EXISTS "${_ffx_sc}")
    message(STATUS "paragon_fsr3: FidelityFX_SC.exe requires Windows; skipping FSR 3.1 native build")
    file(WRITE "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" "disabled\n")
    install(FILES "${CMAKE_BINARY_DIR}/fsr3_disabled.txt" DESTINATION .)
    return()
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
            COMMAND "${_ffx_sc}" ${_ffx_sc_base_args}
                "-name=${_stem}${_suffix}"
                "-DFFX_HALF=${_half}"
                "-output=${_ffx_shader_out}"
                "${_shader}"
            WORKING_DIRECTORY "${_ffx_sdk}/tools/binary_store"
            DEPENDS "${_shader}"
            DEPFILE "${_out_hdr}.d"
            COMMENT "Compiling FSR 3.1 shader ${_stem}${_suffix}"
        )
        list(APPEND _ffx_shader_outputs "${_out_hdr}")
    endforeach()
endforeach()

add_custom_target(paragon_ffx_fsr3_shaders DEPENDS ${_ffx_shader_outputs})

add_library(paragon_ffx_fsr3 STATIC
    "${_ffx_shared}/ffx_assert.cpp"
    "${_ffx_shared}/ffx_breadcrumbs_list.cpp"
    "${_ffx_shared}/ffx_message.cpp"
    "${_ffx_shared}/ffx_object_management.cpp"
    "${_ffx_components}/fsr3upscaler/ffx_fsr3upscaler.cpp"
    "${_ffx_backends}/shared/ffx_shader_blobs.cpp"
    "${_ffx_backends}/shared/blob_accessors/ffx_fsr3upscaler_shaderblobs.cpp"
    "${_ffx_vk}/ffx_vk.cpp"
)
add_dependencies(paragon_ffx_fsr3 paragon_ffx_fsr3_shaders)
target_compile_features(paragon_ffx_fsr3 PRIVATE cxx_std_17)
target_compile_definitions(paragon_ffx_fsr3 PRIVATE
    FFX_FSR3UPSCALER
    _UNICODE
    UNICODE
    _DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR
    NOMINMAX
    WIN32_LEAN_AND_MEAN
)
if(MSVC)
    target_compile_options(paragon_ffx_fsr3 PRIVATE /W3 /GR- /utf-8 /wd4100 /wd4189 /wd4244 /wd4267 /wd4458)
endif()
target_include_directories(paragon_ffx_fsr3 PRIVATE
    "${_ffx_include}"
    "${_ffx_shared}"
    "${_ffx_backends}/shared"
    "${_ffx_components}"
    "${_ffx_shader_out}"
)
target_link_libraries(paragon_ffx_fsr3 PRIVATE Vulkan::Vulkan)

install(TARGETS paragon_ffx_fsr3 ARCHIVE DESTINATION lib)
install(DIRECTORY "${_ffx_include}/FidelityFX" DESTINATION include)
install(FILES "${_ffx_sdk}/LICENSE.txt" DESTINATION licenses RENAME FidelityFX-MIT.txt)
file(WRITE "${CMAKE_BINARY_DIR}/fsr3_enabled.txt" "enabled\n")
install(FILES "${CMAKE_BINARY_DIR}/fsr3_enabled.txt" DESTINATION .)
