//! The language the install is in, as the exe names it.
//!
//! `Language::ReadInstalledCode` (0x00402270) reads the string value `Language` of `HKLM\SOFTWARE\BioWare\Dragon Age`
//! into a 256-byte buffer, so 128 UTF-16 units with the terminator at most (the host reads the registry; [`installed_code`] is what it makes of the answer), and `Language::CodeToLocaleName` (0x00402390) turns that code to
//! the locale folder's name, comparing without case against the nine codes at 0x00ADE188..0x00ADE208. A code that isn't one
//! of them gives no locale. `SetUpFileAliases` (0x0040F000) searches the installed locale first, then "en-us", for the
//! language entries (the voice-over language and the talk tables).

/// The bytes `ReadInstalledCode` gives `RegQueryValueExW` for the value (cbData set to 0x100 at 0x00402270).
pub const INSTALLED_CODE_BYTES: usize = 0x100;

/// What `Language::ReadInstalledCode` (0x00402270) makes of the registry's answer: `value` is the data
/// `RegQueryValueExW` returned (`None` if the key or the value could not be opened or read: the string stays empty,
/// 0x00402308 and 0x0040233A) and `cb_data` the byte size it returned. A size of 0 or over 0x100 bytes
/// (`cbData - 1 > 0xFF`, 0x00402349) leaves the code empty (a longer value fails with ERROR_MORE_DATA at 0x0040233A);
/// else the buffer is assigned as a C string, up to its first NUL.
pub fn installed_code(value: Option<&[u16]>, cb_data: usize) -> String {
    let Some(value) = value else { return String::new() };
    // Language::ReadInstalledCode 0x00402270: the test at 0x00402349, (cbData - 1) > 255 unsigned.
    if cb_data.wrapping_sub(1) > 255 {
        return String::new();
    }
    let end = value.iter().position(|&u| u == 0).unwrap_or(value.len());
    String::from_utf16_lossy(&value[..end])
}

/// The codes the exe knows and their locale names (0x00402390), in the order it compares them.
const LOCALES: [(&str, &str); 9] = [
    ("en", "en-us"),
    ("fr", "fr-fr"),
    ("de", "de-de"),
    ("it", "it-it"),
    ("es", "es-es"),
    ("cs", "cs-cz"),
    ("hu", "hu-hu"),
    ("pl", "pl-pl"),
    ("ru", "ru-ru"),
];

/// The locale name of an installed language code (`CodeToLocaleName` 0x00402390), without regard to case.
pub fn locale_name(code: &str) -> Option<&'static str> {
    LOCALES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map(|&(_, locale)| locale)
}

/// The locales a language entry is searched in (`SetUpFileAliases` 0x0040F000): the installed one where the code gives
/// one, then "en-us" (so an English install has it once more, as the exe's list has).
pub fn locale_search_order(code: &str) -> Vec<&'static str> {
    locale_name(code).into_iter().chain(["en-us"]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nine languages the game shipped in map to their locales, and anything else to none, so the search falls back
    /// to English (0x00402390, 0x0040F000).
    #[test]
    fn an_installed_code_names_its_locale_and_english_is_the_fallback() {
        assert_eq!(locale_name("CS"), Some("cs-cz"));
        assert_eq!(locale_name("ru"), Some("ru-ru"));
        assert_eq!(locale_name("jp"), None);
        assert_eq!(locale_search_order("fr"), ["fr-fr", "en-us"]);
        assert_eq!(locale_search_order(""), ["en-us"]);
    }
}

#[cfg(test)]
// Contracts of the installed language's reading, through core's public API, named for the exe function.
mod language_tests {
    use crate::language::installed_code;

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
}
