# Standalone, CPU-only PhysX 5.9.1 (Whocares66-Dev/PhysX branch dao-paragon: upstream 5.9.1
# with macOS arm64 fixes, PARAGON.md lists every change). The archive and revision are both
# pinned; no Packman, CUDA, GPU DLLs or Omniverse runtime are needed.
include(FetchContent)
FetchContent_Declare(paragon_physx
    URL https://codeload.github.com/Whocares66-Dev/PhysX/tar.gz/b889e0a25311a6c3114a4778853afe776f950eed
    URL_HASH SHA256=52f2915056e1b59da392f59612b377b7d788e7c04b507d4d3987526635c42435
    SOURCE_SUBDIR physx
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE
)
set(PX_GENERATE_GPU_PROJECTS OFF CACHE BOOL "" FORCE)
set(PX_GENERATE_STATIC_LIBRARIES ON CACHE BOOL "" FORCE)
set(PX_BUILDSNIPPETS OFF CACHE BOOL "" FORCE)
set(PX_BUILDPVDRUNTIME OFF CACHE BOOL "" FORCE)
set(NV_USE_STATIC_WINCRT OFF CACHE BOOL "" FORCE)
set(NV_USE_DEBUG_WINCRT OFF CACHE BOOL "" FORCE)
if(APPLE)
    # PhysX 5.9.1's Unix foundation supports macOS (PX_OSX) and ARM64,
    # but only ships a linux/ CMake platform folder. Reuse linux/ with AppleClang.
    set(TARGET_BUILD_PLATFORM "linux" CACHE STRING "" FORCE)
    if(CMAKE_OSX_ARCHITECTURES)
        set(_paragon_osx_arch "${CMAKE_OSX_ARCHITECTURES}")
    else()
        set(_paragon_osx_arch "${CMAKE_SYSTEM_PROCESSOR}")
    endif()
    if(_paragon_osx_arch MATCHES "arm64|aarch64")
        set(PX_OUTPUT_ARCH "arm" CACHE STRING "" FORCE)
    else()
        set(PX_OUTPUT_ARCH "x86" CACHE STRING "" FORCE)
    endif()
    set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} -std=c++14 -fno-rtti -fno-exceptions -ffp-contract=off -Wno-deprecated-declarations -Wno-invalid-offsetof")
endif()
if(NOT MSVC)
    # Use directory-level add_compile_options so PhysX's own CMakeLists cannot overwrite it via set(CMAKE_CXX_FLAGS ...).
    # PhysX builds with -Werror, and a newer compiler's warnings must not fail the pinned source: GCC 15 has one, a false
    # -Wdangling-pointer in CmRadixSort.cpp.
    add_compile_options(
        "-Wno-error"
        "-ffile-prefix-map=${CMAKE_BINARY_DIR}=/physx-build"
        "-ffile-prefix-map=${CMAKE_SOURCE_DIR}=/paragon-native"
    )
    if(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL "")
        add_compile_options("-ffile-prefix-map=$ENV{HOME}=/build")
    endif()
endif()
FetchContent_MakeAvailable(paragon_physx)

# The CCT uses an SDK scene/manager; CPU libraries only, with no vehicles or GPU.
foreach(component PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking PhysXFoundation)
    install(
        FILES $<TARGET_FILE:${component}>
        DESTINATION lib
        RENAME "${CMAKE_STATIC_LIBRARY_PREFIX}paragon_${component}${CMAKE_STATIC_LIBRARY_SUFFIX}"
    )
endforeach()
if(CMAKE_BUILD_TYPE STREQUAL "RelWithDebInfo")
    # Upstream calls this configuration "checked". Keep its internal object
    # libraries consistent with the public libraries in our standard CMake config.
    foreach(component PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking PhysXFoundation
                      LowLevel LowLevelAABB LowLevelDynamics PhysXTask SceneQuery SimulationController)
        target_compile_definitions(${component} PRIVATE
            PX_CHECKED=1 PX_NVTX=0 PX_SUPPORT_PVD=1 PX_SUPPORT_OMNI_PVD=0)
    endforeach()
endif()
install(FILES "${paragon_physx_SOURCE_DIR}/physx/LICENSE.md" DESTINATION licenses RENAME PhysX-Apache-2.0.txt)
