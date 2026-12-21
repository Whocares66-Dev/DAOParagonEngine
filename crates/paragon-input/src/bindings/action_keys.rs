use super::is_key_valid;
use crate::tables::{
    Action, DEFAULT_KEYS, Group, INI_SECTION, UNASSIGNED, ini_text, ini_value, parse, write_ini_value,
};
use crate::word::{InputWord, Modifiers, mouse};
use std::collections::{BTreeSet, HashMap};

/// Prefix for mod action text checked against [`crate::modes::InputModes`].
pub const MOD_ACTION_PREFIX: &str = "ModAction ";

/// Definition of a mod-registered custom key-bound action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomActionSpec {
    pub name: String,
    pub label: String,
    pub section: String,
    pub defaults: [InputWord; 2],
    pub allowed_groups: Vec<Group>,
    /// Optional modal keymap name (e.g., `"photo_cam"`). Actions in a named keymap never conflict
    /// with vanilla or global bindings, and only fire (and suppress vanilla keys) while active.
    pub keymap: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CustomActionState {
    spec: CustomActionSpec,
    keys: [InputWord; 2],
    changed: u8,
}

/// The action name whose keymap rows the exe passes over (`ResetKeys` 0x006EA9F0, the literal at 0x00B13AA0 compared
/// with the label less its slot suffix, 0x006EAB70).
const DEBUG_TELEPORT_LABEL: &str = "TeleportPlayer--DEBUG";

/// Each action's two keys (`PrimaryMappedKey`, `SecondaryMappedKey`; the words at +0x110 and +0x114),
/// [`InputWord::NONE`] for none, and which of them changed since `KeyBindings.ini` was last read or written.
#[derive(Clone, Debug, Default)]
pub struct ActionKeys {
    keys: HashMap<Action, [InputWord; 2]>,
    /// The action's +0x138: bit 0 its first key, bit 1 its second. Every set of a slot sets its bit
    /// (`GroupedInputs::SetKey` 0x00893A40, `|= 1 << slot`); `LoadFromConfig` (0x00895580) makes them the slots the
    /// file lacks, and `SaveToConfig` (0x00895980) writes the slots whose bit is set and clears them.
    changed: HashMap<Action, u8>,
    /// Mod-registered custom actions persisted in `KeyBindings.ini` alongside built-in actions.
    custom: Vec<CustomActionState>,
    /// Currently active modal keymaps (actions with `spec.keymap == Some(km)`).
    active_keymaps: BTreeSet<String>,
}

// ReadIniString (0x0089571F) treats an empty value as missing. Only an explicit unassignment clears a default.
fn read_binding_slot(ini: &str, name: &str, slot: usize) -> Option<InputWord> {
    let label = format!("{name}_{slot}");
    let value = ini_value(ini, INI_SECTION, &label).filter(|v| !v.is_empty())?;
    Some(if value == UNASSIGNED {
        InputWord::NONE
    } else {
        parse(value)
    })
}

impl ActionKeys {
    /// The keys as the game starts with them: `ResetKeys` (called at 0x006418B2 by `GameModeController::Initialize`),
    /// then `LoadKeyBindings` (whose CALL of `LoadFromConfig` is 0x006EA947). `keymap` is keymap.gda's rows in table
    /// order, each its `Label` and its key's text in the language's column (`en-us`'s, the one Paragon plays in: the
    /// exe falls back to it for a language without); `ini` the player's `KeyBindings.ini`, where there is one.
    pub fn load(keymap: impl IntoIterator<Item = (String, String)>, ini: Option<&str>) -> Self {
        let mut keys = Self::default();
        keys.reset(keymap);
        if let Some(ini) = ini {
            keys.load_from_config(ini);
        }
        keys
    }

    /// Undo an Options edit without rolling back mod registrations or the active input modes.
    pub fn restore_bindings(&mut self, original: Self) {
        self.keys = original.keys;
        self.changed = original.changed;
        for (current, saved) in self.custom.iter_mut().zip(original.custom) {
            // Registration preserves order and appends new actions.
            current.keys = saved.keys;
            current.changed = saved.changed;
        }
    }

    /// `ResetKeys` (0x006EA9F0), as the game's start and the Controls tab's Restore Defaults (`RestoreTabDefaults`
    /// 0x005E5F40, tab 2) make it: every key cleared (`ClearKeys` 0x00893D70, the CALL at 0x006EAA36), the defaults
    /// (0x006E9510, the CALL at 0x006EAA3B), keymap.gda's rows in table order (those of `TeleportPlayer--DEBUG` passed
    /// over), then the two given in code. Each goes through `SetKey` without its report, so a key the action does not
    /// take is left out.
    pub fn reset(&mut self, keymap: impl IntoIterator<Item = (String, String)>) {
        self.clear_keys();
        self.set_default_key_bindings();
        // keymap.gda (0x006EAAE0 to 0x006EAC64): the label less its last two characters is the action, `_0` or `_1` the
        // slot; each row's key parsed (`InputWord::Parse` 0x008823C0) and set through `SetKey` (the CALL at
        // 0x006EAC00).
        for (label, text) in keymap {
            if let Some((action, slot)) = keymap_label(&label) {
                self.set_key(action, slot, parse(&text));
            }
        }
        // `SetPerformActionKeys` after the keymap's rows (the CALL at 0x006EAC6A).
        self.set_perform_action_keys();
        // Reset mod-registered custom actions back to their defaults.
        for idx in 0..self.custom.len() {
            let defaults = self.custom[idx].spec.defaults;
            let keymap = self.custom[idx].spec.keymap.clone();
            for slot in 0..2 {
                let key = defaults[slot];
                if !key.is_none() {
                    if keymap.is_none() {
                        let _ = self.take_key(key);
                    } else {
                        let _ = self.take_key_custom(key, keymap.as_deref(), None);
                    }
                }
                self.custom[idx].keys[slot] = key;
                self.custom[idx].changed |= 1 << slot;
            }
        }
    }

    /// Activates or deactivates a modal custom keymap (e.g. `"photo_cam"`).
    pub fn set_keymap_active(&mut self, keymap: &str, active: bool) {
        if active {
            self.active_keymaps.insert(keymap.to_owned());
        } else {
            self.active_keymaps.remove(keymap);
        }
    }

    /// Returns whether modal keymap `keymap` is currently active.
    pub fn is_keymap_active(&self, keymap: &str) -> bool {
        self.active_keymaps.contains(keymap)
    }

    /// Returns true if any modal keymap is active.
    pub fn has_active_keymap(&self) -> bool {
        !self.active_keymaps.is_empty()
    }

    /// Returns all currently active modal keymap names.
    pub fn active_keymaps(&self) -> &BTreeSet<String> {
        &self.active_keymaps
    }

    /// Returns all custom action names that are currently held down.
    ///
    /// When any modal keymap is active, only actions belonging to an active modal keymap are reported.
    pub fn held_custom_actions(&self, is_word_down: impl Fn(InputWord) -> bool) -> Vec<String> {
        let modal_active = self.has_active_keymap();
        let mut held = Vec::new();
        for c in &self.custom {
            let allowed = match &c.spec.keymap {
                Some(km) => self.active_keymaps.contains(km),
                None => !modal_active,
            };
            if !allowed {
                continue;
            }
            if c.keys.iter().any(|&w| !w.is_none() && is_word_down(w)) {
                held.push(c.spec.name.clone());
            }
        }
        held
    }

    /// Registers a custom mod action (idempotent by action name). Applies its defaults without overriding existing
    /// bindings if already registered.
    pub fn register_custom_action(&mut self, spec: CustomActionSpec) {
        if let Some(existing) = self.custom.iter_mut().find(|c| c.spec.name == spec.name) {
            existing.spec = spec;
            return;
        }
        let defaults = spec.defaults;
        self.custom.push(CustomActionState {
            spec,
            keys: defaults,
            changed: 0,
        });
    }

    /// Lists all registered custom mod actions in registration order.
    pub fn custom_actions(&self) -> impl Iterator<Item = &CustomActionSpec> {
        self.custom.iter().map(|c| &c.spec)
    }

    /// Returns whether `name` is a registered custom mod action.
    pub fn has_custom_action(&self, name: &str) -> bool {
        self.custom.iter().any(|c| c.spec.name == name)
    }

    /// Returns the currently bound key word for custom action `name` in `slot` (0 primary, 1 secondary).
    pub fn get_custom(&self, name: &str, slot: usize) -> InputWord {
        self.custom
            .iter()
            .find(|c| c.spec.name == name)
            .map_or(InputWord::NONE, |c| c.keys[slot])
    }

    /// Sets custom action `name`'s `slot` to `key`, clearing conflicts within the same scope (built-in + global
    /// custom actions for global bindings, or same modal keymap for modal bindings).
    /// Returns `(cleared_builtin, cleared_custom_label)` if another action lost `key`.
    pub fn set_custom_key(
        &mut self,
        name: &str,
        slot: usize,
        key: InputWord,
    ) -> Option<(Option<Action>, Option<String>)> {
        let idx = self.custom.iter().position(|c| c.spec.name == name)?;
        if slot >= 2 {
            return None;
        }
        let keymap = self.custom[idx].spec.keymap.clone();
        let lost_builtin = if keymap.is_none() {
            self.take_key_builtin(key)
        } else {
            None
        };
        let lost_custom = self.take_key_custom(key, keymap.as_deref(), Some(name));
        self.custom[idx].keys[slot] = key;
        self.custom[idx].changed |= 1 << slot;
        Some((lost_builtin, lost_custom))
    }

    /// `LoadFromConfig` (0x00895580, `LoadKeyBindings` 0x006EA8F0's; vanilla reads it on every Options close,
    /// `RevertAll` 0x005E5F60 -> `CopyTabFrom` 0x005E49C0 for the Controls tab): the actions in table order (the loop
    /// over the actions vector, 0x008955E0), skipping the actions the game gives in code (the hidden byte +0x119), each
    /// action's slot 0 then slot 1 looked up as the ini names it, `<Action>_0` and `<Action>_1` in "Key Bindings"; each
    /// key present taken from any other action (`TakeKey`, 0x0089573A and 0x00895863), then set (0x00895783,
    /// 0x008958AA). The action's changed bits are then the slots the file lacks (0x00895917).
    pub fn load_from_config(&mut self, ini: &str) {
        for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
            let mut missing = 0;
            for slot in 0..2 {
                let Some(key) = read_binding_slot(ini, action.name(), slot) else {
                    missing |= 1 << slot;
                    continue;
                };
                self.take_key(key);
                self.set(action, slot, key);
            }
            self.changed.insert(action, missing);
        }
        for idx in 0..self.custom.len() {
            let name = self.custom[idx].spec.name.clone();
            let keymap = self.custom[idx].spec.keymap.clone();
            let mut missing = 0;
            for slot in 0..2 {
                let Some(key) = read_binding_slot(ini, &name, slot) else {
                    missing |= 1 << slot;
                    continue;
                };
                if keymap.is_none() {
                    self.take_key(key);
                } else {
                    let _ = self.take_key_custom(key, keymap.as_deref(), Some(&name));
                }
                self.custom[idx].keys[slot] = key;
                self.custom[idx].changed |= 1 << slot;
            }
            self.custom[idx].changed = missing;
        }
    }

    /// Formats every changed shown action and custom action onto `ini` without clearing their dirty flags.
    /// Call [`Self::clear_changed_for_config`] only after the resulting text has been persisted to disk so a failed
    /// write preserves the pending changes for a retry.
    pub fn format_for_config(&self, ini: &str) -> String {
        let mut text = ini.to_owned();
        let mut write_slots = |name: &str, changed: u8, keys: [InputWord; 2]| {
            for (slot, word) in keys.into_iter().enumerate() {
                if changed & (1 << slot) != 0 {
                    let label = format!("{name}_{slot}");
                    let value = ini_text(word);
                    let value = if value.is_empty() { UNASSIGNED } else { &value };
                    text = write_ini_value(&text, INI_SECTION, &label, value);
                }
            }
        };
        for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
            let changed = self.changed.get(&action).copied().unwrap_or(0);
            if changed != 0 {
                write_slots(
                    action.name(),
                    changed,
                    self.keys.get(&action).copied().unwrap_or_default(),
                );
            }
        }
        for custom in &self.custom {
            write_slots(&custom.spec.name, custom.changed, custom.keys);
        }
        text
    }

    /// Clears the changed bits for every shown action and custom action after [`Self::format_for_config`] has been
    /// written to disk (0x00895D52). Actions given in code keep theirs.
    pub fn clear_changed_for_config(&mut self) {
        for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
            self.changed.insert(action, 0);
        }
        for custom in &mut self.custom {
            custom.changed = 0;
        }
    }

    /// `SaveToConfig` (0x00895980, `SaveKeyBindings` 0x006EA970's, from the Options screen's OK: `SaveGroupToIni`
    /// 0x005DE5B0 for the Controls tab): `ini` with each shown action's changed slots written, in table order, as
    /// `<Action>_0` and `<Action>_1` in "Key Bindings" (`WriteIniString` 0x004E1CD0, `(UNASSIGNED)` for no key; the
    /// key's text [`ini_text`]), each action's changed bits cleared after (0x00895D52). The actions given in code are
    /// passed over and keep theirs. Left: the online telemetry it sends when anything was written (0x00895A47): Paragon
    /// is offline.
    pub fn save_to_config(&mut self, ini: &str) -> String {
        let text = self.format_for_config(ini);
        self.clear_changed_for_config();
        text
    }

    /// `GroupedInputMappings::ClearKeys` (0x00893D70): each action's two slots set to none (`GroupedInputs::SetKey`, so
    /// each slot's changed bit is set).
    fn clear_keys(&mut self) {
        for action in Action::ALL {
            for slot in 0..2 {
                self.set(action, slot, InputWord::NONE);
            }
        }
    }

    /// `Input::SetDefaultKeyBindings` (0x006E9510): every key cleared (`ClearKeys`, the CALL at 0x006E9546), then
    /// [`DEFAULT_KEYS`] in order, each through `SetKey` with no report (the CALLs of 0x00894CC0 from 0x006E958B to
    /// 0x006EA8B4, so a later default takes its key from an earlier holder), then the two actions given in code
    /// (`SetPerformActionKeys`, the CALL at 0x006EA8CC).
    pub fn set_default_key_bindings(&mut self) {
        self.clear_keys();
        for (action, key, slot) in DEFAULT_KEYS {
            self.set_key(*action, *slot, *key);
        }
        self.set_perform_action_keys();
    }

    /// `SetPerformActionKeys` (0x006E2FD0, called at the defaults' end, 0x006EA8CC, and after the keymap's rows,
    /// 0x006EAC6A): the right mouse button (`PerformPrimaryAction`, no modifier) and Shift with it
    /// (`PerformSecondaryAction`) are those two actions' first keys, each taken from whatever action the keymap gave it
    /// to (the actions are registered by then, `s_actionsRegistered`).
    fn set_perform_action_keys(&mut self) {
        let button = InputWord::mouse(mouse::RIGHT);
        self.set_key(Action::PerformPrimaryAction, 0, button); // SetKey's CALL at 0x006E304D
        self.set_key(Action::PerformSecondaryAction, 0, button.with(Modifiers::SHIFT)); // the second CALL, 0x006E30A8
    }

    /// The action's key in a slot (0 the primary, 1 the secondary).
    pub fn get(&self, action: Action, slot: usize) -> InputWord {
        self.keys.get(&action).map_or(InputWord::NONE, |k| k[slot])
    }

    /// `GroupedInputMappings::SetKey` (0x00894CC0): none, with nothing changed, where the action's mappings refuse the
    /// key ([`is_key_valid`], the test at 0x00894D30); else the key taken from every action that held it (`TakeKey`,
    /// the CALL at 0x00894D3E) and set in the slot (0x00894D59), and what its report says ([`Report`]; the exe writes
    /// it only when its caller asks, 0x00894D5E).
    pub fn set_key(&mut self, action: Action, slot: usize, key: InputWord) -> Option<Report> {
        if !is_key_valid(action, key) {
            return None;
        }
        let lost_by = self.take_key(key);
        self.set(action, slot, key);
        // The report (0x00894D6C to 0x00894D92): "Key remapped" when no action lost the key or the one that did is this
        // one.
        Some(match lost_by {
            Some(other) if other != action => Report::Cleared(other),
            _ => Report::Remapped,
        })
    }

    /// `GroupedInputs::SetKey` (0x00893A40): the slot's key set, and its changed bit (`|= 1 << slot`).
    fn set(&mut self, action: Action, slot: usize, key: InputWord) {
        self.keys.entry(action).or_default()[slot] = key;
        *self.changed.entry(action).or_default() |= 1 << slot;
    }

    /// `TakeKey` (0x00893BA0): no key takes nothing (its test of the word, answering the empty name). Else every action
    /// in table order, slot 0 then 1, that holds the key has it set to none (`GroupedInputs::SetKey`, so its changed
    /// bit is set), and the last of them is answered: the action whose name `SetKey`'s report gives (the name copied at
    /// 0x00893CF2). Left: the observers' notify (vtable +0x24 on the mappings' +0x58, 0x00893D26): the interface reads
    /// the keys as they are.
    fn take_key(&mut self, key: InputWord) -> Option<Action> {
        let lost_builtin = self.take_key_builtin(key);
        let _ = self.take_key_custom(key, None, None);
        lost_builtin
    }

    fn take_key_builtin(&mut self, key: InputWord) -> Option<Action> {
        if key.is_none() {
            return None;
        }
        let mut lost_by = None;
        for action in Action::ALL {
            for slot in 0..2 {
                if self.get(action, slot) == key {
                    self.set(action, slot, InputWord::NONE);
                    lost_by = Some(action);
                }
            }
        }
        lost_by
    }

    fn take_key_custom(&mut self, key: InputWord, keymap: Option<&str>, skip_name: Option<&str>) -> Option<String> {
        if key.is_none() {
            return None;
        }
        let mut lost_label = None;
        for custom in &mut self.custom {
            if custom.spec.keymap.as_deref() != keymap {
                continue;
            }
            for slot in 0..2 {
                if custom.keys[slot] == key {
                    custom.keys[slot] = InputWord::NONE;
                    custom.changed |= 1 << slot;
                    if skip_name != Some(custom.spec.name.as_str()) {
                        lost_label = Some(custom.spec.label.clone());
                    }
                }
            }
        }
        lost_label
    }
}

/// The talk-table string `SetKey` reports a key with when no other action lost it ("Key remapped"; pushed at
/// 0x00894E44).
pub const KEY_REMAPPED_TEXT: u32 = 0x5EAB4;
/// The talk-table string `SetKey` reports a key with after the description of the action that lost it ("cleared";
/// pushed at 0x00894DB5).
pub const KEY_CLEARED_TEXT: u32 = 0x5EAB5;
/// What goes between the losing action's description and [`KEY_CLEARED_TEXT`] (the literal at 0x00AF0CA4, pushed at
/// 0x00894DC7).
const REPORT_SEPARATOR: &str = " ";

/// What `SetKey`'s report (0x00894D6C) writes to `RemappingError` (+0x94, its setter at vtable +0x54).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    /// No other action held the key: [`KEY_REMAPPED_TEXT`] (0x00894E44).
    Remapped,
    /// The action that held the key, which lost it: its `Description` (+0x78), a space and [`KEY_CLEARED_TEXT`]
    /// (0x00894D98 to 0x00894E1E).
    Cleared(Action),
}

impl Report {
    /// The text: `string` is the talk table's text of a string id. An action with no description (the console's) gives
    /// an empty name.
    pub fn text(self, string: impl Fn(u32) -> String) -> String {
        match self {
            Self::Remapped => string(KEY_REMAPPED_TEXT),
            Self::Cleared(action) => {
                let description = action.description().map_or_default(&string);
                format!("{description}{REPORT_SEPARATOR}{}", string(KEY_CLEARED_TEXT))
            }
        }
    }
}

/// A keymap.gda row's action and slot (`ResetKeys` 0x006EA9F0, 0x006EABBD): the action is the label less its last two
/// characters, the slot 0 when those are `_0` and 1 for anything else. None for the debug teleport's name (that name
/// compared, the label less its last two characters, 0x006EAB45 to 0x006EAB8A, so `TeleportPlayer--DEBUG_0` and `_1`
/// are passed over) and for a name no action of Paragon's has (the exe adds an action of that name; none is known to
/// Paragon's code, and the stock keymap has no such row).
fn keymap_label(label: &str) -> Option<(Action, usize)> {
    let cut = label.char_indices().rev().nth(1).map_or(0, |(i, _)| i);
    let (name, suffix) = label.split_at(cut);
    if name == DEBUG_TELEPORT_LABEL {
        return None;
    }
    let slot = usize::from(suffix != "_0");
    Action::ALL.iter().find(|a| a.name() == name).map(|a| (*a, slot))
}

#[cfg(test)]
mod tests;
