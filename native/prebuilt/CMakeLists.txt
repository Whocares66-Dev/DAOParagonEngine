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
    # A 64-bit DAOLib is its core alone (DAO_CORE_ONLY); its tests are its own.
    set(DAO_BUILD_TESTS OFF CACHE BOOL "" FORCE)
    add_subdirectory("${DAOLIB_DIR}" daolib EXCLUDE_FROM_ALL)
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
