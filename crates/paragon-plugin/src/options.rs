//! Declarative mod options, keybindings, INI persistence, and per-save co-save storage.

use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::resource::Resource;
use bevy_input::keyboard::KeyCode;
use paragon_gui::options_movie::{
    Choice as NativeChoice, Column as OptionsColumn, KeySection as NativeKeySection, Section as NativeSection,
    Tab as OptionsTab, Toggle as NativeToggle,
};
use paragon_input::bindings::CustomActionSpec;
use paragon_input::tables::Group;
use paragon_input::word::{InputWord, Modifiers};

pub use paragon_gui::options_movie::{Column as ModOptionsColumn, Tab as ModOptionsTab};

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

    /// Converts this chord into Dragon Age's DirectInput `InputWord` for `ActionKeys` / `KeyBindings.ini`.
    pub fn to_input_word(self) -> InputWord {
        let Some(code) = self.key.and_then(keycode_to_dik) else {
            return InputWord::NONE;
        };
        let mut mods = Modifiers::NONE;
        if self.shift {
            mods |= Modifiers::SHIFT;
        }
        if self.ctrl {
            mods |= Modifiers::CTRL;
        }
        if self.alt {
            mods |= Modifiers::ALT;
        }
        InputWord::key(code).with(mods)
    }
}

fn keycode_to_dik(key: KeyCode) -> Option<u16> {
    Some(match key {
        KeyCode::Escape => 0x01,
        KeyCode::Digit1 => 0x02,
        KeyCode::Digit2 => 0x03,
        KeyCode::Digit3 => 0x04,
        KeyCode::Digit4 => 0x05,
        KeyCode::Digit5 => 0x06,
        KeyCode::Digit6 => 0x07,
        KeyCode::Digit7 => 0x08,
        KeyCode::Digit8 => 0x09,
        KeyCode::Digit9 => 0x0A,
        KeyCode::Digit0 => 0x0B,
        KeyCode::Backspace => 0x0E,
        KeyCode::Tab => 0x0F,
        KeyCode::KeyQ => 0x10,
        KeyCode::KeyW => 0x11,
        KeyCode::KeyE => 0x12,
        KeyCode::KeyR => 0x13,
        KeyCode::KeyT => 0x14,
        KeyCode::KeyY => 0x15,
        KeyCode::KeyU => 0x16,
        KeyCode::KeyI => 0x17,
        KeyCode::KeyO => 0x18,
        KeyCode::KeyP => 0x19,
        KeyCode::Enter => 0x1C,
        KeyCode::KeyA => 0x1E,
        KeyCode::KeyS => 0x1F,
        KeyCode::KeyD => 0x20,
        KeyCode::KeyF => 0x21,
        KeyCode::KeyG => 0x22,
        KeyCode::KeyH => 0x23,
        KeyCode::KeyJ => 0x24,
        KeyCode::KeyK => 0x25,
        KeyCode::KeyL => 0x26,
        KeyCode::KeyZ => 0x2C,
        KeyCode::KeyX => 0x2D,
        KeyCode::KeyC => 0x2E,
        KeyCode::KeyV => 0x2F,
        KeyCode::KeyB => 0x30,
        KeyCode::KeyN => 0x31,
        KeyCode::KeyM => 0x32,
        KeyCode::Space => 0x39,
        KeyCode::F1 => 0x3B,
        KeyCode::F2 => 0x3C,
        KeyCode::F3 => 0x3D,
        KeyCode::F4 => 0x3E,
        KeyCode::F5 => 0x3F,
        KeyCode::F6 => 0x40,
        KeyCode::F7 => 0x41,
        KeyCode::F8 => 0x42,
        KeyCode::F9 => 0x43,
        KeyCode::F10 => 0x44,
        KeyCode::F11 => 0x57,
        KeyCode::F12 => 0x58,
        _ => return None,
    })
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

/// Value kind for a declarative mod option injected natively into Dragon Age's `optionsmenu.swf`
/// and persisted automatically to `<config_dir>/mods/<mod_id>.ini` (or `KeyBindings.ini` for keybindings).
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
    /// When `true`, renders a [`ModOptionValue::Choice`] as a native dropdown instead of a stepped slider.
    pub dropdown: bool,
    /// When `true`, refuses changes to this option while the party is in combat.
    pub out_of_combat_only: bool,
    /// Optional modal keymap name for keybindings (e.g., `"photo_cam"`). Modal keybinds never steal keys from
    /// vanilla actions and only fire while their keymap is active on [`ModOptionsRegistry`].
    pub keymap: Option<String>,
    /// Default value restored by the Options screen's Restore Defaults button.
    pub default_value: ModOptionValue,
}

impl ModOptionEntry {
    pub fn toggle(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: bool,
    ) -> Self {
        let value = ModOptionValue::Toggle(default);
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            default_value: value.clone(),
            value,
            dropdown: false,
            out_of_combat_only: false,
            keymap: None,
        }
    }

    pub fn choice(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        labels: Vec<String>,
        selected: usize,
    ) -> Self {
        let value = ModOptionValue::Choice { selected, labels };
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            default_value: value.clone(),
            value,
            dropdown: false,
            out_of_combat_only: false,
            keymap: None,
        }
    }

    pub fn dropdown(mut self) -> Self {
        self.dropdown = true;
        self
    }

    pub fn keybind(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: KeyChord,
    ) -> Self {
        let value = ModOptionValue::Keybind(default);
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            default_value: value.clone(),
            value,
            dropdown: false,
            out_of_combat_only: false,
            keymap: None,
        }
    }

    /// Declares a modal keybinding scoped to `keymap` (does not conflict with vanilla bindings when inactive).
    pub fn keybind_in_keymap(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: KeyChord,
        keymap: impl Into<String>,
    ) -> Self {
        let mut entry = Self::keybind(key, label, description, default);
        entry.keymap = Some(keymap.into());
        entry
    }

    pub fn in_keymap(mut self, keymap: impl Into<String>) -> Self {
        self.keymap = Some(keymap.into());
        self
    }

    pub fn out_of_combat_only(mut self) -> Self {
        self.out_of_combat_only = true;
        self
    }

    /// Native Scaleform `ClientOptions.<key>` token value string for toggles and choices.
    pub fn client_option_string(&self) -> Option<String> {
        match &self.value {
            ModOptionValue::Toggle(v) => Some(if *v { "1" } else { "0" }.to_owned()),
            ModOptionValue::Choice { selected, .. } => Some(selected.to_string()),
            ModOptionValue::Keybind(_) => None,
        }
    }
}

/// All options declared by one mod.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModOptionSection {
    pub mod_id: String,
    pub title: String,
    pub tab: OptionsTab,
    pub column: Option<OptionsColumn>,
    pub entries: Vec<ModOptionEntry>,
}

/// Global registry of declarative mod options, patched natively into `optionsmenu.swf` and persisted
/// to INI files (`paragon.ini` for built-in Paragon sections, `mods/<mod_id>.ini` for third-party mods).
#[derive(Resource, Default, Debug)]
pub struct ModOptionsRegistry {
    sections: Vec<ModOptionSection>,
    active_keymaps: BTreeSet<String>,
    /// Mods with committed or programmatic mutations pending INI persistence.
    dirty_mods: BTreeSet<String>,
    /// Snapshot of `(mod_id, key) -> value` captured while the Options menu is open.
    /// While `Some`, Options-menu edits (`handle_client_option_message`, `restore_tab_defaults`) defer
    /// disk persistence until [`Self::commit`], and [`Self::revert`] restores the snapshot.
    backup: Option<BTreeMap<(String, String), ModOptionValue>>,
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

    /// Activates or deactivates a modal keymap (e.g., `"photo_cam"`). While active, bindings in that keymap fire and
    /// suppress colliding vanilla actions.
    pub fn set_keymap_active(&mut self, keymap: impl Into<String>, active: bool) {
        let name = keymap.into();
        if active {
            self.active_keymaps.insert(name);
        } else {
            self.active_keymaps.remove(&name);
        }
    }

    pub fn is_keymap_active(&self, keymap: &str) -> bool {
        self.active_keymaps.contains(keymap)
    }

    pub fn active_keymaps(&self) -> &BTreeSet<String> {
        &self.active_keymaps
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
            self.dirty_mods.insert(section.mod_id.clone());
            if let Some(backup) = &mut self.backup {
                backup.insert((section.mod_id.clone(), entry.key.clone()), entry.value.clone());
            }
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
            self.dirty_mods.insert(section.mod_id.clone());
            if let Some(backup) = &mut self.backup {
                backup.insert((section.mod_id.clone(), entry.key.clone()), entry.value.clone());
            }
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
            self.dirty_mods.insert(section.mod_id.clone());
            if let Some(backup) = &mut self.backup {
                backup.insert((section.mod_id.clone(), entry.key.clone()), entry.value.clone());
            }
            self.version = self.version.wrapping_add(1);
            return true;
        }
        false
    }

    /// Captures a snapshot of current values when the Options menu opens.
    ///
    /// While a backup session is active, UI mutations through [`Self::handle_client_option_message`] and
    /// [`Self::restore_tab_defaults`] update live values without marking mods dirty for disk persistence until
    /// [`Self::commit`] is called; [`Self::revert`] restores the snapshot and closes the session.
    pub fn backup(&mut self) {
        self.backup = Some(self.snapshot_values());
    }

    /// Commits pending Options-menu changes: marks only mods whose values differ from the backup snapshot as dirty
    /// for INI persistence, and refreshes the snapshot so a subsequent `close()` -> [`Self::revert`] is a no-op.
    pub fn commit(&mut self) -> usize {
        let Some(prev) = &self.backup else {
            return 0;
        };
        let mut changed = 0;
        for section in &self.sections {
            for entry in &section.entries {
                if prev
                    .get(&(section.mod_id.clone(), entry.key.clone()))
                    .is_some_and(|old| *old != entry.value)
                {
                    self.dirty_mods.insert(section.mod_id.clone());
                    changed += 1;
                }
            }
        }
        self.backup = Some(self.snapshot_values());
        changed
    }

    /// Restores values captured by [`Self::backup`] and ends the Options-menu session.
    /// Returns the number of entries whose values changed.
    pub fn revert(&mut self) -> usize {
        let Some(prev) = self.backup.take() else {
            return 0;
        };
        let mut changed = 0;
        for section in &mut self.sections {
            for entry in &mut section.entries {
                if let Some(old) = prev.get(&(section.mod_id.clone(), entry.key.clone()))
                    && entry.value != *old
                {
                    entry.value = old.clone();
                    changed += 1;
                }
            }
        }
        if changed > 0 {
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    pub fn in_menu_session(&self) -> bool {
        self.backup.is_some()
    }

    fn snapshot_values(&self) -> BTreeMap<(String, String), ModOptionValue> {
        let mut map = BTreeMap::new();
        for section in &self.sections {
            for entry in &section.entries {
                map.insert((section.mod_id.clone(), entry.key.clone()), entry.value.clone());
            }
        }
        map
    }

    pub fn is_dirty(&self) -> bool {
        !self.dirty_mods.is_empty()
    }

    pub fn take_dirty(&mut self) -> bool {
        !self.take_dirty_mods().is_empty()
    }

    /// Returns and clears the set of `mod_id`s with committed/programmatic changes ready to be persisted to INI.
    pub fn take_dirty_mods(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.dirty_mods)
    }

    /// Builds native `optionsmenu.swf` tab sections (`Tab::Game`, `Tab::Video`, `Tab::Paragon`) from all registered mod
    /// toggles and choices.
    pub fn native_option_sections(&self) -> Vec<NativeSection> {
        self.sections
            .iter()
            .filter_map(|section| {
                let mut toggles = Vec::new();
                let mut choices = Vec::new();
                for entry in &section.entries {
                    match &entry.value {
                        ModOptionValue::Toggle(_) => toggles.push(NativeToggle {
                            option: entry.key.clone(),
                            label: entry.label.clone(),
                            tooltip: entry.description.clone(),
                        }),
                        ModOptionValue::Choice { labels, .. } => choices.push(NativeChoice {
                            option: entry.key.clone(),
                            label: entry.label.clone(),
                            tooltip: entry.description.clone(),
                            values: labels.clone(),
                            dropdown: entry.dropdown,
                        }),
                        ModOptionValue::Keybind(_) => {}
                    }
                }
                if toggles.is_empty() && choices.is_empty() {
                    return None;
                }
                Some(NativeSection {
                    title: section.title.clone(),
                    tab: section.tab,
                    column: section.column,
                    toggles,
                    choices,
                    buttons: Vec::new(),
                })
            })
            .collect()
    }

    /// Builds native `optionsmenu.swf` Controls → `Key Bindings` sections from all registered mod keybindings.
    pub fn native_key_sections(&self) -> Vec<NativeKeySection> {
        self.sections
            .iter()
            .filter_map(|section| {
                let actions: Vec<String> = section
                    .entries
                    .iter()
                    .filter(|e| matches!(e.value, ModOptionValue::Keybind(_)))
                    .map(|e| e.key.clone())
                    .collect();
                if actions.is_empty() {
                    return None;
                }
                Some(NativeKeySection {
                    title: section.title.clone(),
                    actions,
                })
            })
            .collect()
    }

    /// Builds `ActionKeys` custom action specifications for all registered mod keybindings.
    pub fn custom_action_specs(&self) -> Vec<CustomActionSpec> {
        let mut out = Vec::new();
        for section in &self.sections {
            for entry in &section.entries {
                if let ModOptionValue::Keybind(chord) = entry.value {
                    out.push(CustomActionSpec {
                        name: entry.key.clone(),
                        label: entry.label.clone(),
                        section: section.title.clone(),
                        defaults: [chord.to_input_word(), InputWord::NONE],
                        allowed_groups: vec![Group::GameModeExplore, Group::GameModeCombat],
                        keymap: entry.keymap.clone(),
                    });
                }
            }
        }
        out
    }

    /// Returns all `(option_key, string_value)` pairs for `Tree::mod_options` (`ClientOptions.<key>`).
    pub fn client_option_tokens(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for section in &self.sections {
            for entry in &section.entries {
                if let Some(val) = entry.client_option_string() {
                    out.push((entry.key.clone(), val));
                }
            }
        }
        out
    }

    /// Handles a `ClientOptions.SetClientOptionMessage <option> <value>` from `optionsmenu.swf`.
    /// Returns `Some(effective_value_str)` if `option` belongs to a registered mod (even when refused in combat,
    /// returning the unchanged value so `optionsmenu.swf` snaps the control back).
    pub fn handle_client_option_message(&mut self, option: &str, raw_value: &str, in_combat: bool) -> Option<String> {
        let defer_persist = self.backup.is_some();
        for section in &mut self.sections {
            let Some(entry) = section.entries.iter_mut().find(|e| e.key == option) else {
                continue;
            };
            if entry.out_of_combat_only && in_combat {
                return entry.client_option_string();
            }
            let mod_id = section.mod_id.clone();
            match &mut entry.value {
                ModOptionValue::Toggle(v) => {
                    let wanted = raw_value.trim() == "1" || raw_value.trim().eq_ignore_ascii_case("true");
                    if *v != wanted {
                        *v = wanted;
                        if !defer_persist {
                            self.dirty_mods.insert(mod_id);
                        }
                        self.version = self.version.wrapping_add(1);
                    }
                    return entry.client_option_string();
                }
                ModOptionValue::Choice { selected, labels } => {
                    if let Ok(parsed) = raw_value.trim().parse::<f32>() {
                        let idx = (parsed.round() as isize).clamp(0, labels.len().saturating_sub(1) as isize) as usize;
                        if idx < labels.len() && *selected != idx {
                            *selected = idx;
                            if !defer_persist {
                                self.dirty_mods.insert(mod_id);
                            }
                            self.version = self.version.wrapping_add(1);
                        }
                    }
                    return entry.client_option_string();
                }
                ModOptionValue::Keybind(_) => return None,
            }
        }
        None
    }

    /// Restores default values for all mod options on `tab` (matching `ClientOptions.RestoreDefaults <group>`).
    ///
    /// Entries marked [`ModOptionEntry::out_of_combat_only`] are preserved while `in_combat` is `true`, and
    /// their retained `(key, value)` client tokens are returned so the UI can snap those controls back.
    pub fn restore_tab_defaults(&mut self, tab: OptionsTab, in_combat: bool) -> Vec<(String, String)> {
        let defer_persist = self.backup.is_some();
        let mut changed = false;
        let mut retained = Vec::new();
        for section in &mut self.sections {
            if section.tab != tab {
                continue;
            }
            let mut section_changed = false;
            for entry in &mut section.entries {
                if matches!(entry.value, ModOptionValue::Keybind(_)) {
                    continue;
                }
                if entry.out_of_combat_only && in_combat {
                    if let Some(val) = entry.client_option_string() {
                        retained.push((entry.key.clone(), val));
                    }
                    continue;
                }
                if entry.value != entry.default_value {
                    entry.value = entry.default_value.clone();
                    section_changed = true;
                }
            }
            if section_changed {
                changed = true;
                if !defer_persist {
                    self.dirty_mods.insert(section.mod_id.clone());
                }
            }
        }
        if changed {
            self.version = self.version.wrapping_add(1);
        }
        retained
    }

    /// Serializes one mod's section into a clean human-readable INI string.
    pub fn serialize_ini(&self, mod_id: &str) -> Option<String> {
        let section = self.sections.iter().find(|s| s.mod_id == mod_id)?;
        let mut out = format!("# {} settings\n", section.title);
        write_ini_section(&mut out, &section.mod_id, section);
        Some(out)
    }

    /// Serializes multiple registered sections into a single multi-section INI string using the given
    /// `(mod_id, section_header)` pairs in order.
    ///
    /// Returns `None` if none of the requested `mod_id`s are registered.
    pub fn serialize_ini_sections(&self, sections: &[(&str, &str)]) -> Option<String> {
        let mut out = String::new();
        for &(mod_id, header) in sections {
            let Some(section) = self.sections.iter().find(|s| s.mod_id == mod_id) else {
                continue;
            };
            if !out.is_empty() {
                out.push('\n');
            }
            write_ini_section(&mut out, header, section);
        }
        (!out.is_empty()).then_some(out)
    }

    /// Loads `key = value` pairs from a single-mod INI string into a registered mod's section, ignoring section
    /// headers.
    pub fn apply_ini(&mut self, mod_id: &str, ini: &str) {
        let Some(section) = self.sections.iter_mut().find(|s| s.mod_id == mod_id) else {
            return;
        };
        let mut changed = false;
        for raw_line in ini.trim_start_matches('\u{feff}').lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            if apply_ini_kv_line(section, line) {
                changed = true;
            }
        }
        if changed {
            self.version = self.version.wrapping_add(1);
        }
    }

    /// Loads `key = value` pairs belonging to `[<section_name>]` (matched ASCII case-insensitively) from a
    /// multi-section INI string into the registered mod `mod_id`.
    ///
    /// Returns `true` if a matching `[<section_name>]` header was present in `ini`, or `false` if the section
    /// was absent (or `mod_id` is not registered).
    pub fn apply_ini_section(&mut self, mod_id: &str, section_name: &str, ini: &str) -> bool {
        let Some(section) = self.sections.iter_mut().find(|s| s.mod_id == mod_id) else {
            return false;
        };
        let mut in_target_section = false;
        let mut found_section = false;
        let mut changed = false;
        for raw_line in ini.trim_start_matches('\u{feff}').lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(header) = parse_ini_section_header(line) {
                in_target_section = header.eq_ignore_ascii_case(section_name);
                if in_target_section {
                    found_section = true;
                }
                continue;
            }
            if !in_target_section {
                continue;
            }
            if apply_ini_kv_line(section, line) {
                changed = true;
            }
        }
        if changed {
            self.version = self.version.wrapping_add(1);
        }
        found_section
    }
}

fn write_ini_section(out: &mut String, header: &str, section: &ModOptionSection) {
    out.push_str(&format!("[{header}]\n"));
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
}

fn parse_ini_section_header(line: &str) -> Option<&str> {
    let header = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    (!header.is_empty()).then_some(header)
}

fn apply_ini_kv_line(section: &mut ModOptionSection, line: &str) -> bool {
    let Some((k, v)) = line.split_once('=') else {
        return false;
    };
    let key = k.trim();
    let val = v.trim();
    let Some(entry) = section.entries.iter_mut().find(|e| e.key == key) else {
        return false;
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
                return true;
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
                return true;
            }
        }
        ModOptionValue::Keybind(chord) => {
            let parsed = KeyChord::parse(val);
            if *chord != parsed {
                *chord = parsed;
                return true;
            }
        }
    }
    false
}

/// Per-save JSON co-save sidecar data persisted alongside every saved game (`<save>.cosave.json`).
///
/// Write your mod's save payload during [`crate::ModStage::OnSaveCapture`] (gated by
/// [`crate::hooks::on_save_capture`]) and read it back during [`crate::ModStage::OnSaveRestore`]
/// (gated by [`crate::hooks::on_save_restore`]).
#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub struct ModCoSave {
    entries: BTreeMap<String, serde_json::Value>,
}

impl ModCoSave {
    /// Stores a raw JSON value under `mod_id`.
    pub fn write_value(&mut self, mod_id: impl Into<String>, value: serde_json::Value) {
        self.entries.insert(mod_id.into(), value);
    }

    /// Reads the raw JSON value stored under `mod_id`, if present.
    pub fn read_value(&self, mod_id: &str) -> Option<&serde_json::Value> {
        self.entries.get(mod_id)
    }

    /// Serializes `value` to JSON and stores it under `mod_id`.
    pub fn write<T: serde::Serialize>(
        &mut self,
        mod_id: impl Into<String>,
        value: &T,
    ) -> Result<(), serde_json::Error> {
        let json = serde_json::to_value(value)?;
        self.entries.insert(mod_id.into(), json);
        Ok(())
    }

    /// Deserializes the JSON value stored under `mod_id` into `T`.
    pub fn read<T: serde::de::DeserializeOwned>(&self, mod_id: &str) -> Option<T> {
        let value = self.entries.get(mod_id)?;
        serde_json::from_value(value.clone()).ok()
    }

    /// Removes and returns the entry for `mod_id`, if present.
    pub fn remove(&mut self, mod_id: &str) -> Option<serde_json::Value> {
        self.entries.remove(mod_id)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn entries(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.entries
    }

    pub fn set_entries(&mut self, entries: BTreeMap<String, serde_json::Value>) {
        self.entries = entries;
    }

    /// Serializes all co-save entries to a pretty-printed JSON object keyed by `mod_id`.
    pub fn encode(&self) -> String {
        serde_json::to_string_pretty(&self.entries).expect("ModCoSave entries are valid JSON")
    }

    /// Parses a co-save JSON object created by [`Self::encode`]. Rejects non-object or invalid JSON.
    pub fn decode(text: &str) -> Option<Self> {
        let entries: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).ok()?;
        Some(Self { entries })
    }
}
