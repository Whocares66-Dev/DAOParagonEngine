//! What a tactics row may hold: the targets, base conditions, conditions, commands, abilities, modes and items a party
//! member is offered, and whether a command is valid for a row.
//!
//! These are the exe's static rules of `PartyTactics`, written once: the tactics screen's seven questions answer from
//! them (`GuiFSCommand::ListTactic*` 0x00714770 to 0x00714FD0), the script command `SetTacticEntry` (0x006615F0) and the
//! screen's `ValidateAction` (0x007B0170) both check a row's command with [`Offers::command_valid`].
//!
//! Every rule reads the tactics tables by column, each row by its place in the table: 137 the conditions, 139 the base
//! conditions, 140 the target types, 141 the commands, and `ABI_base` for the abilities. A row whose cells do not all
//! read is passed over; a missing table offers nothing. In order of dependence:
//! 1. [`Offers::items`]: the party's items whose ability fits the target;
//! 2. [`Offers::abilities`] and [`Offers::modal_abilities`]: the creature's own abilities shown in tactics;
//! 3. [`Offers::commands`]: the commands for the target's type, each needing what it uses (an ability, an item, a mode);
//! 4. [`Offers::targets`]: the target types for which some command is offered, one per follower for "Follower";
//! 5. [`Offers::conditions`] and [`Offers::base_conditions`]: what may be tested of the target;
//! 6. [`Offers::command_valid`]: a command offered, or an ability or item the row names that is offered.

use super::row::{NamedFollower, USE_ABILITY, USE_ITEM};
use crate::world::World;
use crate::world::game::Data;

/// The tables, as the exe hands their numbers to `GdaStore::FindTable` (0x004DF580).
const ABILITIES: i32 = 1;
const CONDITIONS: i32 = 137;
const BASE_CONDITIONS: i32 = 139;
const TARGET_TYPES: i32 = 140;
const COMMANDS: i32 = 141;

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
    /// 4: an ability (or, with `UseItem`, an item) to use.
    Ability,
    /// 2: a mode to switch.
    Mode,
    /// Any other value: never offered.
    Unknown,
}

impl CommandUse {
    fn of(use_type: i32) -> Self {
        match use_type {
            0 => Self::Nothing,
            4 => Self::Ability,
            2 => Self::Mode,
            _ => Self::Unknown,
        }
    }
}

/// An ability's `UseType` of 4, shown as an ability to use, and of 2, a mode (0x007AEEAF, 0x007AEF50).
const ABILITY_USED: i32 = 4;
const ABILITY_MODE: i32 = 2;

/// The rules over a world and its tables.
pub struct Offers<'a> {
    world: &'a World,
    data: &'a dyn Data,
}

impl<'a> Offers<'a> {
    pub fn new(world: &'a World, data: &'a dyn Data) -> Self {
        Offers { world, data }
    }

    /// A cell of a table as an int, none where it does not read.
    fn cell(&self, table: i32, column: &str, row: i32) -> Option<i32> {
        self.data.m2da_int(table, column, row, "")
    }

    fn has_table(&self, table: i32) -> bool {
        self.data.m2da_rows(table, "").is_some()
    }

    /// A table's row ids, in the table's order.
    fn rows(&self, table: i32) -> Vec<i32> {
        let count = self.data.m2da_rows(table, "").unwrap_or(0);
        (0..count).filter_map(|i| self.data.m2da_row_id(table, i, "")).collect()
    }

    /// A target type's 140 `Type` bits, none where it does not read or is 0 (0x007AFED0).
    fn target_bits(&self, target: i32) -> Option<i32> {
        self.cell(TARGET_TYPES, "Type", target).filter(|&t| t != 0)
    }

    /// The pool members a per-follower row is made for: the party's pool (+0x244) but the hero (`GetHero` 0x0062F390).
    fn followers(&self) -> impl Iterator<Item = u32> + '_ {
        crate::game::party::membership::pool(self.world)
            .into_iter()
            .filter(|&m| !self.world.is_hero(m))
    }

    /// The creature's talents, spells and skills (the stats' ability vectors 1, 2 and 3, `GetAbilityVector` 0x007199D0),
    /// each in the order it was given.
    fn creature_abilities(&self, creature: u32) -> Vec<i32> {
        self.world.get(creature).map_or_else(Vec::new, |c| {
            c.abilities
                .talents_spells_skills(|a| self.data.m2da_int(ABILITIES, "AbilityType", a, ""))
        })
    }

    /// `PartyTactics::ListItems` (0x007AF6C0): the party inventory's items, in its order, whose ability (none passes the
    /// item over) is shown in tactics and has the target's bit in its `TargetType`. The answer is the items' object ids.
    pub fn items(&self, target: i32) -> Vec<u32> {
        if !self.has_table(ABILITIES) {
            return Vec::new();
        }
        let bit = match target {
            TARGET_SELF => 1,
            TARGET_ENEMY => 4,
            _ => 2,
        };
        self.world
            .backpack(self.world.party())
            .iter()
            .copied()
            .filter(|&i| {
                let ability = self.world.get(i).and_then(|o| o.item.as_ref()).map_or(0, |d| d.ability);
                ability != 0
                    && matches!(
                        (
                            self.cell(ABILITIES, "TargetType", ability),
                            self.cell(ABILITIES, "ShowInTactics", ability),
                        ),
                        (Some(targets), Some(shown)) if shown != 0 && targets & bit != 0
                    )
            })
            .collect()
    }

    /// `PartyTactics::ListAbilities` (0x007AED50): the creature's abilities to use (`UseType` 4) that are shown in tactics;
    /// under a base condition whose `FilterAOE` is set, only those with an `AOE_Type`. The ability's own target type is
    /// read and never compared with the row's: the exe tests the target's bit against 7 (0x007AEEBD), which every target
    /// passes, so the target is not an argument here.
    pub fn abilities(&self, creature: u32, base: i32) -> Vec<i32> {
        if !self.has_table(ABILITIES) || !self.has_table(BASE_CONDITIONS) {
            return Vec::new();
        }
        let filter_aoe = base != 0 && self.cell(BASE_CONDITIONS, "FilterAOE", base).is_some_and(|f| f != 0);
        self.creature_abilities(creature)
            .into_iter()
            .filter(|&a| {
                let column = |name| self.cell(ABILITIES, name, a);
                match (
                    column("UseType"),
                    column("TargetType"),
                    column("AOE_Type"),
                    column("ShowInTactics"),
                ) {
                    (Some(use_type), Some(_), Some(aoe), Some(shown)) => {
                        use_type == ABILITY_USED && shown != 0 && (!filter_aoe || aoe != 0)
                    }
                    _ => false,
                }
            })
            .collect()
    }

    /// `PartyTactics::ListModalAbilities` (0x007AEF50): the creature's modes (`UseType` 2) shown in tactics.
    pub fn modal_abilities(&self, creature: u32) -> Vec<i32> {
        if !self.has_table(ABILITIES) {
            return Vec::new();
        }
        self.creature_abilities(creature)
            .into_iter()
            .filter(|&a| {
                matches!(
                    (self.cell(ABILITIES, "UseType", a), self.cell(ABILITIES, "ShowInTactics", a)),
                    (Some(ABILITY_MODE), Some(shown)) if shown != 0
                )
            })
            .collect()
    }

    /// `PartyTactics::ListCommands` (0x007AFE80): each command of table 141, in its order, that the follower AI may use
    /// (`FollowerAI`), that is valid for the target's type (`ValidForTarget` shares a bit with 140 `Type`), and whose use
    /// is there to be made ([`CommandUse`]): an ability ([`Self::abilities`] under the base) or, with `UseItem`, an item
    /// ([`Self::items`]); a mode ([`Self::modal_abilities`]).
    pub fn commands(&self, creature: u32, target: i32, base: i32) -> Vec<i32> {
        let Some(bits) = self.target_bits(target).filter(|_| self.has_table(COMMANDS)) else {
            return Vec::new();
        };
        self.rows(COMMANDS)
            .into_iter()
            .filter(|&command| {
                let column = |name| self.cell(COMMANDS, name, command);
                let (Some(follower_ai), Some(valid_for), Some(use_type), Some(use_item)) = (
                    column("FollowerAI"),
                    column("ValidForTarget"),
                    column("UseType"),
                    column("UseItem"),
                ) else {
                    return false;
                };
                follower_ai != 0
                    && valid_for & bits != 0
                    && match CommandUse::of(use_type) {
                        CommandUse::Nothing => true,
                        CommandUse::Ability if use_item != 0 => !self.items(target).is_empty(),
                        CommandUse::Ability => !self.abilities(creature, base).is_empty(),
                        CommandUse::Mode => !self.modal_abilities(creature).is_empty(),
                        CommandUse::Unknown => false,
                    }
            })
            .collect()
    }

    /// `PartyTactics::ListTargets` (0x007B0A80): each target type of table 140 the follower AI may use and for which some
    /// command is offered (with no base condition), beside the follower it names. A plain one names none (the -1 the
    /// movie writes back, [`NamedFollower::NoFollower`]); the hero is not offered "Hero". The per-follower one
    /// (`GeneratePerFollower`, "Follower") comes once for each follower but the creature itself, naming it.
    pub fn targets(&self, creature: u32) -> Vec<(i32, NamedFollower)> {
        let mut offered = Vec::new();
        for target in self.rows(TARGET_TYPES) {
            if self.cell(TARGET_TYPES, "FollowerAI", target).is_none_or(|ai| ai == 0) {
                continue;
            }
            let has_command = || !self.commands(creature, target, 0).is_empty();
            if self.cell(TARGET_TYPES, "GeneratePerFollower", target).unwrap_or(0) == 0 {
                let hero_asking_for_hero = self.world.is_hero(creature) && target == TARGET_HERO;
                if !hero_asking_for_hero && has_command() {
                    offered.push((target, NamedFollower::NoFollower));
                }
            } else {
                for member in self.followers().filter(|&m| m != creature) {
                    if has_command() {
                        offered.push((target, NamedFollower::Follower(member)));
                    }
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
        for condition in self.rows(CONDITIONS) {
            let column = |name| self.cell(CONDITIONS, name, condition);
            let (Some(follower_ai), Some(its_base), Some(per_follower), Some(show_on_self)) = (
                column("FollowerAI"),
                column("ConditionBase"),
                column("GeneratePerFollower"),
                column("ShowOnSelf"),
            ) else {
                continue;
            };
            if follower_ai == 0 || its_base != base || (target == TARGET_SELF && show_on_self != 1) {
                continue;
            }
            if per_follower == 0 {
                offered.push((condition, NamedFollower::NoFollower));
            } else {
                offered.extend(self.followers().map(|m| (condition, NamedFollower::Follower(m))));
            }
        }
        offered
    }

    /// `PartyTactics::ListBaseConditions` (0x007AF570): each base condition of table 139 the follower AI may use, valid
    /// for the target's type, with at least one condition offered under it.
    pub fn base_conditions(&self, target: i32) -> Vec<i32> {
        let Some(bits) = self.target_bits(target).filter(|_| self.has_table(BASE_CONDITIONS)) else {
            return Vec::new();
        };
        self.rows(BASE_CONDITIONS)
            .into_iter()
            .filter(|&base| {
                self.cell(BASE_CONDITIONS, "FollowerAI", base).is_some_and(|ai| ai != 0)
                    && self
                        .cell(BASE_CONDITIONS, "ValidForTarget", base)
                        .is_some_and(|v| v & bits != 0)
                    && !self.conditions(base, target).is_empty()
            })
            .collect()
    }

    /// `PartyTactics::IsCommandValid` (0x007B0040): the command is one [`Self::commands`] offers, whatever its parameter;
    /// or, not offered, Use Ability with the parameter among the abilities offered, or Use Item with an item given and
    /// the parameter among the items offered (the exe compares the parameter, an ability id, with the items' object ids).
    pub fn command_valid(
        &self,
        creature: u32,
        target: i32,
        base: i32,
        command: i32,
        param: i32,
        item: Option<u32>,
    ) -> bool {
        if self.commands(creature, target, base).contains(&command) {
            return true;
        }
        match command {
            USE_ABILITY => self.abilities(creature, base).contains(&param),
            USE_ITEM if item.is_some() => self.items(target).contains(&(param as u32)),
            _ => false,
        }
    }

    /// A condition's base (137 `ConditionBase`), 0 where it does not read.
    pub fn base_of(&self, condition: i32) -> i32 {
        self.cell(CONDITIONS, "ConditionBase", condition).unwrap_or(0)
    }

    /// Whether the follower AI may use a row of a table (`FollowerAI` non-zero; 0 where the cell does not read).
    pub(super) fn follower_ai(&self, table: TacticsTable, row: i32) -> bool {
        self.cell(table.number(), "FollowerAI", row).is_some_and(|ai| ai != 0)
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

impl TacticsTable {
    fn number(self) -> i32 {
        match self {
            Self::Conditions => CONDITIONS,
            Self::BaseConditions => BASE_CONDITIONS,
            Self::TargetTypes => TARGET_TYPES,
            Self::Commands => COMMANDS,
        }
    }
}
