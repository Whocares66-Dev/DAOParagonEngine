//! The Windows registry's strings Paragon reads: what the installers of the game recorded on this machine.

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};

/// The key the game's own installer writes, whichever shop the game came from: the install's `Path` and the setup's
/// `Language`. The installer and the game are 32-bit, so the key is in the registry's 32-bit view, named here in full.
pub(crate) const BIOWARE_KEY: &str = r"SOFTWARE\WOW6432Node\BioWare\Dragon Age";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        sub_key: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}
/// `HKEY_LOCAL_MACHINE` (winreg.h): the LONG 0x80000002 widened to a handle.
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
/// `RRF_RT_REG_SZ`: the call fails on a value that is not a string.
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const ERROR_SUCCESS: i32 = 0;

/// Read a REG_SZ into a UTF-16 buffer, returning the actual byte count including the terminator.
/// A missing buffer asks only for the required size.
pub(crate) fn read_string(sub_key: &str, value: &str, target: Option<&mut [u16]>) -> Option<usize> {
    let wide = |text: &str| -> Vec<u16> { OsStr::new(text).encode_wide().chain(Some(0)).collect() };
    let (sub_key, value) = (wide(sub_key), wide(value));
    let (data, mut size) = match target {
        Some(buffer) => (buffer.as_mut_ptr().cast(), u32::try_from(size_of_val(buffer)).ok()?),
        None => (std::ptr::null_mut(), 0),
    };
    // SAFETY: both names are NUL-terminated. The output pointer is null for size queries
    // or points to a writable buffer whose byte capacity is passed in size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            sub_key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            data,
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(size as usize)
}

/// Install paths are read at full length.
pub(crate) fn local_machine_string(sub_key: &str, value: &str) -> Option<OsString> {
    let size = read_string(sub_key, value, None)?;
    let mut text = vec![0u16; size.div_ceil(size_of::<u16>())];
    read_string(sub_key, value, Some(&mut text))?;
    let end = text.iter().position(|&unit| unit == 0).unwrap_or(text.len());
    (end > 0).then(|| OsString::from_wide(&text[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string value is read whole; a missing key, a missing value and a value that is not a string read as none.
    /// (`ProductName` is a string and `InstallDate` a number on every Windows.)
    #[test]
    fn a_registry_string_is_read_and_anything_else_is_none() {
        const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let name = local_machine_string(WINDOWS, "ProductName").expect("Windows' product name");
        assert!(name.to_string_lossy().starts_with("Windows"), "{name:?}");
        assert_eq!(read_string(WINDOWS, "ProductName", Some(&mut [0; 1])), None);
        let mut buffer = [0; 128];
        let bytes = read_string(WINDOWS, "ProductName", Some(&mut buffer)).unwrap();
        assert_eq!(bytes, (name.encode_wide().count() + 1) * size_of::<u16>());
        assert_eq!(local_machine_string(WINDOWS, "InstallDate"), None, "a number");
        assert_eq!(local_machine_string(WINDOWS, "ParagonNoSuchValue"), None);
        assert_eq!(local_machine_string(r"SOFTWARE\ParagonNoSuchKey", "path"), None);
    }
}
