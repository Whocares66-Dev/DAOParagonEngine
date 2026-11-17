//! A creature's tactics: its entries, their presets, the items they use, saved and restored, and the conditions an
//! entry is checked by.

use super::{CreatureData, hostile_to};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// One of a creature's tactics: a `PartyTacticEntry` (0x160 bytes, ctor 0x007AD310; DAOLib dev/PARTY.md), saved as a
/// PTE1. `SetTacticEntry` writes the first five; the screen writes those, the objects and `command_item`; the item
/// refresh ([`refresh_tactic_items`], 0x007ACDF0) copies the item's tag and resref from `command_item`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tactic {
    /// `Enabled` +0x58, `Target` +0x68, `Condition` +0x88, `Command` +0xA8, `CommandParam` +0xB8.
    pub enabled: bool,
    pub target_type: i32,
    pub condition: i32,
    pub command: i32,
    pub param: i32,
    /// `TargetID` +0x78 and `ConditionID` +0x98, the objects a per-follower tactic names: written by the screen and a
    /// save's load (`SetTacticEntry` sets neither: GetTacticTargetObject, GetTacticConditionObject).
    pub target_object: Option<u32>,
    pub condition_object: Option<u32>,
    /// `CommandItem` +0xC8: the id of the item a Use Item (7) row uses, OBJECT_INVALID for none (the ctor's -1). The
    /// screen writes it; a save does not keep it (PTE1 has no field), so a loaded row has none until the screen picks one.
    pub command_item: u32,
    /// The item's tag (+0x128, `GetTacticCommandItemTag`) and resref (+0x144), saved (16837, 16838): copied from
    /// `command_item` by the refresh, kept when the item is gone.
    pub item_tag: String,
    pub item_resref: String,
}

impl Default for Tactic {
    /// A new entry (0x007AD310): on (its last write, `Enabled` 1), the rest 0, `CommandItem` -1, the strings empty.
    fn default() -> Self {
        Tactic {
            enabled: true,
            target_type: 0,
            condition: 0,
            command: 0,
            param: 0,
            target_object: None,
            condition_object: None,
            command_item: OBJECT_INVALID,
            item_tag: String::new(),
            item_resref: String::new(),
        }
    }
}

/// Table 141's Use Item command.
pub const TACTIC_USE_ITEM: i32 = 7;
/// Table 141's Use Ability command, whose param `IsCommandValid` tests against the creature's abilities (0x007B00B0).
pub const TACTIC_USE_ABILITY: i32 = 4;

impl Tactic {
    /// An entry's reset (0x007ABEC0, from `SetTacticPresetID` and `LoadPreset` "Off"): `Enabled` 1, `Target`,
    /// `Condition`, `Command` and `CommandParam` 0, `CommandItem` -1, `ItemName`, `ItemIcon` and the item's tag (+0x128)
    /// and resref (+0x144) emptied. `TargetID` and `ConditionID` are not written.
    pub fn reset(&mut self) {
        *self = Tactic {
            target_object: self.target_object,
            condition_object: self.condition_object,
            ..Tactic::default()
        };
    }
}

/// `RefreshTacticsData` (0x007AD170): the item refresh 0x007ACDF0 of each of a creature's rows (0x007AD070). A Use Item
/// row with an item: the item found by its id (0x005D5870) gives the row its tag (item +0xB8), its resref (+0x1CC) and,
/// as `CommandParam`, its ability (+0x660); the item gone, `CommandItem` becomes -1 and the tag and resref stay. A Use
/// Item row with no item keeps its strings (with the message's flag the exe looks its name and icon up by the resref,
/// 0x007532E0: the screen's to show). Any other row: `CommandItem` -1 and the strings emptied. The name and the icon
/// (+0xD8, +0x100) are the screen's, from the item or the resref. False for a creature with no tactics object.
pub fn refresh_tactic_items(world: &mut World, o: u32) -> bool {
    if !crate::game::party::membership::in_pool(world, o) {
        return false;
    }
    let Some(mut rows) = world.get(o).map(|c| c.creature.tactics.clone()) else {
        return false;
    };
    for t in rows.values_mut() {
        if t.command != TACTIC_USE_ITEM {
            t.command_item = OBJECT_INVALID;
            t.item_tag.clear();
            t.item_resref.clear();
        } else if t.command_item != OBJECT_INVALID {
            match world.get(t.command_item).filter(|i| i.kind == ObjectType::Item) {
                Some(i) => {
                    t.item_tag = i.tag.clone();
                    t.item_resref = i.resref.clone();
                    t.param = i.item.as_ref().map_or(0, |d| d.ability);
                }
                None => t.command_item = OBJECT_INVALID,
            }
        }
    }
    if let Some(c) = world.get_mut(o) {
        c.creature.tactics = rows;
    }
    true
}

/// SavegameTacticEntryTargetObjectID and ConditionObjectID where the row names no object: 0. The row's constructor
/// (0x007AD310) zeroes both and only the GUI sets them (DAOLib dev/PARTY.md), and the rows of the original's saves hold 0.
pub const SAVED_NO_OBJECT: u32 = 0;

impl Tactic {
    /// The object a saved row names (`PartyTacticEntry::ReadFromSave` 0x007ADD20 reads the target's and the condition's
    /// ids): none for [`SAVED_NO_OBJECT`], and for 0xFFFFFFFF, the read's default where the field is absent and what an
    /// earlier Paragon wrote.
    pub fn object_from_saved(id: u32) -> Option<u32> {
        (id != SAVED_NO_OBJECT && id != u32::MAX).then_some(id)
    }

    /// The id a save keeps for a row's object: [`SAVED_NO_OBJECT`] for none.
    pub fn saved_object(object: Option<u32>) -> u32 {
        object.unwrap_or(SAVED_NO_OBJECT)
    }
}

/// A creature's tactics as the exe's `PartyTactics` keeps them and a save writes them (PTT1; DAOLib dev/PARTY.md,
/// "Tactics: the engine's share"): `restore_tactics` puts them back, `tactics_of` reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TacticsData {
    pub enabled: bool,
    pub dirty: bool,
    /// 0 none, 1 custom, 2 predefined.
    pub preset_type: u8,
    pub preset_index: u8,
    pub entries: Vec<Tactic>,
    pub presets: Vec<i32>,
    pub custom: Vec<Vec<Tactic>>,
}

/// The custom preset slots a new `PartyTactics` has (`NumCustomSlots`, resized at 0x007B1625).
const CUSTOM_SLOTS: usize = 3;

/// A creature's tactics, as the exe has them: none unless it is in the party's pool (`PartyTactics::Of` 0x007AD0D0: the creature by
/// id, its +0xC00 attribute, null for no creature or none made). `GetCreatureById` (0x005D58C0) answers only an object
/// whose kind is creature (the type byte +0x14 compared at 0x005D58EF), so any other object has none.
pub fn tactics_of(world: &World, o: u32) -> Option<TacticsData> {
    if !crate::game::party::membership::in_pool(world, o) {
        return None;
    }
    let c = &world.get(o).filter(|c| c.kind == ObjectType::Creature)?.creature;
    Some(TacticsData {
        enabled: !c.party_ai_off,
        dirty: c.tactic_dirty,
        preset_type: c.tactic_preset_type,
        preset_index: c.tactic_preset_index,
        entries: (1..=c.num_tactics)
            .map(|i| c.tactics.get(&i).cloned().unwrap_or_default())
            .collect(),
        presets: c.tactic_presets.clone(),
        custom: c.tactic_custom.clone(),
    })
}

/// A saved game's load puts a party member's tactics back (`PartyTactics::Load`, 0x007AFBF0, from the creature's
/// restore 0x006BE980 when SavegameTacticsHasTable is set): its rules replace the template's, not merged
/// (DAOLib dev/SAVES.md). A creature outside the pool has no tactics object and is left alone: false.
///
/// The load is of an object as built (`fresh_tactics`), so what the exe leaves untouched is as the constructor made it.
/// Not told apart, for `TacticsData` holds plain values and DAOLib's reader gives no word of a field's presence: a
/// struct without Dirty (0x41C0, the jump at 0x007AFC5F) keeps the built Dirty, preset and custom slots, and an entries
/// struct without its list (0x41B8, 0x007AF43E) keeps its rows unresized; here those read as zeros and an empty list.
/// The game's own save writes every one of these fields.
pub fn restore_tactics(world: &mut World, o: u32, t: TacticsData) -> bool {
    if !crate::game::party::membership::in_pool(world, o) {
        return false;
    }
    let Some(obj) = world.get_mut(o) else { return false };
    let c = &mut obj.creature;
    fresh_tactics(c);
    c.party_ai_off = !t.enabled;
    c.tactic_dirty = t.dirty;
    c.tactic_preset_type = t.preset_type;
    c.tactic_preset_index = t.preset_index;
    c.num_tactics = t.entries.len() as i32;
    c.tactics = t
        .entries
        .into_iter()
        .enumerate()
        .map(|(i, e)| (i as i32 + 1, e))
        .collect();
    c.tactic_presets = t.presets;
    // The saved custom lists fill the slots the object has, for the fewer of the two (0x007AFDE0): each slot read takes the
    // saved list's length (`ReadEntriesFromSave` 0x007AF420, `ResizeEntries` 0x007AF2E0 of that slot alone), one a save lacks
    // stays as built, its rows untouched by the main list's resize, one past them is dropped.
    for (slot, saved) in c.tactic_custom.iter_mut().zip(t.custom) {
        *slot = saved;
    }
    true
}

/// script.ldf's `EVENT_TYPE_LOAD_TACTICS_PRESET`.
pub(crate) const LOAD_TACTICS_PRESET: i32 = 83;

/// #34: the rows a new tactics object has (`PartyTactics`' ctor 0x007B1120 resizes its list to 4,
/// 0x007B162E; DAOLib dev/PARTY.md, "Tactics: the engine's share").
pub const TACTICS_AT_FIRST: i32 = 4;

/// #34: a creature's tactics as a new `PartyTactics` has them (0x007B1120): 4 rows, on (`Enabled`
/// 1), no presets. A creature gets one when it enters the party's follower map (0x0063A100, in
/// 0x0063A020) and loses it when its entry is erased (0x006A3710 from 0x0063B8B0); party.rs makes
/// and drops it with the pool.
pub(crate) fn fresh_tactics(c: &mut CreatureData) {
    c.tactics.clear();
    c.num_tactics = TACTICS_AT_FIRST;
    // PresetType 1 (custom) and PresetIndex 0: the constructor's (DAOLib dev/PARTY.md).
    c.tactic_preset_type = 1;
    c.tactic_preset_index = 0;
    // Dirty 0: the constructor builds its `Attribute<bool>` from a byte set to 0 (`MOV byte ptr [ESP+0x58], 0` at
    // 0x007B1247, then the bool attribute's constructor on +0xE4).
    c.tactic_dirty = false;
    c.tactic_presets.clear();
    // Each slot's rows are as many as the list's: the constructor's `SetNumTactics(4)` (0x007B162E) resizes every custom preset
    // with it (0x007AFB70), which is what lets `CopyEntryValues` (0x007AE160, equal lengths only) copy into one.
    c.tactic_custom = vec![vec![Tactic::default(); TACTICS_AT_FIRST as usize]; CUSTOM_SLOTS];
    c.party_ai_off = false;
}

impl CreatureData {
    /// What GetTacticPresetID answers (0x00651650, over ForScript_GetTacticPresetID 0x007ADAB0): `PresetIdList[PresetIndex]` only if PresetType is 2 and the
    /// preset is not dirty, else 0.
    pub(crate) fn tactic_preset(&self) -> i32 {
        if self.tactic_preset_type == 2 && !self.tactic_dirty {
            self.tactic_presets
                .get(usize::from(self.tactic_preset_index))
                .copied()
                .unwrap_or(0)
        } else {
            0
        }
    }
}

impl Functions<'_> {
    /// #34: whether a creature has a tactics object (creature +0xC00): only one in the party's
    /// follower map, the pool's (DAOLib dev/PARTY.md: "non-followers have no object: every getter
    /// answers its default, and GetNumTactics answers 0"; a monster runs its package table).
    pub(crate) fn has_tactics(&self, o: u32) -> bool {
        self.is_creature(o) && crate::game::party::membership::in_pool(self.world, o)
    }

    /// The tactics data of a creature with a tactics object, to change.
    pub(crate) fn tactics_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        if !self.has_tactics(o) {
            return None;
        }
        self.creature_only_mut(o)
    }

    /// Whether a creature has a tactic at `index`, counted from 1 to its number of tactics (the
    /// exe's entry by index, 0x007ADCF0, takes index - 1 unsigned, over `PartyTactics::GetEntryAt` 0x007ADA40: the list's entry
    /// at a zero-based index, null past its end).
    pub(crate) fn has_tactic(&self, o: u32, index: i32) -> bool {
        self.has_tactics(o)
            && self
                .creature_data(o)
                .is_some_and(|c| (1..=c.num_tactics).contains(&index))
    }

    /// Whether `SetTacticEntry` takes a tactic (0x006615F0, DAOLib dev/script_commands/Party.md, read 2026-10-29 by
    /// lib-agent-2): the FollowerAI column non-zero at the condition's row of TacticsConditions (137), at its
    /// ConditionBase's row of the base conditions (139), at the target type's row of 140 and at the command type's of
    /// 141; then the validity test 0x007B0040 (`tactic_command_valid`), handed the exe's quirks: the base condition's
    /// FollowerAI flag (1 on a write) where the list builders pass its row, and the item -1 (0x0066179D), so the item test
    /// never runs; the ability parameter is compared only where Use Ability is not offered. With no tables at hand every
    /// tactic is taken.
    pub(crate) fn tactic_allowed(&self, o: u32, t: &Tactic) -> bool {
        let Some(d) = self.data else { return true };
        let ai = |table: i32, row: i32| d.m2da_int(table, "FollowerAI", row, "").unwrap_or(0);
        let base = d.m2da_int(137, "ConditionBase", t.condition, "").unwrap_or(0);
        // Table 139 is read only for a base of 0 or more (`JL` at 0x00661740); below, its flag stays 0.
        let base_ai = if base >= 0 { ai(139, base) } else { 0 };
        ai(137, t.condition) != 0
            && base_ai != 0
            && ai(140, t.target_type) != 0
            && ai(141, t.command) != 0
            && self.tactic_command_valid(d, o, t.target_type, base_ai, t.command, t.param)
    }

    /// `PartyTactics::IsCommandValid` (0x007B0040, Party.md "The validity test"): valid when the command is among those
    /// `ListCommands` (0x007AFE80) offers: the command type's row (141) needs FollowerAI, and its ValidForTarget AND the
    /// target type's (140) Type non-zero; then by its UseType: 0 valid; 4 valid when the creature's ability list is not
    /// empty, or with UseItem the party's item list; 2 when its modal list is not empty; any other never. Not offered,
    /// Use Ability ([`TACTIC_USE_ABILITY`], 0x007B00B0) is still valid when `param` is among the creature's abilities
    /// `ListAbilities` (0x007AED50) lists. Use Item's own test (0x007B00F4) needs an item other than -1 (0x007B00F9),
    /// and SetTacticEntry, this test's one caller here, hands it -1 (0x0066179D), so it never runs. `base` is the base
    /// condition's row the abilities' AOE filter reads (139 FilterAOE).
    fn tactic_command_valid(
        &self,
        d: &dyn crate::world::game::Data,
        o: u32,
        target: i32,
        base: i32,
        command: i32,
        param: i32,
    ) -> bool {
        let int = |table: i32, column: &str, row: i32| d.m2da_int(table, column, row, "").unwrap_or(0);
        let ability = |a: i32, column: &str| int(1, column, a);
        // The creature's talents, spells and skills (stats +0x150, +0x160, +0x170; not +0x180's item abilities),
        // by UseType and ShowIntactics: 0x007AED50 for 4, whose TargetType test (0x007AC000's 1, 2 or 4 against 7)
        // every target passes, and AOE_Type when the base condition filters; 0x007AEF50 for 2, the mode's state not
        // tested. With `only`, whether that one is among them.
        let abilities = |use_type: i32, filter: bool, only: Option<i32>| {
            self.world.get(o).is_some_and(|c| {
                c.abilities
                    .talents_spells_skills(|a| d.m2da_int(1, "AbilityType", a, ""))
                    .into_iter()
                    .any(|a| {
                        only.is_none_or(|p| p == a)
                            && ability(a, "UseType") == use_type
                            && ability(a, "ShowIntactics") != 0
                            && (!filter || ability(a, "AOE_Type") != 0)
                    })
            })
        };
        let filter = int(139, "FilterAOE", base) != 0;
        let offered = int(141, "FollowerAI", command) != 0
            && int(141, "ValidForTarget", command) & int(140, "Type", target) != 0
            && self.tactic_command_offered(d, target, command, &abilities, filter);
        offered || (command == TACTIC_USE_ABILITY && abilities(4, filter, Some(param)))
    }

    /// The UseType test `ListCommands` (0x007AFE80) makes of a command type that passed its FollowerAI and target tests.
    fn tactic_command_offered(
        &self,
        d: &dyn crate::world::game::Data,
        target: i32,
        command: i32,
        abilities: &dyn Fn(i32, bool, Option<i32>) -> bool,
        filter: bool,
    ) -> bool {
        let int = |table: i32, column: &str, row: i32| d.m2da_int(table, column, row, "").unwrap_or(0);
        let ability = |a: i32, column: &str| int(1, column, a);
        match int(141, "UseType", command) {
            0 => true,
            // UseItem set: the item list decides (the jump at 0x007AFFC4).
            4 if int(141, "UseItem", command) != 0 => {
                // 0x007AF6C0 (`PartyTactics::ListItems`): the party inventory's items (the party's ItemLocation at +0x20C, `ItemLocation::AppendItemsTo`:
                // the backpack; a worn item is in its creature's own location, Party.md) whose ability (item +0x660; 0, none, skips the item at
                // 0x007AF790 before ABI_base is read) shows in tactics and has the target type's bit (0x007AC000: Self 1, Enemy 4, any other 2)
                // in its TargetType.
                let bit = match target {
                    1 => 1,
                    3 => 4,
                    _ => 2,
                };
                self.world.backpack(self.world.party()).iter().any(|&i| {
                    self.world.get(i).and_then(|i| i.item.as_ref()).is_some_and(|i| {
                        i.ability != 0
                            && ability(i.ability, "ShowIntactics") != 0
                            && ability(i.ability, "TargetType") & bit != 0
                    })
                })
            }
            4 => abilities(4, filter, None),
            2 => abilities(2, false, None),
            _ => false,
        }
    }

    /// Whether a creature perceives a hostile, living one.
    /// Whether a creature perceives a hostile (0x006AC230, get_nearest.md): each of its perception
    /// list asked `IsObjectHostile`, with no test of death or activity, so one that died counts
    /// until perception drops it. Nothing is updated.
    pub(crate) fn perceives_hostiles(&self, o: u32) -> bool {
        self.creature_data(o)
            .is_some_and(|c| c.perceived.iter().any(|&p| hostile_to(self.world, o, p)))
    }

    pub(crate) fn tactic(&self, o: u32, index: i32) -> Tactic {
        if !self.has_tactics(o) {
            return Tactic::default();
        }
        self.creature_data(o)
            .and_then(|c| c.tactics.get(&index))
            .cloned()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LOAD_TACTICS_PRESET, TACTIC_USE_ITEM, TACTICS_AT_FIRST, Tactic, TacticsData, restore_tactics, tactics_of,
    };
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_TACTIC_PRESET_ID, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT,
        GET_EVENT_TYPE, GET_NUM_TACTICS, GET_TACTIC_COMMAND, GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_CONDITION_OBJECT,
        GET_TACTIC_PRESET_ID, GET_TACTIC_TARGET_OBJECT, IS_PERCEIVING_HOSTILES, RESET_REACTION, SET_LOCAL_INT,
        SET_LOCAL_OBJECT, SET_NUM_TACTICS, SET_REACTION_OVERRIDE, SET_TACTIC_PRESET_ID,
    };
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::scripting::{
        commands::Functions,
        events::Scripts,
        machine::{Machine, Op, Script},
    };
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use Value::{Int as I, Object as O};
    use std::collections::HashMap;
    use std::sync::Arc;

    /// A row with every field PartyTacticEntry::Reset (0x007ABEC0) touches, and the two objects it does not, set.
    fn used_row() -> Tactic {
        Tactic {
            enabled: false,
            target_type: 3,
            condition: 12,
            command: TACTIC_USE_ITEM,
            param: 200,
            target_object: Some(5),
            condition_object: Some(6),
            command_item: 9,
            item_tag: "potion_tag".into(),
            item_resref: "potion_ref".into(),
        }
    }

    /// 0x007ABEEF: Enabled (+0x58) is set to 1, so a row that was off is on again.
    #[test]
    fn reset_turns_the_row_on() {
        let mut t = used_row();
        t.reset();
        assert!(t.enabled);
    }

    /// 0x007ABEFC, 0x007ABF0F, 0x007ABF22, 0x007ABF35: Target, Condition, Command and CommandParam are 0.
    #[test]
    fn reset_zeroes_target_condition_command_and_param() {
        let mut t = used_row();
        t.reset();
        assert_eq!((t.target_type, t.condition, t.command, t.param), (0, 0, 0, 0));
    }

    /// 0x007ABF48: CommandItem (+0xC8) is -1, no item.
    #[test]
    fn reset_clears_the_command_item() {
        let mut t = used_row();
        t.reset();
        assert_eq!(t.command_item, OBJECT_INVALID);
    }

    /// 0x007ABFD1, 0x007ABFE1: the item's tag (+0x128) and resref (+0x144) are emptied.
    #[test]
    fn reset_empties_the_items_tag_and_resref() {
        let mut t = used_row();
        t.reset();
        assert_eq!((t.item_tag.as_str(), t.item_resref.as_str()), ("", ""));
    }

    /// 0x007ABF76, 0x007ABFB3: the item's name and icon are emptied. Paragon's screen works them out from the item and
    /// its resref, so a reset row has neither an item nor a resref to show them by.
    #[test]
    fn reset_leaves_nothing_to_show_an_items_name_or_icon_by() {
        let mut t = used_row();
        t.reset();
        assert_eq!(t.command_item, OBJECT_INVALID);
        assert!(t.item_resref.is_empty() && t.item_tag.is_empty());
    }

    /// TargetID (+0x78) and ConditionID (+0x98) are not written: the row's per-follower objects stay.
    #[test]
    fn reset_keeps_the_rows_objects() {
        let mut t = used_row();
        t.reset();
        assert_eq!((t.target_object, t.condition_object), (Some(5), Some(6)));
    }

    /// The whole reset row: a new row's values with the old objects. Only the row is written: another row is not.
    #[test]
    fn reset_writes_only_its_own_row() {
        let mut rows = [used_row(), used_row()];
        rows[0].reset();
        assert_eq!(
            rows[0],
            Tactic {
                target_object: Some(5),
                condition_object: Some(6),
                ..Tactic::default()
            }
        );
        assert_eq!(rows[1], used_row());
    }

    /// A row with no objects comes back as a new row, and a second reset changes nothing.
    #[test]
    fn reset_of_a_row_without_objects_is_a_new_row() {
        let mut t = Tactic {
            target_object: None,
            condition_object: None,
            ..used_row()
        };
        t.reset();
        assert_eq!(t, Tactic::default());
        t.reset();
        assert_eq!(t, Tactic::default());
    }

    /// A creature in the party's pool (follower state 2), with the new tactics object joining gives it.
    fn follower(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        crate::game::party::membership::restore_follower_state(w, c, 2);
        c
    }

    /// PartyTacticEntry::PartyTacticEntry (0x007AD310): Enabled is built 0 and its last call (0x007AD83A) sets it to 1,
    /// so a new row is on.
    #[test]
    fn a_new_row_is_on() {
        assert!(Tactic::default().enabled);
    }

    /// 0x007AD384, 0x007AD3A9, 0x007AD3D1, 0x007AD3E5: Target, Condition, Command and CommandParam are 0.
    #[test]
    fn a_new_rows_target_condition_command_and_param_are_0() {
        let t = Tactic::default();
        assert_eq!((t.target_type, t.condition, t.command, t.param), (0, 0, 0, 0));
    }

    /// 0x007AD3F5: CommandItem is -1, no item.
    #[test]
    fn a_new_row_has_no_command_item() {
        assert_eq!(Tactic::default().command_item, OBJECT_INVALID);
    }

    /// 0x007AD395, 0x007AD3BD: TargetID and ConditionID are 0, so both getters answer object 0 for a row that exists but
    /// was given no objects (not OBJECT_INVALID).
    #[test]
    fn a_new_rows_objects_are_0() {
        let mut w = World::default();
        let c = follower(&mut w);
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(1)]), [O(0)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(1)]), [O(0)]);
    }

    /// 0x007AD461, 0x007AD471: the item's tag (+0x128) and resref (+0x144) are empty; GetTacticCommandItemTag answers "".
    #[test]
    fn a_new_rows_item_tag_and_resref_are_empty() {
        let t = Tactic::default();
        assert_eq!((t.item_tag.as_str(), t.item_resref.as_str()), ("", ""));
        let mut w = World::default();
        let c = follower(&mut w);
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
        assert_eq!(
            call(&mut w, c, GET_TACTIC_COMMAND_ITEM_TAG, &[O(c), I(1)]),
            [Value::String("".into())]
        );
    }

    /// 0x007AD420, 0x007AD448: ItemName and ItemIcon are empty. The screen works them out from the item and its resref, so
    /// a new row has neither an item nor a resref to show them by.
    #[test]
    fn a_new_row_has_nothing_to_show_an_items_name_or_icon_by() {
        let t = Tactic::default();
        assert_eq!(t.command_item, OBJECT_INVALID);
        assert!(t.item_resref.is_empty());
    }

    /// The constructor takes no argument and reads nothing outside the row: every row ResizeEntries (0x007AF2E0) adds,
    /// the live rows and each custom preset's, is the same fresh row.
    #[test]
    fn rows_a_resize_adds_are_fresh_rows() {
        let mut w = World::default();
        let c = follower(&mut w);
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(3), I(0)]);
        let t = tactics_of(&w, c).unwrap();
        assert_eq!(t.entries, vec![Tactic::default(); 3]);
        assert!(!t.custom.is_empty());
        for preset in &t.custom {
            assert_eq!(preset, &vec![Tactic::default(); 3]);
        }
    }

    /// A row with its command and param set, and off: unlike a fresh row.
    fn row(command: i32) -> Tactic {
        Tactic {
            enabled: false,
            command,
            param: command * 10,
            ..Tactic::default()
        }
    }

    /// A follower whose live rows are `rows` and whose three custom presets each hold `rows` too.
    fn with_rows(w: &mut World, rows: &[Tactic]) -> u32 {
        let c = follower(w);
        assert!(restore_tactics(
            w,
            c,
            TacticsData {
                enabled: true,
                entries: rows.to_vec(),
                custom: vec![rows.to_vec(); 3],
                ..TacticsData::default()
            }
        ));
        c
    }

    fn resize(w: &mut World, c: u32, n: i32) {
        call(w, c, SET_NUM_TACTICS, &[O(c), I(n), I(1)]);
    }

    /// PartyTactics::ResizeEntries (0x007AF2E0): the rows from n up are deleted (0x007AF325-0x007AF39B); a getter on
    /// one answers the out-of-range default.
    #[test]
    fn a_shrink_deletes_the_rows_past_n() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6), row(7)]);
        resize(&mut w, c, 1);
        assert_eq!(tactics_of(&w, c).unwrap().entries, vec![row(5)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(2)]), [I(0)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(3)]), [I(0)]);
    }

    /// Rows below both the old count and n are not touched, growing or shrinking.
    #[test]
    fn rows_below_n_are_kept() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6), row(7)]);
        resize(&mut w, c, 5);
        assert_eq!(tactics_of(&w, c).unwrap().entries[..3], [row(5), row(6), row(7)]);
        resize(&mut w, c, 2);
        assert_eq!(tactics_of(&w, c).unwrap().entries, vec![row(5), row(6)]);
    }

    /// The slots from the old count to n get a new row each (0x007AF3CD, the constructor 0x007AD310).
    #[test]
    fn a_grow_adds_fresh_rows() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5)]);
        resize(&mut w, c, 3);
        let entries = tactics_of(&w, c).unwrap().entries;
        assert_eq!(entries[1..], [Tactic::default(), Tactic::default()]);
        assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(3)]), [O(0)]);
    }

    /// Shrunk and grown back: the regrown slots are new rows, not the deleted ones.
    #[test]
    fn a_shrink_then_grow_does_not_bring_rows_back() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6), row(7)]);
        resize(&mut w, c, 1);
        resize(&mut w, c, 3);
        assert_eq!(
            tactics_of(&w, c).unwrap().entries,
            vec![row(5), Tactic::default(), Tactic::default()]
        );
        assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(3)]), [I(0)]);
    }

    /// The count is n, with no clamp (the resize at 0x007AF3A0 takes n as given): 0, and more than any table has.
    #[test]
    fn the_count_is_exactly_n() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6)]);
        for n in [0, 1, 40, 3] {
            resize(&mut w, c, n);
            assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(n)]);
            assert_eq!(tactics_of(&w, c).unwrap().entries.len(), n as usize);
        }
    }

    /// GetNumTactics (0x0066D580) pops one object (0x0066D58F) and pushes one int (0x0066D5E6) over the cell beneath, a
    /// creature with tactics or anything else.
    #[test]
    fn get_num_tactics_0x0066d580_pops_one_object_and_pushes_one_int() {
        let mut w = World::default();
        let c = follower(&mut w);
        for (o, n) in [(c, TACTICS_AT_FIRST), (OBJECT_INVALID, 0)] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(O(o)),
                Op::Action {
                    command: GET_NUM_TACTICS,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine.run(&script, &mut Functions::new(&mut w)).unwrap();
            assert_eq!(machine.stack(), [I(7), I(n)]);
        }
    }

    /// The count of the tactics list's rows ((end - begin) >> 2 of +0x6C, 0x0066D5D5): a new member's 4 (the constructor
    /// 0x007B1120), then whatever SetNumTactics set.
    #[test]
    fn get_num_tactics_0x0066d580_answers_the_number_of_rows() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(TACTICS_AT_FIRST)]);
        resize(&mut w, c, 7);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(7)]);
        let c = with_rows(&mut w, &[row(5), row(6)]);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
    }

    /// The party AI switched off (Enabled, +0x5C, clear: the JZ at 0x0066D5C0): 0, whatever the rows; on again, the count.
    #[test]
    fn get_num_tactics_0x0066d580_is_0_while_the_party_ai_is_off() {
        let mut w = World::default();
        let c = follower(&mut w);
        let rows = vec![row(5), row(6), row(7)];
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: false,
                entries: rows.clone(),
                ..TacticsData::default()
            }
        ));
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(0)]);
        assert_eq!(tactics_of(&w, c).unwrap().entries.len(), 3);
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: true,
                entries: rows,
                ..TacticsData::default()
            }
        ));
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(3)]);
    }

    /// No tactics object (PartyTactics::Of 0x007AD0D0 null, the JZ at 0x0066D5B4): a creature outside the pool, a placeable,
    /// an invalid id answer the 0 EDI starts at (0x0066D58D).
    #[test]
    fn get_num_tactics_0x0066d580_is_0_without_a_tactics_object() {
        let mut w = World::default();
        let c = follower(&mut w);
        let area = w.get(c).unwrap().area;
        let outsider = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        w.get_mut(outsider).unwrap().creature.num_tactics = 5;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [outsider, p, OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(o)]), [I(0)]);
        }
    }

    /// A list resized to no rows (the null begin at 0x0066D5CD, or a size of 0) answers 0.
    #[test]
    fn get_num_tactics_0x0066d580_is_0_for_an_empty_list() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5)]);
        resize(&mut w, c, 0);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(0)]);
        let c = with_rows(&mut w, &[]);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(0)]);
    }

    /// SetNumTactics (0x007AFB70) resizes each custom preset as the live rows (0x007AFBC4): each keeps its rows below n
    /// and gets new rows past its old length.
    #[test]
    fn every_custom_preset_is_resized_too() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6), row(7)]);
        resize(&mut w, c, 2);
        for preset in tactics_of(&w, c).unwrap().custom {
            assert_eq!(preset, vec![row(5), row(6)]);
        }
        resize(&mut w, c, 4);
        for preset in tactics_of(&w, c).unwrap().custom {
            assert_eq!(preset, vec![row(5), row(6), Tactic::default(), Tactic::default()]);
        }
    }

    /// PartyTactics::SetNumTactics (0x007AFB70) resizes each preset on its own (0x007AFBC4): a preset shorter or longer
    /// than the live rows keeps its own rows below n and gets new rows from its own length up.
    #[test]
    fn each_preset_is_resized_from_its_own_length() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: true,
                entries: vec![row(5), row(6)],
                custom: vec![vec![row(1)], vec![row(1), row(2), row(3), row(4), row(5)], vec![]],
                ..TacticsData::default()
            }
        ));
        resize(&mut w, c, 3);
        let t = tactics_of(&w, c).unwrap();
        assert_eq!(t.entries, vec![row(5), row(6), Tactic::default()]);
        assert_eq!(
            t.custom,
            vec![
                vec![row(1), Tactic::default(), Tactic::default()],
                vec![row(1), row(2), row(3)],
                vec![Tactic::default(); 3],
            ]
        );
    }

    /// The loop walks the presets there are (bounded at 0x007AFBA5): none is added or removed, whatever n is.
    #[test]
    fn the_number_of_presets_is_kept() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5)]);
        let presets = tactics_of(&w, c).unwrap().custom.len();
        for n in [0, 6, 2] {
            resize(&mut w, c, n);
            assert_eq!(tactics_of(&w, c).unwrap().custom.len(), presets);
        }
    }

    /// SetNumTactics touches the rows alone: the preset ids, type, index, dirty flag and the party AI switch stay, and
    /// without the handler's notification flag no alert is sent.
    #[test]
    fn only_the_rows_change() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: true,
                dirty: true,
                preset_type: 2,
                preset_index: 1,
                entries: vec![row(5)],
                presets: vec![10, 20],
                custom: vec![vec![row(5)]; 3],
            }
        ));
        let alerts = w.interface.alert_requests.len();
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(3), I(0)]);
        let t = tactics_of(&w, c).unwrap();
        assert_eq!(
            (t.enabled, t.dirty, t.preset_type, t.preset_index, t.presets),
            (true, true, 2, 1, vec![10, 20])
        );
        assert_eq!(w.interface.alert_requests.len(), alerts);
    }

    /// The PartyTactics constructor's SetNumTactics(TACTICS_AT_FIRST) (0x007B162E): a new member's live rows and each
    /// custom preset hold that many fresh rows.
    #[test]
    fn a_new_members_rows_and_presets_are_resized_together() {
        let w = World::default();
        // The hero is in the pool from the start, with a new tactics object.
        let t = tactics_of(&w, w.hero()).unwrap();
        let fresh = vec![Tactic::default(); TACTICS_AT_FIRST as usize];
        assert_eq!(t.entries, fresh);
        assert!(!t.custom.is_empty());
        for preset in t.custom {
            assert_eq!(preset, fresh);
        }
    }

    /// A new tactics object as the PartyTactics constructor (0x007B1120) builds it: a creature's on joining the pool.
    fn new_object() -> TacticsData {
        let mut w = World::default();
        let c = follower(&mut w);
        tactics_of(&w, c).expect("a pool member has a tactics object")
    }

    /// PartyTactics::PartyTactics 0x007B118D: Enabled (+0x5C) is built from 1, so the new member's party AI is on.
    #[test]
    fn party_tactics_0x007b1120_a_new_object_is_enabled() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(tactics_of(&w, c).unwrap().enabled);
        assert!(crate::game::party::party_ai::party_ai(&w, c));
    }

    /// 0x007B162E: SetNumTactics(TACTICS_AT_FIRST) gives the list that many rows, each a new row (0x007AD310).
    #[test]
    fn party_tactics_0x007b1120_a_new_object_has_four_fresh_rows() {
        let t = new_object();
        assert_eq!(t.entries, vec![Tactic::default(); TACTICS_AT_FIRST as usize]);
        assert_eq!(TACTICS_AT_FIRST, 4);
    }

    /// 0x007B11C1: PresetIdList (+0x88) is built empty: no predefined preset is added.
    #[test]
    fn party_tactics_0x007b1120_a_new_object_has_no_presets_added() {
        assert!(new_object().presets.is_empty());
    }

    /// 0x007B1233, 0x007B121B: PresetType (+0xD4) 1, custom, and PresetIndex (+0xC4) 0.
    #[test]
    fn party_tactics_0x007b1120_a_new_object_is_on_custom_preset_0() {
        let t = new_object();
        assert_eq!((t.preset_type, t.preset_index), (1, 0));
    }

    /// 0x007B1247: Dirty (+0xE4) is built from 0.
    #[test]
    fn party_tactics_0x007b1120_a_new_object_is_not_dirty() {
        assert!(!new_object().dirty);
    }

    /// 0x007B1203, 0x007B1625: NumCustomSlots (+0xB4) is 3, and the custom presets are resized to it.
    #[test]
    fn party_tactics_0x007b1120_a_new_object_has_three_custom_slots() {
        assert_eq!(new_object().custom.len(), 3);
    }

    /// 0x007B162E after 0x007B1625: SetNumTactics (0x007AFB70) runs over the three slots made just before it, so each
    /// holds as many new rows as the list.
    #[test]
    fn party_tactics_0x007b1120_each_custom_slot_holds_the_lists_rows() {
        let t = new_object();
        for slot in &t.custom {
            assert_eq!(slot, &t.entries);
            assert_eq!(slot.len(), TACTICS_AT_FIRST as usize);
        }
    }

    /// The constructor takes only the owner's id: a new object holds the defaults alone. A creature that leaves the pool
    /// and rejoins it gets a new one, none of its earlier rows or settings, the same as a creature that never had one.
    #[test]
    fn party_tactics_0x007b1120_a_new_object_keeps_nothing_from_before() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: false,
                dirty: true,
                preset_type: 2,
                preset_index: 1,
                entries: vec![row(5), row(6)],
                presets: vec![10],
                custom: vec![vec![row(5)]; 3],
            }
        ));
        crate::game::party::membership::set_follower_state(&mut w, c, 0);
        assert_eq!(tactics_of(&w, c), None);
        crate::game::party::membership::restore_follower_state(&mut w, c, 2);
        assert_eq!(tactics_of(&w, c), Some(new_object()));
    }

    /// A save's tactics as `PartyTactics::Load` (0x007AFBF0) reads them, the fields given over a plain record.
    fn saved(f: impl FnOnce(&mut TacticsData)) -> TacticsData {
        let mut t = TacticsData {
            enabled: true,
            preset_type: 1,
            entries: vec![row(5)],
            custom: vec![vec![row(5)]; 3],
            ..TacticsData::default()
        };
        f(&mut t);
        t
    }

    /// `PartyTactics::Load` (0x007AFBF0): the enabled byte (0x41B7, set as byte != 0 at 0x007AFC4D) switches the party AI.
    #[test]
    fn party_tactics_load_0x007afbf0_sets_the_enabled_switch() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(&mut w, c, saved(|t| t.enabled = false)));
        assert!(!tactics_of(&w, c).unwrap().enabled);
        assert!(!crate::game::party::party_ai::party_ai(&w, c));
        assert!(restore_tactics(&mut w, c, saved(|t| t.enabled = true)));
        assert!(crate::game::party::party_ai::party_ai(&w, c));
    }

    /// Dirty (0x41C0), PresetType (0x41C1) and PresetIndex (0x41C2) take the saved values (0x007AFC99, 0x007AFCCC, 0x007AFCFF).
    #[test]
    fn party_tactics_load_0x007afbf0_takes_dirty_and_the_preset_in_use() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            saved(|t| {
                t.dirty = true;
                t.preset_type = 2;
                t.preset_index = 3;
            })
        ));
        let t = tactics_of(&w, c).unwrap();
        assert_eq!((t.dirty, t.preset_type, t.preset_index), (true, 2, 3));
    }

    /// The preset id list (0x41C3) is resized to the saved count and takes its ids in order (0x007AFD42, 0x007AFD8E): a
    /// shorter saved list leaves none of the earlier ids.
    #[test]
    fn party_tactics_load_0x007afbf0_takes_the_saved_preset_ids() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(&mut w, c, saved(|t| t.presets = vec![4, 8, 15])));
        assert_eq!(tactics_of(&w, c).unwrap().presets, [4, 8, 15]);
        assert!(restore_tactics(&mut w, c, saved(|t| t.presets = vec![16])));
        assert_eq!(tactics_of(&w, c).unwrap().presets, [16]);
    }

    /// The main entries are the saved ones at their count (`ReadEntriesFromSave` 0x007AFE72, `ResizeEntries` 0x007AF471):
    /// earlier rows are replaced, not merged.
    #[test]
    fn party_tactics_load_0x007afbf0_replaces_the_main_entries() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(1), row(2), row(3)]);
        assert!(restore_tactics(&mut w, c, saved(|t| t.entries = vec![row(9), row(8)])));
        assert_eq!(tactics_of(&w, c).unwrap().entries, [row(9), row(8)]);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(3)]), [I(0)]);
    }

    /// The saved custom lists fill the slots for the fewer of the two counts (0x007AFDDE-0x007AFE06), each slot taking its
    /// saved list's length (0x007AFE52); lists past the three slots are dropped.
    #[test]
    fn party_tactics_load_0x007afbf0_fills_the_custom_slots_at_their_saved_lengths() {
        let mut w = World::default();
        let c = follower(&mut w);
        let lists = vec![
            vec![row(1)],
            vec![row(2), row(3)],
            vec![row(4); 6],
            vec![row(7)],
            vec![row(8)],
        ];
        assert!(restore_tactics(&mut w, c, saved(|t| t.custom = lists.clone())));
        assert_eq!(tactics_of(&w, c).unwrap().custom, lists[..3]);
    }

    /// A custom slot the save lacks keeps the rows it was built with, four fresh rows (`TACTICS_AT_FIRST`): `ResizeEntries`
    /// (0x007AF2E0) of the main list resizes that list alone, whatever its saved length.
    #[test]
    fn party_tactics_load_0x007afbf0_keeps_a_slot_the_save_lacks_as_built() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            saved(|t| {
                t.entries = vec![row(5), row(6)];
                t.custom = vec![vec![row(1)]];
            })
        ));
        let custom = tactics_of(&w, c).unwrap().custom;
        let built = vec![Tactic::default(); TACTICS_AT_FIRST as usize];
        assert_eq!(custom, [vec![row(1)], built.clone(), built]);
    }

    /// A creature outside the party's pool has no tactics object for `CCCreature::LoadFromStruct` (0x006BE980) to call
    /// the load on: nothing is loaded, and it has no tactics after.
    #[test]
    fn party_tactics_load_0x007afbf0_loads_nothing_into_a_creature_without_a_tactics_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(!restore_tactics(&mut w, c, saved(|_| {})));
        assert_eq!(tactics_of(&w, c), None);
        crate::game::party::membership::restore_follower_state(&mut w, c, 2);
        assert_eq!(tactics_of(&w, c), Some(new_object()));
    }

    /// A negative n is unsigned past the row count (0x007AF31F) and past the vector's maximum size: nothing is deleted,
    /// the resize throws before a row is made, so the live rows and the presets stay, and no slot alert is sent.
    #[test]
    fn a_negative_n_changes_nothing() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6)]);
        let before = tactics_of(&w, c).unwrap();
        let alerts = w.interface.alert_requests.len();
        resize(&mut w, c, -1);
        assert_eq!(tactics_of(&w, c).unwrap(), before);
        assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
        assert_eq!(w.interface.alert_requests.len(), alerts);
    }

    /// SetNumTactics (0x0066D600) pops the object, n, then bSendNotification (0x0066D60E, 0x0066D62D, 0x0066D64E) and
    /// pushes nothing: the cell beneath is all that is left.
    #[test]
    fn set_num_tactics_0x0066d600_pops_object_n_flag_and_pushes_nothing() {
        let mut w = World::default();
        let c = follower(&mut w);
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(I(0)),
            Op::Const(I(6)),
            Op::Const(O(c)),
            Op::Action {
                command: SET_NUM_TACTICS,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(7)]);
        assert_eq!(tactics_of(&w, c).unwrap().entries.len(), 6);
    }

    /// bSendNotification set and n above the old count (read before the resize, 0x0066D673; the JLE at 0x0066D699): one
    /// tactics-slot alert for the creature with n - old (AddTacticsSlotAlert 0x00629870 at 0x0066D6B9).
    #[test]
    fn set_num_tactics_0x0066d600_alerts_the_slots_gained() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6)]);
        w.interface.alert_requests.clear();
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(5), I(1)]);
        assert_eq!(
            w.interface.alert_requests,
            vec![crate::gui::AlertRequest::TacticsSlots { creature: c, gained: 3 }]
        );
    }

    /// No alert with bSendNotification 0 (the JZ at 0x0066D6A0), nor for a count kept or lowered (the JLE at
    /// 0x0066D699); the resize happens all the same.
    #[test]
    fn set_num_tactics_0x0066d600_does_not_alert_without_the_flag_or_a_gain() {
        let mut w = World::default();
        let c = with_rows(&mut w, &[row(5), row(6), row(7)]);
        w.interface.alert_requests.clear();
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(6), I(0)]);
        assert_eq!(tactics_of(&w, c).unwrap().entries.len(), 6);
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(6), I(1)]);
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(1)]);
        assert_eq!(tactics_of(&w, c).unwrap().entries, vec![row(5), row(6)]);
        assert!(w.interface.alert_requests.is_empty());
    }

    /// The handler reads no party AI switch: a member with its party AI off (Enabled clear) is resized, and alerted, all
    /// the same.
    #[test]
    fn set_num_tactics_0x0066d600_resizes_with_the_party_ai_off() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: false,
                entries: vec![row(5)],
                ..TacticsData::default()
            }
        ));
        w.interface.alert_requests.clear();
        call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(3), I(1)]);
        let t = tactics_of(&w, c).unwrap();
        assert!(!t.enabled);
        assert_eq!(t.entries, vec![row(5), Tactic::default(), Tactic::default()]);
        assert_eq!(
            w.interface.alert_requests,
            vec![crate::gui::AlertRequest::TacticsSlots { creature: c, gained: 2 }]
        );
    }

    /// No tactics object (PartyTactics::Of 0x007AD0D0 null, the JZ at 0x0066D669): a creature outside the pool, a placeable
    /// and an invalid id are left as they are, no alert is queued, and the script goes on.
    #[test]
    fn set_num_tactics_0x0066d600_leaves_anything_without_tactics() {
        let mut w = World::default();
        let c = follower(&mut w);
        let area = w.get(c).unwrap().area;
        let outsider = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        w.get_mut(outsider).unwrap().creature.num_tactics = 2;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.interface.alert_requests.clear();
        for o in [outsider, p, OBJECT_INVALID] {
            assert!(call(&mut w, c, SET_NUM_TACTICS, &[O(o), I(9), I(1)]).is_empty());
        }
        assert_eq!(w.get(outsider).unwrap().creature.num_tactics, 2);
        assert_eq!(tactics_of(&w, outsider), None);
        assert!(w.interface.alert_requests.is_empty());
    }

    /// A creature of `group` in `area`, for `CCCreature::IsPerceivingHostiles` (0x006AC230).
    fn of_group(w: &mut World, area: u32, group: i32) -> u32 {
        let o = w.add(ObjectType::Creature, "g", "g", area, Vec3::ZERO);
        w.get_mut(o).unwrap().state.insert("group", group);
        o
    }

    /// An area holding a perceiver of group 3, with groups 3 and 5 hostile and 3 and 4 not.
    fn perceiver(w: &mut World) -> (u32, u32) {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.set_hostile(3, 5, true);
        w.set_hostile(3, 4, false);
        (area, of_group(w, area, 3))
    }

    fn perceives_hostiles(w: &mut World, c: u32) -> Vec<Value> {
        call(w, c, IS_PERCEIVING_HOSTILES, &[O(c)])
    }

    /// 0x006AC258 JZ 0x006AC281: an empty perceived set (+0xC18) answers FALSE.
    #[test]
    fn an_empty_perceived_set_perceives_no_hostile() {
        let mut w = World::default();
        let (_, c) = perceiver(&mut w);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
    }

    /// Only the set is walked: friends in it answer FALSE, and a hostile standing beside the creature but not in its set
    /// counts for nothing.
    #[test]
    fn friends_alone_in_the_set_and_a_hostile_outside_it_answer_false() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let kin = of_group(&mut w, area, 3);
        let neutral = of_group(&mut w, area, 4);
        let _foe = of_group(&mut w, area, 5);
        w.get_mut(c).unwrap().creature.perceived.extend([kin, neutral]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
    }

    /// 0x006AC268 CMP EAX,1 / JZ 0x006AC28A: one hostile anywhere in the set, first, among friends or last, answers TRUE.
    #[test]
    fn one_hostile_anywhere_in_the_set_answers_true() {
        for at in 0..3 {
            let mut w = World::default();
            let (area, c) = perceiver(&mut w);
            let mut list = vec![of_group(&mut w, area, 3), of_group(&mut w, area, 4)];
            list.insert(at, of_group(&mut w, area, 5));
            w.get_mut(c).unwrap().creature.perceived = list;
            assert_eq!(perceives_hostiles(&mut w, c), [I(1)], "hostile at {at}");
        }
    }

    /// The test is IsObjectHostile's (0x006A2B80 to 0x0064BB40) with the perceiver first: a reaction override of 1 on
    /// either side makes a neutral of another group count; one of 0 makes a hostile group's member not count.
    #[test]
    fn a_reaction_override_decides_which_perceived_creature_counts() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let neutral = of_group(&mut w, area, 4);
        w.get_mut(c).unwrap().creature.perceived.push(neutral);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(neutral), I(1)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)], "the perceived one's override");
        call(&mut w, c, RESET_REACTION, &[O(neutral)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)], "the perceiver's override");

        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let foe = of_group(&mut w, area, 5);
        w.get_mut(c).unwrap().creature.perceived.push(foe);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(foe), I(0)]);
        assert_eq!(perceives_hostiles(&mut w, c), [I(0)]);
    }

    /// No test of death: a dead hostile still in the set makes the answer TRUE.
    #[test]
    fn a_dead_hostile_still_in_the_set_counts() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let foe = of_group(&mut w, area, 5);
        w.set_dead_for_test(foe, true);
        w.get_mut(c).unwrap().creature.perceived.push(foe);
        assert!(w.creature_dead(foe));
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)]);
    }

    /// Nothing is changed: the set is the same after the question, whatever the answer.
    #[test]
    fn asking_leaves_the_perceived_set_as_it_was() {
        let mut w = World::default();
        let (area, c) = perceiver(&mut w);
        let list = vec![
            of_group(&mut w, area, 4),
            of_group(&mut w, area, 5),
            of_group(&mut w, area, 3),
        ];
        w.get_mut(c).unwrap().creature.perceived = list.clone();
        assert_eq!(perceives_hostiles(&mut w, c), [I(1)]);
        assert_eq!(w.get(c).unwrap().creature.perceived, list);
    }

    /// A follower whose tactics have the preset fields given, the rest as a save of none leaves them.
    fn with_preset(w: &mut World, preset_type: u8, dirty: bool, preset_index: u8, presets: &[i32]) -> u32 {
        let c = follower(w);
        assert!(restore_tactics(
            w,
            c,
            TacticsData {
                enabled: true,
                dirty,
                preset_type,
                preset_index,
                presets: presets.to_vec(),
                ..TacticsData::default()
            }
        ));
        c
    }

    fn preset_id(w: &mut World, o: u32) -> Vec<Value> {
        call(w, o, GET_TACTIC_PRESET_ID, &[O(o)])
    }

    /// ForScript_GetTacticPresetID (0x007ADB13-0x007ADB28): PresetType 2, not dirty, answers PresetIdList[PresetIndex].
    #[test]
    fn get_tactic_preset_id_0x00651650_answers_the_list_entry_at_the_index() {
        let mut w = World::default();
        let c = with_preset(&mut w, 2, false, 1, &[3, 9, 12]);
        assert_eq!(preset_id(&mut w, c), [I(9)]);
        let c = with_preset(&mut w, 2, false, 0, &[3, 9, 12]);
        assert_eq!(preset_id(&mut w, c), [I(3)]);
    }

    /// The one SetTacticPresetID made the creature's own is the one answered.
    #[test]
    fn get_tactic_preset_id_0x00651650_answers_what_set_tactic_preset_id_chose() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert_eq!(preset_id(&mut w, c), [I(0)], "a new object's PresetType is 1");
        for p in [4, 7, 11] {
            call(&mut w, c, ADD_TACTIC_PRESET_ID, &[O(c), I(p)]);
        }
        call(&mut w, c, SET_TACTIC_PRESET_ID, &[O(c), I(7)]);
        assert_eq!(preset_id(&mut w, c), [I(7)]);
        call(&mut w, c, SET_TACTIC_PRESET_ID, &[O(c), I(11)]);
        assert_eq!(preset_id(&mut w, c), [I(11)]);
    }

    /// PresetType other than 2 (0x007ADAC1 CMP EAX,2 / JNZ): 0, the index and list as they may be.
    #[test]
    fn get_tactic_preset_id_0x00651650_is_0_unless_the_type_is_predefined() {
        let mut w = World::default();
        for preset_type in [0, 1, 3] {
            let c = with_preset(&mut w, preset_type, false, 0, &[5, 6]);
            assert_eq!(preset_id(&mut w, c), [I(0)], "type {preset_type}");
        }
    }

    /// Dirty (+0xE4) set: 0 even with PresetType 2 (0x007ADAD1 TEST AL,AL / JNZ).
    #[test]
    fn get_tactic_preset_id_0x00651650_is_0_while_dirty() {
        let mut w = World::default();
        let c = with_preset(&mut w, 2, true, 0, &[5, 6]);
        assert_eq!(preset_id(&mut w, c), [I(0)]);
    }

    /// PresetIndex at or past the list's length (0x007ADB0F CMP / JGE): 0, an empty list too.
    #[test]
    fn get_tactic_preset_id_0x00651650_is_0_for_an_index_past_the_list() {
        let mut w = World::default();
        let c = with_preset(&mut w, 2, false, 2, &[5, 6]);
        assert_eq!(preset_id(&mut w, c), [I(0)]);
        let c = with_preset(&mut w, 2, false, 0, &[]);
        assert_eq!(preset_id(&mut w, c), [I(0)]);
    }

    /// A creature outside the pool has no tactics object (PartyTactics::Of 0x007AD0D0 null; 0x00651681 JZ): 0, whatever
    /// its fields hold.
    #[test]
    fn get_tactic_preset_id_0x00651650_is_0_outside_the_pool() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let data = &mut w.get_mut(c).unwrap().creature;
        data.tactic_preset_type = 2;
        data.tactic_dirty = false;
        data.tactic_preset_index = 0;
        data.tactic_presets = vec![5];
        assert_eq!(preset_id(&mut w, c), [I(0)]);
    }

    /// Not a creature (GetCreatureById 0x005D58C0 null inside PartyTactics::Of), or no object: 0.
    #[test]
    fn get_tactic_preset_id_0x00651650_is_0_for_no_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert_eq!(preset_id(&mut w, p), [I(0)]);
        let c = follower(&mut w);
        assert_eq!(call(&mut w, c, GET_TACTIC_PRESET_ID, &[O(OBJECT_INVALID)]), [I(0)]);
    }

    /// One object popped, one integer pushed (0x0065165F, 0x00651693): the stack holds the answer alone.
    #[test]
    fn get_tactic_preset_id_0x00651650_pops_one_object_and_pushes_one_int() {
        let mut w = World::default();
        let c = with_preset(&mut w, 2, false, 0, &[8]);
        let stack = preset_id(&mut w, c);
        assert_eq!(stack.len(), 1);
        assert!(matches!(stack[0], I(8)));
    }

    /// Scripts by name, for the events SetTacticPresetID delivers at once.
    #[derive(Default)]
    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    fn text(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// `SetLocalInt(object, name, <value>)`, the value left on the stack by `value`.
    fn keep_int(object: u32, name: &str, value: Vec<Op>) -> Vec<Op> {
        let mut ops = value;
        ops.extend([
            Op::Const(text(name)),
            Op::Const(O(object)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]);
        ops
    }

    /// `SetLocalObject(object, name, <value>)`.
    fn keep_object(object: u32, name: &str, value: Vec<Op>) -> Vec<Op> {
        let mut ops = value;
        ops.extend([
            Op::Const(text(name)),
            Op::Const(O(object)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
        ]);
        ops
    }

    /// A function of the current event: `command(GetCurrentEvent(), index)`, or `command(GetCurrentEvent())`.
    fn of_event(command: u16, index: Option<i32>) -> Vec<Op> {
        let mut ops = Vec::new();
        if let Some(i) = index {
            ops.push(Op::Const(I(i)));
        }
        ops.push(Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        });
        ops.push(Op::Action {
            command,
            args: 1 + u8::from(index.is_some()),
        });
        ops
    }

    /// The creature's event script: what LOAD_TACTICS_PRESET carries, and the preset and row 1's command as it runs.
    fn recorder(c: u32) -> Vec<Op> {
        let mut ops = keep_int(c, "ran", vec![Op::Const(I(1))]);
        ops.extend(keep_int(c, "type", of_event(GET_EVENT_TYPE, None)));
        ops.extend(keep_int(c, "int0", of_event(GET_EVENT_INTEGER, Some(0))));
        ops.extend(keep_object(c, "object0", of_event(GET_EVENT_OBJECT, Some(0))));
        ops.extend(keep_object(c, "creator", of_event(GET_EVENT_CREATOR, None)));
        ops.extend(keep_int(
            c,
            "preset_during",
            vec![
                Op::Const(O(c)),
                Op::Action {
                    command: GET_TACTIC_PRESET_ID,
                    args: 1,
                },
            ],
        ));
        ops.extend(keep_int(
            c,
            "command_during",
            vec![
                Op::Const(I(1)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_TACTIC_COMMAND,
                    args: 2,
                },
            ],
        ));
        ops.push(Op::Retn);
        ops
    }

    /// Runs SetTacticPresetID(c, preset) as c's script, c's own script the recorder; answers what was left on the stack.
    fn set_preset(w: &mut World, c: u32, preset: i32) -> Vec<Value> {
        preset_command(w, c, SET_TACTIC_PRESET_ID, preset)
    }

    /// Runs AddTacticPresetID(c, preset) as c's script, c's own script the recorder; answers what was left on the stack.
    fn add_preset(w: &mut World, c: u32, preset: i32) -> Vec<Value> {
        preset_command(w, c, ADD_TACTIC_PRESET_ID, preset)
    }

    /// Runs `command(c, preset)` as c's script, c's own script the recorder; answers what was left on the stack.
    fn preset_command(w: &mut World, c: u32, command: u16, preset: i32) -> Vec<Value> {
        w.get_mut(c).unwrap().script = "rec".into();
        let mut scripts = Table::default();
        scripts
            .0
            .insert("rec".into(), Arc::new(Script::assemble("rec", recorder(c))));
        let ops = vec![
            Op::Const(I(preset)),
            Op::Const(O(c)),
            Op::Action { command, args: 2 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("caller", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    fn local(w: &World, o: u32, name: &str) -> i32 {
        w.get(o).unwrap().locals.ints.get(name).copied().unwrap_or(0)
    }

    fn local_object(w: &World, o: u32, name: &str) -> Option<u32> {
        w.get(o).unwrap().locals.objects.get(name).copied()
    }

    /// A row SetTacticEntry or the screen filled, its objects set.
    fn filled_row() -> Tactic {
        Tactic {
            enabled: false,
            target_type: 2,
            condition: 3,
            command: 4,
            param: 5,
            target_object: Some(40),
            condition_object: Some(41),
            ..Tactic::default()
        }
    }

    /// A follower on custom preset 0 (PresetType 1) with the presets [4, 7] added and two filled rows.
    fn on_custom(w: &mut World) -> u32 {
        let c = follower(w);
        assert!(restore_tactics(
            w,
            c,
            TacticsData {
                enabled: true,
                preset_type: 1,
                preset_index: 0,
                entries: vec![filled_row(), filled_row()],
                presets: vec![4, 7],
                ..TacticsData::default()
            }
        ));
        c
    }

    /// The search of PresetIdList (0x007ADB80-0x007ADBC5) ends at its length to 0x007ADCD6: an id not added changes
    /// nothing, no row, no event, no preset.
    #[test]
    fn set_tactic_preset_id_0x006516b0_an_id_not_added_changes_nothing() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        let before = tactics_of(&w, c);
        set_preset(&mut w, c, 9);
        assert_eq!(tactics_of(&w, c), before);
        assert_eq!(local(&w, c, "ran"), 0, "no event");
    }

    /// 0x007ADCAD and 0x007ADCB4: PresetIndex is the id's position in the list, PresetType 2; GetTacticPresetID answers it.
    #[test]
    fn set_tactic_preset_id_0x006516b0_makes_the_preset_its_own() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        set_preset(&mut w, c, 7);
        let t = tactics_of(&w, c).unwrap();
        assert_eq!((t.preset_type, t.preset_index), (2, 1));
        assert_eq!(preset_id(&mut w, c), [I(7)]);
        set_preset(&mut w, c, 4);
        assert_eq!(tactics_of(&w, c).unwrap().preset_index, 0);
        assert_eq!(preset_id(&mut w, c), [I(4)]);
    }

    /// The ids AddTacticPresetID adds are those SetTacticPresetID takes, by their order of adding.
    #[test]
    fn set_tactic_preset_id_0x006516b0_takes_an_id_add_tactic_preset_id_added() {
        let mut w = World::default();
        let c = follower(&mut w);
        set_preset(&mut w, c, 6);
        assert_eq!(tactics_of(&w, c).unwrap().preset_type, 1, "not added yet");
        for p in [3, 6] {
            call(&mut w, c, ADD_TACTIC_PRESET_ID, &[O(c), I(p)]);
        }
        set_preset(&mut w, c, 6);
        let t = tactics_of(&w, c).unwrap();
        assert_eq!((t.preset_type, t.preset_index), (2, 1));
    }

    /// PartyTacticEntry::Reset (0x007ABEC0) on every live row (0x007ADBF0-0x007ADC22): on, target, condition, command
    /// and param 0; the per-follower objects kept.
    #[test]
    fn set_tactic_preset_id_0x006516b0_resets_every_row() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        set_preset(&mut w, c, 4);
        let mut reset = filled_row();
        reset.reset();
        assert!(reset.enabled);
        assert_eq!((reset.target_object, reset.condition_object), (Some(40), Some(41)));
        assert_eq!(tactics_of(&w, c).unwrap().entries, vec![reset.clone(), reset]);
    }

    /// 0x007ADC4B-0x007ADC8F: EVENT_TYPE_LOAD_TACTICS_PRESET, created by the creature, object 0 the creature and int 0
    /// the id, delivered at once (AIMaster::DeliverNow) to the creature's script.
    #[test]
    fn set_tactic_preset_id_0x006516b0_delivers_load_tactics_preset_at_once() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        set_preset(&mut w, c, 7);
        assert_eq!(local(&w, c, "ran"), 1);
        assert_eq!(local(&w, c, "type"), LOAD_TACTICS_PRESET);
        assert_eq!(local(&w, c, "int0"), 7);
        assert_eq!(local_object(&w, c, "object0"), Some(c));
        assert_eq!(local_object(&w, c, "creator"), Some(c));
    }

    /// The event (0x007ADC8F) runs after the rows' reset and before the preset's writes (0x007ADCAD, 0x007ADCB4): its
    /// script sees the rows reset and the old preset.
    #[test]
    fn set_tactic_preset_id_0x006516b0_the_event_sees_rows_reset_and_the_old_preset() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        set_preset(&mut w, c, 4);
        set_preset(&mut w, c, 7);
        assert_eq!(local(&w, c, "preset_during"), 4, "PresetType 2 and index 0 still");
        assert_eq!(local(&w, c, "command_during"), 0, "row 1 already reset");
        assert_eq!(preset_id(&mut w, c), [I(7)]);
    }

    /// No write to Dirty (+0xE4) in 0x007ADB40: a dirty creature stays dirty, and GetTacticPresetID answers 0.
    #[test]
    fn set_tactic_preset_id_0x006516b0_leaves_dirty_as_it_was() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        w.get_mut(c).unwrap().creature.tactic_dirty = true;
        set_preset(&mut w, c, 7);
        let t = tactics_of(&w, c).unwrap();
        assert!(t.dirty);
        assert_eq!(t.preset_type, 2);
        assert_eq!(preset_id(&mut w, c), [I(0)]);
    }

    /// The search breaks at the first equal id (0x007ADBBD JZ): a list holding the id twice, as a save may, takes the
    /// first position.
    #[test]
    fn set_tactic_preset_id_0x007adb40_takes_the_first_of_an_id_listed_twice() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: true,
                preset_type: 1,
                preset_index: 2,
                entries: vec![filled_row()],
                presets: vec![3, 7, 7],
                ..TacticsData::default()
            }
        ));
        set_preset(&mut w, c, 7);
        let t = tactics_of(&w, c).unwrap();
        assert_eq!((t.preset_type, t.preset_index), (2, 1));
        assert_eq!(preset_id(&mut w, c), [I(7)]);
    }

    /// PartyTacticEntry::Reset (0x007ABEC0, called at 0x007ADC11) of a Use Item row: CommandItem -1 and the item's tag and
    /// resref emptied, the objects kept.
    #[test]
    fn set_tactic_preset_id_0x007adb40_reset_clears_a_rows_item() {
        let mut w = World::default();
        let c = follower(&mut w);
        let row = Tactic {
            command: TACTIC_USE_ITEM,
            command_item: 55,
            item_tag: "potion".into(),
            item_resref: "potion.uti".into(),
            ..filled_row()
        };
        assert!(restore_tactics(
            &mut w,
            c,
            TacticsData {
                enabled: true,
                preset_type: 1,
                entries: vec![row],
                presets: vec![4],
                ..TacticsData::default()
            }
        ));
        set_preset(&mut w, c, 4);
        let e = &tactics_of(&w, c).unwrap().entries[0];
        assert!(e.enabled);
        assert_eq!((e.target_type, e.condition, e.command, e.param), (0, 0, 0, 0));
        assert_eq!(e.command_item, OBJECT_INVALID);
        assert!(e.item_tag.is_empty() && e.item_resref.is_empty());
        assert_eq!((e.target_object, e.condition_object), (Some(40), Some(41)));
    }

    /// PartyTactics::Of (0x007AD0D0) null (0x006516F3 JZ): outside the pool, not a creature, or no object, nothing.
    #[test]
    fn set_tactic_preset_id_0x006516b0_does_nothing_without_a_tactics_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let data = &mut w.get_mut(c).unwrap().creature;
        data.tactic_presets = vec![7];
        data.tactic_preset_type = 1;
        set_preset(&mut w, c, 7);
        assert_eq!(local(&w, c, "ran"), 0, "no event");
        assert_eq!(w.get(c).unwrap().creature.tactic_preset_type, 1);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(set_preset(&mut w, p, 7).is_empty());
        assert_eq!(local(&w, p, "ran"), 0);
        assert!(call(&mut w, c, SET_TACTIC_PRESET_ID, &[O(OBJECT_INVALID), I(7)]).is_empty());
        assert_eq!(w.get(c).unwrap().creature.tactic_preset_type, 1);
    }

    /// The object then the integer popped (0x006516BD, 0x006516DC), nothing pushed (0x00651701).
    #[test]
    fn set_tactic_preset_id_0x006516b0_pops_two_and_pushes_nothing() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        assert!(set_preset(&mut w, c, 7).is_empty());
        assert!(set_preset(&mut w, c, 9).is_empty());
    }

    fn presets(w: &World, c: u32) -> Vec<i32> {
        tactics_of(w, c).unwrap().presets
    }

    /// IndexOf -1 (0x007AF535), then push_back (0x005E3880): a new id goes at the end, after those already there.
    #[test]
    fn add_tactic_preset_id_0x00651710_appends_a_new_id() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(presets(&w, c).is_empty());
        for p in [5, 2, 9] {
            add_preset(&mut w, c, p);
        }
        assert_eq!(presets(&w, c), [5, 2, 9]);
    }

    /// 0x007AF538 JNZ: an id the list holds is not pushed again, wherever it stands.
    #[test]
    fn add_tactic_preset_id_0x00651710_adds_an_id_once() {
        let mut w = World::default();
        let c = follower(&mut w);
        for p in [5, 2, 5, 2, 9, 5] {
            add_preset(&mut w, c, p);
        }
        assert_eq!(presets(&w, c), [5, 2, 9]);
    }

    /// The IndexOf (0x007AF530) is the only test: 0 and a negative id are ids too.
    #[test]
    fn add_tactic_preset_id_0x00651710_takes_any_integer() {
        let mut w = World::default();
        let c = follower(&mut w);
        for p in [0, -3, i32::MAX] {
            add_preset(&mut w, c, p);
        }
        assert_eq!(presets(&w, c), [0, -3, i32::MAX]);
    }

    /// 0x007AF4E0 writes only the +0x88 vector: rows, PresetType, PresetIndex and Dirty kept, no event.
    #[test]
    fn add_tactic_preset_id_0x00651710_changes_nothing_else() {
        let mut w = World::default();
        let c = on_custom(&mut w);
        w.get_mut(c).unwrap().creature.tactic_dirty = true;
        let before = tactics_of(&w, c).unwrap();
        add_preset(&mut w, c, 11);
        let after = tactics_of(&w, c).unwrap();
        assert_eq!(after.presets, [4, 7, 11]);
        assert_eq!(
            TacticsData {
                presets: before.presets.clone(),
                ..after
            },
            before
        );
        assert_eq!(local(&w, c, "ran"), 0, "no event");
    }

    /// The added id is what SetTacticPresetID then accepts, and GetTacticPresetID answers.
    #[test]
    fn add_tactic_preset_id_0x00651710_makes_the_id_settable() {
        let mut w = World::default();
        let c = follower(&mut w);
        set_preset(&mut w, c, 6);
        assert_eq!(preset_id(&mut w, c), [I(0)], "not added: refused");
        add_preset(&mut w, c, 6);
        set_preset(&mut w, c, 6);
        assert_eq!(preset_id(&mut w, c), [I(6)]);
    }

    /// PartyTactics::Of (0x007AD0D0) null (0x00651753 JZ): outside the pool, not a creature, or no object, nothing.
    #[test]
    fn add_tactic_preset_id_0x00651710_does_nothing_without_a_tactics_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        add_preset(&mut w, c, 7);
        assert!(w.get(c).unwrap().creature.tactic_presets.is_empty());
        assert_eq!(tactics_of(&w, c), None);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        add_preset(&mut w, p, 7);
        assert!(w.get(p).unwrap().creature.tactic_presets.is_empty());
        let f = follower(&mut w);
        assert!(call(&mut w, f, ADD_TACTIC_PRESET_ID, &[O(OBJECT_INVALID), I(7)]).is_empty());
        assert!(presets(&w, f).is_empty());
    }

    /// The object then the integer popped (0x0065171D, 0x0065173C), nothing pushed (0x00651761), added or not.
    #[test]
    fn add_tactic_preset_id_0x00651710_pops_two_and_pushes_nothing() {
        let mut w = World::default();
        let c = follower(&mut w);
        assert!(add_preset(&mut w, c, 7).is_empty());
        assert!(add_preset(&mut w, c, 7).is_empty());
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;

    /// A row with no object is saved with 0, as the original's rows are; 0xFFFFFFFF reads as none too.
    #[test]
    fn a_saved_rows_object_is_none_for_0_and_for_minus_1() {
        assert_eq!(Tactic::object_from_saved(SAVED_NO_OBJECT), None);
        assert_eq!(Tactic::object_from_saved(u32::MAX), None);
        assert_eq!(Tactic::object_from_saved(12), Some(12));
        assert_eq!(Tactic::saved_object(None), 0);
        assert_eq!(Tactic::saved_object(Some(12)), 12);
    }
}
