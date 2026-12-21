//! Per-companion Manual vs. Tactics overrides persisted across saves via `ModCoSave`.

use std::collections::BTreeMap;

use crate::core::types::PartyControl;

/// Per-companion override keyed by lowercase creature tag (e.g. `"alistair"`, `"morrigan"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyTactics {
    overrides: BTreeMap<String, PartyControl>,
}

impl PartyTactics {
    pub fn clear(&mut self) {
        self.overrides.clear();
    }

    /// Resolves whether a party member is tactics-controlled on its turn.
    /// The hero (`is_hero == true`) is ALWAYS manual.
    pub fn effective_control(&self, tag: &str, is_hero: bool, default_control: PartyControl) -> PartyControl {
        if is_hero {
            return PartyControl::Manual;
        }
        let key = tag.to_ascii_lowercase();
        self.overrides.get(&key).copied().unwrap_or(default_control)
    }

    /// Explicitly sets a companion's control mode (`Manual` or `Tactics`).
    pub fn set_control(&mut self, tag: &str, is_hero: bool, control: PartyControl, default_control: PartyControl) {
        if is_hero {
            return;
        }
        let key = tag.to_ascii_lowercase();
        if control == default_control {
            self.overrides.remove(&key);
        } else {
            self.overrides.insert(key, control);
        }
    }

    /// Toggles a companion between `Manual` and `Tactics`, returning the new effective control.
    pub fn toggle(&mut self, tag: &str, is_hero: bool, default_control: PartyControl) -> PartyControl {
        if is_hero {
            return PartyControl::Manual;
        }
        let key = tag.to_ascii_lowercase();
        let current = self.effective_control(&key, false, default_control);
        let next = match current {
            PartyControl::Manual => PartyControl::Tactics,
            PartyControl::Tactics => PartyControl::Manual,
        };
        if next == default_control {
            self.overrides.remove(&key);
        } else {
            self.overrides.insert(key, next);
        }
        next
    }

    pub fn encode(&self) -> String {
        let mut out = String::new();
        for (tag, ctrl) in &self.overrides {
            let val = match ctrl {
                PartyControl::Manual => "manual",
                PartyControl::Tactics => "tactics",
            };
            out.push_str(tag);
            out.push('=');
            out.push_str(val);
            out.push('\n');
        }
        out
    }

    pub fn decode(text: &str) -> Self {
        let mut overrides = BTreeMap::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some((tag, val)) = trimmed.split_once('=') {
                let key = tag.trim().to_ascii_lowercase();
                if key.is_empty() {
                    continue;
                }
                match val.trim() {
                    "manual" => {
                        overrides.insert(key, PartyControl::Manual);
                    }
                    "tactics" => {
                        overrides.insert(key, PartyControl::Tactics);
                    }
                    _ => {}
                }
            }
        }
        Self { overrides }
    }
}
