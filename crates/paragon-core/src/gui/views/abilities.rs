//! Quickbar slots and level-up ability entries.

use std::collections::HashMap;

use crate::gui::chains::ChainEntry;

use super::{ItemView, number};

/// One quickbar slot: an ability, with what its tooltip and icon read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    pub ability: i32,
    pub name: String,
    /// Its icon, a texture's name (abi_base's Icon).
    pub icon: String,
    /// The row's columns the interface reads, by their names in abi_base.
    pub columns: HashMap<&'static str, f32>,
    /// What is left of its cooldown, 0 ready and (0,1] cooling (`CooldownPercentage`).
    pub cooling: f32,
    /// The engine's "cannot use now" (the disabled overlay) and its reason, a string reference (0 for none): the one
    /// rule the commands' checks run too (`crate::gui::quickbar::quickslot_usable`; DAOLib dev/ABILITIES.md, "Why an
    /// ability is greyed").
    pub unusable: bool,
    pub error: i32,
    /// The ability instance's Status (`SetAbilityGuiAttribute` 0x00719A40): 1 for a sustained ability switched on,
    /// which the slot's ActiveHighlight shows.
    pub status: i32,
    /// The ability instance's PendingActivation (+0x168): a use of it is queued or under way and it could be used now
    /// (`crate::gui::quickbar::refresh_queued_abilities`), which the slot's pending highlight shows.
    pub pending: bool,
    /// The item an item slot is used from (`SourceItem`, the AbilityInstance's +0xB8; -1 where none) and its template
    /// (`RefTemplate`, item +0x1CC), as 0x0062D760 fills them (DAOLib dev/GUI.md gui4a).
    pub source: Option<ItemView>,
    pub ref_template: String,
}

/// An ability listed for the level-up screen: its place in the list and what the screen reads of its abi_base row.
#[derive(Clone, Debug, Default)]
pub struct ChainView {
    pub entry: ChainEntry,
    pub name: String,
    /// The row's numbers by the names the movie reads them under (`AbilityTemplate.<name>`).
    pub columns: HashMap<&'static str, f32>,
}

impl ChainView {
    /// A path below the member: `AbilityTemplate.*`, `DisplayState`.
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        let column = |name: &str| self.columns.get(name).copied().map(number);
        match rest {
            ["AbilityTemplate", "Name"] => Some(self.name.clone()),
            ["AbilityTemplate", "Rank"] => Some((self.entry.column + 1).to_string()),
            ["AbilityTemplate", c] => column(c).or_else(|| Some("0".into())),
            ["Conditions" | "ConditionMode"] => column(rest[0]).or_else(|| Some("0".into())),
            ["DisplayState"] => Some(self.entry.state.to_string()),
            ["IsError" | "IsWarning" | "PendingActivation" | "Error" | "Warning" | "Status"] => Some("0".into()),
            ["CooldownPercentage"] => Some("0".into()),
            _ => None,
        }
    }
}
