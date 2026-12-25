# paragon_native: Paragon's native C++ runtime helpers (PhysX 5.9.1 collision/CCT queries,
# FFmpeg Bink video decoding, and optional AMD FidelityFX FSR 3.1.4 Vulkan upscaling).
# No DAOLib or DirectXTex dependency.
cmake_minimum_required(VERSION 3.24)
project(paragon_native LANGUAGES CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "paragon_native is built 64-bit, for Paragon")
endif()

set(PHYSX_PREBUILT "" CACHE PATH "The shared folder holding PhysX")
if(NOT EXISTS "${PHYSX_PREBUILT}/include/PxPhysicsAPI.h")
    message(FATAL_ERROR "No PhysX at PHYSX_PREBUILT=${PHYSX_PREBUILT}: crates/paragon-native/build.rs builds it")
endif()

set(physx_libs "")
foreach(component PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking PhysXFoundation)
    list(APPEND physx_libs "${PHYSX_PREBUILT}/lib/${CMAKE_STATIC_LIBRARY_PREFIX}paragon_${component}${CMAKE_STATIC_LIBRARY_SUFFIX}")
endforeach()

add_library(paragon_native STATIC paragon_native.cpp physx_queries.cpp video.cpp fsr3.cpp)
target_compile_features(paragon_native PRIVATE cxx_std_20)
if(MSVC)
    target_compile_options(paragon_native PRIVATE /W4 /permissive- /utf-8)
    target_compile_definitions(paragon_native PRIVATE NOMINMAX WIN32_LEAN_AND_MEAN)
else()
    target_compile_options(paragon_native PRIVATE
        -Wall -Wextra -Wno-missing-field-initializers
        "-ffile-prefix-map=${CMAKE_SOURCE_DIR}=/paragon-native"
        "-ffile-prefix-map=${CMAKE_BINARY_DIR}=/paragon-build"
    )
    if(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL "")
        target_compile_options(paragon_native PRIVATE "-ffile-prefix-map=$ENV{HOME}=/build")
    endif()
endif()
target_link_libraries(paragon_native PRIVATE ${physx_libs})
target_include_directories(paragon_native SYSTEM PRIVATE "${PHYSX_PREBUILT}/include")
target_compile_definitions(paragon_native PRIVATE PX_PHYSX_STATIC_LIB DISABLE_CUDA_PHYSX)

if(WIN32)
    # FFmpeg's Bink (video.cpp), from the overlay port vcpkg-ports/ffmpeg built with Bink alone: LGPL, linked statically.
    foreach(lib avformat avcodec avutil)
        find_library(FFMPEG_${lib} ${lib} REQUIRED)
        install(FILES ${FFMPEG_${lib}} DESTINATION lib)
    endforeach()
    find_path(FFMPEG_INCLUDE libavcodec/avcodec.h REQUIRED)
    target_include_directories(paragon_native PRIVATE ${FFMPEG_INCLUDE})
else()
    # FFmpeg's Bink (video.cpp), built statically from native/ffmpeg.cmake (LGPL, Bink alone).
    set(FFMPEG_PREBUILT "" CACHE PATH "The shared folder holding static FFmpeg")
    if(NOT EXISTS "${FFMPEG_PREBUILT}/include/libavcodec/avcodec.h")
        message(FATAL_ERROR "No FFmpeg at FFMPEG_PREBUILT=${FFMPEG_PREBUILT}: crates/paragon-native/build.rs builds it")
    endif()
    target_include_directories(paragon_native SYSTEM PRIVATE "${FFMPEG_PREBUILT}/include")
endif()

set(FSR3_PREBUILT "" CACHE PATH "Optional shared folder holding prebuilt FidelityFX FSR 3.1.4")
if(FSR3_PREBUILT AND EXISTS "${FSR3_PREBUILT}/fsr3_enabled.txt")
    find_package(Vulkan REQUIRED)
    target_compile_definitions(paragon_native PRIVATE PARAGON_HAS_FSR3=1)
    target_include_directories(paragon_native SYSTEM PRIVATE "${FSR3_PREBUILT}/include")
    target_link_libraries(paragon_native PRIVATE
        "${FSR3_PREBUILT}/lib/${CMAKE_STATIC_LIBRARY_PREFIX}paragon_ffx_fsr3${CMAKE_STATIC_LIBRARY_SUFFIX}"
        Vulkan::Vulkan
    )
else()
    target_compile_definitions(paragon_native PRIVATE PARAGON_HAS_FSR3=0)
endif()

install(TARGETS paragon_native ARCHIVE DESTINATION lib)
