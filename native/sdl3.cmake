# Standalone, static SDL 3.4.22 with its gamepad support alone: no window, sound, renderer, camera, sensor or haptic
# subsystem, and no D-Bus. crates/paragon-native/src/gamepad.rs reads controllers through it on every platform.
include(FetchContent)

set(SDL_SHARED OFF CACHE BOOL "" FORCE)
set(SDL_STATIC ON CACHE BOOL "" FORCE)
# sdl3.pc names what the static library links against; build.rs reads it.
set(SDL_INSTALL ON CACHE BOOL "" FORCE)
set(CMAKE_INSTALL_LIBDIR lib CACHE STRING "" FORCE)
foreach(option TEST_LIBRARY TESTS EXAMPLES AUDIO VIDEO GPU RENDER CAMERA SENSOR HAPTIC POWER DIALOG TRAY DBUS IBUS LIBURING)
    set(SDL_${option} OFF CACHE BOOL "" FORCE)
endforeach()
# SDL stops a Unix build that has no X11 or Wayland unless it is told that no window is wanted.
set(SDL_UNIX_CONSOLE_BUILD ON CACHE BOOL "" FORCE)

if(NOT MSVC)
    add_compile_options(
        "-ffile-prefix-map=${CMAKE_BINARY_DIR}=/sdl3-build"
        "-ffile-prefix-map=${CMAKE_SOURCE_DIR}=/paragon-native"
    )
    if(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL "")
        add_compile_options("-ffile-prefix-map=$ENV{HOME}=/build")
    endif()
endif()

FetchContent_Declare(paragon_sdl3
    URL https://github.com/libsdl-org/SDL/releases/download/release-3.4.22/SDL3-3.4.22.tar.gz
    URL_HASH SHA256=60311d7eb782ba4db8dcf29c01c25e04071973a464a31dd96016dcdbe3ec9427
    DOWNLOAD_EXTRACT_TIMESTAMP TRUE
)
FetchContent_MakeAvailable(paragon_sdl3)

install(FILES "${paragon_sdl3_SOURCE_DIR}/LICENSE.txt" DESTINATION licenses RENAME SDL3-Zlib.txt)
