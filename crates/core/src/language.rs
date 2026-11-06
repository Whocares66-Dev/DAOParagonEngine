//! The language the install is in, as the exe names it.
//!
//! `Language::ReadInstalledCode` (0x00402270) reads the string value `Language` of `HKLM\SOFTWARE\BioWare\Dragon Age`
//! (at most 256 characters; the host reads the registry), and `Language::CodeToLocaleName` (0x00402390) turns that code to
//! the locale folder's name, comparing without case against the nine codes at 0x00ADE188..0x00ADE208. A code that isn't one
//! of them gives no locale. `SetUpFileAliases` (0x0040F000) searches the installed locale first, then "en-us", for the
//! language entries (the voice-over language and the talk tables).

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
