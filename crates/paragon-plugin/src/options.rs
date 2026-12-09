//! Declarative mod options, keybindings, INI persistence, and per-save co-save storage.

use std::collections::BTreeMap;

use bevy_ecs::resource::Resource;
use bevy_input::keyboard::KeyCode;

/// A single keybinding chord (key + optional Ctrl/Alt/Shift modifiers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub key: Option<KeyCode>,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl KeyChord {
    pub const NONE: Self = Self {
        key: None,
        ctrl: false,
        alt: false,
        shift: false,
    };

    pub const fn key(key: KeyCode) -> Self {
        Self {
            key: Some(key),
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub const fn with_modifiers(key: KeyCode, ctrl: bool, alt: bool, shift: bool) -> Self {
        Self {
            key: Some(key),
            ctrl,
            alt,
            shift,
        }
    }

    pub fn is_bound(self) -> bool {
        self.key.is_some()
    }

    /// Formats the chord for display and INI serialization (e.g., `"Enter"`, `"Ctrl+T"`, `"None"`).
    pub fn display(self) -> String {
        let Some(key) = self.key else {
            return "None".to_owned();
        };
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        out.push_str(key_name(key));
        out
    }

    /// Parses a chord string produced by [`Self::display`].
    pub fn parse(text: &str) -> Self {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return Self::NONE;
        }
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key = None;
        for part in trimmed.split('+') {
            let p = part.trim();
            if p.eq_ignore_ascii_case("ctrl") || p.eq_ignore_ascii_case("control") {
                ctrl = true;
            } else if p.eq_ignore_ascii_case("alt") {
                alt = true;
            } else if p.eq_ignore_ascii_case("shift") {
                shift = true;
            } else {
                key = parse_key_name(p);
            }
        }
        Self { key, ctrl, alt, shift }
    }

    /// True when this chord was just pressed this frame.
    pub fn just_pressed(self, keys: &bevy_input::ButtonInput<KeyCode>) -> bool {
        let Some(key) = self.key else {
            return false;
        };
        if !keys.just_pressed(key) {
            return false;
        }
        let ctrl_down = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        let alt_down = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
        let shift_down = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        ctrl_down == self.ctrl && alt_down == self.alt && shift_down == self.shift
    }
}

fn key_name(key: KeyCode) -> &'static str {
    match key {
        KeyCode::Enter => "Enter",
        KeyCode::Space => "Space",
        KeyCode::Tab => "Tab",
        KeyCode::Escape => "Escape",
        KeyCode::Backspace => "Backspace",
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        _ => "Other",
    }
}

fn parse_key_name(name: &str) -> Option<KeyCode> {
    match name.to_ascii_uppercase().as_str() {
        "ENTER" | "RETURN" => Some(KeyCode::Enter),
        "SPACE" => Some(KeyCode::Space),
        "TAB" => Some(KeyCode::Tab),
        "ESCAPE" | "ESC" => Some(KeyCode::Escape),
        "BACKSPACE" => Some(KeyCode::Backspace),
        "A" => Some(KeyCode::KeyA),
        "B" => Some(KeyCode::KeyB),
        "C" => Some(KeyCode::KeyC),
        "D" => Some(KeyCode::KeyD),
        "E" => Some(KeyCode::KeyE),
        "F" => Some(KeyCode::KeyF),
        "G" => Some(KeyCode::KeyG),
        "H" => Some(KeyCode::KeyH),
        "I" => Some(KeyCode::KeyI),
        "J" => Some(KeyCode::KeyJ),
        "K" => Some(KeyCode::KeyK),
        "L" => Some(KeyCode::KeyL),
        "M" => Some(KeyCode::KeyM),
        "N" => Some(KeyCode::KeyN),
        "O" => Some(KeyCode::KeyO),
        "P" => Some(KeyCode::KeyP),
        "Q" => Some(KeyCode::KeyQ),
        "R" => Some(KeyCode::KeyR),
        "S" => Some(KeyCode::KeyS),
        "T" => Some(KeyCode::KeyT),
        "U" => Some(KeyCode::KeyU),
        "V" => Some(KeyCode::KeyV),
        "W" => Some(KeyCode::KeyW),
        "X" => Some(KeyCode::KeyX),
        "Y" => Some(KeyCode::KeyY),
        "Z" => Some(KeyCode::KeyZ),
        "0" => Some(KeyCode::Digit0),
        "1" => Some(KeyCode::Digit1),
        "2" => Some(KeyCode::Digit2),
        "3" => Some(KeyCode::Digit3),
        "4" => Some(KeyCode::Digit4),
        "5" => Some(KeyCode::Digit5),
        "6" => Some(KeyCode::Digit6),
        "7" => Some(KeyCode::Digit7),
        "8" => Some(KeyCode::Digit8),
        "9" => Some(KeyCode::Digit9),
        "F1" => Some(KeyCode::F1),
        "F2" => Some(KeyCode::F2),
        "F3" => Some(KeyCode::F3),
        "F4" => Some(KeyCode::F4),
        "F5" => Some(KeyCode::F5),
        "F6" => Some(KeyCode::F6),
        "F7" => Some(KeyCode::F7),
        "F8" => Some(KeyCode::F8),
        "F9" => Some(KeyCode::F9),
        "F10" => Some(KeyCode::F10),
        "F11" => Some(KeyCode::F11),
        "F12" => Some(KeyCode::F12),
        _ => None,
    }
}

/// Value kind for a declarative mod option displayed in Paragon's built-in Mod Settings overlay
/// (`F9`) and persisted automatically to `<config_dir>/mods/<mod_id>.ini`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModOptionValue {
    Toggle(bool),
    Choice { selected: usize, labels: Vec<String> },
    Keybind(KeyChord),
}

/// One registered option entry belonging to a mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOptionEntry {
    pub key: String,
    pub label: String,
    pub description: String,
    pub value: ModOptionValue,
    /// When `true`, the Mod Settings UI disables changing this option while the party is in combat.
    pub out_of_combat_only: bool,
}

impl ModOptionEntry {
    pub fn toggle(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: bool,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            value: ModOptionValue::Toggle(default),
            out_of_combat_only: false,
        }
    }

    pub fn choice(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        labels: Vec<String>,
        selected: usize,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            value: ModOptionValue::Choice { selected, labels },
            out_of_combat_only: false,
        }
    }

    pub fn keybind(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: KeyChord,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            value: ModOptionValue::Keybind(default),
            out_of_combat_only: false,
        }
    }

    pub fn out_of_combat_only(mut self) -> Self {
        self.out_of_combat_only = true;
        self
    }
}

/// All options declared by one mod.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModOptionSection {
    pub mod_id: String,
    pub title: String,
    pub entries: Vec<ModOptionEntry>,
}

/// Global registry of declarative mod options, rendered automatically by Paragon's built-in Mod
/// Settings overlay (`F9`) and persisted per-mod to INI files.
#[derive(Resource, Default, Debug)]
pub struct ModOptionsRegistry {
    sections: Vec<ModOptionSection>,
    dirty: bool,
    version: u64,
}

impl ModOptionsRegistry {
    /// Registers or replaces a mod's options section.
    pub fn register_section(&mut self, section: ModOptionSection) {
        if let Some(existing) = self.sections.iter_mut().find(|s| s.mod_id == section.mod_id) {
            *existing = section;
        } else {
            self.sections.push(section);
        }
        self.version = self.version.wrapping_add(1);
    }

    pub fn sections(&self) -> &[ModOptionSection] {
        &self.sections
    }

    pub fn sections_mut(&mut self) -> &mut [ModOptionSection] {
        &mut self.sections
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn get(&self, mod_id: &str, key: &str) -> Option<&ModOptionValue> {
        self.sections
            .iter()
            .find(|s| s.mod_id == mod_id)?
            .entries
            .iter()
            .find(|e| e.key == key)
            .map(|e| &e.value)
    }

    pub fn get_bool(&self, mod_id: &str, key: &str) -> Option<bool> {
        match self.get(mod_id, key)? {
            ModOptionValue::Toggle(v) => Some(*v),
            _ => None,
        }
    }

    pub fn get_choice(&self, mod_id: &str, key: &str) -> Option<usize> {
        match self.get(mod_id, key)? {
            ModOptionValue::Choice { selected, .. } => Some(*selected),
            _ => None,
        }
    }

    pub fn get_keybind(&self, mod_id: &str, key: &str) -> Option<KeyChord> {
        match self.get(mod_id, key)? {
            ModOptionValue::Keybind(k) => Some(*k),
            _ => None,
        }
    }

    pub fn set_bool(&mut self, mod_id: &str, key: &str, value: bool) -> bool {
        if let Some(section) = self.sections.iter_mut().find(|s| s.mod_id == mod_id)
            && let Some(entry) = section.entries.iter_mut().find(|e| e.key == key)
            && let ModOptionValue::Toggle(v) = &mut entry.value
            && *v != value
        {
            *v = value;
            self.dirty = true;
            self.version = self.version.wrapping_add(1);
            return true;
        }
        false
    }

    pub fn set_choice(&mut self, mod_id: &str, key: &str, index: usize) -> bool {
        if let Some(section) = self.sections.iter_mut().find(|s| s.mod_id == mod_id)
            && let Some(entry) = section.entries.iter_mut().find(|e| e.key == key)
            && let ModOptionValue::Choice { selected, labels } = &mut entry.value
            && index < labels.len()
            && *selected != index
        {
            *selected = index;
            self.dirty = true;
            self.version = self.version.wrapping_add(1);
            return true;
        }
        false
    }

    pub fn set_keybind(&mut self, mod_id: &str, key: &str, chord: KeyChord) -> bool {
        if let Some(section) = self.sections.iter_mut().find(|s| s.mod_id == mod_id)
            && let Some(entry) = section.entries.iter_mut().find(|e| e.key == key)
            && let ModOptionValue::Keybind(k) = &mut entry.value
            && *k != chord
        {
            *k = chord;
            self.dirty = true;
            self.version = self.version.wrapping_add(1);
            return true;
        }
        false
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    /// Serializes one mod's section into a clean human-readable INI string.
    pub fn serialize_ini(&self, mod_id: &str) -> Option<String> {
        let section = self.sections.iter().find(|s| s.mod_id == mod_id)?;
        let mut out = format!("# {} settings\n[{}]\n", section.title, section.mod_id);
        for entry in &section.entries {
            if !entry.description.is_empty() {
                out.push_str(&format!("# {}\n", entry.description));
            }
            let val = match &entry.value {
                ModOptionValue::Toggle(v) => if *v { "true" } else { "false" }.to_owned(),
                ModOptionValue::Choice { selected, labels } => {
                    labels.get(*selected).cloned().unwrap_or_else(|| selected.to_string())
                }
                ModOptionValue::Keybind(chord) => chord.display(),
            };
            out.push_str(&format!("{} = {}\n", entry.key, val));
        }
        Some(out)
    }

    /// Loads key=value pairs from an INI string into a registered mod's section.
    pub fn apply_ini(&mut self, mod_id: &str, ini: &str) {
        let Some(section) = self.sections.iter_mut().find(|s| s.mod_id == mod_id) else {
            return;
        };
        let mut changed = false;
        for raw_line in ini.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            let Some(entry) = section.entries.iter_mut().find(|e| e.key == key) else {
                continue;
            };
            match &mut entry.value {
                ModOptionValue::Toggle(b) => {
                    let parsed = match val.to_ascii_lowercase().as_str() {
                        "1" | "true" | "yes" | "on" => Some(true),
                        "0" | "false" | "no" | "off" => Some(false),
                        _ => None,
                    };
                    if let Some(p) = parsed
                        && *b != p
                    {
                        *b = p;
                        changed = true;
                    }
                }
                ModOptionValue::Choice { selected, labels } => {
                    let found = labels
                        .iter()
                        .position(|l| l.eq_ignore_ascii_case(val))
                        .or_else(|| val.parse::<usize>().ok().filter(|&i| i < labels.len()));
                    if let Some(idx) = found
                        && *selected != idx
                    {
                        *selected = idx;
                        changed = true;
                    }
                }
                ModOptionValue::Keybind(chord) => {
                    let parsed = KeyChord::parse(val);
                    if *chord != parsed {
                        *chord = parsed;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.version = self.version.wrapping_add(1);
        }
    }
}

/// Per-save co-save sidecar data persisted alongside every saved game.
///
/// Write your mod's save payload during [`crate::ModStage::OnSaveCapture`] (gated by
/// [`crate::hooks::on_save_capture`]) and read it back during [`crate::ModStage::OnSaveRestore`]
/// (gated by [`crate::hooks::on_save_restore`]).
#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub struct ModCoSave {
    entries: BTreeMap<String, String>,
}

impl ModCoSave {
    pub fn write_text(&mut self, mod_id: impl Into<String>, payload: String) {
        self.entries.insert(mod_id.into(), payload);
    }

    pub fn read_text(&self, mod_id: &str) -> Option<&str> {
        self.entries.get(mod_id).map(String::as_str)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn entries(&self) -> &BTreeMap<String, String> {
        &self.entries
    }

    pub fn set_entries(&mut self, entries: BTreeMap<String, String>) {
        self.entries = entries;
    }

    /// Serializes all co-save entries to a deterministic line-delimited text format.
    pub fn encode(&self) -> String {
        let mut out = String::from("paragon_cosave 1\n");
        for (mod_id, payload) in &self.entries {
            let len = payload.len();
            out.push_str(&format!("mod {mod_id} {len}\n"));
            out.push_str(payload);
            out.push('\n');
        }
        out.push_str("end\n");
        out
    }

    /// Parses a co-save file created by [`Self::encode`].
    pub fn decode(mut text: &str) -> Option<Self> {
        let header = next_line(&mut text)?;
        if header != "paragon_cosave 1" {
            return None;
        }
        let mut entries = BTreeMap::new();
        while let Some(line) = next_line(&mut text) {
            if line == "end" {
                return Some(Self { entries });
            }
            let rest = line.strip_prefix("mod ")?;
            let (mod_id, len_str) = rest.rsplit_once(' ')?;
            let len: usize = len_str.parse().ok()?;
            if text.len() < len {
                return None;
            }
            let payload = text[..len].to_owned();
            text = &text[len..];
            if text.starts_with('\r') {
                text = &text[1..];
            }
            if text.starts_with('\n') {
                text = &text[1..];
            }
            entries.insert(mod_id.to_owned(), payload);
        }
        None
    }
}

fn next_line<'a>(input: &mut &'a str) -> Option<&'a str> {
    if input.is_empty() {
        return None;
    }
    let (line, rest) = match input.find('\n') {
        Some(idx) => (&input[..idx], &input[idx + 1..]),
        None => (*input, ""),
    };
    *input = rest;
    Some(line.strip_suffix('\r').unwrap_or(line))
}
