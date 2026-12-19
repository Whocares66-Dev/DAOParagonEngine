use super::{DEFAULTS, KEPT_EXTRA, Options, Values};

/// Shared INI line walker yielding `(section, key, value)` for non-empty sections.
fn scan_ini(text: &str, trim_section: bool, mut on_entry: impl FnMut(&str, &str, &str)) {
    let mut section = "";
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = if trim_section { name.trim() } else { name };
        } else if let Some((k, v)) = line.split_once('=')
            && !section.is_empty()
        {
            on_entry(section, k.trim(), v.trim());
        }
    }
}

/// An ini's `Section.Key` values.
pub fn parse(text: &str) -> Values {
    let mut out = Values::new();
    scan_ini(text, false, |section, k, v| {
        out.insert(format!("{section}.{k}"), v.to_owned());
    });
    out
}

/// The size ReadIniString (0x004E1BF0) gives `GetPrivateProfileStringW` for its buffer (PUSH 0x200 at 0x004E1C4D), in
/// UTF-16 units, the terminator included.
pub(super) const PROFILE_BUFFER: usize = 0x200;

/// The lengths ReadIniString (0x004E1BF0) takes for a failed read, whatever the value: `GetPrivateProfileStringW`'s
/// count compared with 0xFF (0x004E1C66) and 0xFE (0x004E1C6E).
pub(super) const NOT_READ_LENGTHS: [usize; 2] = [0xFF, 0xFE];

/// The value ReadIniString (0x004E1BF0) turns into the empty string (the string at 0x00BF4890, compared at 0x004E1C8B).
pub(super) const UNASSIGNED: &str = "(UNASSIGNED)";

/// What `GetPrivateProfileStringW` hands back for a value (ReadIniString 0x004E1BF0 gives it a 0x200-unit buffer): a
/// value wholly inside one pair of single or double quotes loses them, and at most one unit fewer than the buffer is
/// kept.
pub fn profile_value(raw: &str) -> String {
    let stripped = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(raw);
    let mut units = 0;
    stripped
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units < PROFILE_BUFFER
        })
        .collect()
}

/// `ReadIniString` (0x004E1BF0): an ini value as an option reads it, none where the read fails.
/// `GetPrivateProfileStringW`'s value ([`profile_value`]) fails where its count is 0 (an empty value, as a missing one:
/// the `SBB` at 0x004E1CA4), 0xFF or 0xFE; `(UNASSIGNED)` is read as the empty string (0x004E1C94), and is read.
fn read_ini_string(raw: &str) -> Option<String> {
    let value = profile_value(raw);
    let units = value.encode_utf16().count();
    if units == 0 || NOT_READ_LENGTHS.contains(&units) {
        return None;
    }
    Some(if value == UNASSIGNED { String::new() } else { value })
}

/// `CClientOptions::LoadGroupFromIni` (0x005DE2B0), for each group in turn as `LoadFromDragonAgeIni` (0x005E6600) asks:
/// each option's `[Section] Key` of DragonAge.ini read by [`read_ini_string`], the first of a key in the file
/// (`GetPrivateProfileStringW`'s, section and key compared without case) under the option's own name. An option whose
/// read fails keeps its start value (the exe writes that value back into the file, 0x005DE50F; Paragon never writes the
/// game's file, so it is left out here).
pub(super) fn load_group_from_ini(text: &str) -> Values {
    let mut out = Values::new();
    let mut seen = std::collections::HashSet::new();
    scan_ini(text, true, |section, k, v| {
        let key = format!("{section}.{k}");
        if !seen.insert(key.to_lowercase()) {
            return;
        }
        if let Some(value) = read_ini_string(v) {
            let name = DEFAULTS
                .iter()
                .map(|d| d.1)
                .chain(KEPT_EXTRA.iter().copied())
                .find(|n| n.eq_ignore_ascii_case(&key))
                .map_or(key, str::to_owned);
            out.insert(name, value);
        }
    });
    out
}

impl Options {
    /// The options' file text: the keys that differ from the game's.
    pub(super) fn ini_text(&self) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        let mut section = "";
        let keys = self.values.iter().filter(|(k, v)| {
            self.game.get(*k) != Some(*v)
                && (DEFAULTS.iter().any(|d| d.1 == k.as_str()) || KEPT_EXTRA.contains(&k.as_str()))
        });
        for (k, v) in keys {
            let (s, name) = k.split_once('.').unwrap_or(("", k));
            if s != section {
                section = s;
                let _ = writeln!(text, "[{s}]");
            }
            // `IniFile::WriteIniString` (0x004E1CD0): empty string values are written as `(UNASSIGNED)` so
            // `ReadIniString` (0x004E1BF0) reads them back as empty instead of treating length 0 as missing.
            let written = if v.is_empty() { UNASSIGNED } else { v.as_str() };
            let _ = writeln!(text, "{name}={written}");
        }
        text
    }
}
