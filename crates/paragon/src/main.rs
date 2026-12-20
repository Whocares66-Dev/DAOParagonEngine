//! Game executable running [`paragon_engine`].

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

// mimalloc v2 and v3 both define `mi_option_purge_delay = 15` (immediately before `mi_option_use_numa_nodes = 16`).
// `libmimalloc-sys` 0.1.49 omits the Rust constant even though `mi_option_set_default` / `mi_option_set` accept it.
const MI_OPTION_PURGE_DELAY: libmimalloc_sys::mi_option_t = libmimalloc_sys::mi_option_use_numa_nodes - 1;

fn configure_mimalloc() {
    // Hold committed pages during active gameplay to avoid OS decommit/re-fault micro-stutters.
    // `mi_option_set_default` still respects an explicit `MIMALLOC_PURGE_DELAY` environment override.
    // SAFETY: mimalloc FFI option setter; safe to call at startup.
    unsafe {
        libmimalloc_sys::mi_option_set_default(MI_OPTION_PURGE_DELAY, -1);
    }
    paragon_engine::world::transition::set_memory_purge_hook(purge_mimalloc);
}

fn purge_mimalloc() {
    // `_mi_os_purge_ex` short-circuits whenever `mi_option_purge_delay < 0`, even inside `mi_collect(true)`.
    // Temporarily allow immediate purging for the loading-screen collection pass, then restore the configured delay.
    // SAFETY: mimalloc FFI option/collect calls; invoked once at the end of area transitions / loading screens.
    unsafe {
        let prev = libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY);
        if prev < 0 {
            libmimalloc_sys::mi_option_set(MI_OPTION_PURGE_DELAY, 0);
        }
        libmimalloc_sys::mi_collect(true);
        if prev < 0 {
            libmimalloc_sys::mi_option_set(MI_OPTION_PURGE_DELAY, prev);
        }
    }
}

fn main() -> AppExit {
    configure_mimalloc();
    paragon_engine::paragon_assets::attach_parent_console();
    match paragon_engine::build_app(&[]) {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mimalloc_purge_delay_disables_gameplay_purges_and_restores_after_collect() {
        unsafe {
            assert!(
                libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY) > 0,
                "mimalloc default purge_delay is positive before configure_mimalloc"
            );
        }
        configure_mimalloc();
        unsafe {
            assert_eq!(libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY), -1);
        }
        purge_mimalloc();
        unsafe {
            assert_eq!(libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY), -1);
        }
    }
}
