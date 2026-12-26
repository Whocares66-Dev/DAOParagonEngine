//! Shared internationalization (i18n) catalog for all 9 Dragon Age: Origins locales,
//! used by both the game engine (`paragon-core` / `paragon-engine`) and `paragon-launcher`.
//!
//! - English text is both source and lookup key (`{ "English key": "Translated text" }`).
//! - Built-in catalogs for all 9 official DAO locales (`en-US`, `fr-FR`, `de-DE`, `it-IT`, `es-ES`, `cs-CZ`,
//!   `hu-HU`, `pl-PL`, `ru-RU`) are embedded once via `include_str!`.
//! - Optional disk overrides at `<dir>/translations/<locale>.json` take precedence when present so community
//!   translations can be edited or extended without recompiling.
//! - Missing keys or empty values silently fall back to English (with zero heap allocation in `en-US`).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

/// All 9 official Dragon Age: Origins locales in canonical BCP-47 casing.
pub const DAO_LOCALES: [&str; 9] = [
    "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "cs-CZ", "hu-HU", "pl-PL", "ru-RU",
];

/// Embedded translation catalogs compiled once into `paragon-types` and shared by the engine and launcher.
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

/// Loaded flat translation catalog.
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
    /// Parses a flat UTF-8 JSON string object (`{ "english": "translated" }`), stripping an optional BOM
    /// and dropping empty values so untranslated keys fall back to English.
    pub fn from_json(locale: impl Into<String>, json: &str) -> Result<Self, String> {
        let stripped = json.strip_prefix('\u{FEFF}').unwrap_or(json);
        let raw = parse_flat_json_object(stripped)?;
        let entries = raw
            .into_iter()
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect();
        Ok(Self {
            locale: locale.into(),
            entries,
        })
    }

    /// Loads a catalog for `wanted` locale, checking optional disk override directories first (case-insensitively)
    /// before falling back to [`EMBEDDED_CATALOGS`] and finally English identity.
    pub fn load(wanted: &str, disk_dirs: &[&Path]) -> Self {
        let available: Vec<&str> = EMBEDDED_CATALOGS.iter().map(|(tag, _)| *tag).collect();
        let matched = pick_locale(wanted, &available);

        let mut candidates: Vec<String> = Vec::new();
        if let Some(tag) = matched {
            candidates.push(tag.to_owned());
            let lower = tag.to_ascii_lowercase();
            if lower != tag {
                candidates.push(lower);
            }
        }
        let raw_trimmed = wanted.trim().replace('_', "-");
        if !raw_trimmed.is_empty() && !candidates.iter().any(|c| c == &raw_trimmed) {
            candidates.push(raw_trimmed.clone());
        }
        let raw_lower = raw_trimmed.to_ascii_lowercase();
        if !raw_lower.is_empty() && !candidates.iter().any(|c| c == &raw_lower) {
            candidates.push(raw_lower);
        }

        for dir in disk_dirs {
            let Some(translations_dir) = find_ci_child(dir, "translations") else {
                continue;
            };
            for candidate in &candidates {
                if candidate.contains('/') || candidate.contains('\\') || candidate.contains("..") {
                    continue;
                }
                let wanted_file = format!("{candidate}.json");
                let Some(path) = find_ci_child(&translations_dir, &wanted_file) else {
                    continue;
                };
                if let Ok(text) = std::fs::read_to_string(&path)
                    && let Ok(cat) = Self::from_json(matched.unwrap_or(candidate.as_str()), &text)
                    && !cat.entries.is_empty()
                {
                    return cat;
                }
            }
        }

        if let Some(tag) = matched {
            if tag == "en-US" {
                return Self::default();
            }
            if let Some((_, json)) = EMBEDDED_CATALOGS.iter().find(|(t, _)| *t == tag)
                && let Ok(cat) = Self::from_json(tag, json)
            {
                return cat;
            }
        }

        Self::default()
    }

    /// Active locale tag (e.g. `"ru-RU"` or `"en-US"`).
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Translates `english`, returning `english` untouched when not present in the catalog.
    pub fn tr<'a>(&'a self, english: &'a str) -> &'a str {
        self.entries
            .get(english)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(english)
    }

    /// Translates `template` and substitutes `{0}`, `{1}`, ... positional and `{}` sequential placeholders.
    /// Falls back to formatting the English `template` if the translated string has invalid or out-of-range placeholders.
    pub fn trf(&self, template: &str, args: &[&str]) -> String {
        let translated = self.tr(template);
        if translated != template
            && let Some(formatted) = format_placeholders_checked(translated, args)
        {
            return formatted;
        }
        format_placeholders(template, args)
    }
}

fn find_ci_child(dir: &Path, name: &str) -> Option<PathBuf> {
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

/// Active global translation catalog shared across `paragon-core`, `paragon-gui`, and `paragon-engine`.
fn active_store() -> &'static RwLock<Arc<Catalog>> {
    static STORE: OnceLock<RwLock<Arc<Catalog>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(Arc::new(Catalog::default())))
}

/// Sets the active engine locale (e.g. `"ru-ru"`, `"de-de"`, `"en-us"`), loading optional overrides from
/// `<dir>/translations/<locale>.json` before embedded catalogs.
pub fn set_locale(locale: &str, disk_dirs: &[&Path]) {
    let catalog = Arc::new(Catalog::load(locale, disk_dirs));
    if let Ok(mut guard) = active_store().write() {
        *guard = catalog;
    }
}

/// Replaces the active global catalog directly (useful in tests).
pub fn set_active_catalog(catalog: Arc<Catalog>) {
    if let Ok(mut guard) = active_store().write() {
        *guard = catalog;
    }
}

/// Returns the active locale tag (e.g. `"en-US"`, `"ru-RU"`).
pub fn locale() -> String {
    active_store()
        .read()
        .map_or_else(|_| "en-US".to_owned(), |g| g.locale().to_owned())
}

/// Returns a snapshot handle to the active catalog.
pub fn active_catalog() -> Arc<Catalog> {
    active_store()
        .read()
        .map_or_else(|_| Arc::new(Catalog::default()), |g| Arc::clone(&g))
}

/// Translates `english` using the active engine locale.
///
/// Returns `Cow::Borrowed(english)` with zero allocation in English or when a key is not present.
pub fn tr(english: &str) -> Cow<'_, str> {
    if english.is_empty() {
        return Cow::Borrowed(english);
    }
    let Ok(guard) = active_store().read() else {
        return Cow::Borrowed(english);
    };
    if guard.entries.is_empty() {
        return Cow::Borrowed(english);
    }
    match guard.entries.get(english) {
        Some(translated) if !translated.is_empty() => Cow::Owned(translated.clone()),
        _ => Cow::Borrowed(english),
    }
}

/// Translates `template` using the active engine locale and substitutes `{0}`, `{1}`, ... / `{}` placeholders.
pub fn trf(template: &str, args: &[&str]) -> String {
    let translated = tr(template);
    if translated.as_ref() != template
        && let Some(formatted) = format_placeholders_checked(&translated, args)
    {
        return formatted;
    }
    format_placeholders(template, args)
}

/// Strict single-pass placeholder formatter returning `None` if a brace is unclosed, non-numeric, or out-of-range.
fn format_placeholders_checked(pattern: &str, args: &[&str]) -> Option<String> {
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut chars = pattern.chars().peekable();
    let mut next_seq = 0usize;
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let mut inside = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    if !c.is_ascii_digit() {
                        return None;
                    }
                    inside.push(c);
                }
                if !closed {
                    return None;
                }
                let value = if inside.is_empty() {
                    let v = *args.get(next_seq)?;
                    next_seq += 1;
                    v
                } else {
                    let idx: usize = inside.parse().ok()?;
                    *args.get(idx)?
                };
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

fn format_placeholders(pattern: &str, args: &[&str]) -> String {
    if let Some(strict) = format_placeholders_checked(pattern, args) {
        return strict;
    }
    let mut out = String::with_capacity(pattern.len() + 16);
    let bytes = pattern.as_bytes();
    let mut i = 0;
    let mut next_seq = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{'
            && let Some(rel) = pattern[i + 1..].find('}')
        {
            let inside = &pattern[i + 1..i + 1 + rel];
            if inside.is_empty() {
                if let Some(arg) = args.get(next_seq) {
                    out.push_str(arg);
                    next_seq += 1;
                    i += 2;
                    continue;
                }
            } else if inside.bytes().all(|b| b.is_ascii_digit())
                && let Ok(idx) = inside.parse::<usize>()
                && let Some(arg) = args.get(idx)
            {
                out.push_str(arg);
                i += rel + 2;
                continue;
            }
        }
        let ch = pattern[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Minimal zero-dependency parser for flat UTF-8 JSON string maps (`{ "key": "value", ... }`).
fn parse_flat_json_object(input: &str) -> Result<BTreeMap<String, String>, String> {
    let bytes = input.as_bytes();
    let mut i = 0;
    skip_ws(bytes, &mut i);
    if bytes.get(i) != Some(&b'{') {
        return Err("expected '{' at start of JSON catalog".to_owned());
    }
    i += 1;
    let mut map = BTreeMap::new();
    skip_ws(bytes, &mut i);
    if bytes.get(i) == Some(&b'}') {
        i += 1;
        skip_ws(bytes, &mut i);
        if i != bytes.len() {
            return Err("trailing characters after JSON object".to_owned());
        }
        return Ok(map);
    }
    loop {
        skip_ws(bytes, &mut i);
        let key = parse_json_string(input, &mut i)?;
        skip_ws(bytes, &mut i);
        if bytes.get(i) != Some(&b':') {
            return Err(format!("expected ':' after key {key:?} at byte {i}"));
        }
        i += 1;
        skip_ws(bytes, &mut i);
        let val = parse_json_string(input, &mut i)?;
        map.insert(key, val);
        skip_ws(bytes, &mut i);
        match bytes.get(i) {
            Some(&b',') => {
                i += 1;
                skip_ws(bytes, &mut i);
                if bytes.get(i) == Some(&b'}') {
                    return Err(format!("trailing comma before '}}' at byte {i}"));
                }
            }
            Some(&b'}') => {
                i += 1;
                break;
            }
            _ => return Err(format!("expected ',' or '}}' at byte {i}")),
        }
    }
    skip_ws(bytes, &mut i);
    if i != bytes.len() {
        return Err(format!("trailing characters after JSON object at byte {i}"));
    }
    Ok(map)
}

fn skip_ws(bytes: &[u8], i: &mut usize) {
    while matches!(bytes.get(*i), Some(b' ' | b'\t' | b'\r' | b'\n')) {
        *i += 1;
    }
}

fn parse_json_string(input: &str, i: &mut usize) -> Result<String, String> {
    let bytes = input.as_bytes();
    if bytes.get(*i) != Some(&b'"') {
        return Err(format!("expected '\"' at byte {}", *i));
    }
    *i += 1;
    let mut out = String::new();
    while *i < bytes.len() {
        match bytes[*i] {
            b'"' => {
                *i += 1;
                return Ok(out);
            }
            b'\\' => {
                *i += 1;
                let esc = *bytes.get(*i).ok_or_else(|| "unterminated escape sequence".to_owned())?;
                *i += 1;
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
                        let code = parse_hex4(input, i)?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if bytes.get(*i..*i + 2) != Some(b"\\u") {
                                return Err(format!("unpaired high surrogate \\u{code:04X}"));
                            }
                            *i += 2;
                            let low = parse_hex4(input, i)?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(format!("invalid low surrogate \\u{low:04X}"));
                            }
                            let scalar = 0x10000 + ((u32::from(code) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                            let ch = char::from_u32(scalar).ok_or_else(|| "invalid surrogate pair".to_owned())?;
                            out.push(ch);
                        } else {
                            let ch = char::from_u32(u32::from(code))
                                .ok_or_else(|| format!("invalid unicode scalar \\u{code:04X}"))?;
                            out.push(ch);
                        }
                    }
                    other => return Err(format!("unknown escape \\{}", other as char)),
                }
            }
            0x00..=0x1F => return Err(format!("unescaped control character at byte {}", *i)),
            _ => {
                let ch = input[*i..].chars().next().unwrap();
                out.push(ch);
                *i += ch.len_utf8();
            }
        }
    }
    Err("unterminated JSON string".to_owned())
}

fn parse_hex4(input: &str, i: &mut usize) -> Result<u16, String> {
    let slice = input
        .get(*i..*i + 4)
        .ok_or_else(|| "truncated \\uXXXX escape".to_owned())?;
    let value = u16::from_str_radix(slice, 16).map_err(|_| format!("invalid hex escape \\u{slice}"))?;
    *i += 4;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholder_tokens(text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{'
                && let Some(rel) = text[i + 1..].find('}')
            {
                let inside = &text[i + 1..i + 1 + rel];
                if inside.is_empty() || inside.bytes().all(|b| b.is_ascii_digit()) {
                    tokens.push(format!("{{{inside}}}"));
                }
                i += rel + 2;
                continue;
            }
            i += 1;
        }
        tokens.sort();
        tokens
    }

    #[test]
    fn all_embedded_catalogs_have_full_key_and_placeholder_parity() {
        let en = Catalog::from_json("en-US", EMBEDDED_CATALOGS[0].1).expect("valid en-US.json");
        let en_keys: BTreeSet<&String> = en.entries.keys().collect();
        assert!(!en_keys.is_empty());

        for &(locale, json) in &EMBEDDED_CATALOGS {
            let cat = Catalog::from_json(locale, json).unwrap_or_else(|e| panic!("{locale}: invalid JSON: {e}"));
            let keys: BTreeSet<&String> = cat.entries.keys().collect();
            assert_eq!(keys, en_keys, "{locale}: key mismatch with en-US.json");
            for (k, v) in &cat.entries {
                assert!(!v.trim().is_empty(), "{locale}: empty translation for {k:?}");
                assert_eq!(
                    placeholder_tokens(v),
                    placeholder_tokens(k),
                    "{locale}: placeholder mismatch for {k:?} -> {v:?}"
                );
            }
        }
    }

    #[test]
    fn pick_locale_handles_case_underscore_cz_and_primary_subtag() {
        assert_eq!(pick_locale("ru_RU", &DAO_LOCALES), Some("ru-RU"));
        assert_eq!(pick_locale("de-de", &DAO_LOCALES), Some("de-DE"));
        assert_eq!(pick_locale("cz", &DAO_LOCALES), Some("cs-CZ"));
        assert_eq!(pick_locale("pl", &DAO_LOCALES), Some("pl-PL"));
        assert_eq!(pick_locale("ja-JP", &DAO_LOCALES), None);
    }

    #[test]
    fn trf_supports_reordering_and_falls_back_on_bad_placeholders() {
        let cat = Catalog::from_json("ru-RU", r#"{"{0} of {1}": "{1} из {0}", "Bad {0}": "Broken {5}"}"#).unwrap();
        assert_eq!(cat.trf("{0} of {1}", &["1", "5"]), "5 из 1");
        assert_eq!(cat.trf("Bad {0}", &["ok"]), "Bad ok");
        // Substituted value containing `{0}` must not be re-expanded.
        assert_eq!(cat.trf("{0} of {1}", &["{1}", "X"]), "X из {1}");
    }
}
