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

include(physx.cmake)

add_library(daolib_shim STATIC daolib_shim.cpp video.cpp physx_queries.cpp)
dao_apply_warnings(daolib_shim)
target_link_libraries(daolib_shim PRIVATE DAOLib::core PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking PhysXFoundation)
target_include_directories(daolib_shim SYSTEM PRIVATE "${paragon_physx_SOURCE_DIR}/physx/include")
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
install(FILES $<TARGET_FILE:daolib_core> DESTINATION lib)
install(FILES $<TARGET_LINKER_FILE:Microsoft::DirectXTex> DESTINATION lib)
