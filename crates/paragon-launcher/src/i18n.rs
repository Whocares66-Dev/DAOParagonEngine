//! Launcher localization and Dragon Age: Origins locale selection.
//!
//! Backed by the shared [`paragon_types::i18n`] translation catalogs so the launcher and game engine use one
//! single set of embedded JSON files with zero duplication.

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

    /// BCP-47 catalog filename stem (`translations/<tag>.json`).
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

    /// Parses a `DragonAge.ini` `Locale` value, BCP-47 tag, or 2-letter installer language code (case-insensitive).
    pub fn from_ini(raw: &str) -> Option<Self> {
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if normalized.is_empty() {
            return None;
        }
        if let Some(&exact) = Self::ALL.iter().find(|loc| loc.ini_value() == normalized) {
            return Some(exact);
        }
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

/// Active translation catalog backed by [`paragon_types::i18n::Catalog`].
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    locale: LocaleOption,
    inner: paragon_types::i18n::Catalog,
}

impl Catalog {
    /// Empty English catalog (every lookup returns the English source string unchanged).
    pub fn english() -> Self {
        Self {
            locale: LocaleOption::EnUs,
            inner: paragon_types::i18n::Catalog::default(),
        }
    }

    /// Loads the translation catalog for `locale`, checking an optional `<exe_dir>/translations/<locale>.json`
    /// override on disk before falling back to the shared embedded catalog in `paragon-types`.
    pub fn load(locale: LocaleOption) -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        Self::load_with_dir(locale, exe_dir.as_deref())
    }

    /// Loads the catalog for `locale`, checking `<base_dir>/translations/<locale>.json` (case-insensitively) first,
    /// then falling back to the shared embedded catalog for `locale`.
    pub fn load_with_dir(locale: LocaleOption, base_dir: Option<&Path>) -> Self {
        let inner = match base_dir {
            Some(dir) => paragon_types::i18n::Catalog::load(locale.catalog_tag(), &[dir]),
            None => paragon_types::i18n::Catalog::load(locale.catalog_tag(), &[]),
        };
        Self { locale, inner }
    }

    /// The locale this catalog was loaded for.
    pub const fn locale(&self) -> LocaleOption {
        self.locale
    }

    /// Translates `english`, returning the original English string when no non-empty entry exists.
    pub fn tr<'a>(&'a self, english: &'a str) -> &'a str {
        self.inner.tr(english)
    }

    /// Translates `english` and formats `{0}`, `{1}`, ... positional placeholders in a single pass.
    pub fn trf(&self, english: &str, args: &[&str]) -> String {
        self.inner.trf(english, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_nine_dao_locales_resolve_through_shared_catalog() {
        for locale in LocaleOption::ALL {
            let cat = Catalog::load_with_dir(locale, None);
            assert_eq!(cat.locale(), locale);
            assert!(!locale.flag_emoji().is_empty());
            assert!(!locale.native_name().is_empty());
            if locale != LocaleOption::EnUs {
                assert_ne!(cat.tr("PLAY"), "PLAY", "{locale:?} should translate PLAY");
                assert_ne!(
                    cat.tr("Detailed stats"),
                    "Detailed stats",
                    "{locale:?} should translate shared in-game strings"
                );
            }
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
