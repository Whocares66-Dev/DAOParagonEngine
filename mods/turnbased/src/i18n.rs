//! Translation catalog loader for Turn-Based Combat (all 9 Dragon Age: Origins locales).

use paragon_mod_sdk::i18n::Catalog;

/// Embedded translation catalogs compiled into `turn_based.wasm`.
///
/// Disk files placed at `<mod_root>/translations/<locale>.json` override these at runtime.
pub const EMBEDDED_CATALOGS: [(&str, &str); 9] = [
    ("en-US", include_str!("../translations/en-US.json")),
    ("fr-FR", include_str!("../translations/fr-FR.json")),
    ("de-DE", include_str!("../translations/de-DE.json")),
    ("it-IT", include_str!("../translations/it-IT.json")),
    ("es-ES", include_str!("../translations/es-ES.json")),
    ("cs-CZ", include_str!("../translations/cs-CZ.json")),
    ("hu-HU", include_str!("../translations/hu-HU.json")),
    ("pl-PL", include_str!("../translations/pl-PL.json")),
    ("ru-RU", include_str!("../translations/ru-RU.json")),
];

/// Loads the catalog matching the host game's active locale.
pub fn load_for_game() -> Catalog {
    Catalog::load_for_game(&EMBEDDED_CATALOGS)
}

/// Translates an English floaty emitted by `TurnMachine` right before display.
pub fn translate_floaty(catalog: &Catalog, english: &str) -> String {
    if let Some(name) = english
        .strip_prefix("Not ")
        .and_then(|rest| rest.strip_suffix("'s turn"))
    {
        return catalog.trf("Not {}'s turn", &[name]);
    }
    if let Some(secs) = english
        .strip_prefix("Conjuring (")
        .and_then(|rest| rest.strip_suffix("s next turn)"))
    {
        return catalog.trf("Conjuring ({0}s next turn)", &[secs]);
    }
    catalog.tr(english).to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn placeholder_count(text: &str) -> usize {
        let mut count = 0;
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{'
                && let Some(rel) = text[i + 1..].find('}')
            {
                let inside = &text[i + 1..i + 1 + rel];
                if inside.is_empty() || inside.bytes().all(|b| b.is_ascii_digit()) {
                    count += 1;
                }
                i += rel + 2;
                continue;
            }
            i += 1;
        }
        count
    }

    #[test]
    fn all_embedded_catalogs_have_full_key_and_placeholder_parity() {
        let en: BTreeMap<String, String> =
            paragon_mod_sdk::serde_json::from_str(EMBEDDED_CATALOGS[0].1).expect("valid en-US.json");
        let en_keys: BTreeSet<&String> = en.keys().collect();

        for &(locale, json) in &EMBEDDED_CATALOGS {
            let map: BTreeMap<String, String> =
                paragon_mod_sdk::serde_json::from_str(json).unwrap_or_else(|e| panic!("{locale}: invalid JSON: {e}"));
            let keys: BTreeSet<&String> = map.keys().collect();
            assert_eq!(keys, en_keys, "{locale}: key mismatch with en-US.json");
            for (k, v) in &map {
                assert!(!v.trim().is_empty(), "{locale}: empty translation for {k:?}");
                assert_eq!(
                    placeholder_count(v),
                    placeholder_count(k),
                    "{locale}: placeholder count mismatch for {k:?} -> {v:?}"
                );
            }
            let cat = Catalog::from_json(locale, json).unwrap();
            if locale != "en-US" {
                let words = cat.encode_scaleform_words();
                assert!(!words.is_empty(), "{locale}: expected non-empty Scaleform word table");
            }
        }
    }

    #[test]
    fn translate_floaty_handles_fixed_and_parameterized_messages() {
        let ru = Catalog::load("ru-ru", &EMBEDDED_CATALOGS);
        assert_eq!(ru.locale(), "ru-RU");
        assert_eq!(translate_floaty(&ru, "Out of movement"), "Движение исчерпано");
        assert_eq!(translate_floaty(&ru, "Delayed"), "Отложено");
        assert_eq!(translate_floaty(&ru, "Not Alistair's turn"), "Не ход: Alistair");
        assert_eq!(
            translate_floaty(&ru, "Conjuring (1.5s next turn)"),
            "Колдует (1.5 с в следующем ходу)"
        );
    }
}
