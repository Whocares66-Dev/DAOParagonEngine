//! The quickbars: a party member's slots, what a slot holds and whether it can be used, and the scripts' commands on
//! them.

mod queued;
mod save;
mod slots;
mod update;

#[cfg(test)]
mod saved_tests;
#[cfg(test)]
mod tests;

pub use queued::refresh_queued_abilities;
pub use save::{SavedQuickbarState, SavedQuickslot, load_quickbars, save_quickbars, save_quickbars_state};
pub(crate) use slots::party_quickbar;
pub(crate) use slots::{ensure_party_data, has_party_data};
pub use slots::{
    game_mode_explore_handle_message_set_quickslot_message, handle_message_set_quickslot_message,
    handle_message_switch_weapon_set_message, remove_quickslots_for, set_quickslot,
};
pub use update::{
    quickslot_usable, rebuild_movie_quick_slots, set_selected_char, update_quickbar_usable, update_quickbars,
    update_quickbars_in_client_update,
};

use crate::scripting::value::OBJECT_INVALID;
use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

/// The bars and the slots in each (party data +0x14C + 20 x bar, `jge 5`; a slot above 49 refused).
pub const QUICKBARS: i32 = 5;
pub const QUICKSLOTS: i32 = 50;

/// Functions of systems Paragon does not have, by number and argument count: their arguments taken, nothing done,
/// nothing returned. A creature's quickbars as its stats' party data keeps them (DAOLib
/// dev/script_commands/inventory.md, SetQuickslot 748 to LockQuickslotBar 329): five bars of 50 slots, each an ability
/// and the item it is used from (OBJECT_INVALID for none), the current bar (+0x1B0) and the lock (the party data's own
/// attribute).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quickbar {
    /// (bar, slot) to the slot's one record.
    pub slots: BTreeMap<(i32, i32), QuickSlot>,
    pub current: i32,
    pub locked: bool,
    /// The ability instances' `Error` (AbilityInstance +0x88, its `IsError` +0x78 being it other than -1), by the
    /// instance's ability and item tag, as `PublishQuickslotReasons` (0x0071D2B0) last set them through
    /// `CreatureAbilities::SetInstanceError` (0x0062AFD0): what the movie's `QuickSlots` entries read, entry n being
    /// the instance `FindInstance` gives for slot n's ability and tag (`RebuildMovieQuickSlots` 0x0062E680). An
    /// instance no publish has reached is the constructor's (0x0075A230): `IsError` 0, `Error` -1, as [`Self::error`]
    /// answers.
    pub errors: HashMap<(i32, String), i32>,
    /// The ability instances whose `PendingActivation` (AbilityInstance +0x168) is set, by the instance's ability and
    /// item tag as [`Self::errors`] is keyed: what [`refresh_queued_abilities`] last left (`RefreshReadyFlags`
    /// 0x0062E7D0). An instance no pass has reached is the constructor's, not pending.
    pub pending: Vec<(i32, String)>,
    /// The uses the last pass found queued or under way (the party data's own list, copied from the pass's at
    /// 0x0062E7D0's end): each use-ability command's ability (its int 0) and item (its object 1).
    pub last_queued: Vec<(i32, u32)>,
    /// The party data's dirty byte (+0x2C): set by the constructor (0x0062E4D0), a load (`LoadQuickbars` 0x0062C554),
    /// `SetQuickslotBar` (0x00719B07) and `SetQuickslot` (0x0071F47C); [`rebuild_movie_quick_slots`] clears it.
    pub dirty: bool,
}

impl Default for Quickbar {
    /// The party data's constructor (0x0062E4D0): dirty, so the first rebuild runs.
    fn default() -> Self {
        Self {
            slots: BTreeMap::new(),
            current: 0,
            locked: false,
            errors: HashMap::new(),
            pending: Vec::new(),
            last_queued: Vec::new(),
            dirty: true,
        }
    }
}

impl Quickbar {
    /// `CreatureAbilities::HasQuickslotFor` (0x0062ACA0): whether the CURRENT bar has a slot of `ability` (a call by
    /// `SetQuickslot`'s first-free search, 0x0071F32D) that is for the item tag given, an empty tag matching any slot
    /// of the ability, a given one the slot's tag, compared exactly (the exe's wide-string `==`, case-sensitive).
    pub fn has_quickslot_for(&self, ability: i32, tag: &str) -> bool {
        self.slots
            .iter()
            .any(|(&(bar, _), s)| bar == self.current && s.ability == ability && (tag.is_empty() || s.tag == tag))
    }

    /// The `Error` the instance of `ability` used from the item of `tag` shows: the last published, else -1 (none).
    /// Matches `CreatureAbilities::FindInList` (0x0062A300): compares item tags case-insensitively and lets an empty
    /// tag match the first matching instance of `ability`.
    pub fn error(&self, ability: i32, tag: &str) -> i32 {
        let key: &dyn ErrorKey = &(ability, tag);
        if let Some(&err) = self.errors.get(key) {
            return err;
        }
        if tag.is_empty() {
            for slot_key in self.current_slots() {
                let slot = &self.slots[&slot_key];
                if slot.ability != ability {
                    continue;
                }
                if let Some(&err) = self.errors.get(&(ability, slot.tag.as_str()) as &dyn ErrorKey) {
                    return err;
                }
                if let Some((_, &err)) = self
                    .errors
                    .iter()
                    .find(|((a, t), _)| *a == ability && t.eq_ignore_ascii_case(&slot.tag))
                {
                    return err;
                }
            }
            return self
                .errors
                .iter()
                .filter(|((a, _), _)| *a == ability)
                .min_by(|((_, a), _), ((_, b), _)| a.cmp(b))
                .map_or(-1, |(_, &err)| err);
        }
        self.errors
            .iter()
            .find(|((a, t), _)| *a == ability && t.eq_ignore_ascii_case(tag))
            .map_or(-1, |(_, &err)| err)
    }

    /// Whether the instance of `ability` used from the item of `tag` shows `PendingActivation`: as the party's pass
    /// last left it ([`refresh_queued_abilities`]), not pending where no pass set it. Matches
    /// `CreatureAbilities::FindInList` (0x0062A300): case-insensitive tag comparison, with an empty tag matching the
    /// first pending instance of `ability`.
    pub fn pending(&self, ability: i32, tag: &str) -> bool {
        self.pending
            .iter()
            .any(|(a, t)| *a == ability && (tag.is_empty() || t.eq_ignore_ascii_case(tag)))
    }

    /// The current bar's slots in the bar's order (a `std::map` by slot number, walked from its first by the refresh
    /// 0x0071D1B0 and the publish 0x0071D2B0): the order is the round-robin's, so it is kept.
    fn current_slots(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.slots
            .range((self.current, i32::MIN)..=(self.current, i32::MAX))
            .map(|(&key, _)| key)
    }
}

// Borrow a composite key while preserving the public map's owned tuple keys.
trait ErrorKey {
    fn parts(&self) -> (i32, &str);
}

impl<T: AsRef<str>> ErrorKey for (i32, T) {
    fn parts(&self) -> (i32, &str) {
        (self.0, self.1.as_ref())
    }
}

impl Hash for dyn ErrorKey + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

impl PartialEq for dyn ErrorKey + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for dyn ErrorKey + '_ {}

impl<'a> Borrow<dyn ErrorKey + 'a> for (i32, String) {
    fn borrow(&self) -> &(dyn ErrorKey + 'a) {
        self
    }
}

/// A quickbar slot (`QuickslotEntry`, DAOLib dev/GUI.md, "The quickbar: ... a slot's item"): its ability (+0x0) and an
/// item slot's tag (+0x4) and template (+0x20). The entry names its item by tag alone, never by object: the item it is
/// used from is the backpack's of its ability and tag whenever it is asked ([`QuickSlot::item`]), so a slot loaded
/// before its holder's inventory finds the item once it is there. A gone item's copies stay; the icon and name the
/// interface shows of one are the template's (its .uti), read from `template`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSlot {
    pub ability: i32,
    /// Empty for an ability not an item's.
    pub tag: String,
    pub template: String,
    /// The reason `CanUseAbility` last gave for the slot (+0x64, a talk-table id; -1 for none), as the refresh
    /// (0x0071D1B0) keeps it. Not saved: a loaded or new record starts at -1.
    pub reason: i32,
    /// The last refresh changed `reason` (+0x68): a publish with any record so marked refreshes them all first. A
    /// loaded or new record starts marked (0x00629FD0).
    pub changed: bool,
}

impl QuickSlot {
    /// A slot of `ability` used from no item: `QuickslotEntry::QuickslotEntry` (0x00629FD0, the record `LoadQuickbars`
    /// 0x0062C3D0 and `SetQuickslot` 0x0071F230 make), its reason -1 (0x0062A01B) and marked changed (0x0062A022).
    pub fn ability(ability: i32) -> Self {
        Self {
            ability,
            tag: String::new(),
            template: String::new(),
            reason: -1,
            changed: true,
        }
    }

    /// Whether the slot is an item's (it has its item's copies), the item there or gone.
    pub fn is_item(&self) -> bool {
        !self.tag.is_empty()
    }

    /// The movie binds an item by ability and tag (RebuildMovieQuickSlots 0x0062E680,
    /// FindInList 0x0062A300). A different tag cannot supply a depleted slot's SourceItem.
    pub fn item(&self, world: &crate::world::World, holder: u32) -> u32 {
        if !self.is_item() {
            return OBJECT_INVALID;
        }
        crate::game::combat::ability::find_ability_item(world, holder, self.ability, &self.tag, true)
            .unwrap_or(OBJECT_INVALID)
    }
}
