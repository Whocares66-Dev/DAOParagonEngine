# Shared prebuilt native library (PhysX 5.9.1, one build per native/physx.cmake key).
# crates/daolib-sys/build.rs builds it once into ../native-build/physx-<key>, and
# native/CMakeLists.txt links what it installs there.
cmake_minimum_required(VERSION 3.21)
project(paragon_prebuilt LANGUAGES CXX)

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
else()
    message(FATAL_ERROR "PART must be physx")
endif()
