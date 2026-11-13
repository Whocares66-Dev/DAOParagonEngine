# daolib_shim: Paragon's C ABI over DAOLib's core, built 64-bit with the core
# itself from DAOLib's source tree (DAOLIB_DIR, default the sibling checkout
# ../DAOLib, as Eluvian's ghilana builds it). crates/daolib-sys/build.rs runs
# this through the cmake crate and links what it installs.
cmake_minimum_required(VERSION 3.21)
project(daolib_shim LANGUAGES CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "daolib_shim is built 64-bit, for Paragon")
endif()

set(DAOLIB_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/../../DAOLib"
    CACHE PATH
    "DAOLib's source tree"
)
if(NOT EXISTS "${DAOLIB_DIR}/src/dao/core/Install.h")
    message(FATAL_ERROR "No DAOLib core at ${DAOLIB_DIR}; set DAOLIB_DIR")
endif()
message(STATUS "DAOLib: ${DAOLIB_DIR}")

# A 64-bit DAOLib is its core alone (DAO_CORE_ONLY); its tests are its own.
set(DAO_BUILD_TESTS OFF CACHE BOOL "" FORCE)
add_subdirectory("${DAOLIB_DIR}" "${CMAKE_BINARY_DIR}/daolib" EXCLUDE_FROM_ALL)

# DAOLib's core and PhysX are built once per key in a shared folder (native/prebuilt, crates/daolib-sys/build.rs) and
# linked from there. Under DAOLIB_DIR (no pin to name the core by) the core is built here; the add_subdirectory above
# stays either way, for DAOLib's warning settings.
set(DAOLIB_CORE_PREBUILT "" CACHE PATH "The shared folder holding DAOLib's core at the pin, or empty")
set(PHYSX_PREBUILT "" CACHE PATH "The shared folder holding PhysX")
if(NOT EXISTS "${PHYSX_PREBUILT}/include/PxPhysicsAPI.h")
    message(FATAL_ERROR "No PhysX at PHYSX_PREBUILT=${PHYSX_PREBUILT}: crates/daolib-sys/build.rs builds it")
endif()
if(DAOLIB_CORE_PREBUILT)
    add_library(paragon_daolib_core STATIC IMPORTED)
    set_target_properties(paragon_daolib_core PROPERTIES
        IMPORTED_LOCATION "${DAOLIB_CORE_PREBUILT}/lib/daolib_core.lib"
        INTERFACE_INCLUDE_DIRECTORIES "${DAOLIB_DIR}/src"
        INTERFACE_COMPILE_FEATURES cxx_std_20)
    set(core_lib paragon_daolib_core)
else()
    set(core_lib DAOLib::core)
    install(FILES $<TARGET_FILE:daolib_core> DESTINATION lib)
endif()
set(physx_libs "")
foreach(component PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking PhysXFoundation)
    list(APPEND physx_libs "${PHYSX_PREBUILT}/lib/paragon_${component}.lib")
endforeach()

add_library(daolib_shim STATIC daolib_shim.cpp video.cpp physx_queries.cpp)
dao_apply_warnings(daolib_shim)
target_link_libraries(daolib_shim PRIVATE ${core_lib} ${physx_libs})
target_include_directories(daolib_shim SYSTEM PRIVATE "${PHYSX_PREBUILT}/include")
target_compile_definitions(daolib_shim PRIVATE PX_PHYSX_STATIC_LIB DISABLE_CUDA_PHYSX)
target_compile_definitions(daolib_shim PRIVATE NOMINMAX WIN32_LEAN_AND_MEAN)
# The shim's one object holds the core's save model and its templates: past MSVC's default section limit.
if(MSVC)
    target_compile_options(daolib_shim PRIVATE /bigobj)
endif()

# Everything Rust links, in one folder: the shim, the core, and the core's
# own dependency from vcpkg.
find_package(directxtex CONFIG REQUIRED)
# FFmpeg's Bink (video.cpp), from the overlay port vcpkg-ports/ffmpeg built with Bink alone: LGPL, linked statically.
foreach(lib avformat avcodec avutil)
    find_library(FFMPEG_${lib} ${lib} REQUIRED)
    install(FILES ${FFMPEG_${lib}} DESTINATION lib)
endforeach()
find_path(FFMPEG_INCLUDE libavcodec/avcodec.h REQUIRED)
target_include_directories(daolib_shim PRIVATE ${FFMPEG_INCLUDE})
install(TARGETS daolib_shim ARCHIVE DESTINATION lib)
install(FILES $<TARGET_LINKER_FILE:Microsoft::DirectXTex> DESTINATION lib)
