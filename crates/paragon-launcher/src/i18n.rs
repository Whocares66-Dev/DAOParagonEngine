//! Launcher localization and Dragon Age: Origins locale selection.
//!
//! Modelled on `DAOTurnBased/dev/I18N.md`: English is both the source and the lookup key, and each of the nine
//! locales Dragon Age: Origins supports ships a flat UTF-8 JSON catalog (`assets/translations/<locale>.json`).
//! Built-in catalogs are embedded into the binary so standalone distributions work without sidecar files, while an
//! optional `translations/<locale>.json` next to the launcher executable overrides the embedded catalog on disk.

use std::collections::HashMap;
use std::path::Path;

/// One of the nine locales supported by Dragon Age: Origins (`Language::CodeToLocaleName` 0x00402390).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LocaleOption {
    #[default]
    EnUs,
    FrFr,
    DeDe,
    ItIt,
    EsEs,
    CsCz,
    HuHu,
    PlPl,
    RuRu,
}

impl LocaleOption {
    /// All nine locales supported by Dragon Age: Origins, in the game's canonical order.
    pub const ALL: [Self; 9] = [
        Self::EnUs,
        Self::FrFr,
        Self::DeDe,
        Self::ItIt,
        Self::EsEs,
        Self::CsCz,
        Self::HuHu,
        Self::PlPl,
        Self::RuRu,
    ];

    /// Lower-case locale tag persisted in `DragonAge.ini` under `[GameOptions] Locale`.
    pub const fn ini_value(self) -> &'static str {
        match self {
            Self::EnUs => "en-us",
            Self::FrFr => "fr-fr",
            Self::DeDe => "de-de",
            Self::ItIt => "it-it",
            Self::EsEs => "es-es",
            Self::CsCz => "cs-cz",
            Self::HuHu => "hu-hu",
            Self::PlPl => "pl-pl",
            Self::RuRu => "ru-ru",
        }
    }

    /// BCP-47 catalog filename stem (`assets/translations/<tag>.json`).
    pub const fn catalog_tag(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::FrFr => "fr-FR",
            Self::DeDe => "de-DE",
            Self::ItIt => "it-IT",
            Self::EsEs => "es-ES",
            Self::CsCz => "cs-CZ",
            Self::HuHu => "hu-HU",
            Self::PlPl => "pl-PL",
            Self::RuRu => "ru-RU",
        }
    }

    /// Endonym shown in the locale dropdown so players can always recognize their own language.
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::EnUs => "English",
            Self::FrFr => "Français",
            Self::DeDe => "Deutsch",
            Self::ItIt => "Italiano",
            Self::EsEs => "Español",
            Self::CsCz => "Čeština",
            Self::HuHu => "Magyar",
            Self::PlPl => "Polski",
            Self::RuRu => "Русский",
        }
    }

    /// Unicode regional-indicator flag emoji associated with this locale.
    pub const fn flag_emoji(self) -> &'static str {
        match self {
            Self::EnUs => "🇺🇸",
            Self::FrFr => "🇫🇷",
            Self::DeDe => "🇩🇪",
            Self::ItIt => "🇮🇹",
            Self::EsEs => "🇪🇸",
            Self::CsCz => "🇨🇿",
            Self::HuHu => "🇭🇺",
            Self::PlPl => "🇵🇱",
            Self::RuRu => "🇷🇺",
        }
    }

    /// Combined flag emoji + native language name label (e.g. `"🇷🇺 Русский"`).
    pub fn dropdown_label(self) -> String {
        format!("{} {}", self.flag_emoji(), self.native_name())
    }

    /// Embedded JSON translation catalog source for this locale.
    pub const fn embedded_json(self) -> &'static str {
        match self {
            Self::EnUs => include_str!("../assets/translations/en-US.json"),
            Self::FrFr => include_str!("../assets/translations/fr-FR.json"),
            Self::DeDe => include_str!("../assets/translations/de-DE.json"),
            Self::ItIt => include_str!("../assets/translations/it-IT.json"),
            Self::EsEs => include_str!("../assets/translations/es-ES.json"),
            Self::CsCz => include_str!("../assets/translations/cs-CZ.json"),
            Self::HuHu => include_str!("../assets/translations/hu-HU.json"),
            Self::PlPl => include_str!("../assets/translations/pl-PL.json"),
            Self::RuRu => include_str!("../assets/translations/ru-RU.json"),
        }
    }

    /// Parses a `DragonAge.ini` `Locale` value, BCP-47 tag, or 2-letter installer language code (case-insensitive).
    pub fn from_ini(raw: &str) -> Option<Self> {
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if normalized.is_empty() {
            return None;
        }
        // Exact match on full locale tag first.
        if let Some(&exact) = Self::ALL.iter().find(|loc| loc.ini_value() == normalized) {
            return Some(exact);
        }
        // Fallback by primary language subtag (matching `DAOTurnBased`'s `PickLocale` and DAO's `"cz"` installer code).
        let primary = normalized.split('-').next().unwrap_or("");
        match primary {
            "en" => Some(Self::EnUs),
            "fr" => Some(Self::FrFr),
            "de" => Some(Self::DeDe),
            "it" => Some(Self::ItIt),
            "es" => Some(Self::EsEs),
            "cs" | "cz" => Some(Self::CsCz),
            "hu" => Some(Self::HuHu),
            "pl" => Some(Self::PlPl),
            "ru" => Some(Self::RuRu),
            _ => None,
        }
    }

    /// Detects the installer language recorded by Dragon Age: Origins on Windows (`HKLM\...\Language`).
    pub fn from_installed_registry() -> Option<Self> {
        let mut buf = [0u16; 128];
        let bytes = paragon_assets::setup_language(&mut buf)?;
        if !(1..=256).contains(&bytes) {
            return None;
        }
        let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
        let code = String::from_utf16_lossy(&buf[..end]);
        Self::from_ini(&code)
    }
}

/// Active translation catalog loaded from a flat JSON object (`{"English": "Translation"}`).
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    locale: LocaleOption,
    entries: HashMap<String, String>,
}

impl Catalog {
    /// Empty English catalog (every lookup returns the English source string unchanged).
    pub fn english() -> Self {
        Self {
            locale: LocaleOption::EnUs,
            entries: HashMap::new(),
        }
    }

    /// Loads the translation catalog for `locale`, checking an optional `<exe_dir>/translations/<locale>.json`
    /// override on disk before falling back to the embedded JSON catalog.
    pub fn load(locale: LocaleOption) -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        Self::load_with_dir(locale, exe_dir.as_deref())
    }

    /// Loads the catalog for `locale`, checking `<base_dir>/translations/<locale>.json` (case-insensitively) first,
    /// then falling back to the embedded catalog for `locale`.
    pub fn load_with_dir(locale: LocaleOption, base_dir: Option<&Path>) -> Self {
        if let Some(dir) = base_dir
            && let Some(disk_json) = read_disk_catalog(dir, locale)
        {
            let (entries, _) = parse_catalog_json(&disk_json);
            if !entries.is_empty() {
                return Self { locale, entries };
            }
        }
        if locale == LocaleOption::EnUs {
            return Self::english();
        }
        let (entries, _) = parse_catalog_json(locale.embedded_json());
        Self { locale, entries }
    }

    /// The locale this catalog was loaded for.
    pub const fn locale(&self) -> LocaleOption {
        self.locale
    }

    /// Translates `english`, returning the original English string when no non-empty entry exists.
    pub fn tr<'a>(&'a self, english: &'a str) -> &'a str {
        self.entries
            .get(english)
            .filter(|v| !v.is_empty())
            .map_or(english, String::as_str)
    }

    /// Translates `english` and formats `{0}`, `{1}`, ... positional placeholders in a single pass.
    /// Falls back to formatting the English source string if the translation contains invalid or out-of-range fields.
    pub fn trf(&self, english: &str, args: &[&str]) -> String {
        let translated = self.tr(english);
        if translated != english
            && let Some(formatted) = format_positional(translated, args)
        {
            return formatted;
        }
        format_positional(english, args).unwrap_or_else(|| english.to_owned())
    }
}

fn read_disk_catalog(base_dir: &Path, locale: LocaleOption) -> Option<String> {
    let translations_dir = find_ci_child(base_dir, "translations")?;
    let wanted = format!("{}.json", locale.catalog_tag());
    let file = find_ci_child(&translations_dir, &wanted)?;
    std::fs::read_to_string(file).ok()
}

fn find_ci_child(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    let direct = dir.join(name);
    if direct.exists() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
            return Some(entry.path());
        }
    }
    None
}

/// Replaces `{0}`, `{1}`, ... placeholders in `template` in a single pass.
/// Returns `None` if a brace is unclosed, non-numeric, or references an out-of-range argument index.
fn format_positional(template: &str, args: &[&str]) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let mut digits = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    if !c.is_ascii_digit() {
                        return None;
                    }
                    digits.push(c);
                }
                if !closed || digits.is_empty() {
                    return None;
                }
                let idx: usize = digits.parse().ok()?;
                let value = *args.get(idx)?;
                out.push_str(value);
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    out.push('}');
                } else {
                    return None;
                }
            }
            other => out.push(other),
        }
    }
    Some(out)
}

/// Parses a flat UTF-8 JSON object (`{"key": "value"}`) into a string map, returning `(entries, notes)`.
/// Empty string values are omitted so untranslated entries fall back to English (matching `DAOTurnBased/I18n.cpp`).
pub fn parse_catalog_json(input: &str) -> (HashMap<String, String>, Vec<String>) {
    let mut reader = JsonReader::new(input);
    let entries = reader.read_object();
    (entries, reader.notes)
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    pos: usize,
    notes: Vec<String>,
}

impl<'a> JsonReader<'a> {
    fn new(input: &'a str) -> Self {
        let stripped = input.strip_prefix('\u{FEFF}').unwrap_or(input);
        Self {
            bytes: stripped.as_bytes(),
            pos: 0,
            notes: Vec::new(),
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn take(&mut self, ch: u8) -> bool {
        if self.bytes.get(self.pos) == Some(&ch) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn read_object(&mut self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        self.skip_ws();
        if !self.take(b'{') {
            self.notes.push("not a JSON object".to_owned());
            return out;
        }
        self.skip_ws();
        if self.take(b'}') {
            return out;
        }
        loop {
            self.skip_ws();
            let Some(key) = self.read_string() else {
                self.notes.push("expected a JSON string key".to_owned());
                return out;
            };
            self.skip_ws();
            if !self.take(b':') {
                self.notes.push(format!("expected ':' after key {key:?}"));
                return out;
            }
            self.skip_ws();
            let Some(value) = self.read_string() else {
                self.notes.push(format!("expected a string value for key {key:?}"));
                return out;
            };
            if !value.is_empty() {
                out.insert(key, value);
            }
            self.skip_ws();
            if self.take(b',') {
                continue;
            }
            if !self.take(b'}') {
                self.notes.push("expected ',' or '}'".to_owned());
            }
            return out;
        }
    }

    fn read_string(&mut self) -> Option<String> {
        if !self.take(b'"') {
            return None;
        }
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let unit = self.read_hex4()?;
                            if (0xD800..=0xDBFF).contains(&unit) {
                                // UTF-16 surrogate pair.
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return None;
                                }
                                self.pos += 2;
                                let low = self.read_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return None;
                                }
                                let cp = 0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                                out.push(char::from_u32(cp)?);
                            } else {
                                out.push(char::from_u32(u32::from(unit))?);
                            }
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // Decode UTF-8 scalar cleanly from the remaining slice.
                    let start = self.pos - 1;
                    let rest = std::str::from_utf8(&self.bytes[start..]).ok()?;
                    let ch = rest.chars().next()?;
                    out.push(ch);
                    self.pos = start + ch.len_utf8();
                }
            }
        }
        None
    }

    fn read_hex4(&mut self) -> Option<u16> {
        let slice = self.bytes.get(self.pos..self.pos + 4)?;
        let text = std::str::from_utf8(slice).ok()?;
        let value = u16::from_str_radix(text, 16).ok()?;
        self.pos += 4;
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn placeholder_indices(text: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '{' {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    continue;
                }
                let mut digits = String::new();
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                    digits.push(c);
                }
                if let Ok(idx) = digits.parse::<usize>() {
                    out.push(idx);
                }
            }
        }
        out.sort_unstable();
        out
    }

    #[test]
    fn all_nine_dao_locales_parse_cleanly_and_match_english_keys_and_placeholders() {
        let (en_map, en_notes) = parse_catalog_json(LocaleOption::EnUs.embedded_json());
        assert!(en_notes.is_empty(), "en-US.json parse errors: {en_notes:?}");
        assert!(!en_map.is_empty());
        let en_keys: BTreeSet<&String> = en_map.keys().collect();

        for locale in LocaleOption::ALL {
            let (map, notes) = parse_catalog_json(locale.embedded_json());
            assert!(
                notes.is_empty(),
                "{}.json parse errors: {notes:?}",
                locale.catalog_tag()
            );
            let keys: BTreeSet<&String> = map.keys().collect();
            let missing: Vec<_> = en_keys.difference(&keys).collect();
            let extra: Vec<_> = keys.difference(&en_keys).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{}.json key mismatch: missing={missing:?}, extra={extra:?}",
                locale.catalog_tag()
            );
            for (key, value) in &map {
                assert!(
                    !value.is_empty(),
                    "{}.json has empty value for {key:?}",
                    locale.catalog_tag()
                );
                assert_eq!(
                    placeholder_indices(key),
                    placeholder_indices(value),
                    "{}.json placeholder mismatch for {key:?} -> {value:?}",
                    locale.catalog_tag()
                );
            }
            assert!(!locale.flag_emoji().is_empty());
            assert!(!locale.native_name().is_empty());
        }
    }

    #[test]
    fn locale_option_parses_ini_bcp47_and_dao_installer_codes() {
        for (raw, expected) in [
            ("en-us", Some(LocaleOption::EnUs)),
            ("EN-US", Some(LocaleOption::EnUs)),
            ("en_GB", Some(LocaleOption::EnUs)),
            ("fr-fr", Some(LocaleOption::FrFr)),
            ("de", Some(LocaleOption::DeDe)),
            ("it-IT", Some(LocaleOption::ItIt)),
            ("es-MX", Some(LocaleOption::EsEs)),
            ("cz", Some(LocaleOption::CsCz)),
            ("cs-cz", Some(LocaleOption::CsCz)),
            ("hu-hu", Some(LocaleOption::HuHu)),
            ("pl-pl", Some(LocaleOption::PlPl)),
            ("ru", Some(LocaleOption::RuRu)),
            ("ru-RU", Some(LocaleOption::RuRu)),
            ("ja-jp", None),
            ("", None),
        ] {
            assert_eq!(LocaleOption::from_ini(raw), expected, "{raw:?}");
        }
    }

    #[test]
    fn trf_supports_reordering_and_falls_back_on_bad_placeholders() {
        let (entries, notes) = parse_catalog_json(r#"{"{0} of {1}": "{1} из {0}", "Bad {0}": "Broken {5}"}"#);
        assert!(notes.is_empty());
        let catalog = Catalog {
            locale: LocaleOption::RuRu,
            entries,
        };
        assert_eq!(catalog.trf("{0} of {1}", &["1", "5"]), "5 из 1");
        assert_eq!(catalog.trf("Bad {0}", &["ok"]), "Bad ok");
        // Substituted value containing `{0}` must not be re-expanded.
        assert_eq!(catalog.trf("{0} of {1}", &["{1}", "X"]), "X из {1}");
    }

    #[test]
    fn disk_catalog_overrides_embedded_catalog_when_present() {
        let dir = std::env::temp_dir().join(format!("paragon-launcher-i18n-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let trans = dir.join("translations");
        std::fs::create_dir_all(&trans).unwrap();
        std::fs::write(trans.join("ru-RU.json"), "\u{FEFF}{\"PLAY\": \"ЗАПУСК\"}").unwrap();

        let cat = Catalog::load_with_dir(LocaleOption::RuRu, Some(&dir));
        assert_eq!(cat.tr("PLAY"), "ЗАПУСК");
        assert_eq!(cat.tr("QUIT"), "QUIT");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
