# DAOParagonEngine

Dragon Age: Origins reimplemented on [Bevy](https://bevyengine.org): 64-bit, a modern renderer, and the game's own files read from your install. The aim is a game that plays as the original does, then improves on it everywhere it can.

Today it starts at the game's own menu, makes a hero through character creation, loads the original's saved games, and plays areas, conversations, cutscenes and fights with the game's own interface, music and voices. Much of it is still incomplete or not quite right; the work is to reverse engineer each part of the original engine in full and rebuild it.

You need your own copy of Dragon Age: Origins. Paragon reads it from where it is installed; none of the game's files are part of this project.

Building needs Rust, CMake, Ninja and a C++20 compiler (Visual Studio 2022 on Windows or Clang/Xcode on macOS). [dev/BUILD.md](dev/BUILD.md) gives the steps to set up, build and run on each.

## Licence

GPL-3.0-or-later. Paragon uses FFmpeg (LGPL-2.1-or-later) for the game's movies, PhysX, and Ruffle; the third-party notices give each one's licence, version and source.
