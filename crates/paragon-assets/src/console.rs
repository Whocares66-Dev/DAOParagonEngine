//! The console of a program built without one.

/// Joins the console of the process that started this one, where it has one, so that a game started from a terminal
/// still prints there. A release build for Windows is a windowed program (`windows_subsystem = "windows"` in each
/// binary's `main.rs`), which Windows gives no console: started from Explorer or from the launcher it opens no black
/// window beside its own. Output redirected to a file or a pipe stays where it was sent. Nothing to do elsewhere.
pub fn attach_parent_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        /// `ATTACH_PARENT_PROCESS` (wincon.h): the console of this process's parent.
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        // SAFETY: the call takes no pointer. It fails, changing nothing, where the parent has no console or this
        // process already has one (a dev build's own).
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}
