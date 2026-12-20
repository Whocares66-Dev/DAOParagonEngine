/// The player's Documents folder as the game finds it (on Windows, `SHGetKnownFolderPath(FOLDERID_Documents)`
/// following redirections such as OneDrive's; on macOS/Unix, `$HOME/Documents`).
pub fn documents_folder() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        #[repr(C)]
        struct Guid {
            data1: u32,
            data2: u16,
            data3: u16,
            data4: [u8; 8],
        }
        // FOLDERID_Documents {FDD39AD0-238F-46AF-ADB4-6C85480369C7}
        const FOLDERID_DOCUMENTS: Guid = Guid {
            data1: 0xFDD3_9AD0,
            data2: 0x238F,
            data3: 0x46AF,
            data4: [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7],
        };
        #[link(name = "shell32")]
        #[link(name = "ole32")]
        unsafe extern "system" {
            fn SHGetKnownFolderPath(
                rfid: *const Guid,
                flags: u32,
                token: *mut std::ffi::c_void,
                out: *mut *mut u16,
            ) -> i32;
            fn CoTaskMemFree(pv: *mut std::ffi::c_void);
        }
        let mut raw: *mut u16 = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_DOCUMENTS, 0, std::ptr::null_mut(), &mut raw) };
        let out = if hr >= 0 && !raw.is_null() {
            let mut len = 0usize;
            while unsafe { *raw.add(len) } != 0 {
                len += 1;
            }
            let wide = unsafe { std::slice::from_raw_parts(raw, len) };
            let os = OsString::from_wide(wide);
            (!os.is_empty()).then(|| std::path::PathBuf::from(os))
        } else {
            None
        };
        if !raw.is_null() {
            unsafe { CoTaskMemFree(raw.cast()) };
        }
        out
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(|h| std::path::PathBuf::from(h).join("Documents"))
    }
}

/// The player's profile, the one folder the game keeps its settings, characters and saves in: `BioWare\Dragon Age`
/// under the Documents folder ([`documents_folder`]); PARAGON_DOCUMENTS names another in its place (a test's scratch
/// profile).
pub fn profile_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("PARAGON_DOCUMENTS")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| documents_folder().map(|d| d.join("BioWare").join("Dragon Age")))
}
