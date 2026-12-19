//! What a tactics row may hold: the targets, base conditions, conditions, commands, abilities, modes and items a party
//! member is offered, and whether a command is valid for a row.
//!
//! These are the exe's static rules of `PartyTactics`, written once: the tactics screen's seven questions answer from
//! them (`GuiFSCommand::ListTactic*` 0x00714770 to 0x00714FD0), the script command `SetTacticEntry` (0x006615F0) and
//! the screen's `ValidateAction` (0x007B0170) both check a row's command with [`Offers::command_valid`].
//!
//! Every rule reads the tactics tables by column, each row by its place in the table: 137 the conditions, 139 the base
//! conditions, 140 the target types, 141 the commands, and `ABI_base` for the abilities. A row whose cells do not all
//! read is passed over; a missing table offers nothing. In order of dependence:
//! 1. [`Offers::items`]: the party's items whose ability fits the target;
//! 2. [`Offers::abilities`] and [`Offers::modal_abilities`]: the creature's own abilities shown in tactics;
//! 3. [`Offers::commands`]: the commands for the target's type, each needing what it uses (an ability, an item, a
//!    mode);
//! 4. [`Offers::targets`]: the target types for which some command is offered, one per follower for "Follower";
//! 5. [`Offers::conditions`] and [`Offers::base_conditions`]: what may be tested of the target;
//! 6. [`Offers::command_valid`]: a command offered, or an ability or item the row names that is offered.

use std::collections::HashSet;

use super::row::{NamedFollower, USE_ABILITY, USE_ITEM};
use crate::game::abilities::held::AbilityType;
use crate::tables::{abi_base, commandtypes, tacticsbaseconditions, tacticsconditions, tacticstargettypes};
use crate::world::World;
use crate::world::game::Data;

/// The target types the item and ability rules map to an ability's target bits (`TargetTypeToAbilityTargetBit`
/// 0x007AC000): Self (140 row 1) to bit 1, Enemy (row 3) to bit 4, any other to bit 2.
const TARGET_SELF: i32 = 1;
const TARGET_ENEMY: i32 = 3;
/// The Hero target type (140 row 5), which the hero is not offered (0x007B0C04 to 0x007B0C11).
const TARGET_HERO: i32 = 5;

/// What a command needs, by its table 141 `UseType` (0x007AFFEE).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandUse {
    /// 0: nothing; always offered.
    Nothing,
    /// 4: an ability to use.
    Ability,
    /// 4 with UseItem set.
    Item,
    /// 2: a mode to switch.
    Mode,
}

impl CommandUse {
    fn of(use_type: i32) -> Option<Self> {
        match use_type {
            0 => Some(Self::Nothing),
            4 => Some(Self::Ability),
            2 => Some(Self::Mode),
            _ => None,
        }
    }

    fn with_item(self, use_item: i32) -> Self {
        if self == Self::Ability && use_item != 0 {
            Self::Item
        } else {
            self
        }
    }
}

/// An ability's `UseType` of 4, shown as an ability to use, and of 2, a mode (0x007AEEAF, 0x007AEF50).
const ABILITY_USED: i32 = 4;
const ABILITY_MODE: i32 = 2;

/// Maps a table 140 target type row to its ability `TargetType` bit (`TargetTypeToAbilityTargetBit` 0x007AC000).
fn target_bit(target: i32) -> i32 {
    match target {
        TARGET_SELF => 1,
        TARGET_ENEMY => 4,
        _ => 2,
    }
}

/// The rules over a world and its tables.
pub struct Offers<'a> {
    world: &'a World,
    data: &'a dyn Data,
}

impl<'a> Offers<'a> {
    pub fn new(world: &'a World, data: &'a dyn Data) -> Self {
        Offers { world, data }
    }

    /// A target type's 140 `Type` bits, none where the cell is missing or 0 (0x007AFED0).
    fn target_bits(&self, target: i32) -> Option<i32> {
        let bits = tacticstargettypes::type_(self.data, target);
        (bits != 0).then_some(bits)
    }

    /// The pool members a per-follower row is made for: the party's pool (+0x244) but the hero (`GetHero` 0x0062F390).
    fn followers(&self) -> impl Iterator<Item = u32> + '_ {
        self.world
            .party_state()
            .membership
            .pool()
            .iter()
            .copied()
            .filter(|&m| !self.world.is_hero(m))
    }

    /// The creature's talents, spells and skills (the stats' ability vectors 1, 2 and 3, `GetAbilityVector`
    /// 0x007199D0), each in the order it was given.
    fn creature_abilities(&self, creature: u32) -> impl Iterator<Item = i32> + '_ {
        self.world.abilities(creature).into_iter().flat_map(|abilities| {
            AbilityType::NOT_ITEMS
                .into_iter()
                .flat_map(|kind| abilities.of_type(kind).iter().copied())
        })
    }

    /// `PartyTactics::ListItems` (0x007AF6C0): the party inventory's items, in its order, whose ability (none passes
    /// the item over) is shown in tactics and has the target's bit in its `TargetType`. The answer is the items' object
    /// ids.
    pub fn items(&self, target: i32) -> Vec<u32> {
        self.item_ids(target).collect()
    }

    fn item_fits_target(&self, item_id: u32, bit: i32) -> bool {
        let ability = self.world.item(item_id).map_or(0, |d| d.ability);
        ability != 0
            && abi_base::target_type(self.data, ability).is_some_and(|targets| targets & bit != 0)
            && abi_base::show_in_tactics(self.data, ability) != 0
    }

    fn item_ids(&self, target: i32) -> impl Iterator<Item = u32> + '_ {
        let available = abi_base::present(self.data);
        let bit = target_bit(target);
        available
            .then(|| self.world.backpack(self.world.party()))
            .into_iter()
            .flatten()
            .copied()
            .filter(move |&i| self.item_fits_target(i, bit))
    }

    /// `PartyTactics::ListAbilities` (0x007AED50): the creature's abilities to use (`UseType` 4) that are shown in
    /// tactics; under a base condition whose `FilterAOE` is set, only those with an `AOE_Type`. The ability's own
    /// target type is read and never compared with the row's: the exe tests the target's bit against 7 (0x007AEEBD),
    /// which every target passes, so the target is not an argument here.
    pub fn abilities(&self, creature: u32, base: i32) -> Vec<i32> {
        self.ability_ids(creature, base).collect()
    }

    fn ability_offered(&self, ability: i32, filter_aoe: bool) -> bool {
        abi_base::use_type(self.data, ability) == Some(ABILITY_USED)
            && abi_base::show_in_tactics(self.data, ability) != 0
            && abi_base::aoe_type(self.data, ability).is_some_and(|aoe| !filter_aoe || aoe != 0)
            && abi_base::target_type(self.data, ability).is_some()
    }

    fn ability_ids(&self, creature: u32, base: i32) -> impl Iterator<Item = i32> + '_ {
        let available = abi_base::present(self.data) && tacticsbaseconditions::present(self.data);
        let filter_aoe = available && base != 0 && tacticsbaseconditions::filter_aoe(self.data, base) != 0;
        available
            .then(|| self.creature_abilities(creature))
            .into_iter()
            .flatten()
            .filter(move |&a| self.ability_offered(a, filter_aoe))
    }

    /// `PartyTactics::ListModalAbilities` (0x007AEF50): the creature's modes (`UseType` 2) shown in tactics.
    pub fn modal_abilities(&self, creature: u32) -> Vec<i32> {
        self.modal_ability_ids(creature).collect()
    }

    fn modal_ability_ids(&self, creature: u32) -> impl Iterator<Item = i32> + '_ {
        abi_base::present(self.data)
            .then(|| self.creature_abilities(creature))
            .into_iter()
            .flatten()
            .filter(|&a| {
                abi_base::use_type(self.data, a) == Some(ABILITY_MODE) && abi_base::show_in_tactics(self.data, a) != 0
            })
    }

    /// `PartyTactics::ListCommands` (0x007AFE80): each command of table 141, in its order, that the follower AI may use
    /// (`FollowerAI`), that is valid for the target's type (`ValidForTarget` shares a bit with 140 `Type`), and whose
    /// use is there to be made ([`CommandUse`]): an ability ([`Self::abilities`] under the base) or, with `UseItem`, an
    /// item ([`Self::items`]); a mode ([`Self::modal_abilities`]).
    pub fn commands(&self, creature: u32, target: i32, base: i32) -> Vec<i32> {
        let Some(bits) = self.target_bits(target).filter(|_| commandtypes::present(self.data)) else {
            return Vec::new();
        };
        let (mut items, mut abilities, mut modes) = (None, None, None);
        commandtypes::ids(self.data)
            .into_iter()
            .flatten()
            .filter_map(|command| {
                let (_, usage) = self.command_row(command, bits)?;
                let cached = match usage {
                    CommandUse::Nothing => return Some(command),
                    CommandUse::Ability => &mut abilities,
                    CommandUse::Item => &mut items,
                    CommandUse::Mode => &mut modes,
                };
                cached
                    .get_or_insert_with(|| self.command_available(usage, creature, target, base))
                    .then_some(command)
            })
            .collect()
    }

    fn command_row(&self, command: i32, bits: i32) -> Option<(i32, CommandUse)> {
        if commandtypes::follower_ai(self.data, command) == 0 {
            return None;
        }
        let valid_for = commandtypes::valid_for_target(self.data, command) & bits;
        if valid_for == 0 {
            return None;
        }
        let usage = CommandUse::of(commandtypes::use_type(self.data, command)?)?;
        Some((valid_for, usage.with_item(commandtypes::use_item(self.data, command)?)))
    }

    fn command_available(&self, usage: CommandUse, creature: u32, target: i32, base: i32) -> bool {
        match usage {
            CommandUse::Nothing => true,
            CommandUse::Ability => self.ability_ids(creature, base).next().is_some(),
            CommandUse::Item => self.item_ids(target).next().is_some(),
            CommandUse::Mode => self.modal_ability_ids(creature).next().is_some(),
        }
    }

    /// Scans table 141 once to collect target-type bitmasks covered by non-item commands and by item commands.
    fn command_target_bits(&self, creature: u32) -> (i32, i32) {
        let mut non_item_bits = 0;
        let mut item_bits = 0;
        let mut has_ability = None;
        let mut has_mode = None;
        for command in commandtypes::ids(self.data).into_iter().flatten() {
            let Some((valid_for, usage)) = self.command_row(command, !0) else {
                continue;
            };
            let available = match usage {
                CommandUse::Item => {
                    item_bits |= valid_for;
                    continue;
                }
                _ if valid_for & !non_item_bits == 0 => continue,
                CommandUse::Nothing => true,
                CommandUse::Ability => {
                    *has_ability.get_or_insert_with(|| self.ability_ids(creature, 0).next().is_some())
                }
                CommandUse::Mode => *has_mode.get_or_insert_with(|| self.modal_ability_ids(creature).next().is_some()),
            };
            if available {
                non_item_bits |= valid_for;
            }
        }
        (non_item_bits, item_bits)
    }

    /// `PartyTactics::ListTargets` (0x007B0A80): each target type of table 140 the follower AI may use and for which
    /// some command is offered (with no base condition), beside the follower it names. A plain one names none (the -1
    /// the movie writes back, [`NamedFollower::NoFollower`]); the hero is not offered "Hero". The per-follower one
    /// (`GeneratePerFollower`, "Follower") comes once for each follower but the creature itself, naming it. A row
    /// either of whose two cells gives no value is passed over (`hasActive & hasPerMember`, the two reads at the loop's
    /// head).
    pub fn targets(&self, creature: u32) -> Vec<(i32, NamedFollower)> {
        if !commandtypes::present(self.data) {
            return Vec::new();
        }
        let (non_item_bits, item_bits) = self.command_target_bits(creature);
        if non_item_bits == 0 && item_bits == 0 {
            return Vec::new();
        }
        let is_hero = self.world.is_hero(creature);
        // Cached per TargetTypeToAbilityTargetBit bucket: 0 => Self (1), 1 => Other (2), 2 => Enemy (4).
        let mut item_for_bit = [None; 3];
        let mut has_command = |target: i32| {
            let Some(bits) = self.target_bits(target) else {
                return false;
            };
            if bits & non_item_bits != 0 {
                return true;
            }
            if bits & item_bits == 0 {
                return false;
            }
            let slot = target_bit(target).trailing_zeros() as usize;
            *item_for_bit[slot].get_or_insert_with(|| self.item_ids(target).next().is_some())
        };
        let mut offered = Vec::new();
        for target in tacticstargettypes::ids(self.data).into_iter().flatten() {
            if !self.follower_ai(TacticsTable::TargetTypes, target) {
                continue;
            }
            let Some(per_follower) = tacticstargettypes::generate_per_follower(self.data, target) else {
                continue;
            };
            if per_follower {
                let mut members = self.followers().filter(|&m| m != creature).peekable();
                if members.peek().is_some() && has_command(target) {
                    offered.extend(members.map(|member| (target, NamedFollower::Follower(member))));
                }
            } else {
                let hero_asking_for_hero = is_hero && target == TARGET_HERO;
                if !hero_asking_for_hero && has_command(target) {
                    offered.push((target, NamedFollower::NoFollower));
                }
            }
        }
        offered
    }

    /// `PartyTactics::ListConditions` (0x007AEB50): each condition of table 137 under the base that the follower AI may
    /// use, on a Self row only those marked `ShowOnSelf`, beside the follower it names: none for a plain one, each
    /// follower in turn for a per-follower one (`GeneratePerFollower`).
    pub fn conditions(&self, base: i32, target: i32) -> Vec<(i32, NamedFollower)> {
        let mut offered = Vec::new();
        for (condition, per_follower) in self.condition_rows(base, target) {
            if per_follower {
                offered.extend(self.followers().map(|m| (condition, NamedFollower::Follower(m))));
            } else {
                offered.push((condition, NamedFollower::NoFollower));
            }
        }
        offered
    }

    fn condition_rows(&self, base: i32, target: i32) -> impl Iterator<Item = (i32, bool)> + '_ {
        tacticsconditions::ids(self.data)
            .into_iter()
            .flatten()
            .filter_map(move |condition| {
                if tacticsconditions::condition_base(self.data, condition) != Some(base) {
                    return None;
                }
                if tacticsconditions::follower_ai(self.data, condition) == 0 {
                    return None;
                }
                let show_on_self = tacticsconditions::show_on_self(self.data, condition)?;
                if target == TARGET_SELF && !show_on_self {
                    return None;
                }
                let per_follower = tacticsconditions::generate_per_follower(self.data, condition)?;
                Some((condition, per_follower))
            })
    }

    fn condition_matches_target(&self, condition: i32, target: i32, has_follower: bool) -> bool {
        let Some(per_follower) = tacticsconditions::generate_per_follower(self.data, condition) else {
            return false;
        };
        if per_follower && !has_follower {
            return false;
        }
        let Some(show_on_self) = tacticsconditions::show_on_self(self.data, condition) else {
            return false;
        };
        target != TARGET_SELF || show_on_self
    }

    /// `PartyTactics::ListBaseConditions` (0x007AF570): each base condition of table 139 the follower AI may use, valid
    /// for the target's type, with at least one condition offered under it.
    pub fn base_conditions(&self, target: i32) -> Vec<i32> {
        let Some(bits) = self
            .target_bits(target)
            .filter(|_| tacticsbaseconditions::present(self.data))
        else {
            return Vec::new();
        };
        let mut candidates: Vec<i32> = tacticsbaseconditions::ids(self.data)
            .into_iter()
            .flatten()
            .filter(|&base| {
                self.follower_ai(TacticsTable::BaseConditions, base)
                    && tacticsbaseconditions::valid_for_target(self.data, base) & bits != 0
            })
            .collect();
        if candidates.is_empty() || !tacticsconditions::present(self.data) {
            return Vec::new();
        }
        let has_follower = self.followers().next().is_some();
        let mut remaining: HashSet<i32> = candidates.iter().copied().collect();
        for condition in tacticsconditions::ids(self.data).into_iter().flatten() {
            if tacticsconditions::follower_ai(self.data, condition) == 0 {
                continue;
            }
            let Some(its_base) = tacticsconditions::condition_base(self.data, condition) else {
                continue;
            };
            if !remaining.contains(&its_base) {
                continue;
            }
            if self.condition_matches_target(condition, target, has_follower) {
                remaining.remove(&its_base);
                if remaining.is_empty() {
                    break;
                }
            }
        }
        candidates.retain(|b| !remaining.contains(b));
        candidates
    }

    fn is_ability_offered(&self, creature: u32, base: i32, ability: i32) -> bool {
        if !abi_base::present(self.data) || !tacticsbaseconditions::present(self.data) {
            return false;
        }
        if !self.creature_abilities(creature).any(|a| a == ability) {
            return false;
        }
        let filter_aoe = base != 0 && tacticsbaseconditions::filter_aoe(self.data, base) != 0;
        self.ability_offered(ability, filter_aoe)
    }

    fn is_item_offered(&self, target: i32, item_id: u32) -> bool {
        if !abi_base::present(self.data) {
            return false;
        }
        if !self.world.backpack(self.world.party()).contains(&item_id) {
            return false;
        }
        self.item_fits_target(item_id, target_bit(target))
    }

    /// `PartyTactics::IsCommandValid` (0x007B0040): the command is one [`Self::commands`] offers, whatever its
    /// parameter; or, not offered, Use Ability with the parameter among the abilities offered, or Use Item with an item
    /// given and the parameter among the items offered (the exe compares the parameter, an ability id, with the items'
    /// object ids).
    pub fn command_valid(
        &self,
        creature: u32,
        target: i32,
        base: i32,
        command: i32,
        param: i32,
        item: Option<u32>,
    ) -> bool {
        if let Some(bits) = self.target_bits(target).filter(|_| commandtypes::present(self.data))
            && let Some((_, usage)) = self.command_row(command, bits)
            && commandtypes::ids(self.data)
                .into_iter()
                .flatten()
                .any(|id| id == command)
            && self.command_available(usage, creature, target, base)
        {
            return true;
        }
        match command {
            USE_ABILITY => self.is_ability_offered(creature, base, param),
            USE_ITEM if item.is_some() => self.is_item_offered(target, param as u32),
            _ => false,
        }
    }

    /// A condition's base (137 `ConditionBase`), 0 where the cell is missing.
    pub fn base_of(&self, condition: i32) -> i32 {
        tacticsconditions::condition_base(self.data, condition).unwrap_or(0)
    }

    /// Whether the follower AI may use a row of a table (`FollowerAI` non-zero; 0 where the cell is missing).
    pub(super) fn follower_ai(&self, table: TacticsTable, row: i32) -> bool {
        match table {
            TacticsTable::Conditions => tacticsconditions::follower_ai(self.data, row) != 0,
            TacticsTable::BaseConditions => tacticsbaseconditions::follower_ai(self.data, row) != 0,
            TacticsTable::TargetTypes => tacticstargettypes::follower_ai(self.data, row) != 0,
            TacticsTable::Commands => commandtypes::follower_ai(self.data, row) != 0,
        }
    }
}

/// The four tables a row's fields are rows of, for [`Offers::follower_ai`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TacticsTable {
    Conditions,
    BaseConditions,
    TargetTypes,
    Commands,
}

#[cfg(test)]
mod tests {
    use super::super::contract_tests::{item_data, party, tables};
    use super::super::row::NamedFollower;
    use super::Offers;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    #[test]
    fn base_conditions_keep_duplicate_rows_in_order_across_the_old_mask_limit() {
        let (w, _, _, _) = party();
        for count in [63, 64, 65] {
            let mut bases = vec![9; count];
            bases[0] = 4;
            bases[1] = 1;
            bases[count - 1] = 4;
            let mut data = tables().int(139, "FollowerAI", 9, 1).int(139, "ValidForTarget", 9, 1);
            data.ids.retain(|(table, _)| *table != 139);
            let data = data.ids(139, &bases);
            assert_eq!(
                Offers::new(&w, &data).base_conditions(1),
                [4, 1, 4],
                "{count} candidates"
            );
        }
    }

    /// `IsCommandValid` (0x007B0040): a command offered is valid whatever its parameter; one not offered is valid only
    /// as Use Ability with an ability offered for its parameter, or as Use Item with an item given and the parameter
    /// among the items offered (an ability id compared with item ids, as the exe compares them).
    #[test]
    fn a_command_is_valid_when_offered_or_by_the_ability_or_item_it_names() {
        let (mut w, _, a, _) = party();
        w.abilities_mut(a)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Talent, 50);
        let party_pack = w.party();
        let item = w.add(ObjectType::Item, "p", "p", party_pack, Vec3::ZERO);
        w.insert_part(item, item_data(party_pack, 60));
        w.holdings_mut(party_pack).unwrap().inventory.push(item);
        let data = tables().int(1, "TargetType", 60, 4).int(1, "ShowInTactics", 60, 1);
        let offers = Offers::new(&w, &data);
        // Target 9 has no row: no command is offered for it, so only the fall-backs can make a command valid.
        // (case, target, base, command, parameter, item given, valid)
        #[rustfmt::skip]
        let cases: &[(&str, i32, i32, i32, i32, Option<u32>, bool)] = &[
            ("attack, offered for an enemy", 3, 1, 2, 999, None, true),
            ("attack, not offered for Self", 1, 1, 2, 0, None, false),
            ("Use Ability offered: any parameter", 1, 1, 4, 999, None, true),
            ("Use Ability not offered, the parameter an ability offered", 9, 1, 4, 50, None, true),
            ("Use Ability not offered, an ability it has not", 9, 1, 4, 51, None, false),
            ("Use Item offered for an enemy (ability 60's bit 4)", 3, 1, 7, 0, None, true),
            ("Use Item not offered, no item given", 9, 1, 7, item as i32, None, false),
            ("Use Item not offered, no item for the target", 9, 1, 7, item as i32, Some(item), false),
            ("a mode with none", 1, 1, 5, 0, None, false),
        ];
        for &(case, target, base, command, param, given, valid) in cases {
            assert_eq!(
                offers.command_valid(a, target, base, command, param, given),
                valid,
                "{case}"
            );
        }
    }

    /// `ListItems` (0x007AF6C0): an item whose ability is 0 is passed over before its row is read; a shown ability with
    /// the target's bit (`TargetTypeToAbilityTargetBit` 0x007AC000: Self 1, Enemy 4, any other 2) lists the item.
    #[test]
    fn the_party_items_offered_are_those_whose_ability_fits_the_target() {
        let (mut w, _, _, _) = party();
        let pack = w.party();
        let item = |w: &mut crate::world::World, ability| {
            let i = w.add(ObjectType::Item, "i", "i", pack, Vec3::ZERO);
            w.insert_part(i, item_data(pack, ability));
            w.holdings_mut(pack).unwrap().inventory.push(i);
            i
        };
        let none = item(&mut w, 0);
        let enemy_only = item(&mut w, 60);
        let data = tables()
            .int(1, "TargetType", 60, 4)
            .int(1, "ShowInTactics", 60, 1)
            .ids(1, &[60]);
        let offers = Offers::new(&w, &data);
        assert_eq!(offers.items(3), [enemy_only]);
        assert_eq!(offers.items(1), Vec::<u32>::new());
        assert_eq!(offers.items(2), Vec::<u32>::new());
        assert!(!offers.items(3).contains(&none));
    }

    /// When the tactics screen lists a follower's targets, the tactics shall offer a target type only where both its
    /// follower-AI cell and its per-follower cell read. [`PartyTactics::ListTargets` 0x007B0A80: `hasActive &
    /// hasPerMember`]
    #[test]
    fn a_target_type_is_offered_only_where_both_its_cells_read() {
        let (w, _, a, _) = party();
        let data = crate::test_support::TableRows::default()
            .int(140, "FollowerAI", 3, 1)
            .int(140, "Type", 3, 4)
            .int(140, "GeneratePerFollower", 3, 0)
            .int(140, "FollowerAI", 8, 1)
            .int(140, "Type", 8, 4)
            .int(141, "FollowerAI", 2, 1)
            .int(141, "ValidForTarget", 2, 4)
            .int(141, "UseType", 2, 0)
            .int(141, "UseItem", 2, 0)
            .ids(140, &[3, 8])
            .ids(141, &[2]);
        let offers = Offers::new(&w, &data);
        assert_eq!(
            offers.commands(a, 8, 0),
            [2],
            "the row without the cell has a command to offer"
        );
        assert_eq!(offers.targets(a), [(3, NamedFollower::NoFollower)]);
    }

    #[test]
    fn nothing_and_mode_still_require_the_use_item_cell() {
        let (mut w, _, a, _) = party();
        w.abilities_mut(a)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Talent, 51);
        let mut data = tables();
        data.ids.retain(|(table, _)| *table != 141);
        for (command, use_type) in [(8, 0), (9, 2)] {
            data = data
                .int(141, "FollowerAI", command, 1)
                .int(141, "ValidForTarget", command, 4)
                .int(141, "UseType", command, use_type);
        }
        let data = data.ids(141, &[8, 9]);
        let offers = Offers::new(&w, &data);
        assert!(offers.commands(a, 3, 0).is_empty());
        assert!(offers.targets(a).is_empty());
        for command in [8, 9] {
            assert!(!offers.command_valid(a, 3, 0, command, 0, None));
        }
        let complete = data.int(141, "UseItem", 8, 0).int(141, "UseItem", 9, 0);
        assert_eq!(Offers::new(&w, &complete).commands(a, 3, 0), [8, 9]);
    }

    /// When the commands for a target are listed, a command whose four cells do not all read shall be passed over, one
    /// whose `UseType` is not 0, 2 or 4 shall never be offered, and a target whose `Type` is 0 shall have none.
    /// [PartyTactics::ListCommands 0x007AFE80]
    #[test]
    fn a_command_needs_every_cell_and_a_known_use() {
        let (w, _, a, _) = party();
        let mut data = tables()
            .int(141, "FollowerAI", 8, 1)
            .int(141, "ValidForTarget", 8, 4)
            .int(141, "FollowerAI", 19, 1)
            .int(141, "ValidForTarget", 19, 4)
            .int(141, "UseType", 19, 3)
            .int(141, "UseItem", 19, 0)
            .int(140, "FollowerAI", 7, 1)
            .int(140, "Type", 7, 0);
        // The command table's rows are these three alone: the first list given for a table is the one read, so the
        // fixture's own is taken out first, else rows 8 and 19 would never be walked.
        data.ids.retain(|(table, _)| *table != 141);
        let mut data = data.ids(141, &[2, 8, 19]);
        let offers = Offers::new(&w, &data);
        assert_eq!(
            offers.commands(a, 3, 0),
            [2],
            "8 lacks UseType and UseItem, 19's use is unknown"
        );
        assert_eq!(offers.commands(a, 7, 0), Vec::<i32>::new());
        assert_eq!(offers.targets(a)[0], (3, NamedFollower::NoFollower));
        // ListTargets and IsCommandValid both use ListCommands (0x007AFE80).
        // An unknown UseType alone cannot make a target or a command available.
        data.ids.retain(|(table, _)| *table != 141);
        let data = data.ids(141, &[19]);
        let offers = Offers::new(&w, &data);
        assert!(offers.commands(a, 3, 0).is_empty());
        assert!(!offers.command_valid(a, 3, 0, 19, 0, None));
        assert!(offers.targets(a).is_empty());
    }

    /// Build a V0.2 `.gda` matching shipped `tacticsconditions.gda`'s packed layout: 1-byte `U8` bool columns at
    /// offsets 12 and 13 of a 16-byte row struct, followed by two `0xFF` alignment padding bytes.
    fn packed_conditions_gda(rows: &[(i32, i32, i32, u8, u8)]) -> paragon_formats::gda::Table {
        use paragon_formats::{gda, gff4};

        let columns: [(&str, u16, u8, u32); 5] = [
            ("ID", gff4::Type::S32 as u16, 1, 0),
            ("FollowerAI", gff4::Type::S32 as u16, 1, 4),
            ("ConditionBase", gff4::Type::S32 as u16, 1, 8),
            ("GeneratePerFollower", gff4::Type::U8 as u16, 3, 12),
            ("ShowOnSelf", gff4::Type::U8 as u16, 3, 13),
        ];
        let n = columns.len();
        let row_size: u32 = 16;
        let fields_at = 28 + 3 * 16;
        let data_at = fields_at + (4 + n) * 12;

        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  G2DAV0.2");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&(data_at as u32).to_le_bytes());
        let put_template = |buf: &mut Vec<u8>, label: &[u8; 4], count: usize, at: usize, size: u32| {
            buf.extend_from_slice(label);
            buf.extend_from_slice(&(count as u32).to_le_bytes());
            buf.extend_from_slice(&(at as u32).to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
        };
        put_template(&mut out, b"gtop", 2, fields_at, 8);
        put_template(&mut out, b"colm", 2, fields_at + 24, 8);
        put_template(&mut out, b"rows", n, fields_at + 48, row_size);

        let put_field = |buf: &mut Vec<u8>, label: u32, kind: u16, flags: u16, offset: u32| {
            buf.extend_from_slice(&label.to_le_bytes());
            buf.extend_from_slice(&(u32::from(kind) | (u32::from(flags) << 16)).to_le_bytes());
            buf.extend_from_slice(&offset.to_le_bytes());
        };
        let list_of = gff4::LIST | gff4::STRUCT;
        put_field(&mut out, 10002, 1, list_of, 0);
        put_field(&mut out, 10003, 2, list_of, 4);
        put_field(&mut out, 10001, gff4::Type::U32 as u16, 0, 0);
        put_field(&mut out, 10999, gff4::Type::U8 as u16, 0, 4);
        for (i, &(_, kind, _, offset)) in columns.iter().enumerate() {
            put_field(&mut out, gda::FIRST_CELL + i as u32, kind, 0, offset);
        }

        let columns_at = 8u32;
        let rows_at = columns_at + 4 + 8 * n as u32;
        out.extend_from_slice(&columns_at.to_le_bytes());
        out.extend_from_slice(&rows_at.to_le_bytes());
        out.extend_from_slice(&(n as u32).to_le_bytes());
        for &(name, _, type_byte, _) in &columns {
            out.extend_from_slice(&gda::hash(name).to_le_bytes());
            out.extend_from_slice(&[type_byte, 0xFF, 0xFF, 0xFF]);
        }
        out.extend_from_slice(&(rows.len() as u32).to_le_bytes());
        for &(id, follower_ai, base, per_follower, show_on_self) in rows {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&follower_ai.to_le_bytes());
            out.extend_from_slice(&base.to_le_bytes());
            out.extend_from_slice(&[per_follower, show_on_self, 0xFF, 0xFF]);
        }
        gda::Table::parse(out).expect("valid packed V0.2 GDA")
    }

    /// `PartyTactics::ListConditions` (0x007AEB50) reads `ShowOnSelf` through `GetBoolByRowId` (1-byte `u8` at a
    /// non-4-byte-aligned struct offset in shipped `tacticsconditions.gda`). Reading 4 bytes via `m2da_int` sweeps in
    /// `0xFF 0xFF` padding and the next row's `ID` (and runs past the buffer on the last row), breaking all Self rows.
    #[test]
    fn show_on_self_reads_single_byte_bool_at_unaligned_gda_offset() {
        use crate::world::game::Data;
        use paragon_formats::gda;

        struct PackedData {
            conditions: gda::Table,
            fallback: crate::test_support::TableRows,
        }

        impl Data for PackedData {
            fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
                if table == 137 {
                    self.conditions.int_by_id(row, gda::hash(column))
                } else {
                    self.fallback.m2da_int(table, column, row, file)
                }
            }

            fn m2da_bool(&self, table: i32, column: &str, row: i32) -> Option<bool> {
                if table == 137 {
                    self.conditions.bool_by_id(row, gda::hash(column))
                } else {
                    self.fallback.m2da_bool(table, column, row)
                }
            }

            fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
                if table == 137 {
                    Some(self.conditions.row_count() as i32)
                } else {
                    self.fallback.m2da_rows(table, file)
                }
            }

            fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
                if table == 137 {
                    usize::try_from(index).ok().and_then(|i| self.conditions.int(i, 0))
                } else {
                    self.fallback.m2da_row_id(table, index, file)
                }
            }
        }

        // Row 1: ShowOnSelf = 1 (eligible on Self); Row 2: ShowOnSelf = 0 (hidden on Self);
        // Row 3: final row with ShowOnSelf = 2 (non-zero byte normalizes to true, and 4-byte read reaches past EOF).
        let gda = packed_conditions_gda(&[(1, 1, 1, 0, 1), (2, 1, 1, 0, 0), (3, 1, 4, 0, 2)]);
        // Confirm the raw 4-byte int read suffers padding + next-row-ID bleed on row 1 and OOB on row 3.
        assert_eq!(gda.int_by_id(1, gda::hash("ShowOnSelf")), Some(0x02FF_FF01));
        assert_eq!(gda.int_by_id(3, gda::hash("ShowOnSelf")), None);

        let (w, _, _, _) = party();
        let data = PackedData {
            conditions: gda,
            fallback: tables(),
        };
        let offers = Offers::new(&w, &data);
        assert_eq!(offers.conditions(1, 1), [(1, NamedFollower::NoFollower)]);
        assert_eq!(
            offers.conditions(1, 3),
            [(1, NamedFollower::NoFollower), (2, NamedFollower::NoFollower)]
        );
        assert_eq!(offers.conditions(4, 1), [(3, NamedFollower::NoFollower)]);
        assert_eq!(offers.base_conditions(1), [1, 4]);
    }
}
