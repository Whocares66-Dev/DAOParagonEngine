//! Thin launcher binary running [`paragon_engine`].

// A release build for Windows is a windowed program, as the original is: Windows opens a console window for a console
// program started from Explorer or from the launcher. A dev build keeps its console.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bevy::prelude::AppExit;

// Windows' default HeapAlloc bypasses the lock-free Low-Fragmentation Heap above 16 KiB and serializes
// concurrent allocations on a single heap critical section (`RtlEnterCriticalSection`), stalling Bevy's
// parallel `CommandEncoder::finish` workers, the render thread, and Ruffle's `Gui::render` once `wgpu-core`'s
// per-encoder tracker vectors exceed 16 KiB. `mimalloc` keeps thread-local lock-free slabs across all sizes.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> AppExit {
    paragon_engine::paragon_assets::attach_parent_console();
    match paragon_engine::build_app(&[]) {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}
