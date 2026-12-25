# Applied to the fetched PhysX tree (PATCH_COMMAND): GCC 15 treats several
# upstream PhysX warnings as errors when -Werror is on. Drop -Werror on the
# Unix (linux/CMakeLists.txt, used by Linux and macOS) platform flags.
if(EXISTS "physx/source/compiler/cmake/linux/CMakeLists.txt")
    file(READ "physx/source/compiler/cmake/linux/CMakeLists.txt" _paragon_physx_linux_cmake)
    string(REPLACE " -Werror" "" _paragon_physx_linux_cmake "${_paragon_physx_linux_cmake}")
    file(WRITE "physx/source/compiler/cmake/linux/CMakeLists.txt" "${_paragon_physx_linux_cmake}")
endif()
