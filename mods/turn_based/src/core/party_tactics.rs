//! Per-companion Manual vs. Tactics overrides persisted across saves via `ModCoSave`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::types::PartyControl;

/// Per-companion override keyed by lowercase creature tag (e.g. `"alistair"`, `"morrigan"`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyTactics {
    #[serde(default)]
    overrides: BTreeMap<String, PartyControl>,
}

impl PartyTactics {
    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty()
    }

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
}
