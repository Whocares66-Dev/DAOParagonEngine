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

    /// A value `units` UTF-16 units long: `s`, then NULs.
    fn wide(s: &str, units: usize) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.resize(units, 0);
        v
    }

    /// The buffer's UTF-16 units: the bytes given RegQueryValueExW, two to a unit.
    const UNITS: usize = INSTALLED_CODE_BYTES / 2;

    /// Language::ReadInstalledCode 0x00402270: a key or value that cannot be read leaves the code empty (0x00402308,
    /// 0x0040233A).
    #[test]
    fn read_installed_code_0x00402270_an_unreadable_value_gives_an_empty_code() {
        assert_eq!(installed_code(None, 0), "");
        assert_eq!(installed_code(None, 6), "");
    }

    /// 0x00402349: a read of 0 bytes wraps (cbData - 1) above 0xFF and leaves the code empty.
    #[test]
    fn read_installed_code_0x00402349_zero_bytes_gives_an_empty_code() {
        assert_eq!(installed_code(Some(&wide("en", UNITS)), 0), "");
    }

    /// 0x00402349: a read of more than the buffer's 0x100 bytes leaves the code empty.
    #[test]
    fn read_installed_code_0x00402349_more_than_the_buffer_gives_an_empty_code() {
        assert_eq!(
            installed_code(Some(&wide("en", UNITS + 1)), INSTALLED_CODE_BYTES + 1),
            ""
        );
        assert_eq!(
            installed_code(Some(&wide("en", UNITS + 1)), INSTALLED_CODE_BYTES + 2),
            ""
        );
    }

    /// ECString::Assign 0x004C2AD0, called at 0x00402352: the value is taken as a wide C string, up to its first NUL.
    #[test]
    fn read_installed_code_0x00402352_takes_the_value_up_to_its_first_nul() {
        assert_eq!(installed_code(Some(&wide("en", UNITS)), 6), "en");
        let mut v = wide("de", UNITS);
        v[3] = u16::from(b'x');
        assert_eq!(installed_code(Some(&v), 10), "de");
        assert_eq!(installed_code(Some(&wide("", UNITS)), 2), "");
    }

    /// 0x00402349: exactly 0x100 bytes is accepted, so a value filling the buffer is read whole; 1 byte is too.
    #[test]
    fn read_installed_code_0x00402349_takes_a_value_filling_the_buffer() {
        let full: Vec<u16> = std::iter::repeat_n(u16::from(b'a'), UNITS).collect();
        assert_eq!(installed_code(Some(&full), INSTALLED_CODE_BYTES), "a".repeat(UNITS));
        assert_eq!(installed_code(Some(&wide("en", UNITS)), 1), "en");
    }

    /// The code read feeds CodeToLocaleName (0x00402390) in SetUpFileAliases: a registry "DE" names "de-de".
    #[test]
    fn read_installed_code_0x00402270_feeds_the_locale_lookup() {
        assert_eq!(locale_name(&installed_code(Some(&wide("DE", UNITS)), 6)), Some("de-de"));
    }
}
