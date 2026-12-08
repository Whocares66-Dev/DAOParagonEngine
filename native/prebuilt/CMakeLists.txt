# What every Paragon build folder links instead of building: DAOLib's core (PART=core, one build per DAOLib pin) or
# PhysX (PART=physx, one build per native/physx.cmake). crates/daolib-sys/build.rs builds each once, into a folder of
# C:\project\native-build named by its key, and native/CMakeLists.txt links what it installs there.
cmake_minimum_required(VERSION 3.21)
project(paragon_prebuilt LANGUAGES CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "Paragon's native libraries are built 64-bit")
endif()

if(PART STREQUAL "core")
    if(NOT EXISTS "${DAOLIB_DIR}/src/dao/core/Install.h")
        message(FATAL_ERROR "No DAOLib core at ${DAOLIB_DIR}; set DAOLIB_DIR")
    endif()
    if(WIN32)
        # A 64-bit DAOLib is its core alone (DAO_CORE_ONLY); its tests are its own.
        set(DAO_BUILD_TESTS OFF CACHE BOOL "" FORCE)
        add_subdirectory("${DAOLIB_DIR}" daolib EXCLUDE_FROM_ALL)
    else()
        # On macOS/Unix, build dao/core directly with our tiny POSIX Windows.h shim,
        # omitting DdsWrite.cpp (DirectXTex, unused by Paragon's shim).
        file(GLOB_RECURSE DAOLIB_CORE_SOURCES CONFIGURE_DEPENDS "${DAOLIB_DIR}/src/dao/core/*.cpp")
        list(FILTER DAOLIB_CORE_SOURCES EXCLUDE REGEX "DdsWrite\\.cpp$")
        add_library(daolib_core STATIC ${DAOLIB_CORE_SOURCES})
        target_compile_features(daolib_core PUBLIC cxx_std_20)
        target_include_directories(daolib_core PUBLIC "${DAOLIB_DIR}/src")
        target_include_directories(daolib_core SYSTEM PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/../macos/compat")
        target_compile_options(daolib_core PRIVATE
            -Wall -Wextra -Wno-missing-field-initializers
            -include "${CMAKE_CURRENT_SOURCE_DIR}/../macos/compat/daolib_compat.hpp")
    endif()
    add_custom_target(prebuilt ALL)
    add_dependencies(prebuilt daolib_core)
    install(FILES $<TARGET_FILE:daolib_core> DESTINATION lib)
elseif(PART STREQUAL "physx")
    include("${CMAKE_CURRENT_SOURCE_DIR}/../physx.cmake")
    # PhysX's targets are not in its default build when it is not the top-level project.
    add_custom_target(prebuilt ALL)
    add_dependencies(prebuilt PhysXCharacterKinematic PhysXExtensions PhysX PhysXPvdSDK PhysXCommon PhysXCooking
                     PhysXFoundation)
    install(DIRECTORY "${paragon_physx_SOURCE_DIR}/physx/include/" DESTINATION include)
else()
    message(FATAL_ERROR "PART is core or physx")
endif()
