# Shared prebuilt native libraries (PhysX 5.9.1, LGPL Bink-only FFmpeg 7.1.2 and gamepad-only SDL 3.4.22).
# crates/paragon-native/build.rs builds each once into ../native-build/<part>-<target>-<key>,
# and native/CMakeLists.txt links what is installed there.
# 3.24 for DOWNLOAD_EXTRACT_TIMESTAMP.
cmake_minimum_required(VERSION 3.24)
project(paragon_prebuilt LANGUAGES C CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "Paragon's native libraries are built 64-bit")
endif()

if(PART STREQUAL "physx")
    include("${CMAKE_CURRENT_SOURCE_DIR}/../physx.cmake")
    # PhysX's targets are not in its default build when it is not the top-level project.
    add_custom_target(prebuilt ALL)
    add_dependencies(prebuilt PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking
                     PhysXFoundation)
    install(DIRECTORY "${paragon_physx_SOURCE_DIR}/physx/include/" DESTINATION include)
elseif(PART STREQUAL "ffmpeg")
    include("${CMAKE_CURRENT_SOURCE_DIR}/../ffmpeg.cmake")
    add_custom_target(prebuilt ALL)
    add_dependencies(prebuilt paragon_ffmpeg)
elseif(PART STREQUAL "fsr3")
    include("${CMAKE_CURRENT_SOURCE_DIR}/../fsr3.cmake")
    add_custom_target(prebuilt ALL)
    if(TARGET paragon_ffx_fsr3)
        add_dependencies(prebuilt paragon_ffx_fsr3)
    endif()
elseif(PART STREQUAL "sdl3")
    include("${CMAKE_CURRENT_SOURCE_DIR}/../sdl3.cmake")
    add_custom_target(prebuilt ALL)
    add_dependencies(prebuilt SDL3-static)
else()
    message(FATAL_ERROR "PART must be physx, ffmpeg, fsr3, or sdl3")
endif()
