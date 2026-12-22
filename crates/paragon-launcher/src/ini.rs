//! Comment- and section-preserving INI document reader/writer used for `DragonAge.ini` and `paragon.ini`.

/// A parsed INI document that preserves section order, unknown sections, unknown keys, comments, and blank lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IniDocument {
    preamble: Vec<String>,
    sections: Vec<IniSection>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IniSection {
    header_line: String,
    name: String,
    lines: Vec<String>,
}

impl IniDocument {
    /// Parses an INI string while preserving all original lines, comments, and sections.
    pub fn parse(text: &str) -> Self {
        let mut doc = Self::default();
        let cleaned = text.trim_start_matches('\u{feff}');
        for raw_line in cleaned.lines() {
            let line = raw_line.trim_end_matches('\r');
            if let Some(name) = parse_section_header(line) {
                doc.sections.push(IniSection {
                    header_line: line.to_owned(),
                    name: name.to_owned(),
                    lines: Vec::new(),
                });
            } else if let Some(section) = doc.sections.last_mut() {
                section.lines.push(line.to_owned());
            } else {
                doc.preamble.push(line.to_owned());
            }
        }
        doc
    }

    /// Reads the value of `[section] key` using ASCII case-insensitive section and key matching.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let sec = self.sections.iter().find(|s| s.name.eq_ignore_ascii_case(section))?;
        for line in &sec.lines {
            if let Some((k, v)) = parse_key_value(line)
                && k.eq_ignore_ascii_case(key)
            {
                return Some(v);
            }
        }
        None
    }

    /// Sets `[section] key` to `value`, updating the existing line in place or inserting into the section.
    ///
    /// When `spaced_equals` is `true`, formats as `Key = Value` (`paragon.ini` style); otherwise `Key=Value`
    /// (`DragonAge.ini` style).
    pub fn set(&mut self, section: &str, key: &str, value: &str, spaced_equals: bool) {
        let formatted = if spaced_equals {
            format!("{key} = {value}")
        } else {
            format!("{key}={value}")
        };
        if let Some(sec) = self.sections.iter_mut().find(|s| s.name.eq_ignore_ascii_case(section)) {
            for line in &mut sec.lines {
                if let Some((k, _)) = parse_key_value(line)
                    && k.eq_ignore_ascii_case(key)
                {
                    *line = formatted;
                    return;
                }
            }
            let insert_at = trailing_blank_start(&sec.lines);
            sec.lines.insert(insert_at, formatted);
            return;
        }

        if let Some(last) = self.sections.last_mut() {
            if last.lines.last().is_none_or(|l| !l.trim().is_empty()) {
                last.lines.push(String::new());
            }
        } else if !self.preamble.is_empty() && self.preamble.last().is_none_or(|l| !l.trim().is_empty()) {
            self.preamble.push(String::new());
        }

        self.sections.push(IniSection {
            header_line: format!("[{section}]"),
            name: section.to_owned(),
            lines: vec![formatted],
        });
    }

    /// Removes `[section] key` if present, pruning the section if it no longer contains any keys or comments.
    pub fn remove(&mut self, section: &str, key: &str) {
        let Some(index) = self.sections.iter().position(|s| s.name.eq_ignore_ascii_case(section)) else {
            return;
        };
        self.sections[index]
            .lines
            .retain(|line| !parse_key_value(line).is_some_and(|(k, _)| k.eq_ignore_ascii_case(key)));
        let empty = self.sections[index].lines.iter().all(|line| line.trim().is_empty());
        if empty {
            self.sections.remove(index);
        }
    }

    /// Renders the document back to text with Unix newlines and a trailing newline when non-empty.
    pub fn render(&self) -> String {
        let mut lines: Vec<&str> = Vec::new();
        for line in &self.preamble {
            lines.push(line.as_str());
        }
        for section in &self.sections {
            lines.push(section.header_line.as_str());
            for line in &section.lines {
                lines.push(line.as_str());
            }
        }
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        if lines.is_empty() {
            return String::new();
        }
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }
}

fn parse_section_header(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn parse_key_value(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
        return None;
    }
    let (key, value) = trimmed.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some((key, value.trim()))
}

fn trailing_blank_start(lines: &[String]) -> usize {
    let mut index = lines.len();
    while index > 0 && lines[index - 1].trim().is_empty() {
        index -= 1;
    }
    index
}

/// Strips a single matching pair of double or single quotes from an INI value (matching `GetPrivateProfileStringW`).
pub fn unquote_profile_value(raw: &str) -> &str {
    raw.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(raw)
}
