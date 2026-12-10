//! One tactics row: on or off, a target, a condition, a command with its parameter and, for a Use Item row, the item.
//!
//! A row is the exe's `PartyTacticEntry` (0x160 bytes, constructor 0x007AD310). It has no behaviour of its own but its
//! reset (a preset about to be written over it), its item refresh (the screen opening) and its save; everything else
//! writes its fields from outside, so its fields are open to the rest of the area and read-only beyond it.
//!
//! The target and the condition each carry a word naming a follower ([`NamedFollower`]): the per-follower target
//! ("Follower") and conditions name a pool member there. Neither the scripts' write nor the reset touches it; only the
//! screen and a load do.

use super::saved::TacticRowRecord;
use crate::gui::panels::crafting::ItemDisplay;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// An item template's display read by its resref over the values given (`ItemTemplate::ReadDisplay` 0x007532E0: with no
/// template nothing is written; the icon always, the name only where the template has one): the host reads the install.
pub type ItemTemplateDisplay<'a> = dyn FnMut(&str, &mut ItemDisplay) + 'a;

/// Table 141's Use Item command (`RefreshItem` 0x007ACDF0 compares the row's command with 7).
pub const USE_ITEM: i32 = 7;
/// Table 141's Use Ability command (`IsCommandValid` 0x007B0040 compares the command with 4).
pub const USE_ABILITY: i32 = 4;

/// What a row's `TargetID` (+0x78) or `ConditionID` (+0x98) holds: an unsigned word with three meanings, which a script
/// (`GetTacticTargetObject` 0x0066AE10, `GetTacticConditionObject` 0x0066AF30), the movie and a save all see as the
/// word ([`Self::word`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NamedFollower {
    /// 0: the row as constructed (0x007AD310), never written by the screen. A row the scripts filled keeps it, since
    /// neither `SetTacticEntry` (0x006615F0) nor `Reset` (0x007ABEC0) writes the word.
    #[default]
    NeverPicked,
    /// 0xFFFFFFFF: the screen picked a target or condition that names no follower (the lists hand the movie -1 for it,
    /// 0x007B0C47, 0x007AED18, and the movie writes it back), or a load found no word in the save (0x007ADD20).
    NoFollower,
    /// A pool member's object id, picked for the per-follower target or a per-follower condition (0x007B0BDD,
    /// 0x007AECD5).
    Follower(u32),
}

impl NamedFollower {
    /// The word as stored.
    pub fn from_word(word: u32) -> Self {
        match word {
            0 => Self::NeverPicked,
            u32::MAX => Self::NoFollower,
            id => Self::Follower(id),
        }
    }

    /// The word a script reads, the movie is shown and a save writes.
    pub fn word(self) -> u32 {
        match self {
            Self::NeverPicked => 0,
            Self::NoFollower => u32::MAX,
            Self::Follower(id) => id,
        }
    }

    /// The follower named, if any.
    pub fn follower(self) -> Option<u32> {
        match self {
            Self::Follower(id) => Some(id),
            _ => None,
        }
    }
}

/// One row (`PartyTacticEntry`). The table rows (`Target` 140, `Condition` 137, `Command` 141) and the ability are the
/// scripts' and the screen's ints; the item, its name and icon are the screen's, its tag and resref what a save keeps
/// of the item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticRow {
    /// `Enabled` +0x58.
    pub(super) enabled: bool,
    /// `Target` +0x68: a row of table 140 (Self, Ally, Enemy, Hero, Follower, Main Controlled).
    pub(super) target: i32,
    /// `TargetID` +0x78.
    pub(super) target_follower: NamedFollower,
    /// `Condition` +0x88: a row of table 137.
    pub(super) condition: i32,
    /// `ConditionID` +0x98.
    pub(super) condition_follower: NamedFollower,
    /// `Command` +0xA8: a row of table 141.
    pub(super) command: i32,
    /// `CommandParam` +0xB8: the ability a Use Ability or Use Item row uses.
    pub(super) command_param: i32,
    /// `CommandItem` +0xC8: the item a Use Item row uses (the attribute's 0xFFFFFFFF is none). Not saved.
    pub(super) item: Option<u32>,
    /// `ItemName` +0xD8 and `ItemIcon` +0x100: what the screen shows of the item. Not saved.
    pub(super) item_name: String,
    pub(super) item_icon: String,
    /// The item's tag (+0x128, what `GetTacticCommandItemTag` answers) and resref (+0x144): saved, so a loaded Use Item
    /// row still knows its item when the item id is gone.
    pub(super) item_tag: String,
    pub(super) item_resref: String,
}

impl Default for TacticRow {
    /// A new row (0x007AD310): on (its constructor's last write, 0x007AD83A), target, condition, command and parameter
    /// 0, no follower picked, no item.
    fn default() -> Self {
        Self {
            enabled: true,
            target: 0,
            target_follower: NamedFollower::NeverPicked,
            condition: 0,
            condition_follower: NamedFollower::NeverPicked,
            command: 0,
            command_param: 0,
            item: None,
            item_name: String::new(),
            item_icon: String::new(),
            item_tag: String::new(),
            item_resref: String::new(),
        }
    }
}

impl TacticRow {
    /// The fields written by SetTacticEntry. Follower and item fields keep their defaults.
    pub(crate) fn from_script(enabled: bool, target: i32, condition: i32, command: i32, command_param: i32) -> Self {
        Self {
            enabled,
            target,
            condition,
            command,
            command_param,
            ..Self::default()
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn target(&self) -> i32 {
        self.target
    }

    pub fn target_follower(&self) -> NamedFollower {
        self.target_follower
    }

    pub fn condition(&self) -> i32 {
        self.condition
    }

    pub fn condition_follower(&self) -> NamedFollower {
        self.condition_follower
    }

    pub fn command(&self) -> i32 {
        self.command
    }

    pub fn command_param(&self) -> i32 {
        self.command_param
    }

    pub fn item(&self) -> Option<u32> {
        self.item
    }

    pub fn item_tag(&self) -> &str {
        &self.item_tag
    }

    /// Whether the scripts count the row as in use (`IsTacticEnabled` 0x0066ACC0): on, with a target, a condition and a
    /// command. The party AI switch is not asked.
    pub fn in_use(&self) -> bool {
        self.enabled && self.target != 0 && self.condition != 0 && self.command != 0
    }

    /// The row cleared for a preset to be written over it (`PartyTacticEntry::Reset` 0x007ABEC0): a new row's values,
    /// but the two follower words are kept.
    pub(super) fn reset(&mut self) {
        *self = Self {
            target_follower: self.target_follower,
            condition_follower: self.condition_follower,
            ..Self::default()
        };
    }

    /// The seven fields a preset carries (`CopyEntryValues` 0x007AE160): on, target, its follower, condition, its
    /// follower, command and parameter. The item stays the row's own: a custom preset does not carry a Use Item row's
    /// item.
    pub(super) fn take_preset_fields(&mut self, from: &Self) {
        self.enabled = from.enabled;
        self.target = from.target;
        self.target_follower = from.target_follower;
        self.condition = from.condition;
        self.condition_follower = from.condition_follower;
        self.command = from.command;
        self.command_param = from.command_param;
    }

    /// A command the row may no longer hold taken off it (`ValidateAction` 0x007B0170): command and parameter 0, no
    /// item. The item's strings stay until the next refresh.
    pub(super) fn drop_command(&mut self) {
        self.command = 0;
        self.command_param = 0;
        self.item = None;
    }

    /// The row's item brought up to date as the screen opens (`PartyTacticEntry::RefreshItem` 0x007ACDF0):
    /// - a row of another command has no item and empty strings;
    /// - a Use Item row whose item is in the world takes the item's resref, tag, name, icon and, as its parameter, the
    ///   item's ability;
    /// - a Use Item row whose item is gone loses the item id and keeps the rest;
    /// - a Use Item row with no item keeps its strings, and with `show_saved` takes the name and icon of its saved
    ///   resref's template (`ItemTemplate::ReadDisplay` 0x007532E0), as a loaded row has to be shown.
    ///
    /// `display` reads an item template's name and icon over what it is given (0x007532E0). The exe reads a live item's
    /// name and icon off the item object (+0xD4, +0x48C), which took them from its template; Paragon's items keep only
    /// their resref, so the template is read for those too.
    pub(super) fn refresh_item(&mut self, world: &World, show_saved: bool, display: &mut ItemTemplateDisplay) {
        if self.command != USE_ITEM {
            self.item = None;
            self.item_name.clear();
            self.item_icon.clear();
            self.item_tag.clear();
            self.item_resref.clear();
            return;
        }
        let Some(id) = self.item else {
            if show_saved {
                let mut shown = ItemDisplay {
                    name: std::mem::take(&mut self.item_name),
                    icon: std::mem::take(&mut self.item_icon),
                    ..ItemDisplay::default()
                };
                display(&self.item_resref, &mut shown);
                self.item_name = shown.name;
                self.item_icon = shown.icon;
            }
            return;
        };
        let Some(item) = world.get(id).filter(|o| o.kind == ObjectType::Item) else {
            self.item = None;
            return;
        };
        self.item_resref = item.resref.clone();
        self.item_tag = item.tag.clone();
        let mut shown = ItemDisplay::default();
        display(&item.resref, &mut shown);
        self.item_name = shown.name;
        self.item_icon = shown.icon;
        self.command_param = world.item(id).map_or(0, |d| d.ability);
    }

    /// The row as saved (`PartyTacticEntry::WriteToSave` 0x007AD880): the target a byte, the condition 16 bits.
    pub(super) fn record(&self) -> TacticRowRecord {
        TacticRowRecord {
            enabled: self.enabled,
            target: self.target as u8,
            condition: self.condition as u16,
            command: self.command,
            command_param: self.command_param,
            item_tag: self.item_tag.clone(),
            item_resref: self.item_resref.clone(),
            target_follower: self.target_follower.word(),
            condition_follower: self.condition_follower.word(),
        }
    }

    /// A saved row read back (`PartyTacticEntry::ReadFromSave` 0x007ADD20 over a new row): no item until the screen's
    /// refresh or a pick gives one.
    pub(super) fn from_record(saved: &TacticRowRecord) -> Self {
        Self {
            enabled: saved.enabled,
            target: i32::from(saved.target),
            target_follower: NamedFollower::from_word(saved.target_follower),
            condition: i32::from(saved.condition),
            condition_follower: NamedFollower::from_word(saved.condition_follower),
            command: saved.command,
            command_param: saved.command_param,
            item_tag: saved.item_tag.clone(),
            item_resref: saved.item_resref.clone(),
            ..Self::default()
        }
    }
}
