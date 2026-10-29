# Standalone, CPU-only PhysX 5.9.1. The archive and revision are both pinned;
# no Packman, CUDA, GPU DLLs or Omniverse runtime are needed.
include(FetchContent)
FetchContent_Declare(paragon_physx
    URL https://codeload.github.com/NVIDIA-Omniverse/PhysX/tar.gz/4f5f47733d72bc0966af6b1e469eb76acbae7d69
    URL_HASH SHA256=44f5d3349db4107335cf8acf3178fe6d398393e70e6ea3bd059765ab4e353510
    SOURCE_SUBDIR physx
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE
)
set(PX_GENERATE_GPU_PROJECTS OFF CACHE BOOL "" FORCE)
set(PX_GENERATE_STATIC_LIBRARIES ON CACHE BOOL "" FORCE)
set(PX_BUILDSNIPPETS OFF CACHE BOOL "" FORCE)
set(PX_BUILDPVDRUNTIME OFF CACHE BOOL "" FORCE)
set(NV_USE_STATIC_WINCRT OFF CACHE BOOL "" FORCE)
set(NV_USE_DEBUG_WINCRT OFF CACHE BOOL "" FORCE)
FetchContent_MakeAvailable(paragon_physx)

# The CCT uses an SDK scene/manager; CPU libraries only, with no vehicles or GPU.
foreach(component PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking PhysXFoundation)
    install(FILES $<TARGET_FILE:${component}> DESTINATION lib RENAME paragon_${component}.lib)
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
