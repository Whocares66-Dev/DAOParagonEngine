//! File-based internationalization (i18n) helper for Paragon WASM mods.
//!
//! Follows the flat UTF-8 JSON catalog design used by `DAOTurnBased` and `paragon-launcher`:
//! - English text is the source and key (`{ "English key": "Translated text" }`).
//! - Missing keys or empty values silently fall back to English.
//! - Supports positional `{0}`, `{1}` placeholders (for language-specific reordering) as well as
//!   sequential `{}` placeholders.
//! - Loads `<mod_root>/translations/<locale>.json` from disk first via [`crate::assets::read_mod_file`]
//!   so community translations can be dropped in or edited without recompiling `.wasm`, falling back
//!   to embedded JSON catalogs compiled into the mod.

use std::collections::BTreeMap;

use crate::{assets, log};

/// Record separator used in the Scaleform `*_GetWords` wire format (`\x1E`).
pub const WORD_RECORD_SEP: char = '\u{001E}';
/// Field separator between English key and translated text (`\x1F`).
pub const WORD_FIELD_SEP: char = '\u{001F}';

/// The 9 official Dragon Age: Origins locales in canonical BCP-47 casing.
pub const DAO_LOCALES: [&str; 9] = [
    "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "cs-CZ", "hu-HU", "pl-PL", "ru-RU",
];

/// Normalizes a locale tag to lowercase hyphen-separated ASCII (e.g. `"ru_RU "` -> `"ru-ru"`).
pub fn normalize_locale(tag: &str) -> String {
    tag.trim().replace('_', "-").to_ascii_lowercase()
}

/// Primary language subtag with DAO's legacy `"cz"` -> `"cs"` Czech alias normalized.
fn primary_subtag(normalized: &str) -> &str {
    let primary = normalized.split('-').next().unwrap_or(normalized);
    if primary == "cz" { "cs" } else { primary }
}

/// Picks the best matching locale tag from `available` for `wanted`.
///
/// 1. Exact case-insensitive match (with `_` treated as `-`), e.g. `"ru-ru"` -> `"ru-RU"`.
/// 2. Primary language subtag match, e.g. `"ru"` or `"ru-BY"` -> `"ru-RU"` (`"cz"` aliases `"cs"`).
pub fn pick_locale<'a>(wanted: &str, available: &[&'a str]) -> Option<&'a str> {
    let norm = normalize_locale(wanted);
    if norm.is_empty() {
        return None;
    }
    if let Some(&exact) = available.iter().find(|tag| normalize_locale(tag) == norm) {
        return Some(exact);
    }
    let want_primary = primary_subtag(&norm);
    available
        .iter()
        .copied()
        .find(|tag| primary_subtag(&normalize_locale(tag)) == want_primary)
}

/// Loaded translation catalog for a WASM mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    locale: String,
    entries: BTreeMap<String, String>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            locale: "en-US".to_owned(),
            entries: BTreeMap::new(),
        }
    }
}

impl Catalog {
    /// Parses a flat UTF-8 JSON object (`{ "english": "translated" }`), stripping an optional BOM
    /// and dropping empty values so untranslated keys fall back to English.
    pub fn from_json(locale: impl Into<String>, json: &str) -> Result<Self, String> {
        let stripped = json.strip_prefix('\u{FEFF}').unwrap_or(json);
        let raw: BTreeMap<String, String> =
            serde_json::from_str(stripped).map_err(|e| format!("invalid translation JSON: {e}"))?;
        let entries = raw
            .into_iter()
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect();
        Ok(Self {
            locale: locale.into(),
            entries,
        })
    }

    /// Loads the catalog for the active host game locale (`assets::game_locale()`).
    pub fn load_for_game(embedded: &[(&str, &str)]) -> Self {
        let wanted = assets::game_locale();
        Self::load(&wanted, embedded)
    }

    /// Loads a catalog for `wanted` locale.
    ///
    /// Lookup order:
    /// 1. Disk override at `<mod_root>/translations/<tag>.json` (allowing user/community edits
    ///    or brand-new locales without rebuilding `.wasm`).
    /// 2. Embedded JSON slice matched via [`pick_locale`].
    /// 3. English identity fallback.
    pub fn load(wanted: &str, embedded: &[(&str, &str)]) -> Self {
        let available: Vec<&str> = embedded.iter().map(|(tag, _)| *tag).collect();
        let matched = pick_locale(wanted, &available);

        let mut disk_candidates: Vec<String> = Vec::new();
        if let Some(tag) = matched {
            disk_candidates.push(tag.to_owned());
            let lower = tag.to_ascii_lowercase();
            if lower != tag {
                disk_candidates.push(lower);
            }
        }
        let raw_trimmed = wanted.trim().replace('_', "-");
        if !raw_trimmed.is_empty() && !disk_candidates.iter().any(|c| c == &raw_trimmed) {
            disk_candidates.push(raw_trimmed.clone());
        }
        let raw_lower = raw_trimmed.to_ascii_lowercase();
        if !raw_lower.is_empty() && !disk_candidates.iter().any(|c| c == &raw_lower) {
            disk_candidates.push(raw_lower);
        }

        for candidate in &disk_candidates {
            if candidate.contains('/') || candidate.contains('\\') || candidate.contains("..") {
                continue;
            }
            let rel_path = format!("translations/{candidate}.json");
            if let Ok(bytes) = assets::read_mod_file(&rel_path) {
                match std::str::from_utf8(&bytes)
                    .map_err(|e| format!("non-UTF-8 translation file: {e}"))
                    .and_then(|text| Self::from_json(matched.unwrap_or(candidate.as_str()), text))
                {
                    Ok(cat) => return cat,
                    Err(err) => log::warn(&format!("i18n: ignoring {rel_path}: {err}")),
                }
            }
        }

        if let Some(tag) = matched
            && let Some((_, json)) = embedded.iter().find(|(t, _)| *t == tag)
        {
            match Self::from_json(tag, json) {
                Ok(cat) => return cat,
                Err(err) => log::warn(&format!("i18n: invalid embedded catalog {tag}: {err}")),
            }
        }

        Self::default()
    }

    /// Active locale tag (e.g. `"ru-RU"` or `"en-US"`).
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Translates an English string, returning `english` if not present in the catalog.
    pub fn tr<'a>(&'a self, english: &'a str) -> &'a str {
        self.entries
            .get(english)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(english)
    }

    /// Translates `english` and formats placeholders with `args`.
    ///
    /// Supports both positional `{0}`, `{1}`, ... and sequential `{}` placeholders in a single pass
    /// so substitution values containing braces are never re-expanded.
    pub fn trf(&self, english: &str, args: &[&str]) -> String {
        format_template(self.tr(english), args)
    }

    /// Encodes all non-identity translations as `english\x1Ftranslated` pairs separated by `\x1E`,
    /// matching the `TB_GetWords` / `PhotoCam_GetWords` Scaleform ActionScript protocol.
    pub fn encode_scaleform_words(&self) -> String {
        let mut out = String::new();
        for (english, translated) in &self.entries {
            if translated.is_empty() || translated == english {
                continue;
            }
            if !out.is_empty() {
                out.push(WORD_RECORD_SEP);
            }
            push_sanitized(&mut out, english);
            out.push(WORD_FIELD_SEP);
            push_sanitized(&mut out, translated);
        }
        out
    }
}

fn push_sanitized(out: &mut String, text: &str) {
    for ch in text.chars() {
        if ch != WORD_RECORD_SEP && ch != WORD_FIELD_SEP {
            out.push(ch);
        }
    }
}

/// Formats `template` by replacing `{0}`, `{1}`, ... and sequential `{}` with `args`.
pub fn format_template(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.char_indices().peekable();
    let mut next_seq = 0usize;

    while let Some((idx, ch)) = chars.next() {
        if ch != '{' {
            out.push(ch);
            continue;
        }
        let rest = &template[idx + 1..];
        if let Some(close_rel) = rest.find('}') {
            let inside = &rest[..close_rel];
            if inside.is_empty() {
                if let Some(val) = args.get(next_seq) {
                    out.push_str(val);
                    next_seq += 1;
                    // Advance past `}`
                    chars.next();
                    continue;
                }
            } else if inside.bytes().all(|b| b.is_ascii_digit())
                && let Ok(pos) = inside.parse::<usize>()
                && let Some(val) = args.get(pos)
            {
                out.push_str(val);
                let end_byte = idx + 1 + close_rel + 1;
                while let Some(&(c_idx, _)) = chars.peek() {
                    if c_idx < end_byte {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
        }
        out.push(ch);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_locale_matches_exact_primary_and_czech_alias() {
        assert_eq!(pick_locale("ru-ru", &DAO_LOCALES), Some("ru-RU"));
        assert_eq!(pick_locale("ru_RU", &DAO_LOCALES), Some("ru-RU"));
        assert_eq!(pick_locale("fr", &DAO_LOCALES), Some("fr-FR"));
        assert_eq!(pick_locale("de-AT", &DAO_LOCALES), Some("de-DE"));
        assert_eq!(pick_locale("cz", &DAO_LOCALES), Some("cs-CZ"));
        assert_eq!(pick_locale("cz-cz", &DAO_LOCALES), Some("cs-CZ"));
        assert_eq!(pick_locale("ja-JP", &DAO_LOCALES), None);
        assert_eq!(pick_locale("", &DAO_LOCALES), None);
    }

    #[test]
    fn catalog_parses_bom_skips_empty_and_formats_placeholders() {
        let json = "\u{FEFF}{\n  \"Delay\": \"Отложить\",\n  \"Empty\": \"\",\n  \"{0} s left ({1})\": \"Осталось {0} с ({1})\",\n  \"Not {}'s turn\": \"Сейчас не ход {}\",\n  \"Swap\": \"{1} -> {0}\"\n}";
        let cat = Catalog::from_json("ru-RU", json).unwrap();
        assert_eq!(cat.locale(), "ru-RU");
        assert_eq!(cat.tr("Delay"), "Отложить");
        assert_eq!(cat.tr("Empty"), "Empty");
        assert_eq!(cat.tr("Missing"), "Missing");
        assert_eq!(
            cat.trf("{0} s left ({1})", &["3.5", "rollover"]),
            "Осталось 3.5 с (rollover)"
        );
        assert_eq!(cat.trf("Not {}'s turn", &["Alistair"]), "Сейчас не ход Alistair");
        assert_eq!(cat.trf("Swap", &["{1}", "B"]), "B -> {1}");
    }

    #[test]
    fn encode_scaleform_words_omits_identity_entries_and_uses_control_separators() {
        let json = r#"{ "Same": "Same", "Delay": "Отложить", "End": "Конец" }"#;
        let cat = Catalog::from_json("ru-RU", json).unwrap();
        let encoded = cat.encode_scaleform_words();
        assert_eq!(
            encoded,
            format!("Delay{WORD_FIELD_SEP}Отложить{WORD_RECORD_SEP}End{WORD_FIELD_SEP}Конец")
        );

        let en = Catalog::from_json("en-US", r#"{ "Delay": "Delay", "End": "End" }"#).unwrap();
        assert!(en.encode_scaleform_words().is_empty());
    }
}
