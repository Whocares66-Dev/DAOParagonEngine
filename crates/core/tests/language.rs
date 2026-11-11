//! Contracts of the installed language's reading, through core's public API, named for the exe function.

use paragon_core::language::installed_code;

fn wide(s: &str, units: usize) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.resize(units, 0);
    v
}

/// Language::ReadInstalledCode 0x00402270: a key or value that cannot be read leaves the string empty (0x00402308,
/// 0x0040233A).
#[test]
fn read_installed_code_0x00402270_an_unreadable_value_gives_an_empty_code() {
    assert_eq!(installed_code(None, 0), "");
}

/// 0x00402349: the size accepted is 1 to 0x100 bytes; 0 is rejected, and so is anything over (cbData - 1 > 0xFF).
#[test]
fn read_installed_code_0x00402349_takes_one_to_256_bytes() {
    assert_eq!(installed_code(Some(&wide("en", 128)), 6), "en");
    assert_eq!(installed_code(Some(&wide("en", 128)), 0), "");
    assert_eq!(installed_code(Some(&wide("en", 129)), 0x102), "");
    let full: Vec<u16> = std::iter::repeat_n(u16::from(b'a'), 128).collect();
    assert_eq!(installed_code(Some(&full), 0x100).len(), 128);
}
