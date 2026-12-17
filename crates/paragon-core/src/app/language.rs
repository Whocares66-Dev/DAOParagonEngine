//! The language the install is in, as the exe names it.
//!
//! `Language::ReadInstalledCode` (0x00402270) reads the string value `Language` of `HKLM\SOFTWARE\BioWare\Dragon Age`
//! into a 256-byte buffer, so 128 UTF-16 units with the terminator at most (the host reads the registry;
//! [`installed_code`] is what it makes of the answer), and `Language::CodeToLocaleName` (0x00402390) turns that code to
//! the locale folder's name, comparing without case against the nine codes at 0x00ADE188..0x00ADE208. A code that isn't
//! one of them gives no locale. `SetUpFileAliases` (0x0040F000) searches the installed locale first, then "en-us", for
//! the language entries (the voice-over language and the talk tables).

/// The bytes `ReadInstalledCode` gives `RegQueryValueExW` for the value (cbData set to 0x100 at 0x00402270).
pub const INSTALLED_CODE_BYTES: usize = 0x100;

/// `EclipseGame::ReadInstalledCode` (0x00402270). Give the registry reader the original byte limit.
/// The key or value may be missing, or too large for that buffer (0x00402308 and 0x0040233A).
/// A successful read assigns the wide C string up to its first NUL (0x00402352).
pub fn installed_code(read: impl FnOnce(&mut [u16]) -> Option<usize>) -> String {
    let mut value = [0; INSTALLED_CODE_BYTES / size_of::<u16>()];
    let Some(bytes) = read(&mut value) else {
        return String::new();
    };
    if !(1..=INSTALLED_CODE_BYTES).contains(&bytes) {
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
    ("cz", "cs-cz"),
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

    /// `Language::CodeToLocaleName` 0x00402390, a row each (the code, its locale): each of the nine codes (0x00ADE208
    /// down to 0x00ADE188) names its locale; `EqualsNoCase` 0x004C0AA0 compares with ASCII case ignored, and lengths
    /// first (0x004C0AC6), so only the whole code matches (the Czech code is "cz", 0x00ADE1B8, not the locale's "cs");
    /// 0x0040255D: a code that is none of the nine, the empty one too, leaves the result empty (no locale).
    #[test]
    fn code_to_locale_name_0x00402390_names_the_locale_of_a_whole_code_in_any_case() {
        for (code, locale) in [
            ("en", Some("en-us")),
            ("fr", Some("fr-fr")),
            ("de", Some("de-de")),
            ("it", Some("it-it")),
            ("es", Some("es-es")),
            ("cz", Some("cs-cz")),
            ("hu", Some("hu-hu")),
            ("pl", Some("pl-pl")),
            ("ru", Some("ru-ru")),
            ("DE", Some("de-de")),
            ("De", Some("de-de")),
            ("CZ", Some("cs-cz")),
            ("eng", None),
            ("e", None),
            ("en-us", None),
            ("cs", None),
            (" en", None),
            ("jp", None),
            ("", None),
        ] {
            assert_eq!(locale_name(code), locale, "{code:?}");
        }
    }

    /// SetUpFileAliases 0x0040F000: the installed locale first, then "en-us"; an unknown code gives "en-us" alone and
    /// an English install has it twice.
    #[test]
    fn code_to_locale_name_0x00402390_feeds_the_search_with_english_last() {
        assert_eq!(locale_search_order("FR"), ["fr-fr", "en-us"]);
        assert_eq!(locale_search_order("jp"), ["en-us"]);
        assert_eq!(locale_search_order(""), ["en-us"]);
        assert_eq!(locale_search_order("en"), ["en-us", "en-us"]);
    }

    /// A value `units` UTF-16 units long: `s`, then NULs.
    fn wide(s: &str, units: usize) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.resize(units, 0);
        v
    }

    /// `Language::ReadInstalledCode` 0x00402270, a row each (the value read, its byte size, the code):
    /// - A key or value that cannot be read leaves the code empty (0x00402308, 0x0040233A).
    /// - 0x00402349: a read of 0 bytes wraps (cbData - 1) above 0xFF, and a read of more than the buffer's 0x100 bytes
    ///   leaves the code empty; exactly 0x100 bytes is accepted, so a value filling the buffer is read whole; 1 byte is
    ///   too.
    /// - `ECString::Assign` 0x004C2AD0, called at 0x00402352: the value is taken as a wide C string, up to its first
    ///   NUL.
    /// - The code read feeds CodeToLocaleName (0x00402390) in SetUpFileAliases: a registry "DE" names "de-de".
    #[test]
    fn read_installed_code_0x00402270_takes_a_value_of_1_to_0x100_bytes_up_to_its_first_nul() {
        const BYTES: usize = INSTALLED_CODE_BYTES;
        const UNITS: usize = BYTES / 2;
        let en = wide("en", UNITS);
        let long = wide("en", UNITS + 1);
        let mut dex = wide("de", UNITS);
        dex[3] = u16::from(b'x');
        let full = vec![u16::from(b'a'); UNITS];
        let empty = wide("", UNITS);
        let filled = "a".repeat(UNITS);
        let rows: [(Option<&[u16]>, usize, &str); 10] = [
            (None, 0, ""),
            (None, 6, ""),
            (Some(en.as_slice()), 0, ""),
            (Some(long.as_slice()), BYTES + 1, ""),
            (Some(long.as_slice()), BYTES + 2, ""),
            (Some(en.as_slice()), 6, "en"),
            (Some(dex.as_slice()), 10, "de"),
            (Some(empty.as_slice()), 2, ""),
            (Some(full.as_slice()), BYTES, &filled),
            (Some(en.as_slice()), 1, "en"),
        ];
        for (value, cb_data, code) in rows {
            let actual = installed_code(|buffer| {
                assert_eq!(size_of_val(buffer), 0x100);
                buffer.copy_from_slice(&value?[..UNITS]);
                Some(cb_data)
            });
            assert_eq!(actual, code, "{cb_data} bytes");
        }
        let installed = installed_code(|buffer| {
            buffer[..3].copy_from_slice(&wide("DE", 3));
            Some(6)
        });
        assert_eq!(locale_name(&installed), Some("de-de"));
    }
}
