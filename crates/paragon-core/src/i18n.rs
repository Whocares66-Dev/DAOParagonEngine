//! Engine internationalization (i18n) catalog for all 9 Dragon Age: Origins locales.
//!
//! Backed by [`paragon_types::i18n`] so the game engine and launcher share one canonical set of
//! embedded translation catalogs with zero duplication.

pub use paragon_types::i18n::{
    Catalog, DAO_LOCALES, EMBEDDED_CATALOGS, active_catalog, locale, normalize_locale, pick_locale, set_locale, tr, trf,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCALE_LOCK: Mutex<()> = Mutex::new(());

    /// Runs `f` with the global engine locale temporarily set to `locale`, serialized so parallel unit tests
    /// never race on global locale state.
    pub(crate) fn with_test_locale<R>(locale: &str, f: impl FnOnce() -> R) -> R {
        let _guard = TEST_LOCALE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let prev = active_catalog();
        set_locale(locale, &[]);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        paragon_types::i18n::set_active_catalog(prev);
        match result {
            Ok(v) => v,
            Err(p) => std::panic::resume_unwind(p),
        }
    }

    #[test]
    fn tr_and_trf_translate_under_active_locale_and_fallback_in_english() {
        with_test_locale("ru-ru", || {
            assert_eq!(locale(), "ru-RU");
            assert_ne!(tr("Detailed stats").as_ref(), "Detailed stats");
            let formatted = trf("Set Bonus ({0})", &["2"]);
            assert!(formatted.contains('2'), "formatted={formatted:?}");
        });
        assert_eq!(locale(), "en-US");
        assert_eq!(tr("Detailed stats").as_ref(), "Detailed stats");
    }
}
